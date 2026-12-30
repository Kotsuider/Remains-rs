//! Factory expeditions from the original room bank. Match the 22 edge slots before opening tiles.
use super::{Grid, HEIGHT, Land, Materials, Result, Room, Tile, Value, WIDTH};

pub const MAX_ROOM_ENEMIES: usize = 8;
pub const PLANT_X: i32 = 400;
pub const BACK_X: i32 = 1400;
pub fn paired_room((x, y): super::Coord) -> super::Coord {
    if x >= BACK_X {
        (PLANT_X + (x - BACK_X) / 2, y / 2)
    } else {
        (BACK_X + (x - PLANT_X) * 2, y * 2)
    }
}
const COLS: usize = 4;

struct Template {
    room: Room,
    doors: [u8; 22],
}
struct Choice(u32);
impl Choice {
    fn pick(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as usize % n
    }
}

// Location.setDoor removes two layers at both sides of each connection.
fn open(grid: &mut Grid, slot: usize, size: u8) {
    let mut clear = |x: usize, y: usize| {
        let tile = &mut grid.0[y * WIDTH + x];
        *tile = Tile {
            water: tile.water,
            back: tile.back,
            ..Default::default()
        };
    };
    for depth in 0..2 {
        if slot % 11 < 6 {
            let x = if slot < 11 { WIDTH - 1 - depth } else { depth };
            let bottom = slot % 11 * 4 + 3;
            for dy in 0..usize::from(size.min(3)) {
                clear(x, bottom - dy);
            }
        } else {
            let y = if slot < 11 { HEIGHT - 1 - depth } else { depth };
            let left = (slot % 11 - 6) * 9 + 4;
            for dx in if size > 2 { 0..4 } else { 1..3 } {
                clear(left + dx, y);
            }
        }
    }
}

fn connect(a: &mut Template, b: &mut Template, vertical: bool, rng: &mut Choice) -> bool {
    let slots = if vertical { 6..11 } else { 0..6 };
    let mut pairs: Vec<_> = slots
        .filter_map(|i| {
            let size = a.doors[i].min(b.doors[i + 11]);
            (size >= 2).then_some((i, size))
        })
        .collect();
    if pairs.is_empty() {
        return false;
    }
    for _ in 0..pairs.len().min(2) {
        let (slot, size) = pairs.swap_remove(rng.pick(pairs.len()));
        open(&mut a.room.grid, slot, size);
        open(&mut b.room.grid, slot + 11, size);
    }
    true
}

fn edges(cells: usize, cols: usize) -> impl Iterator<Item = (usize, usize, bool)> {
    (0..cells).flat_map(move |i| {
        [
            (i % cols + 1 < cols).then_some((i, i + 1, false)),
            (i + cols < cells).then_some((i, i + cols, true)),
        ]
        .into_iter()
        .flatten()
    })
}
pub fn generate_plant(data: &Materials, seed: u32, expedition: u32) -> Result<Land> {
    let xml = &data.campaign.plant_xml;
    let rows = 3 + expedition.min(3) as usize;
    let cells = COLS * rows;
    let mut land = Land::new();
    let mut first: [Option<Template>; COLS] = Default::default();
    let mut backs = std::collections::HashMap::new();
    let mut others = Vec::new();
    super::visit_rooms(xml, data, false, |name, grid| {
        let Value::Xml(node) = &grid.1.template.xml else {
            return true;
        };
        if grid.1.enemies.len() > MAX_ROOM_ENEMIES {
            return true;
        }
        let tip = node.options.get("tip").cloned().unwrap_or_default();
        if tip == "back" {
            if grid.1.boxes.len() + grid.1.devices.iter().filter(|d| d.gate).count()
                <= super::MAX_OBJECTS
            {
                backs.insert(name.to_owned(), grid);
            }
            return true;
        }
        let level = node
            .options
            .get("level")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or_default();
        if (!tip.starts_with("beg")
            && (!tip.is_empty()
                || level > expedition.min(3)
                || (expedition == 0 && node.options.contains_key("back"))))
            || !grid.1.devices.iter().any(|d| d.id == "player")
            || grid.1.boxes.len() + grid.1.devices.iter().filter(|d| d.gate).count()
                > super::MAX_OBJECTS
        {
            return true;
        }
        let Some(raw) = node.attrs.get("doors") else {
            return true;
        };
        let Some(slots) = raw
            .split('.')
            .map(|s| s.parse::<u8>().ok())
            .collect::<Option<Vec<_>>>()
        else {
            return true;
        };
        let Ok(doors) = slots.try_into() else {
            return true;
        };
        let candidate = Template {
            room: Room {
                name: name.to_owned(),
                grid,
            },
            doors,
        };
        if let Some(i) = tip
            .strip_prefix("beg")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|i| *i < COLS)
        {
            first[i] = Some(candidate);
        } else {
            others.push(candidate);
        }
        true
    })?;
    others.retain(|t| match &t.room.grid.1.template.xml {
        Value::Xml(node) => node
            .options
            .get("back")
            .is_none_or(|key| backs.contains_key(key)),
        _ => false,
    });
    let mut rng = Choice(seed.max(1));
    if expedition > 0 {
        // Mirror the same template only once, without duplicating unique objects.
        let mut mirrored = std::collections::HashMap::new();
        super::visit_rooms(xml, data, true, |name, grid| {
            if !backs.contains_key(name) {
                mirrored.insert(name.to_owned(), grid);
            }
            true
        })?;
        for t in &mut others {
            if let Value::Xml(node) = &t.room.grid.1.template.xml
                && node.options.contains_key("back")
            {
                continue;
            }
            if rng.pick(2) == 1
                && let Some(grid) = mirrored.remove(&t.room.name)
            {
                t.room.grid = grid;
                for i in 0..6 {
                    t.doors.swap(i, i + 11);
                }
                t.doors[6..11].reverse();
                t.doors[17..22].reverse();
            }
        }
    }
    let mut rooms = first
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or("Завод — отсутствует вход beg0–beg3")?;
    // beg0 has no lower exit. Validate the whole graph, allowing rooms
    // below it to be reached from the right instead of only from above.
    if others.len() < cells - COLS {
        return Err("Завод — недостаточно шаблонов".into());
    }
    let mut connected = false;
    for _ in 0..64 {
        for i in 0..cells - COLS {
            let j = i + rng.pick(others.len() - i);
            others.swap(i, j);
        }
        let doors = |i: usize| {
            if i < COLS {
                rooms[i].doors
            } else {
                others[i - COLS].doors
            }
        };
        let mut seen = vec![false; cells];
        seen[0] = true;
        for _ in 1..cells {
            let before = seen.clone();
            for (a, b, vertical) in edges(cells, COLS) {
                let slots = if vertical { 6..11 } else { 0..6 };
                if seen[a] != seen[b]
                    && slots
                        .into_iter()
                        .any(|k| doors(a)[k].min(doors(b)[k + 11]) >= 2)
                {
                    seen[a] = true;
                    seen[b] = true;
                }
            }
            if before == seen {
                break;
            }
        }
        if seen.iter().all(|v| *v) {
            connected = true;
            break;
        }
    }
    if !connected {
        return Err("Завод — не удалось связать комнаты".into());
    }
    rooms.extend(others.into_iter().take(cells - COLS));
    link_rooms(&mut rooms, COLS, data, &mut rng)?;
    for (i, t) in rooms.into_iter().enumerate() {
        let (x, y) = (i % COLS, i / COLS);
        let mut room = t.room;
        if let Value::Xml(node) = &room.grid.1.template.xml
            && let Some(back) = node.options.get("back")
            && let Some(grid) = backs.get(back)
        {
            land.insert(
                paired_room((PLANT_X + x as i32, y as i32)),
                Room {
                    name: format!("plant_{x}_{y}_back_{back}"),
                    grid: grid.clone(),
                },
            );
        }
        room.name = format!("plant_{x}_{y}_{}", room.name);
        if (x + y) % 2 == 0 {
            let marker = room
                .grid
                .1
                .devices
                .iter()
                .find(|d| d.id == "player")
                .unwrap()
                .clone();
            let mut travel = marker;
            travel.id = if y + 1 == rows {
                "plant_exit"
            } else {
                "checkpoint"
            }
            .into();
            travel.disabled = false;
            travel.h = 3;
            if y + 1 == rows {
                travel.w = 2;
            }
            travel.code = format!("plant_{x}_{y}");
            travel.uid = travel.code.clone();
            room.grid.1.devices.push(travel);
        }
        land.insert((PLANT_X + x as i32, y as i32), room);
    }
    for (&(x, y), room) in &mut land {
        if expedition > 0 {
            room.name.push_str(&format!("_run{expedition}"));
            // AIR object codes repeat with the template. Scope mutable state to this visit.
            for d in &mut room.grid.1.devices {
                if !d.code.is_empty() {
                    d.code = format!("{}_{}_{}_{}", d.code, expedition, x, y);
                }
            }
        }
        let mut dice = Choice((seed ^ (x as u32).wrapping_mul(65537) ^ y as u32).max(1));
        for (i, b) in room.grid.1.boxes.iter_mut().enumerate() {
            if !b.contents.is_empty()
                || room
                    .grid
                    .1
                    .devices
                    .iter()
                    .any(|d| d.body == Some(i) && !d.contents_kind.is_empty())
            {
                continue;
            }
            let mut add = |id: &str, n: usize| {
                if data.item_ids.contains(id) || data.ammo_mass.contains_key(id) {
                    b.contents.push(remains_data::LootStack {
                        id: id.into(),
                        count: n as u32,
                        important: false,
                    });
                }
            };
            // LootGen: a subset of common rolls, isolated from the layout RNG.
            match b.spec.id.as_str() {
                "chest" => {
                    if dice.pick(10) == 0 {
                        add("pin", 1 + dice.pick(5));
                    }
                    if dice.pick(5) == 0 {
                        add("bit", 2 + dice.pick(50));
                    }
                    if dice.pick(10) < 3 {
                        add(&format!("gem{}", 1 + dice.pick(3)), 1);
                    }
                    if dice.pick(2) == 0 {
                        add("p32", 3 + dice.pick(10));
                    }
                }
                "safe" | "wallsafe" => {
                    if dice.pick(10) < 9 {
                        add("money", 5 + dice.pick(20));
                    }
                }
                "box" | "woodbox" | "mcrate1" => {
                    if dice.pick(10) < 4 {
                        add("money", 5 + dice.pick(10));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(land)
}

fn link_rooms(
    rooms: &mut [Template],
    cols: usize,
    data: &Materials,
    rng: &mut Choice,
) -> Result<()> {
    // Random templates can have blank edges. Seal them before cutting paired
    // apertures, otherwise the player can walk into a non-existent neighbour.
    let mut border = data.decode("A", false)?;
    border.phis = 1;
    border.indestructible = true;
    for t in rooms.iter_mut() {
        for (i, tile) in t.room.grid.0.iter_mut().enumerate() {
            let (x, y) = (i % WIDTH, i / WIDTH);
            if x == 0 || x == WIDTH - 1 || y == 0 || y == HEIGHT - 1 {
                *tile = Tile {
                    water: tile.water,
                    ..border
                };
            }
        }
    }
    for (a, b, vertical) in edges(rooms.len(), cols) {
        let (left, right) = rooms.split_at_mut(b);
        connect(&mut left[a], &mut right[0], vertical, rng);
    }
    Ok(())
}

// Keep the sewer independent of the factory seed when a completed factory is renewed.
pub(super) fn sewer(xml: &str, data: &Materials) -> Result<Land> {
    const W: usize = 8;
    let mut pool = Vec::new();
    for mirror in [false, true] {
        super::visit_rooms(xml, data, mirror, |name, grid| {
            let Value::Xml(node) = &grid.1.template.xml else {
                return true;
            };
            let Some(raw) = node.attrs.get("doors") else {
                return true;
            };
            let Ok(slots) = raw
                .split('.')
                .map(str::parse::<u8>)
                .collect::<std::result::Result<Vec<_>, _>>()
            else {
                return true;
            };
            let Ok(mut doors) = <[u8; 22]>::try_from(slots) else {
                return true;
            };
            if mirror {
                for i in 0..6 {
                    doors.swap(i, i + 11);
                }
                doors[6..11].reverse();
                doors[17..22].reverse();
            }
            if grid.1.devices.iter().any(|d| d.id == "player")
                && grid.1.enemies.len() <= MAX_ROOM_ENEMIES
                && grid.1.boxes.len() + grid.1.devices.iter().filter(|d| d.gate).count()
                    <= super::MAX_OBJECTS
            {
                pool.push(Template {
                    room: Room {
                        name: format!("sewer_{mirror}_{name}"),
                        grid,
                    },
                    doors,
                });
            }
            true
        })?;
    }
    let mut rooms: Vec<Template> = Vec::new();
    let mut rng = Choice(0x73657772);
    for i in 0..W * 3 {
        let eligible: Vec<_> = pool
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                let left =
                    i % W != 0 && (0..6).any(|k| rooms[i - 1].doors[k].min(r.doors[k + 11]) >= 2);
                let above =
                    i >= W && (6..11).any(|k| rooms[i - W].doors[k].min(r.doors[k + 11]) >= 2);
                i == 0 || left || above
            })
            .map(|(i, _)| i)
            .collect();
        if eligible.is_empty() {
            return Err("Канализация — нет совместимого шаблона".into());
        }
        rooms.push(pool.swap_remove(eligible[rng.pick(eligible.len())]));
    }
    link_rooms(&mut rooms, W, data, &mut rng)?;
    let mut land = Land::new();
    for (i, t) in rooms.into_iter().enumerate() {
        let (x, y) = (i % W, i / W);
        let mut room = t.room;
        let mut d = room
            .grid
            .1
            .devices
            .iter()
            .find(|d| d.id == "player")
            .unwrap()
            .clone();
        d.id = if x == 7 {
            "sewer_exit"
        } else if (x, y) == (3, 0) {
            "camp_trial"
        } else if x + y > 0 && (x + y) % 2 == 0 && y < 2 {
            "checkpoint"
        } else {
            ""
        }
        .into();
        if !d.id.is_empty() {
            d.code = format!("sewer_{x}_{y}");
            d.disabled = false;
            d.h = 3;
            room.grid.1.devices.push(d);
        }
        for device in &mut room.grid.1.devices {
            if !device.code.is_empty() {
                device.code = format!("sewer_{i}_{}", device.code);
            }
        }
        land.insert((super::SEWER_X + x as i32, y as i32), room);
    }
    Ok(land)
}
