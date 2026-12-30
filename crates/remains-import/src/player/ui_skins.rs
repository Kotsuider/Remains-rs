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
    art: display::Art,
    pub labels: HashMap<String, String>,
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
    let mut skins = read_ui(&read_swf_bytes(&root.join("pfe.swf"))?, false, labels)?;
    // Keep the HUD's English resource table separate from PipBuck's localized entries.
    use quick_xml::escape::escape;
    let mut xml = String::from("<all>");
    for (key, value) in &skins.labels {
        if let Some(id) = key.strip_prefix("pip.")
            && !id.ends_with(".info")
        {
            xml.push_str(&format!(
                "<pip id='{}'><n>{}</n>",
                escape(id),
                escape(value.as_str())
            ));
            if let Some(info) = skins.labels.get(&format!("{key}.info")) {
                xml.push_str(&format!("<info>{}</info>", escape(info.as_str())));
            }
            xml.push_str("</pip>");
        }
    }
    xml.push_str("</all>");
    skins.pip_text = xml;
    Ok(skins)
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
    let mut sym_gui = None;
    let mut sym_pip = None;
    let mut sym_menu = None;

    for tag in &movie.tags {
        match tag {
            Tag::DefineFont2(font) if !previews && !font.glyphs.is_empty() => {
                skins.art.fonts.insert(
                    font.id,
                    std::sync::Arc::new(super::font::SwfFont::from_tag(font)),
                );
            }
            Tag::DefineEditText(t) => {
                skins.text_fields.insert(t.id());
                skins.art.add_field(t);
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
                        skins.art.colors.insert(e.id, index);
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
                        | "logText" => {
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
    for (name, &id) in &skins.roots {
        if !previews && name == "visMainMenu" {
            continue;
        }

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
        skins.art.tints = super::layer_tints(&super::default_appearance());
        for &id in skins.clips.keys() {
            let mut bounds = None;
            lib.bounds_of(id, Matrix::IDENTITY, 0, &mut bounds);
            if let Some(b) = bounds {
                skins.art.bounds.insert(id, b);
            }
        }
        skins.art.layers = lib.compiled;
        skins.art.images = lib.images;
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
