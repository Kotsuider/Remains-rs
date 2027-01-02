//! Native title and pause screens. A menu command is applied once, outside painting.
use crate::{App, session::GameSession};
use remains_import::player::ui_skins::{Canvas, UiSkins, translation};
use remains_ui::menu::{Command, Menu, Row};
use std::{
    fs,
    path::{Path, PathBuf},
};
use winit::{
    event::{MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::{KeyCode, PhysicalKey},
};

struct Language {
    code: &'static str,
    name: &'static str,
    language: &'static str,
    exit: &'static str,
}
const LANGUAGES: &[Language] = &[
    Language {
        code: "ru",
        name: "Русский",
        language: "Язык",
        exit: "Выйти из игры",
    },
    Language {
        code: "en",
        name: "English",
        language: "Language",
        exit: "Quit game",
    },
    Language {
        code: "ua",
        name: "Українська",
        language: "Мова",
        exit: "Вийти з гри",
    },
    Language {
        code: "de",
        name: "Deutsch",
        language: "Sprache",
        exit: "Spiel beenden",
    },
    Language {
        code: "es",
        name: "Español",
        language: "Idioma",
        exit: "Salir del juego",
    },
    Language {
        code: "pl",
        name: "Polski",
        language: "Język",
        exit: "Wyjdź z gry",
    },
    Language {
        code: "zh",
        name: "简体中文",
        language: "语言",
        exit: "退出游戏",
    },
    Language {
        code: "tw",
        name: "繁體中文",
        language: "語言",
        exit: "離開遊戲",
    },
    Language {
        code: "jp",
        name: "日本語",
        language: "言語",
        exit: "ゲーム終了",
    },
];
fn profile(root: &Path) -> PathBuf {
    root.join("RustSaves/language.txt")
}
fn save_preference(root: &Path, code: &str) -> std::io::Result<()> {
    fs::create_dir_all(root.join("RustSaves"))?;
    fs::write(profile(root), code)
}
pub(crate) fn saves(root: &Path) -> Vec<PathBuf> {
    let mut list: Vec<_> = fs::read_dir(root.join("RustSaves"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|s| s.eq_ignore_ascii_case("sav")))
        .filter(|p| {
            !p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .starts_with("iron-")
                || crate::save::read_save(p).is_ok()
        })
        .collect();
    list.sort_by_cached_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
    list
}
impl GameSession {
    pub(crate) fn localize(&mut self, root: &Path, code: &str) -> Result<(), String> {
        let t = translation(root, code).map_err(|e| e.to_string())?;
        let c = &self.logic.rt;
        let apply = || -> remains_logic::Result<()> {
            let pip = c.get(self.logic.world.clone(), "pip")?;
            // Runtime XML nodes live for the session. Reuse them on repeated switches.
            let table = |key: String, xml: &str| -> remains_logic::Result<remains_logic::V> {
                let res = c.class("Res");
                let previous = c.get(res.clone(), &key)?;
                if matches!(previous, remains_logic::V::Id(_)) {
                    return Ok(previous);
                }
                c.set(res, &key, c.xml(xml)?)
            };
            let page = table(format!("$pip_{code}"), &t.pip)?;
            let texts = if code == "en" {
                c.get(c.class("Res"), "e")?
            } else {
                table(format!("$text_{code}"), &t.xml)?
            };
            c.set(pip, "$language", page)?;
            c.set(c.class("Res"), "d", texts)?;
            Ok(())
        };
        apply().map_err(|e| format!("{e:?}"))?;
        let ui = std::sync::Arc::make_mut(self.materials.ui.as_mut().ok_or("Missing UI")?);
        ui.labels = t.labels;
        ui.pip_text = t.pip;
        self.materials.campaign.dialogues = t.campaign.dialogues;
        Ok(())
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Languages,
    Saves,
    Title,
    Exit,
}
pub(crate) struct Front {
    pub active: bool,
    pub initial_limited: bool,
    pub draft: crate::campaign_options::CampaignOptions,
    editor: Option<editor::Editor>,
    started: bool,
    page: Page,
    languages: Vec<&'static Language>,
    selected: usize,
    files: Vec<PathBuf>,
    menu: Menu,
    error: String,
}
impl Front {
    pub fn new(root: &Path) -> Self {
        let languages: Vec<_> = LANGUAGES
            .iter()
            .filter(|l| root.join(format!("text_{}.xml", l.code)).is_file())
            .collect();
        let saved = fs::read_to_string(profile(root)).unwrap_or_default();
        let selected = languages
            .iter()
            .position(|l| l.code == saved.trim())
            .unwrap_or_default();
        Self {
            active: true,
            initial_limited: false,
            draft: Default::default(),
            editor: None,
            started: false,
            page: Page::Home,
            languages,
            selected,
            files: saves(root),
            menu: Menu::default(),
            error: String::new(),
        }
    }
    fn lang(&self) -> &Language {
        self.languages
            .get(self.selected)
            .copied()
            .unwrap_or(&LANGUAGES[0])
    }
    pub fn code(&self) -> &str {
        self.lang().code
    }
    fn show(&mut self, page: Page, ui: &UiSkins) {
        use Command::*;
        self.page = page;
        self.error.clear();
        let mut rows = Vec::new();
        let mut add = |command, text: String| rows.push(Row { command, text });
        let label = |key: &str, fallback: &str| {
            ui.labels
                .get(key)
                .cloned()
                .unwrap_or_else(|| fallback.to_owned())
        };
        let mut focus = None;
        match page {
            Page::Home => {
                if self.started {
                    add(Resume, label("gui.contgame", "Resume"))
                } else {
                    if !self.files.is_empty() {
                        add(Load(0), label("gui.contgame", "Continue"));
                    }
                    add(New, label("gui.newgame", "New game"));
                }
                if !self.files.is_empty() {
                    add(Saves, label("gui.loadgame", "Load"));
                }
                if self.languages.len() > 1 {
                    add(
                        Languages,
                        format!("{}   /   {}", self.lang().language, self.lang().name),
                    );
                }
                if self.started {
                    add(Title, label("client.title", "Main menu"));
                }
                add(Exit, self.lang().exit.into());
            }
            Page::Languages => {
                for (i, l) in self.languages.iter().enumerate() {
                    add(
                        Language(i),
                        format!("{}    {}", l.code.to_uppercase(), l.name),
                    );
                }
                focus = Some(Language(self.selected));
            }
            Page::Saves => {
                for (i, path) in self.files.iter().enumerate() {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    add(Load(i), name.chars().take(36).collect());
                }
            }
            Page::Title => {
                add(
                    ConfirmTitle,
                    label("client.confirmTitle", "Return without saving?"),
                );
                focus = Some(Back);
            }
            Page::Exit => {
                add(ConfirmExit, format!("{}?", self.lang().exit));
                focus = Some(Back);
            }
        }
        if page != Page::Home {
            add(Back, label("gui.cancel", "Back"));
        }
        self.menu.replace(rows, focus);
    }
    pub fn initialize(&mut self, root: &Path, s: &mut GameSession, smoke: bool) {
        // Keep the scripted campaign independent of the installed language preference.
        let result = if smoke {
            self.selected = 0;
            Ok(())
        } else {
            s.localize(root, self.code())
        };
        if result.is_err() {
            self.selected = 0;
        }
        self.show(Page::Home, s.materials.ui.as_ref().unwrap());
        if let Err(e) = result {
            self.error = e;
        }
    }
    pub fn paint(&self, c: &mut Canvas, ui: &UiSkins) {
        c.title_background(ui);
        if let Some(editor) = &self.editor {
            editor.paint(c, ui, &self.draft, &self.error);
            return;
        }
        let gold = [255, 212, 130];
        let white = [247, 234, 203];
        let heading = match self.page {
            Page::Languages => self.lang().language,
            Page::Saves => ui.labels.get("gui.loadgame").map_or("Load", String::as_str),
            _ => "R E M A I N S   /   R U S T",
        };
        c.rect(
            [
                36.,
                118.,
                432.,
                201. + 49. * self.menu.rows.len().min(remains_ui::menu::PAGE) as f32,
            ],
            [13, 13, 12, 201],
        );
        c.rect([54., 178., 414., 180.], [202, 160, 91, 188]);
        c.caption([62., 128., 406., 174.], heading, gold, 21.);
        for (_, row, [l, t, r, b], active) in self.menu.visible() {
            if active {
                c.rect([l, t, r, b], [137, 86, 30, 166]);
                c.rect([l, t, l + 4., b], [255, 211, 129, 255]);
            }
            c.caption(
                [l + 12., t, r - 12., b],
                &row.text,
                if active { gold } else { white },
                24.,
            );
        }
        if !self.error.is_empty() {
            c.caption(
                [34., 701., 1166., 757.],
                &self.error.chars().take(98).collect::<String>(),
                [255, 149, 117],
                20.,
            );
        }
    }
}

impl App {
    fn return_to_title(&mut self) -> Result<(), String> {
        let (land, mut materials) =
            remains_import::load_route(&self.root).map_err(|e| e.to_string())?;
        if let Some(bank) = self.weapons.as_ref() {
            crate::graphics::enemy_atlas(&self.root, &mut materials, bank);
        }
        let start = crate::start_point(&land)?;
        let mut world = remains_sim::World::with_stats(start, materials.player_stats);
        world.set_feel(remains_sim::Feel::RESPONSIVE);
        let mut fresh =
            GameSession::new(world, (0, 0), land, materials).map_err(|e| format!("{e:?}"))?;
        fresh.localize(&self.root, self.front.code())?;
        if let Some((w, _)) = &self.display {
            let size = w.inner_size();
            fresh
                .resize(size.width, size.height)
                .map_err(|e| format!("{e:?}"))?;
        }
        self.textures
            .load_scenery(&self.root, &fresh.land)
            .map_err(|e| e.to_string())?;
        self.session = fresh;
        self.front.started = false;
        self.front.draft = Default::default();
        self.front.draft.limited = self.front.initial_limited;
        self.front.files = saves(&self.root);
        self.lights.clear();
        self.pose = Default::default();
        self.pip.navigate(5);
        self.reset_time();
        Ok(())
    }
    pub fn pause_menu(&mut self) {
        self.session.cancel_hold();
        self.reset_time();
        self.front.active = true;
        self.front.files = saves(&self.root);
        self.front
            .show(Page::Home, self.session.materials.ui.as_ref().unwrap());
        self.redraw_menu();
    }
    pub(crate) fn enter_game(&mut self) {
        self.front.active = false;
        self.front.started = true;
        self.paused = false;
        self.reset_time();
        self.redraw_menu();
    }
    fn front_command(&mut self, events: &ActiveEventLoop, cmd: Command) {
        use Command::*;
        let page = match cmd {
            New => {
                self.open_editor();
                return;
            }
            Resume => return self.enter_game(),
            Saves => Page::Saves,
            Languages => Page::Languages,
            Title => Page::Title,
            ConfirmTitle => {
                if let Err(e) = self.return_to_title() {
                    self.front.error = e;
                    self.redraw_menu();
                    return;
                }
                Page::Home
            }
            Exit => Page::Exit,
            ConfirmExit => return events.exit(),
            Back => Page::Home,
            Load(i) => {
                let path = self.front.files[i].clone();
                self.load_file(&path);
                return;
            }
            Language(i) => {
                let code = self.front.languages[i].code;
                match self.session.localize(&self.root, code) {
                    Ok(()) => {
                        self.front.selected = i;
                        self.front
                            .show(Page::Home, self.session.materials.ui.as_ref().unwrap());
                        if let Err(e) = save_preference(&self.root, code) {
                            self.front.error = e.to_string();
                        }
                    }
                    Err(e) => self.front.error = e,
                }
                self.redraw_menu();
                return;
            }
        };
        self.front
            .show(page, self.session.materials.ui.as_ref().unwrap());
        self.redraw_menu();
    }
    pub fn front_input(&mut self, events: &ActiveEventLoop, event: &WindowEvent) -> bool {
        if !self.front.active {
            return false;
        }
        if self.front.editor.is_some() {
            return self.editor_input(events, event);
        }
        let hit = |s: &Self| {
            s.window_size().and_then(|size| {
                s.front
                    .menu
                    .hit(crate::camera::canvas_point(s.cursor, size))
            })
        };
        let mut activate = false;
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = [position.x as f32, position.y as f32];
                let previous = self.front.menu.current();
                if let Some(i) = hit(self) {
                    self.front.menu.select(i)
                }
                if previous == self.front.menu.current() {
                    return true;
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if state.is_pressed() && self.focused => {
                if let Some(i) = hit(self) {
                    self.front.menu.select(i);
                    activate = true;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if dy != 0. {
                    self.front.menu.step(if dy > 0. { -1 } else { 1 });
                }
            }
            WindowEvent::KeyboardInput {
                event: key,
                is_synthetic: false,
                ..
            } if key.state.is_pressed() => {
                let PhysicalKey::Code(k) = key.physical_key else {
                    return true;
                };
                match k {
                    KeyCode::ArrowUp | KeyCode::KeyW => self.front.menu.step(-1),
                    KeyCode::ArrowDown | KeyCode::KeyS | KeyCode::Tab => self.front.menu.step(1),
                    KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space if !key.repeat => {
                        activate = true
                    }
                    KeyCode::Escape if !key.repeat => {
                        let cmd = if self.front.page != Page::Home {
                            Command::Back
                        } else if self.front.started {
                            Command::Resume
                        } else {
                            Command::Exit
                        };
                        self.front_command(events, cmd);
                        return true;
                    }
                    _ => return true,
                }
            }
            WindowEvent::DroppedFile(path)
                if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("sav")) =>
            {
                self.load_file(path);
                return true;
            }
            WindowEvent::MouseInput { .. }
            | WindowEvent::KeyboardInput { .. }
            | WindowEvent::DroppedFile(_) => return true,
            _ => return false,
        }
        if activate && let Some(cmd) = self.front.menu.current() {
            self.front_command(events, cmd);
        } else {
            self.redraw_menu();
        }
        true
    }
    pub(crate) fn load_error(&mut self, message: String) {
        if self.front.active {
            self.front.error = message;
            self.redraw_menu();
        } else {
            if let Some(files) = &mut self.pip.files {
                files.message = message.clone();
            }
            self.session.route.notice(message);
        }
    }
}

#[test]
#[ignore = "requires REMAINS_GAME"]
fn installed_title() {
    let root = PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
    let (land, data) = remains_import::load_land(&root).unwrap();
    let mut s = GameSession::new(
        remains_sim::World::with_stats(crate::SCENARIOS[0].start, data.player_stats),
        (0, 0),
        land,
        data,
    )
    .unwrap();
    let mut front = Front::new(&root);
    front.initialize(&root, &mut s, false);
    assert!(front.error.is_empty(), "{}", front.error);
    let mut canvas = Canvas::new().unwrap();
    front.paint(&mut canvas, s.materials.ui.as_ref().unwrap());
    if let Some(dir) = std::env::var_os("PIP_DUMP") {
        std::fs::write(PathBuf::from(dir).join("title.raw"), canvas.rgba()).unwrap();
    }
    assert!(
        canvas
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[..3] == [255, 211, 129])
    );
    assert!(front.menu.rows.iter().any(|r| r.command == Command::New));
    front.show(Page::Languages, s.materials.ui.as_ref().unwrap());
    front.paint(&mut canvas, s.materials.ui.as_ref().unwrap());
    front.started = true;
    front.show(Page::Home, s.materials.ui.as_ref().unwrap());
    assert_eq!(front.menu.current(), Some(Command::Resume));
    assert!(front.menu.rows.iter().any(|r| r.command == Command::Title));
    front.show(Page::Title, s.materials.ui.as_ref().unwrap());
    assert_eq!(front.menu.current(), Some(Command::Back));
    front.show(Page::Exit, s.materials.ui.as_ref().unwrap());
    assert_eq!(front.menu.current(), Some(Command::Back));
    for lang in &front.languages {
        s.localize(&root, lang.code)
            .unwrap_or_else(|e| panic!("{} {e}", lang.code));
        let ui = s.materials.ui.as_ref().unwrap();
        assert!(!ui.labels["client.confirmTitle"].is_empty());
        let keys = s.help_text(&ui.labels["txt.helpControl.info"]);
        assert!(
            !keys.contains("{key") && !keys.contains("???"),
            "{} {keys}",
            lang.code
        );
        assert!(s.help_text("{keyTele}").contains("[Q]"));
        let mut pip = crate::pipbuck::PipBuck::new().unwrap();
        pip.refresh(&s).unwrap();
    }
    for code in ["en", "ru"] {
        s.localize(&root, code).unwrap();
        s.pickup_event("screwdriver", 1).unwrap();
        let notice = s.route.info.back().unwrap();
        if code == "en" {
            assert_eq!(notice, "Item acquired: Screwdriver");
        } else {
            assert!(notice.contains("Отвёртка"));
        }
        assert_eq!(
            s.item_name("rech"),
            if code == "en" {
                "Rechargeable pistol"
            } else {
                "Пистолет с подзарядкой"
            }
        );
    }
    assert_eq!(s.world.ticks, 0);
}

#[test]
fn language_profile_is_independent_of_slots() {
    let root = std::env::temp_dir().join(format!(
        "remains-gui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    for file in ["text_ru.xml", "text_en.xml"] {
        fs::write(root.join(file), "").unwrap();
    }
    save_preference(&root, "en").unwrap();
    fs::write(root.join("RustSaves/quick.sav"), "sample").unwrap();
    let front = Front::new(&root);
    assert_eq!(front.code(), "en");
    assert_eq!(front.files, vec![root.join("RustSaves/quick.sav")]);
    save_preference(&root, "unknown").unwrap();
    assert_eq!(Front::new(&root).code(), "ru");
    fs::remove_dir_all(&root).unwrap();
}

mod editor;
