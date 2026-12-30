//! Pers organ pools and UnitPlayer hazards. All durations use the 30 Hz world clock.
use crate::session::GameSession;
use remains_logic::{Result, V};
pub const PARTS: [&str; 4] = ["headHP", "torsHP", "legsHP", "bloodHP"];
pub const NAMES: [&str; 4] = ["Голова", "Корпус", "Ноги", "Кровь"];
pub const FULL: f64 = 200.;
#[derive(Clone, Copy, PartialEq)]
pub struct Health {
    pub parts: [f64; 4],
    pub rad: f64,
    pub rate: f64,
    pub poison: f64,
    pub cut: f64,
    pub pending: f64,
    pub timer: u8,
}
impl Default for Health {
    fn default() -> Self {
        Self {
            parts: [FULL; 4],
            rad: 0.,
            rate: 0.,
            poison: 0.,
            cut: 0.,
            pending: 0.,
            timer: 0,
        }
    }
}
impl Health {
    pub fn stage(&self, i: usize) -> usize {
        (4usize.saturating_sub((self.parts[i] / FULL * 4.).ceil() as usize)).min(3)
    }
    pub fn outgoing(&self) -> f64 {
        [1., 1., 0.9, 0.8][self.stage(3)]
    }
    pub fn incoming(&self) -> f64 {
        [1., 1.1, 1.2, 1.3][self.stage(3)]
    }
    pub fn maximum(&self, base: f64) -> f64 {
        base * [1., 0.9, 0.8, 0.6][self.stage(1)]
    }
    pub fn limit(&self, base: f64) -> f64 {
        (self.maximum(base) - self.rad).max(0.)
    }
    fn wound(&mut self, damage: f64, kind: u8, roll: f64, blood: f64) {
        if kind != 13 {
            let part = if roll < 0.2 {
                0
            } else if roll < 0.6 || matches!(kind, 7 | 12) {
                1
            } else {
                2
            };
            self.parts[part] =
                (self.parts[part] - damage * if part == 0 { 2. } else { 1. }).max(1.);
        }
        if matches!(kind, 0 | 1 | 13 | 14) {
            self.parts[3] = (self.parts[3]
                - damage * blood * if matches!(kind, 0 | 14) { 1.5 } else { 3. })
            .max(1.);
        }
    }
}
impl GameSession {
    pub fn max_hp(&self) -> f64 {
        self.combat.health.maximum(self.world.stats().hp)
    }
    pub fn sync_health(&self) -> Result<()> {
        let h = &self.combat.health;
        let c = &self.logic.rt;
        let player = &self.logic.player;
        for (k, v) in [
            ("hp", self.combat.player_hp),
            ("maxhp", self.max_hp()),
            ("rad", h.rad),
            ("drad", h.rate),
            ("cut", h.cut),
            ("poison", h.poison),
            ("healhp", h.pending),
        ] {
            c.set(player.clone(), k, v.into())?;
        }
        let pers = c.get(player.clone(), "pers")?;
        for (key, n) in PARTS.into_iter().zip(h.parts) {
            c.set(pers.clone(), key, n.into())?;
        }
        c.set(pers.clone(), "inMaxHP", FULL.into())?;
        let mut movement = self.logic.movement.get();
        movement.set_leg_injury(h.stage(2));
        c.set(pers.clone(), "runSpeedMult", movement.run_mult.into())?;
        c.set(pers, "allSpeedMult", movement.speed_mult.into())?;
        self.logic.movement.set(movement);
        Ok(())
    }
    pub fn injure(&mut self, amount: f64, kind: u8) -> Result<f64> {
        let c = &self.logic.rt;
        let dealt = (amount * self.combat.health.incoming()).min(self.combat.player_hp);
        if dealt <= 0. {
            return Ok(0.);
        }
        let h = &mut self.combat.health;
        let old = *h;
        h.wound(dealt, kind, c.random(), c.random());
        self.combat.player_hp = (self.combat.player_hp - dealt).min(h.limit(self.world.stats().hp));
        self.combat.hurt_ticks = 9;
        if let Some(i) = (0..4).find(|&i| h.stage(i) > old.stage(i)) {
            self.route
                .inform(format!("{} — травма {}", NAMES[i], h.stage(i)));
        }
        self.sync_health()?;
        Ok(dealt)
    }
    pub fn step_health(&mut self) -> Result<()> {
        if self.combat.defeated() {
            return Ok(());
        }
        if self.world.drowning() {
            // D_INSIDE bypasses armor and does not roll a limb injury.
            self.combat.player_hp = (self.combat.player_hp - self.max_hp() / 500.).max(0.);
            self.sync_health()?;
            if self.combat.defeated() {
                return Ok(());
            }
        }
        let Some(room) = self.land.get(&self.room) else {
            return Ok(());
        };
        let option = |key: &str| match &room.grid.1.template.xml {
            remains_import::Value::Xml(node) => node
                .options
                .get(key)
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or_default()
                .max(0.),
            _ => 0.,
        };
        let wet = self.world.water() != remains_sim::Water::Dry;
        let mut rate = option("rad") + if wet { option("wrad") } else { 0. };
        let water_damage = if wet { option("wdam") } else { 0. };
        let pos = self.world.sample(1.);
        for (i, b) in self.objects[&self.room].bodies.iter().enumerate() {
            if b.spec.id == "radbarrel" && self.body_enabled(i) {
                rate += 3. * (1. - (pos.x - b.pos.x).hypot(pos.y - b.pos.y) / 250.).max(0.);
            }
        }
        let base = self.world.stats().hp;
        let h = &mut self.combat.health;
        let old = *h;
        if rate > 0. && h.rate == 0. {
            self.route.inform("Радиация".into());
        }
        h.rate = rate;
        h.rad = (h.rad + rate / 30.).min(h.maximum(base));
        let heal = h.pending.min(0.2);
        h.pending -= heal;
        self.combat.player_hp = (self.combat.player_hp + heal).min(h.limit(base));
        h.timer = h.timer.saturating_sub(1);
        if h.timer == 0 && (h.poison > 0. || h.cut > 0. || water_damage > 0.) {
            h.timer = 30;
            let (poison, cut) = (h.poison.sqrt(), h.cut.sqrt());
            h.poison = (h.poison - 0.2).max(0.);
            h.cut = (h.cut - 0.2).max(0.);
            self.injure(cut, 13)?;
            self.injure(poison, 12)?;
            self.injure(water_damage, 7)?;
        }
        if self.combat.health != old {
            self.sync_health()?;
        }
        Ok(())
    }
    pub fn apply_medicine(&mut self, xml: V) -> Result<bool> {
        let c = &self.logic.rt;
        let attr = |k: &str| -> Result<f64> {
            let v = c.num(c.get(xml.clone(), k)?);
            Ok(if v.is_finite() { v } else { 0. })
        };
        if attr("@us")? <= 0. || c.text(c.get(xml.clone(), "@tip")?) == "spell" {
            return Ok(false);
        }
        let base = self.world.stats().hp;
        let old = self.combat.health;
        let mut h = old;
        h.rad = (h.rad - attr("@hrad")?).max(0.);
        h.cut = (h.cut - attr("@hcut")?).max(0.);
        let detox = attr("@hpoison")?;
        h.poison = (h.poison - detox.max(0.)).max(0.);
        let [head, torso, legs, _] = h.parts;
        let worst = if legs < head && legs < torso {
            2
        } else if head < torso {
            0
        } else {
            1
        };
        h.parts[worst] += attr("@horgan")?;
        let all = attr("@horgans")?;
        for v in &mut h.parts[..3] {
            *v = (*v + all).min(FULL);
        }
        h.parts[3] = (h.parts[3] + attr("@hblood")?).min(FULL);
        let hp = (self.combat.player_hp + attr("@hhp")?).min(h.limit(base));
        let mana = (self.combat.powers.mana + attr("@hmana")?).min(crate::powers::MAX_MANA);
        if hp + h.pending < h.limit(base) {
            h.pending += attr("@hhplong")?;
        }
        // AllData effects use seconds, Effect converts them to game ticks.
        match c.text(c.get(xml.clone(), "@effect")?).as_str() {
            "potion_fly" => self.combat.powers.flight_ticks = 120 * 30,
            "potion_swim" => self.combat.powers.swim_ticks = 300 * 30,
            _ if hp == self.combat.player_hp && mana == self.combat.powers.mana && h == old => {
                return Ok(false);
            }
            _ => {}
        }
        h.rad = (h.rad + attr("@rad")?).max(0.);
        h.poison -= detox.min(0.);
        self.combat.player_hp = hp.min(h.limit(base));
        self.combat.health = h;
        self.combat.powers.mana = mana;
        self.sync_health()?;
        Ok(true)
    }
}
