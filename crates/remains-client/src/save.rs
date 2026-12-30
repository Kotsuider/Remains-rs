//! AIR's portable .sav (PipPageOpt), plus a private extension for mid-room saves.
use crate::powers::{AIR_SKILLS, MAX_MANA, MAX_SKILL};
use crate::{
    amf::{
        Val::{self, *},
        array, decode, list, obj,
    },
    session::GameSession,
};
use remains_import::{CAMP_X, Coord, Land, QuestSave, SURFACE_X};
use remains_logic::{Flow, Result};
use remains_sim::{Feel, Point, World};
use std::path::Path;

fn text(s: &str) -> Val {
    Text(s.into())
}
fn number(n: impl Into<f64>) -> Val {
    Num(n.into())
}
fn err(s: &str) -> Flow {
    Flow::Error(s.into())
}
pub(crate) fn land_id(c: Coord) -> &'static str {
    if let Some((id, _, _)) = remains_import::campaign_bank(c.0) {
        id
    } else if c.0 >= remains_import::PLANT_X {
        "random_plant"
    } else if c.0 >= CAMP_X {
        "rbl"
    } else if c.0 >= SURFACE_X {
        "surf"
    } else {
        "begin"
    }
}
fn location(c: Coord, p: Point) -> Val {
    list([number(c.0), number(c.1), Num(p.x), Num(p.y)])
}
fn position(v: &Val, land: &Land) -> Option<(Coord, Point)> {
    let [Num(x), Num(y), Num(px), Num(py)] = v.rows() else {
        return None;
    };
    let room = (*x as i32, *y as i32);
    (land.contains_key(&room)
        && (0.0..=(remains_import::WIDTH * 40) as f64).contains(px)
        && (-100.0..=(remains_import::HEIGHT * 40 + 100) as f64).contains(py))
    .then_some((room, Point { x: *px, y: *py }))
}
fn spawn(land: &Land, id: &str, cp: &str) -> Option<(Coord, Point)> {
    for (&room, r) in land {
        if land_id(room) != id
            || (cp.is_empty() && remains_import::entry(id).is_some_and(|entry| entry != room))
        {
            continue;
        }
        for d in &r.grid.1.devices {
            if (cp.is_empty() && d.id == "player")
                || (!cp.is_empty() && d.id == "checkpoint" && d.code == cp)
            {
                return Some((
                    room,
                    Point {
                        x: d.x as f64 * 40. + 20.,
                        y: (d.y + 1) as f64 * 40. - 1.,
                    },
                ));
            }
        }
    }
    None
}

fn fresh() -> Val {
    let mut root = obj();
    root["ver"] = text("1.0.2");
    root["n"] = Num(0.);
    let a = &mut root["app"];
    for (k, v) in [
        ("cHair1", 16777215),
        ("fEye", 1),
        ("cEye", 1504067),
        ("cFur", 10724259),
        ("cMagic", 65280),
        ("cHair", 8734217),
        ("fHair", 1),
    ] {
        a[k] = number(v)
    }
    a["visHair1"] = Bool(false);
    let p = &mut root["pers"];
    p["persName"] = text("Remains");
    for key in ["dead", "hardcore", "alicorn", "rndpump"] {
        p[key] = Bool(false)
    }
    for (k, v) in [
        ("xpDelta", 5000),
        ("xpVer", 1),
        ("levelSkAdd", 5),
        ("perkPoint", 0),
        ("perkPointExtra", 0),
        ("rep", 0),
        ("owlhp", 1),
        ("manaHP", 1),
    ] {
        p[k] = number(v)
    }
    for key in ["perks", "skills", "addictions"] {
        p[key] = array()
    }
    for key in ["cp", "prevcp", "pet"] {
        p[key] = Null
    }
    let g = &mut root["game"];
    g["dif"] = Num(2.);
    g["t_save"] = Num(0.);
    g["notes"] = list(["helpControl", "helpGl1", "helpGl2"].map(text));
    for key in ["objs", "quests", "lands", "triggers", "vendors", "npcs"] {
        g[key] = array()
    }
    let i = &mut root["invent"];
    for key in ["fav", "items", "vault", "weapons", "armors"] {
        i[key] = array()
    }
    for key in ["prevArmor", "cSpellId", "cAmulId", "cWeaponId"] {
        i[key] = text("")
    }
    i["cArmorId"] = text("pip");
    i["armors"]["pip"]["id"] = text("pip");
    i["armors"]["pip"]["lvl"] = Num(0.);
    i["armors"]["pip"]["hp"] = Num(5000.);
    root
}
fn quest(q: QuestSave) -> Val {
    let mut v = obj();
    v["id"] = Text(q.id.unwrap_or_default());
    v["state"] = number(q.state);
    v["est"] = number(q.est);
    v["gived"] = number(q.gived);
    v["invis"] = Bool(q.invis.unwrap_or(false));
    v["subs"] = array();
    for (id, child) in q.subs {
        v["subs"][&id] = quest(child)
    }
    v
}
fn read_quest(id: &str, v: &Val) -> QuestSave {
    QuestSave {
        id: Some(id.into()),
        state: v["state"].num() as i32,
        est: v["est"].num() as i32,
        gived: v["gived"].num() as i32,
        invis: Some(v["invis"].flag()),
        subs: v["subs"]
            .fields()
            .map(|(k, s)| (k.clone(), read_quest(k, s)))
            .chain(
                v["subs"]
                    .rows()
                    .iter()
                    .enumerate()
                    .map(|(n, s)| (n.to_string(), read_quest(&n.to_string(), s))),
            )
            .collect(),
    }
}
impl GameSession {
    fn snapshot(&self) -> Result<Val> {
        let mut root = self.air_save.clone().unwrap_or_else(fresh);
        let mut extra = obj();
        extra["version"] = Num(1.);
        extra["expedition"] = number(self.materials.campaign.expedition);
        extra["plantDifficulty"] = number(self.route.story.plant_difficulty);
        extra["nextPlant"] = Bool(self.route.next_plant);
        extra["plantSeed"] = number(self.materials.campaign.plant_seed);
        extra["at"] = location(self.room, self.world.sample(1.));
        if let Some((r, p)) = self.route.checkpoint {
            extra["checkpoint"] = location(r, p)
        }
        let l = &self.logic;
        let c = &l.rt;
        root["date"] = Num(std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as f64);
        root["est"] = Num(1.);
        root["hardInv"] = Bool(c.truth(c.get(l.world.clone(), "hardInv")?));
        let p = &mut root["pers"];
        let powers = &self.combat.powers;
        p["xp"] = Num(c.num(c.get(c.get(l.player.clone(), "pers")?, "xpCur")?));
        p["level"] = number(powers.level);
        p["skillPoint"] = number(powers.points);
        p["perkPoint"] = number(powers.perk_points);
        p["levelSkAdd"] = number(powers.skill_gain);
        p["perks"].ensure_array();
        if powers.telethrow > 0 {
            p["perks"]["telethrow"] = number(powers.telethrow);
        }
        if powers.selflevit > 0 {
            p["perks"]["selflevit"] = number(powers.selflevit);
        }
        if powers.levitation {
            p["perks"]["levitation"] = number(1);
        }
        if powers.pistol {
            p["perks"]["pistol"] = number(1);
        }
        if powers.warlock > 0 {
            p["perks"]["warlock"] = number(powers.warlock);
        }
        for (id, n) in &self.inventory.sold {
            extra["barSold"][id] = number(*n);
        }
        p["manaHP"] = Num((powers.mana / MAX_MANA).clamp(0., 1.));
        p["skills"].ensure_array();
        p["skills"]["tele"] = number(powers.tele);
        for (key, n) in AIR_SKILLS.into_iter().zip(powers.ranks) {
            p["skills"][key] = number(n.min(MAX_SKILL));
        }
        let h = self.combat.health;
        for (k, v) in crate::health::PARTS.into_iter().zip(h.parts) {
            p[k] = Num(v / crate::health::FULL);
        }
        extra["health"] = list([
            Num(self.combat.player_hp),
            Num(h.rad),
            Num(h.cut),
            Num(h.poison),
            Num(h.pending),
            number(h.timer),
        ]);
        let id = land_id(self.room);
        let cp = self.route.checkpoint_code.as_deref().filter(|s| {
            !s.is_empty() && self.route.checkpoint.is_some_and(|(r, _)| land_id(r) == id)
        });
        p["cp"] = cp.map(text).unwrap_or_default();
        if let Some(cp) = cp {
            p["prevcp"] = text(cp)
        }
        extra["ranks"] = list(powers.ranks.map(number));
        // Old Rust saves kept mana and all three ranks only in the extension.
        extra["persSkills"] = Bool(true);
        extra["flightTicks"] = number(powers.flight_ticks);
        extra["swimTicks"] = number(powers.swim_ticks);
        extra["magic"] = Num(powers.magic);
        extra["ap"] = Num(powers.ap);
        extra["holstered"] = Bool(self.combat.holstered);
        let inv = &mut root["invent"];
        inv["fav"].ensure_array();
        for (i, id) in self.inventory.favorites.iter().enumerate() {
            let slot = i + 1;
            let key = slot.to_string();
            let value = if id.is_empty() { Null } else { text(id) };
            if let Array(fields, rows) = &mut inv["fav"] {
                if let Some(v) = rows.get_mut(slot) {
                    *v = value;
                    fields.remove(&key);
                } else if !id.is_empty() || fields.contains_key(&key) {
                    fields.insert(key, value);
                }
            }
        }
        for k in ["weapons", "items", "armors"] {
            inv[k].ensure_array()
        }
        let items = c.get(l.invent.clone(), "items")?;
        for key in c.keys(items.clone())? {
            if key.is_empty() {
                continue;
            }
            let item = c.get(items.clone(), &key)?;
            if !c.truth(item.clone()) {
                continue;
            }
            // Invent.addLoad indexes AllData.item directly. Weapons and armor
            // also appear as Item wrappers in the client but have separate AIR arrays.
            let count = c.num(c.get(item.clone(), "kol")?).max(0.);
            if count == 0. && self.inventory.ground_items().any(|(_, _, id, _)| id == key) {
                for k in ["weapons", "armors"] {
                    if let Array(fields, _) = &mut inv[k] {
                        fields.remove(&key);
                    }
                }
            }
            if self.materials.item_ids.contains(&key) {
                inv["items"][&key] = Num(l
                    .armory
                    .borrow()
                    .reserve
                    .get(&key)
                    .copied()
                    .map(f64::from)
                    .unwrap_or(count));
            } else if count > 0. && c.text(c.get(item.clone(), "tip")?) == "armor" {
                let armor = c.get(item.clone(), "equipment")?;
                let a = &mut inv["armors"][&key];
                if c.truth(armor.clone()) {
                    a["id"] = text(&key);
                    for field in ["hp", "lvl"] {
                        a[field] = Num(c.num(c.get(armor.clone(), field)?))
                    }
                } else if matches!(a, Null) {
                    a["id"] = text(&key);
                    a["lvl"] = Num(0.);
                    a["hp"] = Num(c.num(c.get(c.get(item, "xml")?, "@hp")?).max(1.));
                }
            }
        }
        for (key, state) in &l.armory.borrow().weapons {
            let w = &mut inv["weapons"][key];
            w["id"] = text(key);
            w["ammo"] = Text(state.ammo.clone());
            w["hp"] = Num(state.hp);
            w["hold"] = Num(f64::from(state.loaded));
            w["remainsReload"] = Num(f64::from(state.loading));
            w["respect"] = Num(f64::from(state.respect));
            if state.recharge > 0 {
                w["remainsRecharge"] = Num(f64::from(state.remaining));
            }
            if matches!(w["variant"], Null) {
                w["variant"] = Num(0.)
            }
        }
        if let Some(active) = self.equipped_weapon_id() {
            inv["cWeaponId"] = Text(active);
        } else if self
            .materials
            .magazines
            .contains_key(inv["cWeaponId"].text())
            || self.materials.melee.contains_key(inv["cWeaponId"].text())
            || self
                .materials
                .explosives
                .contains_key(inv["cWeaponId"].text())
        {
            inv["cWeaponId"] = text("");
        }
        if self.inventory.armor.is_none() && inv["cArmorId"].text() != "pip" {
            inv["cArmorId"] = text("");
        }
        if let Some((id, _)) = &self.inventory.armor {
            inv["cArmorId"] = text(id);
        }
        let g = &mut root["game"];
        g["land"] = text(id);
        for k in ["lands", "quests", "objs"] {
            g[k].ensure_array()
        }
        let story = &self.route.story;
        for (k, a) in &story.game.lands {
            let v = &mut g["lands"][k];
            v["access"] = Bool(a.access);
            v["visited"] = Bool(a.visited || id == k);
            v["passed"] = Bool(a.passed);
            v["st"] = number(a.landStage);
            if id == k && cp.is_some() {
                v["cp"] = cp.map(text).unwrap_or_default()
            }
        }
        g["triggers"].ensure_array();
        for (k, v) in &story.game.triggers {
            use remains_import::Value;
            if k.is_empty() {
                continue;
            }
            g["triggers"][k] = match v {
                Value::Number(n) => Num(*n),
                Value::Text(s) => text(s),
                Value::Bool(b) => Bool(*b),
                _ => continue,
            };
        }
        let log = &story.game.quests;
        for (i, q) in log.entries.iter().enumerate() {
            if !q.sub
                && let Some(key) = &q.id
            {
                g["quests"][key] = quest(log.save(i))
            }
        }
        extra["read"] = list(story.read.iter().cloned().map(Text));
        extra["ally"] = Bool(story.ally);
        extra["stages"] = list(
            story
                .stages
                .iter()
                .map(|(k, n)| list([text(k), Num(*n as f64)])),
        );
        self.save_rooms(g, &mut extra);
        root["remainsRust"] = extra;
        Ok(root)
    }

    fn save_rooms(&self, g: &mut Val, x: &mut Val) {
        for (&coord, r) in &self.land {
            let row = &mut x["rooms"][&r.name];
            if self.route.seen.contains(&coord) || coord == self.room {
                row["seen"] = Bool(true);
            }
            let states = &self.route.states[&coord];
            let mut deltas = vec![];
            for (i, (d, s)) in r.grid.1.devices.iter().zip(states).enumerate() {
                let empty = d
                    .body
                    .is_some_and(|b| self.inventory.emptied.contains(&(coord, b)));
                let changed = s.open != d.open
                    || s.disabled != d.disabled
                    || s.locked != d.locked
                    || s.marked
                    || s.broken
                    || s.inside
                    || s.hp != d.hp
                    || s.pos.is_some()
                    || s.close_in > 0;
                if d.id == "checkpoint"
                    && !d.code.is_empty()
                    && (s.activated || self.route.checkpoint_code.as_deref() == Some(&d.code))
                {
                    let current = self.route.checkpoint_code.as_deref() == Some(&d.code);
                    g["objs"][&d.code]["act"] = number(if current { 2 } else { 1 });
                }
                if !d.code.is_empty() && (changed || empty || !matches!(g["objs"][&d.code], Null)) {
                    let o = &mut g["objs"][&d.code];
                    if d.gate || d.locked != s.locked {
                        o["lock"] = number(s.locked);
                        o["open"] = number(s.open as u8)
                    }
                    if empty {
                        o["loot"] = Num(1.)
                    }
                    if s.marked || o["sign"].flag() {
                        o["sign"] = number(s.marked as u8)
                    }
                }
                if changed {
                    deltas.push(list([
                        Num(i as f64),
                        Bool(s.open),
                        Bool(s.disabled),
                        number(s.locked),
                        Bool(s.marked),
                        Bool(s.broken),
                        Bool(s.inside),
                        number(s.hp),
                        number(s.close_in),
                        s.pos.map(|p| location(coord, p)).unwrap_or_default(),
                    ]))
                }
            }
            if !deltas.is_empty() {
                row["devices"] = list(deltas)
            }
            let bodies = &self.objects[&coord].bodies;
            row["empty"] = list(
                (0..bodies.len())
                    .filter(|i| self.inventory.emptied.contains(&(coord, *i)))
                    .map(|i| Num(i as f64)),
            );
            row["boxes"] = list(
                bodies
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| !b.spec.fixed)
                    .map(|(i, b)| list([Num(i as f64), location(coord, b.pos)])),
            );
            if let Some(base) = self.combat.original_rooms.get(&coord) {
                row["tiles"] = list(
                    r.grid
                        .0
                        .iter()
                        .zip(&base.0)
                        .enumerate()
                        .filter(|(_, (t, b))| t.hp < b.hp)
                        .map(|(i, (t, _))| list([Num(i as f64), number(t.hp)])),
                );
            }
            let enemies = if coord == self.room {
                Some(&self.combat.enemies)
            } else {
                self.combat.inactive.get(&coord)
            };
            if let Some(enemies) = enemies {
                row["enemies"] = list(
                    enemies
                        .iter()
                        .map(|e| if e.dead { Num(0.) } else { Num(e.hp) }),
                );
                row["spawns"] = obj();
                for e in enemies {
                    if let Some(spawn) = &e.spawn {
                        let key = format!("{}:{}", spawn.index, spawn.variant);
                        row["spawns"][&key] = list([
                            Num(if e.dead { 0. } else { e.hp }),
                            Bool(e.alerted),
                            Num(e.armor_hp),
                        ]);
                    }
                }
            } else if let Some(old) = &self.air_save {
                for key in ["enemies", "spawns"] {
                    row[key] = old["remainsRust"]["rooms"][&r.name][key].clone();
                }
            }
        }
        for (i, condition) in self.inventory.manual_drops() {
            x["manual"][&i.to_string()] =
                condition.map_or(Bool(true), |(hp, lvl)| list([Num(hp), number(lvl)]));
        }
        x["drops"] = list(
            self.inventory
                .ground_items()
                .map(|(r, p, id, n)| list([location(r, p), text(id), number(n)])),
        );
    }
    pub(crate) fn restore_enemies(&mut self) -> Result<()> {
        if let Some(old) = &self.air_save {
            let row = &old["remainsRust"]["rooms"][&self.land[&self.room].name];
            let mut legacy = row["enemies"].rows().iter();
            for enemy in &mut self.combat.enemies {
                let Some(spawn) = &enemy.spawn else { continue };
                let hp = if matches!(row["spawns"], Object(_)) {
                    let key = format!("{}:{}", spawn.index, spawn.variant);
                    let [hp, alerted, ..] = row["spawns"][&key].rows() else {
                        continue;
                    };
                    enemy.alerted = alerted.flag();
                    if let Some(armor) = row["spawns"][&key].rows().get(2) {
                        enemy.armor_hp = armor.num().clamp(0., enemy.armor_hp);
                    }
                    hp
                } else {
                    // Older saves predate both conditional turrets and slaver placements.
                    if !spawn.trigger.is_empty() || spawn.variant.starts_with("slaver") {
                        continue;
                    }
                    let Some(hp) = legacy.next() else { continue };
                    hp
                };
                enemy.hp = hp.num().clamp(0., enemy.max_hp);
                enemy.dead = enemy.hp == 0.;
                enemy.loot_dropped = enemy.dead;
            }
        }
        Ok(())
    }
    fn restore_rooms(&mut self, g: &Val, x: &Val) -> Result<()> {
        for (&coord, r) in &self.land {
            let row = &x["rooms"][&r.name];
            if row["seen"].flag() || coord == self.room {
                self.route.seen.insert(coord);
            }
            let states = self.route.states.get_mut(&coord).unwrap();
            let bodies = &mut self.objects.get_mut(&coord).unwrap().bodies;
            for (d, s) in r.grid.1.devices.iter().zip(states.iter_mut()) {
                let o = &g["objs"][&d.code];
                if d.code.is_empty() || matches!(o, Null) {
                    continue;
                }
                s.activated = d.id == "checkpoint" && o["act"].flag();
                if !matches!(o["open"], Null) {
                    s.open = o["open"].flag()
                }
                if !matches!(o["lock"], Null) {
                    s.locked = match o["lock"].num() as u8 {
                        101 | 102 => 0,
                        n => n,
                    }
                }
                s.marked = o["sign"].flag();
                if let Some(i) = d.body
                    && o["loot"].flag()
                {
                    self.inventory.emptied.insert((coord, i));
                }
            }
            for v in row["devices"].rows() {
                if let [i, open, off, lock, mark, broken, inside, hp, close, pos] = v.rows()
                    && let Some(s) = states.get_mut(i.num() as usize)
                {
                    s.open = open.flag();
                    s.disabled = off.flag();
                    s.locked = lock.num() as u8;
                    s.marked = mark.flag();
                    s.broken = broken.flag();
                    s.inside = inside.flag();
                    s.hp = hp.num() as u32;
                    s.close_in = close.num() as u32;
                    s.pos = position(pos, &self.land).map(|(_, p)| p);
                }
            }
            for v in row["empty"].rows() {
                let i = v.num() as usize;
                if i < bodies.len() {
                    self.inventory.emptied.insert((coord, i));
                }
            }
            for v in row["boxes"].rows() {
                if let [i, at] = v.rows()
                    && let Some(b) = bodies.get_mut(i.num() as usize)
                    && !b.spec.fixed
                    && let Some((_, p)) = position(at, &self.land)
                {
                    b.pos = p;
                    b.prev = p;
                }
            }
        }
        for (&coord, r) in &mut self.land {
            if let Some(base) = self.combat.original_rooms.get(&coord) {
                for (i, s) in self.route.states[&coord].iter().enumerate() {
                    if r.grid.1.devices[i].gate {
                        crate::route::apply_gate(&mut r.grid, base, i, s)
                    }
                }
            }
            for v in x["rooms"][&r.name]["tiles"].rows() {
                if let [i, hp] = v.rows()
                    && let Some(t) = r.grid.0.get_mut(i.num() as usize)
                    && !t.indestructible
                    && t.hp > 0
                {
                    t.hp = t.hp.min(hp.num() as u32);
                    if t.hp == 0 {
                        t.phis = 0;
                        t.front = None;
                        t.sprites = [0, 0];
                        t.shelf = false;
                        t.slope = 0;
                        t.quarter = 0
                    }
                }
            }
        }
        for (i, v) in x["drops"].rows().iter().enumerate() {
            if let [at, id, n] = v.rows()
                && let Some((room, p)) = position(at, &self.land)
                && valid_id(id.text())
                && n.num() > 0.
            {
                self.restore_drop(room, p, id.text(), n.num().min(1e7) as u32)?;
                let manual = &x["manual"][&i.to_string()];
                if let [hp, lvl] = manual.rows() {
                    self.mark_manual(Some((hp.num().max(0.), lvl.num() as i32)));
                } else if manual.flag() {
                    self.mark_manual(None);
                }
            }
        }
        Ok(())
    }

    fn restore_player(&mut self, root: &Val) -> Result<()> {
        let p = &root["pers"];
        let x = &root["remainsRust"];
        let powers = &mut self.combat.powers;
        powers.perk_points = p["perkPoint"].num().clamp(0., 100000.) as u32;
        powers.warlock = p["perks"]["warlock"].num().clamp(0., 3.) as u32;
        powers.tele = p["skills"]["tele"].num().clamp(0., 5.) as u32;
        powers.telethrow = p["perks"]["telethrow"].num().clamp(0., 2.) as u32;
        powers.selflevit = p["perks"]["selflevit"].num().clamp(0., 2.) as u8;
        powers.flight_ticks = x["flightTicks"].num().clamp(0., 3600.) as u16;
        powers.swim_ticks = x["swimTicks"].num().clamp(0., 9000.) as u16;
        powers.levitation = p["perks"]["levitation"].flag();
        powers.pistol = p["perks"]["pistol"].flag();
        if let n @ 1..=100 = p["levelSkAdd"].num() as u32 {
            powers.skill_gain = n;
        }
        for (id, n) in x["barSold"].fields() {
            if valid_id(id) {
                self.inventory.sold.insert(id.clone(), n.num() as u32);
            }
        }
        let fav = &root["invent"]["fav"];
        for (i, id) in self.inventory.favorites.iter_mut().enumerate() {
            let key = (i + 1).to_string();
            let name = fav.rows().get(i + 1).unwrap_or(&fav[&key]).text();
            if valid_id(name) {
                *id = name.to_owned();
            }
        }
        powers.level = p["level"].num().clamp(1., 1000.) as u32;
        powers.points = p["skillPoint"].num().clamp(0., 100000.) as u32;
        if x["version"].flag() {
            for (rank, n) in powers.ranks.iter_mut().zip(x["ranks"].rows()) {
                *rank = n.num().clamp(0., 100000.) as u32
            }
            powers.magic = x["magic"].num();
            powers.mana = x["mana"].num().clamp(0., MAX_MANA);
            powers.ap = x["ap"].num();
        }
        // Old imports can contain spent points from AIR and additional ranks
        // earned in the prototype. Both preceded the shared skill counters.
        if x["version"].flag() && !x["persSkills"].flag() {
            for (key, rank) in AIR_SKILLS.into_iter().zip(&mut powers.ranks) {
                *rank = rank
                    .saturating_add(p["skills"][key].num() as u32)
                    .min(MAX_SKILL);
            }
        } else {
            if let Num(mana) = p["manaHP"] {
                powers.mana = mana.clamp(0., 1.) * MAX_MANA;
            }
            for (key, rank) in AIR_SKILLS.into_iter().zip(&mut powers.ranks) {
                *rank = (p["skills"][key].num() as u32).min(MAX_SKILL);
            }
        }
        let h = &mut self.combat.health;
        for (i, key) in crate::health::PARTS.into_iter().enumerate() {
            h.parts[i] = match p[key] {
                Num(v) => v.clamp(0., 1.) * crate::health::FULL,
                _ => crate::health::FULL,
            };
        }
        let base = self.world.stats().hp;
        let hp = if let [hp, rad, cut, poison, pending, timer] = x["health"].rows() {
            h.rad = rad.num().clamp(0., base);
            h.cut = cut.num().max(0.);
            h.poison = poison.num().max(0.);
            h.pending = pending.num().max(0.);
            h.timer = timer.num().clamp(0., 30.) as u8;
            hp.num()
        } else {
            // AIR stores organ health. Earlier Rust saves also encoded HP in its mean.
            (base * h.parts.iter().sum::<f64>() / (4. * crate::health::FULL)).max(1.)
        };
        self.combat.player_hp = hp.clamp(0., h.limit(base));
        let l = &self.logic;
        let c = &l.rt;
        c.set(l.player.clone(), "hp", self.combat.player_hp.into())?;
        let pers = c.get(l.player.clone(), "pers")?;
        c.set(pers.clone(), "manaHP", powers.mana.into())?;
        let skills = c.get(pers.clone(), "skills")?;
        for key in c.keys(skills.clone())? {
            if let Num(n) = p["skills"][&key] {
                c.set(skills.clone(), &key, n.into())?;
            }
        }
        c.set(skills.clone(), "tele", powers.tele.into())?;
        for (key, n) in AIR_SKILLS.into_iter().zip(powers.ranks) {
            c.set(skills.clone(), key, n.into())?;
        }
        c.set(pers.clone(), "xpCur", p["xp"].num().clamp(0., 1e10).into())?;
        c.set(pers.clone(), "level", powers.level.into())?;
        c.set(pers.clone(), "skillPoint", powers.points.into())?;
        for (k, lvl) in [("xpPrev", powers.level - 1), ("xpNext", powers.level)] {
            let v = if lvl == 0 {
                0.into()
            } else {
                c.call(pers.clone(), "xpProgress", vec![lvl.into()])?
            };
            c.set(pers.clone(), k, v)?;
        }
        let inv = &root["invent"];
        for (id, n) in inv["items"].fields() {
            if n.num() > 0.
                && valid_id(id)
                && matches!(inv["weapons"][id], Null)
                && matches!(inv["armors"][id], Null)
            {
                l.receive(id, n.num().min(1e7) as u32, &self.materials)?;
            }
        }
        let guns = c.get(l.invent.clone(), "weapons")?;
        for (id, v) in inv["weapons"].fields() {
            if !valid_id(id)
                || (!self.materials.melee.contains_key(id)
                    && !self.materials.magazines.contains_key(id))
            {
                continue;
            }
            l.receive(id, 1, &self.materials)?;
            let gun = c.get(guns.clone(), id)?;
            if !c.truth(gun.clone()) {
                continue;
            }
            if let Num(n) = v["respect"] {
                c.set(gun.clone(), "respect", n.into())?;
            }
            {
                let mut a = l.armory.borrow_mut();
                let Some(w) = a.weapons.get_mut(id) else {
                    continue;
                };
                w.respect = v["respect"].num() as i32;
                if let Num(hp) = v["hp"] {
                    w.hp = hp.clamp(0., w.max_hp);
                }
                if let Num(loaded) = v["hold"] {
                    w.loaded = (loaded as u32).min(w.capacity);
                }
                if id == inv["cWeaponId"].text() {
                    w.loading = (v["remainsReload"].num() as u16).min(w.reload);
                }
                if w.recharge > 0
                    && let Num(timer) = v["remainsRecharge"]
                {
                    w.remaining = (timer as u16).clamp(1, w.recharge);
                }
                let ammo = v["ammo"].text();
                if self
                    .materials
                    .cartridges
                    .get(ammo)
                    .is_some_and(|round| round.base == w.ammo)
                {
                    l.item(ammo, &self.materials)?;
                    w.ammo = ammo.into();
                }
                c.set(gun.clone(), "ammo", w.ammo.clone().into())?;
                c.set(gun.clone(), "hp", w.hp.into())?;
                c.set(gun.clone(), "hold", w.loaded.into())?;
                c.set(gun.clone(), "t_rech", u32::from(w.remaining).into())?;
            }
            if id == inv["cWeaponId"].text() {
                l.select_weapon(id)?;
                self.combat.draw_weapon()
            }
        }
        let selected = inv["cWeaponId"].text();
        if self.materials.explosives.contains_key(selected)
            && l.armory
                .borrow()
                .reserve
                .get(selected)
                .is_some_and(|n| *n > 0)
        {
            l.armory.borrow_mut().equipped = Some(selected.into());
            self.combat.draw_weapon();
        }
        if x["holstered"].flag() {
            self.combat.holstered = true
        }
        let mut equipped = None;
        for (id, a) in inv["armors"].fields() {
            if id == "pip" || !valid_id(id) {
                continue;
            }
            l.receive(id, 1, &self.materials)?;
            let hp = if let Num(n) = a["hp"] { Some(n) } else { None };
            let armor = self.armor_item(id, a["lvl"].num() as i32, hp)?;
            if id == inv["cArmorId"].text() {
                equipped = Some((id.as_str(), armor))
            }
        }
        self.wear_armor(equipped)?;
        self.sync_health()?;
        self.set_hard_inventory(root["hardInv"].flag())
    }

    fn restore(&mut self, root: Val) -> Result<()> {
        let g = &root["game"];
        let x = &root["remainsRust"];
        let id = g["land"].text();
        let cp = root["pers"]["cp"].text();
        self.route.story.plant_difficulty = x["plantDifficulty"].num() as u32;
        self.route.next_plant = x["nextPlant"].flag();
        self.route.checkpoint = position(&x["checkpoint"], &self.land)
            .or_else(|| spawn(&self.land, id, cp))
            .or_else(|| Some((self.room, self.world.sample(1.))));
        if !cp.is_empty() {
            self.route.checkpoint_code = Some(cp.into())
        }
        self.restore_rooms(g, x)?;
        self.restore_empty()?;
        self.start_encounters()?;
        let story = &mut self.route.story;
        story.read = x["read"]
            .rows()
            .iter()
            .map(|s| s.text().to_owned())
            .collect();
        story.ally = x["ally"].flag();
        for row in x["stages"].rows() {
            if let [k, n] = row.rows() {
                story.stages.insert((k.text().into(), n.num() as usize));
            }
        }
        for (k, v) in g["lands"].fields() {
            if let Some(a) = story.game.lands.get_mut(k) {
                a.access |= v["access"].flag();
                a.visited = v["visited"].flag();
                a.passed = v["passed"].flag();
                a.landStage = v["st"].num() as i32;
                if !v["cp"].text().is_empty() {
                    a.lastCpCode = Some(v["cp"].text().into())
                }
            }
        }
        for (k, v) in g["triggers"].fields() {
            use remains_import::Value;
            let value = match v {
                Num(n) => Value::Number(*n),
                Text(s) => Value::Text(s.clone()),
                Bool(b) => Value::Bool(*b),
                _ => continue,
            };
            story.game.set_trigger(k, value);
        }
        for (k, q) in g["quests"].fields() {
            self.materials
                .campaign
                .add_quest(&mut story.game, k, Some(&read_quest(k, q)));
        }
        // Earlier factory saves tracked the expedition independently of LandAct.
        let run = self.materials.campaign.expedition;
        let completed = run.saturating_add(u32::from(self.route.next_plant));
        if let Some(plant) = story.game.lands.get_mut("random_plant") {
            plant.landStage = plant.landStage.max(completed.min(i32::MAX as u32) as i32);
            plant.upStage = self.route.next_plant;
        }
        if completed >= 3
            && let Some(nio) = story.game.lands.get_mut("nio")
        {
            nio.access = true;
        }
        if completed > 0 && !story.stages.contains(&("storyMain".to_owned(), 2)) {
            self.stage("storyMain", 2)?;
        }
        self.restore_player(&root)?;
        self.air_save = Some(root);
        self.spawn_pending(true)?;
        self.restore_enemies()
    }
    #[cfg(test)]
    pub(crate) fn round_trip_into(&self, target: &mut GameSession) -> Result<()> {
        target.restore(decode(&self.snapshot()?.bytes()).unwrap())
    }
    #[cfg(test)]
    pub(crate) fn reload_campaign(&self, dir: &Path) -> Result<GameSession> {
        let path = std::env::temp_dir().join(format!("remains-plant-{}.sav", std::process::id()));
        self.write_save(&path)?;
        let result = load(&path, dir, None);
        let _ = std::fs::remove_file(path);
        result
    }
    pub fn write_save(&self, path: &Path) -> Result<()> {
        let bytes = self.snapshot()?.bytes();
        if bytes.len() > MAX_FILE || decode(&bytes).is_none() {
            return Err(err("Слишком большой файл сохранения"));
        }
        let tmp = path.with_extension("sav.tmp");
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            std::fs::create_dir_all(path.parent().unwrap())?;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(tmp, path)
        };
        write().map_err(|e| err(&e.to_string()))
    }
}
const MAX_FILE: usize = 4 * 1024 * 1024;
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() < 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}
fn read_save(path: &Path) -> Result<Val> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| err(&e.to_string()))?;
    let Some(root) = decode(&bytes) else {
        return Err(err("Не удалось прочитать AMF3"));
    };
    if bytes.len() > MAX_FILE
        || root["est"].num() != 1.
        || !["game", "pers", "invent", "app"]
            .iter()
            .all(|k| matches!(root[k], Object(_)))
        || root["pers"]["dead"].flag()
        || root["remainsRust"]["version"].num() > 1.
    {
        return Err(err("Неподдерживаемое сохранение"));
    }
    Ok(root)
}
fn load(
    path: &Path,
    dir: &Path,
    bank: Option<&remains_import::player::sprites::WeaponBank>,
) -> Result<GameSession> {
    let root = read_save(path)?;
    let seed = root["remainsRust"]["plantSeed"].num() as u32;
    let (land, mut materials) = if seed == 0 {
        remains_import::load_route(dir)
    } else {
        remains_import::load_expedition(dir, seed, root["remainsRust"]["expedition"].num() as u32)
    }
    .map_err(|e| err(&e.to_string()))?;
    let id = root["game"]["land"].text();
    let cp = root["pers"]["cp"].text();
    let (room, start) = position(&root["remainsRust"]["at"], &land)
        .filter(|(r, _)| land_id(*r) == id)
        .or_else(|| spawn(&land, id, cp))
        .ok_or_else(|| err("Локация или контрольная точка ещё недоступна"))?;
    if let Some(bank) = bank {
        crate::graphics::enemy_atlas(dir, &mut materials, bank);
    }
    let mut world = World::with_stats(start, materials.player_stats);
    world.set_feel(Feel::RESPONSIVE);
    let mut s = GameSession::new(world, room, land, materials)?;
    s.restore(root)?;
    Ok(s)
}
impl crate::App {
    pub(crate) fn load_file(&mut self, path: &Path) {
        let attempt = || -> Result<GameSession> {
            let mut s = load(path, &self.root, self.weapons.as_ref())?;
            if let Some((w, _)) = &self.display {
                let size = w.inner_size();
                s.resize(size.width, size.height)?
            }
            Ok(s)
        };
        match attempt() {
            Ok(s) => {
                if s.materials.campaign.plant_seed != self.session.materials.campaign.plant_seed
                    && let Err(e) = self.textures.load_scenery(&self.root, &s.land)
                {
                    self.session
                        .route
                        .notice(format!("Не удалось загрузить оформление комнат — {e}"));
                    return;
                }
                self.session = s;
                self.lights.clear();
                self.pose = Default::default();
                self.paused = false;
                self.pip.dirty = true;
                self.reset_time();
                self.show_room();
                self.session.route.notice("Игра загружена".into());
            }
            Err(e) => self.session.route.notice(format!("Загрузка — {e:?}")),
        }
    }
    pub(crate) fn save_file(&mut self, slot: &str) {
        let path = self.root.join("RustSaves").join(slot);
        let msg = match self.session.write_save(&path) {
            Ok(()) => format!("Сохранено — {slot}"),
            Err(e) => format!("Сохранение — {e:?}"),
        };
        self.session.route.notice(msg)
    }
}

#[test]
#[ignore = "requires REMAINS_GAME and REMAINS_AIR_SAVE exported from a fresh AIR game"]
fn installed_portable_save() {
    let dir = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
    let source = std::path::PathBuf::from(std::env::var_os("REMAINS_AIR_SAVE").unwrap());
    let mut s = load(&source, &dir, None).unwrap();
    let code = "Ij1mxj7OxGSpiD7F";
    let checkpoint = spawn(&s.land, "begin", code).unwrap();
    s.route.checkpoint = Some(checkpoint);
    s.route.checkpoint_code = Some(code.into());
    assert_eq!(s.room, (0, 0));
    let out = std::env::temp_dir().join(format!("remains-save-{}", std::process::id()));
    for name in ["roundtrip", "new"] {
        if name == "new" {
            s.air_save = None;
        } else {
            s.logic.receive("mont", 1, &s.materials).unwrap();
            s.logic.receive("p32", 13, &s.materials).unwrap();
            s.logic.select_weapon("mont").unwrap();
            s.logic.receive("kombu", 1, &s.materials).unwrap();
            let armor = s.armor_item("kombu", 0, Some(1.)).unwrap();
            s.wear_armor(Some(("kombu", armor))).unwrap();
            s.combat.powers.mana = 150.;
            s.combat.powers.points = 3;
            s.train(0).unwrap();
            s.train(1).unwrap();
            s.train(1).unwrap();
            s.reward(123.).unwrap();
            s.route.story.read.insert("storyDial1".into());
            s.restore_drop(s.room, s.world.sample(1.), "p32", 2)
                .unwrap();
        }
        let path = out.join(format!("{name}.sav"));
        s.write_save(&path).unwrap();
        println!("SAV {}", path.display());
        let mut t = load(&path, &dir, None).unwrap();
        assert_eq!(t.equipped_weapon_id().as_deref(), Some("mont"));
        assert!(t.route.story.read.contains("storyDial1"));
        assert_eq!(t.inventory.ground_items().count(), 1);
        let c = &t.logic.rt;
        let defense = c.num(c.get(t.logic.player.clone(), "armor").unwrap());
        assert!((defense - 2.002).abs() < 1e-6, "worn armor: {defense}");
        let v = t.snapshot().unwrap();
        assert_eq!(v["invent"]["armors"]["kombu"]["hp"].num(), 1.);
        assert_eq!(v["invent"]["cArmorId"].text(), "kombu");
        assert_eq!(t.combat.powers.mana, 150.);
        assert_eq!(t.combat.powers.ranks, [1, 2, 0]);
        assert_eq!(v["pers"]["skills"]["magic"].num(), 2.);
        assert_eq!(v["pers"]["manaHP"].num(), 0.375);
        t.wear_armor(None).unwrap();
        let unequipped = t.snapshot().unwrap();
        assert_eq!(unequipped["invent"]["armors"]["kombu"]["hp"].num(), 1.);
        assert_ne!(unequipped["invent"]["cArmorId"].text(), "kombu");
        assert!(matches!(v["invent"]["items"]["mont"], Null));
        assert_eq!(v["invent"]["items"]["p32"].num(), 13.);
        assert_eq!(v["pers"]["xp"].num(), 123.);
        assert_eq!(v["pers"]["cp"].text(), code);
        t.return_to_checkpoint().unwrap();
        assert_eq!(t.room, checkpoint.0);
        assert_eq!(t.snapshot().unwrap()["pers"]["xp"].num(), 123.);
        assert_eq!(t.world.sample(1.).x, checkpoint.1.x);
        if name == "roundtrip" {
            assert_eq!(
                v["game"]["npcs"].fields().count(),
                read_save(&source).unwrap()["game"]["npcs"].fields().count()
            )
        }
    }
}
