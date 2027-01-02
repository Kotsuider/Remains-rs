use crate::session::GameSession;
use remains_import::{Coord, Device, Grid, Land, WIDTH};
use remains_logic::Result;
use remains_sim::Point;
use std::collections::HashMap;

#[derive(Default)]
pub struct Route {
    pub(crate) emptied: std::collections::HashSet<(Coord, usize)>,
    pub(crate) generation: u64,
    pub seen: std::collections::HashSet<Coord>,
    pub map_open: bool,
    pub next_plant: bool,
    pub refresh_plant: bool,
    pub story: crate::story::Story,
    pub states: HashMap<Coord, Vec<State>>,
    pub checkpoint: Option<(Coord, Point)>,
    pub checkpoint_code: Option<String>,
    pub autosave: bool,
    pub hint: String,
    pub info: std::collections::VecDeque<String>,
    info_timer: u8,
    pub revision: u32,
    timer: u16,
    pub surface_pending: bool,
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    pub(crate) activated: bool,
    pub broken: bool,
    pub security: remains_game::lock::State,
    pub marked: bool,
    pub(crate) sign_delay: u8,
    pub(crate) sign_pulse: Option<(Point, u8)>,
    pub(crate) inside: bool,
    pub(crate) disabled: bool,
    pub(crate) pos: Option<Point>,
    pub(crate) close_in: u32,
    pub(crate) hp: u32,
    pub cp_active: u8,
    pub cp_frame: u16,
    pub cp_playing: bool,
}

fn cells(d: &Device) -> impl Iterator<Item = usize> + '_ {
    ((d.y + 1).saturating_sub(d.h)..=d.y)
        .flat_map(move |y| (d.x..(d.x + d.w).min(WIDTH)).map(move |x| y * WIDTH + x))
}

pub(crate) fn apply_gate(grid: &mut Grid, original: &Grid, i: usize, state: &State) {
    let d = &grid.1.devices[i];
    for cell in cells(d) {
        let t = &mut grid.0[cell];
        *t = original.0[cell];
        if !state.open && !state.broken {
            t.opacity_override = d.tile_opacity;
            t.phis = 1;
            t.shelf = false;
            t.quarter = 0;
            t.slope = 0;
            t.stair = 0;
            t.hp = state.hp;
            t.threshold = d.threshold;
            t.material = d.material;
        }
    }
}

pub(crate) const ACTION_DISTANCE_SQUARED: f64 = 40_000.;
pub(crate) const CP_REOPEN_FRAME: u16 = 25;
pub(crate) const CP_OPEN_FRAME: u16 = 44;

pub(crate) fn line_clear(
    grid: &Grid,
    start: Point,
    end: Point,
    target_device: Option<&Device>,
) -> bool {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let steps = (dx.abs().max(dy.abs()) / 9.) as usize + 1;
    (1..steps).all(|step| {
        let t = step as f64 / steps as f64;
        let x = start.x + dx * t;
        let y = start.y + dy * t;
        if let Some(gate) = target_device
            && (gate.x as f64 * 40.0..((gate.x + gate.w) as f64 * 40.)).contains(&x)
            && ((gate.y + 1).saturating_sub(gate.h) as f64 * 40.0..((gate.y + 1) as f64 * 40.))
                .contains(&y)
        {
            return true;
        }
        !crate::combat::is_solid(grid, x, y)
    })
}

pub(crate) fn overlaps(d: &Device, p: Point, w: f64, h: f64) -> bool {
    p.x + w * 0.5 > d.x as f64 * 40.
        && p.x - w * 0.5 < (d.x + d.w) as f64 * 40.
        && p.y > ((d.y + 1) as f64 - d.h as f64) * 40.
        && p.y - h < (d.y + 1) as f64 * 40.
}

pub(crate) fn location_level(room: Coord, plant: u32) -> u32 {
    match crate::save::land_id(room) {
        "random_plant" => plant,
        "nio" => 7,
        "random_sewer" | "raiders" => 10,
        _ => 0,
    }
}
impl Route {
    pub fn load(
        land: &mut Land,
        originals: &mut HashMap<Coord, Grid>,
        mut rng: impl FnMut() -> f64,
    ) -> Self {
        let mut route = Self::default();
        for id in ["helpControl", "helpGl1", "helpGl2"] {
            route.story.game.add_note(id);
        }
        for (&coord, r) in land {
            let mut states = Vec::new();
            for i in 0..r.grid.1.devices.len() {
                let d = &r.grid.1.devices[i];
                // The plant gets its difficulty at first departure, after the player levels up.
                let level = (crate::save::land_id(coord) != "random_plant")
                    .then(|| f64::from(location_level(coord, 0)));
                let mut security = remains_game::lock::State::from_device(d, level, &mut rng);
                if coord == remains_import::SHOOTING_RANGE {
                    if d.prize {
                        security.locked = 3;
                    } else if d.remote_only && d.gate {
                        security.disarm();
                    }
                }
                let st = State {
                    marked: d.marked,
                    open: d.open,
                    disabled: d.disabled,
                    security,
                    hp: d.hp,
                    cp_active: if d.checkpoint_main { 2 } else { 0 },
                    cp_frame: if d.checkpoint_main { CP_OPEN_FRAME } else { 0 },
                    ..Default::default()
                };
                if d.gate {
                    let original = originals.entry(coord).or_insert_with(|| r.grid.clone());
                    apply_gate(&mut r.grid, original, i, &st);
                }
                states.push(st);
            }
            route.states.insert(coord, states);
        }
        route
    }
    // GUI.infoText has its own six-line history independent of script messages.
    pub(crate) fn inform(&mut self, line: String) {
        if self.info.back() == Some(&line) {
            return;
        }
        if self.info.len() == 6 {
            self.info.pop_front();
        }
        self.info.push_back(line);
        self.info_timer = 150;
        self.revision = self.revision.wrapping_add(1);
    }
    pub(crate) fn notice(&mut self, s: String) {
        self.hint = s;
        self.timer = 210;
        self.revision = self.revision.wrapping_add(1);
    }
}

impl GameSession {
    pub(crate) fn key_caption(&self, id: &str) -> &str {
        let name = self.keymap().caption(id);
        self.label(&format!("key.{name}"), name)
    }

    pub(crate) fn help_text(&self, text: &str) -> String {
        let mut out = String::new();
        let mut tail = text;
        while let Some((before, rest)) = tail.split_once("{key") {
            let Some((id, after)) = rest.split_once('}') else {
                break;
            };
            out.push_str(before);
            let name = self.key_caption(&format!("key{id}"));
            out.push('[');
            out.push_str(name);
            out.push(']');
            tail = after;
        }
        out.push_str(tail);
        out
    }

    fn tutorial(&mut self, key: &str) {
        if let Some(text) = self
            .materials
            .ui
            .as_ref()
            .and_then(|ui| ui.labels.get(&format!("txt.{key}")))
        {
            self.route.story.game.add_note(key);
            self.route.notice(self.help_text(text));
        }
    }

    pub(crate) fn dispatch(&mut self, i: usize, event: &str) -> Result<()> {
        let actions = self.land[&self.room].grid.1.devices[i].actions.clone();
        let d = &self.land[&self.room].grid.1.devices[i];
        if event.is_empty() && d.command == "hack_lock" {
            let targets = remains_game::lock::hack_targets(&self.land[&self.room].grid.1.devices);
            for j in targets {
                self.command_device(j, "hack", "")?;
            }
            self.route
                .notice(self.help_text(self.label("info.unLock", "info.unLock")));
        } else if event.is_empty() && !d.group.is_empty() && !d.command.is_empty() {
            let command = d.command.clone();
            let targets: Vec<_> = self.land[&self.room]
                .grid
                .1
                .devices
                .iter()
                .enumerate()
                .filter(|(j, o)| *j != i && o.group == d.group)
                .map(|(j, _)| j)
                .collect();
            for j in targets {
                self.command_device(j, &command, "")?;
            }
        }
        self.run_actions(Some(i), &actions, event)
    }
    pub(crate) fn label<'a>(&'a self, key: &str, fallback: &'a str) -> &'a str {
        self.materials
            .ui
            .as_ref()
            .and_then(|ui| ui.labels.get(key))
            .map_or(fallback, String::as_str)
    }
    pub fn item_name(&self, id: &str) -> String {
        self.materials
            .ui
            .as_ref()
            .and_then(|ui| {
                ["weapon", "armor", "item"]
                    .iter()
                    .find_map(|g| ui.labels.get(&format!("{g}.{id}")))
            })
            .cloned()
            .unwrap_or_else(|| id.to_owned())
    }
    pub fn pickup_event(&mut self, id: &str, count: u32) -> Result<()> {
        let template = if count > 1 {
            self.label("info.reward", "@1 (×@2)")
        } else {
            self.label("info.reward2", "@1")
        };
        let message = template
            .replace("@2", &count.to_string())
            .replace("@1", &self.item_name(id));
        self.route.inform(message);
        self.float_pickup(id, count)?;
        let item = self.logic.item(id, &self.materials)?;
        let c = &self.logic.rt;
        let kind = c.text(c.get(item, "tip")?);
        if self.materials.item_ids.contains(id)
            && !matches!(
                kind.as_str(),
                "a" | "weapon" | "armor" | "spell" | "scheme" | "e" | "instr" | "art" | "impl"
            )
        {
            self.show_item(0)?;
        }
        if id == "key_sewer" {
            self.stage("storyMain", 3)?;
        }
        let bank = crate::save::land_id(self.room);
        let key = if bank == "begin" {
            id.to_owned()
        } else {
            format!("{bank}/{id}")
        };
        if let Some(actions) = self.materials.pickups.get(&key).cloned()
            && (bank == "begin" || self.route.story.read.insert(format!("take/{key}")))
        {
            self.run_actions(None, &actions, "")?;
        }
        Ok(())
    }
    pub(crate) fn run_actions(
        &mut self,
        source: Option<usize>,
        actions: &[remains_import::RoomAction],
        event: &str,
    ) -> Result<()> {
        if self.combat.campaign {
            self.script(source, actions, event)
        } else {
            self.apply_actions(source, actions, event)
        }
    }
    pub(crate) fn apply_actions(
        &mut self,
        source: Option<usize>,
        actions: &[remains_import::RoomAction],
        event: &str,
    ) -> Result<()> {
        for a in actions.iter().filter(|a| a.event == event) {
            match a.action.as_str() {
                "gotoland" if a.value == "surf" => {
                    self.route.surface_pending = true;
                    continue;
                }
                "mess" => {
                    self.tutorial(&a.value);
                    continue;
                }
                "perk" => {
                    self.add_perk(&a.value, false)?;
                    continue;
                }
                _ => {}
            }
            let target = if a.target == "this" {
                source
            } else if a.target.is_empty() {
                None
            } else {
                self.land[&self.room]
                    .grid
                    .1
                    .devices
                    .iter()
                    .position(|d| d.uid == a.target)
            };
            let Some(j) = target else { continue };
            self.command_device(j, &a.action, &a.value)?;
        }
        Ok(())
    }
    pub fn container_event(&mut self, body: usize) -> Result<()> {
        if let Some(i) = self.land[&self.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.body == Some(body))
        {
            self.route.states.get_mut(&self.room).unwrap()[i].marked = false;
            self.dispatch(i, "")?;
        }
        Ok(())
    }

    pub(crate) fn activate_unlocked(&mut self, i: usize) -> Result<()> {
        let d = &self.land[&self.room].grid.1.devices[i];
        if let Some(b) = d.body
            && !d.id.starts_with("term")
            && !d.gate
            && self.available(b)
            && !self.land[&self.room].grid.1.boxes[b].contents.is_empty()
        {
            return self.take_container(b);
        }

        if d.id == "wmap" {
            return self.world_map();
        }
        if d.id == "route_back" && self.room == (remains_import::NIO_X - 1, 0) {
            self.nio_entry();
            return Ok(());
        }
        if d.id == "indoor4" && self.room == (remains_import::NIO_BACK - 1, 0) {
            self.travel_to((remains_import::NIO_X - 1, 0));
            return Ok(());
        }
        if d.id == "camp_trial" {
            self.travel_to(remains_import::CAMP_TRIAL);
            return Ok(());
        }
        if d.id == "route_back" && self.room == remains_import::CAMP_TRIAL {
            self.travel_to((remains_import::SEWER_X + 3, 0));
            return Ok(());
        }
        if d.id == "sewer_exit" {
            let game = &mut self.route.story.game;
            game.curLandId = Some("random_sewer".into());
            if !game.lands["random_sewer"].passed {
                game.advance_land();
                let l = game.lands.get_mut("random_sewer").unwrap();
                l.passed = true;
                let xp = l.xp * 3;
                self.reward(f64::from(xp))?;
            }
            return self.depart("rbl");
        }
        if d.id == "route_back"
            || (d.id == "checkpoint" && remains_import::campaign_bank(self.room.0).is_some())
        {
            return self.depart("rbl");
        }
        if d.id == "plant_exit" {
            return self.travel_plant(false, true);
        }
        if d.id == "checkpoint" && self.room == (remains_import::PLANT_X, 0) {
            return self.travel_plant(false, false);
        }
        if !d.npc.is_empty()
            || (d.id == "indoor2"
                && matches!(self.room.0, remains_import::CAMP_X | remains_import::BAR_X))
        {
            return self.talk(i);
        }
        let s = &mut self.route.states.get_mut(&self.room).unwrap()[i];
        let d = &self.land[&self.room].grid.1.devices[i];
        if d.id.starts_with("indoor") {
            let nio = crate::save::land_id(self.room) == "nio";
            let target = if nio {
                let delta = remains_import::NIO_BACK - remains_import::NIO_X;
                (
                    self.room.0
                        + if self.room.0 >= remains_import::NIO_BACK - 1 {
                            -delta
                        } else {
                            delta
                        },
                    self.room.1,
                )
            } else {
                remains_import::paired_room(self.room)
            };
            if (nio || self.room.0 >= remains_import::PLANT_X)
                && self.land.get(&target).is_some_and(|r| {
                    r.grid
                        .1
                        .devices
                        .iter()
                        .any(|other| other.id == d.id && other.x == d.x && other.y == d.y)
                })
            {
                self.route.story.travel = Some((
                    target,
                    Point {
                        x: (d.x as f64 + d.w as f64 * 0.5) * 40.,
                        y: (d.y + 1) as f64 * 40. - 1.,
                    },
                ));
            } else {
                self.route
                    .notice(self.help_text(self.label("client.noPass", "client.noPass")));
            }
            return Ok(());
        }
        let open = !s.open;
        s.marked = false;
        if d.shot_target || matches!(d.id.as_str(), "elpanel" | "knop1") {
            s.open = open;
            s.close_in = if open { d.autoclose } else { 0 };
        }
        if d.gate && !self.gate(i, open) {
            if !open {
                self.route.states.get_mut(&self.room).unwrap()[i].close_in = 0;
                self.route
                    .notice(self.help_text(self.label("info.noClose", "info.noClose")));
            }
            return Ok(());
        }
        self.dispatch(i, "")
    }

    pub fn plant_map(&self) -> String {
        use remains_import::{BACK_X, PLANT_X, paired_room};
        let here = if self.room.0 >= BACK_X {
            paired_room(self.room)
        } else {
            self.room
        };
        let mut lines = vec![format!(
            "{}    {}",
            self.label("map.random_plant", "Plant"),
            self.help_text(self.label(
                "client.legend",
                "@ You   + Visited   E Exit   {keyMap} Close"
            ))
        )];
        for y in (0..6).take_while(|y| self.land.contains_key(&(PLANT_X, *y))) {
            let mut line = format!("{}    ", y + 1);
            for x in PLANT_X..PLANT_X + 4 {
                let key = (x, y);
                let symbol = if key == here {
                    "@"
                } else if !self.route.seen.contains(&key) {
                    "?"
                } else if self.land[&key]
                    .grid
                    .1
                    .devices
                    .iter()
                    .any(|d| d.id == "plant_exit")
                {
                    "E"
                } else {
                    "+"
                };
                line.push_str(&format!("[ {symbol} ]    "));
            }
            lines.push(line);
        }
        lines.join("\n")
    }

    pub(crate) fn checkpoint_sprites(&self) -> Vec<(Point, u32)> {
        let devices = &self.land[&self.room].grid.1.devices;
        let states = &self.route.states[&self.room];
        devices
            .iter()
            .zip(states)
            .filter(|(d, s)| {
                matches!(d.id.as_str(), "checkpoint" | "knop1" | "knop2")
                    && !s.disabled
                    && !s.broken
            })
            .take(crate::hud::MAX_CHECKPOINTS)
            .map(|(d, s)| {
                (
                    Point {
                        x: (d.x as f64 + d.w as f64 * 0.5) * 40.,
                        y: (d.y + 1) as f64 * 40. - 1.,
                    },
                    if d.id == "knop2" {
                        46 + u32::from(s.open)
                    } else if d.id == "knop1" {
                        48 + u32::from(s.open)
                    } else if d.checkpoint_main {
                        u32::from(CP_OPEN_FRAME) + 1
                    } else {
                        u32::from(s.cp_frame)
                    },
                )
            })
            .collect()
    }

    pub fn step_route(&mut self, changed: bool) -> Result<()> {
        if changed {
            self.route.seen.insert(self.room);
            self.route.map_open = false;
            self.route.notice(String::new());
            if self.room.0 >= remains_import::PLANT_X {
                let interior = self.room.0 >= remains_import::BACK_X;
                let sector = if interior {
                    remains_import::paired_room(self.room)
                } else {
                    self.room
                };
                let col = sector.0 - remains_import::PLANT_X + 1;
                let row = sector.1 + 1;
                let exit = self.land[&self.room]
                    .grid
                    .1
                    .devices
                    .iter()
                    .any(|d| d.id == "plant_exit");
                let hint = if interior {
                    self.label("client.inside", "Inside")
                } else if exit {
                    self.label("pip.retr", "Return to camp")
                } else {
                    ""
                };
                let place = self
                    .label("client.sector", "@1 / @2 / @3")
                    .replace(
                        "@1",
                        &self
                            .materials
                            .campaign
                            .expedition
                            .saturating_add(1)
                            .to_string(),
                    )
                    .replace("@2", &row.to_string())
                    .replace("@3", &col.to_string());
                let name = self.label(&format!("map.{}", crate::save::land_id(self.room)), "");
                self.route
                    .inform(format!("{name} · {place} {hint}").trim().to_owned());
            }
            for s in self.route.states.get_mut(&self.room).unwrap() {
                s.inside = false;
            }
        }
        if self.route.info_timer > 0 {
            self.route.info_timer -= 1;
            if self.route.info_timer == 0 {
                self.route.info.pop_front();
                if !self.route.info.is_empty() {
                    self.route.info_timer = 30;
                }
                self.route.revision = self.route.revision.wrapping_add(1);
            }
        }
        if self.route.timer > 0 {
            self.route.timer -= 1;
            if self.route.timer == 0 {
                self.route.hint.clear();
                self.route.revision = self.route.revision.wrapping_add(1);
            }
        }
        let p = self.world.sample(1.);
        let current_code = self.route.checkpoint_code.clone();
        for i in 0..self.land[&self.room].grid.1.devices.len() {
            let grid = &self.land[&self.room].grid;
            let d = &grid.1.devices[i];
            let state = &self.route.states[&self.room][i];
            let emit = state.marked && !state.disabled && !state.broken && state.sign_delay == 0;
            let origin = (emit && self.settings.help_mess).then(|| self.device_position(i).1);
            let s = &mut self.route.states.get_mut(&self.room).unwrap()[i];
            s.sign_pulse = s
                .sign_pulse
                .and_then(|(p, age)| (age < 19).then_some((p, age + 1)));
            if let Some(p) = origin {
                s.sign_pulse = Some((p, 0));
            }
            if s.disabled || s.broken {
                continue;
            }
            if s.marked {
                s.sign_delay = if emit { 29 } else { s.sign_delay - 1 };
            } else {
                s.sign_delay = 0;
            }
            if d.id == "checkpoint" {
                if s.cp_playing {
                    s.cp_frame = (s.cp_frame + 1).min(CP_OPEN_FRAME);
                    if s.cp_frame >= CP_OPEN_FRAME {
                        s.cp_playing = false;
                    }
                }
                if s.cp_active == 2
                    && !d.checkpoint_main
                    && s.cp_frame == CP_OPEN_FRAME
                    && current_code.as_deref().is_some_and(|code| code != d.code)
                {
                    s.cp_active = 1;
                    s.cp_frame = CP_REOPEN_FRAME;
                }
            }
            if (d.shot_target || matches!(d.id.as_str(), "elpanel" | "knop1"))
                && s.open
                && s.close_in > 0
            {
                s.close_in -= 1;
                if s.close_in == 0 {
                    s.open = false;
                }
            }
            if d.gate {
                if !s.open {
                    let loss = cells(d)
                        .map(|k| s.hp.saturating_sub(grid.0[k].hp))
                        .sum::<u32>();
                    if loss > 0 {
                        s.hp = s.hp.saturating_sub(loss);
                        if s.hp == 0 {
                            s.security.locked = 0;
                            s.marked = false;
                            let size = [d.w as f64 * 40., d.h as f64 * 40.];
                            let center = Point {
                                x: d.x as f64 * 40. + size[0] * 0.5,
                                y: (d.y + 1) as f64 * 40. - size[1] * 0.5,
                            };
                            self.combat
                                .debris(self.room, d.material, center, size, true);
                            self.gate(i, true);
                            self.route.states.get_mut(&self.room).unwrap()[i].broken = true;
                            self.dispatch(i, "die")?;
                        } else {
                            apply_gate(
                                &mut self.land.get_mut(&self.room).unwrap().grid,
                                &self.combat.original_rooms[&self.room],
                                i,
                                s,
                            );
                        }
                    }
                } else if s.close_in > 0 {
                    s.close_in -= 1;
                    if s.close_in == 0 {
                        self.gate(i, false);
                    }
                }
            } else if matches!(d.id.as_str(), "area" | "checkpoint") {
                let inside = overlaps(d, p, self.world.stats().width, self.world.height());
                if std::mem::replace(&mut s.inside, inside) || !inside {
                    continue;
                }
                if d.id == "checkpoint" {
                    if d.checkpoint_main || s.cp_active != 0 || s.security.protected() {
                        continue;
                    }
                    let first = !std::mem::replace(&mut s.activated, true);
                    let code = d.code.clone();
                    s.cp_active = 2;
                    s.cp_playing = true;
                    if first {
                        self.checkpoint_heal()?;
                        let xp = self
                            .route
                            .story
                            .game
                            .lands
                            .get(crate::save::land_id(self.room))
                            .map_or(100, |land| land.xp);
                        self.reward(f64::from(xp) * 3.)?;
                    }
                    self.route.checkpoint = Some((self.room, p));
                    self.route.checkpoint_code = Some(code);
                    self.route.autosave = true;
                    self.route
                        .inform(self.label("info.checkPoint", "Checkpoint").to_owned());
                } else {
                    let message = d.message.clone();
                    self.tutorial(&message);
                    self.dispatch(i, "")?;
                }
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use remains_sim::World;
    #[test]
    fn checkpoint_rewards_heals_animates_and_requests_save() {
        use remains_import::{Materials, Room};
        let mut grid = Grid::default();
        grid.1.devices.push(Device {
            id: "checkpoint".into(),
            code: "cp1".into(),
            x: 0,
            y: 4,
            w: 2,
            h: 3,
            ..Default::default()
        });
        let land = Land::from([(
            (0, 0),
            Room {
                name: "test".into(),
                grid,
            },
        )]);
        let mats = Materials::default();
        let world = World::with_stats(Point { x: 40., y: 200. }, mats.player_stats);
        let mut s = GameSession::new(world, (0, 0), land, mats).unwrap();
        s.combat.powers.mana = 100.;
        s.step_route(false).unwrap();
        let st = &s.route.states[&(0, 0)][0];
        assert!(st.activated && st.cp_active == 2 && st.cp_playing);
        assert_eq!(s.combat.powers.mana, 150.);
        assert_eq!(s.route.checkpoint_code.as_deref(), Some("cp1"));
        assert!(s.route.autosave);
        let xp = s.logic.rt.num(
            s.logic
                .rt
                .get(
                    s.logic.rt.get(s.logic.player.clone(), "pers").unwrap(),
                    "xpCur",
                )
                .unwrap(),
        );
        assert_eq!(xp, 300.);
        assert!(s.floaters.items.iter().any(|f| f.text == "+300xp"));
        assert!(s.floaters.items.iter().any(|f| f.text == "+50"));
        for _ in 0..50 {
            s.step_route(false).unwrap();
        }
        let st = &s.route.states[&(0, 0)][0];
        assert_eq!(st.cp_frame, crate::route::CP_OPEN_FRAME);
        assert!(!st.cp_playing);
        assert_eq!(
            s.checkpoint_sprites()[0].1,
            u32::from(crate::route::CP_OPEN_FRAME)
        );
        // Re-entering an open checkpoint does not award XP again.
        s.step_route(false).unwrap();
        let xp = s.logic.rt.num(
            s.logic
                .rt
                .get(
                    s.logic.rt.get(s.logic.player.clone(), "pers").unwrap(),
                    "xpCur",
                )
                .unwrap(),
        );
        assert_eq!(xp, 300.);
        let path = std::env::temp_dir().join(format!("remains-cp-{}.sav", std::process::id()));
        s.write_save(&path).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > 0);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn pickup_event_spawns_colored_floating_name() {
        use remains_import::{Materials, Room};
        let land = Land::from([(
            (0, 0),
            Room {
                name: "test".into(),
                grid: Grid::default(),
            },
        )]);
        let mats = Materials::default();
        let world = World::with_stats(Point { x: 400., y: 200. }, mats.player_stats);
        let mut s = GameSession::new(world, (0, 0), land, mats).unwrap();
        s.pickup_event("p32", 3).unwrap();
        let f = &s.floaters.items[0];
        assert_eq!(f.text, "p32 (3)");
        assert_eq!(f.color, crate::floaters::take_color(0));
        assert!(s.route.info.back().is_some_and(|line| line.contains("p32")));
    }

    #[test]
    fn hack_dispatch_is_room_local() {
        use remains_import::{Materials, Room};
        let room = |name: &str| {
            let mut grid = Grid::default();
            let term = Device {
                id: "term2".into(),
                command: "hack_lock".into(),
                ..Default::default()
            };
            let mut door = Device {
                hack: true,
                ..Default::default()
            };
            door.security.fixed_lock = Some(3);
            door.security.mine = 2;
            door.security.fixed_mine = true;
            let named = Device {
                uid: "named".into(),
                group: "other".into(),
                ..door.clone()
            };
            let protected = Device {
                hack: false,
                ..door.clone()
            };
            grid.1.devices = vec![term, door, named, protected];
            Room {
                name: name.into(),
                grid,
            }
        };
        let land = Land::from([((0, 0), room("a")), ((1, 0), room("b"))]);
        let mut s = GameSession::new(World::default(), (0, 0), land, Materials::default()).unwrap();
        s.use_device(0).unwrap();
        assert_eq!(
            s.combat.particles.iter().filter(|p| p.kind == 4).count(),
            20
        );
        for (coord, states) in &s.route.states {
            for (i, st) in states.iter().enumerate().skip(1) {
                let changed = *coord == (0, 0) && i != 3;
                assert_eq!(st.security.protected(), !changed);
                assert!(!st.open);
            }
        }
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_locks() {
        use winit::keyboard::KeyCode::KeyE;
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, data) = remains_import::load_route(&root).unwrap();
        let mut s = GameSession::new(
            World::with_stats(Point { x: 1460., y: 319. }, data.player_stats),
            (4, 0),
            land,
            data,
        )
        .unwrap();
        let devices = &s.land[&s.room].grid.1.devices;
        let term = devices.iter().position(|d| d.uid == "trSign7").unwrap();
        let door = devices
            .iter()
            .position(|d| d.id == "door3" && d.x == 43)
            .unwrap();
        let chest = devices
            .iter()
            .position(|d| d.id == "chest" && d.x == 45)
            .unwrap();
        let area = devices.iter().position(|d| d.uid == "trTerm").unwrap();
        assert_eq!(devices[term].command, "hack_lock");
        assert_eq!(s.route.states[&s.room][chest].security.locked, 0);
        assert_eq!(s.route.states[&s.room][term].security.lock_att, 1000);
        assert_eq!(s.route.states[&s.room][door].security.locked, 3);
        s.combat.aim_world = Some(s.device_position(term).1);
        assert_eq!(s.lock_task(term).unwrap().unwrap().0.percent(), Some(30));
        s.action(KeyE).unwrap();
        assert_eq!(s.interaction.hold.unwrap().total, 60);
        let before = s.interaction_view().unwrap();
        assert_eq!(
            before.1.as_ref().unwrap().action,
            remains_game::Action::Pick(30)
        );
        let mut hud = crate::pipbuck::PipBuck::new().unwrap();
        for _ in 0..3 {
            hud.refresh(&s).unwrap();
            assert_eq!(s.interaction_view().unwrap(), before);
        }
        assert_eq!(s.interaction.hold.unwrap().left, 60);
        s.tick(Default::default()).unwrap();
        assert!(s.interaction.hold.is_none());
        assert_eq!(s.route.states[&s.room][term].security.lock_att, 1000);
        let c = &s.logic.rt;
        c.set(
            c.get(s.logic.world.clone(), "pers").unwrap(),
            "hacker",
            5.into(),
        )
        .unwrap();
        let held = remains_sim::Input {
            interact: true,
            ..Default::default()
        };
        s.action(KeyE).unwrap();
        for _ in 0..48 {
            s.tick(held).unwrap();
        }
        assert_eq!(s.route.states[&s.room][term].security.locked, 1);
        s.tick(held).unwrap();
        assert_eq!(s.route.states[&s.room][term].security.locked, 0);
        assert_eq!(s.route.states[&s.room][door].security.locked, 3);
        s.tick(Default::default()).unwrap();
        s.action(KeyE).unwrap();
        for _ in 0..31 {
            s.tick(held).unwrap();
        }
        assert!(s.route.states[&s.room][area].disabled);
        assert_eq!(s.route.states[&s.room][door].security.locked, 0);
        assert!(!s.route.states[&s.room][door].open);
        let sparks = |s: &GameSession| s.combat.particles.iter().filter(|p| p.kind == 4).count();
        let count = sparks(&s);
        assert!(count >= 10);
        assert!(!line_clear(
            &s.land[&s.room].grid,
            Point { x: 1680., y: 285. },
            Point { x: 1800., y: 285. },
            None
        ));
        s.route.checkpoint = Some((s.room, Point { x: 1660., y: 319. }));
        s.return_to_checkpoint().unwrap();
        s.combat.aim_world = Some(s.device_position(door).1);
        s.action(KeyE).unwrap();
        assert!(s.route.states[&s.room][door].open);
        assert_eq!(sparks(&s), count);
        assert!(line_clear(
            &s.land[&s.room].grid,
            Point { x: 1680., y: 285. },
            Point { x: 1800., y: 285. },
            None
        ));
        let body = s.land[&s.room].grid.1.devices[chest].body.unwrap();
        s.route.checkpoint = Some((s.room, Point { x: 1800., y: 319. }));
        s.return_to_checkpoint().unwrap();
        s.combat.aim_world = Some(s.device_position(chest).1);
        assert!(s.available(body));
        s.action(KeyE).unwrap();
        assert!(!s.available(body));
        assert!(s.route.emptied.contains(&(s.room, body)));
        s.route.checkpoint = Some(((3, 0), Point { x: 300., y: 319. }));
        s.return_to_checkpoint().unwrap();
        s.route.checkpoint = Some(((4, 0), Point { x: 1800., y: 319. }));
        s.return_to_checkpoint().unwrap();
        assert!(!s.available(body));
        assert!(s.route.states[&s.room][door].open);
        let (land, data) = remains_import::load_route(&root).unwrap();
        let mut loaded = GameSession::new(
            World::with_stats(Point { x: 1800., y: 319. }, data.player_stats),
            (4, 0),
            land,
            data,
        )
        .unwrap();
        s.round_trip_into(&mut loaded).unwrap();
        assert!(loaded.route.states[&s.room][door].open);
        assert_eq!(loaded.route.states[&s.room][door].security.locked, 0);
        assert_eq!(loaded.route.states[&s.room][term].security.locked, 0);
        assert!(!loaded.available(body));
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_checkpoint_save_and_load() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, data) = remains_import::load_route(&root).unwrap();
        let (room, idx) = land
            .iter()
            .find_map(|(&coord, r)| {
                if remains_import::campaign_bank(coord.0).is_some() {
                    return None;
                }
                r.grid
                    .1
                    .devices
                    .iter()
                    .position(|d| d.id == "checkpoint" && !d.code.is_empty() && !d.checkpoint_main)
                    .map(|i| (coord, i))
            })
            .expect("checkpoint room");
        let d = &land[&room].grid.1.devices[idx];
        assert_eq!((d.w, d.h), (2, 3));
        let at = Point {
            x: (d.x as f64 + d.w as f64 * 0.5) * 40.,
            y: (d.y + 1) as f64 * 40. - 5.,
        };
        let code = d.code.clone();
        let mut s =
            GameSession::new(World::with_stats(at, data.player_stats), room, land, data).unwrap();
        let xp = |s: &GameSession| {
            let c = &s.logic.rt;
            c.num(
                c.get(c.get(s.logic.player.clone(), "pers").unwrap(), "xpCur")
                    .unwrap(),
            )
        };
        let before = xp(&s);
        s.step_route(false).unwrap();
        let st = &s.route.states[&room][idx];
        assert!(st.activated && st.cp_active == 2 && st.cp_playing);
        assert_eq!(s.route.checkpoint_code.as_deref(), Some(code.as_str()));
        assert!(s.route.autosave);
        assert!(xp(&s) > before);
        for _ in 0..crate::route::CP_OPEN_FRAME {
            s.step_route(false).unwrap();
        }
        let st = &s.route.states[&room][idx];
        assert_eq!(st.cp_frame, crate::route::CP_OPEN_FRAME);
        assert!(!st.cp_playing);

        let (land2, data2) = remains_import::load_route(&root).unwrap();
        let mut loaded = GameSession::new(
            World::with_stats(at, data2.player_stats),
            room,
            land2,
            data2,
        )
        .unwrap();
        s.round_trip_into(&mut loaded).unwrap();
        let st = &loaded.route.states[&room][idx];
        assert!(st.activated);
        assert_eq!(st.cp_active, 2);
        assert_eq!(st.cp_frame, crate::route::CP_OPEN_FRAME);
        assert!(!st.cp_playing);
        assert_eq!(loaded.route.checkpoint_code.as_deref(), Some(code.as_str()));
        assert_eq!(xp(&loaded), xp(&s));
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_range_wall_sparks() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, data) = remains_import::load_route(&root).unwrap();
        let room = remains_import::SHOOTING_RANGE;
        let start = crate::SCENARIOS[crate::RANGE].start;
        let mut s = GameSession::new(
            World::with_stats(start, data.player_stats),
            room,
            land,
            data,
        )
        .unwrap();
        s.reset(room, start).unwrap();
        s.equip_range().unwrap();
        s.combat.aim_world = Some(Point { x: 1620., y: 460. });
        let mut trigger = crate::controls::FireTrigger::default();
        trigger.press(s.equipped_weapon_id());
        assert!(trigger.tick(&mut s).unwrap());
        let mut bullet = s.combat.bullets.pop().unwrap();
        assert!((1..=6).contains(&bullet.effect.tip_decal));
        bullet.x = 397.;
        bullet.y = 419.;
        bullet.vx = 150.;
        bullet.vy = 0.;
        for material in [3, 1] {
            let tile = &mut s.land.get_mut(&room).unwrap().grid.0[10 * remains_import::WIDTH + 10];
            tile.phis = 1;
            tile.shelf = false;
            tile.quarter = 0;
            tile.indestructible = true;
            tile.material = material;
            s.combat.bullets.push(bullet.clone());
            s.tick_combat().unwrap();
            assert!(s.combat.bullets.is_empty());
            assert!(!s.combat.particles.iter().any(|p| p.kind == 2));
            let spark = s.combat.particles.iter().find(|p| p.kind == 3);
            assert_eq!(spark.is_some(), material == 1);
            if let Some(p) = spark {
                assert!(p.vx < 0. && (15..=19).contains(&p.life));
                let (x, y, vy) = (p.x + p.vx, p.y + p.vy, p.vy);
                s.tick_combat().unwrap();
                let p = s.combat.particles.iter().find(|p| p.kind == 3).unwrap();
                assert_eq!((p.x, p.y, p.vy), (x, y, vy + 0.7));
            }
        }
        // Repeat the same hit on destructible material. The burst spans the cell.
        bullet.effect.destruction = Some(10000.);
        for material in 1..=7 {
            s.combat.particles.clear();
            let tile = &mut s.land.get_mut(&room).unwrap().grid.0[10 * WIDTH + 10];
            tile.phis = 1;
            tile.indestructible = false;
            tile.hp = 5;
            tile.threshold = 0;
            tile.material = material;
            s.combat.bullets.push(bullet.clone());
            s.tick_combat().unwrap();
            let pieces: Vec<_> = s.combat.particles.iter().filter(|p| p.kind == 2).collect();
            assert_eq!(pieces.len(), if material == 7 { 10 } else { 6 });
            assert!(pieces.iter().all(|p| p.fragment / 5 + 1 == material
                && (400.0..440.).contains(&p.x)
                && (400.0..440.).contains(&p.y)));
            let p = pieces[0];
            let next = (
                p.x + p.vx,
                p.y + p.vy,
                if material == 7 {
                    p.vy * 0.92
                } else {
                    p.vy + 1.
                },
            );
            s.tick_combat().unwrap();
            let p = s.combat.particles.iter().find(|p| p.kind == 2).unwrap();
            assert_eq!((p.x, p.y, p.vy), next);
        }

        // Direct contact plus blast over two cells must not count the first tile twice.
        s.combat.particles.clear();
        let grid = &mut s.land.get_mut(&room).unwrap().grid;
        for i in [10, 11] {
            let t = &mut grid.0[10 * WIDTH + i];
            t.material = 4;
            t.hp = 5;
            t.threshold = 0;
            t.indestructible = false;
            t.phis = 1;
        }
        let mut blast = bullet.clone();
        blast.effect.blast = 1.;
        blast.effect.radius = 70.;
        s.combat.bullets.push(blast);
        s.tick_combat().unwrap();
        assert_eq!(
            s.combat
                .particles
                .iter()
                .filter(|p| p.kind == 2 && p.fragment / 5 == 3)
                .count(),
            12
        );

        // Two lethal hits on different cells in one tick still kill one wooden door.
        let room = (1, 0);
        s.reset(room, Point { x: 1400., y: 640. }).unwrap();
        let devices = &s.land[&room].grid.1.devices;
        let door = devices.iter().position(|d| d.id == "door1").unwrap();
        assert_eq!(devices[door].material, 3);
        s.combat.particles.clear();
        bullet.room = room;
        for y in [580., 620.] {
            bullet.x = 1519.;
            bullet.y = y;
            bullet.vx = 20.;
            s.combat.bullets.push(bullet.clone());
        }
        s.tick_combat().unwrap();
        assert!(!s.combat.particles.iter().any(|p| p.kind == 2));
        s.step_route(false).unwrap();
        assert!(s.route.states[&room][door].broken);
        s.step_route(false).unwrap();
        let pieces: Vec<_> = s.combat.particles.iter().filter(|p| p.kind == 2).collect();
        assert_eq!(pieces.len(), 12);
        assert!(pieces.iter().all(|p| (10..15).contains(&p.fragment)
            && (1520.0..1560.).contains(&p.x)
            && (560.0..640.).contains(&p.y)));

        s.combat.particles.clear();
        let y = ((640. - s.world.height() * 0.48) / 40.) as usize;
        let grid = &mut s.land.get_mut(&room).unwrap().grid;
        grid.0[y * WIDTH + 35] = Default::default();
        let tile = &mut grid.0[y * WIDTH + 36];
        tile.phis = 1;
        tile.hp = 1;
        tile.indestructible = false;
        tile.threshold = 0;
        tile.material = 5;
        assert!(s.kick(false, false).unwrap());
        for _ in 0..8 {
            s.tick_combat().unwrap();
        }
        assert_eq!(
            s.combat
                .particles
                .iter()
                .filter(|p| p.kind == 2 && p.fragment / 5 == 4)
                .count(),
            6
        );
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_range_motion() {
        use crate::controls::{Action, Controls, FireTrigger};
        use remains_sim::Support;
        use winit::keyboard::KeyCode;
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, data) = remains_import::load_route(&root).unwrap();
        let room = remains_import::SHOOTING_RANGE;
        let start = crate::SCENARIOS[crate::RANGE].start;
        let mut s = GameSession::new(
            World::with_stats(start, data.player_stats),
            room,
            land,
            data,
        )
        .unwrap();
        s.reset(room, start).unwrap();
        s.equip_range().unwrap();
        let mut controls = Controls::default();
        controls.set_layout(s.keymap().clone());
        let mut trigger = FireTrigger::default();
        let mut shoot = |s: &mut GameSession, controls: &Controls| {
            assert!(!controls.held(Action::Cast));
            let loaded = s.logic.armory.borrow().active().unwrap().loaded;
            let count = s.combat.bullets.len();
            s.combat.aim_world = Some(Point { x: 1620., y: 460. });
            trigger.press(s.equipped_weapon_id());
            trigger.release();
            assert!(trigger.tick(s).unwrap());
            assert_eq!(s.logic.armory.borrow().active().unwrap().loaded, loaded - 1);
            assert_eq!(s.combat.bullets.len(), count + 1);
            assert!(s.combat.bullets.last().unwrap().vx > 0.);
        };
        for _ in 0..20 {
            s.tick(controls.consume()).unwrap();
        }
        controls.key(KeyCode::KeyD, true);
        controls.key(KeyCode::ShiftLeft, true);
        for _ in 0..7 {
            s.tick(controls.consume()).unwrap();
        }
        assert!(s.world.velocity().x > 0. && s.world.running());
        shoot(&mut s, &controls);
        controls.key(KeyCode::ShiftLeft, false);
        controls.key(KeyCode::KeyD, false);
        controls.key(KeyCode::Space, true);
        for _ in 0..7 {
            s.tick(controls.consume()).unwrap();
        }
        assert_eq!(s.world.support(), Support::Air);
        assert!(s.world.velocity().y < 0.);
        shoot(&mut s, &controls);
        controls.key(KeyCode::Space, false);
        for _ in 0..30 {
            s.tick(controls.consume()).unwrap();
            if s.world.velocity().y > 0. && s.combat.cooldown == 0 {
                break;
            }
        }
        assert_eq!(s.world.support(), Support::Air);
        assert!(s.world.velocity().y > 0.);
        shoot(&mut s, &controls);
        s.enable_flight().unwrap();
        controls.key(KeyCode::Space, true);
        for _ in 0..7 {
            s.tick(controls.consume()).unwrap();
        }
        assert!(s.world.flying());
        shoot(&mut s, &controls);
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_range_trigger() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, data) = remains_import::load_route(&root).unwrap();
        let room = remains_import::SHOOTING_RANGE;
        let start = crate::SCENARIOS[crate::RANGE].start;
        let mut s = GameSession::new(
            World::with_stats(start, data.player_stats),
            room,
            land,
            data,
        )
        .unwrap();
        s.equip_range().unwrap();
        let mut trigger = crate::controls::FireTrigger::default();
        let mut shots = Vec::new();
        for tick in 0..27 {
            match tick {
                0 => trigger.press(s.equipped_weapon_id()),
                10 => trigger.release(),
                11 | 15 | 21 => {
                    trigger.press(s.equipped_weapon_id());
                    trigger.release();
                }
                _ => {}
            }
            if trigger.tick(&mut s).unwrap() {
                shots.push(tick);
            }
            s.tick_combat().unwrap();
        }
        // Hold once, tap three ticks early, then four ticks early (expires).
        assert_eq!(shots, [0, 11, 18]);
        assert_eq!(s.logic.armory.borrow().active().unwrap().loaded, 9);

        // Recorded p10mm input: press at cooldown 4, release after the
        // cooldown reaches zero but before the next trigger poll.
        shots.clear();
        for tick in 0..23 {
            match tick {
                0 | 3 | 10 => trigger.press(s.equipped_weapon_id()),
                1 | 7 | 13 => trigger.release(),
                _ => {}
            }
            if trigger.tick(&mut s).unwrap() {
                shots.push(tick);
            }
            s.tick_combat().unwrap();
        }
        // Release at tick 13 is one tick too early and must expire.
        assert_eq!(shots, [0, 7]);
        assert_eq!(s.logic.armory.borrow().active().unwrap().loaded, 7);
        trigger.press(s.equipped_weapon_id());
        trigger.release();
        s.logic.receive("smg9", 1, &s.materials).unwrap();
        s.logic.receive("p9", 48, &s.materials).unwrap();
        s.logic.select_weapon("smg9").unwrap();
        s.begin_reload().unwrap();
        for _ in 0..45 {
            s.tick_combat().unwrap();
        }
        assert!(!trigger.tick(&mut s).unwrap());
        trigger.press(s.equipped_weapon_id());
        shots.clear();
        for tick in 0..14 {
            if tick == 9 {
                trigger.release();
            }
            if trigger.tick(&mut s).unwrap() {
                shots.push(tick);
            }
            s.tick_combat().unwrap();
        }
        assert_eq!(shots, [0, 3, 6]);
        assert_eq!(s.logic.armory.borrow().active().unwrap().loaded, 21);
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_range() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, data) = remains_import::load_route(&root).unwrap();
        let room = remains_import::SHOOTING_RANGE;
        let start = crate::SCENARIOS[crate::RANGE].start;
        let mut s = GameSession::new(
            World::with_stats(start, data.player_stats),
            room,
            land,
            data,
        )
        .unwrap();
        s.reset(room, start).unwrap();
        s.equip_range().unwrap();
        for _ in 0..30 {
            s.tick(Default::default()).unwrap();
        }
        assert!(
            (s.world.sample(1.).y - start.y).abs() < 3.,
            "{:?}",
            s.world.sample(1.)
        );
        let devices = &s.land[&room].grid.1.devices;
        let find = |name: &str| devices.iter().position(|d| d.uid == name).unwrap();
        let grid = &s.land[&room].grid;
        let eye = s.world.eye_pos();
        let mut light = remains_sim::lighting::LightMap::new(true);
        light.reveal_instant(grid, eye.x, eye.y);
        for (barrier, beyond) in [(19, 17), (28, 30)] {
            let tile = grid.at(barrier, 12);
            assert_ne!(tile.phis, 0);
            assert_eq!(tile.opacity(), 0.1);
            assert!(light.visibility(beyond, 12) > 0.75);
        }
        assert_eq!(light.visibility(45, 12), 0.);
        let first = find("buttons6F1");
        let door = devices
            .iter()
            .position(|d| d.gate && d.group == "a1")
            .unwrap();
        let button = devices.iter().position(|d| d.id == "knop1").unwrap();
        let prizes: Vec<_> = devices
            .iter()
            .enumerate()
            .filter(|(_, d)| d.prize)
            .map(|(i, _)| i)
            .collect();
        let targets = (1..=6)
            .map(|n| find(&format!("buttons6F{n}")))
            .collect::<Vec<_>>();
        assert_eq!(prizes.len(), 2);
        assert!(s.route.states[&room][prizes[0]].security.protected());
        assert_eq!(s.nearby_device().map(|p| p.0), Some(button));
        s.action(winit::keyboard::KeyCode::KeyE).unwrap();
        s.combat.aim_world = Some(s.device_position(first).1);
        assert!(s.fire().unwrap());
        for _ in 0..10 {
            s.tick_combat().unwrap();
        }
        assert!(s.route.states[&room][first].open);
        assert!(s.route.states[&room][door].open);
        for _ in 0..120 {
            s.step_route(false).unwrap();
        }
        assert!(!s.route.states[&room][door].open);
        assert!(!s.route.states[&room][first].open);
        s.action(winit::keyboard::KeyCode::KeyE).unwrap();
        for i in targets {
            s.combat.aim_world = Some(s.device_position(i).1);
            assert!(s.fire().unwrap());
            for _ in 0..10 {
                s.tick(Default::default()).unwrap();
            }
            assert!(
                s.route.states[&room][i].open,
                "{}",
                s.land[&room].grid.1.devices[i].uid
            );
        }
        for i in prizes {
            assert!(!s.route.states[&room][i].security.protected());
            let center = s.device_position(i).1;
            let nearby = s
                .combat
                .particles
                .iter()
                .filter(|p| {
                    p.kind == 4 && (p.x - center.x).abs() <= 60. && (p.y - center.y).abs() <= 60.
                })
                .count();
            assert_eq!(nearby, 10);
        }
        for _ in 0..17 {
            s.tick_combat().unwrap();
        }
        assert!(!s.combat.particles.iter().any(|p| p.kind == 4));
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_route() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, data) = remains_import::load_route(&root).unwrap();
        let mut s = GameSession::new(
            World::with_stats(Point { x: 300., y: 639. }, data.player_stats),
            (0, 0),
            land,
            data,
        )
        .unwrap();
        s.step_route(false).unwrap();
        assert!(s.route.hint.contains('A'), "{}", s.route.hint);
        let mut hud = crate::pipbuck::PipBuck::new().unwrap();
        hud.refresh(&s).unwrap();
        s.route.checkpoint = Some(((2, 0), Point { x: 710., y: 639. }));
        s.return_to_checkpoint().unwrap();
        let i = s.land[&s.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.uid == "begDoor")
            .unwrap();
        assert_eq!(s.route.states[&s.room][i].security.locked, 0);
        let d = &s.land[&s.room].grid.1.devices[i];
        let left = d.x as f64 * 40.;
        let right = (d.x + d.w) as f64 * 40.;
        let feet = (d.y + 1) as f64 * 40. - 1.;
        let size = Point { x: 55., y: 70. };
        let walk = |grid: &Grid| {
            let mut motion = remains_sim::impulse::Motion::default();
            let mut pos = Point {
                x: left - 40.,
                y: feet,
            };
            for _ in 0..55 {
                motion.drive.x = 2.5;
                motion.step(grid, &mut pos, size, false, false, 0.);
            }
            pos
        };
        let ray_start = Point {
            x: left - 40.,
            y: feet - 45.,
        };
        let ray_end = Point {
            x: right + 40.,
            y: feet - 45.,
        };
        let gate_center = Point {
            x: (left + right) * 0.5,
            y: ray_start.y,
        };
        let grid = &s.land[&s.room].grid;
        assert!(!line_clear(grid, ray_start, ray_end, None));
        assert!(line_clear(grid, ray_start, gate_center, Some(d)));
        let blocked = walk(grid);
        assert!(blocked.x + size.x * 0.5 <= left + 1., "{blocked:?}");
        assert!(s.gate(i, true));
        let grid = &s.land[&s.room].grid;
        assert!(line_clear(grid, ray_start, ray_end, None));
        let passed = walk(grid);
        assert!(passed.x - size.x * 0.5 >= right, "{passed:?}");
        s.route.checkpoint = Some(((2, 1), Point { x: 340., y: 719. }));
        s.return_to_checkpoint().unwrap();
        let button = s.land[&s.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.shot_target)
            .unwrap();
        s.hit_switch(button).unwrap();
        let j = s.land[&s.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.uid == "trMDoor")
            .unwrap();
        assert_eq!(s.route.states[&s.room][j].security.locked, 0);
        assert!(s.route.states[&(2, 0)][i].open);
        s.route.checkpoint = Some(((3, 2), Point { x: 1850., y: 790. }));
        s.return_to_checkpoint().unwrap();
        s.tick(Default::default()).unwrap();
        assert_eq!(s.room, (remains_import::SURFACE_X, 1));
    }
}
