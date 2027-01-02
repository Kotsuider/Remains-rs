//! PipBuck weapon characteristics (`PipPage.infoStr` for weapons and explosives).
use crate::session::GameSession;
use remains_import::WeaponStats;
use remains_logic::{Runtime, V};

struct PlayerContext {
    weapon_skill: f64,
    weapon_level: f64,
    skill_conf: f64,
    skill_plus_dam: f64,
    dam_mult: f64,
    prec_mult: f64,
    dam_add: f64,
    pier_add: f64,
    crit_add: f64,
    reload_mult: f64,
    melee_spd_mult: f64,
    crit_base: f64,
    rapid_cont: f64,
}

fn number(c: &Runtime, obj: &V, key: &str, default: f64) -> f64 {
    match c.get(obj.clone(), key) {
        Ok(V::N(n)) if n.is_finite() => n,
        Ok(V::S(s)) => s
            .trim()
            .parse()
            .ok()
            .filter(|n: &f64| n.is_finite())
            .unwrap_or(default),
        _ => default,
    }
}

fn optional_number(c: &Runtime, obj: &V, key: &str) -> Option<f64> {
    match c.get(obj.clone(), key) {
        Ok(V::N(n)) if n.is_finite() => Some(n),
        Ok(V::S(s)) => s.trim().parse().ok().filter(|n: &f64| n.is_finite()),
        _ => None,
    }
}

fn context(s: &GameSession, st: &WeaponStats) -> PlayerContext {
    let player = s.logic.player.clone();
    let pers = s.logic.rt.get(player.clone(), "pers").unwrap_or(V::Null);
    let c = &s.logic.rt;
    let stats = s.combat.powers.stats(&s.materials);
    let wskill = stats.weapon.get(st.skill as usize).copied().unwrap_or(1.);
    let lvl = f64::from(s.combat.powers.weapon_level(st.skill));
    let razn = f64::from(st.level) - lvl;
    let skill_conf = if razn == 1. {
        0.75
    } else if razn >= 2. {
        0.5
    } else {
        1.
    };
    let skill_plus_dam = if razn < 0. { 1. - razn * 0.1 } else { 1. };
    let all_dam = stats.damage;
    let guns_dam = number(c, &pers, "gunsDamMult", 1.);
    let mut dam_mult = all_dam;
    if matches!(st.skill, 2 | 3 | 4) {
        dam_mult *= guns_dam;
    }
    if st.tip == 1 {
        dam_mult *= number(c, &pers, "meleeDamMult", 1.);
    }
    if st.tip == 5 {
        dam_mult *= number(c, &pers, "spellsDamMult", 1.);
    }
    let mut prec_mult = number(c, &pers, "allPrecMult", 1.);
    let mut dam_add = 0.;
    let mut pier_add = 0.;
    let mut crit_add = 0.;
    if !st.perk.is_empty() {
        let key = |suffix: &str| format!("{}{suffix}", st.perk);
        if let Some(v) = optional_number(c, &pers, &key("Prec")) {
            prec_mult *= v;
        }
        if let Some(v) = optional_number(c, &pers, &key("Dam")) {
            dam_mult *= v;
        }
        if let Some(v) = optional_number(c, &pers, &key("Det")) {
            dam_add += v;
        }
        if let Some(v) = optional_number(c, &pers, &key("Pier")) {
            pier_add += v;
        }
        if let Some(v) = optional_number(c, &pers, &key("Critch")) {
            crit_add += v;
        }
        if st.perk == "pistol" && s.combat.powers.perk("pistol") > 0 {
            prec_mult *= 1.25;
        }
    }
    let mut rapid_cont = number(c, &player, "rapidMultCont", 1.);
    if rapid_cont == 0. {
        rapid_cont = 1.;
    }
    PlayerContext {
        weapon_skill: wskill,
        weapon_level: lvl,
        skill_conf,
        skill_plus_dam,
        dam_mult,
        prec_mult,
        dam_add,
        pier_add,
        crit_add,
        reload_mult: number(c, &pers, "reloadMult", 1.),
        melee_spd_mult: number(c, &pers, "meleeSpdMult", 1.),
        crit_base: number(c, &player, "critCh", 0.),
        rapid_cont,
    }
}

fn result_damage(st: &WeaponStats, ctx: &PlayerContext, base: f64) -> f64 {
    let raw = (base + ctx.dam_add) * ctx.dam_mult * ctx.weapon_skill;
    if st.tip == 5 {
        raw
    } else {
        raw * ctx.skill_plus_dam
    }
}

fn result_rapid(st: &WeaponStats, ctx: &PlayerContext, base: f64) -> f64 {
    if st.tip == 1 {
        let base = base / ctx.skill_conf;
        if st.mtip == 2 {
            base
        } else {
            base / ctx.melee_spd_mult.max(0.0001) / ctx.rapid_cont.max(0.0001)
        }
    } else {
        base
    }
}

fn js_num(v: f64) -> String {
    let rounded = (v * 10.).round() / 10.;
    if !rounded.is_finite() {
        return "0".into();
    }
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{:.0}", rounded)
    } else {
        format!("{:.1}", rounded)
    }
}

fn int_num(v: f64) -> String {
    format!("{:.0}", v.round())
}

fn label(labels: &std::collections::HashMap<String, String>, key: &str, fallback: &str) -> String {
    labels
        .get(key)
        .cloned()
        .unwrap_or_else(|| fallback.to_owned())
}

/// Build the multiline weapon info shown on the PipBuck inventory page.
pub fn weapon_info(s: &GameSession, id: &str) -> (String, String) {
    let labels = s.materials.ui.as_ref().map(|ui| &ui.labels);
    let empty = std::collections::HashMap::new();
    let labels = labels.unwrap_or(&empty);
    let Some(st) = s.materials.weapon(id) else {
        return (
            label(labels, &format!("weapon.{id}.info"), "").replace("[br]", "\n"),
            String::new(),
        );
    };
    let ctx = context(s, st);
    let mut lines: Vec<String> = Vec::new();

    lines.push(format!(
        "{}: {}",
        label(labels, "pip.weapontip", "Weapon type"),
        label(labels, &format!("pip.weapontip{}", st.skill), "?")
    ));
    if st.level > 0 {
        let mut line = format!(
            "{}: {}\n{}: {}",
            label(labels, "pip.lvl", "Required skill level"),
            st.level,
            label(labels, "pip.islvl", "Skill"),
            int_num(ctx.weapon_level)
        );
        let razn = f64::from(st.level) - ctx.weapon_level;
        if (st.lvl_no_use && razn > 0.) || razn > 2. {
            line.push_str(&format!(
                " ({})",
                label(labels, "pip.weapnouse", "Cannot use")
            ));
        } else if razn > 0. {
            let what = if st.tip == 1 {
                "pip.rapid"
            } else if st.tip == 4 {
                "pip.distance"
            } else {
                "pip.precision"
            };
            let pct = if razn == 2. { "-40%" } else { "-20%" };
            line.push_str(&format!(" ({pct} {})", label(labels, what, what)));
        }
        lines.push(line);
    }
    if st.pers_level > 0 {
        let mut line = format!(
            "{}: {}\n{}: {}",
            label(labels, "pip.perslvl", "Required character level"),
            st.pers_level,
            label(labels, "pip.isperslvl", "Level"),
            int_num(number(
                &s.logic.rt,
                &s.logic
                    .rt
                    .get(s.logic.player.clone(), "pers")
                    .unwrap_or(V::Null),
                "level",
                f64::from(s.combat.powers.level)
            ))
        );
        if f64::from(s.combat.powers.level) < f64::from(st.pers_level) {
            line.push_str(&format!(
                " ({})",
                label(labels, "pip.weapnouse", "Cannot use")
            ));
        }
        lines.push(line);
    }
    let mut damage = format!("{}: ", label(labels, "pip.damage", "Damage"));
    let mut any = false;
    let wdam = if st.damage > 0. {
        any = true;
        damage.push_str(&js_num(st.damage));
        let eff = result_damage(st, &ctx, st.damage);
        if eff != st.damage {
            damage.push_str(&format!(" ({})", js_num(eff)));
        }
        eff
    } else {
        0.
    };
    let wdamexpl = if st.damage_expl > 0. {
        if any {
            damage.push_str(" + ");
        }
        damage.push_str(&js_num(st.damage_expl * ctx.dam_mult));
        let eff = result_damage(st, &ctx, st.damage_expl);
        if eff != st.damage_expl {
            damage.push_str(&format!(" ({})", js_num(eff)));
        }
        damage.push(' ');
        damage.push_str(&label(labels, "pip.expldam", "Area damage"));
        eff
    } else {
        0.
    };
    if st.kol > 1. {
        damage.push_str(&format!(" [x{}]", int_num(st.kol)));
    }
    if st.expl_kol > 1 {
        damage.push_str(&format!(" [x{}]", st.expl_kol));
    }
    lines.push(damage);
    let rapid = result_rapid(st, &ctx, st.rapid);
    if st.tip != 4 {
        lines.push(format!(
            "{}: {:.1}",
            label(labels, "pip.aps", "Attacks per second"),
            30. / rapid.max(0.0001)
        ));
        let dps = (wdam + wdamexpl) * st.kol * 30. / rapid.max(0.0001);
        let mut line = format!(
            "{}: {:.1}",
            label(labels, "pip.dps", "Damage per second"),
            dps
        );
        if st.holder > 0 {
            let alt_rapid =
                rapid + st.reload * ctx.reload_mult / f64::from(st.holder.max(1)) * st.rashod;
            let alt = (wdam + wdamexpl) * st.kol * 30. / alt_rapid.max(0.0001);
            line.push_str(&format!(" ({:.1})", alt));
        }
        lines.push(line);
    }
    lines.push(format!(
        "{}: {}%",
        label(labels, "pip.critch", "Critical chance"),
        int_num((st.crit_ch + ctx.crit_add + ctx.crit_base) * 100.)
    ));
    let damage_kind = lines.len();
    lines.push(format!(
        "{}: {}",
        label(labels, "pip.tipdam", "Damage type"),
        label(
            labels,
            &format!("pip.tipdam{}", st.tip_damage),
            &format!("tipdam{}", st.tip_damage)
        )
    ));
    if st.tip < 4 && st.holder > 0 {
        let ammo = label(
            labels,
            &format!("item.{}", st.ammo),
            &label(labels, &format!("weapon.{}", st.ammo), &st.ammo),
        );
        lines.push(format!(
            "{}: {}",
            label(labels, "pip.inv5", "Ammunition"),
            ammo
        ));
        lines.push(format!(
            "{}: {}",
            label(labels, "pip.holder", "Magazine"),
            st.holder
        ));
    }
    if st.rashod > 1. {
        if let Some(last) = lines.last_mut() {
            last.push_str(&format!(
                " ({} {})",
                js_num(st.rashod),
                label(labels, "pip.rashod", "per shot")
            ));
        }
    }
    if st.tip == 5 {
        lines.push(format!(
            "{}: {}",
            label(labels, "pip.dmana", "Mana per shot"),
            int_num(st.mana)
        ));
    }
    if st.precision > 0. {
        lines.push(format!(
            "{}: {}",
            label(labels, "pip.prec", "Accuracy"),
            int_num(st.precision * ctx.prec_mult / 40.)
        ));
    }
    if st.pierce + ctx.pier_add > 0. {
        lines.push(format!(
            "{}: {}",
            label(labels, "pip.pier", "Armor penetration"),
            int_num(st.pierce + ctx.pier_add)
        ));
    }
    if let Some(price) = s.combat.powers.sats_price(&s.materials, st) {
        let mut line = format!("{}: {}", label(labels, "pip.ap", "AP"), int_num(price));
        if st.sats_que > 1 {
            line.push_str(&format!(" (x{})", st.sats_que));
        }
        lines.push(line);
    }
    if st.destroy >= 100. {
        lines.push(label(labels, "pip.destroy", "Structural damage"));
    }
    let ability = lines.len();
    if !st.perk.is_empty() {
        lines.push(format!(
            "{}: {}",
            label(labels, "pip.refperk", "Trait"),
            label(labels, &format!("eff.{}", st.perk), &st.perk)
        ));
    }
    let hard = s.logic.rt.truth(
        s.logic
            .rt
            .get(s.logic.world.clone(), "hardInv")
            .unwrap_or(V::Null),
    );
    if hard && st.tip < 4 {
        lines.push(format!(
            "{}: {}",
            label(labels, "pip.mass2", "Weapon weight"),
            js_num(st.mass)
        ));
    }
    // One value colour per stat paragraph. Descriptions have no colour override.
    let mut colors = vec![b'y'; lines.len()];
    colors[damage_kind] = b'c';
    if !st.perk.is_empty() {
        colors[ability] = b'p';
    }
    let desc = label(labels, &format!("weapon.{}.info", st.id), "").replace("[br]", "\n");
    if !desc.is_empty() {
        lines.push(String::new());
        lines.push(desc);
    }
    (lines.join("\n"), String::from_utf8(colors).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_weapon_info() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, data) = remains_import::load_route(&root).unwrap();
        let s = GameSession::new(
            remains_sim::World::with_stats(
                remains_sim::Point { x: 1460., y: 319. },
                data.player_stats,
            ),
            (4, 0),
            land,
            data,
        )
        .unwrap();
        let (info, _) = weapon_info(&s, "r32");
        let labels = &s.materials.ui.as_ref().unwrap().labels;
        println!("{info}");
        assert!(info.contains(labels.get("pip.damage").unwrap()), "{info}");
        assert!(info.contains("14"), "{info}");
        assert!(weapon_info(&s, "rech").0.contains("10%"), "{info}");
        assert!(info.contains("32"), "{info}");
        assert!(info.contains(labels.get("item.p32").unwrap()), "{info}");
    }

    #[test]
    fn formats_damage_and_stats_without_runtime() {
        let st = WeaponStats {
            id: "test".into(),
            tip: 2,
            skill: 2,
            damage: 12.,
            rapid: 10.,
            crit_ch: 0.1,
            holder: 6,
            rashod: 1.,
            pierce: 4.,
            tip_damage: 1,
            ..Default::default()
        };
        let ctx = PlayerContext {
            weapon_skill: 1.,
            weapon_level: 0.,
            skill_conf: 1.,
            skill_plus_dam: 1.,
            dam_mult: 1.,
            prec_mult: 1.,
            dam_add: 0.,
            pier_add: 0.,
            crit_add: 0.,
            reload_mult: 1.,
            melee_spd_mult: 1.,
            crit_base: 0.05,
            rapid_cont: 1.,
        };
        assert_eq!(result_damage(&st, &ctx, st.damage), 12.);
        assert_eq!(result_rapid(&st, &ctx, st.rapid), 10.);
        assert_eq!(js_num(12.0), "12");
        assert_eq!(js_num(12.34), "12.3");
        assert_eq!(
            int_num((st.crit_ch + ctx.crit_add + ctx.crit_base) * 100.),
            "15"
        );
    }
}
