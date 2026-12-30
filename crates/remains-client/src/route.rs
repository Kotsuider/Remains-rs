use crate::session::GameSession;
use remains_import::{Coord, Device, Grid, Land, WIDTH};
use remains_logic::Result;
use remains_sim::Point;
use std::collections::HashMap;

#[derive(Default)]
pub struct Route {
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
    pub locked: u8,
    pub marked: bool,
    pub(crate) inside: bool,
    pub(crate) disabled: bool,
    pub(crate) pos: Option<Point>,
    pub(crate) close_in: u32,
    pub(crate) hp: u32,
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
        if !state.open {
            t.phis = 1;
            t.shelf = false;
            t.quarter = 0;
            t.slope = 0;
            t.stair = 0;
            t.hp = state.hp;
            t.threshold = d.threshold;
        }
    }
}

const ACTION_DISTANCE_SQUARED: f64 = 40_000.;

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

fn overlaps(d: &Device, p: Point, w: f64, h: f64) -> bool {
    p.x + w * 0.5 > d.x as f64 * 40.
        && p.x - w * 0.5 < (d.x + d.w) as f64 * 40.
        && p.y > ((d.y + 1) as f64 - d.h as f64) * 40.
        && p.y - h < (d.y + 1) as f64 * 40.
}

impl Route {
    pub fn load(land: &mut Land, originals: &mut HashMap<Coord, Grid>) -> Self {
        let mut route = Self::default();
        for (&coord, r) in land {
            let mut states = Vec::new();
            for i in 0..r.grid.1.devices.len() {
                let d = &r.grid.1.devices[i];
                let st = State {
                    open: d.open,
                    disabled: d.disabled,
                    locked: d.locked,
                    hp: d.hp,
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
    fn tutorial(&mut self, key: &str) {
        if let Some(text) = self
            .materials
            .ui
            .as_ref()
            .and_then(|ui| ui.labels.get(&format!("txt.{key}")))
        {
            self.route.notice(text.clone());
        }
    }

    fn gate(&mut self, i: usize, open: bool) -> bool {
        let d = &self.land[&self.room].grid.1.devices[i];
        let st = &mut self.route.states.get_mut(&self.room).unwrap()[i];
        if !d.gate || st.broken || st.locked > 0 {
            return false;
        }
        if !open
            && (overlaps(
                d,
                self.world.sample(1.),
                self.world.stats().width,
                self.world.height(),
            ) || self.objects[&self.room]
                .bodies
                .iter()
                .any(|b| !b.spec.fixed && overlaps(d, b.pos, b.spec.width, b.spec.height))
                || self.combat.enemies.iter().any(|e| {
                    !e.dead
                        && e.room == self.room
                        && overlaps(d, Point { x: e.x, y: e.y }, e.spec.width, e.spec.height)
                }))
        {
            if d.autoclose > 0 && st.close_in == 0 {
                st.close_in = 5;
            }
            return false;
        }
        st.open = open;
        st.close_in = if open { d.autoclose } else { 0 };
        apply_gate(
            &mut self.land.get_mut(&self.room).unwrap().grid,
            &self.combat.original_rooms[&self.room],
            i,
            st,
        );
        self.combat.room_dirty = true;
        true
    }

    fn dispatch(&mut self, i: usize, event: &str) -> Result<()> {
        let actions = self.land[&self.room].grid.1.devices[i].actions.clone();
        let d = &self.land[&self.room].grid.1.devices[i];
        if event.is_empty() && !d.group.is_empty() && !d.command.is_empty() {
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
                self.command_device(j, &command, "");
            }
        }
        self.run_actions(Some(i), &actions, event)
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
    pub fn pickup_event(&mut self, id: &str) -> Result<()> {
        self.route
            .inform(format!("Получено — {}", self.item_name(id)));
        if id == "key_sewer" {
            self.stage("storyMain", 3)?;
        }
        if matches!(id, "key_sewer" | "key_raiders") {
            for (coord, r) in &self.land {
                for (i, d) in r.grid.1.devices.iter().enumerate() {
                    if d.key == id {
                        self.route.states.get_mut(coord).unwrap()[i].locked = 0;
                    }
                }
            }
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
                "perk" if a.value == "levitation" => {
                    self.combat.powers.levitation = true;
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
            self.command_device(j, &a.action, &a.value);
        }
        Ok(())
    }
    fn command_device(&mut self, j: usize, action: &str, value: &str) {
        let state = &mut self.route.states.get_mut(&self.room).unwrap()[j];
        match action {
            "off" => {
                state.disabled = true;
                state.marked = false;
            }
            "onoff" => state.disabled = !state.disabled,
            "on" => state.disabled = false,
            "sign" => state.marked = value != "0",
            "unlock" => state.locked = 0,
            "open" | "close" | "swap" => {
                let open = if action == "swap" {
                    !state.open
                } else {
                    action == "open"
                };
                self.gate(j, open);
            }
            _ => {}
        }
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

    pub fn body_enabled(&self, body: usize) -> bool {
        self.land[&self.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.body == Some(body))
            .is_none_or(|i| {
                let s = &self.route.states[&self.room][i];
                !s.disabled && s.locked == 0
            })
    }

    pub(crate) fn action_distance(
        &self,
        base: Point,
        target: Point,
        gate: Option<&Device>,
    ) -> Option<f64> {
        let feet = self.world.sample(1.);
        let distance = (feet.x - base.x).powi(2) + (feet.y - base.y).powi(2);
        (distance <= ACTION_DISTANCE_SQUARED
            && line_clear(
                &self.land[&self.room].grid,
                Point {
                    x: feet.x,
                    y: feet.y - self.world.height() * 0.75,
                },
                target,
                gate,
            ))
        .then_some(distance)
    }

    pub fn nearby_device(&self) -> Option<(usize, &'static str)> {
        self.device_at(None)
    }
    pub(crate) fn device_at(&self, aim: Option<Point>) -> Option<(usize, &'static str)> {
        let p = self.world.sample(1.);
        self.land[&self.room]
            .grid
            .1
            .devices
            .iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let st = &self.route.states[&self.room][i];
                if st.disabled
                    || st.broken
                    || matches!(d.id.as_str(), "platform1" | "grate" | "septum")
                {
                    return None;
                }
                let label = if d.id == "wmap" {
                    "Карта мира"
                } else if d.id == "camp_trial" {
                    "Лагерь в канализации"
                } else if d.id == "sewer_exit" {
                    "Выход из канализации"
                } else if d.id == "route_back" && self.room == (remains_import::NIO_X - 1, 0) {
                    "НИО — выбор пути"
                } else if d.id == "indoor4" && self.room == (remains_import::NIO_BACK - 1, 0) {
                    "Назад в НИО"
                } else if d.id == "route_back" && self.room == remains_import::CAMP_TRIAL {
                    "Назад в канализацию"
                } else if d.id == "route_back"
                    || (d.id == "checkpoint"
                        && remains_import::campaign_bank(self.room.0).is_some())
                {
                    "В лагерь"
                } else if d.id == "plant_exit" {
                    "Выход с завода"
                } else if d.id == "checkpoint" && self.room == (remains_import::PLANT_X, 0) {
                    "Вернуться в лагерь"
                } else if !d.npc.is_empty() {
                    if self.room.0 == remains_import::SURFACE_X + 12
                        && self.combat.enemies.iter().any(|e| !e.dead)
                    {
                        return None;
                    }
                    if d.npc == "calam" && self.route.story.read.contains("dialCalam2") {
                        "В лагерь"
                    } else {
                        "Поговорить"
                    }
                } else if d.id.starts_with("indoor") && st.locked == 0 {
                    "Перейти"
                } else if st.locked >= 3 {
                    "Нужен переключатель"
                } else if st.locked > 0 {
                    "Вскрыть замок"
                } else if d.gate {
                    if st.open {
                        "Закрыть"
                    } else {
                        "Открыть"
                    }
                } else if d.id == "elpanel" {
                    if st.open {
                        "Включить питание"
                    } else {
                        "Отключить питание"
                    }
                } else if d.id.starts_with("knop") {
                    "Нажать кнопку"
                } else if d.id.starts_with("term") {
                    "Терминал"
                } else {
                    return None;
                };
                let pos = st
                    .pos
                    .or_else(|| d.body.map(|b| self.objects[&self.room].bodies[b].pos))
                    .unwrap_or(Point {
                        x: (d.x as f64 + d.w as f64 * 0.5) * 40.,
                        y: (d.y + 1) as f64 * 40.,
                    });
                if let Some(at) = aim {
                    let (w, h) = if let Some(body) = d.body {
                        let b = &self.objects[&self.room].bodies[body];
                        (b.spec.width, b.spec.height)
                    } else if !d.npc.is_empty() {
                        (65., 85.)
                    } else {
                        (d.w as f64 * 40., d.h as f64 * 40.)
                    };
                    if (at.x - pos.x).abs() > w * 0.5 + 6.
                        || !(pos.y - h - 6. ..=pos.y + 6.).contains(&at.y)
                    {
                        return None;
                    }
                }
                let target = Point {
                    x: pos.x,
                    y: pos.y - d.h as f64 * 20.,
                };
                if aim.is_some() {
                    return self
                        .action_distance(pos, target, Some(d))
                        .map(|distance| (i, label, distance));
                }
                if d.gate {
                    self.action_distance(pos, target, Some(d))?;
                }
                let dx = (p.x - pos.x).abs();
                let dy = (p.y - self.world.height() * 0.5 - pos.y + d.h as f64 * 20.).abs();
                (dx < 65. + 20. * d.w as f64 && dy < 55. + 20. * d.h as f64).then_some((
                    i,
                    label,
                    dx + dy,
                ))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(i, label, _)| (i, label))
    }

    pub fn use_device(&mut self, i: usize) -> Result<()> {
        let d = &self.land[&self.room].grid.1.devices[i];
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
        if s.locked >= 3 {
            self.route
                .notice("Проход заблокирован. Найдите переключатель.".into());
            return Ok(());
        }
        if s.locked > 0 {
            s.locked -= 1;
            let done = s.locked == 0;
            self.route.notice(
                if done {
                    "Замок открыт."
                } else {
                    "Замок поддаётся. Нажмите F ещё раз."
                }
                .into(),
            );
            return Ok(());
        }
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
                self.route.notice("Нет прохода.".into());
            }
            return Ok(());
        }
        let open = !s.open;
        s.marked = false;
        if d.id == "elpanel" {
            s.open = open;
            s.close_in = if open { d.autoclose } else { 0 };
        }
        if d.id.starts_with("term") && d.actions.is_empty() && d.group.is_empty() {
            if let Some(j) = self.land[&self.room]
                .grid
                .1
                .devices
                .iter()
                .position(|g| g.id == "door3" && g.uid.is_empty())
            {
                self.route.states.get_mut(&self.room).unwrap()[j].locked = 0;
                self.route.notice("Дверь разблокирована.".into());
            } else if d.actions.is_empty() {
                self.route
                    .notice("Диалог терминала пока недоступен.".into());
            }
        }
        if d.gate && !self.gate(i, open) {
            if !open {
                self.route.states.get_mut(&self.room).unwrap()[i].close_in = 0;
                self.route.notice("Дверь занята.".into());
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
        let mut lines = vec!["Завод    @ вы    + посещено    E выход    M закрыть".to_string()];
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
                    " — внутри"
                } else if exit {
                    " — выход в лагерь"
                } else {
                    ""
                };
                self.route.inform(format!(
                    "Завод · ярус {}, этаж {row}, сектор {col}{hint}",
                    self.materials.campaign.expedition.saturating_add(1)
                ));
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
        for i in 0..self.land[&self.room].grid.1.devices.len() {
            let grid = &self.land[&self.room].grid;
            let d = &grid.1.devices[i];
            let s = &mut self.route.states.get_mut(&self.room).unwrap()[i];
            if s.disabled || s.broken {
                continue;
            }
            if d.id == "elpanel" && s.open && s.close_in > 0 {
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
                            s.locked = 0;
                            s.marked = false;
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
                    let first = !std::mem::replace(&mut s.activated, true);
                    let code = d.code.clone();
                    if first
                        && self.combat.campaign
                        && let Some(land) = self
                            .route
                            .story
                            .game
                            .lands
                            .get(crate::save::land_id(self.room))
                    {
                        self.reward(f64::from(land.xp) * 3.)?;
                    }
                    self.route.checkpoint = Some((self.room, p));
                    self.route.checkpoint_code = Some(code);
                    self.route.autosave = true;
                    self.route.notice("Контрольная точка".into());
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
        assert_eq!(s.route.states[&s.room][i].locked, 0);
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
        let (button, _) = s.nearby_device().unwrap();
        s.use_device(button).unwrap();
        let j = s.land[&s.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.uid == "trMDoor")
            .unwrap();
        assert_eq!(s.route.states[&s.room][j].locked, 0);
        assert!(s.route.states[&(2, 0)][i].open);
        s.route.checkpoint = Some(((3, 2), Point { x: 1850., y: 790. }));
        s.return_to_checkpoint().unwrap();
        s.tick(Default::default()).unwrap();
        assert_eq!(s.room, (remains_import::SURFACE_X, 1));
    }
}
