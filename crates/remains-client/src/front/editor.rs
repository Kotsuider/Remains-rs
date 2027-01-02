use super::*;
use crate::campaign_options::CampaignOptions;
use remains_import::player::{Appearance, Player};
type Rect = [f32; 4];
const GREEN: [u8; 3] = [0, 255, 191];
const PALE: [u8; 3] = [214, 255, 226];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Difficulty(u8),
    Name,
    Option(usize),
    Edit,
    Color(usize),
    Style(usize, i8),
    Stripe,
    Channel(usize),
    Reset,
    Cancel,
    Ok,
}
pub(super) struct Editor {
    saved: Option<Appearance>,
    color: usize,
    drag: Option<usize>,
    focus: Action,
    typing: bool,
    preview: Vec<u8>,
}
fn label<'a>(ui: &'a UiSkins, key: &str, fallback: &'a str) -> &'a str {
    ui.labels.get(key).map_or(fallback, String::as_str)
}
fn rgb(v: u32) -> [u8; 4] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]
}
fn outline(c: &mut Canvas, [l, t, r, b]: Rect, on: bool) {
    let edge = if on {
        [0, 255, 179, 255]
    } else {
        [0, 118, 89, 255]
    };
    let w = if on { 2. } else { 1. };
    for line in [
        [l, t, r, t + w],
        [l, b - w, r, b],
        [l, t, l + w, b],
        [r - w, t, r, b],
    ] {
        c.rect(line, edge);
    }
}
impl Editor {
    fn controls(&self) -> Vec<(Action, Rect)> {
        use Action::*;
        let mut v = vec![];
        if self.saved.is_none() {
            for i in 0..5 {
                let y = 148. + i as f32 * 76.;
                v.push((Difficulty(i), [70., y, 390., y + 62.]));
            }
            v.push((Name, [442., 182., 758., 227.]));
            for (row, i) in [0, 2, 1, 3, 4, 5].into_iter().enumerate() {
                let y = 134. + row as f32 * 48. + if row >= 2 { 48. } else { 0. };
                v.push((Option(i), [800., y, 1140., y + 42.]));
            }
            v.push((Edit, [434., 451., 766., 514.]));
        } else {
            for i in 0..5 {
                let y = 147. + i as f32 * 52.;
                v.push((Color(i), [560., y, 1106., y + 43.]));
                if i == 1 || i == 3 {
                    v.push((Style(i, -1), [613., y + 3., 647., y + 40.]));
                    v.push((Style(i, 1), [653., y + 3., 687., y + 40.]));
                } else if i == 2 {
                    v.push((Stripe, [653., y + 3., 687., y + 40.]));
                }
            }
            for i in 0..3 {
                let y = 448. + i as f32 * 52.;
                v.push((Channel(i), [693., y, 1083., y + 38.]));
            }
            v.push((Reset, [105., 685., 395., 748.]));
        }
        v.extend([
            (Cancel, [455., 685., 745., 748.]),
            (Ok, [805., 685., 1095., 748.]),
        ]);
        v
    }
    fn hit(&self, [x, y]: [f32; 2]) -> Option<Action> {
        self.controls()
            .into_iter()
            .rev()
            .find(|(_, [l, t, r, b])| (*l..*r).contains(&x) && (*t..*b).contains(&y))
            .map(|p| p.0)
    }
    fn channel(&self, d: &mut CampaignOptions, i: usize, x: f32) {
        let n = ((x - 693.) / 390. * 255.).round().clamp(0., 255.) as u32;
        let shift = (2 - i) * 8;
        let col = &mut d.look.colors[self.color];
        *col = (*col & !(255 << shift)) | (n << shift);
        if self.color == 2 {
            d.look.stripe = true;
        }
    }
    pub(super) fn paint(&self, c: &mut Canvas, ui: &UiSkins, d: &CampaignOptions, error: &str) {
        use Action::*;
        let editing = self.saved.is_some();
        let text = |key: &str| label(ui, key, "");
        c.rect([0., 0., 1200., 800.], [0, 0, 0, 105]);
        let panel = [31., 33., 1169., 766.];
        c.rect(panel, [0, 13, 10, 212]);
        outline(c, panel, false);
        for y in (35..765).step_by(4) {
            c.rect([32., y as f32, 1168., y as f32 + 1.], [0, 73, 53, 35]);
        }
        c.caption(
            [50., 45., 1150., 106.],
            text(if editing { "gui.butvid" } else { "gui.newgame" }),
            GREEN,
            31.,
        );
        c.rect([53., 109., 1147., 110.], [0, 112, 81, 255]);
        if editing {
            outline(c, [93., 147., 492., 600.], false);
            c.portrait(&self.preview, 298., 502., 3.2);
        } else {
            c.caption([414., 132., 786., 174.], text("gui.inputname"), GREEN, 20.);
            c.caption([791., 234., 1147., 272.], text("gui.hardopt"), GREEN, 18.);
            c.portrait(&self.preview, 596., 418., 2.15);
            let key = match self.focus {
                Option(i) => format!("gui.opt{}.info", i + 1),
                Difficulty(i) => format!("gui.dif{i}.info"),
                _ => format!("gui.dif{}.info", d.difficulty),
            };
            for (i, line) in text(&key).lines().take(6).enumerate() {
                let y = 522. + i as f32 * 21.;
                c.caption([72., y, 1128., y + 21.], line, GREEN, 17.);
            }
            if !d.hardcore && error.is_empty() {
                c.caption(
                    [65., 650., 1135., 678.],
                    text("gui.loadwarn"),
                    [255, 209, 94],
                    18.,
                );
            }
        }
        for (a, rect) in self.controls() {
            let [l, t, r, b] = rect;
            let focus = a == self.focus;
            let selected = match a {
                Difficulty(i) => d.difficulty == i,
                Color(i) => i == self.color,
                Name => self.typing,
                _ => false,
            };
            if selected || focus {
                c.rect(rect, [0, 110, 77, 125]);
            }
            let title = match a {
                Difficulty(i) => text(&format!("gui.dif{i}")).to_owned(),
                Name => format!("{}{}", d.name, if self.typing { "|" } else { "" }),
                Edit => text("gui.butvid").to_owned(),
                Option(i) => {
                    let boxrect = [l + 4., t + 8., l + 30., t + 34.];
                    outline(c, boxrect, d.flags()[i]);
                    if d.flags()[i] {
                        c.caption(boxrect, "×", [255, 101, 90], 28.);
                    }
                    c.caption(
                        [l + 38., t, r - 4., b],
                        text(&format!("gui.opt{}", i + 1)),
                        if focus { PALE } else { GREEN },
                        20.,
                    );
                    continue;
                }
                Color(i) => {
                    c.rect([l + 7., t + 5., l + 40., b - 5.], rgb(d.look.colors[i]));
                    outline(c, [l + 7., t + 5., l + 40., b - 5.], i == self.color);
                    c.caption(
                        [700., t, r - 7., b],
                        text(
                            [
                                "gui.vidfur",
                                "gui.vidhair",
                                "gui.vidhair1",
                                "gui.videye",
                                "gui.vidmagic",
                            ][i],
                        ),
                        GREEN,
                        21.,
                    );
                    continue;
                }
                Style(_, delta) => if delta < 0 { "<" } else { ">" }.into(),
                Stripe => if d.look.stripe { "×" } else { "" }.into(),
                Channel(i) => {
                    let n = rgb(d.look.colors[self.color])[i];
                    let x = l + f32::from(n) / 255. * (r - l);
                    let y = (t + b) * 0.5;
                    c.caption(
                        [555., t, 670., b],
                        &format!("{}  {n}", ["R", "G", "B"][i]),
                        GREEN,
                        22.,
                    );
                    c.rect([l, y - 3., r, y + 3.], [0, 93, 67, 255]);
                    c.rect([l, y - 3., x, y + 3.], [0, 236, 163, 255]);
                    c.rect([x - 5., y - 13., x + 5., y + 13.], [206, 255, 224, 255]);
                    continue;
                }
                Reset => label(ui, "pip.default", "Reset").to_owned(),
                Cancel => text("gui.cancel").to_owned(),
                Ok => "OK".into(),
            };
            outline(c, rect, selected || focus);
            c.caption(
                [l + 6., t, r - 6., b],
                &title,
                if focus { PALE } else { GREEN },
                if a == Name { 24. } else { 25. },
            );
        }
        if !error.is_empty() {
            c.caption([55., 650., 1145., 681.], error, [255, 146, 109], 17.);
        }
    }
}

impl App {
    pub(crate) fn set_look(&mut self, look: Appearance) -> Result<(), String> {
        if self.session.options.look != look {
            self.player = Player::load_with_appearance(&self.root, &look.transforms(), false)
                .map_err(|e| e.to_string())?;
            if let Some((_, gpu)) = &mut self.display {
                gpu.invalidate_pose();
            }
        }
        Ok(())
    }
    fn preview_look(&mut self) {
        match Player::preview(&self.root, self.front.draft.look) {
            Ok(p) => {
                self.front.editor.as_mut().unwrap().preview = p;
                self.front.error.clear();
            }
            Err(e) => self.front.error = e.to_string(),
        }
    }
    pub(super) fn open_editor(&mut self) {
        self.front.draft.name = label(
            self.session.materials.ui.as_ref().unwrap(),
            "unit.littlepip",
            "Littlepip",
        )
        .into();
        self.front.editor = Some(Editor {
            saved: None,
            color: 0,
            focus: Action::Difficulty(self.front.draft.difficulty),
            drag: None,
            typing: false,
            preview: Vec::new(),
        });
        self.preview_look();
        self.redraw_menu();
    }
    pub(super) fn editor_input(&mut self, events: &ActiveEventLoop, event: &WindowEvent) -> bool {
        use Action::*;
        let size = self.window_size().unwrap_or([1200., 800.]);
        let pos = |cursor| crate::camera::canvas_point(cursor, size);
        let point = pos(self.cursor);
        let ed = self.front.editor.as_mut().unwrap();
        let d = &mut self.front.draft;
        let old = d.look;
        let mut refresh = false;
        let action = match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = [position.x as f32, position.y as f32];
                let p = pos(self.cursor);
                if let Some(i) = ed.drag {
                    ed.channel(d, i, p[0]);
                } else if !ed.typing
                    && let Some(a) = ed.hit(p)
                    && a != ed.focus
                {
                    ed.focus = a;
                } else {
                    return true;
                }
                None
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if state.is_pressed() => {
                ed.typing = false;
                ed.hit(point)
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                ..
            } => {
                refresh = ed.drag.take().is_some();
                None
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
                    KeyCode::Escape if !key.repeat => {
                        if ed.typing {
                            ed.typing = false;
                            None
                        } else {
                            Some(Cancel)
                        }
                    }
                    KeyCode::Enter | KeyCode::NumpadEnter if !key.repeat => {
                        if ed.typing {
                            ed.typing = false;
                            ed.focus = Ok;
                            None
                        } else {
                            Some(ed.focus)
                        }
                    }
                    KeyCode::Tab => {
                        ed.typing = false;
                        let v = ed.controls();
                        let n = v
                            .iter()
                            .position(|(a, _)| *a == ed.focus)
                            .unwrap_or_default();
                        ed.focus = v[(n + 1) % v.len()].0;
                        None
                    }
                    KeyCode::Backspace if ed.typing => {
                        d.name.pop();
                        None
                    }
                    KeyCode::Delete if ed.typing => {
                        d.name.clear();
                        None
                    }
                    _ if ed.typing => {
                        if let Some(t) = &key.text {
                            for ch in t.chars().filter(|ch| !ch.is_control()) {
                                if d.name.chars().count() < 24 {
                                    d.name.push(ch);
                                }
                            }
                        }
                        None
                    }
                    KeyCode::ArrowLeft | KeyCode::ArrowRight if matches!(ed.focus, Channel(_)) => {
                        if let Channel(i) = ed.focus {
                            let n = rgb(d.look.colors[ed.color])[i] as f32;
                            ed.channel(
                                d,
                                i,
                                693. + 390. * (n + if k == KeyCode::ArrowRight { 1. } else { -1. })
                                    / 255.,
                            );
                        }
                        None
                    }
                    KeyCode::ArrowUp | KeyCode::ArrowDown if ed.saved.is_none() => {
                        Some(Difficulty(
                            (d.difficulty + if k == KeyCode::ArrowDown { 1 } else { 4 }) % 5,
                        ))
                    }
                    KeyCode::Space if !key.repeat => Some(ed.focus),
                    _ => return true,
                }
            }
            WindowEvent::Focused(false) => {
                ed.drag = None;
                return false;
            }
            WindowEvent::KeyboardInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::DroppedFile(_) => return true,
            _ => return false,
        };
        if let Some(a) = action {
            ed.focus = a;
            match a {
                Name => ed.typing = true,
                Difficulty(i) => d.difficulty = i,
                Option(i) => d.toggle(i),
                Edit => {
                    ed.saved = Some(d.look);
                    ed.focus = Color(ed.color);
                }
                Color(i) => ed.color = i,
                Style(i, delta) => {
                    ed.color = i;
                    let (v, count) = if i == 1 {
                        (&mut d.look.hair, 5)
                    } else {
                        (&mut d.look.eyes, 6)
                    };
                    *v = (*v as i8 - 1 + delta).rem_euclid(count) as u8 + 1;
                }
                Stripe => {
                    d.look.stripe = !d.look.stripe;
                    ed.color = 2;
                }
                Channel(i) => {
                    if matches!(event, WindowEvent::MouseInput { .. }) {
                        ed.drag = Some(i);
                        ed.channel(d, i, point[0]);
                    }
                }
                Reset => d.look = Appearance::default(),
                Cancel | Ok if ed.saved.is_some() => {
                    let saved = ed.saved.take().unwrap();
                    if a == Cancel {
                        d.look = saved;
                    }
                    ed.focus = Edit;
                }
                Cancel => {
                    let limited = self.front.initial_limited;
                    self.front.draft = CampaignOptions {
                        limited,
                        ..Default::default()
                    };
                    self.front.editor = None;
                    self.front.error.clear();
                    self.redraw_menu();
                    return true;
                }
                Ok => {
                    d.name = d.name.trim().to_owned();
                    if d.name.is_empty() {
                        ed.typing = true;
                        ed.focus = Name;
                        self.redraw_menu();
                        return true;
                    }
                    let options = d.clone();
                    if let Err(e) = self.set_look(options.look) {
                        self.front.error = e;
                        self.redraw_menu();
                        return true;
                    }
                    if let Err(e) = self.session.begin_campaign(options) {
                        self.fail(events, format!("Campaign {e:?}"));
                        return true;
                    }
                    self.front.editor = None;
                    self.show_room();
                    self.enter_game();
                    return true;
                }
            }
        }
        if refresh || (old != d.look && ed.drag.is_none()) {
            self.preview_look();
        }
        self.redraw_menu();
        true
    }
}

#[test]
#[ignore = "requires REMAINS_GAME"]
fn installed_creation() {
    let root = PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
    let (land, data) = remains_import::load_route(&root).unwrap();
    let mut s = GameSession::new(
        remains_sim::World::with_stats(crate::SCENARIOS[0].start, data.player_stats),
        (0, 0),
        land,
        data,
    )
    .unwrap();
    s.localize(&root, "ru").unwrap();
    let mut d = CampaignOptions {
        name: "Проверка".into(),
        difficulty: 1,
        skip: true,
        fast: true,
        random: true,
        reduced: true,
        limited: true,
        hardcore: true,
        ..Default::default()
    };
    d.look.hair = 3;
    d.look.eyes = 4;
    d.look.stripe = true;
    d.look.colors[0] = 0xbc9160;
    let mut ed = Editor {
        saved: None,
        color: 0,
        focus: Action::Difficulty(1),
        typing: false,
        drag: None,
        preview: Player::preview(&root, d.look).unwrap(),
    };
    let mut canvas = Canvas::new().unwrap();
    for file in ["creation", "appearance"] {
        canvas.title_background(s.materials.ui.as_ref().unwrap());
        ed.paint(&mut canvas, s.materials.ui.as_ref().unwrap(), &d, "");
        if let Some(dir) = std::env::var_os("PIP_DUMP") {
            std::fs::write(
                PathBuf::from(dir).join(format!("{file}.raw")),
                canvas.rgba(),
            )
            .unwrap();
        }
        ed.saved = Some(d.look);
    }
    s.begin_campaign(d.clone()).unwrap();
    assert_eq!(s.room, (remains_import::CAMP_X, 0));
    assert!(s.combat.powers.perk("levitation") > 0);
    assert_eq!(s.equipped_weapon_id().as_deref(), Some("r32"));
    assert_eq!(s.quantity("screwdriver").unwrap(), 1);
    assert_eq!(s.max_hp(), 150.);
    s.reward(3000.).unwrap();
    assert_eq!(s.combat.powers.level, 2);
    assert_eq!(s.max_hp(), 175.);
    assert_eq!(s.combat.powers.points, 0);
    assert_eq!(s.combat.powers.perk_points, 0);
    let mut loaded = s.reload_campaign(&root).unwrap();
    assert_eq!(loaded.options, d);
    assert_eq!(loaded.room, s.room);
    assert_eq!(loaded.max_hp(), 175.);
    loaded.combat.player_hp = 0.;
    loaded.return_to_checkpoint().unwrap();
    assert!(loaded.combat.defeated());
    assert!(loaded.reload_campaign(&root).is_err());
}
