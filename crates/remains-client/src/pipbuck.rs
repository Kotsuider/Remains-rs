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
    pub debug_keys: bool,
    pub show_favorites: bool,
    pub canvas: Canvas,
    pub page: i32,
    pub sheet: u8,
    pub selected_quest: Option<usize>,
    pub offset: usize,
    pub hover: String,
    pub dirty: bool,
    route_revision: u32,
    hud_state: Option<(f64, u32, String, String, [u32; 13])>,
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
            debug_keys: false,
            show_favorites: false,
            page: 5,
            sheet: 0,
            selected_quest: None,
            offset: 0,
            hover: String::new(),
            dirty: true,
            route_revision: 0,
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
        self.sheet = 0;
        self.selected_quest = None;
        self.offset = 0;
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
        // refresh() supplies the indicators from the live session after dispatch.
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
    fn meters(s: &GameSession) -> [u32; 13] {
        let p = &s.combat.powers;
        [
            (p.magic / 50.) as u32,
            (s.world.breath().min(500.) / 10.).floor() as u32,
            (s.world.stamina().min(500.) / 10.).floor() as u32,
            (p.mana / 4.) as u32,
            (p.ap / 4.) as u32,
            p.points,
            (s.combat.health.rate * 10.) as u32,
            (s.combat.health.rad * 10.) as u32,
            (s.combat.health.cut * 10.) as u32,
            (s.combat.health.poison * 10.) as u32,
            s.combat.health.pending.ceil() as u32,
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
                    self.route_revision != s.route.revision
                        || *meters != Self::meters(s)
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
        let armed = !s.inventory.weapon_label().is_empty() && !s.combat.holstered;
        let prompt = s.panel().remove(0);
        let mut status = s.combat.powers.status();
        if status.is_empty()
            && !s.combat.campaign
            && !s.combat.enemies.is_empty()
            && s.combat.enemies.iter().all(|e| e.loot_dropped)
        {
            status = format!("WAVE {}   N   NEXT", s.combat.powers.wave);
        }
        if self.debug_keys && status.is_empty() {
            status = "DEBUG   F2 ARMORY   F4 ROOMS   F8   ALICORN".into();
        }
        c.call(
            gui.clone(),
            "resizeScreen",
            vec![WIDTH.into(), HEIGHT.into()],
        )?;
        c.set(gui.clone(), "active", true.into())?;
        c.set(root.clone(), "visible", true.into())?;
        let expanded = self.show_favorites
            && !s.combat.powers.targeting
            && s.route.story.line.is_none()
            && c.truth(c.get(s.logic.world.clone(), "showFavs")?);
        for part in &ui.clips[&ui.roots["visualGUI"]] {
            if part.name.is_empty() {
                continue;
            }
            let show = match part.name.as_str() {
                "hpBar" | "hp" | "xpBar" | "manaBar" => true,
                "fav" | "status" => expanded,
                "textWeapon" => armed,
                "odBar" => armed || s.combat.powers.targeting,
                "info" => !prompt.is_empty() || !s.route.info.is_empty(),
                "dial" => s.route.story.line.is_some(),
                "mess" => {
                    (s.route.map_open || !s.route.hint.is_empty()) && s.route.story.line.is_none()
                }
                "toptext" => !status.is_empty(),
                "textMana" => {
                    s.combat.powers.magic < 995.
                        || s.world.breath() < 500.
                        || s.world.stamina() < 500.
                }
                _ => false,
            };
            visible(c, &root, &part.name, show)?;
        }
        let h = s.combat.health;
        if expanded {
            let fav = c.get(root.clone(), "fav")?;
            for i in 1..=32 {
                let row = c.get(fav.clone(), &format!("s{i}"))?;
                if !c.truth(row.clone()) {
                    continue;
                }
                let id = s.inventory.favorites.get(i - 1).map_or("", String::as_str);
                let n = if id.is_empty() { 0 } else { s.quantity(id)? };
                c.set(row.clone(), "visible", (n > 0).into())?;
                if n > 0 {
                    let label = ["item", "weapon", "armor"]
                        .iter()
                        .find_map(|g| ui.labels.get(&format!("{g}.{id}")))
                        .map_or(id, String::as_str);
                    text(c, &row, "nazv", label)?;
                    text(c, &row, "fav", &i.to_string())?;
                    let a = s.logic.armory.borrow();
                    let amount = if let Some(w) = a.weapons.get(id).filter(|w| w.capacity > 0) {
                        format!(
                            "{}/{}",
                            w.loaded,
                            a.reserve.get(&w.ammo).copied().unwrap_or_default()
                        )
                    } else if n > 1 {
                        n.to_string()
                    } else {
                        String::new()
                    };
                    text(c, &row, "ammo", &amount)?;
                }
            }
            let pers = c.get(s.logic.player.clone(), "pers")?;
            for (i, key) in ["headSt", "torsSt", "legsSt", "bloodSt"].iter().enumerate() {
                c.set(pers.clone(), key, (h.stage(i) as u32).into())?;
            }
            c.set(
                pers.clone(),
                "manaSt",
                (4. - (s.combat.powers.mana / crate::powers::MAX_MANA * 4.).ceil()).into(),
            )?;
            c.set(pers.clone(), "gg", s.logic.player.clone())?;
            c.set(
                s.logic.player.clone(),
                "currentArmor",
                s.inventory
                    .armor
                    .as_ref()
                    .map_or(V::Null, |(_, a)| a.clone()),
            )?;
            let pon = c.get(c.get(root.clone(), "status")?, "pon")?;
            c.call(pers, "setPonpon", vec![pon])?;
        }
        for (i, (frame, amount)) in [("cut", h.cut), ("poison", h.poison)]
            .into_iter()
            .filter(|(_, n)| *n > 0.)
            .enumerate()
        {
            let slot = c.get(root.clone(), &format!("eff{i}"))?;
            if !c.truth(slot.clone()) {
                continue;
            }
            c.set(slot.clone(), "visible", true.into())?;
            c.set(slot.clone(), "alpha", 1.into())?;
            text(c, &slot, "txt", &format!("{amount:.1}"))?;
            c.call(c.get(slot, "vis")?, "gotoAndStop", vec![frame.into()])?;
        }
        let mess = c.get(root.clone(), "mess")?;
        c.set(mess.clone(), "alpha", 1.into())?;
        if s.route.map_open {
            text(c, &mess, "mess", &s.plant_map())?;
        } else {
            text(c, &mess, "mess", &s.route.hint)?;
        }
        let powers = &s.combat.powers;
        if powers.targeting {
            let sats = c.get(s.logic.player.clone(), "sats")?;
            let remaining =
                powers.ap - s.shot_cost().unwrap_or_default() * powers.queue.len() as f64;
            c.set(sats, "odv", remaining.into())?;
        }
        for (field, label) in [
            ("txtH2o", "gui.h2o"),
            ("txtH2oOver", "gui.h2over"),
            ("txtStam", "gui.stam"),
        ] {
            if let Some(value) = ui.labels.get(label) {
                c.set(gui.clone(), field, value.clone().into())?;
            }
        }
        for method in ["setHp", "setXp", "setMana", "setOd"] {
            c.call(gui.clone(), method, vec![])?;
        }
        visible(c, &root, "odBar", armed || powers.targeting)?;
        text(c, &c.get(root.clone(), "toptext")?, "txt", &status)?;
        let messages = s
            .route
            .info
            .iter()
            .map(String::as_str)
            .chain((!prompt.is_empty()).then_some(prompt.as_str()))
            .collect::<Vec<_>>()
            .join("\n");
        text(c, &c.get(root.clone(), "info")?, "infoText", &messages)?;
        if armed && let Some(id) = s.equipped_weapon_id() {
            let state = s.logic.armory.borrow();
            let label = s.item_name(&id);
            let ammo = state
                .active()
                .filter(|w| !w.ammo.is_empty() && w.recharge == 0)
                .map(|w| s.item_name(&w.ammo))
                .unwrap_or_default();
            text(c, gui, "weapon", &label)?;
            text(c, gui, "holder", &state.counter())?;
            text(c, gui, "ammo", &ammo)?;
            c.set(
                c.get(root.clone(), "textWeapon")?,
                "x",
                (20. + self.canvas.weapon_width(ui, &label)).into(),
            )?;
        }
        if let Some(line) = &s.route.story.line {
            let dial = c.get(root.clone(), "dial")?;
            c.set(dial.clone(), "alpha", 1.into())?;
            text(c, &dial, "txt", &line.text)?;
            visible(c, &dial, "portret", !line.portrait.is_empty())?;
            c.set(
                c.get(dial, "portret")?,
                "currentFrame",
                line.portrait.as_str().into(),
            )?;
        }
        self.canvas.render_hud(ui, c, root)?;
        self.route_revision = s.route.revision;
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
        let condition = |obj: V| -> Result<String> {
            if !c.truth(obj.clone()) {
                return Ok(String::new());
            }
            let max = c.num(c.get(obj.clone(), "maxhp")?);
            let hp = c.num(c.get(obj, "hp")?);
            Ok(if max > 0. {
                format!("{:.0}%", 100. * hp / max)
            } else {
                String::new()
            })
        };
        for i in 0..15 {
            let row = c.get(indicators.clone(), &i.to_string())?;
            let value = match i {
                0 => format!("{:.0} / {:.0}", s.combat.player_hp, s.max_hp()),
                1..=4 => format!(
                    "{:.0}%",
                    s.combat.health.parts[i - 1] * 100. / crate::health::FULL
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
                    Some((_, a)) => condition(a.clone())?,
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
            let selected = n == self.page;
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
                n == self.page,
            )?;
        }
        // Status and vendor use the SWF inventory list until their own
        // layouts are bound. Keep AS3 page transitions on the real clip.
        let layout = if matches!(self.page, 1 | 3 | 6) {
            2
        } else {
            self.page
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
        button(&root, "but1", caption("main1"), true, self.page == 1)?;
        inventory_targets.push((c.get(root.clone(), "but1")?, "but1".into()));
        button(&root, "but3", caption("main3"), true, self.page == 3)?;
        inventory_targets.push((c.get(root.clone(), "but3")?, "but3".into()));
        if s.inventory.trading {
            visible(c, &root, "but4", true)?;
            button(&root, "but4", "Торговля", true, self.page == 6)?;
            inventory_targets.push((c.get(root.clone(), "but4")?, "but4".into()));
        }
        if layout == 2 {
            for i in 1..=5 {
                visible(c, &vis, &format!("but{i}"), self.page == 2)?;
            }
        }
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
            1 | 3 | 6 => {
                let trade = self.page == 6;
                let journal = self.page == 3;
                let tabs = if journal {
                    ["Активные", "Выполнены", "Все"]
                } else if trade {
                    ["Купить", "Продать", "Ремонт"]
                } else {
                    ["Состояние", "Навыки", "Способности"]
                };
                for (i, name) in tabs.iter().enumerate() {
                    let key = format!("but{}", i + 1);
                    let tab = c.get(vis.clone(), &key)?;
                    let on = i == self.sheet as usize;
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
                    "Уровень {}     Очки навыков {}     Очки способностей {}",
                    p.level, p.points, p.perk_points
                );
                let mut detail = String::new();
                if journal {
                    let log = &s.route.story.game.quests;
                    for (i, q) in log.entries.iter().enumerate() {
                        if q.hidden
                            || q.sub
                            || (self.sheet == 0 && q.state == 2)
                            || (self.sheet == 1 && q.state != 2)
                        {
                            continue;
                        }
                        let Some(id) = q.id.as_deref() else {
                            continue;
                        };
                        let name = s.quest_name(id);
                        let action = format!("quest/{i}");
                        if entries.is_empty()
                            || self.hover == action
                            || self.selected_quest == Some(i) && !self.hover.starts_with("quest/")
                        {
                            detail = name.clone();
                            let mut stages: Vec<_> = log.save(i).subs.into_iter().collect();
                            stages.sort_by(|a, b| a.0.cmp(&b.0));
                            for (n, stage) in stages {
                                if stage.invis == Some(true) {
                                    continue;
                                }
                                let mark = if stage.state == 2 { "[+]" } else { "[ ]" };
                                detail.push_str(&format!(
                                    "\n\n{mark} {}",
                                    s.quest_name(&format!("{id}{n}"))
                                ));
                            }
                        }
                        entries.push((
                            name,
                            String::new(),
                            if q.state == 2 {
                                "Выполнено"
                            } else {
                                "В работе"
                            }
                            .into(),
                            action,
                        ));
                    }
                    footer = format!("Задания — {}", entries.len());
                    if entries.is_empty() {
                        detail = "Нет заданий".into();
                    }
                } else if trade {
                    footer = format!("{}: {money}     {}", caption("caps"), s.inventory.feedback);
                    for offer in s.offers(self.sheet)? {
                        let id = &offer.id;
                        let name = ["item", "weapon", "armor"]
                            .iter()
                            .find_map(|g| labels.get(&format!("{g}.{id}")))
                            .unwrap_or(id);
                        let amount = if self.sheet == 1 {
                            format!("×{} / {}", offer.count, count(id)?)
                        } else {
                            offer.count.to_string()
                        };
                        entries.push((
                            name.clone(),
                            amount,
                            format!("{} кр.", offer.price),
                            format!("trade/{id}"),
                        ));
                    }
                    if entries.is_empty() {
                        detail = match self.sheet {
                            0 => "Нет товаров",
                            1 => "Нечего продать",
                            _ => "Ремонт не требуется",
                        }
                        .into();
                    }
                } else if self.sheet == 0 {
                    let xp =
                        |key: &str| -> Result<u32> { Ok(c.num(c.get(pers.clone(), key)?) as u32) };
                    for (name, value) in [
                        ("Уровень", p.level.to_string()),
                        ("Опыт", format!("{} / {}", xp("xpCur")?, xp("xpNext")?)),
                        (
                            "Здоровье",
                            format!("{:.0} / {:.0}", s.combat.player_hp, s.max_hp()),
                        ),
                        (
                            "Мана",
                            format!("{:.0} / {:.0}", p.mana, crate::powers::MAX_MANA),
                        ),
                        (
                            "Очки действия",
                            format!("{:.0} / {}", p.ap, 80 + 16 * p.ranks[2]),
                        ),
                        ("Крышки", money.to_string()),
                        ("Радиация", format!("{:.1}", s.combat.health.rad)),
                        ("Кровотечение", format!("{:.1}", s.combat.health.cut)),
                        ("Отравление", format!("{:.1}", s.combat.health.poison)),
                        ("Лечение", format!("+{:.1}", s.combat.health.pending)),
                    ] {
                        entries.push((name.into(), String::new(), value, String::new()));
                    }
                    for (i, name) in crate::health::NAMES.iter().enumerate() {
                        let h = s.combat.health;
                        let st = h.stage(i);
                        entries.push((
                            name.to_string(),
                            format!("{:.0}%", h.parts[i] / 2.),
                            if st > 0 {
                                format!("Травма {st}")
                            } else {
                                String::new()
                            },
                            String::new(),
                        ));
                    }
                } else if self.sheet == 1 {
                    for (i, name) in ["Лёгкое оружие", "Магия", "З.П.С."].iter().enumerate()
                    {
                        let can = p.points > 0 && p.ranks[i] < crate::powers::MAX_SKILL;
                        entries.push((
                            name.to_string(),
                            p.ranks[i].to_string(),
                            if can { "+1".into() } else { String::new() },
                            if can {
                                format!("train/{i}")
                            } else {
                                String::new()
                            },
                        ));
                    }
                    let can = p.points > 0 && p.tele < 5;
                    entries.push((
                        "Телекинез".into(),
                        p.tele.to_string(),
                        if can { "+1".into() } else { String::new() },
                        if can { "train/3".into() } else { String::new() },
                    ));
                    detail = "Нажмите на навык, чтобы вложить одно очко.".into();
                } else {
                    for (id, name, rank, required, hint) in [
                        (
                            "telethrow",
                            "Бросок",
                            p.telethrow,
                            2 + p.telethrow * 2,
                            "Поднимите противника правой кнопкой мыши и бросьте левой.",
                        ),
                        (
                            "selflevit",
                            "Самолевитация",
                            u32::from(p.selflevit),
                            2 + u32::from(p.selflevit) * 3,
                            "После последнего прыжка удерживайте прыжок в воздухе. Подъём требует больше магии.",
                        ),
                    ] {
                        let action = format!("perk/{id}");
                        let need = if rank >= 2 {
                            "Изучено".into()
                        } else if p.tele < required {
                            format!("Телекинез {required}")
                        } else if p.perk_points == 0 {
                            "Нужно очко перка".into()
                        } else {
                            "Изучить".into()
                        };
                        if self.hover == action {
                            detail = hint.into();
                        }
                        entries.push((name.into(), format!("{}/2", rank), need, action));
                    }
                    let action = "perk/levitation";
                    if self.hover == action {
                        detail = "Отпустите прыжок и нажмите ещё раз в воздухе.".into();
                    }
                    let status = if p.levitation {
                        "Изучено"
                    } else if p.perk_points > 0 && p.level >= 1 {
                        "Изучить"
                    } else {
                        "Нужно очко перка"
                    };
                    entries.push((
                        "Левитация".into(),
                        format!("{}/1", u32::from(p.levitation)),
                        status.into(),
                        action.into(),
                    ));
                    for (id, name, rank, max, skill, req, description) in [
                        (
                            "pistol",
                            "Дуэлянт",
                            u32::from(p.pistol),
                            1,
                            0,
                            1,
                            "Пистолеты расходуют на 25% меньше очков действия в З.П.С.",
                        ),
                        (
                            "warlock",
                            "Боевой маг",
                            p.warlock,
                            3,
                            1,
                            1 + 2 * p.warlock,
                            "Боевые заклинания расходуют меньше магической энергии.",
                        ),
                    ] {
                        let can = rank < max && p.ranks[skill] >= req && p.perk_points > 0;
                        let need = if rank == max {
                            "Изучено".into()
                        } else if can {
                            "Изучить".into()
                        } else {
                            format!(
                                "{} {req}",
                                if skill == 0 {
                                    "Оружие"
                                } else {
                                    "Магия"
                                }
                            )
                        };
                        let action = format!("perk/{id}");
                        if self.hover == action {
                            detail = description.into();
                        }
                        entries.push((name.into(), format!("{rank}/{max}"), need, action));
                    }
                }
                let pages = entries.len().div_ceil(18).max(1);
                self.offset = self.offset.min(pages - 1);
                if pages > 1 {
                    footer.push_str(&format!("    {}/{}", self.offset + 1, pages));
                }
                text(c, &vis, "bottext", &footer)?;
                text(
                    c,
                    &vis,
                    "nazv",
                    if journal {
                        "Задания"
                    } else if trade {
                        "Дайкири"
                    } else {
                        caption("main1")
                    },
                )?;
                let ico = c.get(vis.clone(), "ico")?;
                c.set(c.get(vis.clone(), "info")?, "y", c.get(ico, "y")?)?;
                text(c, &vis, "info", &detail)?;
                for (i, (name, n, val, action)) in
                    entries.iter().skip(18 * self.offset).take(18).enumerate()
                {
                    let row = c.get(rows.clone(), &i.to_string())?;
                    c.set(row.clone(), "visible", true.into())?;
                    for key in ["id", "rid", "cat", "trol"] {
                        visible(c, &row, key, false)?;
                    }
                    let hover = !action.is_empty() && *action == self.hover;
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
                let active = s.equipped_weapon_id().unwrap_or_default();
                let mut footer = format!("{}: {money}", caption("caps"));
                let category = s.inventory.category;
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
                for (i, (name, n)) in s.inventory.stacks.iter().enumerate() {
                    let row = c.get(rows.clone(), &i.to_string())?;
                    let id = &s.inventory.visible_ids[i];
                    let target = format!("equip/{id}");
                    inventory_targets.push((c.get(row.clone(), "back")?, target.clone()));
                    c.set(row.clone(), "visible", true.into())?;
                    let selected =
                        *id == active || s.inventory.armor.as_ref().is_some_and(|(a, _)| a == id);
                    visible(c, &row, "ramka", selected || self.hover == target)?;
                    for key in ["id", "rid", "cat"] {
                        visible(c, &row, key, false)?;
                    }
                    let item = c.get(items.clone(), id)?;
                    let icon = match category {
                        1 => s
                            .logic
                            .armory
                            .borrow()
                            .weapons
                            .get(id)
                            .map(|w| format!("w{}", w.skill.clamp(0, 6)))
                            .unwrap_or_default(),
                        2 => format!(
                            "armor{}",
                            c.num(c.get(s.armor_item(id, 0, None)?, "tip")?) as u32
                        ),
                        _ => c.text(c.get(item.clone(), "tip")?),
                    };
                    let marker = c.get(row.clone(), "trol")?;
                    c.set(marker.clone(), "visible", true.into())?;
                    c.call(marker, "gotoAndStop", vec![icon.into()])?;
                    let mut amount = String::new();
                    let mut kind = String::new();
                    let value = match category {
                        1 => {
                            let a = s.logic.armory.borrow();
                            if let Some(w) = a.weapons.get(id).filter(|w| !w.ammo.is_empty()) {
                                let ammo = &w.ammo;
                                amount = a
                                    .reserve
                                    .get(ammo)
                                    .copied()
                                    .unwrap_or_default()
                                    .saturating_add(w.loaded)
                                    .to_string();
                                kind = label(&format!("item.{ammo}")).to_owned();
                            }
                            a.weapons.get(id).map(|w| w.condition()).unwrap_or_default()
                        }
                        2 => condition(s.armor_item(id, 0, None)?)?,
                        _ => {
                            let tip = c.text(c.get(item.clone(), "tip")?);
                            let name = caption(&tip);
                            let name = if name.is_empty() {
                                caption("stuff")
                            } else {
                                name
                            };
                            kind = name.split_once(' ').map_or(name, |(_, n)| n).to_owned();
                            n.to_string()
                        }
                    };
                    let mass = if hard && category >= 3 {
                        let m = c.num(c.get(item, "mass")?) * f64::from(*n);
                        if m > 0. {
                            format!("{m:.1}")
                        } else {
                            String::new()
                        }
                    } else {
                        String::new()
                    };
                    let fav = s
                        .inventory
                        .favorites
                        .iter()
                        .position(|v| v == id)
                        .map_or_else(String::new, |i| (i + 1).to_string());
                    for (field, value) in [
                        ("fav", &fav),
                        ("hp", &value),
                        ("ammo", &amount),
                        ("ammotip", &kind),
                        ("mass", &mass),
                    ] {
                        text(c, &row, field, value)?;
                    }
                    if self.hover == target {
                        if category == 1
                            && let Some((symbol, b)) = ui.weapon_bounds(id)
                        {
                            c.set(ico.clone(), "visible", true.into())?;
                            c.set(ico.clone(), "$preview", i32::from(symbol).into())?;
                            c.set(info.clone(), "y", (y + f64::from(b[3] - b[1]) + 10.).into())?;
                        }
                        let group = match category {
                            1 => "weapon",
                            2 => "armor",
                            _ => "item",
                        };
                        let desc = label(&format!("{group}.{id}.info")).replace("[br]", "\n");
                        text(c, &vis, "nazv", name)?;
                        text(c, &vis, "info", &desc)?;
                    }
                    c.set(
                        c.get(row.clone(), "nazv")?,
                        "$active",
                        (*id == active || s.inventory.armor.as_ref().is_some_and(|(a, _)| a == id))
                            .into(),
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
        visible(c, &root, "toptext", false)?;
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
