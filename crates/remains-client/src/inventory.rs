//! Container availability and presentation. Invent, Item and Weapon own the live counts.
use crate::session::{GameSession, Logic};
use remains_import::{Coord, Materials};
use remains_logic::{Flow, Result, V};
use remains_sim::Point;
use winit::keyboard::KeyCode;

use crate::interaction::Target;

#[derive(Clone, Copy)]
pub(crate) struct ArmorMovement {
    pub radiation: f64,
    pub flight: bool,
    pub breath: f64,
    pub magic: f64,
}
impl Default for ArmorMovement {
    fn default() -> Self {
        Self {
            radiation: 1.,
            flight: false,
            breath: 1.,
            magic: 1.,
        }
    }
}

pub(crate) struct Stack {
    pub id: String,
    pub name: String,
    pub count: u32,
    pub kind: String,
    pub mass: f64,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ArmorStatus {
    pub kind: u32,
    pub stage: usize,
    pub energy: Option<f64>,
    condition: Option<f64>,
}

impl ArmorStatus {
    pub fn percent(self) -> String {
        self.condition
            .map_or_else(String::new, |v| format!("{v:.0}%"))
    }
}

impl GameSession {
    pub(crate) fn armor_status(&self, armor: &V) -> Result<ArmorStatus> {
        let c = &self.logic.rt;
        if !c.truth(armor.clone()) {
            return Ok(ArmorStatus::default());
        }
        let read = |field: &str| -> Result<f64> { Ok(c.num(c.get(armor.clone(), field)?)) };
        let (hp, max) = (read("hp")?, read("maxhp")?);
        let (mana, capacity) = (read("mana")?, read("maxmana")?);
        Ok(ArmorStatus {
            kind: read("tip")? as u32,
            stage: if max > 0. {
                remains_logic::injury_stage(hp, max).clamp(0., 4.) as usize
            } else {
                0
            },
            energy: (capacity > 0. && mana < capacity).then(|| mana / capacity),
            condition: (max > 0.).then(|| 100. * hp / max),
        })
    }
}

#[derive(Default)]
pub struct Inventory {
    pub(crate) open: bool,
    pub(crate) quick_item: Option<usize>,
    pub(crate) item_ticks: u8,
    pub(crate) favorites: [String; 9],
    pub(crate) trading: bool,
    pub(crate) sold: std::collections::BTreeMap<String, u32>,
    pub(crate) feedback: String,
    pub(crate) stacks: Vec<Stack>,
    pub(crate) page: usize,
    pub(crate) pages: usize,
    drops: Vec<LootDrop>,
    pub(crate) armor_movement: ArmorMovement,
    pub(crate) armor: Option<(String, V)>,
    pub(crate) category: u8,
    // Rendered text only. Never read back into gameplay.
    lines: Vec<String>,
}

enum Source {
    Container(usize),
    Ground(f64, f64),
}
struct LootDrop {
    pickup_delay: u8,
    manual: bool,
    condition: Option<(f64, i32)>,
    velocity: Point,
    room: Coord,
    source: Source,
    id: String,
    count: u32,
    item: V,
}

// fe.loc.Loot: jump is applied once to newly generated stacks, never on restore.
fn loot_impulse(combat: &mut crate::combat::CombatState) -> Point {
    Point {
        x: combat.next_rand() * 10. - 5.,
        y: combat.next_rand() * 5. - 10.,
    }
}

fn step_loot(grid: &remains_import::Grid, x: &mut f64, y: &mut f64, v: &mut Point) {
    use crate::combat::is_solid;
    v.y = (v.y + 1.).min(20.);
    let steps = v.x.abs().max(v.y.abs()).ceil().max(1.) as usize;
    for _ in 0..steps {
        let next_x = *x + v.x / steps as f64;
        if v.x != 0. {
            let edge = next_x + v.x.signum() * 8.;
            if is_solid(grid, edge, *y - 1.) || is_solid(grid, edge, *y - 15.) {
                v.x = -v.x;
            } else {
                *x = next_x;
            }
        }
        let next_y = *y + v.y / steps as f64;
        if v.y < 0. && is_solid(grid, *x, next_y - 16.) {
            v.y = 0.;
            continue;
        }
        if v.y > 0. {
            let row = (next_y / 40.).floor() as usize;
            let col = (*x / 40.).floor() as usize;
            let mut floor = (remains_import::HEIGHT * 40) as f64;
            if let Some(t) = grid.0.get(row * remains_import::WIDTH + col) {
                let top = t.top(row);
                if (t.phis != 0 || t.shelf) && *y <= top {
                    floor = top;
                }
            }
            for shelf in &grid.2 {
                if *x >= shelf.left && *x <= shelf.right && *y <= shelf.top {
                    floor = floor.min(shelf.top);
                }
            }
            if next_y >= floor {
                *y = floor;
                *v = Point::default();
                return;
            }
        }
        *y = next_y;
    }
}

pub const PAGE: usize = 8;
impl Inventory {
    pub(crate) fn forget_plant(&mut self) {
        self.drops
            .retain(|drop| drop.room.0 < remains_import::PLANT_X);
    }
    pub(crate) fn ground_items(
        &self,
    ) -> impl Iterator<Item = (Coord, remains_sim::Point, &str, u32)> {
        self.drops.iter().filter_map(|d| match d.source {
            Source::Ground(x, y) => {
                Some((d.room, remains_sim::Point { x, y }, d.id.as_str(), d.count))
            }
            _ => None,
        })
    }
    #[cfg(test)]
    pub(crate) fn ground(&self, room: Coord) -> Vec<(f64, f64)> {
        let mut positions = Vec::new();
        for d in &self.drops {
            if d.room == room
                && let Source::Ground(x, y) = d.source
                && !positions.contains(&(x, y))
            {
                positions.push((x, y));
            }
        }
        positions
    }
}

pub(crate) const BASE_CAPACITY: [f64; 5] = [7., 3., 40., 1000., 500.];
pub(crate) const CAPACITY_KEYS: [&str; 5] = ["maxmW", "maxmM", "maxm1", "maxm2", "maxm3"];

impl Logic {
    pub(crate) fn set_capacity(&self, base: [f64; 5]) -> Result<()> {
        self.capacity.set(base);
        let mut limits = base;
        limits[3] += self.gear.get().ammo;
        let pers = self.rt.get(self.player.clone(), "pers")?;
        for (key, value) in CAPACITY_KEYS.into_iter().zip(limits) {
            self.rt.set(pers.clone(), key, value.into())?;
        }
        self.rt.set(self.world.clone(), "checkLoot", true.into())?;
        self.apply_load()
    }

    // Pers.setInvParameters applies each item definition once, regardless of stack size.
    fn update_gear(&self, bonus: remains_import::GearBonus) -> Result<()> {
        if self.gear.replace(bonus).ammo != bonus.ammo {
            return self.set_capacity(self.capacity.get());
        }
        self.apply_load()
    }

    pub(crate) fn stack_count(&self, id: &str, item: &V) -> Result<u32> {
        if let Some(&n) = self.armory.borrow().reserve.get(id) {
            return Ok(n);
        }
        if !self.rt.truth(item.clone()) {
            return Ok(0);
        }
        Ok(self.rt.num(self.rt.get(item.clone(), "kol")?) as u32)
    }

    // @as3 partial fe.unit.Invent.calcMass | Sum live Item stacks by category after World.step requests a recount.
    pub(crate) fn recount_items(&self) -> Result<()> {
        let c = &self.rt;
        let items = c.get(self.invent.clone(), "items")?;
        let mut totals = [0.; 4];
        let mut bonus = remains_import::GearBonus::default();
        for id in c.keys(items.clone())? {
            let item = c.get(items.clone(), &id)?;
            let cat = c.num(c.get(item.clone(), "invCat")?) as usize;
            let count = c.num(c.get(item.clone(), "kol")?);
            if count > 0.
                && let Some(rule) = self.gear_rules.get(&id)
            {
                bonus += *rule;
            }
            let mass = c.num(c.get(item, "mass")?) * count;
            if cat >= totals.len() || !mass.is_finite() {
                return Err(Flow::Error(format!("Invalid item mass {id}")));
            }
            totals[cat] += mass;
        }
        let weights = c.get(self.invent.clone(), "mass")?;
        for (i, total) in totals.iter().enumerate() {
            c.set(weights.clone(), &i.to_string(), V::N(*total))?;
        }
        c.set(self.world.clone(), "checkLoot", true.into())?;
        self.update_gear(bonus)
    }

    // @as3 partial fe.unit.Invent.calcWeaponMass | Equipped and carried physical weapons. Spell inventory pending.
    pub(crate) fn recount_weapons(&self) -> Result<()> {
        let c = &self.rt;
        let total: f64 = self
            .armory
            .borrow()
            .weapons
            .values()
            .filter(|w| matches!(w.kind, 1..=3) && matches!(w.respect, 0 | 2))
            .map(|w| w.mass)
            .sum();
        c.set(self.invent.clone(), "massW", total.into())?;
        c.set(self.world.clone(), "checkLoot", true.into())?;
        self.apply_load()
    }

    pub(crate) fn apply_load(&self) -> Result<()> {
        use remains_sim::Pers;
        let c = &self.rt;
        let pers = c.get(self.player.clone(), "pers")?;
        let loc = c.get(self.player.clone(), "loc")?;
        let flag = |obj: &V, key| c.get(obj.clone(), key).map(|v| c.truth(v));
        let number = |obj: &V, key| c.get(obj.clone(), key).map(|v| c.num(v));
        let mass = c.get(self.invent.clone(), "mass")?;
        let load = if flag(&self.world, "hardInv")?
            && !flag(&self.world, "alicorn")?
            && !flag(&loc, "base")?
            && !flag(&loc, "train")?
        {
            Pers::burden(
                number(&self.invent, "massW")?,
                [number(&mass, "2")?, number(&mass, "3")?],
                [
                    number(&pers, "maxmW")?,
                    number(&pers, "maxm2")?,
                    number(&pers, "maxm3")?,
                ],
            )
        } else {
            0
        };
        let mut limits = self.movement.get();
        limits.load = load;
        for (k, v) in [
            ("speedShtr", f64::from(load)),
            ("maxSpeed", limits.cap()),
            ("jumpMult", limits.jump()),
            ("accelMult", limits.accel()),
        ] {
            c.set(pers.clone(), k, v.into())?;
        }
        c.set(self.player.clone(), "noStairs", (load >= 3).into())?;
        // Pers.invMassParam publishes the limits immediately, after Land.step.
        // This updates the GUI-visible fields without advancing the body again.
        limits.speeds(self.stats).publish(c, &self.player)?;
        self.movement.set(limits);
        Ok(())
    }

    pub(crate) fn item(&self, id: &str, data: &Materials) -> Result<V> {
        let c = &self.rt;
        let items = c.get(self.invent.clone(), "items")?;
        let old = c.get(items.clone(), id)?;
        if c.truth(old.clone()) {
            return Ok(old);
        }
        let item = self.make_item(id, data, 0)?;
        c.set(items, id, item)
    }

    // A drop has its own quantity. Item.checkAuto uses it for the weight check.
    pub(crate) fn make_item(&self, id: &str, data: &Materials, count: u32) -> Result<V> {
        let c = &self.rt;
        let item = c.instance("Item");
        for (k, v) in [
            ("id", id.into()),
            ("nazv", id.into()),
            (
                "invCat",
                if data.ammo_mass.contains_key(id) {
                    2.into()
                } else {
                    3.into()
                },
            ),
            (
                "mass",
                data.ammo_mass.get(id).copied().unwrap_or_default().into(),
            ),
        ] {
            c.set(item.clone(), k, v)?;
        }
        if data.all_data.is_some() {
            c.call(item.clone(), "Item", vec![V::Null, id.into(), 0.into()])?;
            if c.text(c.get(item.clone(), "nazv")?).starts_with('*') {
                // Res.txt uses a starred placeholder for missing translations.
                c.set(item.clone(), "nazv", id.into())?;
            }
            let mass = c.num(c.get(item.clone(), "mass")?);
            c.set(item.clone(), "mass", mass.into())?;
        }
        c.set(item.clone(), "kol", count.into())?;
        Ok(item)
    }

    fn equip(&self, selected: Option<&str>) -> Result<()> {
        let c = &self.rt;
        let mut movement = self.movement.get();
        let id = selected.map(str::to_owned);
        let gun = if let Some(key) = selected {
            c.get(c.get(self.invent.clone(), "weapons")?, key)?
        } else {
            V::Null
        };
        {
            let mut armory = self.armory.borrow_mut();
            if armory.equipped != id
                && let Some(previous) = armory.active_mut()
            {
                previous.loading = 0;
            }
            armory.equipped = id;
            movement.weapon_mass = armory.active().map_or(0., |w| w.handling_mass);
        }
        c.set(self.player.clone(), "currentWeapon", gun.clone())?;
        c.set(c.get(self.player.clone(), "childObjs")?, "0", gun)?;
        self.movement.set(movement);
        Ok(())
    }

    pub(crate) fn receive(&self, id: &str, count: u32, data: &Materials) -> Result<()> {
        let c = &self.rt;
        let entry = self.item(id, data)?;
        let mass = c.num(c.get(entry.clone(), "mass")?);
        let old = c.num(c.get(entry.clone(), "kol")?);
        if old + f64::from(count) > f64::from(i32::MAX) {
            return Err(Flow::Error(format!("Invalid stack {id}")));
        }
        c.call(
            self.invent.clone(),
            "plusItem",
            vec![id.into(), count.into()],
        )?;
        if old == 0.
            && count > 0
            && let Some(rule) = self.gear_rules.get(id)
        {
            let mut bonus = self.gear.get();
            bonus += *rule;
            self.update_gear(bonus)?;
        }
        if data.ammo_mass.contains_key(id) || data.explosives.contains_key(id) {
            *self
                .armory
                .borrow_mut()
                .reserve
                .entry(id.into())
                .or_default() += count;
        }
        // In normal mode AIR defers inventory mass until the next World.step.
        if mass != 0. && c.truth(c.get(self.world.clone(), "hardInv")?) {
            let weights = c.get(self.invent.clone(), "mass")?;
            let category = c.text(c.get(entry, "invCat")?);
            let total = c.num(c.get(weights.clone(), &category)?);
            c.set(weights, &category, (total + mass * f64::from(count)).into())?;
        }
        c.set(self.world.clone(), "calcMass", true.into())?;
        if let Some(spec) = data.melee.get(id).or_else(|| {
            data.magazines
                .get(id)
                .filter(|s| s.recharge > 0 || data.ammo_mass.contains_key(&s.ammo))
        }) {
            {
                let mut a = self.armory.borrow_mut();
                a.acquire(id, spec);
                a.weapons.get_mut(id).unwrap().mass = mass;
            }
            if !spec.ammo.is_empty() {
                self.item(&spec.ammo, data)?;
            }
            let weapons = c.get(self.invent.clone(), "weapons")?;
            let mut gun = c.get(weapons.clone(), id)?;
            if !c.truth(gun.clone()) {
                gun = c.instance("Weapon");
                for (field, v) in [
                    ("id", id.into()),
                    ("owner", self.player.clone()),
                    ("nazv", id.into()),
                    ("ammo", spec.ammo.clone().into()),
                    ("ammoBase", spec.ammo.clone().into()),
                    ("ammoTarg", spec.ammo.clone().into()),
                    ("holder", spec.capacity.into()),
                    (
                        "hold",
                        if spec.recharge > 0 {
                            spec.capacity.into()
                        } else {
                            0.into()
                        },
                    ),
                    ("recharg", u32::from(spec.recharge).into()),
                    ("t_rech", u32::from(spec.recharge).into()),
                    ("hp", spec.hp.into()),
                    ("maxhp", spec.hp.into()),
                    ("skill", spec.skill.into()),
                    ("lvl", spec.level.into()),
                    ("tip", spec.kind.into()),
                    ("respect", 0.into()),
                    ("mass", mass.into()),
                    ("massa", spec.handling_mass.unwrap_or_default().into()),
                    ("rashod", spec.rounds_per_shot.max(1).into()),
                    ("sndReload", "".into()),
                ] {
                    c.set(gun.clone(), field, v)?;
                }
                c.set(weapons, id, gun.clone())?;
                c.set(self.world.clone(), "calcMassW", true.into())?;
            }
        }
        Ok(())
    }

    pub(crate) fn set_reserve(&self, id: &str, count: u32) {
        let mut a = self.armory.borrow_mut();
        if let Some(n) = a.reserve.get_mut(id) {
            *n = count;
            if count == 0 && a.equipped.as_deref() == Some(id) && !a.weapons.contains_key(id) {
                a.equipped = None;
            }
        }
    }

    pub(crate) fn remove_weapon(&self, id: &str, data: &Materials) -> Result<Option<f64>> {
        let Some(w) = self.armory.borrow_mut().weapons.remove(id) else {
            return Ok(None);
        };
        if w.loaded > 0 && w.recharge == 0 {
            self.receive(&w.ammo, w.loaded, data)?;
        }
        if self.armory.borrow().equipped.as_deref() == Some(id) {
            self.equip(None)?;
        }
        let guns = self.rt.get(self.invent.clone(), "weapons")?;
        self.rt.set(guns, id, V::Null)?;
        self.recount_weapons()?;
        Ok(Some(w.hp))
    }

    fn current(&self) -> Result<V> {
        self.rt.get(self.player.clone(), "currentWeapon")
    }

    fn cycle(&self) -> Result<()> {
        let Some(id) = self.armory.borrow().next_id() else {
            return Ok(());
        };
        self.select_weapon(&id)
    }

    pub(crate) fn select_weapon(&self, id: &str) -> Result<()> {
        if !self.armory.borrow().weapons.contains_key(id) {
            return Ok(());
        }
        self.equip(Some(id))
    }

    pub(crate) fn project_weapon(&self) -> Result<()> {
        let state = self.armory.borrow();
        let Some(w) = state.active() else {
            return Ok(());
        };
        let gun = self.current()?;
        self.rt.set(gun.clone(), "hold", w.loaded.into())?;
        self.rt.set(gun.clone(), "hp", w.hp.into())?;
        self.rt.set(gun, "t_rech", u32::from(w.remaining).into())?;
        Ok(())
    }

    fn transfer(&self, unload: bool) -> Result<bool> {
        let Some((ammo, change)) = self.armory.borrow_mut().transfer(unload) else {
            return Ok(false);
        };
        let c = &self.rt;
        let rounds = c.get(c.get(self.invent.clone(), "items")?, &ammo)?;
        c.set(
            rounds.clone(),
            "kol",
            self.armory.borrow().reserve[&ammo].into(),
        )?;
        let weights = c.get(self.invent.clone(), "mass")?;
        let total = c.num(c.get(weights.clone(), "2")?);
        let mass = c.num(c.get(rounds, "mass")?);
        c.set(weights, "2", (total + change as f64 * mass).into())?;
        self.project_weapon()?;
        Ok(true)
    }

    fn readout(&self) -> Result<Option<(String, String)>> {
        let c = &self.rt;
        let a = self.armory.borrow();
        let Some(id) = a.equipped.clone() else {
            return Ok(None);
        };
        let Some(w) = a.active() else {
            let count = a.reserve.get(&id).copied().unwrap_or_default();
            return Ok(Some((id.clone(), format!("{id}  X {count}"))));
        };
        if w.capacity == 0 {
            return Ok(Some((id.clone(), format!("{id}  HP {:.0}", w.hp))));
        }
        let ammo = &w.ammo;
        let reserve = a.reserve.get(ammo).copied().unwrap_or_default();
        let holder = a.counter();
        // Keep the text field available to the AIR comparison adapter.
        c.set(
            c.get(self.gui.clone(), "holder")?,
            "htmlText",
            format!("<span>{holder}</span>").into(),
        )?;
        let state = if w.hp <= 0. {
            "BROKEN"
        } else if w.loading > 0 {
            "BUSY"
        } else if w.loaded >= w.cost {
            "READY"
        } else if reserve > 0 || w.recharge > 0 {
            "RELOAD"
        } else {
            "EMPTY"
        };
        let line = format!("{id}  {ammo}  {holder}  {state}");
        Ok(Some((id, line)))
    }
}

impl GameSession {
    pub(crate) fn restore_empty(&self) -> Result<()> {
        let c = &self.logic.rt;
        for &(room, i) in &self.route.emptied {
            if room != self.room {
                continue;
            }
            let inter = self.interaction(i)?;
            if c.truth(inter.clone()) {
                c.set(inter.clone(), "active", false.into())?;
                c.set(inter.clone(), "cont", "empty".into())?;
                c.set(inter, "saveLoot", 1.into())?;
            }
        }
        Ok(())
    }
}
impl Inventory {
    pub(crate) fn manual_drops(&self) -> impl Iterator<Item = (usize, Option<(f64, i32)>)> + '_ {
        self.drops
            .iter()
            .filter(|d| matches!(d.source, Source::Ground(..)))
            .enumerate()
            .filter_map(|(i, d)| d.manual.then_some((i, d.condition)))
    }
}
impl GameSession {
    pub(crate) fn activate_slot(&mut self, slot: usize) -> Result<()> {
        let id = self.inventory.favorites[slot].clone();
        if !id.is_empty() {
            self.activate_item(&id)?;
        }
        Ok(())
    }
    pub(crate) fn inventory_key(&mut self, id: &str, key: KeyCode) -> Result<()> {
        if !self.inventory.open || !self.inventory.stacks.iter().any(|stack| stack.id == id) {
            return Ok(());
        }
        if let Some(slot) = crate::controls::slot(key) {
            let fav = &mut self.inventory.favorites;
            let clear = fav[slot] == id;
            for old in fav.iter_mut() {
                if old == id {
                    old.clear();
                }
            }
            if !clear {
                fav[slot] = id.into();
            }
            return Ok(());
        }
        let c = &self.logic.rt;
        let item = self.logic.item(id, &self.materials)?;
        let n = self.quantity(id)?;
        if n == 0 || matches!(id, "pip" | "money") {
            return Ok(());
        }
        let kind = c.text(c.get(item.clone(), "tip")?);
        if matches!(kind.as_str(), "quest" | "key" | "note" | "spell")
            || !self.materials.prices.get(id).is_some_and(|v| v.0 > 0.)
        {
            self.inventory.feedback = self.help_text(self.label("client.noDrop", "client.noDrop"));
            return Ok(());
        }
        let mut condition = None;
        if n == 1 && kind == "weapon" {
            let Some(hp) = self.logic.remove_weapon(id, &self.materials)? else {
                return Ok(());
            };
            condition = Some((hp, 0));
            if self.equipped_weapon_id().is_none() {
                self.combat.holstered = true;
            }
        } else if n == 1 && kind == "armor" {
            let a = self.armor_item(id, 0, None)?;
            condition = Some((
                c.num(c.get(a.clone(), "hp")?),
                c.num(c.get(a, "lvl")?) as i32,
            ));
        }
        self.reduce_stack(id, item, n - 1)?;
        let pos = self.world.sample(1.);
        let source = self.drop_spot(pos.x, pos.y);
        self.restore_drop(self.room, pos, id, 1)?;
        self.inventory.drops.last_mut().unwrap().source = source;
        self.mark_manual(condition);
        self.refresh_after_trade_or_drop()?;
        self.refresh_panel(KeyCode::Tab)
    }
    pub(crate) fn mark_manual(&mut self, condition: Option<(f64, i32)>) {
        if let Some(drop) = self.inventory.drops.last_mut() {
            drop.manual = true;
            drop.condition = condition;
        }
    }
    pub(crate) fn restore_drop(
        &mut self,
        room: Coord,
        p: remains_sim::Point,
        id: &str,
        count: u32,
    ) -> Result<()> {
        let item = self.logic.make_item(id, &self.materials, count)?;
        self.inventory.drops.push(LootDrop {
            manual: false,
            condition: None,
            room,
            source: Source::Ground(p.x, p.y),
            id: id.into(),
            count,
            item,
            velocity: Point::default(),
            pickup_delay: 0,
        });
        Ok(())
    }
    pub(crate) fn available(&self, i: usize) -> bool {
        self.land[&self.room]
            .grid
            .1
            .boxes
            .get(i)
            .is_some_and(|b| !b.contents.is_empty())
            && !self.route.emptied.contains(&(self.room, i))
    }

    pub(crate) fn pickup_distance(&self, i: usize) -> Option<f64> {
        let b = &self.objects[&self.room].bodies[i];
        self.action_distance(
            b.pos,
            Point {
                x: b.pos.x,
                y: b.pos.y - b.spec.height * 0.5,
            },
            None,
        )
    }

    // Species rolls from LootGen.lootDrop. A kill may legitimately yield no items.
    // Keep stacks from a single source separately visible and clickable.
    fn drop_spot(&self, x: f64, y: f64) -> Source {
        let grid = &self.land[&self.room].grid;
        for dx in [0., 24., -24., 48., -48., 72., -72.] {
            let at = x + dx;
            if !crate::combat::is_solid(grid, at, y - 1.)
                && !self.inventory.ground_items().any(|(room, pos, _, _)| {
                    room == self.room && (pos.x - at).abs() < 22. && (pos.y - y).abs() < 24.
                })
            {
                return Source::Ground(at, y);
            }
        }
        Source::Ground(x, y)
    }
    pub(crate) fn encounter_loot(
        &mut self,
        spawn: &remains_import::EnemySpawn,
        x: f64,
        y: f64,
    ) -> Result<()> {
        let c = &self.logic.rt;
        for id in &spawn.quest_items {
            self.inventory.drops.push(LootDrop {
                manual: false,
                condition: None,
                pickup_delay: 15,
                velocity: loot_impulse(&mut self.combat),
                room: self.room,
                source: Source::Ground(x, y),
                id: id.clone(),
                count: 1,
                item: self.logic.make_item(id, &self.materials, 1)?,
            });
        }
        if spawn.no_drop {
            return Ok(());
        }
        let rolls: &[(&str, f64)] = match spawn.kind.as_str() {
            "rat" => &[("ratliver", 0.35), ("rattail", 0.25), ("meat", 0.1)],
            "molerat" => &[("ratliver", 0.5), ("molefat", 1.), ("meat", 0.25)],
            "bloodwing" => &[("wingmembrane", 0.2), ("vampfang", 0.16)],
            "bloat" => &[("bloatwing", 0.2), ("bloateye", 0.1)],
            "ebloat" => &[("essence", 1.)],
            "turret" => &[("scrap", 0.5), ("frag", 0.35)],
            "raider" => return self.humanoid_loot(x, y, Some(&spawn.weapon)),
            _ => &[],
        };
        for &(id, chance) in rolls {
            if c.random() < chance {
                self.inventory.drops.push(LootDrop {
                    manual: false,
                    condition: None,
                    pickup_delay: if self.combat.campaign { 15 } else { 0 },
                    velocity: loot_impulse(&mut self.combat),
                    room: self.room,
                    source: Source::Ground(x, y),
                    id: id.into(),
                    count: 1,
                    item: self.logic.make_item(id, &self.materials, 1)?,
                });
            }
        }
        Ok(())
    }

    pub(crate) fn raider_loot(&mut self, x: f64, y: f64) -> Result<()> {
        self.humanoid_loot(x, y, None)
    }

    fn humanoid_loot(&mut self, x: f64, y: f64, weapon: Option<&str>) -> Result<()> {
        let c = &self.logic.rt;
        let generator = c.class("LootGen");
        if !c.truth(c.get(generator.clone(), "arr")?) {
            c.call(generator.clone(), "init", vec![])?;
        }
        let mut stacks = std::collections::BTreeMap::new();
        // Keep the first encounter playable even with an unlucky roll.
        if weapon.is_none() && !self.combat.enemies.iter().any(|e| e.loot_dropped) {
            stacks.insert("pot1".to_owned(), 1);
            stacks.insert("kombu".to_owned(), 1);
        }
        if let Some(id) = weapon {
            if let Some(w) = self.materials.magazines.get(id) {
                if w.recharge == 0 {
                    stacks.insert(w.ammo.clone(), 1 + (c.random() * w.capacity as f64) as u32);
                }
                stacks.insert(id.to_owned(), 1);
            }
        } else {
            stacks.insert("p32".to_owned(), 3 + (c.random() * 5.) as u32);
        }
        for (category, chance) in [("money", 1.), ("med", 0.6), ("stuff", 0.5), ("a", 0.4)] {
            if c.random() >= chance {
                continue;
            }
            let pick = c.call(generator.clone(), "getRandom", vec![category.into()])?;
            if c.truth(pick.clone()) {
                let count = match category {
                    "money" => 2 + (c.random() * 14.) as u32,
                    "a" => 3,
                    _ => 1,
                };
                *stacks.entry(c.text(pick)).or_default() += count;
            }
        }
        for (id, count) in stacks {
            self.inventory.drops.push(LootDrop {
                manual: false,
                condition: None,
                pickup_delay: if self.combat.campaign { 15 } else { 0 },
                velocity: loot_impulse(&mut self.combat),
                room: self.room,
                source: Source::Ground(x, y),
                id: id.clone(),
                count,
                item: self.logic.make_item(&id, &self.materials, count)?,
            });
        }
        Ok(())
    }

    fn drop_distance(&self, drop: &LootDrop) -> Option<f64> {
        match drop.source {
            Source::Container(i) => self.pickup_distance(i),
            Source::Ground(x, y) => {
                let p = self.world.sample(1.);
                let d = (p.x - x).hypot(p.y - y);
                if d > 75. {
                    return None;
                }
                self.action_distance(Point { x, y }, Point { x, y: y - 8. }, None)
            }
        }
    }

    pub(crate) fn aimed_drop(&self, at: Point) -> Option<usize> {
        self.inventory
            .drops
            .iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let Source::Ground(x, y) = d.source else {
                    return None;
                };
                let distance = (at.x - x).hypot(at.y - y + 8.);
                (d.room == self.room && distance < 18. && self.drop_distance(d).is_some())
                    .then_some((i, distance))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    pub(crate) fn nearby_drop(&self) -> Option<usize> {
        self.inventory
            .drops
            .iter()
            .enumerate()
            .filter(|(_, d)| d.room == self.room)
            .filter_map(|(i, d)| self.drop_distance(d).map(|dist| (i, dist)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    #[cfg(test)]
    pub(crate) fn collect_quest_drop(&mut self, id: &str) -> Result<()> {
        let i = self
            .inventory
            .drops
            .iter()
            .position(|d| d.room == self.room && d.id == id)
            .unwrap();
        self.collect_drop(i)
    }

    pub(crate) fn collect_drop(&mut self, i: usize) -> Result<()> {
        let drop = &self.inventory.drops[i];
        self.logic.receive(&drop.id, drop.count, &self.materials)?;
        if let Some((hp, lvl)) = drop.condition {
            let c = &self.logic.rt;
            let gun = c.get(c.get(self.logic.invent.clone(), "weapons")?, &drop.id)?;
            if c.truth(gun.clone()) {
                if let Some(w) = self.logic.armory.borrow_mut().weapons.get_mut(&drop.id) {
                    w.hp = hp.clamp(0., w.max_hp);
                }
                c.set(gun, "hp", hp.into())?;
            } else {
                self.armor_item(&drop.id, lvl, Some(hp))?;
            }
        }
        let collected = self.inventory.drops.remove(i);
        self.pickup_event(&collected.id, collected.count)
    }

    pub(crate) fn retry_pickup(&mut self) -> Result<()> {
        let grid = &self.land[&self.room].grid;
        for drop in self
            .inventory
            .drops
            .iter_mut()
            .filter(|d| d.room == self.room)
        {
            if let Source::Ground(x, y) = &mut drop.source {
                drop.pickup_delay = drop.pickup_delay.saturating_sub(1);
                step_loot(grid, x, y, &mut drop.velocity);
            }
        }
        if self.inventory.open || self.interaction.hold.is_some() || self.inventory.drops.is_empty()
        {
            return Ok(());
        }
        let mut i = 0;
        let mut changed = false;
        while i < self.inventory.drops.len() {
            let drop = &self.inventory.drops[i];
            if drop.room == self.room
                && !drop.manual
                && drop.pickup_delay == 0
                && self.drop_distance(drop).is_some()
                && self.auto_pickup(&drop.item)?
            {
                self.collect_drop(i)?;
                changed = true;
            } else {
                i += 1;
            }
        }
        if changed {
            self.refresh_panel(KeyCode::KeyF)?;
        }
        Ok(())
    }

    fn auto_pickup(&self, item: &V) -> Result<bool> {
        let c = &self.logic.rt;
        Ok(c.truth(c.call(item.clone(), "checkAuto", vec![])?))
    }

    pub fn nearby(&self) -> Option<usize> {
        let grid = &self.land[&self.room].grid;
        self.objects[&self.room]
            .bodies
            .iter()
            .enumerate()
            .filter_map(|(i, _)| {
                if !self.body_enabled(i)
                    || grid.1.boxes[i].contents.is_empty()
                    || !self.available(i)
                {
                    return None;
                }
                self.pickup_distance(i).map(|distance| (i, distance))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    pub(crate) fn take_container(&mut self, i: usize) -> Result<()> {
        if !self.body_enabled(i) || !self.available(i) {
            return Ok(());
        }
        let inter = self.interaction(i)?;
        let c = &self.logic.rt;
        let contents = &self.land[&self.room].grid.1.boxes[i].contents;
        // Check the whole transfer before crediting any stack, including repeated ids.
        let mut totals = std::collections::BTreeMap::new();
        let mut transfers = Vec::with_capacity(contents.len());
        for stack in contents {
            // Item.as uses nkol as a condition selector for equipment.
            let entry = self.logic.item(&stack.id, &self.materials)?;
            let count = match c.text(c.get(entry, "tip")?).as_str() {
                "weapon" | "armor" => 1,
                _ => stack.count,
            };
            transfers.push((stack, count));
            *totals.entry(&stack.id).or_insert(0_u64) += u64::from(count);
        }
        for (id, count) in totals {
            let entry = self.logic.item(id, &self.materials)?;
            let previous = c.num(c.get(entry, "kol")?);
            if previous + count as f64 > f64::from(i32::MAX) {
                return Err(Flow::Error(format!("Invalid stack {id}")));
            }
        }
        let mut received = Vec::new();
        for (stack, count) in transfers {
            if self.materials.all_data.is_some() {
                let item = self.logic.make_item(&stack.id, &self.materials, count)?;
                if self.combat.campaign || !self.auto_pickup(&item)? {
                    self.inventory.drops.push(LootDrop {
                        manual: false,
                        condition: None,
                        pickup_delay: if self.combat.campaign { 15 } else { 0 },
                        velocity: loot_impulse(&mut self.combat),
                        room: self.room,
                        source: if self.combat.campaign {
                            let b = &self.objects[&self.room].bodies[i];
                            let y = b.pos.y - b.spec.height.min(36.);
                            Source::Ground(b.pos.x, y)
                        } else {
                            Source::Container(i)
                        },
                        id: stack.id.clone(),
                        count,
                        item,
                    });
                    continue;
                }
            }
            self.logic
                .receive(&stack.id, stack.count, &self.materials)?;
            received.push((stack.id.clone(), count));
        }
        // The AS3 display is a projection. Only the room authorizes a second transfer.
        self.route.emptied.insert((self.room, i));
        c.set(inter.clone(), "active", false.into())?;
        c.set(inter.clone(), "cont", "empty".into())?;
        c.set(inter.clone(), "actionText", "".into())?;
        if contents.iter().any(|entry| entry.important) {
            c.call(inter, "receipt", vec![])?;
        } else {
            c.set(inter, "saveLoot", 1.into())?;
        }
        self.container_event(i)?;
        for (id, count) in received {
            self.pickup_event(&id, count)?;
        }
        Ok(())
    }

    pub(crate) fn select_category(&mut self, category: u8) -> Result<()> {
        if self.inventory.open && (1..=5).contains(&category) {
            self.inventory.feedback.clear();
            self.inventory.category = category;
            self.inventory.page = 0;
            self.refresh_panel(KeyCode::Tab)?;
        }
        Ok(())
    }

    // Build the same Armor for a pickup and for Invent.addLoad. The item owns
    // durability even while another suit is equipped.
    pub(crate) fn armor_item(&self, id: &str, level: i32, hp: Option<f64>) -> Result<V> {
        let c = &self.logic.rt;
        let item = self.logic.item(id, &self.materials)?;
        let existing = c.get(item.clone(), "equipment")?;
        if c.truth(existing.clone()) {
            return Ok(existing);
        }
        let armor = c.instance("Armor");
        // Class defaults for optional XML attributes omitted by some suits.
        for (key, n) in [
            ("radVul", 1),
            ("tip", 1),
            ("maxhp", 100),
            ("armor", 0),
            ("marmor", 0),
            ("armor_qual", 0),
        ] {
            c.set(armor.clone(), key, n.into())?;
        }
        c.call(armor.clone(), "Armor", vec![id.into(), level.into()])?;
        let max = c.num(c.get(armor.clone(), "maxhp")?);
        if !max.is_finite() || max <= 0. {
            return Err(Flow::Error(format!("Invalid armor {id}")));
        }
        c.set(armor.clone(), "hp", hp.unwrap_or(max).clamp(0., max).into())?;
        c.set(armor.clone(), "owner", self.logic.player.clone())?;
        c.set(item, "equipment", armor.clone())?;
        Ok(armor)
    }

    pub(crate) fn wear_armor(&mut self, next: Option<(&str, V)>) -> Result<()> {
        let c = &self.logic.rt;
        if let Some((_, old)) = self.inventory.armor.take() {
            c.set(old, "active", false.into())?;
        }
        if let Some((id, armor)) = next {
            c.set(armor.clone(), "active", true.into())?;
            c.call(armor.clone(), "setArmor", vec![])?;
            self.inventory.armor_movement = ArmorMovement {
                radiation: c.num(c.get(armor.clone(), "radVul")?),
                flight: c.truth(c.get(armor.clone(), "ableFly")?),
                breath: c.num(c.get(armor.clone(), "h2oMult")?),
                magic: c.num(c.get(armor.clone(), "magicMult")?),
            };
            c.set(self.logic.player.clone(), "currentArmor", armor.clone())?;
            self.inventory.armor = Some((id.into(), armor));
        } else {
            self.inventory.armor_movement = ArmorMovement::default();
            c.set(self.logic.player.clone(), "currentArmor", V::Null)?;
            for field in ["armor", "marmor", "armor_qual"] {
                c.set(self.logic.player.clone(), field, 0.into())?;
            }
        }
        self.sync_health()
    }

    pub(crate) fn equip_visible(&mut self, id: &str) -> Result<()> {
        if !self.inventory.open || !self.inventory.stacks.iter().any(|stack| stack.id == id) {
            return Ok(());
        }
        self.activate_item(id)
    }
    fn activate_item(&mut self, id: &str) -> Result<()> {
        let c = &self.logic.rt;
        let item = self.logic.item(id, &self.materials)?;
        if self.quantity(id)? == 0 {
            return Ok(());
        }
        self.inventory.feedback.clear();
        let kind = c.text(c.get(item, "tip")?);
        if self.materials.explosives.contains_key(id) {
            self.logic.equip(None)?;
            self.logic.armory.borrow_mut().equipped = Some(id.into());
            self.combat.draw_weapon();
            return self.refresh_panel(KeyCode::KeyQ);
        }
        if let Some(round) = self.materials.cartridges.get(id) {
            let compatible = self
                .equipped_weapon_id()
                .and_then(|gun| self.materials.magazines.get(&gun))
                .is_some_and(|s| s.ammo == round.base && s.recharge == 0);
            if compatible {
                let changed = self
                    .logic
                    .armory
                    .borrow()
                    .active()
                    .is_some_and(|w| w.ammo != id);
                if changed {
                    self.logic.transfer(true)?;
                    self.logic.armory.borrow_mut().active_mut().unwrap().ammo = id.into();
                    let gun = self.logic.current()?;
                    c.set(gun.clone(), "ammo", id.into())?;
                    c.set(gun, "ammoTarg", id.into())?;
                }
                self.logic.transfer(false)?;
            } else {
                self.inventory.feedback = self.help_text(self.label("client.ammo", "client.ammo"));
            }
            return self.refresh_panel(KeyCode::KeyR);
        }
        if kind != "weapon" && kind != "armor" {
            if !self.heal(id)? {
                self.inventory.feedback = self.help_text(self.label("info.noPerk", "info.noPerk"));
            }
            return self.refresh_panel(KeyCode::KeyF);
        }
        if kind == "armor" {
            if self
                .inventory
                .armor
                .as_ref()
                .is_some_and(|(active, _)| active == id)
            {
                self.wear_armor(None)?;
            } else {
                let armor = self.armor_item(id, 0, None)?;
                self.wear_armor(Some((id, armor)))?;
            }
            return self.refresh_panel(KeyCode::KeyQ);
        }

        if self.logic.armory.borrow().weapons.contains_key(id) {
            self.logic.select_weapon(id)?;
            self.combat.draw_weapon();
            self.refresh_panel(KeyCode::KeyQ)?;
        }
        Ok(())
    }

    // Drop and sale share the same last-copy rules. Read the equipped ID before
    // set_reserve clears a depleted throwable.
    pub(crate) fn refresh_after_trade_or_drop(&mut self) -> Result<()> {
        self.logic.recount_items()?;
        self.combat.powers.ap = self.combat.powers.ap.min(self.ap_limit());
        Ok(())
    }

    pub(crate) fn reduce_stack(&mut self, id: &str, item: V, remaining: u32) -> Result<()> {
        let c = &self.logic.rt;
        c.set(item.clone(), "kol", remaining.into())?;
        let equipped = self.logic.armory.borrow().equipped.as_deref() == Some(id);
        self.logic.set_reserve(id, remaining);
        if remaining > 0 {
            return Ok(());
        }
        if c.text(c.get(item.clone(), "tip")?) == "armor" {
            c.set(item, "equipment", V::Null)?;
            if self.inventory.armor.as_ref().is_some_and(|(a, _)| a == id) {
                self.wear_armor(None)?;
            }
        }
        if equipped && self.materials.explosives.contains_key(id) {
            self.logic.equip(None)?;
            self.combat.holstered = true;
        }
        if self
            .inventory
            .quick_item
            .is_some_and(|i| self.materials.quick_items[i] == id)
        {
            self.show_item(0)?;
        }
        Ok(())
    }

    pub(crate) fn show_item(&mut self, direction: isize) -> Result<()> {
        let ids = &self.materials.quick_items;
        let len = ids.len() as isize;
        let step = if direction < 0 { -1 } else { 1 };
        let start = self
            .inventory
            .quick_item
            .map_or(if step < 0 { len - 1 } else { 0 }, |i| {
                i as isize + direction
            });
        let mut selected = None;
        for offset in 0..len {
            let i = (start + step * offset).rem_euclid(len) as usize;
            if self.quantity(&ids[i])? > 0 {
                selected = Some(i);
                break;
            }
        }
        self.inventory.quick_item = selected;
        self.inventory.item_ticks = if selected.is_some() { 200 } else { 0 };
        Ok(())
    }

    pub(crate) fn treatment(&self, key: &str) -> Result<Option<(&str, Option<usize>)>> {
        let h = self.combat.health;
        let medic = self.combat.powers.mastery("medic");
        let choices: &[&str] = match key {
            "hp" => {
                let need = h.limit(self.world.stats().hp) - self.combat.player_hp - h.pending;
                if need < 1. {
                    return Ok(None);
                }
                let mult = self.combat.powers.stats(&self.materials).healing;
                let c = &self.logic.rt;
                let mut best = None;
                let mut distance = f64::INFINITY;
                for id in ["pot1", "pot2", "pot3"] {
                    if self.quantity(id)? == 0 {
                        continue;
                    }
                    let xml = c.get(self.logic.item(id, &self.materials)?, "xml")?;
                    let total = c.num(c.get(xml.clone(), "@hhp")?) + c.num(c.get(xml, "@hhplong")?);
                    let score = (total * mult - need).abs();
                    if score < distance {
                        best = Some((id, None));
                        distance = score;
                    }
                }
                return Ok(best);
            }
            "mana" if self.combat.powers.mana < crate::powers::MAX_MANA => {
                &["potm1", "potm2", "potm3"]
            }
            "blood" if h.parts[3] < h.organ_max && medic >= 1 => &["bloodpak"],
            "cut" if h.cut > 0. => &["pot0"],
            "poison" if h.poison > 0. => &["antidote"],
            "rad" if h.rad > 0. => &["antiradin"],
            "head" | "tors" | "legs" => {
                let i = match key {
                    "head" => 0,
                    "tors" => 1,
                    _ => 2,
                };
                let missing = h.organ_max - h.parts[i];
                let mut best = None;
                let mut distance = f64::INFINITY;
                for (id, min, amount) in &self.materials.organ_kits {
                    let score = (amount - missing + 25.).abs();
                    if missing > 0. && medic >= *min && score < distance && self.quantity(id)? > 0 {
                        best = Some((id.as_str(), Some(i)));
                        distance = score;
                    }
                }
                return Ok(best);
            }
            _ => return Ok(None),
        };
        for &id in choices {
            if self.quantity(id)? > 0 {
                return Ok(Some((id, None)));
            }
        }
        Ok(None)
    }
    pub(crate) fn treat(&mut self, key: &str) -> Result<()> {
        if let Some((id, target)) = self.treatment(key)? {
            let item = id.to_owned();
            if self.heal_part(&item, target)? {
                self.refresh_panel(KeyCode::Tab)?;
            }
        }
        Ok(())
    }
    fn heal(&mut self, id: &str) -> Result<bool> {
        self.heal_part(id, None)
    }
    fn heal_part(&mut self, id: &str, target: Option<usize>) -> Result<bool> {
        if self.combat.defeated() {
            return Ok(false);
        }
        let c = &self.logic.rt;
        let item = c.get(c.get(self.logic.invent.clone(), "items")?, id)?;
        if !c.truth(item.clone()) {
            return Ok(false);
        }
        let count = c.num(c.get(item.clone(), "kol")?);
        if count < 1. {
            return Ok(false);
        }
        let xml = c.get(item.clone(), "xml")?;
        if !c.truth(xml.clone()) {
            return Ok(false);
        }
        if !self.apply_medicine(xml, target)? {
            return Ok(false);
        }
        let c = &self.logic.rt;
        c.set(item, "kol", (count - 1.).into())?;
        c.set(self.logic.world.clone(), "calcMass", true.into())?;
        self.logic.recount_items()?;
        if self
            .inventory
            .quick_item
            .is_some_and(|i| self.materials.quick_items[i] == id)
        {
            self.show_item(0)?;
        }
        Ok(true)
    }

    pub(crate) fn begin_reload(&mut self) -> Result<()> {
        if !self.logic.armory.borrow_mut().begin_reload() {
            return Ok(());
        }
        if self
            .logic
            .armory
            .borrow()
            .active()
            .is_some_and(|w| w.loading == 0)
        {
            self.logic.transfer(false)?;
        }
        if !self.combat.holstered {
            self.combat.reload_pose = 14;
        }
        Ok(())
    }

    pub(crate) fn equip_range(&mut self) -> Result<()> {
        for (gun, ammo) in [("r32", "p32"), ("p10mm", "p10")] {
            self.logic.receive(gun, 1, &self.materials)?;
            self.logic.receive(ammo, 120, &self.materials)?;
            self.logic.select_weapon(gun)?;
            self.logic.transfer(false)?;
        }
        self.combat.draw_weapon();
        self.refresh_panel(KeyCode::KeyL)
    }

    pub(crate) fn tick_reload(&mut self) -> Result<()> {
        let (load, finished) = self.logic.armory.borrow_mut().tick_reload();
        if load {
            self.logic.transfer(false)?;
        }
        if load || finished {
            self.refresh_panel(KeyCode::KeyR)?;
        }
        Ok(())
    }

    pub fn action(&mut self, key: KeyCode) -> Result<()> {
        use KeyCode::*;
        match key {
            KeyE | KeyF => return self.interact(key == KeyE),
            BracketLeft | BracketRight => {
                self.show_item(if key == BracketLeft { -1 } else { 1 })?
            }
            Backslash => {
                let previous = self.inventory.quick_item;
                let visible = self.inventory.item_ticks > 1;
                self.show_item(0)?;
                if visible
                    && previous == self.inventory.quick_item
                    && let Some(i) = previous
                {
                    let id = self.materials.quick_items[i].clone();
                    self.heal(&id)?;
                }
            }
            KeyH => {
                if let Some((id, _)) = self.treatment("hp")? {
                    let id = id.to_owned();
                    self.heal(&id)?;
                }
            }
            KeyQ => {
                self.logic.cycle()?;
                if self.equipped_weapon_id().is_some() {
                    self.combat.draw_weapon();
                }
            }
            KeyR if !self.inventory.open => {
                self.begin_reload()?;
            }
            KeyR | KeyL | KeyU => {
                if self.logic.transfer(key == KeyU)? && !self.combat.holstered {
                    self.combat.reload_pose = 14;
                }
            }
            Tab => {
                self.cancel_hold();
                self.inventory.open = !self.inventory.open;
                self.inventory.trading = false;
                self.inventory.feedback.clear();
                let c = &self.logic.rt;
                let pip = c.get(self.logic.world.clone(), "pip")?;
                c.set(pip, "active", self.inventory.open.into())?;
                self.inventory.page = 0;
            }
            PageUp | PageDown if self.inventory.open => (),
            _ => return Ok(()),
        }
        self.refresh_panel(key)
    }

    pub(crate) fn refresh_load(&mut self) -> Result<()> {
        if self.inventory.open
            && self
                .logic
                .rt
                .truth(self.logic.rt.get(self.logic.world.clone(), "hardInv")?)
        {
            self.refresh_panel(KeyCode::Tab)?;
        }
        Ok(())
    }

    pub(crate) fn refresh_interaction(&mut self) -> Result<()> {
        self.refresh_panel(KeyCode::KeyE)
    }

    pub(crate) fn refresh_panel(&mut self, key: KeyCode) -> Result<()> {
        let weapon = self.logic.readout()?;
        let inv = &mut self.inventory;
        inv.lines.clear();
        inv.stacks.clear();
        inv.pages = 0;
        inv.lines.push(
            weapon
                .as_ref()
                .map_or_else(|| "TAB  INVENTORY".into(), |(_, s)| s.clone()),
        );
        if !inv.open {
            return Ok(());
        }
        let c = &self.logic.rt;
        let items = c.get(self.logic.invent.clone(), "items")?;
        let mut entries = Vec::new();
        let armory = self.logic.armory.borrow();
        let compatible = armory
            .equipped
            .as_ref()
            .and_then(|id| self.materials.magazines.get(id));
        for id in c.keys(items.clone())? {
            let item = c.get(items.clone(), &id)?;
            let n = self.logic.stack_count(&id, &item)?;
            if n > 0 && inv.category != 0 {
                let tip = c.text(c.get(item.clone(), "tip")?);
                let category = match tip.as_str() {
                    "weapon" => 1,
                    "armor" => 2,
                    "a" | "e" => 5,
                    _ => {
                        let xml = c.get(item, "xml")?;
                        if c.truth(xml.clone()) && c.num(c.get(xml, "@us")?) > 0. {
                            3
                        } else {
                            4
                        }
                    }
                };
                if category != inv.category {
                    continue;
                }
            }
            if n > 0 {
                let other_ammo = inv.category == 5
                    && !self
                        .materials
                        .cartridges
                        .get(&id)
                        .zip(compatible)
                        .is_some_and(|(round, gun)| gun.ammo == round.base && gun.recharge == 0);
                entries.push((other_ammo, id, n));
            }
        }
        entries.sort();
        let page_size = if inv.category == 0 { PAGE } else { 18 };
        let pages = entries.len().div_ceil(page_size).max(1);
        inv.pages = pages;
        inv.page = match key {
            KeyCode::PageUp => (inv.page + pages - 1) % pages,
            KeyCode::PageDown => (inv.page + 1) % pages,
            _ => inv.page.min(pages - 1),
        };
        let mode = if c.truth(c.get(self.logic.world.clone(), "hardInv")?) {
            format!("LOAD {}", self.logic.movement.get().load)
        } else {
            "INVENTORY".to_owned()
        };
        inv.lines
            .push(format!("{mode}   {}/{}   PGUP PGDN", inv.page + 1, pages));
        if inv.category == 1
            && let Some(w) = self.logic.armory.borrow().active()
            && !w.ammo.is_empty()
            && w.recharge == 0
        {
            let rounds = c.get(items.clone(), &w.ammo)?;
            inv.lines
                .push(format!("  {}", c.text(c.get(rounds, "nazv")?)));
        }
        if entries.is_empty() {
            inv.lines.push("  EMPTY".into());
        }
        for (_, id, n) in entries
            .into_iter()
            .skip(inv.page * page_size)
            .take(page_size)
        {
            let marker = if weapon.as_ref().is_some_and(|(active, _)| *active == id) {
                "+"
            } else {
                " "
            };
            let item = c.get(items.clone(), &id)?;
            let name = c.text(c.get(item.clone(), "nazv")?);
            let name = if name.is_ascii() && name.len() <= 17 && !name.is_empty() {
                &name
            } else {
                &id
            };
            let localized = self.materials.ui.as_ref().and_then(|ui| {
                ui.labels
                    .get(&format!("weapon.{id}"))
                    .or_else(|| ui.labels.get(&format!("armor.{id}")))
                    .or_else(|| ui.labels.get(&format!("item.{id}")))
            });
            inv.stacks.push(Stack {
                id: id.clone(),
                name: localized.unwrap_or(name).to_owned(),
                count: n,
                kind: c.text(c.get(item.clone(), "tip")?),
                mass: c.num(c.get(item, "mass")?),
            });
            inv.lines.push(format!("{marker} {name:<17} X {n}"));
        }
        Ok(())
    }

    pub(crate) fn target_label(&self, target: Option<Target>) -> String {
        let help = if self.inventory.open && self.logic.armory.borrow().active().is_some() {
            "Y SWITCH   R LOAD   U UNLOAD"
        } else {
            ""
        };
        let key = self.key_caption("keyAction");
        match target {
            Some(Target::Drop(i)) => format!(
                "{key}  {} — {}",
                self.label("gui.take", "Take"),
                self.item_name(&self.inventory.drops[i].id)
            ),
            Some(Target::Container(_)) => format!("{key}  {}", self.label("gui.open", "Open")),
            Some(Target::Device(_, label)) if !label.is_empty() => {
                format!("{key}   {}", self.label(label, label))
            }
            _ => help.into(),
        }
    }
    pub fn panel(&self) -> Vec<String> {
        let mut lines = vec![self.target_label(self.target())];
        if self.inventory.lines.is_empty() {
            lines.push("TAB  INVENTORY".into())
        } else {
            lines.extend_from_slice(&self.inventory.lines)
        }
        lines
    }

    pub fn smoke_ok(&self, unloaded: bool) -> bool {
        let expected = if unloaded {
            "r32  p32  0/5 (10)  RELOAD"
        } else {
            "r32  p32  5/5 (5)  READY"
        };
        self.land[&self.room]
            .grid
            .1
            .boxes
            .iter()
            .enumerate()
            .filter(|(i, b)| !b.contents.is_empty() && !self.available(*i))
            .count()
            == 2
            && self.inventory.lines.first().is_some_and(|s| s == expected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyCode::*;
    use remains_import::{Coord, Grid, Land, Magazine, Room};
    use remains_sim::{Input, World};

    #[test]
    fn loot_spreads_rebounds_and_stops_on_a_shelf() {
        let mut grid = Grid::default();
        for row in 0..6 {
            grid.0[row * remains_import::WIDTH + 4].phis = 1;
        }
        for t in &mut grid.0[5 * remains_import::WIDTH..6 * remains_import::WIDTH] {
            t.shelf = true;
        }
        let (mut x, mut y) = (140., 180.);
        let mut v = Point { x: 4., y: -8. };
        for _ in 0..5 {
            step_loot(&grid, &mut x, &mut y, &mut v);
        }
        assert!(x < 152. && v.x < 0. && y < 180.);
        for _ in 0..30 {
            step_loot(&grid, &mut x, &mut y, &mut v);
        }
        assert!(x < 140.);
        assert_eq!((y, v.x, v.y), (200., 0., 0.));
    }

    fn fixture() -> GameSession {
        let mut data = Materials::default();
        data.skills.push(remains_import::Skill {
            id: "tele".into(),
            sort: 1,
            post: false,
        });
        for id in ["selflevit", "telethrow"] {
            data.perks.push(remains_import::Perk {
                id: id.into(),
                selectable: true,
                cap: 2,
                requirements: vec![remains_import::Requirement {
                    id: "tele".into(),
                    level: 2,
                    step: if id == "selflevit" { 3 } else { 2 },
                }],
            });
        }
        for (id, ammo) in [("a", "round"), ("b", "round"), ("c", "cell")] {
            data.magazines.insert(
                id.into(),
                Magazine {
                    ammo: ammo.into(),
                    capacity: 5,
                    hp: 100.,
                    kind: 2,
                    skill: 2,
                    ..Default::default()
                },
            );
        }
        data.ammo_mass.insert("round".into(), 1.5);
        data.ammo_mass.insert("cell".into(), 2.);
        let land = Land::from([(
            (0, 0),
            Room {
                name: "test".into(),
                grid: Grid::default(),
            },
        )]);
        GameSession::new(World::default(), (0, 0), land, data).unwrap()
    }
    #[test]
    fn levitation_in_live_world_step() {
        let mut s = fixture();
        s.combat.powers.points = 5;
        s.combat.powers.perk_points = 1;
        for _ in 0..5 {
            s.train("tele").unwrap();
        }
        s.learn_perk("selflevit").unwrap();
        s.tick(Input::default()).unwrap();
        let up = Input {
            jump: true,
            up: true,
            ..Default::default()
        };
        s.tick(up).unwrap();
        assert_eq!(s.combat.powers.magic, 975.);
        assert_eq!(read(&s, &s.logic.player, "levit"), 1.into());
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &s.logic.player, "levit"), 0.into());
        assert_eq!(s.combat.powers.magic, 980.);
    }
    #[test]
    fn wall_impact_from_telekinetic_throw() {
        use remains_sim::Point;
        let mut s = fixture();
        s.combat.powers.points = 5;
        s.combat.powers.perk_points = 1;
        for _ in 0..5 {
            s.train("tele").unwrap();
        }
        s.learn_perk("telethrow").unwrap();
        assert_eq!(s.combat.powers.perk("telethrow"), 1);
        s.spawn_raider(s.room, 520., 300.).unwrap();
        let e = &mut s.combat.enemies[0];
        e.x = 300.;
        e.y = 300.;
        e.spec.wall_damage = 10.;
        let hp = e.hp;
        s.land.get_mut(&s.room).unwrap().grid.0[6 * remains_import::WIDTH + 9].phis = 1;
        s.combat.aim_world = Some(Point { x: 300., y: 265. });
        s.toggle_grab();
        s.step_powers().unwrap();
        let has_glow = |session: &GameSession| {
            let frame = session.combat.pack(
                session.room,
                false,
                Default::default(),
                std::iter::empty(),
                &[],
                &[],
            );
            // First enemy's flags follow the count and five sprite words.
            frame[6] & (1 << 15) != 0
        };
        assert!(has_glow(&s));
        s.combat.aim_world = Some(Point { x: 480., y: 265. });
        s.throw_held();
        assert!(!has_glow(&s));
        for _ in 0..3 {
            s.tick_combat().unwrap();
        }
        let e = &s.combat.enemies[0];
        assert_eq!(e.x, 335.);
        assert!(e.hp < hp && e.hp > 0.);
        assert_eq!(e.motion.thrown, 0);
    }

    #[test]
    fn world_orders_input_sound_simulation_and_camera() {
        let session = fixture();
        let c = &session.logic.rt;
        let world = read(&session, &c.class("World"), "w");
        let ctr = read(&session, &world, "ctr");
        c.set(ctr.clone(), "kR_t", 0.into()).unwrap();
        c.set(c.class("Snd"), "t_hit", 4.into()).unwrap();
        c.set(c.class("Emitter"), "kol1", 7.into()).unwrap();
        c.set(world.clone(), "t_battle", 3.into()).unwrap();
        let mut phases = vec![];
        c.step_world(world.clone(), |phase| {
            assert_eq!(read(&session, &ctr, "kR_t"), 1.into());
            assert_eq!(read(&session, &c.class("Snd"), "t_hit"), 3.into());
            assert_eq!(read(&session, &c.class("Emitter"), "kol2"), 7.into());
            let land = phase == remains_logic::Phase::Land;
            assert_eq!(
                read(&session, &world, "t_save"),
                V::N(if land { 0. } else { 1. })
            );
            assert_eq!(
                read(&session, &world, "t_battle"),
                V::N(if land { 3. } else { 2. })
            );
            phases.push(phase);
            Ok(())
        })
        .unwrap();
        assert_eq!(
            phases,
            [remains_logic::Phase::Land, remains_logic::Phase::Camera]
        );
    }

    #[test]
    fn world_gates_physics_and_surfaces_missing_campaign_calls() {
        let mut s = fixture();
        let w = read(&s, &s.logic.rt.class("World"), "w");
        let err = read(&s, &w, "verror");
        let ctr = read(&s, &w, "ctr");
        s.logic.rt.set(ctr.clone(), "kR_t", 0.into()).unwrap();
        s.logic.rt.set(err.clone(), "visible", true.into()).unwrap();
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &ctr, "kR_t"), 0.into());
        s.logic.rt.set(err, "visible", false.into()).unwrap();
        s.logic.rt.set(w.clone(), "onPause", true.into()).unwrap();
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &ctr, "kR_t"), 1.into());
        s.logic.rt.set(w.clone(), "onPause", false.into()).unwrap();
        s.logic.rt.set(w.clone(), "allStat", 2.into()).unwrap();
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &w, "allStat"), 1.into());
        s.logic.rt.set(w.clone(), "ng_wait", 1.into()).unwrap();
        assert!(
            matches!(s.tick(Input::default()), Err(remains_logic::Flow::Unbound(msg)) if msg=="World.step -> World.newGame1")
        );
        assert_eq!(s.world.ticks, 0);
        s.logic.rt.set(w.clone(), "ng_wait", 0.into()).unwrap();
        s.logic.rt.set(w.clone(), "t_save", 5000.into()).unwrap();
        s.tick(Input {
            horizontal: 1,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(s.world.ticks, 1);
        assert_eq!(read(&s, &w, "t_save"), 5001.into());
        assert_eq!(read(&s, &ctr, "keyRight"), true.into());
    }

    #[test]
    fn movement_limits_apply_before_the_only_physics_step() {
        let mut s = fixture();
        let p = s.logic.player.clone();
        let pers = read(&s, &p, "pers");
        let w = read(&s, &s.logic.rt.class("World"), "w");
        let right = Input {
            horizontal: 1,
            ..Default::default()
        };
        s.logic.rt.set(pers.clone(), "maxSpeed", 0.into()).unwrap();
        s.logic.rt.set(w.clone(), "t_battle", 2.into()).unwrap();
        s.tick(right).unwrap();
        assert_eq!(s.world.velocity().x, 0.);
        assert_eq!(read(&s, &p, "inBattle"), true.into());
        assert_eq!(read(&s, &p, "walkSpeed"), 0.into());
        s.logic.rt.set(pers, "maxSpeed", 0.125.into()).unwrap();
        s.logic.rt.set(w.clone(), "onPause", true.into()).unwrap();
        s.tick(right).unwrap();
        assert_eq!(s.world.ticks, 1);
        assert_eq!(read(&s, &p, "walkSpeed"), 0.into());
        s.logic.rt.set(w, "onPause", false.into()).unwrap();
        s.tick(right).unwrap();
        assert_eq!(s.world.ticks, 2);
        assert_eq!(s.world.velocity().x, 0.125);
        assert_eq!(read(&s, &p, "dx"), 0.125.into());
        assert_eq!(
            read(&s, &p, "X1"),
            (s.world.sample(1.).x - s.world.stats().width / 2.).into()
        );
        assert_eq!(
            read(&s, &p, "Y1"),
            (s.world.sample(1.).y - s.world.height()).into()
        );
    }

    fn read(s: &GameSession, object: &V, key: &str) -> V {
        s.logic.rt.get(object.clone(), key).unwrap()
    }
    fn add(s: &GameSession, id: &str, n: u32) {
        s.logic.receive(id, n, &s.materials).unwrap();
        if s.materials.magazines.contains_key(id) {
            s.logic.select_weapon(id).unwrap();
        }
    }
    fn current(s: &GameSession) -> V {
        s.logic.current().unwrap()
    }

    #[test]
    fn camera_uses_world_layer_and_snaps_on_zoom() {
        let mut s = fixture();
        s.world = World::at(remains_sim::Point { x: 980., y: 620. });
        s.tick(Input::default()).unwrap();
        let visual = read(&s, &s.logic.world, "visual");
        let x = s.logic.rt.num(read(&s, &visual, "x"));
        assert_eq!(x, -340.);
        assert_eq!(s.camera.view(1.)[0], 340.);
        s.cycle_zoom().unwrap();
        assert_eq!(s.camera.view(0.), s.camera.view(1.));
        assert_eq!(s.camera.view(1.)[0], 180.);
    }

    #[test]
    fn camera_zoom_survives_resize_and_restart() {
        let mut s = fixture();
        assert_eq!(s.camera.scale, 1.);
        s.cycle_zoom().unwrap();
        assert_eq!(s.camera.scale, 0.8);
        s.resize(640, 400).unwrap();
        assert_eq!(s.camera.scale, 0.4);
        s.reset((0, 0), Default::default()).unwrap();
        assert_eq!(s.camera.scale, 0.4);
        s.cycle_zoom().unwrap();
        assert_eq!(s.camera.scale, 1. / 3.);
        s.cycle_zoom().unwrap();
        assert_eq!(s.camera.scale, 0.5);
    }

    #[test]
    fn load_recalculation_respects_pause_and_exemptions() {
        let mut s = fixture();
        let pers = read(&s, &s.logic.player, "pers");
        let loc = read(&s, &s.logic.player, "loc");
        let w = s.logic.world.clone();
        let set = |s: &GameSession, o: &V, k: &str, v: V| {
            s.logic.rt.set(o.clone(), k, v).unwrap();
        };
        set(&s, &pers, "maxm2", 10.into());
        add(&s, "round", 9);
        add(&s, "a", 1);
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &pers, "speedShtr"), 0.into());
        s.set_hard_inventory(true).unwrap();
        s.action(Tab).unwrap();
        assert!(s.panel()[2].starts_with("LOAD 2"));
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &s.logic.player, "walkSpeed"), 3.5.into());
        set(&s, &w, "onPause", true.into());
        s.action(KeyL).unwrap();
        assert_eq!(read(&s, &w, "calcMass"), false.into());
        add(&s, "token", 1);
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &w, "calcMass"), true.into());
        set(&s, &w, "onPause", false.into());
        // World.step still processes the UI and commits allStat at the end of the frame.
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &w, "calcMass"), true.into());
        assert_eq!(read(&s, &w, "allStat"), 2.into());
        s.action(Tab).unwrap();
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &w, "allStat"), 1.into());
        assert_eq!(read(&s, &w, "calcMass"), true.into());
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &w, "calcMass"), false.into());
        assert_eq!(read(&s, &pers, "speedShtr"), 0.into());
        s.action(Tab).unwrap();
        assert!(s.panel()[2].starts_with("LOAD 0"));
        s.action(Tab).unwrap();
        s.action(KeyU).unwrap();
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &pers, "speedShtr"), 0.into());
        add(&s, "token", 1);
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &pers, "speedShtr"), 2.into());
        for (obj, key) in [(&loc, "base"), (&loc, "train"), (&w, "alicorn")] {
            set(&s, obj, key, true.into());
            s.logic.apply_load().unwrap();
            assert_eq!(read(&s, &pers, "maxSpeed"), 100.into());
            set(&s, obj, key, false.into());
        }
        s.logic.armory.borrow_mut().active_mut().unwrap().mass = 8.;
        set(&s, &w, "calcMassW", true.into());
        s.tick(Input::default()).unwrap();
        assert_eq!(read(&s, &pers, "speedShtr"), 3.into());
        assert_eq!(read(&s, &s.logic.player, "noStairs"), true.into());
        s.reset((0, 0), Default::default()).unwrap();
        assert_eq!(read(&s, &s.logic.world, "hardInv"), true.into());
        assert_eq!(read(&s, &s.logic.invent, "massW"), 0.into());
    }

    #[test]
    fn partial_reload_and_empty_reserve() {
        let mut s = fixture();
        s.set_hard_inventory(true).unwrap();
        add(&s, "a", 1);
        let gun = current(&s);
        s.action(KeyL).unwrap();
        assert!(s.panel()[1].ends_with("EMPTY"));
        add(&s, "cell", 4);
        add(&s, "round", 3);
        s.action(KeyL).unwrap();
        let mass = read(&s, &s.logic.invent, "mass");
        assert_eq!(read(&s, &mass, "2"), 8.into());
        assert_eq!(read(&s, &gun, "hold"), 3.into());
        add(&s, "round", 7);
        s.action(KeyL).unwrap();
        assert_eq!(read(&s, &gun, "hold"), 5.into());
        assert_eq!(read(&s, &mass, "2"), 15.5.into());
        for _ in 0..2 {
            s.action(KeyU).unwrap();
        }
        assert_eq!(read(&s, &mass, "2"), 23.into());
        assert_eq!(read(&s, &gun, "hold"), 0.into());
        assert_eq!(current(&s), gun);
        assert!(s.panel()[1].ends_with("0/5 (10)  RELOAD"));
    }
    #[test]
    fn switch_preserves_load_and_pages_wrap() {
        let mut s = fixture();
        add(&s, "b", 1);
        add(&s, "a", 1);
        add(&s, "round", 10);
        let gun = current(&s);
        for key in [KeyL, KeyQ, KeyU, KeyQ] {
            s.action(key).unwrap();
        }
        assert_eq!(current(&s), gun);
        assert_eq!(read(&s, &gun, "hold"), 5.into());
        assert_eq!(read(&s, &read(&s, &s.logic.player, "childObjs"), "0"), gun);
        for n in 0..PAGE {
            add(&s, &format!("item{n}"), 1);
        }
        for key in [Tab, PageUp] {
            s.action(key).unwrap();
        }
        assert_eq!(s.inventory.page, 1);
        s.action(PageDown).unwrap();
        assert_eq!(s.inventory.page, 0);
        let lines = s.panel();
        assert_eq!(lines.len(), PAGE + 3);
        assert_eq!(crate::hud::panel_data(&lines)[0] as usize, lines.len());
    }
    fn installed(room: Coord, index: usize) -> GameSession {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, data) = remains_import::load_land(&root).unwrap();
        GameSession::new(
            World::with_stats(crate::SCENARIOS[index].start, data.player_stats),
            room,
            land,
            data,
        )
        .unwrap()
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_alicorn_throw() {
        let mut s = installed((0, 0), 7);
        s.enable_flight().unwrap();
        s.spawn_alicorn().unwrap();
        let initial = s.world.sample(1.);
        for _ in 0..60 {
            s.tick(Input::default()).unwrap();
        }
        assert!(s.combat.lifted_by.is_none());
        assert!(s.world.sample(1.).x > initial.x);
        assert!(s.world.velocity().x < -12., "{:?}", s.world.velocity());
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_armor_movement() {
        let mut s = installed((4, 1), 8);
        for id in ["ali", "antirad"] {
            s.logic.receive(id, 1, &s.materials).unwrap();
            let armor = s.armor_item(id, 0, None).unwrap();
            s.wear_armor(Some((id, armor))).unwrap();
            s.tick(Input::default()).unwrap();
            assert_eq!(s.world.pers_mut().able_fly, id == "ali");
            assert_eq!(
                s.world.pers_mut().breath_drain,
                if id == "ali" { 1. } else { 0.25 }
            );
        }
        s.wear_armor(None).unwrap();
        s.tick(Input::default()).unwrap();
        assert_eq!(s.world.pers_mut().breath_drain, 1.);
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_support_identity_and_reset() {
        let mut s = installed((4, 1), 8);
        let p = s.logic.player.clone();
        let loc = read(&s, &p, "loc");
        let boxes = read(&s, &loc, "objs");
        let mut support = V::Null;
        for tick in 1..=120 {
            s.tick(Input::default()).unwrap();
            assert_eq!(s.world.ticks, tick);
            let obj = read(&s, &p, "stayOsn");
            let on_box = tick >= 9;
            assert_eq!(read(&s, &p, "stay"), on_box.into());
            if !on_box {
                assert_eq!(obj, V::Null);
                continue;
            }
            let objects = &s.objects[&s.room];
            let index = objects
                .shelf_body(s.world.platform_slot().unwrap())
                .unwrap();
            let b = &objects.bodies[index];
            if tick == 9 {
                support = read(&s, &boxes, &index.to_string());
            }
            assert_eq!(obj, support);
            assert_eq!(read(&s, &obj, "loc"), loc);
            assert_eq!(read(&s, &obj, "Y"), b.pos.y.into());
            assert_eq!(read(&s, &obj, "dy"), b.speed.y.into());
            assert_eq!(read(&s, &obj, "cdy"), (b.pos.y - b.prev.y).into());
            assert_eq!(read(&s, &obj, "fixPlav"), b.floating.into());
            assert_eq!(read(&s, &p, "osndy"), s.world.carry().y.into());
        }
        let count = s.land[&s.room].grid.2.len();
        s.reset(s.room, crate::SCENARIOS[6].start).unwrap();
        s.land.get_mut(&s.room).unwrap().grid.2.push(crate::lift(0));
        for tick in 1..=24 {
            *s.land.get_mut(&s.room).unwrap().grid.2.last_mut().unwrap() = crate::lift(tick);
            s.tick(Input::default()).unwrap();
            if tick > 8 {
                let obj = read(&s, &s.logic.player, "stayOsn");
                assert_eq!(read(&s, &obj, "Y1"), crate::lift(tick).top.into());
                assert_eq!(read(&s, &obj, "cdx"), s.world.carry().x.into());
            }
        }
        s.reset(s.room, crate::SCENARIOS[8].start).unwrap();
        assert_eq!(s.land[&s.room].grid.2.len(), count);
        assert_eq!(read(&s, &s.logic.player, "stayOsn"), V::Null);
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_lifecycle_and_display_tree() {
        let mut s = installed((4, 0), 9);
        let w = read(&s, &s.logic.rt.class("World"), "w");
        let vis = read(&s, &w, "vgui");
        let info = read(&s, &vis, "info");
        assert_eq!(read(&s, &info, "infoText"), read(&s, &s.logic.gui, "info"));
        assert_eq!(
            read(&s, &read(&s, &s.logic.gui, "info"), "multiline"),
            true.into()
        );
        assert_eq!(read(&s, &read(&s, &w, "cam"), "w"), w);
        let skills = read(&s, &read(&s, &w, "pers"), "skill_ids");
        assert!(s.logic.rt.num(read(&s, &skills, "length")) > 0.);
        for key in [KeyF, KeyF, KeyQ, KeyL, KeyU, KeyL] {
            s.action(key).unwrap();
        }
        for _ in 0..180 {
            s.tick(Input::default()).unwrap();
        }
        assert_eq!(s.world.ticks, 180);
        assert_eq!(read(&s, &w, "t_save"), 180.into());
        s.reset((4, 0), crate::SCENARIOS[9].start).unwrap();
        let fresh = read(&s, &s.logic.rt.class("World"), "w");
        assert_eq!(read(&s, &fresh, "t_save"), 0.into());
        assert_eq!(s.world.ticks, 0);
        s.tick(Input::default()).unwrap();
        assert_eq!(s.world.ticks, 1);
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_chest_lock() {
        let mut s = installed((4, 0), 9);
        let (room, i) = s
            .land
            .iter()
            .find_map(|(&k, r)| {
                r.grid
                    .1
                    .devices
                    .iter()
                    .position(|d| d.uid == "trSign5")
                    .map(|i| (k, i))
            })
            .unwrap();
        s.route.checkpoint = Some((room, Point { x: 555., y: 319. }));
        s.return_to_checkpoint().unwrap();
        let body = s.land[&room].grid.1.devices[i].body.unwrap();
        let at = s.device_position(i).1;
        s.combat.aim_world = Some(at);
        assert!(s.lock_task(i).unwrap().is_none());
        s.action(Tab).unwrap();
        s.action(KeyE).unwrap();
        assert!(s.interaction.hold.is_none());
        assert!(s.interaction_view().unwrap().1.is_none());
        s.action(Tab).unwrap();
        s.logic.receive("screwdriver", 1, &s.materials).unwrap();
        s.logic.receive("pin", 1, &s.materials).unwrap();
        assert_eq!(s.lock_task(i).unwrap().unwrap().0.percent(), Some(30));
        s.click_world(at).unwrap();
        assert!(s.available(body) && !s.body_enabled(body));
        s.action(KeyE).unwrap();
        let held = Input {
            interact: true,
            ..Default::default()
        };
        s.tick(held).unwrap();
        s.tick(Default::default()).unwrap();
        assert!(s.interaction.hold.is_none());
        assert_eq!(s.quantity("pin").unwrap(), 1);
        let c = &s.logic.rt;
        let pers = c.get(s.logic.world.clone(), "pers").unwrap();
        c.set(pers.clone(), "upChance", 1.into()).unwrap();
        assert_eq!(s.lock_task(i).unwrap().unwrap().0.percent(), Some(35));
        s.route.states.get_mut(&room).unwrap()[i]
            .security
            .lock_level = 1;
        s.action(KeyE).unwrap();
        let ticks = s.interaction.hold.unwrap().total;
        let before = s.route.states[&room][i].security.lock_hp;
        for _ in 0..=ticks {
            s.tick(held).unwrap();
        }
        let after = s.route.states[&room][i].security.lock_hp;
        // d=1 with a pin: damage = 1 + random * 3. No penalty for a missing pin.
        assert!(
            (1. ..=4.).contains(&(before - after)),
            "{before} -> {after}"
        );
        assert_eq!(s.quantity("pin").unwrap(), 0);
        for _ in 0..=ticks {
            s.tick(held).unwrap();
        }
        assert_eq!(s.route.states[&room][i].security.lock_hp, after);
        assert!(s.available(body) && !s.body_enabled(body));
        s.tick(Default::default()).unwrap();
        let c = &s.logic.rt;
        c.set(pers.clone(), "unlockMaster", 1.into()).unwrap();
        c.set(pers, "lockPick", 5.into()).unwrap();
        s.action(KeyE).unwrap();
        for _ in 0..19 {
            s.tick(held).unwrap();
        }
        assert!(s.body_enabled(body) && s.available(body));
        s.tick(Default::default()).unwrap();
        s.action(KeyE).unwrap();
        assert!(!s.available(body));
        if s.quantity("col1").unwrap() == 0 {
            s.action(KeyE).unwrap();
        }
        assert_eq!(s.quantity("col1").unwrap(), 1);
        s.action(KeyE).unwrap();
        assert_eq!(s.quantity("col1").unwrap(), 1);
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_explicit_containers() {
        let mut s = installed((4, 0), 9);
        let rooms: Vec<_> = s.land.keys().copied().collect();
        let mut checked = 0;
        let mut protected = 0;
        for key in rooms {
            let boxes = &s.land[&key].grid.1.boxes;
            let ids: Vec<_> = boxes
                .iter()
                .enumerate()
                .filter(|(_, b)| !b.contents.is_empty())
                .map(|(i, _)| i)
                .collect();
            if ids.is_empty() {
                continue;
            }
            s.reset(key, crate::SCENARIOS[9].start).unwrap();
            for index in ids {
                if !s.body_enabled(index) {
                    let i = s.land[&key]
                        .grid
                        .1
                        .devices
                        .iter()
                        .position(|d| d.body == Some(index))
                        .unwrap();
                    let st = &s.route.states[&key][i];
                    if st.disabled {
                        continue;
                    }
                    assert!(st.security.locked > 0 || st.security.mine > 0);
                    s.take_container(index).unwrap();
                    assert!(s.available(index));
                    assert!(!s.route.emptied.contains(&(key, index)));
                    protected += 1;
                    s.command_device(i, "unlock", "").unwrap();
                }
                let inter = s.interaction(index).unwrap();
                assert!(s.available(index));
                s.take_container(index)
                    .unwrap_or_else(|e| panic!("{key:?} {index} {e:?}"));
                assert_eq!(read(&s, &inter, "saveLoot"), 1.into());
                assert_eq!(read(&s, &inter, "cont"), "empty".into());
                assert!(!s.available(index));
                checked += 1;
            }
            s.logic.recount_items().unwrap();
            s.logic.recount_weapons().unwrap();
            s.logic.readout().unwrap();
        }
        assert!(protected > 0);
        assert_eq!(checked, 40);
        println!("Checked {checked} explicit containers");
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_powers_progression() {
        let mut s = installed((4, 0), 9);
        let mut ui = crate::pipbuck::PipBuck::new().unwrap();
        let pos = s.world.sample(1.);
        s.spawn_patrol(s.room, pos.x, pos.y).unwrap();
        for key in [KeyF, KeyF, KeyQ, KeyL] {
            s.action(key).unwrap();
        }
        let xp = s.options.threshold(19);
        s.reward(xp).unwrap();
        assert_eq!(s.combat.powers.level, 20);
        assert_eq!(s.combat.powers.perk_points, 19);
        s.action(Tab).unwrap();
        ui.navigate(1);
        ui.nav.switch_sheet(1);
        ui.refresh(&s).unwrap();
        assert!(ui.canvas.target("train/science").is_some());
        for (skill, points) in [("attack", 19), ("knowl", 20)] {
            for _ in 0..5 {
                s.train(skill).unwrap();
            }
            assert_eq!(s.combat.powers.perk_points, points);
        }
        let check = |s: &GameSession, price: f64| {
            assert_eq!(s.shot_cost(), Some(price));
            let (card, _) = crate::weapon_info::weapon_info(s, "r32");
            let label = s.label("pip.ap", "AP");
            assert!(
                card.lines()
                    .any(|line| line == format!("{label}: {}", price.round())),
                "{card}"
            );
        };
        check(&s, 32.);
        ui.nav.switch_sheet(2);
        let index = s
            .materials
            .perks
            .iter()
            .filter(|d| d.selectable)
            .position(|d| d.id == "mathlogic")
            .unwrap();
        ui.nav.offset = index / 18;
        ui.refresh(&s).unwrap();
        assert!(ui.canvas.target("perk/mathlogic").is_some());
        for (rank, price) in [(9, 27.2), (20, 24.)] {
            while s.combat.powers.skill("science") < rank - 1 {
                s.train("science").unwrap();
            }
            let points = s.combat.powers.perk_points;
            s.learn_perk("mathlogic").unwrap();
            assert_eq!(s.combat.powers.perk_points, points);
            s.train("science").unwrap();
            s.learn_perk("mathlogic").unwrap();
            assert_eq!(s.combat.powers.perk_points, points - 1);
            check(&s, price);
        }
        assert_eq!(s.combat.powers.stats(&s.materials).max_ap, 75.);
        for limit in [100., 125., 150.] {
            s.learn_perk("action").unwrap();
            assert_eq!(s.combat.powers.stats(&s.materials).max_ap, limit);
            check(&s, 24.);
        }
        s.action(Tab).unwrap();
        s.combat.powers.ap = 149.95;
        s.step_powers().unwrap();
        assert_eq!(ui.hud_ap(&s), (150., 150.));
        let e = &s.combat.enemies[0];
        s.combat.aim_world = Some(Point {
            x: e.x,
            y: e.y - e.spec.height * 0.5,
        });
        s.start_sats().unwrap();
        s.mark_target().unwrap();
        s.mark_target().unwrap();
        assert_eq!(ui.hud_ap(&s), (150., 102.));
        s.combat.powers.cancel_target();
        assert_eq!(ui.hud_ap(&s), (150., 126.));
        s.combat.powers.cancel_target();
        assert_eq!(ui.hud_ap(&s), (150., 150.));
        s.start_sats().unwrap();
        s.mark_target().unwrap();
        s.start_sats().unwrap();
        s.execute_sats().unwrap();
        s.execute_sats().unwrap();
        assert_eq!(ui.hud_ap(&s), (126., 126.));
        assert_eq!(read(&s, &current(&s), "hold"), 4.into());
        let mut t = installed((4, 0), 9);
        s.round_trip_into(&mut t).unwrap();
        check(&t, 24.);
        assert_eq!(ui.hud_ap(&t), (126., 126.));
        assert_eq!(t.combat.powers.stats(&t.materials).max_ap, 150.);
        assert_eq!(t.combat.powers.perk("mathlogic"), 2);
        assert_eq!(t.combat.powers.perk("action"), 3);
        t.train("smallguns").unwrap();
        t.train("smallguns").unwrap();
        t.learn_perk("pistol").unwrap();
        check(&t, 18.);
        assert_eq!(t.combat.powers.stats(&t.materials).weapon[2], 1.1);

        // Keep the same gun and isolate burst accounting from weapon-specific behavior.
        s.materials.weapon_stats.get_mut("r32").unwrap()[0].sats_que = 3;
        s.combat.cooldown = 0;
        s.start_sats().unwrap();
        s.mark_target().unwrap();
        s.mark_target().unwrap(); // Four rounds left, only one complete burst fits.
        assert_eq!(ui.hud_ap(&s), (126., 102.));
        s.start_sats().unwrap();
        for left in [118., 110., 102.] {
            s.combat.cooldown = 0;
            s.execute_sats().unwrap();
            assert_eq!(ui.hud_ap(&s), (left, 102.));
        }
        s.materials.weapon_stats.get_mut("r32").unwrap()[0].sats_que = 1;
        s.combat.cooldown = 0;
        s.start_sats().unwrap();
        s.mark_target().unwrap();
        assert_eq!(ui.hud_ap(&s), (102., 78.));
        s.start_sats().unwrap();
        s.logic.armory.borrow_mut().active_mut().unwrap().hp = 0.;
        s.execute_sats().unwrap();
        assert_eq!(ui.hud_ap(&s), (102., 102.));
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_powers() {
        let mut s = installed((4, 0), 9);
        let p = s.world.sample(1.);
        s.spawn_patrol(s.room, p.x, p.y).unwrap();
        for key in [KeyF, KeyF, KeyQ, KeyL] {
            s.action(key).unwrap();
        }
        let e = &s.combat.enemies[0];
        s.combat.aim_world = Some(remains_sim::Point {
            x: e.x,
            y: e.y - 35.,
        });
        s.cast();
        assert_eq!(s.combat.powers.magic, 850.);
        s.step_powers().unwrap();
        s.start_sats().unwrap();
        assert!(s.combat.powers.targeting);
        s.mark_target().unwrap();
        s.start_sats().unwrap();
        s.execute_sats().unwrap();
        assert_eq!(s.combat.powers.ap, 48.);
        assert_eq!(read(&s, &current(&s), "hold"), 4.into());
        s.step_powers().unwrap();
        let mut hud = crate::pipbuck::PipBuck::new().unwrap();
        hud.refresh(&s).unwrap();
        for e in &mut s.combat.enemies {
            e.dead = true;
        }
        s.tick_combat().unwrap();
        assert_eq!(s.combat.powers.points, 1);
        s.train("magic").unwrap();
        assert_eq!(s.combat.powers.skill("magic"), 1);
        assert!(s.materials.spells.contains_key("mbul"));
        let objects = s.objects.get_mut(&s.room).unwrap();
        let body = objects
            .bodies
            .iter_mut()
            .find(|b| !b.spec.fixed && !b.disabled)
            .unwrap();
        let eye = s.world.eye_pos();
        // Place the crate in the same clear tile as the player for this input check.
        body.pos = Point {
            x: eye.x,
            y: eye.y + body.spec.height * 0.5,
        };
        s.combat.aim_world = Some(eye);
        assert_eq!(
            crate::controls::binding(KeyQ, false),
            crate::controls::Action::Grab
        );
        s.toggle_grab();
        assert!(s.combat.powers.held.is_some());
        s.action(KeyE).unwrap();
        assert!(s.combat.powers.held.is_none());
        assert!(s.combat.powers.thrown.is_some());
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_encounters() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, mut data) = remains_import::load_route(&root).unwrap();
        let bank = remains_import::player::sprites::WeaponBank::open(&root).unwrap();
        let _atlas = crate::graphics::enemy_atlas(&root, &mut data, &bank);
        for id in ["rat", "tarakan"] {
            assert_eq!(data.enemies[id].sheet.death.1, 0);
        }
        assert_eq!(data.enemies["raider1"].sheet.death.0, 3);
        assert_eq!(data.enemies["raider1"].run, 8.);
        assert_eq!(data.enemies["raider7"].speed, 2.5);
        assert_eq!(data.enemies["raider7"].run, 8.);
        for id in ["knife", "bat", "r32", "shotgun", "grenade"] {
            assert!(data.raider_sprites.contains_key(id), "missing {id}");
        }
        assert!(
            data.magazines
                .values()
                .any(|w| w.noise.unwrap_or_default() > 0.)
        );
        let mut count = [0; 2];
        for (&(x, _), r) in &land {
            for p in &r.grid.1.enemies {
                let u = &data.enemies[&p.variant];
                assert!(u.hp > 0. && u.width > 0. && u.height > 0., "{}", p.variant);
                assert!(u.sheet.atlas.is_some(), "{}", p.variant);
                // Only the two fixed banks have stable counts. Validate the
                // generated factory's sprites above, regardless of its seed.
                if x < remains_import::CAMP_X {
                    count[usize::from(x >= remains_import::SURFACE_X)] += 1;
                }
            }
        }
        assert!(
            land.values()
                .all(|r| r.grid.1.enemies.len() <= crate::hud::MAX_ENEMIES)
        );
        assert!(
            land.values()
                .any(|r| r.grid.1.enemies.iter().any(|s| s.variant == "slaver5"
                    && s.actions.iter().any(|a| a.event == "alarm")
                    && s.quest_items.iter().any(|id| id == "key_raiders")))
        );
        let dart = &data.enemy_weapons["ship"];
        assert_eq!((dart.speed, dart.rapid, dart.effect.poison), (30., 80, 1.));
        assert_eq!(count, [44, 40]);
        assert!(data.enemies["alicorn2"].sheet.atlas.is_some());
        let start = crate::SCENARIOS[9].start;
        let mut s = GameSession::new(
            World::with_stats(start, data.player_stats),
            (4, 0),
            land,
            data,
        )
        .unwrap();
        s.start_encounters().unwrap();
        assert_eq!(s.combat.enemies.len(), 3);
        let e = &s.combat.enemies[0];
        assert_eq!((e.x, e.y, e.hp), (620., 640., 15.));
        crate::combat::check_pursuit(e.clone(), &s.materials);
        let xp = |s: &GameSession| {
            let c = &s.logic.rt;
            c.num(
                c.get(c.get(s.logic.player.clone(), "pers").unwrap(), "xpCur")
                    .unwrap(),
            )
        };
        let initial = xp(&s);
        s.combat.bullets.push(crate::combat::Bullet {
            faction: crate::combat::PLAYER_FACTION,
            effect: remains_import::AttackEffect {
                kind: 6,
                ..Default::default()
            },
            magic: false,
            room: s.room,
            x: e.x - 8.,
            y: e.y - 8.,
            prev_x: e.x - 8.,
            prev_y: e.y - 8.,
            vx: 16.,
            vy: 0.,
            damage: 100.,
            life: 5,
            max_life: 5,
        });
        s.tick_combat().unwrap();
        assert!(s.combat.enemies[0].dead);
        let packed = |s: &GameSession| {
            s.combat.pack(
                s.room,
                false,
                Default::default(),
                std::iter::empty(),
                &[],
                &[],
            )
        };
        assert_eq!((packed(&s)[6] >> 6) & 3, 2);
        for _ in 0..40 {
            s.tick_combat().unwrap();
        }
        assert_eq!(packed(&s)[0], 2);
        assert_eq!(xp(&s), initial + 20.);
        let drops = s.inventory.drops.len();
        s.route.checkpoint = Some(((3, 3), start));
        s.return_to_checkpoint().unwrap();
        let door = s.land[&s.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.uid == "trDoorNest")
            .unwrap();
        assert_eq!(s.route.states[&s.room][door].security.locked, 3);
        let nest = s
            .combat
            .enemies
            .iter_mut()
            .find(|e| e.spawn.as_ref().unwrap().kind == "ebloat")
            .unwrap();
        assert_eq!(nest.hp, 180.);
        nest.dead = true;
        s.tick_combat().unwrap();
        assert_eq!(s.route.states[&s.room][door].security.locked, 0);
        assert_eq!(s.inventory.drops.len(), drops + 1);
        let total = xp(&s);
        s.route.checkpoint = Some(((4, 0), start));
        s.return_to_checkpoint().unwrap();
        s.tick_combat().unwrap();
        assert!(s.combat.enemies[0].dead);
        assert_eq!(s.combat.enemies.len(), 3);
        assert_eq!(xp(&s), total);
        assert_eq!(s.inventory.drops.len(), drops + 1);
        s.check_raider_attacks();
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_raider_loot() {
        let mut s = installed((4, 0), 9);
        let mut hud = crate::pipbuck::PipBuck::new().unwrap();
        hud.refresh(&s).unwrap();
        assert!(
            hud.canvas
                .rgba()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] > 0)
        );
        let p = s.world.sample(1.);
        s.spawn_patrol(s.room, p.x, p.y).unwrap();
        assert_eq!(s.combat.enemies.len(), 3);
        let e = &mut s.combat.enemies[0];
        e.x = p.x;
        e.y = p.y;
        e.dead = true;
        s.tick_combat().unwrap();
        let n = s.inventory.drops.len();
        assert!(n >= 4);
        s.tick_combat().unwrap();
        assert_eq!(s.inventory.drops.len(), n);
        s.retry_pickup().unwrap();
        while !s.inventory.drops.is_empty() {
            s.collect_drop(0).unwrap();
        }
        s.action(Tab).unwrap();
        s.select_category(2).unwrap();
        s.equip_visible("kombu").unwrap();
        assert_eq!(read(&s, &s.logic.player, "armor"), 4.into());
        s.combat.player_hp -= 6.;
        s.select_category(3).unwrap();
        s.equip_visible("pot1").unwrap();
        assert_eq!(s.combat.player_hp, s.world.stats().hp);
        assert_eq!(
            read(&s, &read(&s, &s.logic.player, "pers"), "xpCur"),
            100.into()
        );
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_hud_items() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let mut s = installed((3, 0), 9);
        let mut ui = crate::pipbuck::PipBuck::new().unwrap();
        add(&s, "pot1", 2);
        s.pickup_event("pot1", 2).unwrap();
        let selected =
            |s: &GameSession| s.materials.quick_items[s.inventory.quick_item.unwrap()].clone();
        assert_eq!(selected(&s), "pot1");
        s.combat.player_hp = 10.2;
        s.combat.powers.magic = 455.;
        let mut names = Vec::new();
        for code in ["ru", "en"] {
            s.localize(&root, code).unwrap();
            assert!(ui.refresh_if_changed(&s, 1.).unwrap());
            let gui = &s.logic.gui;
            let name = format!("{} (2)", s.item_name("pot1"));
            assert_eq!(
                read(&s, &read(&s, gui, "item"), "text"),
                name.clone().into()
            );
            names.push(name);
            assert_eq!(
                read(&s, &read(&s, gui, "mana"), "text"),
                format!("{} 46%", s.label("gui.magia", "Magic")).into()
            );
            assert_eq!(
                read(&s, &read(&s, gui, "hp"), "text"),
                format!("11/{}", s.max_hp().ceil()).into()
            );
            assert!(!ui.refresh_if_changed(&s, 1.).unwrap());
        }
        assert_ne!(names[0], names[1]);
        add(&s, "pot2", 1);
        s.pickup_event("pot2", 1).unwrap();
        assert_eq!(selected(&s), "pot1");
        s.action(BracketRight).unwrap();
        assert_eq!(selected(&s), "pot2");
        s.action(BracketLeft).unwrap();
        assert_eq!(selected(&s), "pot1");
        for key in [BracketLeft, BracketRight, Backslash] {
            assert_eq!(s.keymap().action(key, false).inventory_key(), Some(key));
        }
        assert_eq!(
            s.keymap().action(KeyP, false),
            crate::controls::Action::Pause
        );
        s.inventory.item_ticks = 2;
        s.route.story.line = Some(remains_import::Line {
            portrait: String::new(),
            text: "Hello".into(),
        });
        s.tick(Input::default()).unwrap();
        assert_eq!(s.inventory.item_ticks, 2);
        ui.refresh(&s).unwrap();
        s.route.story.line = None;
        s.tick(Input::default()).unwrap();
        assert_eq!(s.inventory.item_ticks, 1);
        ui.refresh(&s).unwrap();
        assert_eq!(
            read(&s, &read(&s, &s.logic.gui, "vitem"), "visible"),
            false.into()
        );
        s.inventory.item_ticks = 0;
        s.action(Backslash).unwrap();
        assert_eq!(s.quantity("pot1").unwrap(), 2);
        s.action(Backslash).unwrap();
        assert_eq!(s.quantity("pot1").unwrap(), 1);
        assert!(s.combat.player_hp > 10.2);
        s.inventory.item_ticks = 0;
        assert!(s.commit_travel((4, 0), s.world.sample(1.)).unwrap());
        assert_eq!(s.inventory.item_ticks, 200);
        s.combat.powers.flight_ticks = 61;
        ui.refresh(&s).unwrap();
        let vis = read(&s, &s.logic.gui, "vis");
        let effect = read(&s, &vis, "eff0");
        assert_eq!(read(&s, &read(&s, &effect, "txt"), "text"), "2".into());
        s.combat.powers.flight_ticks = 0;
        assert!(ui.refresh_if_changed(&s, 1.).unwrap());
        assert_eq!(read(&s, &effect, "visible"), false.into());
        ui.refresh(&s).unwrap();
        assert_eq!(
            read(&s, &read(&s, &s.logic.gui, "item"), "text"),
            format!("{} (1)", s.item_name("pot1")).into()
        );
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_information() {
        use crate::pipbuck::{PipBuck, info};
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let mut s = installed((3, 0), 9);
        let mut ui = PipBuck::new().unwrap();
        s.action(Tab).unwrap();
        ui.navigate(3);
        s.materials
            .campaign
            .add_quest(&mut s.route.story.game, "storyContact", None)
            .unwrap();
        s.route.story.game.add_note("storyDial1");
        s.route.story.game.add_note("storyDial1");
        s.options.name = "QuestTest".into();
        let mut last_title = String::new();
        for code in ["ru", "en"] {
            s.localize(&root, code).unwrap();
            let q = info::quests(&s);
            assert_ne!(last_title, q[0].title);
            last_title = q[0].title.clone();
            assert!(q[0].detail.contains(&s.quest_name("storyContact1")));
            ui.nav.switch_sheet(1);
            ui.refresh(&s).unwrap();
            let (pages, _) = info::entries(&s, &mut ui.nav);
            assert_eq!(
                pages
                    .iter()
                    .filter(|e| e.action == "note/storyDial1/0")
                    .count(),
                1
            );
            assert!(pages.iter().all(|e| !e.detail.contains("@lp")));

            assert!(pages.iter().any(|e| e.action == "note/helpControl/0"));
            assert!(
                pages
                    .iter()
                    .all(|e| !e.detail.contains("<r") && !e.detail.contains("@1"))
            );
            ui.nav.selected = pages[1].action.clone();
            assert_eq!(info::entries(&s, &mut ui.nav).1, pages[1].detail);
            ui.nav.switch_sheet(3);
            ui.refresh(&s).unwrap();
            assert!(ui.canvas.target("land/begin").is_some());
            assert_ne!(s.label("map.begin", ""), "");
        }
        ui.nav.switch_sheet(0);
        ui.refresh(&s).unwrap();
        assert!(ui.canvas.target("quest/0").is_some());
        assert!(!ui.refresh_if_changed(&s, 1.).unwrap());
        s.stage("storyContact", 1).unwrap();
        assert!(ui.refresh_if_changed(&s, 1.).unwrap());
        assert!(info::quests(&s)[0].detail.contains("[+]"));
        s.stage("storyContact", 2).unwrap();
        assert!(ui.refresh_if_changed(&s, 1.).unwrap());
        assert_eq!(info::quests(&s)[0].status, s.label("pip.done", ""));
        ui.nav.switch_sheet(2);
        ui.refresh(&s).unwrap();
        assert!(ui.canvas.action_bounds("chart/17").is_some());
        assert!(
            ui.canvas
                .rgba()
                .as_chunks::<4>()
                .0
                .contains(&[205, 255, 170, 255])
        );
        ui.nav.scroll(-1);
        assert_eq!(ui.nav.zoom, 3);
        ui.nav.pan = [15, 20];
        assert!(s.commit_travel((4, 0), s.world.sample(1.)).unwrap());
        assert!(ui.refresh_if_changed(&s, 1.).unwrap());
        assert_eq!(ui.nav.pan, [0, 0]);
        for r in [(3, 0), (4, 0)] {
            assert!(s.route.seen.contains(&r));
        }
        if let remains_import::Value::Xml(node) =
            &mut s.land.get_mut(&s.room).unwrap().grid.1.template.xml
        {
            node.options.insert("nomap".into(), "1".into());
        }
        ui.refresh(&s).unwrap();
        assert!(ui.canvas.action_bounds("chart/0").is_none());
        let mut loaded = installed((4, 0), 9);
        s.round_trip_into(&mut loaded).unwrap();
        assert_eq!(loaded.route.story.game.notes, s.route.story.game.notes);
        assert!(loaded.route.seen.contains(&(3, 0)));
        assert_eq!(loaded.route.story.game.quests.entries[0].state, 2);
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_gear_load() {
        let mut s = installed((4, 0), 9);
        let term = s.land[&s.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.uid == "trSign7")
            .unwrap();
        let chance = |g: &GameSession| g.lock_task(term).unwrap().unwrap().0.percent().unwrap();
        let stat = |g: &GameSession, key: &str| {
            let pers = read(g, &g.logic.player, "pers");
            g.logic.rt.num(read(g, &pers, key))
        };
        s.set_hard_inventory(true).unwrap();
        add(&s, "p32", 1440);
        s.logic.recount_items().unwrap();
        assert_eq!(stat(&s, "maxSpeed"), 3.5);
        s.add_perk("pistol", false).unwrap();
        assert_eq!(stat(&s, "maxmW"), 8.);
        assert_eq!(stat(&s, "maxm2"), 1200.);
        assert_eq!(stat(&s, "maxSpeed"), 7.);
        add(&s, "bag1", 2);
        add(&s, "kogit", 1);
        assert_eq!(stat(&s, "maxm2"), 1700.);
        assert_eq!(stat(&s, "maxSpeed"), 100.);
        assert_eq!(s.ap_limit(), 100.);
        assert!(chance(&s) > 30);
        s.combat.powers.ap = 99.95;
        s.step_powers().unwrap();
        assert_eq!(s.combat.powers.ap, 100.);
        let mut t = installed((4, 0), 9);
        s.round_trip_into(&mut t).unwrap();
        assert_eq!(stat(&t, "maxm2"), 1700.);
        assert_eq!(chance(&t), chance(&s));
        assert_eq!(t.combat.powers.ap, 100.);
        t.action(Tab).unwrap();
        t.inventory_key("bag1", Delete).unwrap();
        assert_eq!(t.quantity("bag1").unwrap(), 1);
        assert_eq!(stat(&t, "maxm2"), 1700.);
        t.inventory_key("bag1", Delete).unwrap();
        assert_eq!(stat(&t, "maxm2"), 1200.);
        assert_eq!(stat(&t, "maxSpeed"), 7.);
        t.inventory_key("kogit", Delete).unwrap();
        assert_eq!(chance(&t), 30);
        assert_eq!(t.combat.powers.ap, 75.);
        add(&t, "mod_hacker", 1);
        assert!(chance(&t) > 30);
        assert_eq!(t.ap_limit(), 75.);
        let mut loaded = installed((4, 0), 9);
        t.round_trip_into(&mut loaded).unwrap();
        assert_eq!(stat(&loaded, "maxSpeed"), 7.);
        assert_eq!(loaded.logic.movement.get().load, 1);
        assert_eq!(chance(&loaded), chance(&t));
        let bag = loaded
            .inventory
            .drops
            .iter()
            .position(|d| d.id == "bag1")
            .unwrap();
        loaded.collect_drop(bag).unwrap();
        assert_eq!(stat(&loaded, "maxm2"), 1700.);
        assert_eq!(loaded.logic.movement.get().load, 0);
        add(&loaded, "bag2", 1);
        assert_eq!(stat(&loaded, "maxm2"), 2700.);
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_stimulants() {
        let mut s = installed((4, 0), 9);
        let term = s.land[&s.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.uid == "trSign7")
            .unwrap();
        let chance = |g: &GameSession| g.lock_task(term).unwrap().unwrap().0.percent().unwrap();
        assert_eq!(chance(&s), 30);
        s.logic.receive("antirad", 1, &s.materials).unwrap();
        let armor = s.armor_item("antirad", 0, None).unwrap();
        s.wear_armor(Some(("antirad", armor))).unwrap();
        s.combat.health.wound(60., 7, 0., 0., 1.);
        s.sync_health().unwrap();
        assert_eq!(s.combat.health.stage(0), 2);
        assert_eq!(chance(&s), 30);
        s.logic.receive("firstaid", 1, &s.materials).unwrap();
        assert!(!s.heal_part("firstaid", Some(0)).unwrap());
        assert_eq!(s.quantity("firstaid").unwrap(), 1);
        s.combat.powers.points = 5;
        for _ in 0..5 {
            s.train("medic").unwrap();
        }
        assert!(s.heal_part("firstaid", Some(0)).unwrap());
        assert_eq!(s.combat.health.stage(0), 0);
        s.wear_armor(None).unwrap();
        assert_eq!(chance(&s), 30);
        for id in ["mint", "pmint", "detoxin", "coffee"] {
            s.logic.receive(id, 2, &s.materials).unwrap();
        }
        s.activate_item("mint").unwrap();
        assert_eq!(chance(&s), 75);
        assert_eq!(s.quantity("mint").unwrap(), 1);
        assert!(s.combat.powers.stimulants.addiction > 0);
        assert_eq!(
            s.combat.powers.stimulants.hud().next(),
            Some(("mint", "100".into()))
        );
        s.combat.powers.stimulants.ticks = 1;
        s.tick(Default::default()).unwrap();
        assert_eq!(chance(&s), 15);
        s.combat.powers.stimulants.aftermath = 1;
        s.tick(Default::default()).unwrap();
        assert_eq!(chance(&s), 30);
        s.activate_item("mint").unwrap();
        assert_eq!(chance(&s), 75);
        s.activate_item("pmint").unwrap();
        assert_eq!(s.combat.powers.stimulants.bonus, 4);
        assert_eq!(chance(&s), 100);
        s.combat.powers.stimulants.addiction = 250;
        s.combat.powers.stimulants.ticks = 1;
        let mut loaded = installed((4, 0), 9);
        s.round_trip_into(&mut loaded).unwrap();
        assert_eq!(loaded.combat.powers.stimulants, s.combat.powers.stimulants);
        assert_eq!(chance(&loaded), 100);
        loaded.tick(Default::default()).unwrap();
        assert_eq!(chance(&loaded), 5);
        loaded.combat.powers.stimulants.addiction = 100;
        loaded.activate_item("detoxin").unwrap();
        assert_eq!(chance(&loaded), 30);
        loaded.activate_item("coffee").unwrap();
        assert_eq!(chance(&loaded), 50);
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_health_progression() {
        let mut s = installed((3, 0), 9);
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-8, "{a} vs {b}");
        s.combat.health.parts = [150., 100., 50., 180.];
        s.combat.player_hp = s.max_hp() / 2.;
        s.reward(s.options.threshold(1)).unwrap();
        assert_eq!(s.combat.powers.level, 2);
        assert_eq!(s.combat.health.parts, [180., 120., 60., 216.]);
        close(s.max_hp(), 96.);
        close(s.combat.player_hp, 48.);
        for _ in 0..5 {
            s.train("medic").unwrap();
        }
        s.learn_perk("metabol").unwrap();
        close(s.max_hp(), 136.);
        close(s.combat.player_hp, 68.);
        s.logic.receive("antirad", 1, &s.materials).unwrap();
        s.activate_item("antirad").unwrap();
        s.step_exposure(30., 0.).unwrap();
        close(s.combat.health.rad, 0.5);
        let mut t = installed((3, 0), 9);
        s.round_trip_into(&mut t).unwrap();
        assert_eq!(t.combat.health.parts, s.combat.health.parts);
        close(t.combat.player_hp, 68.);
        close(t.max_hp(), 136.);
        t.step_exposure(30., 0.).unwrap();
        close(t.combat.health.rad, 1.);
        t.activate_item("antirad").unwrap();
        t.step_exposure(30., 0.).unwrap();
        close(t.combat.health.rad, 2.);
        add(&t, "firstaid", 1);
        assert!(t.heal_part("firstaid", Some(1)).unwrap());
        close(t.max_hp(), 170.);
        close(t.combat.player_hp, 85.);
        assert_eq!(t.combat.health.parts[1], 240.);
        add(&t, "pot1", 1);
        add(&t, "pot2", 1);
        assert_eq!(t.treatment("hp").unwrap(), Some(("pot1", None)));
        assert!(t.heal("pot1").unwrap());
        close(t.combat.player_hp, 111.);
        close(t.combat.health.pending, 39.);
        t.step_exposure(0., 0.).unwrap();
        close(t.combat.player_hp, 111.325);
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_health() {
        let mut s = installed((3, 0), 9);
        let mut ui = crate::pipbuck::PipBuck::new().unwrap();
        ui.show_favorites = true;
        s.route.inform("Радиация".into());
        s.inventory.favorites[0] = "pot1".into();
        add(&s, "pot1", 1);
        s.combat.health.parts = [160., 140., 110., 90.];
        s.combat.health.cut = 1.;
        s.combat.health.poison = 4.;
        s.combat.health.rad = 5.;
        s.combat.player_hp = 10.;
        s.step_health().unwrap();
        assert!(s.combat.player_hp < 8.);
        ui.refresh(&s).unwrap();
        for id in ["antidote", "antiradin", "pot0", "sars"] {
            add(&s, id, 1);
        }
        s.action(Tab).unwrap();
        s.select_category(3).unwrap();
        for id in ["antidote", "antiradin", "pot0", "pot1"] {
            s.equip_visible(id).unwrap();
            assert_eq!(s.quantity(id).unwrap(), 0, "{id}");
        }
        let h = s.combat.health;
        assert_eq!((h.poison, h.cut, h.rad), (0., 0., 0.));
        assert!(h.parts[1] > 140. && h.parts[3] > 90.);
        ui.navigate(1);
        ui.refresh(&s).unwrap();
        assert!(ui.canvas.target("but3").is_some());
        s.materials
            .campaign
            .add_quest(&mut s.route.story.game, "storyContact", None);
        ui.navigate(3);
        ui.refresh(&s).unwrap();
        assert!(ui.canvas.target("quest/0").is_some());
        s.action(Tab).unwrap();
        s.injure(10., 0).unwrap();
        assert!(s.heal("sars").unwrap());
        let hp = s.combat.player_hp;
        s.step_health().unwrap();
        assert!((s.combat.player_hp - hp - 0.08).abs() < 1e-6);
        let mut t = installed((3, 0), 9);
        s.round_trip_into(&mut t).unwrap();
        for (loaded, original) in t.combat.health.parts.into_iter().zip(s.combat.health.parts) {
            assert!((loaded - original).abs() < 1e-9);
        }
        assert_eq!(t.combat.health.pending, s.combat.health.pending);
        assert_eq!(t.combat.player_hp, s.combat.player_hp);
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_inventory_pages_and_removal() {
        let mut s = installed((3, 0), 9);
        add(&s, "pot1", 1);
        add(&s, "pot2", 1);
        let potion = s.logic.make_item("pot1", &s.materials, 1).unwrap();
        let mut settings = s.settings.clone();
        settings.loot.fill(false);
        s.apply_settings(settings.clone()).unwrap();
        assert!(!s.auto_pickup(&potion).unwrap());
        settings.toggle("vsMedAll", true);
        s.apply_settings(settings).unwrap();
        assert!(s.auto_pickup(&potion).unwrap());
        s.pickup_event("pot1", 1).unwrap();
        s.action(Tab).unwrap();
        s.select_category(3).unwrap();
        assert_eq!(
            s.materials.quick_items[s.inventory.quick_item.unwrap()],
            "pot1"
        );
        s.inventory_key("pot1", Delete).unwrap();
        assert_eq!(s.quantity("pot1").unwrap(), 0);
        assert_eq!(
            s.materials.quick_items[s.inventory.quick_item.unwrap()],
            "pot2"
        );
        assert_eq!(s.inventory.item_ticks, 200);
        s.inventory.trading = true;
        s.trade(1, "pot2").unwrap();
        assert_eq!(s.quantity("pot2").unwrap(), 0);
        assert_eq!(s.inventory.quick_item, None);
        assert_eq!(s.inventory.item_ticks, 0);
        s.inventory.trading = false;

        add(&s, "ali", 1);
        s.select_category(2).unwrap();
        s.equip_visible("ali").unwrap();
        assert!(s.inventory.armor_movement.flight);
        s.inventory_key("ali", Delete).unwrap();
        assert!(!s.inventory.armor_movement.flight);
        assert!(s.inventory.armor.is_none());

        add(&s, "r32", 1);
        s.select_category(1).unwrap();
        s.equip_visible("r32").unwrap();
        let variant = s
            .materials
            .cartridges
            .iter()
            .find(|(id, r)| id.as_str() != "p32" && r.base == "p32")
            .map(|(id, _)| id.clone())
            .unwrap();
        add(&s, &variant, 3);
        add(&s, "p32", 6);
        s.action(KeyR).unwrap();
        {
            let mut armory = s.logic.armory.borrow_mut();
            let gun = armory.active_mut().unwrap();
            assert!(gun.loaded > 0);
            gun.hp = gun.max_hp / 2.;
        }
        let row =
            crate::pipbuck::items::Row::from_stack(&s, &s.inventory.stacks[0], false).unwrap();
        assert!(row.selected);
        assert_eq!(row.value, "50%");
        assert_eq!(row.amount, "9");
        for id in s.materials.cartridges.keys().take(24) {
            add(&s, id, 1);
        }
        add(&s, "p32", 1);
        s.select_category(5).unwrap();
        assert_eq!(s.inventory.stacks.len(), 18);
        let first = s.inventory.stacks[0].id.clone();
        assert_eq!(s.materials.cartridges[&first].base, "p32");
        s.action(PageDown).unwrap();
        assert_eq!(s.inventory.page, 1);
        s.inventory_key(&first, Delete).unwrap();
        assert!(s.quantity(&first).unwrap() > 0);
        s.action(PageUp).unwrap();
        assert_eq!(s.inventory.stacks[0].id, first);
        s.select_category(4).unwrap();
        assert_eq!(s.inventory.page, 0);
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_progression() {
        let mut s = installed((3, 0), 9);
        let mut ui = crate::pipbuck::PipBuck::new().unwrap();
        s.action(Tab).unwrap();
        ui.navigate(1);
        ui.nav.switch_sheet(1);
        add(&s, "firstaid", 1);
        s.combat.health.parts = [160., 100., 200., 200.];
        s.treat("head").unwrap();
        assert_eq!(s.quantity("firstaid").unwrap(), 1);
        let skills = s.materials.skills.clone();
        let perks = s.materials.perks.clone();
        assert_eq!((skills.len(), perks.len()), (16, 84));
        assert_eq!(perks.iter().filter(|d| d.selectable).count(), 65);
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let mut previous = String::new();
        for code in ["ru", "en"] {
            s.localize(&root, code).unwrap();
            for id in skills
                .iter()
                .map(|d| &d.id)
                .chain(perks.iter().filter(|d| d.selectable).map(|d| &d.id))
            {
                assert!(!s.label(&format!("eff.{id}"), "").is_empty(), "{code} {id}");
            }
            let title = s.label("eff.tele", "");
            assert_ne!(title, previous);
            previous = title.to_owned();
            ui.nav.hover = "train/tele".into();
            ui.refresh(&s).unwrap();
        }
        s.combat.powers.points = 560;
        s.combat.powers.perk_points = 1;
        s.train("attack").unwrap();
        s.train("unknown").unwrap();
        ui.refresh(&s).unwrap();
        assert!(ui.canvas.target("train/attack").is_none());
        assert_eq!(s.combat.powers.points, 560);
        s.train("smallguns").unwrap();
        s.learn_perk("pistol").unwrap();
        assert_eq!(s.combat.powers.perk_points, 1);
        s.train("smallguns").unwrap();
        s.learn_perk("pistol").unwrap();
        s.learn_perk("levitation").unwrap();
        assert_eq!(s.combat.powers.perk("pistol"), 1);
        assert_eq!(s.combat.powers.perk("levitation"), 0);
        s.combat.powers.perk_points = 2;
        for _ in 0..5 {
            s.train("tele").unwrap();
        }
        s.learn_perk("selflevit").unwrap();
        s.learn_perk("selflevit").unwrap();
        assert_eq!(s.combat.powers.perk("selflevit"), 1);
        assert_eq!(s.combat.powers.perk_points, 1);
        for _ in 5..20 {
            s.train("tele").unwrap();
        }
        s.learn_perk("selflevit").unwrap();
        assert_eq!(s.combat.powers.perk("selflevit"), 2);
        s.combat.powers.level = 20;
        ui.refresh(&s).unwrap();
        assert!(ui.canvas.target("train/attack").is_some());
        for sk in &skills {
            for _ in 0..=sk.cap() {
                s.train(&sk.id).unwrap();
            }
            assert_eq!(s.combat.powers.skill(&sk.id), sk.cap());
        }
        assert_eq!(s.combat.powers.points, 0);
        assert_eq!(s.combat.powers.perk_points, 10);
        ui.nav.switch_sheet(0);
        ui.refresh(&s).unwrap();
        assert!(ui.canvas.target("treat/head").is_some());
        s.treat("head").unwrap();
        assert_eq!(s.combat.health.parts, [918., 480., 960., 960.]);
        assert_eq!(s.quantity("firstaid").unwrap(), 0);
        ui.nav.switch_sheet(2);
        let selectable: Vec<_> = perks.iter().filter(|d| d.selectable).collect();
        for (page, chunk) in selectable.chunks(18).enumerate() {
            ui.nav.offset = page;
            ui.nav.hover = format!("perk/{}", chunk[0].id);
            ui.refresh(&s).unwrap();
            for d in chunk {
                assert!(
                    ui.canvas.target(&format!("perk/{}", d.id)).is_some(),
                    "{}",
                    d.id
                );
            }
        }
        s.combat.powers.level = 100;
        s.combat.powers.perk_points = 500;
        let mut left = 500;
        for d in &perks {
            let expected = if d.selectable { d.cap } else { 0 };
            left -= expected - s.combat.powers.perk(&d.id);
            for _ in 0..=d.cap {
                s.learn_perk(&d.id).unwrap();
            }
            assert_eq!(s.combat.powers.perk(&d.id), expected, "{}", d.id);
        }
        assert_eq!(s.combat.powers.perk_points, left);
        let mut t = installed((3, 0), 9);
        s.round_trip_into(&mut t).unwrap();
        assert_eq!(t.combat.powers.skills, s.combat.powers.skills);
        assert_eq!(t.combat.powers.perks, s.combat.powers.perks);
        assert_eq!(
            (t.combat.powers.perk_points, t.combat.powers.extra),
            (left, 10)
        );
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_inventory_loop() {
        let mut s = installed((3, 0), 9);
        add(&s, "money", 1000);
        add(&s, "r32", 1);
        add(&s, "p32", 6);
        s.action(Tab).unwrap();
        s.select_category(1).unwrap();
        s.inventory_key("r32", Digit1).unwrap();
        s.activate_slot(0).unwrap();
        s.logic.armory.borrow_mut().active_mut().unwrap().hp = 1.;
        s.logic.project_weapon().unwrap();
        s.inventory_key("r32", Delete).unwrap();
        assert_eq!(s.quantity("r32").unwrap(), 0);
        s.collect_drop(s.inventory.drops.len() - 1).unwrap();
        s.activate_slot(0).unwrap();
        assert_eq!(read(&s, &s.logic.current().unwrap(), "hp"), 1.into());
        let mut hud = crate::pipbuck::PipBuck::new().unwrap();
        hud.navigate(1);
        s.reward(5000.).unwrap();
        hud.refresh(&s).unwrap();
        assert!(hud.canvas.target("but1").is_some());
        hud.nav.sheet = 1;
        hud.refresh(&s).unwrap();
        assert!(hud.canvas.target("train/smallguns").is_some());
        s.train("smallguns").unwrap();
        s.train("smallguns").unwrap();
        hud.nav.sheet = 2;
        hud.refresh(&s).unwrap();
        s.learn_perk("pistol").unwrap();
        assert!(s.combat.powers.perk("pistol") > 0);
        s.inventory.trading = true;
        hud.navigate(6);
        hud.refresh(&s).unwrap();
        assert!(hud.canvas.target("trade/sparklecola").is_some());
        s.trade(0, "sparklecola").unwrap();
        assert_eq!(s.quantity("money").unwrap(), 960);
        s.trade(1, "sparklecola").unwrap();
        assert_eq!(s.quantity("money").unwrap(), 970);
        s.trade(2, "r32").unwrap();
        assert!(s.quantity("money").unwrap() < 970);
        hud.navigate(2);
        hud.refresh(&s).unwrap();
        assert!(hud.canvas.target("equip/r32").is_some());
        s.inventory_key("r32", Delete).unwrap();
        let mut loaded = installed((3, 0), 9);
        s.round_trip_into(&mut loaded).unwrap();
        assert_eq!(loaded.inventory.favorites[0], "r32");
        assert_eq!(loaded.inventory.sold["sparklecola"], 1);
        assert!(loaded.combat.powers.perk("pistol") > 0);
        assert_eq!(loaded.quantity("r32").unwrap(), 0);
        assert_eq!(
            loaded.quantity("money").unwrap(),
            s.quantity("money").unwrap()
        );
        assert_eq!(loaded.inventory.manual_drops().count(), 1);
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_equipment_quantity() {
        let mut s = installed((4, 0), 9);
        let i = s.land[&s.room]
            .grid
            .1
            .boxes
            .iter()
            .position(|b| b.contents.iter().any(|d| d.id == "rech" && d.count == 2))
            .unwrap();
        s.start_encounters().unwrap();
        s.take_container(i).unwrap();
        let drop = s
            .inventory
            .drops
            .iter()
            .position(|d| d.id == "rech")
            .unwrap();
        assert_eq!(s.inventory.drops[drop].count, 1);
        s.collect_drop(drop).unwrap();
        let item = s.logic.item("rech", &s.materials).unwrap();
        assert_eq!(read(&s, &item, "kol"), 1.into());
        s.logic.select_weapon("rech").unwrap();
        s.action(Tab).unwrap();
        s.select_category(1).unwrap();
        let mut hud = crate::pipbuck::PipBuck::new().unwrap();
        hud.navigate(2);
        hud.nav.hover = "equip/rech".into();
        hud.refresh(&s).unwrap();
        assert!(
            s.floaters
                .items
                .iter()
                .any(|f| f.text == s.item_name("rech"))
        );
        assert!(hud.canvas.target("equip/rech").is_some());
        let pixels = hud.canvas.rgba();
        for color in [[255, 255, 0], [0, 255, 255], [255, 119, 229]] {
            assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[..3] == color));
        }
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_scattered_pickup() {
        let mut s = installed((3, 0), 9);
        s.start_encounters().unwrap();
        let i = s.land[&s.room]
            .grid
            .1
            .boxes
            .iter()
            .position(|b| b.contents.iter().any(|d| d.id == "mont"))
            .unwrap();
        s.take_container(i).unwrap();
        assert_eq!(
            s.inventory
                .drops
                .iter()
                .find(|d| d.id == "mont")
                .unwrap()
                .count,
            1
        );
        let start = s.inventory.ground(s.room);
        assert!(!start.is_empty());
        // Keep the player out of auto-pickup range until the stack lands.
        s.world = World::with_stats(Point { x: 0., y: 0. }, s.world.stats());
        for _ in 0..60 {
            s.retry_pickup().unwrap();
        }
        let landed = s.inventory.ground(s.room);
        assert_ne!(landed[0].0, start[0].0);
        s.retry_pickup().unwrap();
        assert_eq!(landed, s.inventory.ground(s.room));
        for (x, y) in landed {
            s.world = World::with_stats(Point { x: x - 20., y }, s.world.stats());
            assert!(s.click_world(Point { x, y: y - 8. }).unwrap());
        }
        assert!(s.inventory.ground(s.room).is_empty());
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_crowbar() {
        use remains_sim::Point;
        let mut s = installed((3, 0), 9);
        let i = s.land[&s.room]
            .grid
            .1
            .boxes
            .iter()
            .position(|b| b.contents.iter().any(|d| d.id == "mont"))
            .unwrap();
        let pos = s.objects[&s.room].bodies[i].pos;
        let start = Point {
            x: pos.x - 54.,
            y: pos.y,
        };
        s.world = World::with_stats(start, s.world.stats());
        s.start_encounters().unwrap();
        assert!(
            s.click_world(Point {
                x: pos.x,
                y: pos.y - 20.
            })
            .unwrap()
        );
        assert!(!s.inventory.ground(s.room).is_empty());
        for (x, y) in s.inventory.ground(s.room) {
            assert!(s.click_world(Point { x, y: y - 8. }).unwrap());
        }
        s.action(Tab).unwrap();
        s.select_category(1).unwrap();
        let mut hud = crate::pipbuck::PipBuck::new().unwrap();
        hud.navigate(2);
        hud.nav.hover = "equip/mont".into();
        hud.refresh(&s).unwrap();
        assert!(
            hud.canvas.target("equip/mont").is_some(),
            "missing weapon hit area"
        );
        let hit = (0..800)
            .step_by(5)
            .flat_map(|y| (0..1200).step_by(10).map(move |x| [x as f32, y as f32]))
            .find_map(|p| {
                let hit = hud.hit(p, [1200., 800.]);
                (hit == "equip/mont").then_some(hit)
            })
            .unwrap();
        s.equip_visible(hit.strip_prefix("equip/").unwrap())
            .unwrap();
        assert_eq!(s.equipped_weapon_id().as_deref(), Some("mont"));
        s.action(Tab).unwrap();
        hud.refresh(&s).unwrap();
        s.world = World::with_stats(Point { x: 685., y: 640. }, s.world.stats());
        s.combat.aim_world = Some(Point { x: 740., y: 622. });
        let tile = 15 * remains_import::WIDTH + 18;
        assert_eq!(s.land[&s.room].grid.0[tile].hp, 150);
        for _ in 0..2 {
            assert!(s.fire().unwrap());
            s.combat.cooldown = 0;
        }
        assert_eq!(s.land[&s.room].grid.0[tile].phis, 0);
        let room = (1, 0);
        let wall = s.land[&room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.id == "septum")
            .unwrap();
        s.route.checkpoint = Some((room, Point { x: 555., y: 959. }));
        s.return_to_checkpoint().unwrap();
        for _ in 0..15 {
            if s.route.states[&room][wall].broken {
                break;
            }
            s.kick(true, false).unwrap();
            for _ in 0..15 {
                s.tick_combat().unwrap();
            }
            s.step_route(false).unwrap();
        }
        assert!(s.route.states[&room][wall].broken);
        s.route.story.line = Some(s.materials.campaign.dialogues["begDial"][0].clone());
        hud.refresh(&s).unwrap();
        let colors: std::collections::HashSet<_> = hud
            .canvas
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(i, _)| (35..195).contains(&(i % 1200)) && (30..190).contains(&(i / 1200)))
            .map(|(_, p)| p)
            .collect();
        assert!(colors.len() > 100, "portrait colors {}", colors.len());
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_recharging_pistol() {
        let mut s = installed((4, 0), 9);
        s.logic.receive("rech", 1, &s.materials).unwrap();
        let gun = read(&s, &read(&s, &s.logic.invent, "weapons"), "rech");
        assert_eq!(read(&s, &gun, "hold"), 20.into());
        s.logic.select_weapon("rech").unwrap();
        s.combat.draw_weapon();
        assert!(s.fire().unwrap());
        assert_eq!(read(&s, &gun, "hold"), 19.into());
        s.action(KeyR).unwrap();
        assert_eq!(read(&s, &gun, "hold"), 19.into());
        s.combat.cooldown = 0;
        for _ in 0..29 {
            s.recharge_weapon().unwrap();
        }
        assert_eq!(read(&s, &gun, "hold"), 19.into());
        s.recharge_weapon().unwrap();
        assert_eq!(read(&s, &gun, "hold"), 20.into());
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_weapon_timing() {
        let mut s = installed((4, 0), 9);
        add(&s, "r32", 1);
        add(&s, "p32", 10);
        s.combat.draw_weapon();
        s.action(KeyR).unwrap();
        for _ in 0..34 {
            s.tick_combat().unwrap();
        }
        assert_eq!(s.logic.armory.borrow().active().unwrap().loaded, 0);
        s.tick_combat().unwrap();
        assert_eq!(s.logic.armory.borrow().active().unwrap().loaded, 5);
        assert!(!s.fire().unwrap());
        for _ in 0..10 {
            s.tick_combat().unwrap();
        }
        assert!(s.fire().unwrap());
        assert_eq!(s.logic.armory.borrow().active().unwrap().loaded, 4);
        add(&s, "shotgun", 1);
        let ammo = s.materials.magazines["shotgun"].ammo.clone();
        add(&s, &ammo, 8);
        s.action(KeyL).unwrap();
        s.combat.cooldown = 0;
        let before = s.combat.bullets.len();
        assert!(s.fire().unwrap());
        assert_eq!(s.combat.bullets.len() - before, 5);
        let pellets = &s.combat.bullets[before..];
        assert_ne!(pellets[0].vy, pellets[4].vy);
        let mut restored = installed((4, 0), 9);
        s.round_trip_into(&mut restored).unwrap();
        for id in ["r32", "shotgun"] {
            let from = s.logic.armory.borrow();
            let to = restored.logic.armory.borrow();
            assert_eq!(from.weapons[id].loaded, to.weapons[id].loaded);
            assert_eq!(from.weapons[id].hp, to.weapons[id].hp);
        }
        assert_eq!(restored.equipped_weapon_id().as_deref(), Some("shotgun"));
        assert_eq!(restored.logic.armory.borrow().reserve["p32"], 5);
        restored.logic.select_weapon("r32").unwrap();
        add(&restored, "p32_1", 3);
        restored.action(Tab).unwrap();
        restored.select_category(5).unwrap();
        restored.equip_visible("p32_1").unwrap();
        assert_eq!(restored.logic.armory.borrow().reserve["p32"], 9);
        assert_eq!(restored.logic.armory.borrow().active().unwrap().loaded, 3);
        restored.action(Tab).unwrap();
        restored.combat.draw_weapon();
        assert!(restored.fire().unwrap());
        let bullet = restored.combat.bullets.last().unwrap();
        assert_eq!(bullet.effect.pierce, 10.);
        assert!((bullet.damage - 12.6).abs() < 0.001);
        add(&restored, "glau1", 1);
        let ammo = restored.materials.magazines["glau1"].ammo.clone();
        add(&restored, &ammo, 1);
        restored.action(KeyL).unwrap();
        restored.combat.cooldown = 0;
        assert!(restored.fire().unwrap());
        let grenade = restored.combat.bullets.last_mut().unwrap();
        assert_eq!(grenade.effect.blast, 120.);
        grenade.life = 1;
        restored.tick_combat().unwrap();
        assert!(restored.combat.fx.iter().any(|f| f.radius == 150.));
        for id in ["grenade", "mine", "dbomb"] {
            add(&s, id, 1);
            s.activate_item(id).unwrap();
            assert_eq!(s.equipped_weapon_id().as_deref(), Some(id));
            s.combat.cooldown = 0;
            assert!(s.fire().unwrap());
            assert_eq!(s.quantity(id).unwrap(), 0);
            assert_eq!(s.equipped_weapon_id(), None);
            let b = s.combat.bullets.last().unwrap();
            assert_eq!(b.effect.sticky, id == "dbomb");
            assert_eq!(b.effect.proximity > 0., id == "mine");
            assert_eq!(
                b.life,
                match id {
                    "mine" => 15,
                    "grenade" => 75,
                    _ => 90,
                }
            );
        }
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_armory() {
        let mut s = installed((4, 0), 9);
        for key in [KeyF, KeyF, KeyF, Tab] {
            s.action(key).unwrap();
        }
        assert_eq!(current(&s), V::Null);
        s.select_category(1).unwrap();
        s.equip_visible("r32").unwrap();
        s.action(KeyL).unwrap();
        assert!(s.smoke_ok(false), "{:?}", s.panel());
        assert_eq!(s.nearby(), None);
        s.tick(Input::default()).unwrap();
        let items = read(&s, &s.logic.invent, "items");
        let rounds = read(&s, &items, "p32");
        let gun = current(&s);
        assert_eq!(s.logic.rt.text(read(&s, &rounds, "nazv")), "Round cal. 32");
        assert!(s.panel().iter().any(|line| line.contains("Round cal. 32")));
        assert_eq!(read(&s, &rounds, "invCat"), 2.into());
        assert_eq!(
            read(&s, &rounds, "mass"),
            s.materials.ammo_mass["p32"].into()
        );
        assert_eq!(
            read(&s, &read(&s, &s.logic.invent, "mass"), "2"),
            (s.materials.ammo_mass["p32"] * 5.).into()
        );
        assert_eq!(read(&s, &s.logic.invent, "massW"), read(&s, &gun, "mass"));
        assert!(s.logic.rt.num(read(&s, &gun, "mass")) > 0.);
        let holder = read(&s, &s.logic.gui, "holder");
        assert!(
            s.logic
                .rt
                .text(read(&s, &holder, "htmlText"))
                .contains("5/5 (5)")
        );
        s.action(KeyU).unwrap();
        assert!(s.smoke_ok(true));
        assert_eq!(
            s.land[&(3, 0)]
                .grid
                .1
                .boxes
                .iter()
                .filter(|b| b.spec.id == "chest" && b.contents.iter().any(|item| item.id == "col1"))
                .count(),
            2
        );
        s.reset((4, 0), crate::SCENARIOS[9].start).unwrap();
        assert!(s.nearby().is_some());
        assert_eq!(current(&s), V::Null);
        assert_eq!(s.panel()[1], "TAB  INVENTORY");
        s.action(KeyF).unwrap();
        s.action(KeyF).unwrap();
        assert_eq!(
            read(
                &s,
                &read(&s, &read(&s, &s.logic.invent, "items"), "p32"),
                "kol"
            ),
            10.into()
        );
        s.reset((4, 0), crate::SCENARIOS[9].start).unwrap();
        assert!(
            s.logic
                .rt
                .keys(read(&s, &s.logic.invent, "items"))
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn menu_air() {
        let s = installed((1, 0), 0);
        let c = &s.logic.rt;
        let w = s.logic.world.clone();
        let get = |v: &V, k: &str| read(&s, v, k);
        let page = get(&get(&get(&w, "pip"), "pages"), "5");
        let vis = get(&page, "vis");
        let ctr = get(&w, "ctr");
        let label = |k: &str| c.text(get(&get(&get(&vis, k), "text"), "text"));
        let id = |r: &V| c.text(get(&get(r, "id"), "text"));
        let info = || c.text(get(&get(&vis, "info"), "htmlText"));
        c.set(
            c.class("Res"),
            "d",
            c.xml(include_str!("menu_air.xml")).unwrap(),
        )
        .unwrap();
        let check = |draft: bool| {
            let call = |name: &str, args: Vec<V>| {
                #[cfg(feature = "upper-draft")]
                if draft {
                    return c.call_reference(page.clone(), name, &args).unwrap();
                }
                c.call(page.clone(), name, args).unwrap()
            };
            for k in ["butOk", "butDef", "but3"] {
                c.set(get(&get(&vis, k), "text"), "text", "".into())
                    .unwrap();
            }
            call("updateLang", vec![]);
            let mut rows = vec![format!(
                "MENU labels {} {} {}",
                label("butOk"),
                label("butDef"),
                label("but3")
            )];
            c.set(page.clone(), "page2", 3.into()).unwrap();
            c.call(page.clone(), "setStatus", vec![]).unwrap();
            let list = get(&page, "statArr");
            let entry = get(&list, "15");
            let event = c.instance("MouseEvent");
            c.set(event.clone(), "currentTarget", entry.clone())
                .unwrap();
            call("statInfo", vec![event.clone()]);
            rows.push(format!("MENU hover {} {}", id(&entry), info()));
            c.set(ctr.clone(), "setkeyOn", true.into()).unwrap();
            call("itemClick", vec![event.clone()]);
            rows.push(format!(
                "MENU blocked {} {}",
                id(&entry),
                c.num(get(&entry, "visible"))
            ));
            c.set(ctr.clone(), "setkeyOn", false.into()).unwrap();
            call("itemClick", vec![event.clone()]);
            let first = get(&list, "0");
            c.set(event.clone(), "currentTarget", first.clone())
                .unwrap();
            call("statInfo", vec![event]);
            rows.push(format!(
                "MENU loot {} {} {}",
                id(&first),
                c.num(get(&entry, "visible")),
                info()
            ));
            assert_eq!(
                rows.join("\n"),
                include_str!("menu_air.txt").trim(),
                "draft={draft}"
            );
        };
        #[cfg(feature = "upper-draft")]
        check(true);
        check(false);
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn pip_pickup() {
        for manual in [false, true] {
            let mut s = installed((4, 0), 9);
            let mut ui = crate::pipbuck::PipBuck::new().unwrap();
            let toggle = |s: &mut GameSession, ui: &mut crate::pipbuck::PipBuck| {
                s.action(Tab).unwrap();
                ui.navigate(5);
                ui.refresh(s).unwrap();
                ui.toggle(s, "autotake").unwrap();
                ui.refresh(s).unwrap();
                ui.toggle(s, "vsWeaponNew").unwrap();
                ui.refresh(s).unwrap();
                s.action(Tab).unwrap();
            };
            toggle(&mut s, &mut ui);
            assert_eq!(read(&s, &s.logic.world, "vsWeaponNew"), false.into());
            if manual {
                let mut restored = installed((4, 0), 9);
                s.round_trip_into(&mut restored).unwrap();
                assert_eq!(
                    read(&restored, &restored.logic.world, "vsWeaponNew"),
                    false.into()
                );
                // Loading starts the campaign, where loot has a ground body and a delay.
                // Exercise its actual checkAuto policy separately from the armory fixture.
                assert!(restored.combat.campaign);
                for (id, auto) in [("r32", false), ("p32", true)] {
                    let item = restored
                        .logic
                        .make_item(id, &restored.materials, 1)
                        .unwrap();
                    assert_eq!(restored.auto_pickup(&item).unwrap(), auto);
                }
            }
            for _ in 0..2 {
                s.action(KeyF).unwrap();
                if !s.inventory.drops.is_empty() {
                    break;
                }
            }
            assert_eq!(s.inventory.drops.len(), 1);
            let drop = &s.inventory.drops[0];
            assert_eq!((&*drop.id, drop.count), ("r32", 1));
            let Source::Container(index) = drop.source else {
                panic!()
            };
            assert!(!s.available(index));
            let item = read(&s, &read(&s, &s.logic.invent, "items"), "r32");
            let count = |s: &GameSession| read(s, &item, "kol");
            s.tick(Input::default()).unwrap();
            assert_eq!(count(&s), 0.into());
            assert!(matches!(s.target(), Some(Target::Drop(0))));
            assert_eq!(
                s.panel()[0],
                format!(
                    "E  {} — {}",
                    s.label("gui.take", "Take"),
                    s.item_name("r32")
                )
            );
            if manual {
                s.action(KeyF).unwrap();
            } else {
                toggle(&mut s, &mut ui);
                assert_eq!(count(&s), 0.into());
                s.tick(Input::default()).unwrap();
            }
            assert_eq!(count(&s), 1.into());
            assert!(s.inventory.drops.is_empty());
            s.take_container(index).unwrap();
            s.tick(Input::default()).unwrap();
            assert_eq!(count(&s), 1.into());
        }
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn pip_display() {
        let mut s = installed((1, 0), 0);
        add(&s, "p32", 10);
        s.action(KeyCode::Tab).unwrap();
        let mut ui = crate::pipbuck::PipBuck::new().unwrap();
        assert_eq!(s.inventory.stacks[0].count, 10);
        for n in [5, 2, 8] {
            ui.navigate(n);
            ui.refresh(&s).unwrap();
            if let Some(dir) = std::env::var_os("PIP_DUMP") {
                std::fs::write(
                    std::path::PathBuf::from(dir).join(format!("pip{n}.rgba")),
                    ui.canvas.rgba(),
                )
                .unwrap();
            }
            assert_eq!(ui.hit([100., 250.], [1200., 800.]), "but2");
            if n == 5 {
                assert_eq!(ui.hit([245., 214.], [1200., 800.]), "zoom100");
                assert_eq!(ui.hit([142.5, 107.], [640., 400.]), "zoom100");
                let before = ui.canvas.rgba().to_vec();
                assert_eq!(ui.hit([570., 210.], [1200., 800.]), "zoom100");
                assert_eq!(ui.hit([60., 710.], [1200., 800.]), "but0");
                ui.toggle(&mut s, "zoom100").unwrap();
                ui.refresh(&s).unwrap();
                assert_ne!(
                    before.as_slice(),
                    ui.canvas.rgba(),
                    "checkbox did not change"
                );
                ui.toggle(&mut s, "zoom100").unwrap();
                ui.refresh(&s).unwrap();
                assert!(ui.toggle(&mut s, "fullscreen").unwrap());
                assert_eq!(ui.hit([245., 635.], [1200., 800.]), "autotake");
                // Verify the constructor's listener actually controls navigation.
                let world = s.logic.world.clone();
                let pip = read(&s, &world, "pip");
                let page = read(&s, &read(&s, &pip, "pages"), "5");
                let row = read(&s, &read(&s, &page, "statArr"), "15");
                let back = read(&s, &row, "back");
                ui.nav.hover = "autotake".into();
                ui.refresh(&s).unwrap();
                if let Some(dir) = std::env::var_os("PIP_DUMP") {
                    std::fs::write(
                        std::path::PathBuf::from(dir).join("pip53.rgba"),
                        ui.canvas.rgba(),
                    )
                    .unwrap();
                }
                for (id, top) in [("zoom100", 201.5), ("autotake", 621.5)] {
                    for (x, y, inside) in [
                        (196., top + 1., true),
                        (755., top + 24., true),
                        (194., top + 12., false),
                        (757., top + 12., false),
                        (245., top - 1., false),
                        (245., top + 26., false),
                    ] {
                        assert_eq!(ui.canvas.hit(x, y) == Some(id), inside, "{id} {x} {y}");
                    }
                }
                let mouse = read(&s, &back, "$mouse");
                assert_eq!(read(&s, &mouse, "target"), back);
                assert_eq!(read(&s, &mouse, "currentTarget"), row);
                assert_eq!(read(&s, &mouse, "eventPhase"), 3.into());
                assert_eq!(read(&s, &mouse, "type"), "mouseOver".into());
                ui.nav.hover.clear();
                ui.refresh(&s).unwrap();
                assert_eq!(read(&s, &mouse, "type"), "mouseOut".into());
                let hit = |ui: &crate::pipbuck::PipBuck| ui.hit([245., 635.], [1200., 800.]);
                for (node, key) in [(&row, "mouseChildren"), (&back, "mouseEnabled")] {
                    s.logic.rt.set(node.clone(), key, false.into()).unwrap();
                    ui.refresh(&s).unwrap();
                    assert!(hit(&ui).is_empty());
                    s.logic.rt.set(node.clone(), key, true.into()).unwrap();
                }
                let opaque = ui.canvas.rgba().to_vec();
                s.logic.rt.set(row.clone(), "alpha", 0.into()).unwrap();
                ui.refresh(&s).unwrap();
                assert_ne!(opaque, ui.canvas.rgba());
                assert_eq!(hit(&ui), "autotake");
                s.logic.rt.set(row.clone(), "alpha", 1.into()).unwrap();
                ui.refresh(&s).unwrap();
                assert_eq!(opaque, ui.canvas.rgba());
                let args = vec!["click".into(), read(&s, &page, "itemClick")];
                s.logic
                    .rt
                    .call(row.clone(), "removeEventListener", args.clone())
                    .unwrap();
                ui.toggle(&mut s, "autotake").unwrap();
                assert_eq!(read(&s, &page, "page2"), 3.into());
                let over = vec!["mouseOver".into(), read(&s, &page, "statInfo")];
                s.logic
                    .rt
                    .call(row.clone(), "removeEventListener", over.clone())
                    .unwrap();
                ui.refresh(&s).unwrap();
                assert!(hit(&ui).is_empty());
                s.logic
                    .rt
                    .call(row.clone(), "addEventListener", over)
                    .unwrap();
                s.logic.rt.call(row, "addEventListener", args).unwrap();
                ui.refresh(&s).unwrap();
                assert_eq!(hit(&ui), "autotake");
                ui.toggle(&mut s, "autotake").unwrap();
                ui.refresh(&s).unwrap();
                assert_eq!(ui.hit([245., 184.], [1200., 800.]), "vsWeaponNew");
                assert!(ui.hit([245., 635.], [1200., 800.]).is_empty());
                let w = s.logic.world.clone();
                assert_eq!(read(&s, &w, "vsWeaponNew"), true.into());
                if let Some(dir) = std::env::var_os("PIP_DUMP") {
                    std::fs::write(
                        std::path::PathBuf::from(dir).join("pip6.rgba"),
                        ui.canvas.rgba(),
                    )
                    .unwrap();
                }
                for (x, y, inside) in [
                    (196., 172., true),
                    (755., 196., true),
                    (194., 180., false),
                    (757., 180., false),
                    (245., 170., false),
                    (245., 197., false),
                ] {
                    assert_eq!(
                        ui.canvas.hit(x, y) == Some("vsWeaponNew"),
                        inside,
                        "{x} {y}"
                    );
                }
                ui.toggle(&mut s, "vsWeaponNew").unwrap();
                ui.refresh(&s).unwrap();
                assert_eq!(read(&s, &w, "checkLoot"), true.into());
                assert_eq!(read(&s, &w, "vsWeaponNew"), false.into());
                ui.toggle(&mut s, "zoom100").unwrap();
                assert_eq!(read(&s, &w, "zoom100"), true.into());
                assert_eq!(ui.hit([500., 110.], [1200., 800.]), "tab3");
                assert!(!ui.click_button(&s, "tab3").unwrap());
                assert_eq!(read(&s, &page, "page2"), 3.into());
                ui.nav.hover = "zoom100".into();
                ui.refresh(&s).unwrap();
                assert_eq!(ui.hit([245., 214.], [1200., 800.]), "zoom100");
                ui.toggle(&mut s, "autotake").unwrap();
                ui.refresh(&s).unwrap();
                assert_eq!(read(&s, &w, "vsWeaponNew"), false.into());
                let root = read(&s, &pip, "vis");
                let but = read(&s, &root, "but2");
                let label = read(&s, &but, "text");
                assert_eq!(read(&s, &but, "totalFrames"), 2.into());
                let tab = read(&s, &read(&s, &page, "vis"), "but3");
                assert_eq!(read(&s, &tab, "totalFrames"), 5.into());
                // Only change the SWF frame. Keep the text, page and hover state fixed.
                let mut canvas = remains_import::player::ui_skins::Canvas::new().unwrap();
                let mut paint = |frame: i32| {
                    let c = &s.logic.rt;
                    c.call(but.clone(), "gotoAndStop", vec![frame.into()])
                        .unwrap();
                    canvas
                        .render(s.materials.ui.as_ref().unwrap(), c, root.clone())
                        .unwrap();
                    canvas.rgba().to_vec()
                };
                let normal = paint(1);
                assert!(normal != paint(2), "button frames rendered identically");
                assert!(normal == paint(1), "frame 1 did not restore the skin");
                let ctr = read(&s, &world, "ctr");
                s.logic
                    .rt
                    .set(ctr.clone(), "setkeyOn", true.into())
                    .unwrap();
                assert!(!ui.click_button(&s, "but2").unwrap());
                assert!(!ui.click_button(&s, "but0").unwrap());
                assert_eq!(ui.nav.page, 5);
                s.logic.rt.set(ctr, "setkeyOn", false.into()).unwrap();
                ui.click_button(&s, "but2").unwrap();
                assert_eq!(ui.nav.page, 2);
                ui.refresh(&s).unwrap();
                assert_eq!(read(&s, &but, "currentFrame"), 2.into());
                assert_eq!(read(&s, &but, "text"), label);
                assert!(ui.canvas.target("tab3").is_none());
                ui.click_button(&s, "but5").unwrap();
                ui.refresh(&s).unwrap();
                assert_eq!(ui.nav.page, 5);
                assert_eq!(read(&s, &but, "currentFrame"), 1.into());
                assert_eq!(read(&s, &but, "text"), label);
                assert!(ui.click_button(&s, "but0").unwrap());
            }
            let bytes = ui.canvas.rgba();
            assert!(bytes.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count() > 200000);
        }
        s.action(KeyCode::Tab).unwrap();
        ui.refresh(&s).unwrap();
        let pip = read(&s, &s.logic.world, "pip");
        assert_eq!(read(&s, &pip, "active"), false.into());
    }
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn settings_menu() {
        use crate::controls::Action;
        let mut s = installed((1, 0), 0);
        assert_eq!(s.keymap().action(KeyA, false), Action::Left);
        assert_eq!(s.keymap().action(KeyQ, false), Action::Grab);
        assert_eq!(s.keymap().action(Space, false), Action::Jump);
        assert_eq!(s.keymap().action(KeyE, false), Action::Interact);
        assert_eq!(s.keymap().action(KeyX, false), Action::Dash);
        assert_eq!(s.keymap().action(KeyR, false), Action::Reload);
        assert_eq!(crate::controls::binding(KeyR, false), Action::Reload);
        assert_eq!(s.keymap().action(Tab, false), Action::Inventory);
        let mut ui = crate::pipbuck::PipBuck::new().unwrap();
        s.action(Tab).unwrap();
        ui.navigate(5);
        ui.refresh(&s).unwrap();
        let size = [1200., 800.];
        let mut range = (101f32, -1f32);
        for y in (150..360).step_by(2) {
            for x in (400..780).step_by(2) {
                if let Some((id, value)) = ui.slider_at([x as f32, y as f32], size)
                    && id == "opt1_2"
                {
                    range.0 = range.0.min(value);
                    range.1 = range.1.max(value);
                }
            }
        }
        assert!(range.0 < 5. && range.1 > 95., "slider range {range:?}");
        s.apply_volume("opt1_2", 65.).unwrap();
        assert_eq!(s.settings.volume("opt1_2"), Some(0.65));
        let snd = s.logic.rt.class("Snd");
        let volume = s.logic.rt.get(snd, "musicVol").unwrap();
        assert!((s.logic.rt.num(volume) - 0.65).abs() < 1e-9);
        assert_eq!(read(&s, &s.logic.world, "quakeCam"), true.into());
        ui.toggle(&mut s, "quake").unwrap();
        assert!(!s.settings.quake_cam);
        assert_eq!(read(&s, &s.logic.world, "quakeCam"), false.into());
        ui.refresh(&s).unwrap();
        assert!(!ui.click_button(&s, "tab4").unwrap());
        ui.refresh(&s).unwrap();
        let world = s.logic.world.clone();
        let pip = read(&s, &world, "pip");
        let page = read(&s, &read(&s, &pip, "pages"), "5");
        assert_eq!(read(&s, &page, "page2"), 4.into());
        let arr = read(&s, &page, "arr");
        assert!(s.logic.rt.num(read(&s, &arr, "length")) > 18.);
        ui.scroll_page(&s, 1).unwrap();
        ui.refresh(&s).unwrap();
        assert_eq!(s.logic.rt.num(read(&s, &page, "scrl")), 1.);
        ui.scroll_page(&s, -1).unwrap();
        ui.refresh(&s).unwrap();
        let key_action = (0..18).find_map(|i| {
            let row = read(&s, &read(&s, &page, "statArr"), &i.to_string());
            let id = read(&s, &read(&s, &row, "id"), "text");
            (s.logic.rt.text(id) == "keyLeft").then_some("key1:keyLeft".to_string())
        });
        assert!(key_action.is_some());
        ui.click_key(&s, "key1:keyLeft").unwrap();
        let ctr = read(&s, &world, "ctr");
        assert_eq!(read(&s, &ctr, "setkeyOn"), true.into());
        assert!(s.capture_key(KeyZ).unwrap());
        assert_eq!(read(&s, &ctr, "setkeyOn"), false.into());
        ui.refresh(&s).unwrap();
        assert!(ui.canvas.target("butOk").is_some());
        assert!(!ui.click_button(&s, "butOk").unwrap());
        s.sync_keymap().unwrap();
        assert_eq!(s.keymap().action(KeyZ, false), Action::Left);
        assert!(s.quest_name("trWalk").contains("[Z]"));
        assert!(!s.quest_name("trWalk").contains(['{', '}']));
        assert!(s.quest_name("trTele").contains("[Q]"));
        for (key, page, sheet) in [
            (KeyI, 2, 0),
            (KeyO, 1, 0),
            (KeyL, 1, 0),
            (KeyK, 1, 1),
            (KeyJ, 3, 0),
            (KeyM, 3, 2),
        ] {
            assert_eq!(s.keymap().action(key, false), Action::Panel(page, sheet));
            assert_eq!(
                crate::controls::binding(key, false),
                Action::Panel(page, sheet)
            );
        }
        let mut settings = s.settings.clone();
        let action = settings.keys.get_mut("keyAction").unwrap();
        action.a1 = None;
        // Moving left to Z freed A. X is already assigned to keySpell2.
        action.a2 = Some("65".into());
        s.apply_settings(settings).unwrap();
        assert_eq!(s.keymap().action(KeyA, false), Action::Interact);
        assert!(
            s.target_label(Some(Target::Device(0, "gui.open")))
                .starts_with("A ")
        );
        assert!(s.help_text(s.label("client.depart", "")).contains("[A]"));
        ui.refresh(&s).unwrap();
        assert!(!ui.click_button(&s, "tab5").unwrap());
        ui.refresh(&s).unwrap();
        assert_eq!(read(&s, &page, "page2"), 5.into());
        assert!(!ui.click_button(&s, "tab1").unwrap());
        ui.refresh(&s).unwrap();
        assert!(!ui.click_button(&s, "tab2").unwrap());
        ui.refresh(&s).unwrap();
        let mut restored = installed((1, 0), 0);
        s.round_trip_into(&mut restored).unwrap();
        assert_eq!(restored.keymap().action(KeyA, false), Action::Interact);
        assert_eq!(restored.key_caption("keyAction"), "A");
        assert_eq!(restored.settings.volume("opt1_2"), Some(0.65));
        assert!(!restored.settings.quake_cam);
        assert_eq!(
            restored
                .settings
                .keys
                .get("keyLeft")
                .and_then(|b| b.a1.as_deref()),
            Some("90")
        );
        assert_eq!(restored.keymap().action(KeyZ, false), Action::Left);
        s.action(Tab).unwrap();
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn options_swf() {
        let mut s = installed((1, 0), 0);
        let w = s.logic.world.clone();
        let pip = read(&s, &w, "pip");
        let pages = read(&s, &pip, "pages");
        let verify = |page: V, app: bool| {
            let c = &s.logic.rt;
            let fields: Vec<_> = include_str!("pages_air.txt")
                .split_whitespace()
                .skip(1)
                .map(|x| x.parse::<f64>().unwrap())
                .collect();
            let vis = read(&s, &page, "vis");
            let mut observed = vec![
                read(&s, &vis, "x"),
                read(&s, &vis, "y"),
                read(&s, &vis, "visible"),
            ];
            if app {
                for j in 1..=5 {
                    observed.push(read(&s, &read(&s, &vis, &format!("but{j}")), "visible"));
                }
            } else {
                let log = read(&s, &read(&s, &page, "info"), "parent");
                assert_eq!(read(&s, &log, "parent"), vis);
                let help = read(&s, &read(&s, &pip, "vis"), "butHelp");
                observed.extend([
                    read(&s, &help, "visible"),
                    read(&s, &log, "x"),
                    read(&s, &log, "y"),
                ]);
            }
            assert_eq!(
                observed.into_iter().map(|x| c.num(x)).collect::<Vec<_>>(),
                if app { &fields[6..] } else { &fields[..6] }
            );
        };
        for i in ["5", "8"] {
            let page = read(&s, &pages, i);
            let rows = read(&s, &page, "statArr");
            assert_eq!(s.logic.rt.num(read(&s, &rows, "length")), 18.);
            assert_ne!(read(&s, &rows, "0"), read(&s, &rows, "1"));
            let vis = read(&s, &page, "vis");
            assert_eq!(read(&s, &vis, "parent"), read(&s, &pip, "vis"));
            verify(page, i == "8");
        }
        #[cfg(feature = "upper-draft")]
        for (class, key, item) in [
            ("PipPageOpt", "opt", "visPipOptItem"),
            ("PipPageApp", "app", "visPipQuestItem"),
        ] {
            let c = &s.logic.rt;
            let page = c.instance(class);
            // The translation resolves these SWF globals on its receiver.
            c.set(page.clone(), item, c.class(item)).unwrap();
            c.set(page.clone(), "file", c.instance("FileReference"))
                .unwrap();
            c.set(page.clone(), "maxrows", 18.into()).unwrap();
            if key == "opt" {
                c.set(
                    read(&s, &read(&s, &pip, "vis"), "butHelp"),
                    "visible",
                    true.into(),
                )
                .unwrap();
            }
            c.call_reference(page.clone(), class, &[pip.clone(), key.into()])
                .unwrap();
            verify(page, key == "app");
        }
        for mode in [2, 0] {
            s.toggle_zoom_option().unwrap();
            assert_eq!(read(&s, &w, "zoom100"), (mode == 0).into());
            assert_eq!(read(&s, &read(&s, &w, "cam"), "isZoom"), mode.into());
            assert_eq!(read(&s, &pip, "isSaveConf"), true.into());
        }
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_round_trip_shares_world_and_inventory() {
        let mut s = installed((1, 0), 0);
        add(&s, "r32", 1);
        add(&s, "p32", 10);
        let w = read(&s, &s.logic.rt.class("World"), "w");
        let player = read(&s, &w, "gg");
        let start = read(&s, &w, "loc");
        let boxes = read(&s, &start, "objs");
        let index = s.land[&s.room]
            .grid
            .1
            .boxes
            .iter()
            .position(|b| !b.contents.is_empty())
            .unwrap();
        let interaction = s.interaction(index).unwrap();
        s.take_container(index).unwrap();
        let stack = &s.land[&s.room].grid.1.boxes[index].contents[0];
        let item = read(&s, &read(&s, &s.logic.invent, "items"), &stack.id);
        let count = read(&s, &item, "kol");
        let gun = current(&s);
        s.action(KeyL).unwrap();
        for (horizontal, target) in [(-1, (0, 0)), (1, (1, 0))] {
            assert!((0..90).any(|_| {
                s.tick(Input {
                    horizontal,
                    ..Default::default()
                })
                .unwrap()
            }));
            assert_eq!(s.room, target);
            let here = read(&s, &w, "loc");
            assert_eq!(here == start, target == (1, 0));
            assert_eq!(read(&s, &start, "active"), (here == start).into());
            assert_eq!(read(&s, &start, "objs"), boxes);
            if here != start {
                assert_eq!(read(&s, &start, "gg"), V::Null);
            }
            assert_eq!(read(&s, &player, "stayOsn"), V::Null);
            assert_eq!(read(&s, &player, "loc"), here);
            assert_eq!(read(&s, &here, "gg"), player);
            assert_eq!(read(&s, &player, "X"), s.world.sample(1.).x.into());
            assert_eq!(read(&s, &player, "invent"), read(&s, &w, "invent"));
            assert_eq!(read(&s, &s.logic.gui, "gg"), player);
            assert_eq!(read(&s, &gun, "owner"), player);
            assert_eq!(current(&s), gun);
            assert_eq!(read(&s, &gun, "hold"), 5.into());
        }
        assert_eq!(s.interaction(index).unwrap(), interaction);
        assert!(!s.available(index));
        s.take_container(index).unwrap();
        assert_eq!(read(&s, &item, "kol"), count);
        s.action(KeyU).unwrap();
        assert_eq!(read(&s, &gun, "hold"), 0.into());
        assert!(s.panel()[1].contains("0/5 (10)"));
    }

    // Exercise the real session bindings in isolation. Never run a second world tick.
    #[cfg(feature = "upper-draft")]
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_upper_inventory_bindings() {
        let s = installed((3, 0), 9);
        add(&s, "money", 10);
        add(&s, "p32", 6);
        let c = &s.logic.rt;
        let inv = &s.logic.invent;
        let world = read(&s, &c.class("World"), "w");
        assert_eq!(read(&s, &world, "invent"), *inv);
        assert_eq!(c.class_name(inv.clone()), "Invent");
        assert_eq!(c.class_name(read(&s, &world, "pers")), "Pers");
        let items = read(&s, inv, "items");
        let spend = |id: &str| {
            c.call(
                inv.clone(),
                "minusItem",
                vec![id.into(), 2.into(), false.into()],
            )
            .unwrap();
            read(&s, &read(&s, &items, id), "kol")
        };
        assert_eq!(spend("money"), 8.into());
        assert_eq!(s.quantity("money").unwrap(), 8);
        assert_eq!(spend("p32"), 4.into());
        eprintln!("Armory after raw minusItem: {}", s.quantity("p32").unwrap());
        // The translated operation only owns the dynamic stack.
        let count = c.num(read(&s, &read(&s, &items, "p32"), "kol")) as u32;
        s.logic.set_reserve("p32", count);
        assert_eq!(s.quantity("p32").unwrap(), 4);
        c.set(world.clone(), "checkLoot", false.into()).unwrap();
        c.call(inv.clone(), "calcMass", vec![]).unwrap();
        assert_eq!(read(&s, &world, "checkLoot"), true.into());

        // These constructors reach the client's host via Runtime::create.
        for symbol in ["visPipInvItem", "visPipMap", "visPipWMap", "URLLoader"] {
            let result = c.call(c.class(symbol), "new", vec![]);
            eprintln!("{symbol}.new: {result:?}");
            if symbol == "visPipInvItem" {
                assert_eq!(c.class_name(result.unwrap()), "MovieClip");
            }
        }
    }
}
