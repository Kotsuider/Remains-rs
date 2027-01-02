//! Presentation adapter for the available PipBuck pages. Geometry lives in the SWF.
pub(crate) mod files;
mod hud;
pub(crate) mod info;
pub(crate) mod items;
mod status;
use crate::session::GameSession;
use remains_import::player::ui_skins::{Canvas, HEIGHT, WIDTH};
use remains_logic::{Result, Runtime, V};

fn localized<T>(c: &Runtime, pip: &V, run: impl FnOnce() -> Result<T>) -> Result<T> {
    let res = c.class("Res");
    let previous = c.get(res.clone(), "d")?;
    c.set(res.clone(), "d", c.get(pip.clone(), "$language")?)?;
    let result = run();
    c.set(res, "d", previous)?;
    result
}
fn row_mouse(c: &Runtime, row: &V, kind: &str) -> Result<()> {
    // The SWF background is the hit target. The constructor listens on the parent row.
    let target = c.get(row.clone(), "back")?;
    mouse(c, target, kind)
}
fn mouse(c: &Runtime, target: V, kind: &str) -> Result<()> {
    let mut event = c.get(target.clone(), "$mouse")?;
    if !c.truth(event.clone()) {
        event = c.set(target.clone(), "$mouse", c.instance("MouseEvent"))?;
        c.set(event.clone(), "bubbles", true.into())?;
    }
    c.emit(target, kind, event)
}
// PipPage rows use a named background and an ID text field, including rows
// created dynamically. Only rows with live listeners take part in hit testing.
fn control_action(c: &Runtime, node: &V, root: &V) -> Result<Option<String>> {
    if let V::S(name) = c.get(node.clone(), "name")? {
        if let Some(n) = name
            .strip_prefix("but")
            .and_then(|v| v.parse::<usize>().ok())
            && c.truth(c.call(node.clone(), "hasEventListener", vec!["click".into()])?)
        {
            return Ok(Some(if c.get(node.clone(), "parent")? == *root {
                name.clone()
            } else {
                format!("tab{n}")
            }));
        }
        if matches!(name.as_str(), "butOk" | "butDef")
            && c.truth(c.call(node.clone(), "hasEventListener", vec!["click".into()])?)
        {
            return Ok(Some(name));
        }
        if matches!(name.as_str(), "key1" | "key2")
            && let Ok(parent) = c.get(node.clone(), "parent")
            && c.truth(c.call(parent.clone(), "hasEventListener", vec!["click".into()])?)
        {
            let row = row_id(c, &parent)?;
            if !row.is_empty() {
                return Ok(Some(format!("{name}:{row}")));
            }
        }
    }
    if c.get(node.clone(), "name")? != "back".into() {
        return Ok(None);
    }
    let row = c.get(node.clone(), "parent")?;
    if !matches!(row, V::Id(_)) || !matches!(c.get(row.clone(), "id")?, V::Id(_)) {
        return Ok(None);
    }
    for kind in ["click", "mouseOver"] {
        if c.truth(c.call(row.clone(), "hasEventListener", vec![kind.into()])?) {
            return Ok(Some(row_id(c, &row)?));
        }
    }
    Ok(None)
}
fn row_id(c: &Runtime, row: &V) -> Result<String> {
    Ok(c.text(c.get(c.get(row.clone(), "id")?, "text")?))
}
fn plain_html(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '<' => {
                let mut tag = String::new();
                while let Some(c) = chars.peek().copied() {
                    chars.next();
                    if c == '>' {
                        break;
                    }
                    tag.push(c);
                }
                if tag.trim_start().to_ascii_lowercase().starts_with("br") {
                    out.push('\n');
                }
            }
            '&' => {
                let mut entity = String::new();
                while let Some(c) = chars.peek().copied() {
                    if c == ';' {
                        chars.next();
                        break;
                    }
                    if c == '<' {
                        break;
                    }
                    chars.next();
                    entity.push(c);
                }
                match entity.as_str() {
                    "amp" => out.push('&'),
                    "lt" => out.push('<'),
                    "gt" => out.push('>'),
                    "quot" => out.push('"'),
                    "apos" => out.push('\''),
                    "nbsp" => out.push(' '),
                    _ => {
                        out.push('&');
                        out.push_str(&entity);
                        out.push(';');
                    }
                }
            }
            _ => out.push(ch),
        }
    }
    out
}
#[derive(PartialEq)]
struct Tooltip {
    x: i32,
    y: i32,
    lines: Vec<(String, String)>,
}

fn hud_interaction(s: &GameSession, alpha: f64) -> Result<(String, Option<Tooltip>)> {
    let (prompt, preview) = s.interaction_view()?;
    let grab = if s.settings.hint_tele {
        s.key_caption("keyTele")
    } else {
        ""
    };
    let tip = preview.map(|p| {
        let [x, y] = s.camera.anchor(p.anchor, alpha, s.viewport);
        Tooltip {
            x: x.round() as i32,
            y: y.round() as i32 + 8,
            lines: remains_ui::Labels(s.materials.ui.as_ref().map(|ui| &ui.labels)).tooltip(
                &p,
                &s.land[&s.room].grid.1.devices[p.id.slot].id,
                s.key_caption("keyAction"),
                grab,
            ),
        }
    });
    Ok((prompt, tip))
}

pub struct PipBuck {
    pub debug_keys: bool,
    pub show_favorites: bool,
    pub files: Option<files::Files>,
    pub canvas: Canvas,
    pub nav: remains_ui::panels::Navigation,
    pub dirty: bool,
    hud_state: Option<hud::Snapshot>,
    info_revision: Option<(remains_import::Coord, u32)>,
    reload: bool,
    reset_tab: bool,
    focus: Option<(V, String)>,
}
fn visible(c: &Runtime, node: &V, key: &str, on: bool) -> Result<()> {
    c.set(c.get(node.clone(), key)?, "visible", on.into())?;
    Ok(())
}
fn text(c: &Runtime, node: &V, key: &str, label: &str) -> Result<()> {
    c.set(c.get(node.clone(), key)?, "text", label.into())?;
    Ok(())
}
impl PipBuck {
    pub fn new() -> std::result::Result<Self, String> {
        Ok(Self {
            files: None,
            canvas: Canvas::new().map_err(|e| e.to_string())?,
            debug_keys: false,
            show_favorites: false,
            nav: remains_ui::panels::Navigation::new(5),
            dirty: true,
            hud_state: None,
            info_revision: None,
            reload: true,
            reset_tab: true,
            focus: None,
        })
    }
    #[cfg(test)]
    pub(crate) fn hud_ap(&self, s: &GameSession) -> (f64, f64) {
        let hud = self.snapshot(s, 1.).unwrap();
        (hud.ap, hud.remaining)
    }
    pub fn hit(&self, pos: [f32; 2], size: [f32; 2]) -> String {
        let [x, y] = crate::camera::canvas_point(pos, size);
        self.canvas.hit(x, y).unwrap_or_default().into()
    }
    pub fn navigate(&mut self, page: i32) {
        self.files = None;
        self.nav = remains_ui::panels::Navigation::new(page);
        self.focus = None;
        self.reset_tab = true;
        self.reload = true;
        self.dirty = true;
    }
    pub fn click_button(&mut self, s: &GameSession, action: &str) -> Result<bool> {
        let c = &s.logic.rt;
        let world = s.logic.world.clone();
        let pip = c.get(world.clone(), "pip")?;
        let root = c.get(pip.clone(), "vis")?;
        let target = if action == "but0" {
            c.get(root.clone(), action)?
        } else if let Some(target) = self.canvas.target(action) {
            target
        } else {
            return Ok(false);
        };
        if c.get(target.clone(), "visible")? == V::B(false)
            || c.get(target.clone(), "mouseEnabled")? == V::B(false)
            || !c.truth(c.call(target.clone(), "hasEventListener", vec!["click".into()])?)
        {
            return Ok(false);
        }
        let parent = c.get(target.clone(), "parent")?;
        let tab = parent != root;
        if tab && c.get(c.get(pip.clone(), "currentPage")?, "vis")? != parent {
            return Ok(false);
        }
        // refresh() supplies the indicators from the live session after dispatch.
        // Settings subpage actions need the normal (light=false) state machine.
        let light = c.get(pip.clone(), "light")?;
        let dim = self.nav.page != 5 || !tab;
        if dim {
            c.set(pip.clone(), "light", true.into())?;
        }
        let result = localized(c, &pip, || mouse(c, target, "click"));
        if dim {
            c.set(pip.clone(), "light", light)?;
        }
        result?;
        if c.truth(c.get(pip.clone(), "$close")?) {
            c.set(pip, "$close", false.into())?;
            return Ok(true);
        }
        if action != "but0"
            && !c.truth(c.get(c.get(world.clone(), "ctr")?, "setkeyOn")?)
            && (tab || !c.truth(c.get(c.get(world, "gg")?, "pipOff")?))
        {
            let page = c.num(c.get(pip, "page")?) as i32;
            self.navigate(page);
            if tab {
                // page2Click has already populated the selected subpage.
                self.reload = false;
                self.reset_tab = false;
            }
        }
        Ok(false)
    }

    pub fn toggle(&mut self, s: &mut GameSession, id: &str) -> Result<bool> {
        if self.nav.page != 5 || id.is_empty() {
            return Ok(false);
        }
        let (row, check, visible, selected, pip, stage) = {
            let c = &s.logic.rt;
            let world = s.logic.world.clone();
            let pip = c.get(world.clone(), "pip")?;
            // A click can arrive after a page change but before the next paint.
            if self.reload || c.truth(c.get(c.get(world.clone(), "ctr")?, "setkeyOn")?) {
                return Ok(false);
            }
            let Some(target) = self.canvas.target(id) else {
                return Ok(false);
            };
            let row = c.get(target.clone(), "parent")?;
            if c.get(row.clone(), "back")? != target
                || !c.truth(c.get(row.clone(), "visible")?)
                || row_id(c, &row)? != id
            {
                return Ok(false);
            }
            let check = c.get(row.clone(), "check")?;
            let visible = c.truth(c.get(check.clone(), "visible")?);
            let selected = visible && !c.truth(c.get(check.clone(), "selected")?);
            let stage = c.get(world, "swfStage")?;
            (row, check, visible, selected, pip, stage)
        };
        self.dirty = true;
        if visible {
            s.logic.rt.set(check, "selected", selected.into())?;
            s.apply_toggle(id, selected)?;
            self.reload = true;
            return Ok(false);
        }
        {
            let c = &s.logic.rt;
            if id == "fullscreen" {
                c.set(stage.clone(), "displayState", "normal".into())?;
            }
            localized(c, &pip, || row_mouse(c, &row, "click"))?;
        }
        self.nav.hover.clear();
        Ok(id == "fullscreen"
            && s.logic.rt.get(stage, "displayState")? == "fullScreenInteractive".into())
    }
    pub fn click_key(&mut self, s: &GameSession, action: &str) -> Result<()> {
        if self.nav.page != 5 {
            return Ok(());
        }
        let c = &s.logic.rt;
        let pip = c.get(s.logic.world.clone(), "pip")?;
        let Some(target) = self.canvas.target(action) else {
            return Ok(());
        };
        if c.get(target.clone(), "visible")? == V::B(false) {
            return Ok(());
        }
        localized(c, &pip, || mouse(c, target.clone(), "click"))?;
        self.dirty = true;
        Ok(())
    }
    pub fn slider_at(&self, pos: [f32; 2], size: [f32; 2]) -> Option<(String, f32)> {
        let [x, y] = crate::camera::canvas_point(pos, size);
        self.canvas.slider_at(x, y)
    }
    pub fn slider_value(&self, id: &str, pos: [f32; 2], size: [f32; 2]) -> Option<f32> {
        let [x, _] = crate::camera::canvas_point(pos, size);
        self.canvas.slider_value(id, x)
    }
    pub fn scroll_page(&mut self, s: &GameSession, delta: i32) -> Result<()> {
        if let Some(files) = &mut self.files {
            files.scroll(delta);
            self.nav.hover.clear();
            self.dirty = true;
            return Ok(());
        }
        if self.nav.page != 5 {
            return Ok(());
        }
        let c = &s.logic.rt;
        let pip = c.get(s.logic.world.clone(), "pip")?;
        let page = c.get(c.get(pip, "pages")?, "5")?;
        let vis = c.get(page.clone(), "vis")?;
        let bar = c.get(vis, "scBar")?;
        if !c.truth(c.get(bar.clone(), "visible")?) {
            return Ok(());
        }
        let current = c.num(c.get(bar.clone(), "scrollPosition")?);
        let min = c.num(c.get(bar.clone(), "minScrollPosition")?);
        let max = c.num(c.get(bar.clone(), "maxScrollPosition")?);
        let next = (current + f64::from(delta)).clamp(min, max);
        if next == current {
            return Ok(());
        }
        c.set(bar, "scrollPosition", next.into())?;
        c.call(page, "setStatItems", vec![next.into()])?;
        self.nav.hover.clear();
        self.dirty = true;
        Ok(())
    }
    fn paint_hud(&mut self, s: &GameSession, view: hud::Snapshot, alpha: f64) -> Result<()> {
        let ui = s.materials.ui.as_ref().unwrap();
        let c = &s.logic.rt;
        let gui = &s.logic.gui;
        let root = c.get(gui.clone(), "vis")?;
        remains_logic::resize_hud(c, gui.clone(), WIDTH as i32, HEIGHT as i32)?;
        c.set(gui.clone(), "active", true.into())?;
        c.set(root.clone(), "visible", true.into())?;
        let hud = &view.visibility;
        let expanded = hud.expanded();
        for part in &ui.clips[&ui.roots["visualGUI"]] {
            if !part.name.is_empty() {
                visible(c, &root, &part.name, hud.visible(&part.name))?;
            }
        }
        if expanded {
            let fav = c.get(root.clone(), "fav")?;
            for i in 1..=32 {
                let row = c.get(fav.clone(), &format!("s{i}"))?;
                if !c.truth(row.clone()) {
                    continue;
                }
                let stack = view.favorites.get(i - 1).and_then(Option::as_ref);
                c.set(row.clone(), "visible", stack.is_some().into())?;
                if let Some(stack) = stack {
                    text(c, &row, "nazv", &stack.name)?;
                    text(c, &row, "fav", &i.to_string())?;
                    text(c, &row, "ammo", &stack.amount)?;
                }
            }
            let pon = c.get(c.get(root.clone(), "status")?, "pon")?;
            for (part, stage) in ["head", "tors", "legs", "blood", "magic", "armor"]
                .into_iter()
                .zip(view.stages)
            {
                c.call(
                    c.get(pon.clone(), part)?,
                    "gotoAndStop",
                    vec![((stage + 1) as u32).into()],
                )?;
            }
        }
        for (i, &(frame, ref amount)) in view.effects.iter().enumerate() {
            let slot = c.get(root.clone(), &format!("eff{i}"))?;
            if !c.truth(slot.clone()) {
                continue;
            }
            c.set(slot.clone(), "visible", true.into())?;
            c.set(slot.clone(), "alpha", 1.into())?;
            text(c, &slot, "txt", amount)?;
            c.call(c.get(slot, "vis")?, "gotoAndStop", vec![frame.into()])?;
        }
        let mess = c.get(root.clone(), "mess")?;
        c.set(mess.clone(), "alpha", 1.into())?;
        text(c, &mess, "mess", &view.hint)?;
        view.draw_bars(c, &root, gui)?;
        text(c, &c.get(root.clone(), "toptext")?, "txt", &view.status)?;
        text(c, &c.get(root.clone(), "info")?, "infoText", &view.messages)?;
        if let Some(w) = &view.weapon {
            text(c, gui, "weapon", &w.name)?;
            text(c, gui, "holder", &w.counter)?;
            text(c, gui, "ammo", &w.ammo)?;
            c.set(
                c.get(root.clone(), "textWeapon")?,
                "x",
                (20. + self.canvas.weapon_width(ui, &w.name)).into(),
            )?;
        }
        if let Some((line, portrait)) = &view.dialogue {
            let dial = c.get(root.clone(), "dial")?;
            c.set(dial.clone(), "alpha", 1.into())?;
            text(c, &dial, "txt", line)?;
            visible(c, &dial, "portret", !portrait.is_empty())?;
            c.set(
                c.get(dial, "portret")?,
                "currentFrame",
                portrait.as_str().into(),
            )?;
        }
        self.canvas.render_hud(ui, c, root)?;
        for f in s.floaters.current(s.room) {
            let [cx, cy] = s.camera.anchor([f.x, f.y], alpha, s.viewport);
            self.canvas
                .overlay_text(cx, cy, &f.text, f.color, f.draw_alpha(), f.scale);
        }
        if let Some(t) = &view.tip {
            self.canvas.tooltip(t.x, t.y, &t.lines);
        }
        self.hud_state = Some(view);
        Ok(())
    }

    pub fn refresh_if_changed(&mut self, s: &GameSession, alpha: f64) -> Result<bool> {
        let view = if s.inventory.open {
            None
        } else {
            Some(self.snapshot(s, alpha)?)
        };
        let current =
            (s.inventory.open && self.nav.page == 3).then_some((s.room, s.route.revision));
        if current != self.info_revision {
            if current.map(|v| v.0) != self.info_revision.map(|v| v.0) {
                self.nav.pan = [0, 0];
            }
            self.info_revision = current;
            self.dirty = true;
        }
        if !self.dirty && self.hud_state == view {
            return Ok(false);
        }
        self.paint(s, view, alpha)?;
        Ok(true)
    }
    #[cfg(test)]
    pub fn refresh(&mut self, s: &GameSession) -> Result<()> {
        self.dirty = true;
        self.refresh_if_changed(s, 1.).map(|_| ())
    }
    fn paint(&mut self, s: &GameSession, view: Option<hud::Snapshot>, alpha: f64) -> Result<()> {
        let ui = s
            .materials
            .ui
            .as_ref()
            .ok_or_else(|| remains_logic::Flow::Unbound("pfe.swf".into()))?;
        let c = &s.logic.rt;
        let w = &s.logic.world;
        let pip = c.get(w.clone(), "pip")?;
        let root = c.get(pip.clone(), "vis")?;
        c.set(root.clone(), "visible", s.inventory.open.into())?;
        self.dirty = false;
        if let Some(view) = view {
            self.files = None;
            self.focus = None;
            self.reload = true;
            return self.paint_hud(s, view, alpha);
        }
        self.hud_state = None;
        let labels = &ui.labels;
        let label = |key: &str| labels.get(key).map_or("", String::as_str);
        let caption = |key: &str| label(&format!("pip.{key}"));
        let button =
            |node: &V, key: &str, title: &str, enabled: bool, active: bool| -> Result<()> {
                let but = c.get(node.clone(), key)?;
                c.set(but.clone(), "mouseEnabled", enabled.into())?;
                let hover = enabled && self.canvas.target(&self.nav.hover) == Some(but.clone());
                let field = c.get(but, "text")?;
                c.set(field.clone(), "text", title.into())?;
                c.set(field.clone(), "$dim", (!enabled && !active).into())?;
                c.set(field, "$active", hover.into())?;
                Ok(())
            };
        let items = c.get(s.logic.invent.clone(), "items")?;
        let count = |id: &str| -> Result<u32> {
            let item = c.get(items.clone(), id)?;
            Ok(if c.truth(item.clone()) {
                c.num(c.get(item, "kol")?) as u32
            } else {
                0
            })
        };
        let money = count("money")?;
        let hard = c.truth(c.get(s.logic.world.clone(), "hardInv")?);
        let indicators = c.get(pip.clone(), "ritems")?;
        visible(c, &root, "pr", true)?;
        let pers = c.get(s.logic.player.clone(), "pers")?;
        for i in 0..15 {
            let row = c.get(indicators.clone(), &i.to_string())?;
            let value = match i {
                0 => format!("{:.0} / {:.0}", s.combat.player_hp, s.max_hp()),
                1..=4 => format!(
                    "{:.0}%",
                    s.combat.health.parts[i - 1] * 100. / s.combat.health.organ_max
                ),
                5 => format!(
                    "{:.0} / {:.0}",
                    s.combat.powers.mana,
                    crate::powers::MAX_MANA
                ),
                7 => s
                    .logic
                    .armory
                    .borrow()
                    .active()
                    .map(|w| format!("{:.0}%", 100. * w.hp / w.max_hp))
                    .unwrap_or_default(),
                8 => match &s.inventory.armor {
                    Some((_, a)) => s.armor_status(a)?.percent(),
                    None => String::new(),
                },
                9 => money.to_string(),
                10..=14 if hard => {
                    let (field, max) = [
                        ("massW", "maxmW"),
                        ("massM", "maxmM"),
                        ("1", "maxm1"),
                        ("2", "maxm2"),
                        ("3", "maxm3"),
                    ][i - 10];
                    let src = if i < 12 {
                        s.logic.invent.clone()
                    } else {
                        c.get(s.logic.invent.clone(), "mass")?
                    };
                    format!(
                        "{:.0} / {:.0}",
                        c.num(c.get(src, field)?).max(0.),
                        c.num(c.get(pers.clone(), max)?)
                    )
                }
                _ => String::new(),
            };
            c.set(row.clone(), "visible", (!value.is_empty()).into())?;
            text(c, &row, "txt", &value)?;
            c.set(c.get(row, "txt")?, "$active", (i == 9).into())?;
        }
        for key in ["butHelp", "butMass", "pipError", "but4"] {
            visible(c, &root, key, false)?;
        }
        for n in 0..=c.num(c.get(pip.clone(), "kolPages")?) as i32 {
            let name = format!("but{n}");
            let enabled = c.truth(c.call(
                c.get(root.clone(), &name)?,
                "hasEventListener",
                vec!["click".into()],
            )?);
            let selected = n == self.nav.page;
            let clip = c.get(root.clone(), &name)?;
            c.call(
                clip,
                "gotoAndStop",
                vec![if selected { 2.into() } else { 1.into() }],
            )?;
            button(
                &root,
                &name,
                caption(&format!("main{n}")),
                enabled,
                n == self.nav.page,
            )?;
        }
        // Status and vendor use the SWF inventory list until their own
        // layouts are bound. Keep AS3 page transitions on the real clip.
        let layout = if matches!(self.nav.page, 1 | 3 | 6) {
            2
        } else {
            self.nav.page
        };
        let pages = c.get(pip.clone(), "pages")?;
        for n in [2, 5, 8] {
            visible(
                c,
                &c.get(pages.clone(), &n.to_string())?,
                "vis",
                n == layout,
            )?;
        }
        let page = c.get(pages, &layout.to_string())?;
        if c.get(pip.clone(), "currentPage")? != page {
            c.set(pip.clone(), "page", layout.into())?;
            c.set(pip.clone(), "currentPage", page.clone())?;
            c.call(pip.clone(), "setButtons", vec![])?;
        }
        let vis = c.get(page.clone(), "vis")?;
        let rows = c.get(page.clone(), "statArr")?;
        c.set(c.get(page.clone(), "statHead")?, "visible", false.into())?;
        for key in ["ico", "scText", "emptytext"] {
            visible(c, &vis, key, false)?;
        }
        if self.nav.page != 5 {
            for key in ["scBar", "butOk", "butDef"] {
                visible(c, &vis, key, false)?;
            }
        }
        if self.nav.page != 5 {
            for i in 0..c.num(c.get(rows.clone(), "length")?) as usize {
                visible(c, &rows, &i.to_string(), false)?;
            }
        }
        let title = caption(&format!("main{}", self.nav.page));
        text(c, &c.get(root.clone(), "toptext")?, "txt", title)?;
        let mut inventory_targets = Vec::new();
        let mut equipped_row = None;
        button(&root, "but1", caption("main1"), true, self.nav.page == 1)?;
        inventory_targets.push((c.get(root.clone(), "but1")?, "but1".into()));
        button(&root, "but3", caption("main3"), true, self.nav.page == 3)?;
        inventory_targets.push((c.get(root.clone(), "but3")?, "but3".into()));
        if s.inventory.trading {
            visible(c, &root, "but4", true)?;
            button(&root, "but4", caption("main4"), true, self.nav.page == 6)?;
            inventory_targets.push((c.get(root.clone(), "but4")?, "but4".into()));
        }
        if layout == 2 {
            for i in 1..=5 {
                visible(c, &vis, &format!("but{i}"), self.nav.page == 2)?;
            }
        }
        if self.nav.page == 2 {
            for i in 1..=5 {
                let active = s.inventory.category == i;
                let tab = c.get(vis.clone(), &format!("but{i}"))?;
                c.call(
                    tab.clone(),
                    "gotoAndStop",
                    vec![if active { 2.into() } else { 1.into() }],
                )?;
                inventory_targets.push((tab, format!("category/{i}")));
                button(
                    &vis,
                    &format!("but{i}"),
                    caption(&format!("inv{i}")),
                    true,
                    active,
                )?;
            }
        }
        match self.nav.page {
            1 | 3 | 6 => {
                let trade = self.nav.page == 6;
                let journal = self.nav.page == 3;
                let tabs: &[&str] = if journal {
                    &[
                        caption("info2"),
                        caption("info4"),
                        caption("info1"),
                        caption("info3"),
                    ]
                } else if trade {
                    &[caption("vend1"), caption("vend2"), caption("vend3")]
                } else {
                    &[caption("stat1"), caption("stat2"), caption("stat3")]
                };
                for (i, name) in tabs.iter().enumerate() {
                    let key = format!("but{}", i + 1);
                    let tab = c.get(vis.clone(), &key)?;
                    let on = i == self.nav.sheet as usize;
                    visible(c, &vis, &key, true)?;
                    button(&vis, &key, name, true, on)?;
                    c.call(
                        tab.clone(),
                        "gotoAndStop",
                        vec![if on { 2.into() } else { 1.into() }],
                    )?;
                    inventory_targets.push((tab, format!("sheet/{i}")));
                }
                let p = &s.combat.powers;
                let mut entries: Vec<(String, String, String, String)> = Vec::new();
                let mut footer = format!(
                    "{} {}     {} {}     {} {}",
                    caption("level"),
                    p.level,
                    caption("skillpoint"),
                    p.points,
                    caption("perkpoint"),
                    p.perk_points
                );
                let mut detail = String::new();
                if journal {
                    let (list, description) = info::entries(s, &mut self.nav);
                    detail = description;
                    footer = tabs[self.nav.sheet as usize].to_owned();
                    if self.nav.sheet != 2 {
                        footer.push_str(&format!(" — {}", list.len()));
                    }
                    entries.extend(
                        list.into_iter()
                            .map(|e| (e.title, String::new(), e.status, e.action)),
                    );
                    if !self.nav.selected.is_empty() {
                        equipped_row = Some(self.nav.selected.clone());
                    }
                } else if trade {
                    footer = format!("{}: {money}     {}", caption("caps"), s.inventory.feedback);
                    for offer in s.offers(self.nav.sheet)? {
                        let id = &offer.id;
                        let name = ["item", "weapon", "armor"]
                            .iter()
                            .find_map(|g| labels.get(&format!("{g}.{id}")))
                            .unwrap_or(id);
                        let amount = if self.nav.sheet == 1 {
                            format!("×{} / {}", offer.count, count(id)?)
                        } else {
                            offer.count.to_string()
                        };
                        entries.push((
                            name.clone(),
                            amount,
                            format!("{} {}", offer.price, caption("caps")),
                            format!("trade/{id}"),
                        ));
                    }
                    if entries.is_empty() {
                        detail = match self.nav.sheet {
                            0 => label("client.stock"),
                            1 => label("client.sell"),
                            _ => label("client.repair"),
                        }
                        .into();
                    }
                } else if self.nav.sheet == 0 {
                    let xp = s.experience();
                    let mut treatment = |key: &str| -> Result<String> {
                        let Some((id, _)) = s.treatment(key)? else {
                            return Ok(String::new());
                        };
                        let action = format!("treat/{key}");
                        if action == self.nav.hover {
                            detail = format!("{} × {}", s.item_name(id), s.quantity(id)?);
                        }
                        Ok(action)
                    };
                    for (key, value) in [
                        ("name", s.options.name.clone()),
                        (
                            "diff",
                            label(&format!("gui.dif{}", s.options.difficulty)).to_owned(),
                        ),
                        ("level", p.level.to_string()),
                        (
                            "expa",
                            format!("{} / {}", xp.current as u32, xp.next as u32),
                        ),
                        (
                            "hp",
                            format!("{:.0} / {:.0}", s.combat.player_hp, s.max_hp()),
                        ),
                        (
                            "mana",
                            format!("{:.0} / {:.0}", p.mana, crate::powers::MAX_MANA),
                        ),
                        (
                            "od",
                            format!("{:.0} / {}", p.ap, s.ap_limit()),
                        ),
                        ("caps", money.to_string()),
                        ("rad", format!("{:.1}", s.combat.health.rad)),
                        ("cut", format!("{:.1}", s.combat.health.cut)),
                        ("poison", format!("{:.1}", s.combat.health.poison)),
                        ("healhp", format!("+{:.1}", s.combat.health.pending)),
                    ] {
                        entries.push((caption(key).into(), String::new(), value, treatment(key)?));
                    }
                    for (i, name) in crate::health::PART_LABELS.iter().enumerate() {
                        let h = s.combat.health;
                        let st = h.stage(i);
                        entries.push((
                            caption(name).to_owned(),
                            format!("{:.0}%", h.parts[i] / 2.),
                            if st > 0 {
                                format!("{} {st}", label("client.injury"))
                            } else {
                                String::new()
                            },
                            treatment(name)?,
                        ));
                    }
                } else if self.nav.sheet == 1 {
                    (entries, detail) = status::progression(s, false, &self.nav.hover);
                } else {
                    (entries, detail) = status::progression(s, true, &self.nav.hover);
                }
                let pages = entries.len().div_ceil(18).max(1);
                self.nav.offset = self.nav.offset.min(pages - 1);
                if pages > 1 {
                    footer.push_str(&format!("    {}/{}", self.nav.offset + 1, pages));
                }
                text(c, &vis, "bottext", &footer)?;
                text(
                    c,
                    &vis,
                    "nazv",
                    if journal {
                        tabs[self.nav.sheet as usize]
                    } else if trade {
                        label("client.vendor")
                    } else {
                        caption("main1")
                    },
                )?;
                let ico = c.get(vis.clone(), "ico")?;
                c.set(c.get(vis.clone(), "info")?, "y", c.get(ico, "y")?)?;
                text(c, &vis, "info", &detail)?;
                for (i, (name, n, val, action)) in entries
                    .iter()
                    .skip(18 * self.nav.offset)
                    .take(18)
                    .enumerate()
                {
                    let row = c.get(rows.clone(), &i.to_string())?;
                    c.set(row.clone(), "visible", true.into())?;
                    for key in ["id", "rid", "cat", "trol"] {
                        visible(c, &row, key, false)?;
                    }
                    let hover = !action.is_empty() && *action == self.nav.hover;
                    visible(c, &row, "ramka", hover)?;
                    for (key, value) in [
                        ("nazv", name.as_str()),
                        ("hp", n.as_str()),
                        ("ammotip", val.as_str()),
                        ("fav", ""),
                        ("ammo", ""),
                        ("mass", ""),
                    ] {
                        text(c, &row, key, value)?;
                    }
                    c.set(c.get(row.clone(), "nazv")?, "$active", hover.into())?;
                    inventory_targets.push((c.get(row, "back")?, action.clone()));
                }
            }
            5 => {
                let pip = c.get(w.clone(), "pip")?;
                localized(c, &pip, || {
                    if self.reload {
                        if self.reset_tab || c.num(c.get(page.clone(), "page2")?) != 6. {
                            self.reset_tab = false;
                            c.set(page.clone(), "page2", 3.into())?;
                        }
                        c.call(page.clone(), "updateLang", vec![])?;
                        c.call(page.clone(), "setStatus", vec![])?;
                        self.reload = false;
                    }
                    let page2 = c.num(c.get(page.clone(), "page2")?) as i32;
                    let keys = page2 == 4;
                    let log = page2 == 5;
                    for i in 1..=5 {
                        let key = format!("but{i}");
                        let field = c.get(c.get(vis.clone(), &key)?, "text")?;
                        let title = c.text(c.get(field, "text")?);
                        button(&vis, &key, &title, true, false)?;
                    }
                    if matches!(page2, 1 | 2)
                        && let Some(files) = &mut self.files
                    {
                        let top = c.get(root.clone(), "toptext")?;
                        text(
                            c,
                            &top,
                            "txt",
                            caption(if page2 == 1 { "infoload" } else { "infosave" }),
                        )?;
                        files.paint(s, &page, &self.nav.hover, &mut inventory_targets)?;
                        return text(c, &vis, "bottext", "");
                    }
                    let mut focus = None;
                    for i in 0..c.num(c.get(rows.clone(), "length")?) as usize {
                        let row = c.get(rows.clone(), &i.to_string())?;
                        if !c.truth(c.get(row.clone(), "visible")?) {
                            continue;
                        }
                        let id = row_id(c, &row)?;
                        let hover = self.nav.hover == id;
                        let volume = matches!(id.as_str(), "opt1_1" | "opt1_2" | "opt1_3");
                        let enabled = volume
                            || keys
                            || c.truth(c.get(c.get(row.clone(), "check")?, "visible")?)
                            || matches!(id.as_str(), "fullscreen" | "autotake");
                        let title = c.get(row.clone(), "nazv")?;
                        c.set(title.clone(), "$dim", (!enabled).into())?;
                        c.set(title, "$active", hover.into())?;
                        visible(c, &row, "ramka", hover)?;
                        visible(c, &row, "scr", volume)?;
                        visible(c, &row, "numb", volume)?;
                        if volume {
                            let amount = (s.settings.volume(&id).unwrap_or(0.) * 100.).round();
                            c.set(c.get(row.clone(), "scr")?, "scrollPosition", amount.into())?;
                            text(c, &row, "numb", &amount.to_string())?;
                        }
                        if keys {
                            visible(c, &row, "key1", true)?;
                            visible(c, &row, "key2", true)?;
                        }
                        if hover {
                            focus = Some(row);
                        }
                    }
                    text(c, &vis, "nazv", "")?;
                    if keys {
                        let top = c.get(root.clone(), "toptext")?;
                        let txt = c.get(top, "txt")?;
                        let raw = c.text(c.get(txt.clone(), "htmlText")?);
                        c.set(txt.clone(), "text", plain_html(&raw).into())?;
                        visible(c, &root, "toptext", true)?;
                    }
                    if let Some(row) = focus {
                        let current = (row.clone(), row_id(c, &row)?);
                        if self.focus.as_ref() != Some(&current) {
                            if let Some((old, _)) = self.focus.take() {
                                row_mouse(c, &old, "mouseOut")?;
                            }
                            row_mouse(c, &row, "mouseOver")?;
                            self.focus = Some(current);
                        }
                        if keys || log {
                            text(c, &vis, "info", "")?;
                        } else {
                            let raw = c.text(c.get(c.get(vis.clone(), "info")?, "htmlText")?);
                            let info = raw
                                .replace("@1", "F6")
                                .replace("<br>", "\n")
                                .replace("<span class='yel'>", "")
                                .replace("</span>", "")
                                .split_inclusive('.')
                                .filter(|s| !s.contains("@2"))
                                .collect::<String>();
                            text(c, &vis, "info", &info)?;
                        }
                    } else {
                        if let Some((old, _)) = self.focus.take() {
                            row_mouse(c, &old, "mouseOut")?;
                        }
                        text(c, &vis, "info", "")?;
                    }
                    if log
                        && let Ok(info) = c.get(page.clone(), "info")
                        && matches!(info, V::Id(_))
                    {
                        let raw = c.text(c.get(info.clone(), "htmlText")?);
                        let plain = plain_html(&raw);
                        c.set(info.clone(), "text", plain.into())?;
                        c.set(info, "visible", true.into())?;
                    }
                    text(c, &vis, "bottext", "")
                })?;
            }
            2 => {
                let category = caption(&format!("inv{}", s.inventory.category));
                text(
                    c,
                    &vis,
                    "nazv",
                    if category.is_empty() { title } else { category },
                )?;
                let mut footer = format!("{}: {money}", caption("caps"));
                let category = s.inventory.category;
                if s.inventory.pages > 1 {
                    footer.push_str(&format!(
                        "    {}/{}",
                        s.inventory.page + 1,
                        s.inventory.pages
                    ));
                }
                if hard {
                    let pers = c.get(s.logic.player.clone(), "pers")?;
                    let fields: &[(&str, &str, &str)] = match category {
                        1 => &[
                            ("allweap", "massW", "maxmW"),
                            ("allmagic", "massM", "maxmM"),
                        ],
                        3 => &[("allmass1", "1", "maxm1")],
                        4 => &[("allmass3", "3", "maxm3")],
                        5 => &[("allmass2", "2", "maxm2")],
                        _ => &[],
                    };
                    for &(key, field, max) in fields {
                        let src = if category == 1 {
                            s.logic.invent.clone()
                        } else {
                            c.get(s.logic.invent.clone(), "mass")?
                        };
                        let mass = c.num(c.get(src, field)?).max(0.);
                        let limit = c.num(c.get(pers.clone(), max)?);
                        footer.push_str(&format!("    {} {mass:.1}/{limit:.0}", caption(key)));
                    }
                }
                if !s.inventory.feedback.is_empty() {
                    footer.push_str(&format!("    {}", s.inventory.feedback));
                }
                text(c, &vis, "bottext", &footer)?;
                let empty = s.inventory.stacks.is_empty();
                visible(c, &vis, "emptytext", empty)?;
                text(
                    c,
                    &vis,
                    "emptytext",
                    if empty { caption("emptyinv") } else { "" },
                )?;
                let head = c.get(page.clone(), "statHead")?;
                c.set(head.clone(), "visible", (!empty).into())?;
                for (field, key) in [
                    ("fav", "ii1"),
                    ("nazv", "ii2"),
                    ("hp", if category <= 2 { "ii3" } else { "ii5" }),
                    ("ammo", ""),
                    (
                        "ammotip",
                        match category {
                            1 => "ii4",
                            2 => "",
                            _ => "ii6",
                        },
                    ),
                    ("mass", if hard && category >= 3 { "ii8" } else { "" }),
                ] {
                    text(c, &head, field, caption(key))?;
                }
                for key in ["id", "rid", "cat", "trol", "ramka"] {
                    visible(c, &head, key, false)?;
                }
                text(c, &vis, "info", "")?;
                let ico = c.get(vis.clone(), "ico")?;
                let info = c.get(vis.clone(), "info")?;
                let y = c.num(c.get(ico.clone(), "y")?);
                c.set(info.clone(), "y", y.into())?;
                for (i, stack) in s.inventory.stacks.iter().enumerate() {
                    let row = c.get(rows.clone(), &i.to_string())?;
                    let id = &stack.id;
                    let name = &stack.name;
                    let items::Row {
                        selected,
                        icon,
                        value,
                        amount,
                        kind,
                        mass,
                        fav,
                    } = items::Row::from_stack(s, stack, hard)?;
                    let target = format!("equip/{id}");
                    inventory_targets.push((c.get(row.clone(), "back")?, target.clone()));
                    c.set(row.clone(), "visible", true.into())?;
                    if selected && category == 1 {
                        equipped_row = Some(target.clone());
                    }
                    visible(
                        c,
                        &row,
                        "ramka",
                        category != 1 && (selected || self.nav.hover == target),
                    )?;
                    for key in ["id", "rid", "cat"] {
                        visible(c, &row, key, false)?;
                    }
                    let marker = c.get(row.clone(), "trol")?;
                    c.set(marker.clone(), "visible", true.into())?;
                    c.call(marker, "gotoAndStop", vec![icon.into()])?;
                    for (field, value) in [
                        ("fav", &fav),
                        ("hp", &value),
                        ("ammo", &amount),
                        ("ammotip", &kind),
                        ("mass", &mass),
                    ] {
                        text(c, &row, field, value)?;
                    }
                    if self.nav.hover == target {
                        if category == 1
                            && let Some((symbol, b)) = ui.weapon_bounds(id)
                        {
                            c.set(ico.clone(), "visible", true.into())?;
                            c.set(ico.clone(), "$preview", i32::from(symbol).into())?;
                            c.set(info.clone(), "y", (y + f64::from(b[3] - b[1]) + 10.).into())?;
                        }
                        let items::Card { desc, colors } = items::Card::for_item(s, id);
                        text(c, &vis, "nazv", name)?;
                        c.set(info.clone(), "$valueColors", colors.into())?;
                        text(c, &vis, "info", &desc)?;
                    }
                    c.set(
                        c.get(row.clone(), "nazv")?,
                        "$active",
                        (selected && category != 1).into(),
                    )?;
                    text(c, &row, "nazv", name)?;
                }
            }
            8 => {
                let d = c.get(vis.clone(), "dialog")?;
                visible(c, &d, "fon", false)?;
                for (key, id) in [
                    ("title", "butvid"),
                    ("tFur", "vidfur"),
                    ("tHair", "vidhair"),
                    ("tHair1", "vidhair1"),
                    ("tEye", "videye"),
                    ("tMagic", "vidmagic"),
                ] {
                    text(c, &d, key, label(&format!("gui.{id}")))?;
                }
                visible(c, &d, "butCancel", false)?;
                for key in ["butDef", "butOk", "slRed", "slGreen", "slBlue"] {
                    visible(c, &d, key, false)?;
                }
                text(c, &vis, "bottext", "")?;
            }
            _ => unreachable!(),
        }
        let show_top = self.nav.page == 5
            && (self.files.is_some() || c.num(c.get(page.clone(), "page2")?) == 4.);
        visible(c, &root, "toptext", show_top)?;
        if let Ok(dialog) = c.get(pip.clone(), "vissetkey")
            && matches!(dialog, V::Id(_))
            && let Ok(txt) = c.get(dialog, "txt")
            && matches!(txt, V::Id(_))
        {
            let raw = c.text(c.get(txt.clone(), "htmlText")?);
            c.set(txt.clone(), "text", plain_html(&raw).into())?;
        }
        self.canvas
            .render_with_hits(ui, c, root.clone(), &|c, node| {
                if let Some((_, action)) =
                    inventory_targets.iter().find(|(target, _)| target == node)
                {
                    return Ok(Some(action.clone()));
                }
                control_action(c, node, &root)
            })?;
        if self.nav.page == 3 && self.nav.sheet == 2 {
            info::draw_map(&mut self.canvas, s, &self.nav);
        }
        if let Some(files) = &self.files {
            files.draw(&mut self.canvas, &self.nav.hover);
        }
        if let Some(action) = equipped_row {
            self.canvas.outline_row(&action);
        }
        Ok(())
    }
}
