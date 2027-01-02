use super::Result;
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use remains_data::{PlayerStats, Tile};
use std::collections::HashMap;

use remains_data::classes::{Form, Tile as RoomTile};

#[derive(Default, Debug)]
pub struct Magazine {
    pub noise: Option<f64>,
    pub effect: super::AttackEffect,
    pub pellets: u16,
    pub spread: f64,
    pub reload: u16,
    pub rounds_per_shot: u32,
    pub destroy: f64,
    pub reach: f64,
    /// First phis.@massa, normalized as in Weapon.getPhisParam. Independent of inventory mass.
    pub handling_mass: Option<f64>,
    pub magic: f64,
    pub mana: f64,
    pub ammo: String,
    pub capacity: u32,
    pub damage: f64,
    pub knock: f64,
    pub rapid: u16,
    pub automatic: bool,
    pub recharge: u16,
    pub speed: f64,
    pub skill: i32,
    pub level: i32,
    pub kind: i32,
    pub hp: f64,
}

#[derive(Debug)]
pub struct Cartridge {
    pub damage_kind: Option<u8>,
    pub base: String,
    pub damage: f64,
    pub knock: f64,
    pub pierce: f64,
    pub armor: f64,
}

/// PipBuck weapon characteristics from AllData `<weapon>` definitions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeaponStats {
    pub id: String,
    pub tip: i32,
    pub mtip: i32,
    pub skill: i32,
    pub level: i32,
    pub pers_level: i32,
    pub lvl_no_use: bool,
    pub perk: String,
    pub sats_que: i32,
    pub sats_cons: f64,
    pub no_sats: bool,
    pub damage: f64,
    pub damage_expl: f64,
    pub rapid: f64,
    pub pierce: f64,
    pub crit_ch: f64,
    pub crit_mult: f64,
    pub crit_dam_plus: f64,
    pub tip_damage: i32,
    pub precision: f64,
    pub destroy: f64,
    pub kol: f64,
    pub expl_kol: i32,
    pub holder: i32,
    pub rashod: f64,
    pub reload: f64,
    pub recharg: i32,
    pub mana: f64,
    pub magic: f64,
    pub mass: f64,
    pub ammo: String,
}

#[derive(Default)]
pub struct Materials {
    pub raider_sprites: HashMap<String, u32>,
    pub cartridges: HashMap<String, Cartridge>,
    pub campaign: super::CampaignData,
    pub enemies: HashMap<String, super::EnemySpec>,
    pub pickups: HashMap<String, Vec<remains_data::RoomAction>>,
    pub scripts: HashMap<String, Vec<remains_data::RoomAction>>,
    pub spells: HashMap<String, Magazine>,
    pub ui: Option<std::sync::Arc<crate::player::ui_skins::UiSkins>>,
    pub english_text: Option<String>,
    pub all_data: Option<String>,
    pub weapon_stats: HashMap<String, Vec<WeaponStats>>,
    /// Raw AllData object attributes by id (e.g. chest lock=1.5 lockch=0.85).
    /// Placement attributes override these defaults.
    pub(crate) definitions: HashMap<String, HashMap<String, String>>,
    pub melee: HashMap<String, Magazine>,
    pub magazines: HashMap<String, Magazine>,
    pub enemy_weapons: HashMap<String, Magazine>,
    pub explosives: HashMap<String, Magazine>,
    pub(crate) loot_labels: HashMap<String, String>,
    pub prices: HashMap<String, (f64, f64)>,
    pub pistols: std::collections::HashSet<String>,
    pub progression: Vec<ProgressionRule>,
    pub gear: HashMap<String, GearBonus>,
    pub skills: Vec<Skill>,
    pub perks: Vec<Perk>,
    pub organ_kits: Vec<(String, u32, f64)>,
    /// Invent.itemsId follows AllData declaration order, not inventory sorting.
    pub quick_items: Vec<String>,
    pub item_ids: std::collections::HashSet<String>,
    pub ammo_mass: HashMap<String, f64>,
    pub(crate) spikes: HashMap<String, (bool, f64, f64)>,
    pub cover: HashMap<String, u8>,
    pub boxes: HashMap<String, remains_data::BoxSpec>,
    pub player_stats: PlayerStats,
    pub(crate) recessed: Vec<char>,
    pub(crate) textures: HashMap<(bool, char), String>,
    scenery: HashMap<String, HashMap<String, String>>,
    bases: HashMap<String, Form>,
    overlays: HashMap<String, Form>,
}

fn player_stats(xml: &str) -> Result<PlayerStats> {
    fn value(node: &BytesStart<'_>, key: &str) -> Result<f64> {
        let v: f64 = node
            .try_get_attribute(key)?
            .ok_or_else(|| format!("littlepip missing {key}"))?
            .unescape_value()?
            .parse()?;
        if !v.is_finite() || v <= 0. {
            return Err(format!("invalid littlepip {key}").into());
        }
        Ok(v)
    }
    let mut reader = Reader::from_str(xml);
    let mut player = false;
    let (mut size, mut movement, mut hp) = (None, None, None);
    loop {
        match reader.read_event()? {
            Event::Start(n) if n.name().as_ref() == b"unit" => {
                player = n
                    .try_get_attribute("id")?
                    .is_some_and(|a| a.value.as_ref() == b"littlepip");
            }
            Event::Empty(n) | Event::Start(n) if player => match n.name().as_ref() {
                b"phis" => size = Some((value(&n, "sX")?, value(&n, "sY")?, value(&n, "massa")?)),
                b"move" => movement = Some((value(&n, "speed")?, value(&n, "accel")?)),
                b"comb" => hp = Some(value(&n, "hp")?),
                _ => {}
            },
            Event::End(n) if player && n.name().as_ref() == b"unit" => break,
            Event::Eof => return Err("missing unit littlepip".into()),
            _ => {}
        }
    }
    let (width, height, mass) = size.ok_or("missing littlepip phis")?;
    let (speed, accel) = movement.ok_or("missing littlepip move")?;
    Ok(PlayerStats {
        width,
        height,
        mass,
        speed,
        accel,
        hp: hp.ok_or("missing littlepip comb")?,
    })
}

impl Materials {
    pub fn from_swf(bytes: &[u8]) -> Result<Self> {
        let xml = super::abc::all_data(bytes)?;
        let mut result = Self::from_xml(xml)?;
        result.player_stats = player_stats(xml)?;
        result.enemies = super::enemies::definitions(xml)?;
        let mut campaign = super::CampaignData::from_swf(bytes)?;
        result.scripts = std::mem::take(&mut campaign.scripts);
        result.pickups = std::mem::take(&mut campaign.pickups);
        result.campaign = campaign;
        result.all_data = Some(xml.to_owned());
        Ok(result)
    }

    // @as3 ported fe.loc.Form.setForms | Index full material definitions by layer and id.
    fn from_xml(xml: &str) -> Result<Self> {
        let mut result = Self::default();
        let mut reader = Reader::from_str(xml);
        let mut depth = 0;
        let mut material = None;
        let mut weapon = None;
        let mut current_perk = None;
        let mut gear = None;
        let mut source = None;

        loop {
            let event = reader.read_event()?;
            match &event {
                Event::Start(node) | Event::Empty(node)
                    if depth == 1 && matches!(node.name().as_ref(), b"skill" | b"perk") =>
                {
                    let a = super::attributes(node)?;
                    let id = a["id"].clone();
                    source = matches!(event, Event::Start(_))
                        .then(|| (id.clone(), node.name().as_ref() == b"perk"));
                    if node.name().as_ref() == b"skill" {
                        result.skills.push(Skill {
                            id,
                            sort: a["sort"].parse()?,
                            post: a.get("post").is_some_and(|v| v == "1"),
                        });
                    } else {
                        current_perk =
                            matches!(event, Event::Start(_)).then_some(result.perks.len());
                        result.perks.push(Perk {
                            id,
                            selectable: a["tip"] == "1",
                            cap: a.get("lvl").map(|v| v.parse()).transpose()?.unwrap_or(1),
                            requirements: Vec::new(),
                        });
                    }
                }
                Event::End(node) if depth == 2 && node.name().as_ref() == b"item" => gear = None,
                Event::Start(node) | Event::Empty(node)
                    if depth == 2 && node.name().as_ref() == b"sk" && gear.is_some() =>
                {
                    let a = super::attributes(node)?;
                    let value: f64 = a
                        .get("v1")
                        .or_else(|| a.get("vd"))
                        .map(|v| v.parse())
                        .transpose()?
                        .unwrap_or_default();
                    let mut bonus = GearBonus::default();
                    match a["id"].as_str() {
                        "maxm2" => bonus.ammo = value,
                        "maxOd" => bonus.ap = value,
                        "lockPick" => bonus.pick = value as i32,
                        "hacker" => bonus.hack = value as i32,
                        "possLockPick" => bonus.can_pick = value > 0.,
                        "upChance" => bonus.up = value > 0.,
                        _ => {}
                    }
                    if bonus != GearBonus::default() {
                        *result.gear.entry(gear.clone().unwrap()).or_default() += bonus;
                    }
                }
                Event::End(node) if matches!(node.name().as_ref(), b"skill" | b"perk") => {
                    source = None;
                    current_perk = None;
                }
                Event::Start(node) | Event::Empty(node)
                    if depth == 2 && node.name().as_ref() == b"sk" && source.is_some() =>
                {
                    let (id, perk) = source.as_ref().unwrap();
                    let a = super::attributes(node)?;
                    if let Some(rule) = ProgressionRule::parse(id, *perk, &a)? {
                        result.progression.push(rule);
                    }
                }
                Event::Start(node) | Event::Empty(node)
                    if depth == 2 && node.name().as_ref() == b"req" && current_perk.is_some() =>
                {
                    let a = super::attributes(node)?;
                    result.perks[current_perk.unwrap()]
                        .requirements
                        .push(Requirement {
                            id: a["id"].clone(),
                            level: a.get("lvl").map(|v| v.parse()).transpose()?.unwrap_or(1),
                            step: a.get("dlvl").map(|v| v.parse()).transpose()?.unwrap_or(0),
                        });
                }
                Event::Start(node) | Event::Empty(node)
                    if depth == 1 && node.name().as_ref() == b"armor" =>
                {
                    let a = super::attributes(node)?;
                    if let (Some(id), Some(price)) = (a.get("id"), a.get("price"))
                        && !a.contains_key("norep")
                    {
                        result.prices.insert(id.clone(), (price.parse()?, 0.));
                    }
                }
                Event::Start(node) if depth == 1 && node.name().as_ref() == b"weapon" => {
                    let mut attrs = super::attributes(node)?;
                    let value = |k: &str| {
                        attrs
                            .get(k)
                            .map(|s| s.parse::<i32>())
                            .transpose()
                            .map(|v| v.unwrap_or_default())
                    };
                    let spec = Magazine {
                        effect: super::AttackEffect {
                            sticky: value("throwtip")? == 2,
                            proximity: if value("throwtip")? == 1 { 100. } else { 0. },
                            ..Default::default()
                        },
                        skill: value("skill")?,
                        level: value("lvl")?,
                        kind: value("tip")?,
                        ..Default::default()
                    };
                    if attrs.get("perk").is_some_and(|v| v == "pistol")
                        && let Some(id) = attrs.get("id")
                    {
                        result.pistols.insert(id.clone());
                    }
                    weapon = attrs.remove("id").map(|id| (id, spec));
                }
                Event::End(node) if depth == 2 && node.name().as_ref() == b"weapon" => {
                    if let Some((id, spec)) = weapon.take() {
                        if spec.kind == 5 && spec.magic > 0. && spec.speed > 0. && spec.damage > 0.
                        {
                            result.spells.insert(id, spec);
                        } else if spec.kind == 4 && spec.effect.fuse > 0 && spec.effect.blast > 0. {
                            result.explosives.insert(id, spec);
                        } else if spec.kind == 1 && spec.damage > 0. && spec.hp > 0. {
                            result.melee.insert(id, spec);
                        } else if spec.capacity > 0 && spec.hp > 0. && !spec.ammo.is_empty() {
                            result.magazines.insert(id, spec);
                        } else if spec.kind == 0 && spec.speed > 0. && spec.damage > 0. {
                            result.enemy_weapons.insert(id, spec);
                        }
                    }
                }
                Event::Start(node) | Event::Empty(node)
                    if depth == 1 && node.name().as_ref() == b"item" =>
                {
                    let mut a = super::attributes(node)?;
                    if let Some(id) = a.get("id") {
                        gear = matches!(event, Event::Start(_)).then(|| id.clone());
                        result.item_ids.insert(id.clone());
                        if a.get("heal").is_some_and(|v| v == "organ") {
                            result.organ_kits.push((
                                id.clone(),
                                a.get("minmed").map(|v| v.parse()).transpose()?.unwrap_or(0),
                                a["horgan"].parse()?,
                            ));
                        }
                        if a.get("us").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) >= 2 {
                            result.quick_items.push(id.clone());
                        }
                        let price =
                            |key: &str| a.get(key).and_then(|v| v.parse().ok()).unwrap_or(0.);
                        result
                            .prices
                            .insert(id.clone(), (price("price"), price("sell")));
                        if let Some(label) = a
                            .get("base")
                            .filter(|s| !s.is_empty())
                            .or_else(|| a.get("tip"))
                        {
                            result.loot_labels.insert(id.clone(), label.clone());
                        }
                    }
                    if a.get("tip").is_some_and(|s| s == "a")
                        && let Some(id) = a.remove("id")
                    {
                        let number = |name: &str, fallback| {
                            a.get(name).and_then(|v| v.parse().ok()).unwrap_or(fallback)
                        };
                        result.cartridges.insert(
                            id.clone(),
                            Cartridge {
                                damage_kind: a.get("tipdam").and_then(|v| v.parse().ok()),
                                base: a.get("base").unwrap_or(&id).clone(),
                                damage: number("damage", 1.),
                                knock: number("knock", 1.),
                                pierce: number("pier", 0.),
                                armor: number("armor", 1.),
                            },
                        );
                        result
                            .ammo_mass
                            .insert(id, a.get("m").map(|m| m.parse()).transpose()?.unwrap_or(0.));
                    }
                }
                Event::Start(node) | Event::Empty(node) if depth == 2 && weapon.is_some() => {
                    let (id, spec) = weapon.as_mut().unwrap();
                    if node.name().as_ref() == b"vis"
                        && let Some(attr) = node.try_get_attribute("loot")?
                    {
                        result
                            .loot_labels
                            .insert(id.clone(), attr.unescape_value()?.into_owned());
                    }
                    match node.name().as_ref() {
                        b"com" => {
                            if let Some(attr) = node.try_get_attribute("price")? {
                                result
                                    .prices
                                    .entry(id.clone())
                                    .or_insert((attr.unescape_value()?.parse()?, 0.));
                            }
                        }
                        b"dop" => {
                            let a = super::attributes(node)?;
                            let amount = a.get("damage").and_then(|v| v.parse().ok()).unwrap_or(0.);
                            match a.get("effect").map(String::as_str) {
                                Some("poison") => spec.effect.poison = amount,
                                Some("cut") => spec.effect.cut = amount,
                                _ => continue,
                            }
                            spec.effect.chance =
                                a.get("ch").and_then(|v| v.parse().ok()).unwrap_or(1.);
                        }
                        b"ammo" => {
                            if let Some(v) = node.try_get_attribute("rashod")? {
                                spec.rounds_per_shot = v.unescape_value()?.parse().unwrap_or(1);
                            }
                            if let Some(v) = node.try_get_attribute("reload")? {
                                spec.reload = v.unescape_value()?.parse().unwrap_or_default();
                            }
                            if spec.kind == 5 && spec.magic == 0. {
                                for (name, target) in
                                    [("magic", &mut spec.magic), ("mana", &mut spec.mana)]
                                {
                                    if let Some(v) = node.try_get_attribute(name)? {
                                        *target = v.unescape_value()?.parse().unwrap_or_default();
                                    }
                                }
                            }
                            if let Some(v) = node.try_get_attribute("holder")? {
                                spec.capacity = v.unescape_value()?.parse()?;
                            }
                            if let Some(v) = node.try_get_attribute("recharg")? {
                                spec.recharge = v.unescape_value()?.parse()?;
                            }
                        }
                        b"vis" => {
                            if let Some(v) = node.try_get_attribute("tipdec")? {
                                spec.effect.tip_decal =
                                    v.unescape_value()?.parse().unwrap_or_default();
                            }
                        }
                        b"snd" if spec.noise.is_none() => {
                            spec.noise = Some(
                                super::attributes(node)?
                                    .get("noise")
                                    .and_then(|v| v.parse().ok())
                                    .unwrap_or(0.),
                            );
                        }
                        b"phis" => {
                            if spec.handling_mass.is_none() {
                                spec.spread = super::attributes(node)?
                                    .get("deviation")
                                    .and_then(|v| v.parse().ok())
                                    .unwrap_or(0.);
                                let raw = node
                                    .try_get_attribute("massa")?
                                    .and_then(|v| v.unescape_value().ok()?.parse::<f64>().ok())
                                    .unwrap_or_default();
                                spec.handling_mass = Some(raw.max(0.) / 50.);
                            }
                            if spec.kind == 4 {
                                spec.effect.on_contact = node.try_get_attribute("bumc")?.is_some();
                                spec.effect.gravity = 1.;
                            }
                            if let Some(v) = node.try_get_attribute("grav")? {
                                spec.effect.gravity =
                                    v.unescape_value()?.parse().unwrap_or_default();
                            }
                            if let Some(v) = node.try_get_attribute("long")? {
                                spec.reach = v.unescape_value()?.parse().unwrap_or_default();
                            }
                            if let Some(v) = node.try_get_attribute("speed")? {
                                spec.speed = v.unescape_value()?.parse().unwrap_or_default();
                            }
                        }
                        b"char" if spec.hp == 0. && (spec.kind != 5 || spec.damage == 0.) => {
                            let a = super::attributes(node)?;
                            if spec.kind == 4 {
                                spec.effect.fuse = a
                                    .get("time")
                                    .and_then(|v| v.parse().ok())
                                    .unwrap_or_default();
                                if spec.effect.proximity > 0. {
                                    spec.effect.proximity =
                                        a.get("sens").and_then(|v| v.parse().ok()).unwrap_or(100.);
                                }
                            }
                            spec.effect.radius = a
                                .get("expl")
                                .and_then(|v| v.parse().ok())
                                .unwrap_or_default();
                            spec.effect.blast = a
                                .get("damexpl")
                                .and_then(|v| v.parse().ok())
                                .unwrap_or_default();
                            spec.effect.destruction = a.get("destroy").and_then(|v| v.parse().ok());
                            spec.effect.kind =
                                a.get("tipdam").and_then(|v| v.parse().ok()).unwrap_or(0);
                            spec.pellets = a.get("kol").and_then(|v| v.parse().ok()).unwrap_or(1);
                            if let Some(v) = node.try_get_attribute("knock")? {
                                spec.knock = v.unescape_value()?.parse().unwrap_or_default();
                            }
                            if let Some(v) = node.try_get_attribute("damage")? {
                                spec.damage = v.unescape_value()?.parse().unwrap_or_default();
                            }
                            if let Some(v) = node.try_get_attribute("destroy")? {
                                spec.destroy = v.unescape_value()?.parse().unwrap_or_default();
                            }
                            spec.rapid = node
                                .try_get_attribute("rapid")?
                                .and_then(|v| v.unescape_value().ok()?.parse().ok())
                                .unwrap_or(5);
                            spec.automatic = a.get("auto").map_or(spec.rapid <= 6, |v| v != "0");

                            if let Some(v) = node.try_get_attribute("maxhp")? {
                                spec.hp = v.unescape_value()?.parse()?;
                            }
                        }
                        b"a" if spec.ammo.is_empty() && matches!(event, Event::Start(_)) => {
                            spec.ammo = reader.read_text(node.name())?.trim().to_owned();
                            continue;
                        }
                        _ => (),
                    }
                }
                Event::Start(node) | Event::Empty(node)
                    if depth == 1 && matches!(node.name().as_ref(), b"back" | b"obj") =>
                {
                    let mut attrs = HashMap::new();
                    for a in node.attributes() {
                        let a = a?;
                        attrs.insert(
                            std::str::from_utf8(a.key.as_ref())?.to_owned(),
                            a.unescape_value()?.into_owned(),
                        );
                    }
                    if let Some(id) = attrs.remove("id") {
                        if node.name().as_ref() == b"back" {
                            result.scenery.insert(id, attrs);
                        } else {
                            if attrs.get("tip").is_some_and(|s| s == "trap") {
                                result.spikes.insert(
                                    id.clone(),
                                    (
                                        attrs.get("att").is_some_and(|s| s == "2"),
                                        attrs
                                            .get("damage")
                                            .and_then(|v| v.parse().ok())
                                            .unwrap_or_default(),
                                        attrs.get("sY").and_then(|v| v.parse().ok()).unwrap_or(40.),
                                    ),
                                );
                            } else if let Some(spec) = crate::objects::definition(&id, &attrs)? {
                                if let Some(value) = attrs.get("lurk") {
                                    result.cover.insert(id.clone(), value.parse()?);
                                }
                                result.boxes.insert(id.clone(), spec);
                            }
                            result.definitions.insert(id, attrs);
                        }
                    }
                }
                Event::Start(node) | Event::Empty(node)
                    if depth == 1 && node.name().as_ref() == b"mat" =>
                {
                    let f = Form::new(Some(&super::attributes(node)?));
                    let key =
                        f.id.clone()
                            .filter(|s| !s.is_empty())
                            .ok_or("Missing mat.id")?;
                    material = if f.tip == 1 || f.tip == 2 || f.tip == 4 {
                        key.chars().next().map(|id| (f.tip == 2, id))
                    } else {
                        None
                    };
                    let map = if f.tip == 1 {
                        &mut result.bases
                    } else {
                        &mut result.overlays
                    };
                    map.insert(key, f);
                }
                Event::Start(node) | Event::Empty(node)
                    if depth == 2 && node.name().as_ref() == b"main" =>
                {
                    if let (Some(key), Some(tex)) = (material, node.try_get_attribute("tex")?) {
                        result
                            .textures
                            .insert(key, tex.unescape_value()?.into_owned());
                    }
                }
                Event::Empty(node) | Event::Start(node)
                    if depth == 2 && node.name().as_ref() == b"filter" =>
                {
                    if let Some((true, id)) = material
                        && node
                            .try_get_attribute("f")?
                            .is_some_and(|f| f.value.as_ref() == b"dyrka")
                    {
                        result.recessed.push(id);
                    }
                }
                Event::End(node) if depth == 2 && node.name().as_ref() == b"mat" => material = None,
                Event::Eof => break,
                _ => (),
            }
            match event {
                Event::Start(_) => depth += 1,
                Event::End(_) => depth -= 1,
                _ => (),
            }
        }
        if result.bases.is_empty() || result.overlays.is_empty() {
            return Err("Неполная таблица mat".into());
        }
        result.weapon_stats = parse_weapon_stats(xml)?;
        result.skills.sort_by_key(|s| s.sort);
        Ok(result)
    }

    // @as3 partial fe.graph.BackObj.BackObj | XML positions, layer, scale, opacity and fixed frame. No randomized mirroring or light switches.
    pub(super) fn decoration(
        &self,
        node: &BytesStart<'_>,
        mirror: bool,
    ) -> Result<remains_data::Decoration> {
        let id = node
            .try_get_attribute("id")?
            .ok_or("Missing back.id")?
            .unescape_value()?
            .into_owned();
        let def = self.scenery.get(&id);
        let attr = |key: &str| def.and_then(|a| a.get(key)).map(String::as_str);
        let number = |key: &str, fallback: f32| -> Result<f32> {
            Ok(match node.try_get_attribute(key)? {
                Some(a) => a.unescape_value()?.parse()?,
                None => fallback,
            })
        };
        let x = number("x", 0.)?;
        let flip = mirror && attr("mirr") == Some("1");
        let width = number("w", attr("x2").and_then(|v| v.parse().ok()).unwrap_or(1.))?;
        let x = if mirror {
            remains_data::WIDTH as f32 - x - if flip { 0. } else { width }
        } else {
            x
        };
        Ok(remains_data::Decoration {
            symbol: format!("back_{}_t", attr("tid").unwrap_or(&id)),
            frame: (number("fr", attr("fr").and_then(|v| v.parse().ok()).unwrap_or(1.))? as usize)
                .saturating_sub(1),
            layer: attr("s").and_then(|v| v.parse().ok()).unwrap_or(0),
            x: x * 40.,
            y: number("y", 0.)? * 40.,
            sx: number("w", 1.)? * if flip { -1. } else { 1. },
            sy: number("h", 1.)?,
            alpha: number(
                "a",
                attr("alpha").and_then(|v| v.parse().ok()).unwrap_or(1.),
            )?
            .clamp(0., 1.),
        })
    }

    pub fn count(&self) -> usize {
        self.bases.len() + self.overlays.len()
    }

    // @as3 partial fe.loc.Tile.dec | Tile codes and mirror variants.
    pub fn decode(&self, code: &str, mirror: bool) -> Result<Tile> {
        let t = self.decode_cell(code, mirror, 0, 0)?;
        Ok(Tile {
            front: t.front.and_then(|s| s.chars().next()),
            back: t.back.and_then(|s| s.chars().next()),
            sprites: [t.vid.try_into()?, t.vid2.try_into()?],
            rear: [t.fRear, t.vRear, t.v2Rear],
            material: t.mat.try_into()?,
            hp: t.hp.try_into()?,
            threshold: t.thre.try_into()?,
            indestructible: t.indestruct,
            lurk: t.lurk.try_into()?,
            phis: t.phis.try_into()?,
            opacity_override: None,
            shelf: t.shelf,
            slope: t.diagon.try_into()?,
            stair: t.stair.try_into()?,
            water: t.water != 0,
            quarter: t.zForm.try_into()?,
        })
    }

    pub fn decode_cell(&self, code: &str, mirror: bool, x: i32, y: i32) -> Result<RoomTile> {
        let mut t = RoomTile::new(x, y);
        let mut symbols = code.chars();
        let mut buf = [0; 4];
        if let Some(c) = symbols.next()
            && c > '@'
            && c != '_'
        {
            let base = self
                .bases
                .get(&*c.encode_utf8(&mut buf))
                .ok_or_else(|| format!("Неизвестная основа {c}"))?;
            t.apply_form(Some(base));
        }
        for c in symbols {
            match c {
                '*' => t.water = 1,
                ',' => t.set_quarter(1),
                ';' => t.set_quarter(2),
                ':' => t.set_quarter(3),
                _ => {
                    let mut f = self
                        .overlays
                        .get(&*c.encode_utf8(&mut buf))
                        .ok_or_else(|| format!("Неизвестный слой {c}"))?;
                    if mirror && let Some(id) = &f.idMirror {
                        f = self
                            .overlays
                            .get(id)
                            .ok_or_else(|| format!("Нет отражения {id}"))?;
                    }
                    t.apply_form(Some(f));
                }
            }
        }
        if t.zForm == 0 && t.zad.as_ref().is_some_and(|s| !s.is_empty()) {
            t.back = t.zad.clone();
        }
        Ok(t)
    }

    /// Resolve a weapon definition by id, including optional `^variant` suffix.
    pub fn weapon(&self, id: &str) -> Option<&WeaponStats> {
        let (base, variant) = match id.rsplit_once('^') {
            Some((base, n)) => match n.parse::<usize>() {
                Ok(v) => (base, v),
                Err(_) => (id, 0),
            },
            None => (id, 0),
        };
        let list = self.weapon_stats.get(base)?;
        list.get(variant).or_else(|| list.first())
    }
}

#[derive(Default)]
struct WeaponBuild {
    id: String,
    tip: i32,
    mtip: i32,
    skill: i32,
    lvl: i32,
    pers_lvl: i32,
    perk: String,
    throw_tip: i32,
    sats_que: i32,
    sats_cons: f64,
    no_sats: bool,
    ammo: String,
    chars: Vec<HashMap<String, String>>,
    ammos: Vec<HashMap<String, String>>,
    phis: Vec<HashMap<String, String>>,
}

fn parse_weapon_stats(xml: &str) -> Result<HashMap<String, Vec<WeaponStats>>> {
    let mut reader = Reader::from_str(xml);
    let mut depth = 0;
    let mut current: Option<WeaponBuild> = None;
    let mut result = HashMap::new();
    loop {
        let event = reader.read_event()?;
        match &event {
            Event::Start(node) | Event::Empty(node)
                if depth == 1 && node.name().as_ref() == b"weapon" =>
            {
                let a = super::attributes(node)?;
                let num = |k: &str, d: f64| a.get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
                let empty = matches!(event, Event::Empty(_));
                current = Some(WeaponBuild {
                    id: a.get("id").cloned().unwrap_or_default(),
                    tip: num("tip", 0.) as i32,
                    mtip: num("mtip", 0.) as i32,
                    skill: num("skill", 0.) as i32,
                    lvl: num("lvl", 0.) as i32,
                    pers_lvl: num("perslvl", 0.) as i32,
                    perk: a.get("perk").cloned().unwrap_or_default(),
                    throw_tip: num("throwtip", 0.) as i32,
                    sats_que: 1,
                    sats_cons: 10.,
                    ..Default::default()
                });
                if empty && let Some(b) = current.take() {
                    push_weapon(&mut result, b);
                }
            }
            Event::Start(node) | Event::Empty(node) if depth == 2 && current.is_some() => {
                let b = current.as_mut().unwrap();
                let name = node.name();
                match name.as_ref() {
                    b"char" => b.chars.push(super::attributes(node)?),
                    b"ammo" => b.ammos.push(super::attributes(node)?),
                    b"phis" => b.phis.push(super::attributes(node)?),
                    b"sats" => {
                        let a = super::attributes(node)?;
                        if let Some(v) = a.get("que").and_then(|v| v.parse().ok()) {
                            b.sats_que = v;
                        }
                        if let Some(v) = a.get("cons").and_then(|v| v.parse().ok()) {
                            b.sats_cons = v;
                        }
                        if a.get("no").is_some_and(|v| !v.is_empty()) {
                            b.no_sats = true;
                        }
                    }
                    b"a" if matches!(event, Event::Start(_)) => {
                        b.ammo = reader.read_text(name)?.trim().to_owned();
                        continue;
                    }
                    _ => {}
                }
            }
            Event::End(node) if depth == 2 && node.name().as_ref() == b"weapon" => {
                if let Some(b) = current.take() {
                    push_weapon(&mut result, b);
                }
            }
            Event::Eof => break,
            _ => {}
        }
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }
    }
    Ok(result)
}

fn push_weapon(out: &mut HashMap<String, Vec<WeaponStats>>, b: WeaponBuild) {
    if b.id.is_empty() {
        return;
    }
    let mut variants = vec![weapon_variant(&b, 0)];
    if b.chars.len() > 1 {
        variants.push(weapon_variant(&b, 1));
    }
    out.insert(b.id.clone(), variants);
}

fn weapon_variant(b: &WeaponBuild, variant: usize) -> WeaponStats {
    let mut st = WeaponStats {
        id: b.id.clone(),
        tip: b.tip,
        mtip: b.mtip,
        skill: b.skill,
        level: b.lvl,
        pers_level: b.pers_lvl,
        perk: b.perk.clone(),
        sats_que: b.sats_que,
        sats_cons: b.sats_cons,
        no_sats: b.no_sats,
        rapid: 5.,
        crit_ch: 0.1,
        destroy: 10.,
        kol: 1.,
        rashod: 1.,
        mana: 100.,
        magic: 100.,
        mass: 1.,
        ammo: b.ammo.clone(),
        ..Default::default()
    };
    for index in if variant == 0 {
        vec![0]
    } else {
        vec![0, variant]
    } {
        apply_char(&mut st, b.chars.get(index));
        apply_ammo(&mut st, b.ammos.get(index));
        apply_phis(&mut st, b.phis.get(index));
    }
    if st.tip == 4 {
        st.holder = 1;
        st.ammo = st.id.clone();
        if b.throw_tip > 0 {
            st.lvl_no_use = true;
        }
    }
    st
}

fn attr_num(a: &HashMap<String, String>, key: &str) -> Option<f64> {
    a.get(key).and_then(|v| v.parse().ok())
}

fn apply_char(st: &mut WeaponStats, a: Option<&HashMap<String, String>>) {
    let Some(a) = a else { return };
    if let Some(v) = attr_num(a, "damage") {
        st.damage = v;
    }
    if let Some(v) = attr_num(a, "damexpl") {
        st.damage_expl = v;
    }
    if let Some(v) = attr_num(a, "rapid") {
        st.rapid = v;
    }
    if let Some(v) = attr_num(a, "pier") {
        st.pierce = v;
    }
    if let Some(v) = attr_num(a, "crit") {
        st.crit_ch = 0.1 * v;
        st.crit_mult = v - 1.;
    }
    if let Some(v) = attr_num(a, "critdam") {
        st.crit_dam_plus = v;
    }
    if let Some(v) = attr_num(a, "tipdam") {
        st.tip_damage = v as i32;
    }
    if let Some(v) = attr_num(a, "prec") {
        st.precision = v * 40.;
    }
    if let Some(v) = attr_num(a, "destroy") {
        st.destroy = v;
    }
    if let Some(v) = attr_num(a, "kol") {
        st.kol = v;
    }
    if let Some(v) = attr_num(a, "explkol") {
        st.expl_kol = v as i32;
    }
}

fn apply_ammo(st: &mut WeaponStats, a: Option<&HashMap<String, String>>) {
    let Some(a) = a else { return };
    if let Some(v) = attr_num(a, "holder") {
        st.holder = v as i32;
    }
    if let Some(v) = attr_num(a, "rashod") {
        st.rashod = v;
    }
    if let Some(v) = attr_num(a, "reload") {
        st.reload = v;
    }
    if let Some(v) = attr_num(a, "recharg") {
        st.recharg = v as i32;
    }
    if let Some(v) = attr_num(a, "mana") {
        st.mana = v;
    }
    if let Some(v) = attr_num(a, "magic") {
        st.magic = v;
    }
}

fn apply_phis(st: &mut WeaponStats, a: Option<&HashMap<String, String>>) {
    let Some(a) = a else { return };
    if let Some(v) = attr_num(a, "m") {
        st.mass = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn player_data() {
        let xml = "<all><unit id='npc'><move speed='99'/></unit><unit id='littlepip'><phis sX='50' sY='70' massa='50'/><move speed='7' accel='3.5'/><comb hp='40'/></unit></all>";
        assert_eq!(player_stats(xml).unwrap(), PlayerStats::default());
        assert!(player_stats(&xml.replace("3.5", "NaN")).is_err());
        assert!(player_stats(&xml.replace("littlepip", "npc")).is_err());
    }
    #[test]
    fn trigger_modes() {
        for (rapid, flag, expected) in [
            (6, "", true),
            (7, "", false),
            (4, "auto='0'", false),
            (8, "auto='1'", true),
        ] {
            let xml = format!(
                "<all><mat ed='1' id='C'/><mat ed='4' id='-' shelf='1'/>
                <weapon id='test' tip='2'><char maxhp='10' damage='1' rapid='{rapid}' {flag}/>
                <ammo holder='5'/><a>p32</a></weapon></all>"
            );
            let m = Materials::from_xml(&xml).unwrap();
            let spec = &m.magazines["test"];
            assert_eq!(spec.automatic, expected);
            assert_eq!(spec.rapid, rapid);
        }
    }

    #[test]
    fn layers_and_mirrors() {
        let m=Materials::from_xml("<all><mat ed='1' id='C' back='A' phis='1' hp='200'/><mat ed='2' id='C'/><mat ed='3' id='А' vid='3' m='Б' stair='1'/><mat ed='3' id='Б' vid='1' stair='-1'/><mat ed='4' id='-' shelf='1'/></all>").unwrap();
        assert_eq!(m.decode("CC", false).unwrap().back, Some('A'));
        let t = m.decode("CCА-*;", true).unwrap();
        assert_eq!(
            (t.back, t.front, t.hp, t.stair, t.sprites),
            (Some('C'), Some('-'), 200, -1, [1, 0])
        );
        assert!(t.shelf && t.water && t.phis == 1);
        assert_eq!(t.top(2), 100.);
        assert!(m.decode("_?", false).is_err());
    }
}

#[derive(Clone, Debug)]
pub struct Skill {
    pub id: String,
    pub sort: u32,
    pub post: bool,
}
impl Skill {
    pub fn cap(&self) -> u32 {
        if self.post { 100 } else { 20 }
    }
}
#[derive(Clone, Debug)]
pub struct Perk {
    pub id: String,
    pub selectable: bool,
    pub cap: u32,
    pub requirements: Vec<Requirement>,
}
#[derive(Clone, Debug)]
pub struct Requirement {
    pub id: String,
    pub level: u32,
    pub step: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GearBonus {
    pub ammo: f64,
    pub ap: f64,
    pub pick: i32,
    pub hack: i32,
    pub can_pick: bool,
    pub up: bool,
}
impl std::ops::AddAssign for GearBonus {
    fn add_assign(&mut self, rhs: Self) {
        self.ammo += rhs.ammo;
        self.ap += rhs.ap;
        self.pick += rhs.pick;
        self.hack += rhs.hack;
        self.can_pick |= rhs.can_pick;
        self.up |= rhs.up;
    }
}

#[derive(Clone, Copy, Debug)]
pub enum StatField {
    Capacity(usize),
    MaxAp,
    HpBonus,
    Healing,
    Metabolism,
    Radiation,
    OrganDamage,
    Sats,
    Pistol,
    Damage,
    Weapon(usize),
}
#[derive(Clone, Copy, Debug)]
enum Operation {
    Set,
    Add,
    Multiply,
}

#[derive(Clone, Debug)]
pub struct ProgressionRule {
    pub id: String,
    pub perk: bool,
    pub raw: bool,
    pub field: StatField,
    op: Operation,
    values: HashMap<u32, f64>,
    delta: Option<f64>,
}
impl ProgressionRule {
    fn parse(id: &str, perk: bool, a: &remains_data::classes::Attributes) -> Result<Option<Self>> {
        let field = match a["id"].as_str() {
            "maxmW" => StatField::Capacity(0),
            "maxmM" => StatField::Capacity(1),
            "maxm1" => StatField::Capacity(2),
            "maxm2" => StatField::Capacity(3),
            "maxm3" => StatField::Capacity(4),
            "maxhp" => StatField::HpBonus,
            "healMult" => StatField::Healing,
            "metaMult" => StatField::Metabolism,
            "radX" => StatField::Radiation,
            "organMultPot" => StatField::OrganDamage,
            "maxOd" => StatField::MaxAp,
            "satsMult" => StatField::Sats,
            "pistolCons" => StatField::Pistol,
            "allDamMult" => StatField::Damage,
            n if a.get("tip").is_some_and(|t| t == "weap") => StatField::Weapon(n.parse()?),
            _ => return Ok(None),
        };
        let op = match a.get("ref").map(String::as_str) {
            _ if matches!(field, StatField::Capacity(_)) => Operation::Add,
            Some("add") => Operation::Add,
            Some("mult") => Operation::Multiply,
            _ => Operation::Set,
        };
        let base = if matches!(op, Operation::Multiply) {
            1.
        } else {
            0.
        };
        let mut values = HashMap::new();
        for (k, v) in a {
            if let Some(rank) = k.strip_prefix('v').and_then(|n| n.parse::<u32>().ok()) {
                values.insert(rank, v.parse()?);
            }
        }
        values.entry(0).or_insert(base);
        Ok(Some(Self {
            id: id.to_owned(),
            perk,
            raw: a.contains_key("dop"),
            field,
            op,
            values,
            delta: a.get("vd").map(|v| v.parse()).transpose()?,
        }))
    }
    pub fn apply(&self, target: &mut f64, rank: u32) {
        let base = self.values[&0];
        let value = if rank == 0 {
            base
        } else if let Some(delta) = self.delta {
            base + f64::from(rank) * delta
        } else {
            self.values
                .get(&rank)
                .or_else(|| self.values.get(&1))
                .copied()
                .unwrap_or_default()
        };
        match self.op {
            Operation::Set => *target = value,
            Operation::Add => *target += value,
            Operation::Multiply => *target *= value,
        }
    }
}
