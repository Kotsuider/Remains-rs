use crate::{
    combat::{Bullet, ENEMY_H, ENEMY_W},
    session::GameSession,
};
use remains_import::Coord;
use remains_logic::{Result, V};
use remains_sim::Point;
use std::collections::VecDeque;

#[derive(Default)]
pub struct Powers {
    pub targeting: bool,
    pub queue: VecDeque<usize>,
    pub held: Option<(Coord, usize)>,
    pub thrown: Option<(Coord, usize, u8)>,
    pub magic: f64,
    pub mana: f64,
    pub ap: f64,
    pub level: u32,
    pub points: u32,
    pub ranks: [u32; 3],
    pub wave: u32,
    delay: u16,
}

impl Powers {
    pub fn new() -> Self {
        Self {
            magic: 1000.,
            mana: 400.,
            ap: 80.,
            level: 1,
            wave: 1,
            ..Default::default()
        }
    }

    pub fn status(&self) -> String {
        if self.targeting {
            return format!("SATS   AP {:.0}   x{}   V / RMB", self.ap, self.queue.len());
        }
        if self.held.is_some() {
            return "T   DROP     LMB   THROW".into();
        }
        if self.points > 0 {
            return format!(
                "LV {}  +{}    1 GUN   2 MAGIC   3 AP",
                self.level, self.points
            );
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
        if powers.magic < spec.magic || powers.mana < spec.mana {
            return;
        }
        let p = self.world.sample(1.);
        let y = p.y - self.world.height() * 0.66;
        let (dx, dy) = (aim.x - p.x, aim.y - y);
        let len = dx.hypot(dy);
        if len < 1. {
            return;
        }
        powers.magic -= spec.magic;
        powers.mana -= spec.mana;
        powers.delay = spec.rapid.max(1);
        self.combat.bullets.push(Bullet {
            hostile: false,
            magic: true,
            room: self.room,
            x: p.x,
            y,
            prev_x: p.x,
            prev_y: y,
            vx: dx / len * spec.speed,
            vy: dy / len * spec.speed,
            damage: spec.damage * (1. + 0.15 * f64::from(powers.ranks[1])),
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
        powers.held = self.objects[&self.room]
            .bodies
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                !b.spec.fixed
                    && (p.x - b.pos.x).hypot(p.y - b.pos.y) < 420.
                    && (b.pos.x - aim.x).abs() <= b.spec.width * 0.5 + 10.
                    && (b.pos.y - b.spec.height * 0.5 - aim.y).abs() <= b.spec.height * 0.5 + 10.
            })
            .map(|(i, _)| (self.room, i))
            .next();
        if powers.held.is_some() {
            powers.thrown = None;
        }
    }

    pub fn throw_box(&mut self) {
        let powers = &mut self.combat.powers;
        let Some((room, i)) = powers.held.take() else {
            return;
        };
        let Some(aim) = self.combat.aim_world else {
            return;
        };
        if room != self.room {
            return;
        }
        let b = &mut self.objects.get_mut(&room).unwrap().bodies[i];
        let p = self.world.sample(1.);
        let (dx, dy) = (aim.x - p.x, aim.y - (p.y - self.world.height() * 0.5));
        let len = dx.hypot(dy).max(1.);
        let cost = (b.spec.mass * 2.).clamp(20., 250.);
        let speed = 32. * (powers.magic / cost).min(1.);
        powers.magic = (powers.magic - cost).max(0.);
        b.speed = Point {
            x: dx / len * speed,
            y: dy / len * speed - 3.,
        };
        b.grounded = false;
        b.floating = false;
        powers.thrown = Some((room, i, 22));
    }

    pub(crate) fn shot_cost(&self) -> Option<f64> {
        let id = self.equipped_weapon_id()?;
        Some(self.materials.magazines.get(&id)?.ap.max(1.))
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
            let c = &self.logic.rt;
            let gun = c.get(self.logic.player.clone(), "currentWeapon")?;
            self.combat.powers.targeting = c.num(c.get(gun, "hold")?) >= 1.;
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
        let c = &self.logic.rt;
        let gun = c.get(self.logic.player.clone(), "currentWeapon")?;
        let count = self.combat.powers.queue.len() + 1;
        if count as f64 > c.num(c.get(gun, "hold")?) || cost * count as f64 > self.combat.powers.ap
        {
            return Ok(());
        }
        if let Some(i) = self.combat.enemies.iter().position(|e| {
            !e.dead
                && e.room == self.room
                && (e.x - aim.x).abs() < ENEMY_W * 0.75
                && (e.y - aim.y - ENEMY_H * 0.5).abs() < ENEMY_H * 0.75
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
            if e.dead || e.room != self.room {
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
                y: e.y - ENEMY_H * 0.5,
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

    pub fn train(&mut self, index: usize) -> Result<()> {
        let powers = &mut self.combat.powers;
        if powers.points > 0 {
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

    pub fn reward(&mut self) -> Result<()> {
        let powers = &mut self.combat.powers;
        let c = &self.logic.rt;
        let pers = c.get(self.logic.player.clone(), "pers")?;
        let xp = c.num(c.get(pers.clone(), "xpCur")?) + 100.;
        c.set(pers.clone(), "xpCur", xp.into())?;
        let next = c.num(c.get(pers.clone(), "xpNext")?);
        if xp >= next && next > 0. {
            powers.level += 1;
            powers.points += 3;
            c.set(pers.clone(), "level", powers.level.into())?;
            c.set(pers.clone(), "xpPrev", next.into())?;
            let threshold = c.call(pers.clone(), "xpProgress", vec![powers.level.into()])?;
            c.set(pers.clone(), "xpNext", threshold)?;
        }
        // Armory training bonus, once for the last body of each patrol.
        if self.combat.enemies.iter().all(|e| e.loot_dropped) {
            powers.points += 1;
        }
        c.set(pers, "skillPoint", powers.points.into())?;
        Ok(())
    }

    pub fn step_powers(&mut self) -> Result<()> {
        let powers = &mut self.combat.powers;
        powers.delay = powers.delay.saturating_sub(1);
        if let Some((room, i)) = powers.held {
            let p = self.world.sample(1.);
            let b = &mut self.objects.get_mut(&room).unwrap().bodies[i];
            let drain = (b.spec.mass * 0.08).clamp(1., 10.);
            if room != self.room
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
                    y: dy * scale - 1.,
                };
                b.grounded = false;
                b.floating = false;
                powers.magic -= drain;
            }
        } else if powers.delay == 0 {
            powers.magic = (powers.magic + 5.).min(1000.);
            powers.mana = (powers.mana + 0.25).min(400.);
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
