//! Visible inventory rows and the focused card. The SWF adapter only places fields.
use super::{GameSession, Result};
use crate::inventory::Stack;

pub(crate) struct Row {
    pub selected: bool,
    pub icon: String,
    pub value: String,
    pub amount: String,
    pub kind: String,
    pub mass: String,
    pub fav: String,
}

pub(super) struct Card {
    pub desc: String,
    pub colors: String,
}

impl Row {
    pub fn from_stack(s: &GameSession, stack: &Stack, hard: bool) -> Result<Self> {
        let category = s.inventory.category;
        let id = &stack.id;
        let n = &stack.count;
        let selected = s.logic.armory.borrow().equipped.as_ref() == Some(id)
            || s.inventory.armor.as_ref().is_some_and(|(a, _)| a == id);
        let caption = |key: &str| s.label(&format!("pip.{key}"), "");
        let armor = if category == 2 {
            s.armor_status(&s.armor_item(id, 0, None)?)?
        } else {
            Default::default()
        };
        let icon = match category {
            1 => s
                .logic
                .armory
                .borrow()
                .weapons
                .get(id)
                .map(|w| format!("w{}", w.skill.clamp(0, 6)))
                .unwrap_or_default(),
            2 => format!("armor{}", armor.kind),
            _ => stack.kind.clone(),
        };
        let mut amount = String::new();
        let mut kind = String::new();
        let value = match category {
            1 => {
                let a = s.logic.armory.borrow();
                if let Some(w) = a.weapons.get(id).filter(|w| !w.ammo.is_empty()) {
                    let ammo = &w.ammo;
                    let base = s
                        .materials
                        .magazines
                        .get(id)
                        .map_or(ammo.as_str(), |m| m.ammo.as_str());
                    let reserve = a
                        .reserve
                        .iter()
                        .filter(|(round, _)| {
                            round.as_str() == base
                                || s.materials
                                    .cartridges
                                    .get(*round)
                                    .is_some_and(|r| r.base == base)
                        })
                        .fold(0u32, |total, (_, count)| total.saturating_add(*count));
                    amount = reserve.saturating_add(w.loaded).to_string();
                    if w.kind != 4 {
                        kind = s.item_name(base);
                    }
                }
                a.weapons.get(id).map(|w| w.condition()).unwrap_or_default()
            }
            2 => armor.percent(),
            _ => {
                let name = caption(&stack.kind);
                let name = if name.is_empty() {
                    caption("stuff")
                } else {
                    name
                };
                kind = name.split_once(' ').map_or(name, |(_, n)| n).to_owned();
                n.to_string()
            }
        };
        let mass = if hard && category >= 3 {
            let m = stack.mass * f64::from(*n);
            if m > 0. {
                format!("{m:.1}")
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let fav = s
            .inventory
            .favorites
            .iter()
            .position(|v| v == id)
            .map_or_else(String::new, |i| (i + 1).to_string());

        Ok(Self {
            selected,
            icon,
            value,
            amount,
            kind,
            mass,
            fav,
        })
    }
}

impl Card {
    pub fn for_item(s: &GameSession, id: &str) -> Self {
        let category = s.inventory.category;
        let group = match category {
            1 => "weapon",
            2 => "armor",
            _ => "item",
        };
        let (desc, colors) = if category == 1 {
            crate::weapon_info::weapon_info(s, id)
        } else {
            (
                s.label(&format!("{group}.{id}.info"), "")
                    .replace("[br]", "\n"),
                String::new(),
            )
        };

        Self { desc, colors }
    }
}
