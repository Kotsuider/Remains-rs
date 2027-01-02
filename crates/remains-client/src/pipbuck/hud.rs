//! Values displayed by the HUD. The display tree is only an output adapter.
use super::{GameSession, PipBuck, Result, Tooltip, V, hud_interaction, text, visible};
use remains_logic::{HpDisplay, Runtime, compute_hp_display, compute_xp_ratio};
use remains_ui::panels::HudVisibility;

#[derive(PartialEq)]
pub(super) struct Stack {
    pub name: String,
    pub amount: String,
}
#[derive(PartialEq)]
pub(super) struct Weapon {
    pub name: String,
    pub counter: String,
    pub ammo: String,
}
#[derive(PartialEq)]
pub(super) struct Snapshot {
    pub visibility: HudVisibility,
    pub hp: HpDisplay,
    pub radiation: f64,
    pub xp: f64,
    pub mana: f64,
    pub ap: f64,
    pub remaining: f64,
    pub ap_label: String,
    pub resources: String,
    pub cooldown: bool,
    pub item: Option<(String, String)>,
    pub weapon: Option<Weapon>,
    pub favorites: Vec<Option<Stack>>,
    pub effects: Vec<(&'static str, String)>,
    pub stages: [usize; 6],
    pub status: String,
    pub messages: String,
    pub hint: String,
    pub dialogue: Option<(String, String)>,
    pub tip: Option<Tooltip>,
    pub floaters: u64,
}

fn resources(s: &GameSession, energy: Option<f64>) -> String {
    let p = &s.combat.powers;
    let mut lines = Vec::new();
    let percent = |key, fallback, value: f64| {
        format!("{} {}%", s.label(key, fallback), (value / 10.).round())
    };
    if p.magic < 10. {
        lines.push(s.label("gui.magiaover", "Out of magic").to_owned());
    } else if p.magic < 995. || p.cooling_down() {
        lines.push(percent("gui.magia", "Magic", p.magic));
    }
    if let Some(mass) = s.held_mass().filter(|m| *m > 0.1) {
        let weight = format!("{}kg", (mass * 50.).round());
        if let Some(line) = lines.last_mut() {
            line.push(' ');
            line.push_str(&weight);
        } else {
            lines.push(weight);
        }
    }
    let air = s.world.breath();
    if air < 10. {
        lines.push(s.label("gui.h2over", "Out of air").to_owned());
    } else if air < 500. {
        lines.push(percent("gui.h2o", "Air", air));
    }
    let stamina = s.world.stamina();
    if stamina < 500. {
        lines.push(percent(
            "gui.stam",
            "Stamina",
            if stamina < 10. { 0. } else { stamina },
        ));
    }
    if let Some(energy) = energy {
        lines.push(percent("gui.armormana", "Armor", energy * 1000.));
    }
    lines.join("\n")
}

impl PipBuck {
    pub(super) fn snapshot(&self, s: &GameSession, alpha: f64) -> Result<Snapshot> {
        let (prompt, tip) = hud_interaction(s, alpha)?;
        let armor = match &s.inventory.armor {
            Some((_, a)) => s.armor_status(a)?,
            None => Default::default(),
        };
        let h = s.combat.health;
        let p = &s.combat.powers;
        let mut hp = compute_hp_display(s.combat.player_hp, s.max_hp().max(1.), h.pending, h.rad);
        if s.combat.player_hp <= 0. {
            hp.ratio = 0.;
            hp.heal_ratio = 0.;
            hp.label.clear();
            hp.low_hp = false;
        }
        let experience = s.experience();
        let xp = compute_xp_ratio(experience.current, experience.previous, experience.next);
        let xp = if xp.is_finite() { xp.clamp(0., 1.) } else { 0. };
        let remaining = p.available_ap();
        let resources = resources(s, armor.energy);
        let item = if s.inventory.item_ticks > 1
            && let Some(i) = s.inventory.quick_item
        {
            let id = &s.materials.quick_items[i];
            let n = s.quantity(id)?;
            (n > 0).then(|| (id.clone(), format!("{} ({n})", s.item_name(id))))
        } else {
            None
        };
        let a = s.logic.armory.borrow();
        let weapon = a
            .equipped
            .as_ref()
            .filter(|_| !s.combat.holstered)
            .map(|id| Weapon {
                name: s.item_name(id),
                counter: a.counter(),
                ammo: a
                    .active()
                    .filter(|w| !w.ammo.is_empty() && w.recharge == 0)
                    .map(|w| s.item_name(&w.ammo))
                    .unwrap_or_default(),
            });
        let mut status = p.status(s);
        if status.is_empty()
            && !s.combat.campaign
            && !s.combat.enemies.is_empty()
            && s.combat.enemies.iter().all(|e| e.loot_dropped)
        {
            status = format!("WAVE {}   N   NEXT", p.wave);
        }
        if self.debug_keys && status.is_empty() {
            status = "DEBUG   F2 ARMORY   F4 ROOMS   F8   ALICORN".into();
        }
        let messages = s
            .route
            .info
            .iter()
            .map(String::as_str)
            .chain((tip.is_none() && !prompt.is_empty()).then_some(prompt.as_str()))
            .collect::<Vec<_>>()
            .join("\n");
        let hint = if s.route.map_open {
            s.plant_map()
        } else if s.settings.help_mess {
            s.route.hint.clone()
        } else {
            String::new()
        };
        let dialogue = s
            .route
            .story
            .line
            .as_ref()
            .map(|line| (line.text.clone(), line.portrait.clone()));
        let visibility = HudVisibility {
            armed: weapon.is_some(),
            targeting: p.targeting,
            favorites: self.show_favorites && s.settings.show_favs,
            dialogue: dialogue.is_some(),
            message: !hint.is_empty(),
            info: !messages.is_empty(),
            status: !status.is_empty(),
            resources: !resources.is_empty(),
            item: item.is_some(),
        };
        let mut favorites = Vec::new();
        if visibility.expanded() {
            for id in &s.inventory.favorites {
                let n = if id.is_empty() { 0 } else { s.quantity(id)? };
                favorites.push((n > 0).then(|| Stack {
                    name: s.item_name(id),
                    amount: if let Some(w) = a.weapons.get(id).filter(|w| w.capacity > 0) {
                        format!(
                            "{}/{}",
                            w.loaded,
                            a.reserve.get(&w.ammo).copied().unwrap_or_default()
                        )
                    } else if n > 1 {
                        n.to_string()
                    } else {
                        String::new()
                    },
                }));
            }
        }
        let effects = [("cut", h.cut), ("poison", h.poison)]
            .into_iter()
            .filter(|(_, n)| *n > 0.)
            .map(|(key, n)| (key, ((n * 10.).round() / 10.).to_string()))
            .chain(p.stimulants.hud())
            .chain(
                [
                    ("potion_fly", p.flight_ticks),
                    ("potion_swim", p.swim_ticks),
                ]
                .into_iter()
                .filter(|(_, ticks)| *ticks > 0)
                .map(|(id, ticks)| (id, (ticks / 30).to_string())),
            )
            .collect();
        Ok(Snapshot {
            visibility,
            hp,
            radiation: h.rate.clamp(0., 1.),
            xp,
            mana: p.mana / crate::powers::MAX_MANA,
            ap: p.ap,
            remaining,
            ap_label: s.label("pip.ap", "AP").into(),
            resources,
            cooldown: p.cooling_down(),
            item,
            weapon,
            favorites,
            effects,
            stages: [
                h.stage(0),
                h.stage(1),
                h.stage(2),
                h.stage(3),
                (4. - (p.mana / crate::powers::MAX_MANA * 4.).ceil()).clamp(0., 4.) as usize,
                armor.stage,
            ],
            status,
            messages,
            hint,
            dialogue,
            tip,
            floaters: s.floaters.revision(),
        })
    }
}

impl Snapshot {
    pub(super) fn draw_bars(&self, c: &Runtime, root: &V, gui: &V) -> Result<()> {
        for (group, key, value) in [
            ("hpBar", "hp", self.hp.ratio),
            ("hpBar", "healhp", self.hp.heal_ratio),
            ("hpBar", "rad", self.hp.rad_ratio.unwrap_or(1.)),
            ("xpBar", "xp", self.xp),
            ("manaBar", "mana", self.mana),
            ("odBar", "bar", self.remaining / 50.),
            ("odBar", "bar2", self.ap / 50.),
        ] {
            let part = c.get(c.get(root.clone(), group)?, key)?;
            c.set(part, "scaleX", value.into())?;
        }
        let health = c.get(root.clone(), "hpBar")?;
        c.set(
            c.get(health.clone(), "drad")?,
            "alpha",
            self.radiation.into(),
        )?;
        let clip = c.get(health, "hp")?;
        let frame = if self.hp.low_hp { 2 } else { 1 };
        if c.num(c.get(clip.clone(), "currentFrame")?) != frame as f64 {
            c.call(
                clip,
                if self.hp.low_hp {
                    "gotoAndPlay"
                } else {
                    "gotoAndStop"
                },
                vec![frame.into()],
            )?;
        }
        text(c, gui, "hp", &self.hp.label)?;
        text(c, &c.get(root.clone(), "odBar")?, "txt", &self.ap_label)?;
        text(c, gui, "mana", &self.resources)?;
        c.set(
            c.get(gui.clone(), "mana")?,
            "alpha",
            if self.cooldown { 0.6 } else { 1. }.into(),
        )?;
        let icon = c.get(root.clone(), "vItem")?;
        let row = c.get(root.clone(), "textItem")?;
        visible(c, &row, "kolItem", self.item.is_some())?;
        if let Some((id, label)) = &self.item {
            c.call(icon.clone(), "gotoAndStop", vec![id.as_str().into()])?;
            text(c, &row, "kolItem", label)?;
        } else {
            text(c, &row, "kolItem", "")?;
        }
        c.set(icon, "y", 70.into())?;
        c.set(row, "y", 58.into())?;
        c.set(
            c.get(root.clone(), "textMana")?,
            "y",
            if self.item.is_some() { 93 } else { 58 }.into(),
        )?;
        Ok(())
    }
}
