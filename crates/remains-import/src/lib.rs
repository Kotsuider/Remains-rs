//! Read-only base installation probe and first room preview.
use quick_xml::{Reader, events::Event};
use std::{error::Error, fs, io::Read, path::Path};

mod abc;
mod campaign;
mod plant;
pub use campaign::{CampaignData, Line};
pub use plant::{BACK_X, MAX_ROOM_ENEMIES, PLANT_X, generate_plant, paired_room};
pub use remains_data::classes::{Game, QuestSave, QuestText, Value};
mod enemies;
pub use enemies::AttackEffect;
mod materials;
pub use enemies::{EnemySpec, Sheet};
pub use remains_data::EnemySpawn;
mod objects;
pub mod player;
mod textures;
pub use materials::{
    GearBonus, Magazine, Materials, Perk, ProgressionRule, Requirement, Skill, StatField,
    WeaponStats,
};
pub use remains_data::{CELL, Coord, Device, Grid, HEIGHT, Land, Room, RoomAction, Tile, WIDTH};
pub use textures::{RoomCache, Textures};
pub const ROOM: &str = "room_1_0";
type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Bind the two embedded data banks to an isolated logic session.
pub fn bind_game_data(runtime: &remains_logic::Runtime, swf: &[u8]) -> Result<()> {
    for (name, xml) in [
        ("fe.AllData.d", abc::all_data(swf)?),
        ("fe.GameData.d", abc::game_data(swf)?),
    ] {
        let data = runtime.xml(xml).map_err(|e| format!("{name}: {e:?}"))?;
        runtime.bind_resource(name, data);
    }
    Ok(())
}

pub fn load(root: &Path) -> Result<Grid> {
    Ok(load_begin(root, &[ROOM])?.remove(0))
}

pub fn load_begin(root: &Path, names: &[&str]) -> Result<Vec<Grid>> {
    let (land, _) = load_land(root)?;
    names
        .iter()
        .map(|name| {
            land.values()
                .find(|room| room.name == *name)
                .map(|room| room.grid.clone())
                .ok_or_else(|| format!("Комната {name} не найдена").into())
        })
        .collect()
}

pub fn load_land(root: &Path) -> Result<(Land, Materials)> {
    let descriptor = fs::read_to_string(root.join("application.xml"))
        .map_err(|e| format!("application.xml — {e}"))?;
    let mut reader = Reader::from_str(&descriptor);
    loop {
        match reader.read_event()? {
            Event::Start(e) if e.name().as_ref() == b"content" => {
                let entry = reader.read_text(e.name())?;
                if entry.trim() != "pfe.swf" {
                    return Err(format!("Неизвестный профиль application.xml — {entry}").into());
                }
                break;
            }
            Event::Eof => return Err("В application.xml отсутствует content".into()),
            _ => (),
        }
    }
    for name in [
        "pfe",
        "texture",
        "texture1",
        "sprite",
        "sprite1",
        "sound",
        "sound_unit",
        "sound_weapon",
    ] {
        let file = format!("{name}.swf");
        let mut header = [0; 8];
        fs::File::open(root.join(&file))
            .and_then(|mut f| f.read_exact(&mut header))
            .map_err(|e| format!("{file} — {e}"))?;
        if !matches!(&header[..3], b"FWS" | b"CWS") {
            return Err(format!("Неподдерживаемый заголовок {file}").into());
        }
    }
    let mut materials = Materials::from_swf(&fs::read(root.join("pfe.swf"))?)
        .map_err(|e| format!("pfe.swf — {e}"))?;
    materials.ui = Some(player::ui_skins::load_layout(root)?.into());
    let lang = root.join("text_en.xml");
    if lang.try_exists()? {
        let xml = fs::read_to_string(lang)?;
        materials.campaign.load_lines(&xml)?;
        materials.english_text = Some(xml);
    }
    let ru = root.join("text_ru.xml");
    if ru.try_exists()? {
        materials.campaign.load_lines(&fs::read_to_string(ru)?)?;
    }
    let land = read_bank(root, "begin", &materials)?;
    Ok((land, materials))
}

// Keep disjoint banks in the same XY lookup, with a gap that has no walkable exits.
pub const OBJECT_ROWS: usize = 8;
pub const MAX_OBJECTS: usize = OBJECT_ROWS * 8;
pub const OBJECT_HEIGHT: u32 = (2 * OBJECT_ROWS * 128) as u32;
pub const SURFACE_X: i32 = 100;
pub const CAMP_X: i32 = 200;
pub const BAR_X: i32 = 300;
pub const NIO_X: i32 = 320;
pub const NIO_BACK: i32 = 340;
pub const RAIDERS_X: i32 = 360;
pub const SEWER_X: i32 = 380;
pub const SHOOTING_RANGE: Coord = (395, 0);
pub const CAMP_TRIAL: Coord = (390, 0);
pub fn entry(id: &str) -> Option<Coord> {
    Some(match id {
        "rbl" => (CAMP_X, 0),
        "nio" => (NIO_X - 1, 0),
        "raiders" => (RAIDERS_X, 1),
        "random_sewer" => (SEWER_X, 0),
        _ => return None,
    })
}
// The ranges below remain outside factory regeneration and its save cleanup.
pub fn campaign_bank(x: i32) -> Option<(&'static str, i32, i32)> {
    match x {
        319..=325 => Some(("nio", NIO_X, 2)),
        339..=345 => Some(("nio", NIO_BACK, 2)),
        360..=370 => Some(("raiders", RAIDERS_X, 3)),
        380..=390 => Some(("random_sewer", SEWER_X, 4)),
        _ => None,
    }
}
pub fn load_route(root: &Path) -> Result<(Land, Materials)> {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos()
        .max(1);
    load_route_seeded(root, seed)
}
pub fn load_route_seeded(root: &Path, seed: u32) -> Result<(Land, Materials)> {
    load_expedition(root, seed, 0)
}
pub fn load_expedition(root: &Path, seed: u32, expedition: u32) -> Result<(Land, Materials)> {
    let (mut land, mut materials) = load_land(root)?;
    let path = root.join("Rooms/rooms_plant.xml");
    if path.try_exists()? {
        materials.campaign.plant_seed = seed.max(1);
        materials.campaign.expedition = expedition;
        materials.campaign.plant_xml = fs::read_to_string(path)?;
        land.extend(generate_plant(&materials, seed.max(1), expedition)?);
    }
    for ((x, y), mut room) in read_bank(root, "surf", &materials)? {
        room.name = format!("surf_{}", room.name);
        land.insert((SURFACE_X + x, y), room);
    }
    if root.join("Rooms/rooms_rbl.xml").try_exists()? {
        for ((x, y), mut room) in read_bank(root, "rbl", &materials)? {
            room.name = format!("rbl_{}", room.name);
            land.insert((CAMP_X + x, y), room);
        }
    }
    for (id, offset) in [("nio", NIO_X), ("raiders", RAIDERS_X)] {
        if root.join(format!("Rooms/rooms_{id}.xml")).try_exists()? {
            for ((x, y), mut room) in read_bank(root, id, &materials)? {
                room.name = format!("{id}_{}", room.name);
                land.insert((offset + x, y), room);
            }
        }
    }
    let sewer = root.join("Rooms/rooms_sewer.xml");
    if sewer.try_exists()? {
        land.extend(plant::sewer(&fs::read_to_string(sewer)?, &materials)?);
        let trials = root.join("Rooms/rooms_prob.xml");
        if trials.try_exists()? {
            visit_rooms(
                &fs::read_to_string(trials)?,
                &materials,
                false,
                |name, grid| {
                    match name {
                        "buttons6" => {
                            land.insert(
                                SHOOTING_RANGE,
                                Room {
                                    name: name.into(),
                                    grid,
                                },
                            );
                        }
                        "camp" => {
                            land.insert(
                                CAMP_TRIAL,
                                Room {
                                    name: "sewer_camp".into(),
                                    grid,
                                },
                            );
                        }
                        _ => {}
                    }
                    !(land.contains_key(&SHOOTING_RANGE) && land.contains_key(&CAMP_TRIAL))
                },
            )?;
        }
    }
    for (&coord, room) in &mut land {
        if !matches!(
            coord,
            CAMP_TRIAL | (NIO_X, 0) | (NIO_BACK, 0) | (RAIDERS_X, 1) | (SEWER_X, 0)
        ) && coord != (NIO_X - 1, 0)
            && coord != (NIO_BACK - 1, 0)
        {
            continue;
        }
        if let Some(mut marker) = room
            .grid
            .1
            .devices
            .iter()
            .find(|d| d.id == "player")
            .cloned()
        {
            marker.id = "route_back".into();
            marker.disabled = false;
            marker.h = 3;
            marker.code = format!("return_{}_{}", coord.0, coord.1);
            room.grid.1.devices.push(marker);
        }
    }
    Ok((land, materials))
}
fn read_bank(root: &Path, id: &str, materials: &Materials) -> Result<Land> {
    let path = root.join(format!("Rooms/rooms_{id}.xml"));
    let data = fs::read_to_string(&path).map_err(|e| format!("{} — {e}", path.display()))?;
    let mut land = Land::new();
    let mut invalid = None;
    placed_rooms(&data, materials, id, false, |name, coord, grid| {
        let Some(key) = coord else {
            invalid = Some(format!("Нет координат {name}"));
            return false;
        };
        let key = if id == "nio" && grid.1.template.rz == 1 {
            (key.0 + NIO_BACK - NIO_X, key.1)
        } else if id == "rbl" && grid.1.template.rz == 1 {
            (key.0 + BAR_X - CAMP_X, key.1)
        } else {
            key
        };
        if land
            .insert(
                key,
                Room {
                    name: name.to_owned(),
                    grid,
                },
            )
            .is_some()
        {
            invalid = Some(format!("Повтор координат {key:?}"));
            return false;
        }
        true
    })
    .map_err(|e| format!("{} — {e}", path.display()))?;
    if let Some(e) = invalid {
        return Err(e.into());
    }
    Ok(land)
}

fn attributes(
    node: &quick_xml::events::BytesStart<'_>,
) -> Result<remains_data::classes::Attributes> {
    let mut attrs = remains_data::classes::Attributes::new();
    for attr in node.attributes() {
        let attr = attr?;
        attrs.insert(
            std::str::from_utf8(attr.key.into_inner())?.to_owned(),
            attr.unescape_value()?.into_owned(),
        );
    }
    Ok(attrs)
}

/// Visit room templates in XML order. Returning false stops after the current room.
// @as3 partial fe.loc.Location.buildLoc | Room coordinates, tiles, backdrops, water and decoration placement.
pub fn visit_rooms(
    xml: &str,
    materials: &Materials,
    mirror: bool,
    mut visit: impl FnMut(&str, Grid) -> bool,
) -> Result<()> {
    placed_rooms(xml, materials, "", mirror, |name, _, grid| {
        visit(name, grid)
    })
}
// @as3 partial fe.loc.Land.buildSpecifLand | Fixed opening rooms. No procedural generation.
pub(crate) fn placed_rooms(
    xml: &str,
    materials: &Materials,
    land_id: &str,
    mirror: bool,
    mut visit: impl FnMut(&str, Option<Coord>, Grid) -> bool,
) -> Result<()> {
    let land_vis = materials
        .campaign
        .lands
        .iter()
        .find(|land| land.attrs.get("id").is_some_and(|id| id == land_id))
        .and_then(|land| land.options.get("vis"))
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(1.0);
    let mut template = remains_data::classes::Node::default();
    let mut coord = None;
    let mut reader = Reader::from_str(xml);
    let mut name = None;
    let mut grid = Grid::default();
    let mut container = None;
    let mut device = None;
    let mut enemy = None;
    let mut object_index = 0;
    let mut event_name = String::new();
    let mut water = HEIGHT;
    let mut row = 0;
    loop {
        let event = reader.read_event()?;
        let nested = matches!(event, Event::Start(_));
        match event {
            Event::Start(e) if e.name().as_ref() == b"room" => {
                coord = match (e.try_get_attribute("x")?, e.try_get_attribute("y")?) {
                    (Some(x), Some(y)) => {
                        Some((x.unescape_value()?.parse()?, y.unescape_value()?.parse()?))
                    }
                    _ => None,
                };
                object_index = 0;
                template.attrs = attributes(&e)?;
                name = Some(
                    template
                        .attrs
                        .get("name")
                        .ok_or("Missing room.name")?
                        .clone(),
                );
                row = 0;
                water = HEIGHT;
            }
            Event::Start(e) | Event::Empty(e)
                if name.is_some() && e.name().as_ref() == b"options" =>
            {
                template.options = attributes(&e)?;
                if let Some(a) = e.try_get_attribute("color")? {
                    grid.1.color = a.unescape_value()?.into_owned();
                }
                if let Some(a) = e.try_get_attribute("backwall")? {
                    grid.1.wall = a.unescape_value()?.into_owned();
                }
                if let Some(a) = e.try_get_attribute("wtip")? {
                    grid.1.water_kind = a
                        .unescape_value()?
                        .parse::<usize>()
                        .unwrap_or_default()
                        .min(3);
                }
                if let Some(a) = e.try_get_attribute("wlevel")? {
                    water = a.unescape_value()?.parse::<i32>()?.max(0) as usize;
                }
                if let Some(a) = e.try_get_attribute("dark")? {
                    grid.1.darkness = a.unescape_value()?.parse::<i32>().unwrap_or_default();
                }
                if let Some(a) = e.try_get_attribute("wopac")? {
                    grid.1.water_opacity = a.unescape_value()?.parse::<f64>().unwrap_or_default();
                }
                if e.try_get_attribute("retdark")?.is_some() {
                    grid.1.ret_dark = true;
                }
                if e.try_get_attribute("noblack")?.is_some() {
                    grid.1.black = false;
                }
            }
            Event::Empty(e) | Event::Start(e) if name.is_some() && e.name().as_ref() == b"obj" => {
                container = None;
                device = None;
                enemy = None;
                event_name.clear();
                let index = object_index;
                object_index += 1;
                if let Some(spawn) = enemies::placement(&e, materials, mirror, index)? {
                    if e.try_get_attribute("light")?.is_some() {
                        let height = materials.enemies[&spawn.variant].height;
                        grid.1.light_sources.push((spawn.x, spawn.y - height * 0.5));
                    }
                    enemy = nested.then_some(grid.1.enemies.len());
                    grid.1.enemies.push(spawn);
                    continue;
                }
                if let Some(id) = e.try_get_attribute("id")?
                    && let Some(&(ceiling, damage, height)) =
                        materials.spikes.get(id.unescape_value()?.as_ref())
                {
                    let attrs = attributes(&e)?;
                    if let (Some(x), Some(y)) = (
                        attrs.get("x").and_then(|v| v.parse::<usize>().ok()),
                        attrs.get("y").and_then(|v| v.parse::<usize>().ok()),
                    ) && x < WIDTH
                        && y < HEIGHT
                    {
                        grid.1.spikes.push(remains_data::Spike {
                            x: if mirror { WIDTH - 1 - x } else { x },
                            y,
                            ceiling,
                            damage,
                            height,
                            anchor: None,
                        });
                    }
                    continue;
                }
                let mut body = None;
                if let Some(spawn) = objects::placement(&e, materials, mirror)? {
                    body = Some(grid.1.boxes.len());
                    if nested {
                        container = Some(grid.1.boxes.len());
                    }
                    if e.try_get_attribute("light")?.is_some() {
                        grid.1
                            .light_sources
                            .push((spawn.x, spawn.y - spawn.spec.height * 0.5));
                    }
                    grid.1.boxes.push(spawn);
                }
                if let Some(d) = objects::device(&e, materials, mirror, body)? {
                    if nested {
                        device = Some(grid.1.devices.len());
                    }
                    if body.is_none() && e.try_get_attribute("light")?.is_some() {
                        grid.1.light_sources.push((
                            (d.x as f64 + d.w as f64 * 0.5) * 40.,
                            ((d.y + 1) as f64 - d.h as f64 * 0.5) * 40. - 1.,
                        ));
                    }
                    grid.1.devices.push(d);
                }
            }
            Event::End(e) if e.name().as_ref() == b"obj" => {
                container = None;
                device = None;
                enemy = None;
            }
            Event::Start(e) | Event::Empty(e) if matches!(e.name().as_ref(), b"s" | b"scr") => {
                if nested && e.name().as_ref() == b"scr" {
                    event_name = attributes(&e)?.remove("eve").unwrap_or_default();
                }
                if let Some(mut action) = objects::action(&e)? {
                    if action.event.is_empty() {
                        action.event = event_name.clone();
                    }
                    if let Some(i) = enemy {
                        grid.1.enemies[i].actions.push(action);
                    } else if let Some(i) = device {
                        grid.1.devices[i].actions.push(action);
                    }
                }
            }
            Event::End(e) if e.name().as_ref() == b"scr" => {
                event_name.clear();
            }
            Event::Empty(e) | Event::Start(e) if e.name().as_ref() == b"item" => {
                if let Some(index) = enemy {
                    let mut a = attributes(&e)?;
                    if let Some(id) = a.remove("id")
                        && (a.contains_key("imp") || id.starts_with("key_"))
                    {
                        grid.1.enemies[index].quest_items.push(id);
                    }
                }
                if let Some(index) = container {
                    let mut a = attributes(&e)?;
                    let id = a.remove("id").ok_or("missing item id")?;
                    let count = a
                        .get("kol")
                        .map(|v| v.parse::<u32>())
                        .transpose()?
                        .unwrap_or(1);
                    if count > 0 {
                        grid.1.boxes[index].contents.push(remains_data::LootStack {
                            id,
                            count,
                            important: a.contains_key("imp"),
                        });
                    }
                }
            }
            Event::Empty(e) | Event::Start(e) if name.is_some() && e.name().as_ref() == b"back" => {
                grid.1.decorations.push(materials.decoration(&e, mirror)?);
            }
            Event::Start(e) if name.is_some() && e.name().as_ref() == b"doors" => {
                template.attrs.insert(
                    "doors".into(),
                    reader.read_text(e.name())?.trim().to_owned(),
                );
            }
            Event::Start(e) if name.is_some() && e.name().as_ref() == b"a" => {
                let raw = reader.read_text(e.name())?;
                let line = quick_xml::escape::unescape(raw.trim())?;
                let room = name.as_deref().unwrap_or_default();
                if row >= HEIGHT || line.split('.').count() != WIDTH {
                    return Err(format!("{room} — неверный размер строки {}", row + 1).into());
                }
                for (col, code) in line.split('.').enumerate() {
                    let x = if mirror { WIDTH - 1 - col } else { col };
                    let mut t = materials
                        .decode(code, mirror)
                        .map_err(|e| format!("{room} ({col},{row}) {code} — {e}"))?;
                    if t.stair != 0
                        && row > 0
                        && t.phis == 0
                        && !t.shelf
                        && grid.at(x, row - 1).stair != t.stair
                    {
                        t.shelf = true;
                        t.sprites[0] += 1;
                    }
                    if (x == 0 || x == WIDTH - 1 || row == 0 || row == HEIGHT - 1) && t.phis > 0 {
                        t.indestructible = true;
                    }
                    grid.0[row * WIDTH + x] = t;
                }
                row += 1;
            }
            Event::End(e) if e.name().as_ref() == b"room" => {
                let room = name.take().ok_or("Нет начала комнаты")?;
                if row != HEIGHT {
                    return Err(format!("{room} — ожидалось {HEIGHT} строк, получено {row}").into());
                }
                for t in grid.0.iter_mut().skip(water.min(HEIGHT) * WIDTH) {
                    t.water = true;
                }
                // Area.as applies tileop only to cells without physical terrain.
                for d in &grid.1.devices {
                    if d.id == "area"
                        && let Some(opacity) = d.tile_opacity
                    {
                        for y in (d.y + 1).saturating_sub(d.h)..=d.y {
                            for x in d.x..(d.x + d.w).min(WIDTH) {
                                let tile = &mut grid.0[y * WIDTH + x];
                                if tile.phis == 0 {
                                    tile.opacity_override = Some(opacity);
                                }
                            }
                        }
                    }
                }
                for trap in &mut grid.1.spikes {
                    trap.anchor = trap
                        .y
                        .checked_add_signed(if trap.ceiling { -1 } else { 1 })
                        .filter(|&y| y < HEIGHT)
                        .map(|y| y * WIDTH + trap.x)
                        .filter(|&i| grid.0[i].phis != 0 || grid.0[i].shelf);
                }
                grid.1.visibility_multiplier = template
                    .options
                    .get("vis")
                    .and_then(|value| value.parse::<f64>().ok())
                    .unwrap_or(land_vis);
                grid.1.template = remains_data::classes::Room::new(std::mem::take(&mut template));
                grid.1.decorations.sort_by_key(|d| d.layer);
                // Device indices are used in earlier saves.
                grid.1.devices.sort_by_key(|d| {
                    matches!(d.id.as_str(), "indoor1" | "indoor3" | "indoor4" | "knop3")
                });
                if !visit(&room, coord, std::mem::take(&mut grid)) {
                    return Ok(());
                }
            }
            Event::Eof if name.is_some() => return Err("Оборванный room".into()),
            Event::Eof => return Ok(()),
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lighting_room_overrides_land_and_resets_on_next_room() {
        let mut data = Materials::default();
        let mut land = remains_data::classes::Node::default();
        land.attrs.insert("id".into(), "surf".into());
        land.options.insert("vis".into(), "10".into());
        data.campaign.lands.push(land);
        let rows = format!("<a>{}</a>", ".".repeat(WIDTH - 1)).repeat(HEIGHT);
        let xml = format!(
            "<rooms><room name='a'>{rows}<options vis='0.5' retdark='1'/></room>             <room name='b'>{rows}</room></rooms>"
        );
        let mut result = Vec::new();
        placed_rooms(&xml, &data, "surf", false, |_, _, grid| {
            result.push((grid.1.visibility_multiplier, grid.1.ret_dark));
            true
        })
        .unwrap();
        assert_eq!(result, [(0.5, true), (10., false)]);
    }

    #[test]
    fn empty_cells_and_mirror() {
        let line = format!("<a>{}</a>", ".".repeat(WIDTH - 1));
        let xml = format!(
            "<room name='r'>{}<options wlevel='2'/><obj id='area' x='1' y='3' w='2' h='2' tileop='0.25'/></room>",
            line.repeat(HEIGHT)
        );
        let mut count = 0;
        visit_rooms(&xml, &Materials::default(), true, |_, g| {
            assert!(!g.at(0, 1).water);
            assert!(g.at(47, 2).water);
            assert_eq!(g.at(45, 2).opacity(), 0.25);
            assert_eq!(g.at(46, 3).opacity(), 0.25);
            assert_eq!(g.at(47, 2).opacity(), 0.);
            assert_eq!(g.at(45, 4).opacity(), 0.);
            count += 1;
            true
        })
        .unwrap();
        assert_eq!(count, 1);
    }
    #[test]
    fn reject_incomplete_grid() {
        assert!(
            visit_rooms(
                "<room name='r'><a>C</a></room>",
                &Materials::default(),
                false,
                |_, _| true
            )
            .is_err()
        );
    }

    #[test]
    #[ignore = "requires REMAINS_GAME pointing to the base installation"]
    fn installed_campaign_and_items() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let bytes = fs::read(root.join("pfe.swf")).unwrap();
        let data = CampaignData::from_swf(&bytes).unwrap();
        let mut game = data.new_game(&Default::default());
        assert!(game.lands.contains_key("begin"));
        let index = data.add_quest(&mut game, "toExit", None).unwrap();
        assert_eq!(game.quests.entries[index].id.as_deref(), Some("toExit"));
        let runtime = remains_logic::Runtime::default();
        bind_game_data(&runtime, &bytes).unwrap();
        let item = runtime.instance("Item");
        runtime.set(item.clone(), "id", "bat".into()).unwrap();
        runtime.call(item.clone(), "itemTip", vec![]).unwrap();
        assert_eq!(runtime.get(item, "tip").unwrap(), "weapon".into());
    }

    #[test]
    #[ignore = "requires REMAINS_GAME pointing to the base installation"]
    fn installed_rooms() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let m = Materials::from_swf(&fs::read(root.join("pfe.swf")).unwrap()).unwrap();
        assert_eq!(m.count(), 67);
        let mut counts = [0, 0];
        for item in fs::read_dir(root.join("Rooms")).unwrap() {
            let path = item.unwrap().path();
            if !path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("rooms_")
            {
                continue;
            }
            let xml = fs::read_to_string(&path).unwrap();
            for mirror in [false, true] {
                visit_rooms(&xml, &m, mirror, |_, _| {
                    counts[mirror as usize] += 1;
                    true
                })
                .unwrap_or_else(|e| panic!("{} {e}", path.display()));
            }
        }
        assert_eq!(counts, [658, 658]);
        let g = load(&root).unwrap();
        assert_eq!(g.0.iter().filter(|t| t.phis > 0).count(), 788);
    }
}
