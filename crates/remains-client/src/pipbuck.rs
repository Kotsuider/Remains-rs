//! Presentation adapter for the available PipBuck pages. Geometry lives in the SWF.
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
    if let V::S(name) = c.get(node.clone(), "name")?
        && let Some(n) = name
            .strip_prefix("but")
            .and_then(|v| v.parse::<usize>().ok())
        && c.truth(c.call(node.clone(), "hasEventListener", vec!["click".into()])?)
    {
        return Ok(Some(if c.get(node.clone(), "parent")? == *root {
            name
        } else {
            format!("tab{n}")
        }));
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
pub struct PipBuck {
    pub canvas: Canvas,
    pub page: i32,
    pub hover: String,
    pub dirty: bool,
    hud_state: Option<(f64, u32, String, String, [u32; 6])>,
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
            canvas: Canvas::new().map_err(|e| e.to_string())?,
            page: 5,
            hover: String::new(),
            dirty: true,
            hud_state: None,
            reload: true,
            reset_tab: true,
            focus: None,
        })
    }
    pub fn hit(&self, pos: [f32; 2], size: [f32; 2]) -> String {
        let [w, h] = size;
        let scale = (w / WIDTH as f32).min(h / HEIGHT as f32);
        let x = (pos[0] - w * 0.5) / scale + WIDTH as f32 / 2.;
        let y = (pos[1] - h * 0.5) / scale + HEIGHT as f32 / 2.;
        self.canvas.hit(x, y).unwrap_or_default().into()
    }
    pub fn navigate(&mut self, page: i32) {
        self.page = page;
        self.focus = None;
        self.reset_tab = true;
        self.reload = true;
        self.hover.clear();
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
        // The right-hand equipment panel is not available in the preview.
        let light = c.get(pip.clone(), "light")?;
        c.set(pip.clone(), "light", true.into())?;
        let result = localized(c, &pip, || mouse(c, target, "click"));
        c.set(pip.clone(), "light", light)?;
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
        if self.page != 5 || id.is_empty() {
            return Ok(false);
        }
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
        self.dirty = true;
        if c.truth(c.get(check.clone(), "visible")?) {
            let selected = !c.truth(c.get(check.clone(), "selected")?);
            c.set(check.clone(), "selected", selected.into())?;
            let mut event = c.get(check.clone(), "changeEvent")?;
            if !c.truth(event.clone()) {
                event = c.set(check.clone(), "changeEvent", c.instance("Event"))?;
            }
            c.emit(check, "change", event)?;
            if id == "zoom100" {
                s.refresh_zoom()?;
            }
            self.reload = true;
            return Ok(false);
        }
        let stage = c.get(world, "swfStage")?;
        if id == "fullscreen" {
            c.set(stage.clone(), "displayState", "normal".into())?;
        }
        localized(c, &pip, || row_mouse(c, &row, "click"))?;
        self.hover.clear();
        Ok(id == "fullscreen" && c.get(stage, "displayState")? == "fullScreenInteractive".into())
    }
    fn meters(s: &GameSession) -> [u32; 6] {
        let p = &s.combat.powers;
        [
            (p.magic / 50.) as u32,
            (p.mana / 4.) as u32,
            (p.ap / 4.) as u32,
            p.points,
            s.route.revision,
            if p.targeting {
                10 + p.queue.len() as u32
            } else {
                u32::from(p.held.is_some())
            },
        ]
    }
    pub fn hud_changed(&self, s: &GameSession, prompt: &str) -> bool {
        !s.inventory.open
            && self
                .hud_state
                .as_ref()
                .is_none_or(|(hp, kills, gun, old_prompt, meters)| {
                    *meters != Self::meters(s)
                        || old_prompt != prompt
                        || *hp != s.combat.player_hp
                        || *kills != s.combat.kills
                        || gun != s.inventory.weapon_label()
                })
    }

    fn paint_hud(&mut self, s: &GameSession) -> Result<()> {
        let ui = s.materials.ui.as_ref().unwrap();
        let c = &s.logic.rt;
        let gui = &s.logic.gui;
        let root = c.get(gui.clone(), "vis")?;
        let armed = !s.inventory.weapon_label().is_empty();
        let prompt = s.panel().remove(0);
        let mut status = s.combat.powers.status();
        if status.is_empty()
            && !s.combat.enemies.is_empty()
            && s.combat.enemies.iter().all(|e| e.loot_dropped)
        {
            status = format!("WAVE {}   N   NEXT", s.combat.powers.wave);
        }
        c.call(
            gui.clone(),
            "resizeScreen",
            vec![WIDTH.into(), HEIGHT.into()],
        )?;
        c.set(gui.clone(), "active", true.into())?;
        c.set(root.clone(), "visible", true.into())?;
        for part in &ui.clips[&ui.roots["visualGUI"]] {
            if part.name.is_empty() {
                continue;
            }
            let show = match part.name.as_str() {
                "hpBar" | "hp" | "xpBar" | "manaBar" => true,
                "textWeapon" | "odBar" => armed,
                "info" => !prompt.is_empty(),
                "mess" => !s.route.hint.is_empty(),
                "toptext" => !status.is_empty(),
                "textMana" => s.combat.powers.magic < 995.,
                _ => false,
            };
            visible(c, &root, &part.name, show)?;
        }
        let mess = c.get(root.clone(), "mess")?;
        c.set(mess.clone(), "alpha", 1.into())?;
        text(c, &mess, "mess", &s.route.hint)?;
        let powers = &s.combat.powers;
        if powers.targeting {
            let sats = c.get(s.logic.player.clone(), "sats")?;
            let remaining =
                powers.ap - s.shot_cost().unwrap_or_default() * powers.queue.len() as f64;
            c.set(sats, "odv", remaining.into())?;
        }
        for method in ["setHp", "setXp", "setMana", "setOd"] {
            c.call(gui.clone(), method, vec![])?;
        }
        text(c, &c.get(root.clone(), "toptext")?, "txt", &status)?;
        text(c, &c.get(root.clone(), "info")?, "infoText", &prompt)?;
        if armed {
            for name in ["weapon", "holder"] {
                let field = c.get(gui.clone(), name)?;
                let html = c.text(c.get(field.clone(), "htmlText")?);
                if let Some((_, body)) = html.split_once('>') {
                    let label = body.trim_end_matches("</span>");
                    c.set(field, "text", label.into())?;
                    if name == "weapon" {
                        let width = self.canvas.weapon_width(ui, label);
                        c.set(
                            c.get(root.clone(), "textWeapon")?,
                            "x",
                            (20. + width).into(),
                        )?;
                    }
                }
            }
        }
        self.canvas.render_hud(ui, c, root)?;
        self.hud_state = Some((
            s.combat.player_hp,
            s.combat.kills,
            s.inventory.weapon_label().to_owned(),
            prompt,
            Self::meters(s),
        ));
        Ok(())
    }

    pub fn refresh(&mut self, s: &GameSession) -> Result<()> {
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
        if !s.inventory.open {
            self.focus = None;
            self.reload = true;
            return self.paint_hud(s);
        }
        self.hud_state = None;
        let labels = &ui.labels;
        let label = |key: &str| labels.get(key).map_or("", String::as_str);
        let caption = |key: &str| label(&format!("pip.{key}"));
        let button =
            |node: &V, key: &str, title: &str, enabled: bool, active: bool| -> Result<()> {
                let but = c.get(node.clone(), key)?;
                c.set(but.clone(), "mouseEnabled", enabled.into())?;
                let hover = enabled && self.canvas.target(&self.hover) == Some(but.clone());
                let field = c.get(but, "text")?;
                c.set(field.clone(), "text", title.into())?;
                c.set(field.clone(), "$dim", (!enabled && !active).into())?;
                c.set(field, "$active", hover.into())?;
                Ok(())
            };
        for key in ["butHelp", "butMass", "pipError", "pr", "but4"] {
            visible(c, &root, key, false)?;
        }
        for n in 0..=c.num(c.get(pip.clone(), "kolPages")?) as i32 {
            let name = format!("but{n}");
            let enabled = c.truth(c.call(
                c.get(root.clone(), &name)?,
                "hasEventListener",
                vec!["click".into()],
            )?);
            button(
                &root,
                &name,
                caption(&format!("main{n}")),
                enabled,
                n == self.page,
            )?;
        }
        let pages = c.get(pip.clone(), "pages")?;
        for n in [2, 5, 8] {
            visible(
                c,
                &c.get(pages.clone(), &n.to_string())?,
                "vis",
                n == self.page,
            )?;
        }
        let page = c.get(pages, &self.page.to_string())?;
        if c.get(pip.clone(), "currentPage")? != page {
            c.set(pip.clone(), "page", self.page.into())?;
            c.set(pip.clone(), "currentPage", page.clone())?;
            c.call(pip, "setButtons", vec![])?;
        }
        let vis = c.get(page.clone(), "vis")?;
        let rows = c.get(page.clone(), "statArr")?;
        c.set(c.get(page.clone(), "statHead")?, "visible", false.into())?;
        for key in ["ico", "scText", "scBar", "butOk", "butDef", "emptytext"] {
            visible(c, &vis, key, false)?;
        }
        if self.page != 5 {
            for i in 0..c.num(c.get(rows.clone(), "length")?) as usize {
                visible(c, &rows, &i.to_string(), false)?;
            }
        }
        let title = caption(&format!("main{}", self.page));
        text(c, &c.get(root.clone(), "toptext")?, "txt", title)?;
        let mut inventory_targets = Vec::new();
        if self.page == 2 {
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
        match self.page {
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
                    let loot = c.num(c.get(page.clone(), "page2")?) == 6.;
                    for i in 1..=5 {
                        let key = format!("but{i}");
                        let field = c.get(c.get(vis.clone(), &key)?, "text")?;
                        let title = c.text(c.get(field, "text")?);
                        button(&vis, &key, &title, i == 3, i == 3 && !loot)?;
                    }
                    let mut focus = None;
                    for i in 0..c.num(c.get(rows.clone(), "length")?) as usize {
                        let row = c.get(rows.clone(), &i.to_string())?;
                        if !c.truth(c.get(row.clone(), "visible")?) {
                            continue;
                        }
                        let id = row_id(c, &row)?;
                        let hover = self.hover == id;
                        let volume = matches!(id.as_str(), "opt1_1" | "opt1_2" | "opt1_3");
                        let enabled = volume
                            || c.truth(c.get(c.get(row.clone(), "check")?, "visible")?)
                            || matches!(id.as_str(), "fullscreen" | "autotake");
                        let title = c.get(row.clone(), "nazv")?;
                        c.set(title.clone(), "$dim", (!enabled).into())?;
                        c.set(title, "$active", hover.into())?;
                        visible(c, &row, "ramka", hover)?;
                        visible(c, &row, "scr", volume)?;
                        visible(c, &row, "numb", volume)?;
                        if volume {
                            let key = match id.as_str() {
                                "opt1_1" => "globalVol",
                                "opt1_2" => "musicVol",
                                _ => "stepVol",
                            };
                            let amount = (c.num(c.get(c.class("Snd"), key)?) * 100.).round();
                            c.set(c.get(row.clone(), "scr")?, "scrollPosition", amount.into())?;
                            text(c, &row, "numb", &amount.to_string())?;
                        }
                        if hover {
                            focus = Some(row);
                        }
                    }
                    text(c, &vis, "nazv", "")?;
                    if let Some(row) = focus {
                        let current = (row.clone(), row_id(c, &row)?);
                        if self.focus.as_ref() != Some(&current) {
                            if let Some((old, _)) = self.focus.take() {
                                row_mouse(c, &old, "mouseOut")?;
                            }
                            row_mouse(c, &row, "mouseOver")?;
                            self.focus = Some(current);
                        }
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
                    } else {
                        if let Some((old, _)) = self.focus.take() {
                            row_mouse(c, &old, "mouseOut")?;
                        }
                        text(c, &vis, "info", "")?;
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
                let equipped = c.get(s.logic.player.clone(), "currentWeapon")?;
                let active = if c.truth(equipped.clone()) {
                    c.text(c.get(equipped, "id")?)
                } else {
                    String::new()
                };
                let condition = |obj: V| -> Result<String> {
                    let hp = c.num(c.get(obj.clone(), "hp")?);
                    let max = c.num(c.get(obj, "maxhp")?);
                    Ok(format!("{hp:.0}/{max:.0}"))
                };
                let (info, hint) = match s.inventory.category {
                    2 => {
                        let info = if let Some((id, armor)) = &s.inventory.armor {
                            let defense = c.num(c.get(s.logic.player.clone(), "armor")?);
                            format!(
                                "{id}   Защита {defense:.1}   Прочность {}",
                                condition(armor.clone())?
                            )
                        } else {
                            "Броня не надета".into()
                        };
                        (info, "ЛКМ   Надеть или снять броню")
                    }
                    3 => (
                        format!("HP   {:.0}/{:.0}", s.combat.player_hp, s.world.stats().hp),
                        "ЛКМ   Выпить лечебное зелье",
                    ),
                    1 if !active.is_empty() => (
                        format!(
                            "{}   Прочность {}",
                            s.inventory.weapon_label(),
                            condition(c.get(s.logic.player.clone(), "currentWeapon")?)?
                        ),
                        "Q   Сменить оружие     L   Зарядить     U   Разрядить",
                    ),
                    _ => (
                        (if s.inventory.stacks.is_empty() {
                            caption("emptyinv")
                        } else {
                            s.inventory.weapon_label()
                        })
                        .to_string(),
                        "Q   Сменить оружие     L   Зарядить     U   Разрядить",
                    ),
                };
                let pers = c.get(s.logic.player.clone(), "pers")?;
                let xp = c.num(c.get(pers.clone(), "xpCur")?);
                let next = c.num(c.get(pers, "xpNext")?);
                let p = &s.combat.powers;
                let [gun, magic, ap] = p.ranks;
                text(
                    c,
                    &vis,
                    "info",
                    &format!(
                        "{info}\nУровень {}   XP {xp:.0}/{next:.0}   Очки {}\nОружие {gun}   Магия {magic}   SATS {ap}",
                        p.level, p.points
                    ),
                )?;
                text(
                    c,
                    &vis,
                    "bottext",
                    &format!(
                        "{}     {hint}",
                        s.inventory
                            .page_label()
                            .replace("INVENTORY", title)
                            .replace("LOAD", "Нагрузка")
                    ),
                )?;
                for (i, (name, n)) in s.inventory.stacks.iter().enumerate() {
                    let row = c.get(rows.clone(), &i.to_string())?;
                    let id = &s.inventory.visible_ids[i];
                    let target = format!("equip/{id}");
                    let actionable = matches!(s.inventory.category, 1..=3);
                    if actionable {
                        inventory_targets.push((c.get(row.clone(), "back")?, target.clone()));
                    }
                    c.set(row.clone(), "visible", true.into())?;
                    visible(c, &row, "ramka", actionable && self.hover == target)?;
                    visible(c, &row, "trol", false)?;
                    c.set(
                        c.get(row.clone(), "nazv")?,
                        "$active",
                        (*id == active || s.inventory.armor.as_ref().is_some_and(|(a, _)| a == id))
                            .into(),
                    )?;
                    text(c, &row, "nazv", name)?;
                    text(c, &row, "ammo", &n.to_string())?;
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
                text(
                    c,
                    &vis,
                    "bottext",
                    "Предпросмотр внешности     •     5   Настройки     •     Tab   Закрыть",
                )?;
            }
            _ => unreachable!(),
        }
        visible(c, &root, "toptext", self.page != 5)?;
        self.canvas
            .render_with_hits(ui, c, root.clone(), &|c, node| {
                if let Some((_, action)) =
                    inventory_targets.iter().find(|(target, _)| target == node)
                {
                    return Ok(Some(action.clone()));
                }
                control_action(c, node, &root)
            })
    }
}
