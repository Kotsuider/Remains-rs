//! Gameplay state. Runtime objects are projections for legacy UI and inventory adapters.
use remains_import::Magazine;
use std::collections::BTreeMap;

#[derive(Debug)]
pub(crate) struct Weapon {
    pub ammo: String,
    pub capacity: u32,
    pub loaded: u32,
    pub hp: f64,
    pub max_hp: f64,
    pub handling_mass: f64,
    pub skill: i32,
    pub kind: i32,
    pub respect: i32,
    pub mass: f64,
    pub recharge: u16,
    pub remaining: u16,
    pub cost: u32,
    pub reload: u16,
    pub loading: u16,
}

impl Weapon {
    fn new(spec: &Magazine) -> Self {
        Self {
            ammo: spec.ammo.clone(),
            capacity: spec.capacity,
            loaded: if spec.recharge == 0 { 0 } else { spec.capacity },
            hp: spec.hp,
            max_hp: spec.hp,
            handling_mass: spec.handling_mass.unwrap_or_default(),
            skill: spec.skill,
            kind: spec.kind,
            respect: 0,
            mass: 0.,
            recharge: spec.recharge,
            remaining: spec.recharge,
            cost: spec.rounds_per_shot.max(1),
            reload: spec.reload,
            loading: 0,
        }
    }

    pub fn condition(&self) -> String {
        format!("{:.0}%", 100. * self.hp / self.max_hp)
    }

    pub fn use_once(&mut self) -> bool {
        if self.loading > 0 || self.hp <= 0. || (self.capacity != 0 && self.loaded < self.cost) {
            return false;
        }
        self.loaded = self.loaded.saturating_sub(self.cost);
        self.hp = (self.hp - 1.).max(0.);
        true
    }

    pub fn shots(&self) -> u32 {
        if self.hp <= 0. || self.loading > 0 {
            0
        } else {
            self.loaded / self.cost
        }
    }

    pub fn tick_charge(&mut self) -> bool {
        if self.recharge == 0 || self.loaded >= self.capacity {
            return false;
        }
        self.remaining = self.remaining.saturating_sub(1);
        if self.remaining != 0 {
            return false;
        }
        self.loaded += 1;
        self.remaining = self.recharge;
        true
    }
}

#[derive(Default)]
pub(crate) struct Armory {
    pub weapons: BTreeMap<String, Weapon>,
    pub reserve: BTreeMap<String, u32>,
    pub equipped: Option<String>,
}

impl Armory {
    pub fn acquire(&mut self, id: &str, spec: &Magazine) {
        self.weapons
            .entry(id.into())
            .or_insert_with(|| Weapon::new(spec));
    }

    pub fn active(&self) -> Option<&Weapon> {
        self.weapons.get(self.equipped.as_ref()?)
    }

    pub fn counter(&self) -> String {
        if let Some(w) = self.active() {
            if w.capacity == 0 {
                return String::new();
            }
            if w.recharge > 0 {
                return format!("{}/{}", w.loaded, w.capacity);
            }
            let reserve = self.reserve.get(&w.ammo).copied().unwrap_or_default();
            format!("{}/{} ({reserve})", w.loaded, w.capacity)
        } else {
            self.equipped
                .as_ref()
                .and_then(|id| self.reserve.get(id))
                .map(u32::to_string)
                .unwrap_or_default()
        }
    }

    pub fn active_mut(&mut self) -> Option<&mut Weapon> {
        self.weapons.get_mut(self.equipped.as_ref()?)
    }

    pub fn next_id(&self) -> Option<String> {
        self.weapons
            .keys()
            .find(|k| self.equipped.as_ref().is_none_or(|id| *k > id))
            .or_else(|| self.weapons.keys().next())
            .cloned()
    }

    pub fn begin_reload(&mut self) -> bool {
        let Some(w) = self.active() else { return false };
        if w.loading > 0
            || w.recharge > 0
            || w.loaded >= w.capacity
            || self.reserve.get(&w.ammo).copied().unwrap_or_default() < w.cost
        {
            return false;
        }
        let w = self.active_mut().unwrap();
        w.loading = w.reload;
        true
    }

    /// The magazine changes ten ticks before the end of the animation.
    pub fn tick_reload(&mut self) -> (bool, bool) {
        let Some(w) = self.active_mut().filter(|w| w.loading > 0) else {
            return (false, false);
        };
        w.loading -= 1;
        (
            w.loading == w.reload.saturating_sub(1).min(10),
            w.loading == 0,
        )
    }

    /// Returns the signed change in reserve for the inventory weight projection.
    pub fn transfer(&mut self, unload: bool) -> Option<(String, i64)> {
        let w = self.weapons.get_mut(self.equipped.as_ref()?)?;
        if unload {
            w.loading = 0;
        }
        if w.ammo.is_empty() || w.recharge != 0 {
            return None;
        }
        let reserve = self.reserve.entry(w.ammo.clone()).or_default();
        let before = *reserve;
        if unload {
            *reserve = reserve.checked_add(w.loaded)?;
            w.loaded = 0;
        } else {
            let amount = (w.capacity - w.loaded).min(*reserve);
            w.loaded += amount;
            *reserve -= amount;
        }
        (*reserve != before).then(|| (w.ammo.clone(), i64::from(*reserve) - i64::from(before)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_reserve_and_recharge_without_runtime() {
        let mut a = Armory::default();
        let mut spec = Magazine {
            ammo: "round".into(),
            hp: 2.,
            capacity: 3,
            ..Default::default()
        };
        a.acquire("a", &spec);
        a.acquire("b", &spec);
        a.reserve.insert("round".into(), 4);
        a.equipped = a.next_id();
        assert_eq!(a.transfer(false).unwrap().1, -3);
        assert!(a.active_mut().unwrap().use_once());
        a.equipped = a.next_id();
        assert_eq!(a.transfer(false).unwrap().1, -1);
        assert!(a.transfer(false).is_none());
        assert_eq!(a.transfer(true).unwrap().1, 1);
        assert_eq!(a.weapons["a"].loaded, 2);
        spec.recharge = 2;
        a.acquire("c", &spec);
        a.equipped = Some("c".into());
        assert!(a.transfer(true).is_none());
        let w = a.active_mut().unwrap();
        assert!(w.use_once());
        assert!(!w.tick_charge());
        assert!(w.tick_charge());
        assert_eq!(w.loaded, 3);
        assert!(w.use_once());
        assert!(!w.use_once());
        assert_eq!(a.reserve["round"], 1);
    }
}
