use super::Target;
use crate::{
    route::{ACTION_DISTANCE_SQUARED, line_clear},
    session::GameSession,
};
use remains_import::Device;
use remains_sim::Point;
impl GameSession {
    pub fn body_enabled(&self, body: usize) -> bool {
        self.land[&self.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.body == Some(body))
            .is_none_or(|i| {
                let s = &self.route.states[&self.room][i];
                !s.disabled && !s.broken && !s.security.protected()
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

    pub(crate) fn device_position(&self, i: usize) -> (Point, Point) {
        let st = &self.route.states[&self.room][i];
        let d = &self.land[&self.room].grid.1.devices[i];
        let body = d.body.map(|b| &self.objects[&self.room].bodies[b]);
        let pos = st.pos.or_else(|| body.map(|b| b.pos)).unwrap_or(Point {
            x: (d.x as f64 + d.w as f64 * 0.5) * 40.,
            y: (d.y + 1) as f64 * 40.,
        });
        (
            pos,
            Point {
                x: pos.x,
                y: pos.y - body.map_or(d.h as f64 * 20., |b| b.spec.height * 0.5),
            },
        )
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
                if d.remote_only
                    || d.shot_target
                    || st.disabled
                    || st.broken
                    || d.body
                        .is_some_and(|b| self.objects[&self.room].bodies[b].disabled)
                    || matches!(d.id.as_str(), "platform1" | "grate" | "septum")
                {
                    return None;
                }
                let label = if d.id == "wmap" {
                    "obj.wmap"
                } else if d.id == "camp_trial" {
                    "client.sewerCamp"
                } else if d.id == "sewer_exit" {
                    "client.sewerExit"
                } else if d.id == "route_back" && self.room == (remains_import::NIO_X - 1, 0) {
                    "map.nio"
                } else if d.id == "indoor4" && self.room == (remains_import::NIO_BACK - 1, 0) {
                    "client.backNio"
                } else if d.id == "route_back" && self.room == remains_import::CAMP_TRIAL {
                    "client.backSewer"
                } else if d.id == "route_back"
                    || (d.id == "checkpoint"
                        && remains_import::campaign_bank(self.room.0).is_some())
                {
                    "pip.retr"
                } else if d.id == "plant_exit" {
                    "client.plantExit"
                } else if d.id == "checkpoint" && self.room == (remains_import::PLANT_X, 0) {
                    "pip.retr"
                } else if !d.npc.is_empty() {
                    if self.room.0 == remains_import::SURFACE_X + 12
                        && self.combat.enemies.iter().any(|e| !e.dead)
                    {
                        return None;
                    }
                    if d.npc == "calam" && self.route.story.read.contains("dialCalam2") {
                        "pip.retr"
                    } else {
                        "gui.dial"
                    }
                } else if d.id.starts_with("indoor") && st.security.locked == 0 {
                    "gui.comein"
                } else if st.security.mine > 0 {
                    "gui.disarm"
                } else if st.security.locked >= 100 || (st.security.locked > 0 && d.lock_tip == 0) {
                    "client.switch"
                } else if st.security.locked > 0 {
                    "gui.unlock"
                } else if d.gate {
                    if st.open { "gui.close" } else { "gui.open" }
                } else if d.id == "elpanel" {
                    if st.open {
                        "gui.activate"
                    } else {
                        "gui.shutoff"
                    }
                } else if d.id.starts_with("knop") {
                    "gui.press"
                } else if d.id.starts_with("term") {
                    "obj.term"
                } else {
                    return None;
                };
                let (pos, target) = self.device_position(i);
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
                if aim.is_some() || self.requires_hold(i) {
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

    pub(super) fn aimed_target(&self, at: Point) -> Option<Target> {
        // Adjacent sprites can overlap. Pick the closest reachable one.
        if let Some(i) = self.aimed_drop(at) {
            Some(Target::Drop(i))
        } else if let Some(i) = self.objects[&self.room]
            .bodies
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let width = if b.spec.id == "wallcab" {
                    b.spec.cells * 40.
                } else {
                    b.spec.width
                };
                ((at.x - b.pos.x).abs() <= width * 0.5 + 4.
                    && (b.pos.y - b.spec.height - 4. ..=b.pos.y + 4.).contains(&at.y)
                    && !self.land[&self.room].grid.1.boxes[i].contents.is_empty()
                    && self.body_enabled(i)
                    && self.available(i)
                    && self.pickup_distance(i).is_some())
                .then_some((
                    i,
                    (at.x - b.pos.x).hypot(at.y - b.pos.y + b.spec.height * 0.5),
                ))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
        {
            Some(Target::Container(i))
        } else {
            self.device_at(Some(at))
                .map(|(i, label)| Target::Device(i, label))
        }
    }

    pub(crate) fn target(&self) -> Option<Target> {
        if let Some(h) = self.interaction.hold
            && h.id == self.device_id(h.id.slot)
        {
            return Some(Target::Device(h.id.slot, ""));
        }
        self.combat
            .aim_world
            .and_then(|at| self.aimed_target(at))
            .or_else(|| self.nearby_drop().map(Target::Drop))
            .or_else(|| self.nearby().map(Target::Container))
            .or_else(|| {
                self.nearby_device()
                    .map(|(i, label)| Target::Device(i, label))
            })
    }
}
