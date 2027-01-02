use crate::{powers::Powers, session::GameSession};
use remains_import::{Perk, Requirement, Skill};
use remains_logic::Result;

const POST: [u32; 10] = [5, 11, 18, 26, 35, 45, 56, 68, 82, 100];

impl Powers {
    pub fn skill(&self, id: &str) -> u32 {
        self.skills.get(id).copied().unwrap_or(0)
    }
    pub fn perk(&self, id: &str) -> u32 {
        self.perks.get(id).copied().unwrap_or(0)
    }
    pub fn mastery(&self, id: &str) -> u32 {
        let steps: &[u32] = match id {
            "attack" | "defense" | "knowl" => &POST,
            _ => &[2, 5, 9, 14, 20],
        };
        steps.partition_point(|&n| n <= self.skill(id)) as u32
    }
    pub fn can_train(&self, sk: &Skill) -> bool {
        self.points > 0 && (!sk.post || self.level >= 20) && self.skill(&sk.id) < sk.cap()
    }
    pub fn requirement(&self, r: &Requirement, rank: u32) -> (u32, u32) {
        let value = match r.id.as_str() {
            "level" => self.level,
            "guns" => self.mastery("smallguns").max(self.mastery("energy")),
            id => self.mastery(id),
        };
        (value, r.level + rank * r.step)
    }
    pub fn eligible(&self, def: &Perk) -> bool {
        let rank = self.perk(&def.id);
        def.selectable
            && rank < def.cap
            && def.requirements.iter().all(|r| {
                let (have, need) = self.requirement(r, rank);
                have >= need
            })
    }
    pub fn legacy_ranks(&self) -> [u32; 3] {
        [
            self.skill("smallguns"),
            self.skill("magic"),
            self.legacy_sats,
        ]
    }
}

impl GameSession {
    pub fn learn_perk(&mut self, id: &str) -> Result<()> {
        let p = &self.combat.powers;
        if p.perk_points == 0
            || !self
                .materials
                .perks
                .iter()
                .any(|d| d.id == id && p.eligible(d))
        {
            return Ok(());
        }
        self.add_perk(id, true)
    }
    pub(crate) fn add_perk(&mut self, id: &str, spend: bool) -> Result<()> {
        let p = &mut self.combat.powers;
        let rank = p.perk(id);
        if (spend && p.perk_points == 0)
            || !self
                .materials
                .perks
                .iter()
                .any(|d| d.id == id && rank < d.cap)
        {
            return Ok(());
        }
        let left = p.perk_points - u32::from(spend);
        let c = &self.logic.rt;
        let pers = c.get(self.logic.player.clone(), "pers")?;
        c.set(c.get(pers.clone(), "perks")?, id, (rank + 1).into())?;
        c.set(pers, "perkPoint", left.into())?;
        p.perks.insert(id.into(), rank + 1);
        p.perk_points = left;
        self.logic.set_capacity(p.stats(&self.materials).capacity)?;
        self.rebuild_health()
    }
    pub fn train(&mut self, id: &str) -> Result<()> {
        let p = &mut self.combat.powers;
        if !self
            .materials
            .skills
            .iter()
            .any(|sk| sk.id == id && p.can_train(sk))
        {
            return Ok(());
        };
        let n = p.skill(id) + 1;
        let extra = if id == "knowl" {
            p.extra.max(POST.partition_point(|&v| v <= n) as u32)
        } else {
            p.extra
        };
        let perks = p.perk_points + (extra - p.extra);
        let c = &self.logic.rt;
        let pers = c.get(self.logic.player.clone(), "pers")?;
        c.set(c.get(pers.clone(), "skills")?, id, n.into())?;
        c.set(pers.clone(), "skillPoint", (p.points - 1).into())?;
        c.set(pers.clone(), "perkPointExtra", extra.into())?;
        c.set(pers, "perkPoint", perks.into())?;
        p.skills.insert(id.into(), n);
        p.extra = extra;
        p.perk_points = perks;
        p.points -= 1;
        self.logic.set_capacity(p.stats(&self.materials).capacity)?;
        self.rebuild_health()
    }
    pub(crate) fn allocate_random(&mut self) -> Result<()> {
        while self.combat.powers.points > 0 {
            let mut ids: Vec<_> = self
                .materials
                .skills
                .iter()
                .filter(|d| self.combat.powers.can_train(d))
                .collect();
            if ids.iter().any(|d| !d.post) && self.logic.rt.random() >= 0.2 {
                ids.retain(|d| !d.post);
            }
            if ids.is_empty() {
                break;
            }
            let id = ids[(self.logic.rt.random() * ids.len() as f64) as usize]
                .id
                .clone();
            let count = if self.logic.rt.random() < 0.15 {
                3
            } else if self.logic.rt.random() < 0.5 {
                2
            } else {
                1
            };
            for _ in 0..count {
                self.train(&id)?;
            }
        }
        while self.combat.powers.perk_points > 0 {
            let ids: Vec<_> = self
                .materials
                .perks
                .iter()
                .filter(|d| self.combat.powers.eligible(d))
                .collect();
            if ids.is_empty() {
                break;
            }
            let id = ids[(self.logic.rt.random() * ids.len() as f64) as usize]
                .id
                .clone();
            self.learn_perk(&id)?;
        }
        Ok(())
    }
}

pub(crate) struct CharacterStats {
    pub capacity: [f64; 5],
    pub hp_bonus: f64,
    pub healing: f64,
    pub metabolism: f64,
    pub radiation: f64,
    pub organ_damage: f64,
    pub max_ap: f64,
    pub sats: f64,
    pub pistol: f64,
    pub damage: f64,
    pub weapon: [f64; 8],
}

impl Powers {
    // Rebuild from ranks in AllData order. No derived bonuses go into the slot.
    pub(crate) fn stats(&self, data: &remains_import::Materials) -> CharacterStats {
        use remains_import::StatField;
        let mut stats = CharacterStats {
            capacity: crate::inventory::BASE_CAPACITY,
            hp_bonus: 0.,
            healing: 0.4,
            metabolism: 1.,
            radiation: 1.,
            organ_damage: 1.,
            max_ap: 75.,
            sats: 1.,
            pistol: 1.,
            damage: 1.,
            weapon: [1.; 8],
        };
        for rule in &data.progression {
            let rank = if rule.perk {
                self.perk(&rule.id)
            } else if rule.raw {
                self.skill(&rule.id)
            } else {
                self.mastery(&rule.id)
            };
            let target = match rule.field {
                StatField::Capacity(i) => &mut stats.capacity[i],
                StatField::HpBonus => &mut stats.hp_bonus,
                StatField::Healing => &mut stats.healing,
                StatField::Metabolism => &mut stats.metabolism,
                StatField::Radiation => &mut stats.radiation,
                StatField::OrganDamage => &mut stats.organ_damage,
                StatField::MaxAp => &mut stats.max_ap,
                StatField::Sats => &mut stats.sats,
                StatField::Pistol => &mut stats.pistol,
                StatField::Damage => &mut stats.damage,
                StatField::Weapon(i) => {
                    let Some(v) = stats.weapon.get_mut(i) else {
                        continue;
                    };
                    v
                }
            };
            rule.apply(target, rank);
        }
        stats
    }

    pub(crate) fn weapon_level(&self, skill: i32) -> i32 {
        let id = match skill {
            1 => "melee",
            2 => "smallguns",
            3 => "repair",
            4 => "energy",
            5 => "explosives",
            6 => "magic",
            7 => "tele",
            _ => return 0,
        };
        self.mastery(id) as i32
    }

    pub(crate) fn sats_price(
        &self,
        data: &remains_import::Materials,
        st: &remains_import::WeaponStats,
    ) -> Option<f64> {
        if st.no_sats {
            return None;
        }
        let confidence = match st.level - self.weapon_level(st.skill) {
            1 => 0.8,
            2 => 0.6,
            3.. => return None,
            _ => 1.,
        };
        let stats = self.stats(data);
        let consumption = if st.perk == "pistol" {
            stats.pistol
        } else {
            1.
        };
        Some(st.sats_cons * consumption / confidence * stats.sats)
    }
}
