use crate::{combat::Bullet, session::GameSession};
use remains_import::Coord;
use remains_logic::{Result, V};
use remains_sim::Point;
use std::collections::VecDeque;

pub(crate) const AIR_SKILLS: [&str; 2] = ["smallguns", "magic"];
pub(crate) const MAX_MANA: f64 = 400.;
pub(crate) const MAX_SKILL: u32 = 20;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Held {
    Crate(Coord, usize),
    Enemy(Coord, usize),
}

pub struct SatsTarget {
    pub enemy: usize,
    weapon: String,
    shots: u32,
    price: f64,
}

#[derive(Default)]
pub struct Powers {
    pub targeting: bool,
    pub queue: VecDeque<SatsTarget>,
    pub held: Option<Held>,
    hold_ticks: u16,
    pub thrown: Option<(Coord, usize, u8)>,
    pub magic: f64,
    pub horn_alpha: u8,
    pub mana: f64,
    pub ap: f64,
    pub level: u32,
    pub xp: f64,
    pub points: u32,
    pub perk_points: u32,
    pub stimulants: crate::health::Stimulants,
    pub flight_ticks: u16,
    pub swim_ticks: u16,
    pub skill_gain: u32,
    pub skills: std::collections::BTreeMap<String, u32>,
    pub perks: std::collections::BTreeMap<String, u32>,
    pub extra: u32,
    pub legacy_sats: u32,
    pub wave: u32,
    delay: u16,
}

impl Powers {
    pub fn new() -> Self {
        Self {
            magic: 1000.,
            mana: MAX_MANA,
            ap: 80.,
            level: 1,
            skill_gain: 5,
            wave: 1,
            ..Default::default()
        }
    }

    pub fn available_ap(&self) -> f64 {
        (self.ap
            - self
                .queue
                .iter()
                .map(|q| q.price * f64::from(q.shots))
                .sum::<f64>())
        .max(0.)
    }

    pub fn cancel_target(&mut self) {
        self.queue.pop_back();
        self.targeting = !self.queue.is_empty();
    }

    pub fn cooling_down(&self) -> bool {
        self.delay > 0
    }

    pub fn status(&self, session: &GameSession) -> String {
        if self.targeting {
            return format!(
                "SATS   {} {:.0}   x{}   {} / {}",
                session.label("pip.ap", "AP"),
                self.available_ap(),
                self.queue.len(),
                session.key_caption("keySats"),
                session.label("key.rmb", "RMB")
            );
        }
        if self.held.is_some() {
            let release = format!(
                "{} / {}   {}",
                session.key_caption("keyTele"),
                session.label("key.rmb", "RMB"),
                session.label("gui.drop", "Release")
            );
            return if self.perk("telethrow") == 0 {
                format!(
                    "{release}    {}: {}",
                    session.label("client.release", "Perk required"),
                    session.label("eff.telethrow", "Throw")
                )
            } else {
                format!(
                    "{release}    {}   {}",
                    session.label("key.lmb", "LMB"),
                    session.label("client.throw", "Throw")
                )
            };
        }
        if self.points > 0 {
            return session
                .help_text(session.label("client.status", "Lv. @1  +@2    {keyPip} → Status"))
                .replace("@1", &self.level.to_string())
                .replace("@2", &self.points.to_string());
        }
        String::new()
    }
}

pub(crate) struct Experience {
    pub current: f64,
    pub previous: f64,
    pub next: f64,
}

impl GameSession {
    pub(crate) fn experience(&self) -> Experience {
        let p = &self.combat.powers;
        Experience {
            current: p.xp,
            previous: self.options.threshold(p.level.saturating_sub(1)),
            next: self.options.threshold(p.level),
        }
    }
}
impl GameSession {
    pub(crate) fn held_mass(&self) -> Option<f64> {
        match self.combat.powers.held {
            Some(Held::Enemy(_, i)) => self.combat.enemies.get(i).map(|e| e.spec.mass),
            Some(Held::Crate(room, i)) => self
                .objects
                .get(&room)
                .and_then(|o| o.bodies.get(i))
                .map(|b| b.spec.mass),
            None => None,
        }
    }

    pub fn step_horn(&mut self) {
        let combat = &self.combat;
        let mass = self.held_mass();
        let target = if combat.defeated() {
            0
        } else if self.world.hover_cost() > 0. || mass.is_some_and(|m| m >= 1.) {
            100
        } else if mass.is_some()
            || ((!combat.holstered || combat.lift_ticks > 0)
                && self.logic.armory.borrow().equipped.is_some())
        {
            50
        } else {
            0
        };
        let a = &mut self.combat.powers.horn_alpha;
        *a = target.clamp(a.saturating_sub(5), *a + 5);
    }

    pub fn cast(&mut self) {
        let Some(aim) = self.combat.aim_world else {
            return;
        };
        let powers = &mut self.combat.powers;
        if powers.delay > 0 || powers.held.is_some() || !powers.queue.is_empty() || powers.targeting
        {
            return;
        }
        let id = if powers.skill("magic") > 0 {
            "mbul"
        } else {
            "telebul"
        };
        let Some(spec) = self.materials.spells.get(id) else {
            return;
        };
        let mult = [1., 1., 1.5, 2.][self.combat.health.stage(0)]
            * [1., 0.8, 0.65, 0.5][powers.perk("warlock").min(3) as usize];
        let mana = spec.mana * mult;
        if powers.magic < spec.magic * mult || powers.mana < mana {
            return;
        }
        let p = self.world.sample(1.);
        let y = p.y - self.world.height() * 0.66;
        let (dx, dy) = (aim.x - p.x, aim.y - y);
        let len = dx.hypot(dy);
        if len < 1. {
            return;
        }
        powers.magic -= spec.magic * mult;
        powers.mana -= mana;
        powers.delay = spec.rapid.max(1);
        self.combat.bullets.push(Bullet {
            faction: crate::combat::PLAYER_FACTION,
            effect: remains_import::AttackEffect {
                knock: spec.knock,
                ..Default::default()
            },
            magic: true,
            room: self.room,
            x: p.x,
            y,
            prev_x: p.x,
            prev_y: y,
            vx: dx / len * spec.speed,
            vy: dy / len * spec.speed,
            damage: spec.damage
                * self.combat.health.outgoing()
                * (1. + 0.15 * f64::from(powers.skill("magic"))),
            life: 30,
            max_life: 30,
        });
    }

    pub(crate) fn grabbable_body(&self, aim: Point) -> Option<usize> {
        let powers = &self.combat.powers;
        if powers.held.is_some() || powers.magic < 10. || !powers.queue.is_empty() {
            return None;
        }
        let p = self.world.sample(1.);
        let eye = self.world.eye_pos();
        let grid = &self.land[&self.room].grid;
        self.objects[&self.room]
            .bodies
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                !b.disabled
                    && !b.spec.fixed
                    && (p.x - b.pos.x).hypot(p.y - b.pos.y) < 420.
                    && (b.pos.x - aim.x).abs() <= b.spec.width * 0.5 + 10.
                    && (b.pos.y - b.spec.height * 0.5 - aim.y).abs() <= b.spec.height * 0.5 + 10.
                    && crate::route::line_clear(
                        grid,
                        eye,
                        Point {
                            x: b.pos.x,
                            y: b.pos.y - b.spec.height * 0.5,
                        },
                        None,
                    )
            })
            .map(|(i, _)| i)
            .next()
    }
    pub fn toggle_grab(&mut self) {
        let powers = &mut self.combat.powers;
        if powers.held.take().is_some() || powers.magic < 10. || !powers.queue.is_empty() {
            return;
        }
        let Some(aim) = self.combat.aim_world else {
            return;
        };
        let target = self.grabbable_body(aim);
        let grid = &self.land[&self.room].grid;
        let eye = self.world.eye_pos();
        let powers = &mut self.combat.powers;
        powers.held = target.map(|i| Held::Crate(self.room, i));
        powers.hold_ticks = 0;
        if powers.held.is_none() {
            if matches!(&grid.1.template.xml, remains_import::Value::Xml(node) if node.options.contains_key("levitoff"))
            {
                return;
            }
            let limit = [0.6, 1.6, 3., 6., 12., 25.][powers.mastery("tele").min(5) as usize];
            powers.held = self
                .combat
                .enemies
                .iter()
                .position(|e| {
                    let dx = e.x - eye.x;
                    let dy = e.y - e.spec.height * 0.5 - eye.y;
                    let distance = dx.hypot(dy);
                    e.room == self.room
                        && e.spec.faction != crate::combat::PLAYER_FACTION
                        && e.movable()
                        && !e.spec.no_levitation
                        && e.spec.mass > 0.
                        && e.spec.mass <= limit
                        && distance <= 600.
                        && (aim.x - e.x).abs() <= e.spec.width * 0.5
                        && (e.y - e.spec.height..=e.y).contains(&aim.y)
                        && crate::route::line_clear(
                            grid,
                            eye,
                            Point {
                                x: e.x,
                                y: e.y - e.spec.height * 0.5,
                            },
                            None,
                        )
                })
                .map(|i| Held::Enemy(self.room, i));
        }
        if powers.held.is_some() {
            powers.thrown = None;
        }
    }

    pub fn throw_held(&mut self) {
        let powers = &mut self.combat.powers;
        let Some(target) = powers.held.take() else {
            return;
        };
        let p = self.world.sample(1.);
        let (room, i) = match target {
            Held::Crate(room, i) if room == self.room => (room, i),
            Held::Enemy(room, i) if room == self.room => {
                let Some(e) = self
                    .combat
                    .enemies
                    .get_mut(i)
                    .filter(|e| e.room == room && e.movable())
                else {
                    return;
                };
                let rank = powers.perk("telethrow").min(2) as usize;
                if rank == 0 {
                    return;
                }
                // UnitPlayer.throwTeleObj launches away from the caster, even if the
                // cursor has already moved past the target.
                let dx = e.x - p.x;
                let dy = e.y - e.spec.height * 0.5 - p.y + self.world.height() * 0.5 - 10.;
                let len = dx.hypot(dy).max(0.001);
                let cost = e.spec.mass * [300., 200., 150.][rank];
                let spend = cost.min(powers.magic);
                let speed = self.inventory.armor_movement.magic * [0., 25., 35.][rank] * spend
                    / cost.max(0.001);
                powers.magic = (powers.magic - spend * self.options.tele_cost()).max(0.);
                powers.mana = (powers.mana - spend * 0.05).max(0.);
                e.motion.push(Point {
                    x: dx / len * speed,
                    y: dy / len * speed,
                });
                e.motion.thrown = 45;
                return;
            }
            _ => return,
        };
        let b = &mut self.objects.get_mut(&room).unwrap().bodies[i];
        let dx = b.pos.x - p.x;
        let dy = b.pos.y - b.spec.height * 0.5 - p.y + self.world.height() * 0.5 - 10.;
        let rank = powers.perk("telethrow").min(2) as usize;
        if rank > 0 {
            let cost = b.spec.mass * [300., 200., 150.][rank];
            let spend = cost.min(powers.magic);
            let speed = self.inventory.armor_movement.magic * [0., 25., 35.][rank] * spend
                / cost.max(0.001);
            powers.magic = (powers.magic - spend * self.options.tele_cost()).max(0.);
            powers.mana = (powers.mana - spend * 0.05).max(0.);
            let len = dx.hypot(dy).max(0.001);
            b.speed.x += dx / len * speed;
            b.speed.y += dy / len * speed;
        }
        b.grounded = false;
        b.floating = false;
        powers.thrown = Some((room, i, 22));
    }

    pub(crate) fn shot_cost(&self) -> Option<f64> {
        let id = self.equipped_weapon_id()?;
        self.combat
            .powers
            .sats_price(&self.materials, self.materials.weapon(&id)?)
    }

    pub fn start_sats(&mut self) -> Result<()> {
        if self.combat.powers.targeting {
            self.combat.powers.targeting = false;
        } else if self.combat.powers.queue.is_empty()
            && self.combat.powers.held.is_none()
            && self
                .shot_cost()
                .is_some_and(|cost| self.combat.powers.ap >= cost)
        {
            self.combat.powers.targeting = self
                .logic
                .armory
                .borrow()
                .active()
                .is_some_and(|w| w.shots() > 0);
        }
        Ok(())
    }

    pub fn mark_target(&mut self) -> Result<()> {
        let Some(aim) = self.combat.aim_world else {
            return Ok(());
        };
        let Some(cost) = self.shot_cost() else {
            return Ok(());
        };
        let p = &self.combat.powers;
        if !p.targeting || cost > p.available_ap() {
            return Ok(());
        }
        let Some(weapon) = self.equipped_weapon_id() else {
            return Ok(());
        };
        let shots = self
            .materials
            .weapon(&weapon)
            .map_or(1, |st| st.sats_que.max(1) as u32);
        let count = p.queue.iter().map(|q| q.shots).sum::<u32>() + shots;
        if self
            .logic
            .armory
            .borrow()
            .active()
            .is_none_or(|w| count > w.shots())
        {
            return Ok(());
        }
        if let Some(i) = self.combat.enemies.iter().position(|e| {
            !e.dead
                && e.spec.faction != crate::combat::PLAYER_FACTION
                && e.room == self.room
                && (e.x - aim.x).abs() < e.spec.width * 0.75
                && (e.y - aim.y - e.spec.height * 0.5).abs() < e.spec.height * 0.75
        }) {
            self.combat.powers.queue.push_back(SatsTarget {
                enemy: i,
                weapon,
                shots,
                price: cost / f64::from(shots),
            });
        }
        Ok(())
    }

    pub fn execute_sats(&mut self) -> Result<()> {
        if self.combat.cooldown > 0 || self.combat.powers.targeting {
            return Ok(());
        }
        while let Some(mut target) = self.combat.powers.queue.pop_front() {
            let Some(e) = self.combat.enemies.get(target.enemy) else {
                continue;
            };
            if e.dead || e.room != self.room || e.spec.faction == crate::combat::PLAYER_FACTION {
                continue;
            }
            if self.equipped_weapon_id().as_ref() != Some(&target.weapon)
                || target.price > self.combat.powers.ap + 1e-9
            {
                self.combat.powers.queue.clear();
                break;
            }
            let old = self.combat.aim_world.replace(Point {
                x: e.x,
                y: e.y - e.spec.height * 0.5,
            });
            let fired = self.fire()?;
            self.combat.aim_world = old;
            if fired {
                let p = &mut self.combat.powers;
                p.ap = (p.ap - target.price).max(0.);
                target.shots -= 1;
                if target.shots > 0 {
                    p.queue.push_front(target);
                }
            }
            break;
        }
        Ok(())
    }

    pub fn reward(&mut self, amount: f64) -> Result<()> {
        let amount = amount.trunc();
        if !amount.is_finite() || amount <= 0. {
            return Ok(());
        }
        self.float_xp(amount);
        let powers = &mut self.combat.powers;
        let c = &self.logic.rt;
        let pers = c.get(self.logic.player.clone(), "pers")?;
        let level_up = self
            .materials
            .ui
            .as_ref()
            .and_then(|ui| ui.labels.get("txt.levelUp"))
            .map_or("Level", String::as_str);
        powers.xp += amount;
        let xp = powers.xp;
        c.set(pers.clone(), "xpCur", xp.into())?;
        let mut next = self.options.threshold(powers.level);
        while xp >= next && next > 0. {
            powers.level += 1;
            self.route
                .inform(format!("{level_up} — {}", powers.level));
            powers.points += powers.skill_gain;
            powers.perk_points += 1;
            c.set(pers.clone(), "perkPoint", powers.perk_points.into())?;
            c.set(pers.clone(), "level", powers.level.into())?;
            c.set(pers.clone(), "xpPrev", next.into())?;
            let value = self.options.threshold(powers.level);
            c.set(pers.clone(), "xpNext", value.into())?;
            if value <= next {
                break;
            }
            next = value;
        }
        // Armory training bonus, once for the last body of each patrol.
        if !self.combat.campaign && self.combat.enemies.iter().all(|e| e.loot_dropped) {
            powers.points += 1;
        }
        c.set(pers, "skillPoint", powers.points.into())?;
        if self.options.random {
            self.allocate_random()?;
        }
        self.rebuild_health()
    }

    pub fn checkpoint_heal(&mut self) -> Result<()> {
        let amount = {
            let c = &self.logic.rt;
            let pers = c.get(self.logic.player.clone(), "pers")?;
            c.num(c.get(pers, "manaCPres")?)
        };
        if amount == 0. || !amount.is_finite() {
            return Ok(());
        }
        let before = self.combat.powers.mana;
        if before < MAX_MANA && amount > 5. {
            self.float_mana(amount);
        }
        let mana = (before + amount).min(MAX_MANA);
        self.combat.powers.mana = mana;
        let c = &self.logic.rt;
        let pers = c.get(self.logic.player.clone(), "pers")?;
        c.set(pers.clone(), "manaHP", mana.into())?;
        let st = 4. - (mana / MAX_MANA * 4.).ceil();
        c.set(pers, "manaSt", st.into())?;
        Ok(())
    }

    pub(crate) fn ap_limit(&self) -> f64 {
        self.combat.powers.stats(&self.materials).max_ap + self.logic.gear.get().ap
    }

    pub fn step_powers(&mut self) -> Result<()> {
        let limit = self.ap_limit();
        let powers = &mut self.combat.powers;
        powers.delay = powers.delay.saturating_sub(1);
        if let Some(Held::Enemy(room, i)) = powers.held {
            let p = self.world.sample(1.);
            powers.hold_ticks = powers.hold_ticks.saturating_add(1);
            if let Some(e) = self.combat.enemies.get_mut(i)
                && e.room == room
                && room == self.room
                && e.movable()
                && (e.spec.hold_limit == 0
                    || f64::from(powers.hold_ticks)
                        <= f64::from(e.spec.hold_limit)
                            * [0.5, 1., 1.3, 1.6, 2., 2.5][powers.mastery("tele").min(5) as usize])
                && (p.x - e.x).hypot(p.y - e.y) <= 600.
                && let Some(aim) = self.combat.aim_world
                && powers.magic > 0.
            {
                let dx = aim.x - e.x;
                let dy = aim.y - e.y + e.spec.height * 0.5;
                let scale =
                    ((8. + 1.5 * f64::from(powers.mastery("tele"))) / dx.hypot(dy)).min(0.35);
                e.motion.velocity = Point {
                    x: dx * scale,
                    y: dy * scale,
                };
                e.motion.active = true;
                e.motion.thrown = 0;
                let rank = powers.mastery("tele").min(5) as usize;
                if e.spec.mass > [0.1, 0.2, 0.3, 0.5, 0.8, 1.2][rank] {
                    let drain =
                        self.options.tele_cost() * e.spec.mass.sqrt() * (2.2 - 0.1 * rank as f64);
                    powers.magic = (powers.magic - drain).max(0.);
                }
            } else {
                powers.held = None;
            }
        } else if let Some(Held::Crate(room, i)) = powers.held {
            let p = self.world.sample(1.);
            let b = &mut self.objects.get_mut(&room).unwrap().bodies[i];
            let drain = (b.spec.mass * 0.08).clamp(1., 10.) * self.options.tele_cost();
            if room != self.room
                || b.disabled
                || powers.magic < drain
                || (b.pos.x - p.x).hypot(b.pos.y - p.y) > 460.
            {
                powers.held = None;
            } else if let Some(aim) = self.combat.aim_world {
                let dx = aim.x - b.pos.x;
                let dy = aim.y - b.pos.y + b.spec.height * 0.5;
                let scale = (15. / dx.hypot(dy)).min(0.35);
                b.speed = Point {
                    x: dx * scale,
                    y: dy * scale,
                };
                b.grounded = false;
                b.floating = false;
                powers.magic -= drain;
            }
        } else if powers.delay == 0 && self.world.hover_cost() == 0. {
            powers.magic = (powers.magic + 5.).min(1000.);
            powers.mana = (powers.mana + 0.25).min(MAX_MANA);
        }
        if !powers.targeting && powers.queue.is_empty() {
            if powers.ap < limit {
                powers.ap = (powers.ap + 0.1).min(limit);
            }
        }
        let c = &self.logic.rt;
        let player = &self.logic.player;
        c.set(player.clone(), "mana", powers.magic.into())?;
        c.set(c.get(player.clone(), "pers")?, "manaHP", powers.mana.into())?;
        let sats = c.get(player.clone(), "sats")?;
        c.set(sats.clone(), "od", V::N(powers.ap))?;
        c.set(sats, "odv", V::N(powers.available_ap()))?;
        Ok(())
    }
}
