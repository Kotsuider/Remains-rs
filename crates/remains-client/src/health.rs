//! Pers organ pools and UnitPlayer hazards. All durations use the 30 Hz world clock.
use crate::session::GameSession;
use remains_logic::{Result, V};
// AllData mint and pmint share one addiction pool and replace each other.
#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stimulants {
    pub coffee: u16,
    pub ticks: u16,
    pub bonus: u8,
    pub addiction: u16,
    pub aftermath: u16,
}

impl Stimulants {
    fn dependence(self) -> i32 {
        [100, 250, 500].partition_point(|&limit| self.addiction >= limit) as i32
    }

    pub fn tick(&mut self) {
        self.coffee = self.coffee.saturating_sub(1);
        if self.ticks > 0 {
            self.ticks -= 1;
            if self.ticks == 0 {
                self.bonus = 0;
                if self.dependence() == 0 {
                    self.aftermath = 3000;
                }
            }
        } else {
            self.aftermath = self.aftermath.saturating_sub(1);
        }
    }

    fn withdrawal(self) -> i32 {
        if self.ticks > 0 {
            0
        } else {
            self.dependence().max(i32::from(self.aftermath > 0))
        }
    }

    pub fn skill(self) -> i32 {
        i32::from(self.coffee > 0) + i32::from(self.bonus) - self.withdrawal()
    }

    pub fn mastery(self) -> i32 {
        i32::from(self.ticks > 0)
    }

    pub fn hud(self) -> impl Iterator<Item = (&'static str, String)> {
        let mint = if self.bonus >= 4 { "pmint" } else { "mint" };
        [
            ("coffee", self.coffee),
            (mint, self.ticks),
            ("post_mint", self.aftermath),
        ]
        .into_iter()
        .filter(|(_, t)| *t > 0)
        .map(|(id, t)| (id, t.div_ceil(30).to_string()))
        .chain(
            (self.ticks == 0 && self.dependence() > 0)
                .then(|| ("post_mint", format!("−{}", self.dependence()))),
        )
    }
}

pub const PARTS: [&str; 4] = ["headHP", "torsHP", "legsHP", "bloodHP"];
pub const PART_LABELS: [&str; 4] = ["head", "tors", "legs", "blood"];
const FULL: f64 = 200.;
#[derive(Clone, Copy, PartialEq)]
pub struct Health {
    pub organ_max: f64,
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
            organ_max: FULL,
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
    pub fn resize(&mut self, level: u32) {
        let next = FULL + 40. * f64::from(level.saturating_sub(1));
        if next != self.organ_max {
            for part in &mut self.parts {
                *part = *part / self.organ_max * next;
            }
            self.organ_max = next;
        }
    }
    fn rescale_hp(&mut self, hp: f64, previous: f64, base: f64) -> f64 {
        let next = self.maximum(base);
        if previous == next {
            return hp.min(self.limit(base));
        }
        self.rad = self.rad.min((next - 1.).max(0.));
        (hp / previous * next).min(self.limit(base))
    }
    pub fn stage(&self, i: usize) -> usize {
        (4usize.saturating_sub((self.parts[i] / self.organ_max * 4.).ceil() as usize)).min(3)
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
    pub(crate) fn wound(
        &mut self,
        damage: f64,
        kind: u8,
        roll: f64,
        blood: f64,
        organ_damage: f64,
    ) {
        if !matches!(kind, 13 | 100) {
            let damage = damage * organ_damage * if kind == 16 { 0.1 } else { 1. };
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
    pub(crate) fn rebuild_health(&mut self) -> Result<()> {
        let previous = self.max_hp();
        let p = &self.combat.powers;
        let base = self.options.hp(p.level) + p.stats(&self.materials).hp_bonus;
        self.world.set_base_hp(base);
        let h = &mut self.combat.health;
        h.resize(p.level);
        self.combat.player_hp = h.rescale_hp(self.combat.player_hp, previous, base);
        self.sync_health()
    }
    pub fn max_hp(&self) -> f64 {
        self.combat.health.maximum(self.world.stats().hp)
    }
    pub fn sync_health(&self) -> Result<()> {
        let h = &self.combat.health;
        let c = &self.logic.rt;
        let player = &self.logic.player;
        let stats = self.combat.powers.stats(&self.materials);
        for (k, v) in [
            (
                "radX",
                stats.radiation * self.inventory.armor_movement.radiation,
            ),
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
        c.set(pers.clone(), "inMaxHP", h.organ_max.into())?;
        c.set(pers.clone(), "healMult", stats.healing.into())?;
        c.set(pers.clone(), "metaMult", stats.metabolism.into())?;
        for (i, key) in ["headSt", "torsSt", "legsSt", "bloodSt"]
            .into_iter()
            .enumerate()
        {
            c.set(pers.clone(), key, (h.stage(i) as u32).into())?;
        }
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
        let organ_damage = self.combat.powers.stats(&self.materials).organ_damage;
        h.wound(
            dealt
                * match self.options.difficulty {
                    0 => 0.2,
                    1 => 0.5,
                    _ => 1.,
                },
            kind,
            c.random(),
            c.random(),
            organ_damage,
        );
        let base = self.world.stats().hp;
        self.combat.player_hp =
            h.rescale_hp(self.combat.player_hp - dealt, old.maximum(base), base);
        self.combat.hurt_ticks = 9;
        if let Some(i) = (0..4).find(|&i| h.stage(i) > old.stage(i)) {
            let stage = h.stage(i);
            let name = self.label(&format!("pip.{}", PART_LABELS[i]), PART_LABELS[i]);
            let injury = self.label("client.injury", "Injury");
            self.route.inform(format!("{name} — {injury} {stage}"));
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
        self.step_exposure(rate, water_damage)
    }

    pub(crate) fn step_exposure(&mut self, rate: f64, water_damage: f64) -> Result<()> {
        let base = self.world.stats().hp;
        if rate > 0. && self.combat.health.rate == 0. {
            self.route.inform(self.label("pip.rad", "Radiation").into());
        }
        let h = &mut self.combat.health;
        let old = *h;
        h.rate = rate;
        let mut heal = 0.;
        if rate > 0. || h.pending > 0. {
            let stats = self.combat.powers.stats(&self.materials);
            let exposure = (stats.radiation * self.inventory.armor_movement.radiation).max(0.);
            h.rad = (h.rad + rate / 30. * exposure).min(h.maximum(base));
            heal = h.pending.min(stats.healing * stats.metabolism / 5.);
        }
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
    pub fn apply_medicine(&mut self, xml: V, target: Option<usize>) -> Result<bool> {
        let c = &self.logic.rt;
        let attr = |k: &str| -> Result<f64> {
            let v = c.num(c.get(xml.clone(), k)?);
            Ok(if v.is_finite() { v } else { 0. })
        };
        if attr("@us")? <= 0.
            || attr("@minmed")? > f64::from(self.combat.powers.mastery("medic"))
            || c.text(c.get(xml.clone(), "@tip")?) == "spell"
        {
            return Ok(false);
        }
        let base = self.world.stats().hp;
        let old = self.combat.health;
        let mut h = old;
        let mult = self.combat.powers.stats(&self.materials).healing;
        let hp = (self.combat.player_hp + attr("@hhp")? * mult).min(h.limit(base));
        h.pending += attr("@hhplong")? * mult;
        h.rad = (h.rad - attr("@hrad")? * mult).max(0.);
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
        h.parts[target.unwrap_or(worst)] += attr("@horgan")?;
        let all = attr("@horgans")?;
        for v in &mut h.parts[..3] {
            *v = (*v + all).min(h.organ_max);
        }
        h.parts[3] = (h.parts[3] + attr("@hblood")?).min(h.organ_max);
        let hp = h.rescale_hp(hp, old.maximum(base), base);
        let mana = (self.combat.powers.mana + attr("@hmana")?).min(crate::powers::MAX_MANA);
        // AllData effects use seconds, Effect converts them to game ticks.
        let effect = c.text(c.get(xml.clone(), "@effect")?);
        let powers = &mut self.combat.powers;
        match effect.as_str() {
            "coffee" => powers.stimulants.coffee = 120 * 30,
            "mint" | "pmint" => {
                let enhanced = powers.perk("fightstim") > 0;
                let low = attr("@admin")?;
                let dose = (low + c.random() * (attr("@admax")? - low)).round();
                let difficulty = [1., 1., 1.3, 2., 2.5][self.options.difficulty.min(4) as usize];
                let gain = dose * difficulty * if enhanced { 0.5 } else { 1. };
                let ticks = if powers.perk("longtime") > 0 {
                    6000
                } else {
                    3000
                };
                let st = &mut powers.stimulants;
                st.addiction = (st.addiction + gain as u16).min(750);
                st.bonus = if effect == "mint" { 2 } else { 4 } + u8::from(enhanced);
                st.ticks = ticks;
                st.aftermath = 0;
            }
            _ if c.text(c.get(xml.clone(), "@heal")?) == "detoxin" => {
                let mut budget = attr("@detox")? as u16;
                let mut addiction = powers.stimulants.addiction;
                for _ in 0..5 {
                    if budget == 0 || addiction == 0 {
                        break;
                    }
                    let reduction = ((c.random() * 50. + 25.).round() as u16).min(addiction);
                    budget = budget.saturating_sub(reduction);
                    addiction -= reduction;
                }
                powers.stimulants = Stimulants {
                    addiction,
                    ..Default::default()
                };
            }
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
