use crate::session::GameSession;
use remains_import::{Coord, Device, Grid, Land, WIDTH};
use remains_logic::Result;
use remains_sim::Point;
use std::collections::HashMap;

#[derive(Default)]
pub struct Route {
    pub states: HashMap<Coord, Vec<State>>,
    pub checkpoint: Option<(Coord, Point)>,
    pub hint: String,
    pub revision: u32,
    timer: u16,
    pub surface_pending: bool,
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    pub broken: bool,
    pub locked: u8,
    pub marked: bool,
    inside: bool,
    disabled: bool,
    close_in: u32,
    hp: u32,
}

fn cells(d: &Device) -> impl Iterator<Item = usize> + '_ {
    ((d.y + 1).saturating_sub(d.h)..=d.y)
        .flat_map(move |y| (d.x..(d.x + d.w).min(WIDTH)).map(move |x| y * WIDTH + x))
}

fn apply_gate(grid: &mut Grid, original: &Grid, i: usize, state: &State) {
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
    fn notice(&mut self, s: String) {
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
                        && overlaps(d, Point { x: e.x, y: e.y }, 50., 70.)
                }))
        {
            st.close_in = 5;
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
        self.run_actions(Some(i), &actions, event)
    }
    pub fn pickup_event(&mut self, id: &str) -> Result<()> {
        if self.room.0 < remains_import::SURFACE_X
            && let Some(actions) = self.materials.pickups.get(id).cloned()
        {
            self.run_actions(None, &actions, "")?;
        }
        Ok(())
    }
    fn run_actions(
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
                    self.enable_flight()?;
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
            let state = &mut self.route.states.get_mut(&self.room).unwrap()[j];
            match a.action.as_str() {
                "off" => {
                    state.disabled = true;
                    state.marked = false;
                }
                "on" => state.disabled = false,
                "sign" => state.marked = a.value != "0",
                "unlock" => state.locked = 0,
                "open" | "close" | "swap" => {
                    let open = if a.action == "swap" {
                        !state.open
                    } else {
                        a.action == "open"
                    };
                    self.gate(j, open);
                }
                _ => {}
            }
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

    pub fn nearby_device(&self) -> Option<(usize, &'static str)> {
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
                let label = if st.locked >= 3 {
                    "Нужен переключатель"
                } else if st.locked > 0 {
                    "Вскрыть замок"
                } else if d.gate {
                    if st.open {
                        "Закрыть"
                    } else {
                        "Открыть"
                    }
                } else if d.id.starts_with("knop") {
                    "Нажать кнопку"
                } else if d.id.starts_with("term") {
                    "Терминал"
                } else {
                    return None;
                };
                let pos = d
                    .body
                    .map(|b| self.objects[&self.room].bodies[b].pos)
                    .unwrap_or(Point {
                        x: (d.x as f64 + d.w as f64 * 0.5) * 40.,
                        y: (d.y + 1) as f64 * 40.,
                    });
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
        let open = !s.open;
        s.marked = false;
        if d.id.starts_with("term") {
            if let Some(j) = self.land[&self.room]
                .grid
                .1
                .devices
                .iter()
                .position(|g| g.id == "door3" && g.uid.is_empty())
            {
                self.route.states.get_mut(&self.room).unwrap()[j].locked = 0;
                self.route.notice("Дверь разблокирована.".into());
            } else if d.actions.iter().all(|a| a.action == "dialog") {
                self.route
                    .notice("Диалог терминала пока недоступен.".into());
            }
        }
        if d.gate && !self.gate(i, open) {
            return Ok(());
        }
        self.dispatch(i, "")
    }

    pub fn step_route(&mut self, changed: bool) -> Result<()> {
        if changed {
            self.route.notice(String::new());
            for s in self.route.states.get_mut(&self.room).unwrap() {
                s.inside = false;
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
                    self.route.checkpoint = Some((self.room, p));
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
        assert!(s.gate(i, true));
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
