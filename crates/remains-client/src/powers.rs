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

#[derive(Default)]
pub struct Powers {
    pub targeting: bool,
    pub queue: VecDeque<usize>,
    pub held: Option<Held>,
    hold_ticks: u16,
    pub telethrow: u32,
    pub tele: u32,
    pub thrown: Option<(Coord, usize, u8)>,
    pub magic: f64,
    pub mana: f64,
    pub ap: f64,
    pub level: u32,
    pub points: u32,
    pub perk_points: u32,
    pub warlock: u32,
    pub pistol: bool,
    pub levitation: bool,
    pub selflevit: u8,
    pub flight_ticks: u16,
    pub swim_ticks: u16,
    pub skill_gain: u32,
    pub ranks: [u32; 3],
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

    pub fn status(&self) -> String {
        if self.targeting {
            return format!("SATS   AP {:.0}   x{}   V / RMB", self.ap, self.queue.len());
        }
        if self.held.is_some() && self.telethrow == 0 {
            return "ПКМ   Отпустить    Для броска нужен перк «Бросок»".into();
        }
        if self.held.is_some() {
            return "T   DROP     LMB   THROW".into();
        }
        if self.points > 0 {
            return format!("Ур. {}  +{}    Tab → Статус", self.level, self.points);
        }
        String::new()
    }
}

impl GameSession {
    pub fn cast(&mut self) {
        let Some(aim) = self.combat.aim_world else {
            return;
        };
        let powers = &mut self.combat.powers;
        if powers.delay > 0 || powers.held.is_some() || !powers.queue.is_empty() || powers.targeting
        {
            return;
        }
        let id = if powers.ranks[1] > 0 {
            "mbul"
        } else {
            "telebul"
        };
        let Some(spec) = self.materials.spells.get(id) else {
            return;
        };
        let mult = [1., 1., 1.5, 2.][self.combat.health.stage(0)]
            * [1., 0.8, 0.65, 0.5][powers.warlock.min(3) as usize];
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
                * (1. + 0.15 * f64::from(powers.ranks[1])),
            life: 30,
            max_life: 30,
        });
    }

    pub fn toggle_grab(&mut self) {
        let powers = &mut self.combat.powers;
        if powers.held.take().is_some() || powers.magic < 10. || !powers.queue.is_empty() {
            return;
        }
        let Some(aim) = self.combat.aim_world else {
            return;
        };
        let p = self.world.sample(1.);
        let eye = self.world.eye_pos();
        let grid = &self.land[&self.room].grid;
        powers.held = self.objects[&self.room]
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
            .map(|(i, _)| Held::Crate(self.room, i))
            .next();
        powers.hold_ticks = 0;
        if powers.held.is_none() {
            if matches!(&grid.1.template.xml, remains_import::Value::Xml(node) if node.options.contains_key("levitoff"))
            {
                return;
            }
            let limit = [0.6, 1.6, 3., 6., 12., 25.][powers.tele.min(5) as usize];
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
                let rank = powers.telethrow.min(2) as usize;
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
                powers.magic -= spend;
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
        let rank = powers.telethrow.min(2) as usize;
        if rank > 0 {
            let cost = b.spec.mass * [300., 200., 150.][rank];
            let spend = cost.min(powers.magic);
            let speed = self.inventory.armor_movement.magic * [0., 25., 35.][rank] * spend
                / cost.max(0.001);
            powers.magic -= spend;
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
        let mult = if self.combat.powers.pistol && self.materials.pistols.contains(&id) {
            0.75
        } else {
            1.
        };
        Some((self.materials.magazines.get(&id)?.ap * mult).max(1.))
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
        let count = self.combat.powers.queue.len() + 1;
        if self
            .logic
            .armory
            .borrow()
            .active()
            .is_none_or(|w| count > w.shots() as usize)
            || cost * count as f64 > self.combat.powers.ap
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
            self.combat.powers.queue.push_back(i);
        }
        Ok(())
    }

    pub fn execute_sats(&mut self) -> Result<()> {
        if self.combat.cooldown > 0 {
            return Ok(());
        }
        while let Some(i) = self.combat.powers.queue.pop_front() {
            let e = &self.combat.enemies[i];
            if e.dead || e.room != self.room || e.spec.faction == crate::combat::PLAYER_FACTION {
                continue;
            }
            let Some(cost) = self.shot_cost() else {
                break;
            };
            if cost > self.combat.powers.ap {
                break;
            }
            let old = self.combat.aim_world.replace(Point {
                x: e.x,
                y: e.y - e.spec.height * 0.5,
            });
            let fired = self.fire()?;
            self.combat.aim_world = old;
            if fired {
                self.combat.powers.ap -= cost;
            }
            break;
        }
        Ok(())
    }

    pub fn learn_perk(&mut self, id: &str) -> Result<()> {
        let p = &mut self.combat.powers;
        if p.perk_points == 0 {
            return Ok(());
        }
        match id {
            "selflevit" if p.selflevit < 2 && p.tele >= 2 + 3 * u32::from(p.selflevit) => {
                p.selflevit += 1
            }
            "telethrow" if p.telethrow < 2 && p.tele >= 2 + 2 * p.telethrow => p.telethrow += 1,
            "levitation" if !p.levitation && p.level >= 1 => p.levitation = true,
            "pistol" if !p.pistol && p.ranks[0] >= 1 => p.pistol = true,
            "warlock" if p.warlock < 3 && p.ranks[1] >= 1 + 2 * p.warlock => p.warlock += 1,
            _ => return Ok(()),
        }
        p.perk_points -= 1;
        let c = &self.logic.rt;
        c.set(
            c.get(self.logic.player.clone(), "pers")?,
            "perkPoint",
            p.perk_points.into(),
        )?;
        Ok(())
    }
    pub fn train(&mut self, index: usize) -> Result<()> {
        let powers = &mut self.combat.powers;
        if index == 3 && powers.points > 0 && powers.tele < 5 {
            let c = &self.logic.rt;
            let pers = c.get(self.logic.player.clone(), "pers")?;
            c.set(
                c.get(pers.clone(), "skills")?,
                "tele",
                (powers.tele + 1).into(),
            )?;
            powers.tele += 1;
            powers.points -= 1;
            c.set(pers, "skillPoint", powers.points.into())?;
            return Ok(());
        }
        if powers.points > 0 && index < powers.ranks.len() && powers.ranks[index] < MAX_SKILL {
            if let Some(key) = AIR_SKILLS.get(index) {
                if powers.ranks[index] >= MAX_SKILL {
                    return Ok(());
                }
                let c = &self.logic.rt;
                let pers = c.get(self.logic.player.clone(), "pers")?;
                c.set(
                    c.get(pers, "skills")?,
                    key,
                    (powers.ranks[index] + 1).into(),
                )?;
            }
            powers.points -= 1;
            powers.ranks[index] += 1;
            if index == 2 {
                powers.ap += 16.;
            }
            let c = &self.logic.rt;
            c.set(
                c.get(self.logic.player.clone(), "pers")?,
                "skillPoint",
                powers.points.into(),
            )?;
        }
        Ok(())
    }

    pub fn reward(&mut self, amount: f64) -> Result<()> {
        let powers = &mut self.combat.powers;
        let c = &self.logic.rt;
        let pers = c.get(self.logic.player.clone(), "pers")?;
        let xp = c.num(c.get(pers.clone(), "xpCur")?) + amount;
        c.set(pers.clone(), "xpCur", xp.into())?;
        let mut next = c.num(c.get(pers.clone(), "xpNext")?);
        while xp >= next && next > 0. {
            powers.level += 1;
            self.route
                .inform(format!("Новый уровень — {}", powers.level));
            powers.points += powers.skill_gain;
            powers.perk_points += 1;
            c.set(pers.clone(), "perkPoint", powers.perk_points.into())?;
            c.set(pers.clone(), "level", powers.level.into())?;
            c.set(pers.clone(), "xpPrev", next.into())?;
            let threshold = c.call(pers.clone(), "xpProgress", vec![powers.level.into()])?;
            let value = c.num(threshold.clone());
            c.set(pers.clone(), "xpNext", threshold)?;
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
        Ok(())
    }

    pub fn step_powers(&mut self) -> Result<()> {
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
                            * [0.5, 1., 1.3, 1.6, 2., 2.5][powers.tele.min(5) as usize])
                && (p.x - e.x).hypot(p.y - e.y) <= 600.
                && let Some(aim) = self.combat.aim_world
                && powers.magic > 0.
            {
                let dx = aim.x - e.x;
                let dy = aim.y - e.y + e.spec.height * 0.5;
                let scale = ((8. + 1.5 * f64::from(powers.tele)) / dx.hypot(dy)).min(0.35);
                e.motion.velocity = Point {
                    x: dx * scale,
                    y: dy * scale,
                };
                e.motion.active = true;
                e.motion.thrown = 0;
                let rank = powers.tele.min(5) as usize;
                if e.spec.mass > [0.1, 0.2, 0.3, 0.5, 0.8, 1.2][rank] {
                    let drain = e.spec.mass.sqrt() * (2.2 - 0.1 * rank as f64);
                    powers.magic = (powers.magic - drain).max(0.);
                }
            } else {
                powers.held = None;
            }
        } else if let Some(Held::Crate(room, i)) = powers.held {
            let p = self.world.sample(1.);
            let b = &mut self.objects.get_mut(&room).unwrap().bodies[i];
            let drain = (b.spec.mass * 0.08).clamp(1., 10.);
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
        if powers.queue.is_empty() && self.combat.cooldown == 0 {
            powers.ap = (powers.ap + 0.5).min(80. + 16. * f64::from(powers.ranks[2]));
        }
        let c = &self.logic.rt;
        let player = &self.logic.player;
        c.set(player.clone(), "mana", powers.magic.into())?;
        c.set(c.get(player.clone(), "pers")?, "manaHP", powers.mana.into())?;
        let sats = c.get(player.clone(), "sats")?;
        for field in ["od", "odv"] {
            c.set(sats.clone(), field, V::N(powers.ap))?;
        }
        Ok(())
    }
}
