//! The bar uses GameData.vendor for stock and the same live stacks as PipBuck.
use crate::session::GameSession;
use remains_logic::{Result, V};
use winit::keyboard::KeyCode;

pub struct Offer {
    pub id: String,
    pub count: u32,
    pub price: u32,
    equipment: Option<V>,
}
impl GameSession {
    pub fn quantity(&self, id: &str) -> Result<u32> {
        if let Some(&n) = self.logic.armory.borrow().reserve.get(id) {
            return Ok(n);
        }
        let c = &self.logic.rt;
        let item = c.get(c.get(self.logic.invent.clone(), "items")?, id)?;
        Ok(if c.truth(item.clone()) {
            c.num(c.get(item, "kol")?) as u32
        } else {
            0
        })
    }
    pub fn offers(&self, tab: u8) -> Result<Vec<Offer>> {
        let mut out = Vec::new();
        if !self.inventory.open || !self.inventory.trading {
            return Ok(out);
        }
        let c = &self.logic.rt;
        if tab == 0 {
            let barter = self
                .air_save
                .as_ref()
                .map_or(0, |s| s["pers"]["skills"]["barter"].num() as u32);
            for (id, initial, required) in &self.materials.campaign.bar_stock {
                let count = initial.saturating_sub(*self.inventory.sold.get(id).unwrap_or(&0));
                if count > 0
                    && barter >= *required
                    && let Some((price, _)) = self.materials.prices.get(id)
                    && *price > 0.
                {
                    out.push(Offer {
                        id: id.clone(),
                        count,
                        price: price.ceil() as u32,
                        equipment: None,
                    });
                }
            }
            return Ok(out);
        }
        let items = c.get(self.logic.invent.clone(), "items")?;
        let mut ids = c.keys(items.clone())?;
        ids.sort();
        for id in ids {
            let Some(&(price, sell)) = self.materials.prices.get(&id) else {
                continue;
            };
            let count = self.quantity(&id)?;
            if count == 0 || id == "money" {
                continue;
            }
            if tab == 1 && sell > 0. {
                // Fractional prices (e.g. .5 caps per round) require a whole lot.
                let lot = (1..=100)
                    .find(|n| (sell * f64::from(*n)).fract() < 1e-6)
                    .unwrap_or(1);
                if count >= lot {
                    out.push(Offer {
                        id,
                        count: lot,
                        price: (sell * f64::from(lot)).round() as u32,
                        equipment: None,
                    });
                }
            } else if tab == 2 && price > 0. {
                let item = c.get(items.clone(), &id)?;
                let gear = match c.text(c.get(item, "tip")?).as_str() {
                    "weapon" => c.get(c.get(self.logic.invent.clone(), "weapons")?, &id)?,
                    "armor" => self.armor_item(&id, 0, None)?,
                    _ => continue,
                };
                if !c.truth(gear.clone()) {
                    continue;
                }
                let (max, hp) = if let Some(w) = self.logic.armory.borrow().weapons.get(&id) {
                    (w.max_hp, w.hp)
                } else {
                    (
                        c.num(c.get(gear.clone(), "maxhp")?),
                        c.num(c.get(gear.clone(), "hp")?),
                    )
                };
                if max > 0. && hp < max {
                    out.push(Offer {
                        id,
                        count: 1,
                        price: (price * (max - hp) / max).ceil() as u32,
                        equipment: Some(gear),
                    });
                }
            }
        }
        Ok(out)
    }
    pub fn trade(&mut self, tab: u8, id: &str) -> Result<()> {
        let Some(offer) = self.offers(tab)?.into_iter().find(|a| a.id == id) else {
            return Ok(());
        };
        let caps = self.quantity("money")?;
        let l = &self.logic;
        let c = &l.rt;
        let money = l.item("money", &self.materials)?;
        if tab == 1 {
            let item = l.item(id, &self.materials)?;
            let n = self.quantity(id)?;
            if n == offer.count
                && l.remove_weapon(id, &self.materials)?.is_some()
                && l.armory.borrow().equipped.is_none()
            {
                self.combat.holstered = true;
            }
            l.receive("money", offer.price, &self.materials)?;
            c.set(item, "kol", (n - offer.count).into())?;
            l.set_reserve(id, n - offer.count);
            self.inventory.feedback = format!("+{} кр.", offer.price);
        } else {
            if caps < offer.price {
                self.inventory.feedback = "Недостаточно крышек".into();
                return Ok(());
            }
            if let Some(gear) = offer.equipment {
                if let Some(w) = l.armory.borrow_mut().weapons.get_mut(id) {
                    w.hp = w.max_hp;
                }
                c.set(gear.clone(), "hp", c.get(gear.clone(), "maxhp")?)?;
                if self
                    .inventory
                    .armor
                    .as_ref()
                    .is_some_and(|(_, a)| *a == gear)
                {
                    c.call(gear, "setArmor", vec![])?;
                }
            } else {
                l.receive(id, 1, &self.materials)?;
                *self.inventory.sold.entry(id.into()).or_default() += 1;
            }
            c.set(money, "kol", (caps - offer.price).into())?;
            self.inventory.feedback = format!("−{} кр.", offer.price);
        }
        l.recount_items()?;
        self.refresh_panel(KeyCode::Tab)
    }
}
