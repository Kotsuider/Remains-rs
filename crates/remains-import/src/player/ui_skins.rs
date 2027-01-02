//! Rasterize original UI vector skins (`visualGUI`, `visPipBuck`, `visMainMenu`) from `pfe.swf`.
mod display;
use super::{shapes, sprites::SpriteImage, timeline};
use crate::{
    Result,
    abc::{Cursor, visit_tags},
    textures::{Bitmap, inflate},
};
pub use display::{Canvas, HEIGHT, WIDTH};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use swf::{ColorTransform, Matrix, Tag};
use tiny_skia::{Mask, MaskType, Pixmap, Transform};

/// A rasterized SWF UI clip with its origin offset in pixels relative to the clip's (0, 0).
#[derive(Clone, Debug)]
pub struct UiSprite {
    pub image: SpriteImage,
    pub origin_x: i32,
    pub origin_y: i32,
}

/// Real original UI skins extracted from `pfe.swf`.
#[derive(Clone, Debug, Default)]
pub struct UiSkins {
    art: std::sync::Arc<display::Art>,
    pub labels: HashMap<String, String>,
    art_tints: Option<[Option<ColorTransform>; 5]>,
    pub pip_text: String,
    pub pipbuck: Option<UiSprite>,
    /// SWF symbol names and first-frame children, independent of the raster previews.
    pub symbols: HashSet<String>,
    pub text_fields: HashSet<u16>,
    pub roots: HashMap<String, u16>,
    pub clips: HashMap<u16, Vec<UiPart>>,
    /// Additional display lists for clips with a fixed set of named instances.
    pub timelines: HashMap<u16, Vec<UiFrame>>,
    pub selector: Option<UiSprite>,
    pub hp_bar: Option<UiSprite>,
    pub mana_bar: Option<UiSprite>,
    pub od_bar: Option<UiSprite>,
    pub xp_bar: Option<UiSprite>,
    pub v_item: Option<UiSprite>,
    pub menu_bg: Option<UiSprite>,
}

#[derive(Clone, Debug)]
pub struct UiFrame {
    pub label: String,
    pub parts: Vec<UiPart>,
    pub bounds: Option<[f32; 4]>,
}

/// One original placement. Matrix and tint are relative to the parent clip.
#[derive(Clone, Debug)]
pub struct UiPart {
    pub id: u16,
    pub name: String,
    pub matrix: Matrix,
    pub tint: ColorTransform,
    pub clip_depth: Option<u16>,
    pub depth: u16,
}

fn read_swf_bytes(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = std::fs::read(path)?;
    if bytes.starts_with(b"CWS") {
        let mut header = Cursor(bytes.get(4..).ok_or("Missing CWS header")?);
        let len = (header.u32()? as usize)
            .checked_sub(8)
            .ok_or("Invalid SWF length")?;
        let body = inflate(header.0, len)?;
        bytes.truncate(8);
        bytes[0] = b'F';
        bytes.extend(body);
    }
    Ok(bytes)
}

struct SwfLib<'a> {
    clips: HashMap<u16, &'a [Tag<'a>]>,
    shapes_map: HashMap<u16, &'a swf::Shape>,
    compiled: HashMap<u16, Vec<shapes::Layer>>,
    images: HashMap<u16, Pixmap>,
}

impl<'a> SwfLib<'a> {
    fn collect_bitmap_ids(&mut self, id: u16, depth: u8, out: &mut HashSet<u16>) {
        if depth > 18 {
            return;
        }
        if let Some(shape) = self.shapes_map.get(&id) {
            let layers = self
                .compiled
                .entry(id)
                .or_insert_with(|| shapes::compile(shape));
            out.extend(layers.iter().filter_map(shapes::Layer::bitmap_id));
        } else if let Some(tags) = self.clips.get(&id)
            && let Some((_, scene)) = timeline(tags, 1).last()
        {
            for child in scene.values() {
                self.collect_bitmap_ids(child.id, depth + 1, out);
            }
        }
    }

    fn bounds_of(&self, id: u16, matrix: Matrix, depth: u8, out: &mut Option<[f32; 4]>) {
        if depth > 18 {
            return;
        }
        if let Some(shape) = self.shapes_map.get(&id) {
            let b = &shape.shape_bounds;
            let corners = [
                (b.x_min.to_pixels() as f32, b.y_min.to_pixels() as f32),
                (b.x_max.to_pixels() as f32, b.y_min.to_pixels() as f32),
                (b.x_min.to_pixels() as f32, b.y_max.to_pixels() as f32),
                (b.x_max.to_pixels() as f32, b.y_max.to_pixels() as f32),
            ];
            let (ma, mb, mc, md) = (
                matrix.a.to_f32(),
                matrix.b.to_f32(),
                matrix.c.to_f32(),
                matrix.d.to_f32(),
            );
            let (tx, ty) = (matrix.tx.to_pixels() as f32, matrix.ty.to_pixels() as f32);
            for (cx, cy) in corners {
                let x = ma * cx + mc * cy + tx;
                let y = mb * cx + md * cy + ty;
                *out = Some(match *out {
                    None => [x, y, x, y],
                    Some([x0, y0, x1, y1]) => [x0.min(x), y0.min(y), x1.max(x), y1.max(y)],
                });
            }
        } else if let Some(tags) = self.clips.get(&id)
            && let Some((_, scene)) = timeline(tags, 1).last()
        {
            for child in scene.values() {
                if child.name == b"maska" || child.name == b"maska2" {
                    continue;
                }
                self.bounds_of(child.id, matrix * child.matrix, depth + 1, out);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        dst: &mut Pixmap,
        id: u16,
        parent_m: Matrix,
        parent_c: ColorTransform,
        base: Transform,
        skip_names: &[&[u8]],
        depth: u8,
    ) {
        if depth > 18 {
            return;
        }
        if let Some(shape) = self.shapes_map.get(&id) {
            let tr = base.pre_concat(Transform::from_row(
                parent_m.a.to_f32(),
                parent_m.b.to_f32(),
                parent_m.c.to_f32(),
                parent_m.d.to_f32(),
                parent_m.tx.to_pixels() as f32,
                parent_m.ty.to_pixels() as f32,
            ));
            let layers = self
                .compiled
                .entry(id)
                .or_insert_with(|| shapes::compile(shape));
            for layer in layers {
                let img = layer.bitmap_id().and_then(|bid| self.images.get(&bid));
                layer.render(dst, tr, parent_c, img);
            }
        } else if let Some(tags) = self.clips.get(&id)
            && let Some((_, scene)) = timeline(tags, 1).last()
        {
            let mut mask: Option<(u16, Mask)> = None;
            for (&z, p) in scene {
                if skip_names.contains(&p.name) {
                    continue;
                }
                let m = parent_m * p.matrix;
                let c = parent_c * p.tint;
                if let Some(end) = p.clip_depth {
                    if let Some(mut layer) = Pixmap::new(dst.width(), dst.height()) {
                        self.draw(&mut layer, p.id, m, c, base, skip_names, depth + 1);
                        mask = Some((end, Mask::from_pixmap(layer.as_ref(), MaskType::Alpha)));
                    }
                } else if let Some((end, active_mask)) = &mask
                    && z <= *end
                {
                    if let Some(mut layer) = Pixmap::new(dst.width(), dst.height()) {
                        self.draw(&mut layer, p.id, m, c, base, skip_names, depth + 1);
                        dst.draw_pixmap(
                            0,
                            0,
                            layer.as_ref(),
                            &Default::default(),
                            Transform::identity(),
                            Some(active_mask),
                        );
                    }
                } else {
                    self.draw(dst, p.id, m, c, base, skip_names, depth + 1);
                }
            }
        }
    }

    fn rasterize_fit(
        &mut self,
        id: u16,
        max_w: u32,
        max_h: u32,
        skip_names: &[&[u8]],
    ) -> Option<UiSprite> {
        let mut bounds = None;
        self.bounds_of(id, Matrix::IDENTITY, 0, &mut bounds);
        let [x0, y0, x1, y1] = bounds?;
        let raw_w = (x1 - x0).max(1.0);
        let raw_h = (y1 - y0).max(1.0);
        let scale = (max_w as f32 / raw_w).min(max_h as f32 / raw_h).min(1.5);
        let w = (raw_w * scale).ceil().clamp(4.0, max_w as f32) as u32;
        let h = (raw_h * scale).ceil().clamp(4.0, max_h as f32) as u32;
        let mut dst = Pixmap::new(w, h)?;
        let base = Transform::from_row(scale, 0.0, 0.0, scale, -x0 * scale, -y0 * scale);
        self.draw(
            &mut dst,
            id,
            Matrix::IDENTITY,
            ColorTransform::IDENTITY,
            base,
            skip_names,
            0,
        );
        Some(UiSprite {
            image: SpriteImage {
                width: w,
                height: h,
                rgba: dst.take(),
            },
            origin_x: (-x0 * scale).round() as i32,
            origin_y: (-y0 * scale).round() as i32,
        })
    }

    fn collect_layout(&self, id: u16, clips: &mut HashMap<u16, Vec<UiPart>>) {
        if clips.contains_key(&id) {
            return;
        }
        let Some(tags) = self.clips.get(&id) else {
            return;
        };
        let Some((_, scene)) = timeline(tags, 1).pop() else {
            return;
        };
        clips.insert(
            id,
            scene
                .iter()
                .map(|(&depth, p)| UiPart {
                    id: p.id,
                    name: String::from_utf8_lossy(p.name).into_owned(),
                    matrix: p.matrix,
                    tint: p.tint,
                    clip_depth: p.clip_depth,
                    depth,
                })
                .collect(),
        );
        for child in scene.values() {
            self.collect_layout(child.id, clips);
        }
    }

    fn find_child(&self, clip_id: u16, child_name: &[u8]) -> Option<u16> {
        let tags = self.clips.get(&clip_id)?;
        let frames = timeline(tags, 1);
        let (_, scene) = frames.last()?;
        scene.values().find(|p| p.name == child_name).map(|p| p.id)
    }
}

impl UiSkins {
    pub fn set_appearance(&mut self, appearance: super::Appearance) {
        self.art_tints = Some(super::layer_tints(&appearance.transforms()));
    }
    pub fn weapon_bounds(&self, id: &str) -> Option<(u16, [f32; 4])> {
        let symbol = *self.roots.get(&format!("vis{id}"))?;
        Some((symbol, *self.art.bounds.get(&symbol)?))
    }
}

/// Load original UI vector skins (`visPipBuck`, `visualGUI` bars, `visMainMenu`) from `pfe.swf`.
pub fn load_ui_skins(root: &Path) -> Result<UiSkins> {
    read_ui(
        &read_swf_bytes(&root.join("pfe.swf"))?,
        true,
        HashMap::new(),
    )
}

pub(crate) fn load_layout(root: &Path) -> Result<UiSkins> {
    let mut labels = HashMap::new();
    for file in ["text_en.xml", "text_ru.xml"] {
        let path = root.join(file);
        if path.try_exists()? {
            display::labels(&mut labels, &std::fs::read_to_string(path)?)?;
        }
    }
    client_labels(&mut labels, "ru");
    let mut skins = read_ui(&read_swf_bytes(&root.join("pfe.swf"))?, false, labels)?;
    skins.pip_text = pip_xml(&skins.labels);
    Ok(skins)
}

// Extra controls without corresponding entries in text_*.xml.
fn client_labels(labels: &mut HashMap<String, String>, code: &str) {
    const LANGS: [&str; 9] = ["ru", "en", "ua", "de", "es", "pl", "zh", "tw", "jp"];
    let lang = LANGS.iter().position(|&id| id == code).unwrap_or(1);
    #[rustfmt::skip]
    const TEXT: &[(&str, [&str; LANGS.len()])] = &[
        ("client.sewerCamp", ["Лагерь в канализации", "Sewer camp", "Табір у каналізації", "Lager im Kanal", "Campamento en las alcantarillas", "Obóz w kanałach", "下水道营地", "下水道營地", "下水道のキャンプ"]),
        ("client.sewerExit", ["Выход из канализации", "Sewer exit", "Вихід із каналізації", "Ausgang aus der Kanalisation", "Salida de las alcantarillas", "Wyjście z kanałów", "下水道出口", "下水道出口", "下水道の出口"]),
        ("client.switch", ["Нужен переключатель", "Switch required", "Потрібен перемикач", "Schalter erforderlich", "Se necesita un interruptor", "Potrzebny przełącznik", "需要开关", "需要開關", "スイッチが必要"]),
        ("client.plantExit", ["Выход с завода", "Factory exit", "Вихід із заводу", "Fabrikausgang", "Salida de la fábrica", "Wyjście z fabryki", "工厂出口", "工廠出口", "工場の出口"]),
        ("client.velvet", ["Спросить о Велвет", "Ask about Velvet", "Запитати про Велвет", "Nach Velvet fragen", "Preguntar por Velvet", "Zapytaj o Velvet", "询问贝尔维特的事", "詢問貝爾維特的事", "ベルベットについて聞く"]),
        ("client.stable", ["Узнать о Стойле", "Ask about the Stable", "Запитати про Стійло", "Nach dem Stall fragen", "Preguntar por el Establo", "Zapytaj o Stajnię", "打听避难厩", "打聽避難廄", "ステーブルについて聞く"]),
        ("client.talk", ["Разговор", "Conversation", "Розмова", "Gespräch", "Conversación", "Rozmowa", "对话", "對話", "会話"]),
        ("client.plantOpen", ["Открыт завод. Карта у лестницы на среднем этаже лагеря.", "Factory unlocked. The map is by the stairs on the middle floor of the camp.", "Завод відкрито. Карта біля сходів на середньому поверсі табору.", "Fabrik freigeschaltet. Die Karte liegt an der Treppe im mittleren Stock des Lagers.", "Fábrica desbloqueada. El mapa está junto a las escaleras del piso intermedio del campamento.", "Odblokowano fabrykę. Mapa jest przy schodach na środkowym piętrze obozu.", "工厂已解锁。地图在营地中层的楼梯旁。", "工廠已解鎖。地圖在營地中層的樓梯旁。", "工場を解放。地図はキャンプ中層の階段のそばにある。"]),
        ("client.campOpen", ["Открыт лагерь «Гарцующий пони». {keyAction} — отправиться с Каламити.", "Prancing Pony camp unlocked. {keyAction} Travel with Calamity.", "Табір «Гарцюючий поні» відкрито. {keyAction} Вирушити з Каламіті.", "Lager Zum tänzelnden Pony freigeschaltet. {keyAction} Mit Calamity reisen.", "Campamento del Poni Pisador desbloqueado. {keyAction} Viajar con Calamity.", "Odblokowano obóz Pod Rozbrykanym Kucykiem. {keyAction} Ruszaj z Calamity.", "跃马营地已解锁。{keyAction} 与灾祸同行。", "躍馬營地已解鎖。{keyAction} 與災禍同行。", "踊る子馬亭のキャンプを解放。{keyAction} カラミティと出発。"]),
        ("client.insideLock", ["Дверь заперта изнутри.", "Locked from inside.", "Двері замкнено зсередини.", "Von innen verriegelt.", "Cerrada por dentro.", "Zamknięte od środka.", "门从里面锁上了。", "門從裡面鎖上了。", "内側から施錠されている。"]),
        ("client.noBank", ["Комнаты лагеря недоступны.", "Camp rooms unavailable.", "Кімнати табору недоступні.", "Lagerräume nicht verfügbar.", "Salas del campamento no disponibles.", "Pomieszczenia obozu niedostępne.", "营地房间不可用。", "營地房間不可用。", "キャンプの部屋を利用できない。"]),
        ("client.noLines", ["Новых реплик нет.", "Nothing new to say.", "Нових реплік немає.", "Nichts Neues zu sagen.", "Nada nuevo que decir.", "Brak nowych kwestii.", "没有新对话。", "沒有新對話。", "新しい会話はない。"]),
        ("client.noEntry", ["Нет точки входа в локацию.", "No entry point for this area.", "Немає точки входу в локацію.", "Kein Zugang zu diesem Gebiet.", "No hay entrada a esta zona.", "Brak wejścia do tej lokacji.", "此区域没有入口。", "此區域沒有入口。", "このエリアに入口がない。"]),
        ("client.ask", ["Узнайте о заводе у Дайкири в баре.", "Ask Daiquiri at the bar about the factory.", "Спитайте Дайкірі в барі про завод.", "Frag Daiquiri in der Bar nach der Fabrik.", "Pregunta a Daiquiri en el bar por la fábrica.", "Zapytaj Daiquiri w barze o fabrykę.", "去酒吧向代基里打听工厂。", "去酒吧向代基里打聽工廠。", "バーでダイキリに工場について聞こう。"]),
        ("client.routeError", ["Не удалось построить маршрут. Проверьте набор комнат.", "Route unavailable. Check the room data.", "Маршрут недоступний. Перевірте дані кімнат.", "Route nicht verfügbar. Raumdaten prüfen.", "Ruta no disponible. Revisa los datos de las salas.", "Trasa niedostępna. Sprawdź dane pomieszczeń.", "无法生成路线。请检查房间数据。", "無法產生路線。請檢查房間資料。", "経路を作成できない。部屋のデータを確認してください。"]),
        ("client.depart", ["Завод. {keyAction} у входа — обратно в лагерь. Выходы на нижнем этаже.", "Factory. {keyAction} at entrance to return to camp. Exits downstairs.", "Завод. {keyAction} біля входу — до табору. Виходи внизу.", "Fabrik. {keyAction} am Eingang zum Lager zurück. Ausgänge unten.", "Fábrica. {keyAction} en la entrada para volver al campamento. Salidas abajo.", "Fabryka. {keyAction} przy wejściu wraca do obozu. Wyjścia na dole.", "工厂。在入口按 {keyAction} 返回营地。出口在下层。", "工廠。在入口按 {keyAction} 返回營地。出口在下層。", "工場。入口で {keyAction} を押すとキャンプに戻る。出口は下の階。"]),
        ("client.complete", ["Вылазка завершена. Вы вернулись в лагерь.", "Expedition complete. Back at camp.", "Вилазку завершено. Ви в таборі.", "Expedition beendet. Zurück im Lager.", "Expedición completada. De vuelta al campamento.", "Wyprawa zakończona. Powrót do obozu.", "探索结束。已返回营地。", "探索結束。已返回營地。", "探索完了。キャンプに戻った。"]),
        ("client.return", ["Возвращение в лагерь.", "Returning to camp.", "Повернення до табору.", "Zurück zum Lager.", "Volviendo al campamento.", "Powrót do obozu.", "返回营地。", "返回營地。", "キャンプに戻る。"]),
        ("client.noDrop", ["Этот предмет нельзя выбросить", "Cannot drop this item", "Цей предмет не можна викинути", "Ablegen nicht möglich", "No puedes tirar este objeto", "Nie można wyrzucić tego przedmiotu", "无法丢弃此物品", "無法丟棄此物品", "このアイテムは捨てられない"]),
        ("client.ammo", ["Боеприпасы не подходят к выбранному оружию", "Incompatible ammunition", "Несумісні боєприпаси", "Unpassende Munition", "Munición incompatible", "Nieodpowiednia amunicja", "弹药不匹配", "彈藥不匹配", "弾薬が合わない"]),
        ("client.noHack", ["Взлом недоступен", "Cannot unlock", "Злам недоступний", "Entsperren nicht möglich", "No se puede desbloquear", "Nie można odblokować", "无法解锁", "無法解鎖", "解錠できない"]),
        ("client.noPass", ["Нет прохода.", "No passage.", "Немає проходу.", "Kein Durchgang.", "No hay paso.", "Brak przejścia.", "无法通行。", "無法通行。", "通行できない。"]),
        ("client.noTravel", ["Переход недоступен.", "Travel unavailable.", "Перехід недоступний.", "Reise nicht möglich.", "Viaje no disponible.", "Podróż niedostępna.", "无法前往。", "無法前往。", "移動できない。"]),
        ("client.legend", ["@ вы    + посещено    E выход    {keyMap} закрыть", "@ you    + visited    E exit    {keyMap} close", "@ ви    + відвідано    E вихід    {keyMap} закрити", "@ du    + besucht    E Ausgang    {keyMap} schließen", "@ tú    + visitado    E salida    {keyMap} cerrar", "@ ty    + odwiedzone    E wyjście    {keyMap} zamknij", "@ 你    + 已访问    E 出口    {keyMap} 关闭", "@ 你    + 已造訪    E 出口    {keyMap} 關閉", "@ 現在地    + 訪問済み    E 出口    {keyMap} 閉じる"]),
        ("client.inside", ["внутри", "inside", "всередині", "innen", "interior", "wewnątrz", "内部", "內部", "屋内"]),
        ("client.sector", ["ярус @1, этаж @2, сектор @3", "tier @1, floor @2, sector @3", "ярус @1, поверх @2, сектор @3", "Ebene @1, Stock @2, Sektor @3", "nivel @1, piso @2, sector @3", "poziom @1, piętro @2, sektor @3", "第@1层，楼层@2，区域@3", "第@1層，樓層@2，區域@3", "階層@1、@2階、区画@3"]),
        ("client.saveSize", ["Слишком большой файл сохранения", "Save file too large", "Файл збереження завеликий", "Spielstand zu groß", "Archivo de guardado demasiado grande", "Za duży plik zapisu", "存档文件过大", "存檔檔案過大", "セーブファイルが大きすぎます"]),
        ("client.saveFormat", ["Неподдерживаемое сохранение", "Unsupported save", "Непідтримуване збереження", "Spielstand nicht unterstützt", "Partida no compatible", "Nieobsługiwany zapis", "不支持此存档", "不支援此存檔", "未対応のセーブデータ"]),
        ("client.saveRead", ["Не удалось прочитать AMF3", "Cannot read AMF3", "Не вдалося прочитати AMF3", "AMF3 nicht lesbar", "No se puede leer AMF3", "Nie można odczytać AMF3", "无法读取 AMF3", "無法讀取 AMF3", "AMF3 を読み取れません"]),
        ("client.savePoint", ["Локация или контрольная точка ещё недоступна", "Area or checkpoint not yet available", "Локація або контрольна точка ще недоступна", "Gebiet oder Kontrollpunkt noch nicht verfügbar", "Zona o punto de control aún no disponible", "Lokacja lub punkt kontrolny jeszcze niedostępne", "区域或检查点尚不可用", "區域或檢查點尚不可用", "エリアまたはチェックポイントがまだ利用できません"]),
        ("client.scenery", ["Не удалось загрузить оформление комнат", "Failed to load room graphics", "Не вдалося завантажити оформлення кімнат", "Raumgrafik konnte nicht geladen werden", "Error al cargar los gráficos de las salas", "Nie udało się wczytać grafiki pomieszczeń", "无法加载房间图像", "無法載入房間圖像", "部屋の画像を読み込めません"]),
        ("client.door", ["Дверь", "Door", "Двері", "Tür", "Puerta", "Drzwi", "门", "門", "ドア"]),
        ("client.title", ["Главное меню", "Main menu", "Головне меню", "Hauptmenü", "Menú principal", "Menu główne", "主菜单", "主選單", "メインメニュー"]),
        ("client.confirmTitle", ["В главное меню без сохранения?", "Return to the main menu without saving?", "До головного меню без збереження?", "Ohne Speichern zum Hauptmenü?", "¿Volver al menú sin guardar?", "Wrócić do menu bez zapisywania?", "不保存并返回主菜单？", "不儲存並返回主選單？", "保存せずにメインメニューに戻りますか？"]),
        ("client.ongoing", ["В работе", "In progress", "Виконується", "In Arbeit", "En curso", "W toku", "进行中", "進行中", "進行中"]),
        ("client.empty", ["Нет заданий", "No quests", "Немає завдань", "Keine Aufgaben", "Sin misiones", "Brak zadań", "没有任务", "沒有任務", "クエストなし"]),
        ("client.stock", ["Нет товаров", "Out of stock", "Немає товарів", "Ausverkauft", "Agotado", "Brak towarów", "暂无商品", "暫無商品", "在庫なし"]),
        ("client.sell", ["Нечего продать", "Nothing to sell", "Нічого продати", "Nichts zu verkaufen", "Nada que vender", "Nie ma czego sprzedać", "没有可售物品", "沒有可售物品", "売れるものがありません"]),
        ("client.repair", ["Ремонт не требуется", "No repairs needed", "Ремонт не потрібен", "Keine Reparatur nötig", "No hace falta reparar", "Naprawa zbędna", "无需维修", "無需維修", "修理不要"]),
        ("client.injury", ["Травма", "Injury", "Травма", "Verletzung", "Lesión", "Uraz", "受伤", "受傷", "負傷"]),
        ("client.learned", ["Изучено", "Learned", "Вивчено", "Erlernt", "Aprendido", "Opanowano", "已学习", "已學習", "習得済み"]),
        ("client.need", ["Нужно очко перка", "Requires a perk point", "Потрібне очко перка", "Perk-Punkt nötig", "Requiere un punto de ventaja", "Wymagany punkt profitu", "需要一个技能点", "需要一個技能點", "特典ポイントが必要"]),
        ("client.learn", ["Изучить", "Learn", "Вивчити", "Erlernen", "Aprender", "Naucz się", "学习", "學習", "習得"]),
        ("client.vendor", ["Дайкири", "Daiquiri", "Дайкірі", "Daiquiri", "Daiquiri", "Daiquiri", "代基里", "代基里", "ダイキリ"]),
        ("client.release", ["Нужен перк", "Perk required", "Потрібен перк", "Benötigter Perk", "Ventaja necesaria", "Wymagany profit", "需要专长", "需要專長", "必要な特典"]),
        ("client.throw", ["Бросить", "Throw", "Кинути", "Werfen", "Lanzar", "Rzuć", "投掷", "投擲", "投げる"]),
        ("client.status", ["Ур. @1  +@2    {keyPip} → Статус", "Lv. @1  +@2    {keyPip} → Status", "Рів. @1  +@2    {keyPip} → Стан", "Stufe @1  +@2    {keyPip} → Status", "Niv. @1  +@2    {keyPip} → Estado", "Poz. @1  +@2    {keyPip} → Stan", "等级 @1  +@2    {keyPip} → 状态", "等級 @1  +@2    {keyPip} → 狀態", "Lv. @1  +@2    {keyPip} → ステータス"]),
    ];
    for (key, destination) in [
        ("client.backNio", "map.nio"),
        ("client.backSewer", "map.random_sewer"),
    ] {
        if let (Some(action), Some(name)) = (labels.get("gui.return"), labels.get(destination)) {
            labels.insert(key.into(), format!("{action} → {name}"));
        }
    }
    for (key, values) in TEXT {
        labels.insert((*key).into(), values[lang].into());
    }
}

fn pip_xml(labels: &HashMap<String, String>) -> String {
    use quick_xml::escape::escape;
    let mut xml = String::from("<all>");
    for (key, value) in labels {
        if let Some(id) = key.strip_prefix("pip.")
            && !id.ends_with(".info")
        {
            xml.push_str(&format!(
                "<pip id='{}'><n>{}</n>",
                escape(id),
                escape(value.as_str())
            ));
            if let Some(info) = labels.get(&format!("{key}.info")) {
                xml.push_str(&format!("<info>{}</info>", escape(info.as_str())));
            }
            xml.push_str("</pip>");
        }
    }
    xml.push_str("</all>");
    xml
}

fn read_ui(bytes: &[u8], previews: bool, labels: HashMap<String, String>) -> Result<UiSkins> {
    let buf = swf::decompress_swf(bytes)?;
    let movie = swf::parse_swf(&buf)?;

    let mut lib = SwfLib {
        clips: HashMap::new(),
        shapes_map: HashMap::new(),
        compiled: HashMap::new(),
        images: HashMap::new(),
    };
    let mut skins = UiSkins {
        labels,
        ..Default::default()
    };
    let art = std::sync::Arc::make_mut(&mut skins.art);
    let mut sym_gui = None;
    let mut sym_pip = None;
    let mut sym_menu = None;

    for tag in &movie.tags {
        match tag {
            Tag::DefineFont2(font) if !previews && !font.glyphs.is_empty() => {
                art.fonts.insert(
                    font.id,
                    std::sync::Arc::new(super::font::SwfFont::from_tag(font)),
                );
            }
            Tag::DefineEditText(t) => {
                skins.text_fields.insert(t.id());
                art.add_field(t);
            }
            Tag::DefineSprite(s) => {
                lib.clips.insert(s.id, s.tags.as_slice());
            }
            Tag::DefineShape(s) => {
                lib.shapes_map.insert(s.id, s);
            }
            Tag::SymbolClass(entries) => {
                for e in entries {
                    let name = std::str::from_utf8(e.class_name.as_bytes())?;
                    if let Some(index) = super::appearance_layer(name) {
                        art.colors.insert(e.id, index);
                    }
                    if let Some(key) = name.strip_prefix("vis")
                        && skins.labels.contains_key(&format!("weapon.{key}"))
                    {
                        skins.roots.insert(name.into(), e.id);
                    }
                    skins.symbols.insert(name.to_owned());
                    match name {
                        "dialVid"
                        | "visPipRItem"
                        | "visPipInvItem"
                        | "CheckBox_selectedUpIcon"
                        | "CheckBox_upIcon"
                        | "ScrollTrack_skin"
                        | "ScrollThumb_upSkin"
                        | "ScrollArrowUp_upSkin"
                        | "ScrollArrowDown_upSkin"
                        | "ScrollBar_thumbIcon"
                        | "visPipInv"
                        | "visPipOptItem"
                        | "visPipQuestItem"
                        | "logText"
                        | "visSetKey" => {
                            skins.roots.insert(name.into(), e.id);
                        }
                        "visualGUI" => sym_gui = Some(e.id),
                        "visPipBuck" => sym_pip = Some(e.id),
                        "visMainMenu" => sym_menu = Some(e.id),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    for (name, root) in [
        ("visPipBuck", sym_pip),
        ("visualGUI", sym_gui),
        ("visMainMenu", sym_menu),
    ] {
        if let Some(id) = root {
            skins.roots.insert(name.into(), id);
        }
    }
    for &id in skins.roots.values() {
        lib.collect_layout(id, &mut skins.clips);
    }

    // Numbered controls are driven by PipBuck/PipPage.setButtons. Other
    // MovieClips may need frame scripts or rebinding before they can advance.
    let mut controls: HashSet<_> = skins
        .clips
        .values()
        .flatten()
        .filter(|part| {
            part.name == "trol"
                || part.name == "portret"
                || part
                    .name
                    .strip_prefix("but")
                    .is_some_and(|n| n.parse::<u16>().is_ok())
        })
        .map(|part| part.id)
        .collect();
    if let Some(gui) = sym_gui {
        if let Some(status) = lib.find_child(gui, b"status")
            && let Some(pon) = lib.find_child(status, b"pon")
        {
            skins.roots.insert("status.pon".into(), pon);
            for name in ["head", "tors", "legs", "blood", "magic", "armor"] {
                if let Some(part) = lib.find_child(pon, name.as_bytes()) {
                    controls.insert(part);
                }
            }
        }
        if let Some(bar) = lib.find_child(gui, b"hpBar")
            && let Some(hp) = lib.find_child(bar, b"hp")
        {
            controls.insert(hp);
        }
        for i in 0..2 {
            if let Some(icon) = lib.find_child(gui, format!("eff{i}").as_bytes())
                && let Some(vis) = lib.find_child(icon, b"vis")
            {
                controls.insert(vis);
            }
        }
    }
    for id in controls {
        let Some(tags) = lib.clips.get(&id) else {
            continue;
        };
        let frames = timeline(tags, usize::MAX);
        if frames.len() < 2 {
            continue;
        }
        let named = |scene: &super::Scene<'_>| {
            scene
                .iter()
                .filter(|(_, p)| !p.name.is_empty())
                .map(|(d, p)| (*d, p.id, p.name.to_vec(), p.matrix))
                .collect::<Vec<_>>()
        };
        let first = named(&frames[0].1);
        if frames.iter().any(|(_, scene)| named(scene) != first) {
            continue;
        }
        let mut lists = Vec::new();
        for (label, scene) in frames {
            let mut bounds = None;
            let mut parts = Vec::new();
            for (depth, p) in scene {
                // A knockout glow contributes only its filtered outline. Painting
                // the opaque source rectangle here would cover the portrait.
                if p.knockout {
                    continue;
                }
                lib.collect_layout(p.id, &mut skins.clips);
                lib.bounds_of(p.id, p.matrix, 0, &mut bounds);
                parts.push(UiPart {
                    id: p.id,
                    name: String::from_utf8_lossy(p.name).into_owned(),
                    matrix: p.matrix,
                    tint: p.tint,
                    clip_depth: p.clip_depth,
                    depth,
                });
            }
            lists.push(UiFrame {
                label: String::from_utf8_lossy(label).into_owned(),
                parts,
                bounds,
            });
        }
        skins.timelines.insert(id, lists);
    }

    // Collect any bitmap fills referenced by UI clips.
    let mut wanted = HashSet::new();
    for &id in skins.roots.values() {
        lib.collect_bitmap_ids(id, 0, &mut wanted);
    }
    for part in skins
        .timelines
        .values()
        .flatten()
        .flat_map(|frame| &frame.parts)
    {
        lib.collect_bitmap_ids(part.id, 0, &mut wanted);
    }
    if !wanted.is_empty() {
        let mut tables = &[][..];
        visit_tags(&bytes[8..], |kind, data| {
            if kind == 8 {
                tables = data;
            }
            if matches!(kind, 6 | 20 | 21 | 35 | 36) {
                let mut c = Cursor(data);
                let id = c.u16()?;
                if wanted.contains(&id) {
                    let img = Bitmap::decode(kind, c.0, tables)?.pixmap()?;
                    lib.images.insert(id, img);
                }
            }
            Ok(())
        })?;
    }

    if !previews {
        if let Some(id) = sym_menu {
            let mut bg = Pixmap::new(WIDTH, HEIGHT).unwrap();
            bg.fill(tiny_skia::Color::BLACK);
            lib.draw(
                &mut bg,
                id,
                Matrix::IDENTITY,
                ColorTransform::IDENTITY,
                Transform::identity(),
                &[
                    b"horn",
                    b"pistol",
                    b"target",
                    b"groza",
                    b"loading",
                    b"butOpt",
                    b"butContGame",
                    b"butNewGame",
                    b"butLoadGame",
                    b"butAbout",
                    b"link",
                    b"lang",
                    b"info",
                    b"dialLoad",
                    b"dialNew",
                    b"dialAbout",
                    b"testtest",
                ],
                0,
            );
            skins.menu_bg = Some(UiSprite {
                image: SpriteImage {
                    width: WIDTH,
                    height: HEIGHT,
                    rgba: bg.take(),
                },
                origin_x: 0,
                origin_y: 0,
            });
        }
        art.tints = super::layer_tints(&super::default_appearance());
        for &id in skins.clips.keys() {
            let mut bounds = None;
            lib.bounds_of(id, Matrix::IDENTITY, 0, &mut bounds);
            if let Some(b) = bounds {
                art.bounds.insert(id, b);
            }
        }
        art.layers = lib.compiled;
        art.images = lib.images;
        return Ok(skins);
    }
    if let Some(pip_id) = sym_pip {
        skins.pipbuck = lib.rasterize_fit(pip_id, 1080, 740, &[]);
    }
    if let Some(gui_id) = sym_gui {
        if let Some(sel) = lib.find_child(gui_id, b"selector") {
            skins.selector = lib.rasterize_fit(sel, 160, 160, &[]);
        }
        if let Some(hp) = lib.find_child(gui_id, b"hpBar") {
            skins.hp_bar = lib.rasterize_fit(hp, 360, 64, &[]);
        }
        if let Some(mana) = lib.find_child(gui_id, b"manaBar") {
            skins.mana_bar = lib.rasterize_fit(mana, 360, 64, &[]);
        }
        if let Some(od) = lib.find_child(gui_id, b"odBar") {
            skins.od_bar = lib.rasterize_fit(od, 320, 64, &[b"txt"]);
        }
        if let Some(xp) = lib.find_child(gui_id, b"xpBar") {
            skins.xp_bar = lib.rasterize_fit(xp, 360, 48, &[]);
        }
        if let Some(vi) = lib.find_child(gui_id, b"vItem") {
            skins.v_item = lib.rasterize_fit(vi, 120, 120, &[]);
        }
    }
    if let Some(menu_id) = sym_menu {
        skins.menu_bg = lib.rasterize_fit(menu_id, 1280, 800, &[]);
    }

    Ok(skins)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires original assets in REMAINS_GAME"]
    fn loads_original_ui_skins_from_pfe() {
        let root =
            std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").expect("set REMAINS_GAME"));
        let skins = load_ui_skins(&root).unwrap();
        let report = |name: &str, s: &Option<UiSprite>| {
            if let Some(u) = s {
                let opaque = u
                    .image
                    .rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[3] > 32)
                    .count();
                eprintln!(
                    "{name}: {}x{}, origin=({},{}), opaque={opaque}",
                    u.image.width, u.image.height, u.origin_x, u.origin_y
                );
                assert!(opaque > 50, "{name} is nearly empty");
            } else {
                eprintln!("{name}: MISSING");
            }
        };
        report("pipbuck", &skins.pipbuck);
        for (root, names) in [
            (
                "visPipBuck",
                &["but0", "but1", "but2", "but3", "but4", "but5", "pr"][..],
            ),
            ("visualGUI", &["selector", "hpBar"][..]),
            ("visMainMenu", &["butNewGame", "butLoadGame"][..]),
        ] {
            let parts = &skins.clips[&skins.roots[root]];
            assert!(parts.windows(2).all(|pair| pair[0].depth < pair[1].depth));
            for name in names {
                let part = parts
                    .iter()
                    .find(|p| p.name == *name)
                    .unwrap_or_else(|| panic!("missing {root}.{name}"));
                assert!(skins.clips.contains_key(&part.id), "{root}.{name}");
            }
        }
        assert!(skins.menu_bg.is_some());
        report("selector", &skins.selector);
        report("hp_bar", &skins.hp_bar);
        report("mana_bar", &skins.mana_bar);
        report("od_bar", &skins.od_bar);
        report("xp_bar", &skins.xp_bar);
        report("v_item", &skins.v_item);
        report("menu_bg", &skins.menu_bg);
        assert!(skins.pipbuck.is_some());
        assert!(skins.hp_bar.is_some());
    }
}

pub struct Translation {
    pub labels: HashMap<String, String>,
    pub pip: String,
    pub campaign: crate::CampaignData,
    pub xml: String,
}
/// Rebuild both tables from English before applying a translation. Never inherit
/// missing entries from the previously selected language.
pub fn translation(root: &Path, code: &str) -> Result<Translation> {
    if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_lowercase()) {
        return Err("Invalid language".into());
    }
    let mut labels = HashMap::new();
    let mut campaign = crate::CampaignData::default();
    let mut xml = String::new();
    for lang in std::iter::once("en").chain((code != "en").then_some(code)) {
        xml = std::fs::read_to_string(root.join(format!("text_{lang}.xml")))?;
        // The shipped Polish entry for H&H Magnum has an unescaped ampersand.
        if lang == "pl" {
            xml = xml.replace("H&H", "H&amp;H");
        }
        display::labels(&mut labels, &xml)?;
        campaign.load_localized_lines(&xml, "@lp")?;
    }
    client_labels(&mut labels, code);
    let pip = pip_xml(&labels);
    Ok(Translation {
        labels,
        pip,
        campaign,
        xml,
    })
}

#[test]
#[ignore = "requires REMAINS_GAME"]
fn installed_menu_languages() {
    let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
    let ui = load_layout(&root).unwrap();
    assert_eq!(
        ui.menu_bg.unwrap().image.rgba.len(),
        (WIDTH * HEIGHT * 4) as usize
    );
    for code in ["ru", "en", "ua", "de", "es", "pl", "zh", "tw", "jp"] {
        let t = translation(&root, code).unwrap();
        for key in [
            "gui.return",
            "gui.open",
            "gui.dial",
            "obj.wmap",
            "map.nio",
            "map.random_plant",
            "map.raiders1",
            "info.noOutLoc",
            "info.noClose",
            "info.noMoney",
            "pip.weapontip",
            "pip.expldam",
            "pip.mass2",
            "client.backNio",
            "client.backSewer",
            "client.depart",
            "client.campOpen",
            "client.sector",
        ] {
            assert!(
                t.labels.get(key).is_some_and(|v| !v.is_empty()),
                "{code} {key}"
            );
        }
        assert!(t.labels["client.depart"].contains("{keyAction}"));
        assert!(!t.labels["weapon.rech"].is_empty());
        assert!(!t.labels["gui.newgame"].is_empty());
        assert!(!t.campaign.dialogues.is_empty());
    }
}
