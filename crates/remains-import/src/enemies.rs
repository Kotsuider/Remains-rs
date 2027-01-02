use super::{EnemySpawn, Materials, Result, attributes};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use remains_data::{CELL, HEIGHT, WIDTH};
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub symbol: String,
    pub width: u32,
    pub height: u32,
    pub dx: u32,
    pub dy: u32,
    pub walk: (u32, u32),
    pub death: (u32, u32),
    pub atlas: Option<(u32, u32)>,
    pub cols: u32,
    pub rows: u32,
}

#[derive(Clone, Debug, Default)]
pub struct EnemySpec {
    pub fixed: bool,
    pub ignores_traps: bool,
    pub mass: f64,
    pub knocked: Option<f64>,
    pub brake: Option<f64>,
    pub buoyancy: Option<f64>,
    pub wall_damage: f64,
    pub no_levitation: bool,
    pub hold_limit: u16,
    pub width: f64,
    pub height: f64,
    pub hp: f64,
    pub skin: f64,
    pub armor: f64,
    pub magic_armor: f64,
    pub armor_chance: f64,
    pub armor_hp: f64,
    pub damage: f64,
    pub attack: AttackEffect,
    pub weapon_skill: f64,
    pub walker: bool,
    pub speed: f64,
    pub run: f64,
    pub accel: f64,
    pub jump: Option<f64>,
    pub xp: f64,
    pub faction: i32,
    pub sight: f64,
    pub ear: Option<f64>,
    pub observation: f64,
    pub forward_only: bool,
    pub vision: Option<f64>,
    pub no_corpse: bool,
    pub attack_range: f64,
    pub shoot_chance: Option<f64>,
    pub sheet: Sheet,
    pub burst_ticks: u16,
    pub weapons: Vec<(String, f64, u32)>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AttackEffect {
    pub tip_decal: u8,
    pub fuse: u16,
    pub proximity: f64,
    pub sticky: bool,
    pub on_contact: bool,
    pub radius: f64,
    pub blast: f64,
    pub gravity: f64,
    pub pierce: f64,
    pub armor_delta: f64,
    pub destruction: Option<f64>,
    pub kind: u8,
    pub knock: f64,
    pub poison: f64,
    pub cut: f64,
    pub chance: f64,
}
pub fn definitions(xml: &str) -> Result<HashMap<String, EnemySpec>> {
    let mut reader = Reader::from_str(xml);
    let mut units = HashMap::<String, EnemySpec>::new();
    let mut current = None;
    loop {
        match reader.read_event()? {
            Event::Start(e) if e.name().as_ref() == b"unit" => {
                let a = attributes(&e)?;
                let Some(id) = a.get("id") else { continue };
                let mut unit = a
                    .get("parent")
                    .and_then(|p| units.get(p))
                    .cloned()
                    .unwrap_or_default();
                if let Some(n) = a.get("xp") {
                    unit.xp = n.parse().unwrap_or_default();
                }
                if let Some(n) = a.get("fraction") {
                    unit.faction = n.parse().unwrap_or_default();
                }
                current = Some((id.clone(), unit));
            }
            Event::Start(e) | Event::Empty(e) if current.is_some() => {
                let (_, u) = current.as_mut().unwrap();
                let a = attributes(&e)?;
                let num = |key: &str, default: f64| {
                    a.get(key).and_then(|v| v.parse().ok()).unwrap_or(default)
                };
                let id = a.get("id").map(String::as_str).unwrap_or_default();
                match e.name().as_ref() {
                    b"dop" => {
                        let amount = num("damage", 0.);
                        match a.get("effect").map(String::as_str) {
                            Some("poison") => u.attack.poison = amount,
                            Some("cut") => u.attack.cut = amount,
                            _ => continue,
                        }
                        u.attack.chance = num("ch", 1.);
                    }
                    b"param" => {
                        if a.contains_key("overlook") {
                            u.forward_only = num("overlook", 1.) == 0.;
                        }
                        if a.contains_key("acttrap") {
                            u.ignores_traps = num("acttrap", 2.) == 0.;
                        }
                        if a.contains_key("trup") {
                            u.no_corpse = num("trup", 1.) == 0.;
                        }
                    }
                    b"phis" => {
                        u.mass = num("massa", u.mass * 50.) / 50.;
                        u.width = num("sX", u.width);
                        u.height = num("sY", u.height);
                    }
                    b"comb" => {
                        u.weapon_skill = num("skill", u.weapon_skill);
                        u.observation += num("observ", 0.);
                        if a.contains_key("vision") {
                            u.vision = Some(num("vision", 1.).max(0.));
                        }
                        if a.contains_key("ear") {
                            u.ear = Some(num("ear", 1.).max(0.));
                        }
                        u.hp = num("hp", u.hp);
                        u.skin = num("skin", u.skin);
                        u.armor = num("armor", u.armor);
                        u.magic_armor = num("marmor", u.magic_armor);
                        u.armor_chance = num("aqual", u.armor_chance);
                        u.armor_hp = num("armorhp", u.armor_hp);
                        u.attack.knock = num("knock", u.attack.knock);
                        u.damage = num("damage", u.damage);
                        u.attack.kind = num("tipdam", f64::from(u.attack.kind)) as u8;
                    }
                    b"move" => {
                        if a.contains_key("fixed") {
                            u.fixed = num("fixed", 0.) > 0.;
                        }
                        if a.contains_key("brake") {
                            u.brake = Some(num("brake", 1.));
                        }
                        if a.contains_key("float") {
                            u.buoyancy = Some(num("float", 1.));
                        }
                        u.wall_damage = num("damwall", u.wall_damage);
                        u.hold_limit = num("levit_max", u.hold_limit as f64) as u16;
                        if a.contains_key("knocked") {
                            u.knocked = Some(num("knocked", 1.));
                        }
                        if a.contains_key("levit") {
                            u.no_levitation = num("levit", 1.) <= 0.;
                        }
                        u.speed = num("speed", u.speed);
                        u.accel = num("accel", u.accel);
                        u.run = num("run", u.run);
                        if a.contains_key("jump") {
                            u.jump = Some(num("jump", 15.));
                        }
                    }
                    b"un" => {
                        u.burst_ticks = num("och", f64::from(u.burst_ticks)) as u16;
                        u.walker |= num("walker", 0.) > 0.;
                        u.sight = num("dist", u.sight);
                        u.attack_range = num("attr", u.attack_range);
                        if a.contains_key("shootch") {
                            u.shoot_chance = Some(num("shootch", 0.).clamp(0., 1.));
                        }
                    }
                    b"w" if !id.is_empty() && !a.contains_key("f") => {
                        u.weapons
                            .push((id.to_owned(), num("ch", 1.), num("dif", 0.) as u32));
                    }
                    b"vis" if a.contains_key("vclass") => u.sheet.symbol = a["vclass"].clone(),
                    b"vis" if a.contains_key("blit") => {
                        let s = &mut u.sheet;
                        s.symbol = a["blit"].clone();
                        s.width = num("sprX", 120.) as u32;
                        s.height = num("sprY", s.width as f64) as u32;
                        s.dx = num("sprDX", s.width as f64 / 2.) as u32;
                        s.dy = num("sprDY", s.height as f64 - 10.) as u32;
                    }
                    b"blit" if id == "walk" => {
                        u.sheet.walk = (num("ff", 0.) as u32, num("len", 1.) as u32)
                    }
                    b"blit" if id == "die" => {
                        u.sheet.death = (num("y", 0.) as u32, num("len", 1.) as u32)
                    }
                    _ => {}
                }
            }
            Event::End(e) if e.name().as_ref() == b"unit" => {
                if let Some((id, mut u)) = current.take() {
                    // UnitRaider derives running speed before applying the walker override.
                    if id.starts_with("raider") || id.starts_with("slaver") {
                        u.run = u.speed * 2.;
                        if u.walker {
                            u.speed = 2.5;
                        }
                    }
                    units.insert(id, u);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(units)
}

pub fn placement(
    e: &BytesStart<'_>,
    m: &Materials,
    mirror: bool,
    index: usize,
) -> Result<Option<EnemySpawn>> {
    let a = attributes(e)?;
    let get = |k: &str| a.get(k).map(String::as_str).unwrap_or_default();
    let kind = get("id");
    let variant = match kind {
        "alicorn" => match get("tr") {
            "2" => "alicorn2".into(),
            "3" => "alicorn3".into(),
            _ => "alicorn1".into(),
        },
        "turret" => "turret0".into(),
        "armturret" => "turret3".into(),
        "bloat" | "raider" | "slaver" => format!(
            "{kind}{}",
            get("tr")
                .parse::<u32>()
                .unwrap_or(u32::from(kind != "bloat"))
        ),
        "bossraider" | "rat" | "tarakan" | "molerat" | "bloodwing" | "ebloat" => kind.to_owned(),
        _ => return Ok(None),
    };
    if !m.enemies.contains_key(&variant) {
        return Ok(None);
    }
    let (x, y) = (get("x").parse::<usize>()?, get("y").parse::<usize>()?);
    if x >= WIDTH || y >= HEIGHT {
        return Ok(None);
    }
    let x = if mirror { WIDTH - 1 - x } else { x };
    Ok(Some(EnemySpawn {
        index,
        quest_items: Vec::new(),
        faction: get("fraction").parse().ok(),
        trigger: get("trig").into(),
        no_drop: get("nodrop") == "1",
        kind: match kind {
            "bossraider" | "slaver" => "raider",
            "armturret" => "turret",
            _ => kind,
        }
        .into(),
        variant,
        x: (x as f64 + 0.5) * CELL,
        y: (y as f64 + 1.) * CELL,
        hp_scale: get("multhp").parse().unwrap_or(1.),
        turn: get("turn").parse::<f64>().unwrap_or(0.) * if mirror { -1. } else { 1. },
        ai: get("ai").into(),
        weapon: match (kind, get("weap"), get("tr")) {
            ("turret" | "armturret", "", tr) if !tr.is_empty() => format!("turret{tr}"),
            (_, weapon, _) => weapon.into(),
        },
        actions: m.scripts.get(get("scr")).cloned().unwrap_or_default(),
    }))
}
