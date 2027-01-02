//! Ground movement from UnitMonstrik.control and UnitRaider.control.
//! Heading persists across target crossings. Impact velocity stays in Motion.
use super::{Enemy, Grid, Point, Target};
use remains_logic::{ai_jump_cooldown, creature_jump_dy, directional_jump_dx};
use remains_sim::Support;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Rat,
    Roach,
    Raider,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Control {
    clock: u8,
    heading: f64,
    pub(super) speed: f64,
    idle: bool,
    jump_wait: u8,
    rail_wait: u8,
    blocked: bool,
    turn_left: i16,
}

impl Enemy {
    pub(super) fn ground_kind(&self) -> Option<Kind> {
        if self.fixed || self.stationary || self.flying {
            return None;
        }
        match self.spawn.as_ref().map_or("raider", |s| s.kind.as_str()) {
            "rat" | "molerat" => Some(Kind::Rat),
            "tarakan" => Some(Kind::Roach),
            "raider" => Some(Kind::Raider),
            _ => None,
        }
    }

    pub(super) fn control_ground(
        &mut self,
        grid: &Grid,
        start: Point,
        kind: Kind,
        target: Option<Target>,
        mut roll: impl FnMut() -> f64,
    ) {
        let size = Point {
            x: self.spec.width,
            y: self.spec.height,
        };
        let raider = kind == Kind::Raider;
        let aim = target
            .map(Target::center)
            .or_else(|| self.last_target.map(|t| t.0));
        let chasing = aim.is_some();
        let dx = aim.map_or(0., |p| p.x - start.x);
        let dy = aim.map_or(0., |p| p.y - start.y + size.y);
        let mut pos = start;
        self.motion.drive = Point::default();
        let ai = &mut self.ground;
        if ai.heading == 0. {
            ai.heading = self.dir;
            ai.turn_left = 10;
            ai.rail_wait = 30;
        }
        ai.jump_wait = ai.jump_wait.saturating_sub(1);
        ai.rail_wait = ai.rail_wait.saturating_sub(1);
        if ai.clock == 0 {
            ai.clock = 40 + (roll() * 50.) as u8;
            ai.idle = !chasing && roll() < 0.5;
        } else {
            ai.clock -= 1;
        }
        if chasing {
            ai.idle = false;
        }
        let grounded = !matches!(self.motion.support, Support::Air | Support::Ladder);
        let normal = self.motion.gravity.unwrap_or(1.) == 1.;
        let on_rail = self.motion.support == Support::Ladder;
        if raider
            && normal
            && dy.abs() > 40.
            && (on_rail || ai.rail_wait == 0)
            && self.motion.climb_rail(grid, &mut pos, size, dy > 0.)
        {
            ai.speed = 0.;
            ai.blocked = false;
            ai.rail_wait = 31;
            self.x = pos.x;
            self.y = pos.y;
            self.stride(1, 17., 0.6);
            return;
        }
        if on_rail {
            self.motion.support = Support::Air;
            self.motion.velocity.y = 0.;
        }
        let mut jump: f64 = 0.;
        let (period, threshold, chance) = if raider {
            (15, 100., 0.9)
        } else {
            (10, 80., 0.7)
        };
        let check = ai.clock % period == 1;
        if check && dx.abs() > threshold && roll() < chance {
            ai.heading = dx.signum();
        }
        if !chasing && (start.x < self.patrol_min || start.x > self.patrol_max) {
            ai.heading = if start.x < self.patrol_min { 1. } else { -1. };
        }
        let clear = !raider
            || [0., 40. * ai.heading].into_iter().all(|off| {
                [85., 125.].into_iter().all(|h| {
                    grid.sample(start.x + off, start.y - h)
                        .is_some_and(|t| t.phis == 0)
                })
            });
        if dy < -40.
            && match kind {
                Kind::Rat => check && roll() < 0.9 && roll() < 0.5,
                Kind::Roach => false,
                Kind::Raider => ai.clock % 2 == 1 && clear && ai.jump_wait == 0,
            }
        {
            jump = 1.;
        }
        let speed = if chasing && self.spec.run > 0. {
            self.spec.run
        } else {
            self.spec.speed
        };
        let accel = if self.spec.accel > 0. {
            self.spec.accel
        } else {
            1.
        };
        let mut stop = ai.idle
            || (self.ranged && target.is_some() && dx.hypot(dy - size.y * 0.45) <= self.shot_range);
        if let Some(r) = &self.raider
            && !self.ranged
        {
            let close = target.is_some_and(|t| r.in_range(dx, dy - size.y * 0.45, size.x, t));
            stop |= close || r.swing.is_some() || self.recoil > 0;
            if let Some(s) = &r.swing {
                ai.heading = s.facing;
            } else if target.is_some() && dx.abs() > 0.01 {
                ai.heading = dx.signum();
            }
        }
        if grounded && !stop {
            let foot = start.x + ai.heading * (size.x * 0.45 + speed);
            let edge = grid
                .sample(foot, start.y + 10.)
                .is_none_or(|t| t.phis == 0 && !t.shelf);
            if edge && !chasing {
                if kind != Kind::Roach
                    && roll() < 0.1
                    && grid
                        .sample(start.x + ai.heading * 80., start.y + 10.)
                        .is_some_and(|t| t.phis == 1 || t.shelf)
                {
                    jump = 0.5;
                } else {
                    ai.heading = -ai.heading;
                    ai.speed = 0.;
                }
            } else if edge && kind != Kind::Roach && dy <= 40. && roll() < 0.5 {
                jump = 0.5;
            }
        }
        if ai.blocked {
            if !chasing || dx * ai.heading < 0. {
                ai.heading = -ai.heading;
            } else {
                ai.turn_left -= 1;
                if !clear || (raider && dy > 100.) || roll() < if raider { 0.1 } else { 0.03 } {
                    ai.turn_left -= 10;
                } else {
                    jump = 1.;
                }
                if ai.turn_left < 0 {
                    ai.heading = -ai.heading;
                    ai.turn_left = 5 + (roll() * 20.) as i16;
                }
            }
            ai.blocked = false;
        }
        if !raider && target.is_some() && dx.abs() < 100. && dy.abs() < 80. {
            jump = 0.5;
        }
        // A close ranged attack can finish with a backwards hop.
        if raider
            && self.ranged
            && self.recoil == 5
            && grounded
            && clear
            && ai.jump_wait == 0
            && dx.hypot(dy) < 200.
            && roll() < 0.6
        {
            ai.speed = -dx.signum() * speed * 2.;
            jump = 0.4;
            stop = false;
        }
        if self.ranged {
            if !chasing {
                self.dir = ai.heading;
            } else if dx.abs() > 8. {
                self.dir = dx.signum();
            }
        } else {
            self.dir = ai.heading;
        }
        if raider && stop && grounded {
            jump = 0.;
        }
        if stop && grounded {
            let mut brake = self.spec.brake.unwrap_or(1.);
            if raider && target.is_some() {
                brake = brake.max(accel);
            }
            ai.speed = ai.speed.signum() * (ai.speed.abs() - brake).max(0.);
        } else if !stop && ai.speed * ai.heading < speed {
            ai.speed += ai.heading * accel * if grounded { 1. } else { 0.25 };
        } else if grounded && ai.speed.abs() > speed {
            ai.speed =
                ai.speed.signum() * (ai.speed.abs() - self.spec.brake.unwrap_or(1.)).max(speed);
        }
        let power = self.spec.jump.unwrap_or(15.);
        if normal && grounded && jump > 0. && power > 0. && clear {
            if raider {
                ai.jump_wait = ai_jump_cooldown(roll()) as u8;
            }
            self.motion.velocity.y = creature_jump_dy(power, jump);
            self.motion.support = Support::Air;
            self.motion.platform = None;
            ai.speed = if raider && ai.heading < 0. {
                ai.speed * 0.8
            } else {
                directional_jump_dx(ai.speed, self.dir, accel, if raider { 2. } else { 5. })
            };
        }
        if raider && grounded && !stop && jump == 0. && ai.speed * ai.heading > speed {
            ai.speed = ai.heading * speed;
        }
        self.motion.drive.x = ai.speed;
        self.motion.step(grid, &mut pos, size, false, false, 0.);
        if ai.speed.abs() > 0.01 && (pos.x - start.x).abs() < 0.01 {
            ai.blocked = self.motion.support != Support::Air;
            ai.speed = 0.;
        }
        self.x = pos.x;
        self.y = pos.y;
        if (pos.x - start.x).abs() < 0.01 {
            self.stride(0, 1., 0.);
        } else {
            let chasing = if raider {
                (pos.x - start.x).abs() > self.spec.speed + 0.01
            } else {
                chasing
            };
            let frames = if raider {
                if chasing { 8. } else { 17. }
            } else {
                self.spec.sheet.walk.1.max(1) as f32
            };
            self.stride(
                if chasing { 2 } else { 1 },
                frames,
                if chasing { 1. } else { 0.6 },
            );
        }
    }
}

#[cfg(test)]
impl Enemy {
    pub(super) fn check_ladder_chase(&self, grid: &Grid, materials: &remains_import::Materials) {
        assert_eq!(self.ground_kind(), Some(Kind::Rat));
        assert_eq!(self.spec.accel, 1.);
        let target = Target {
            index: None,
            faction: super::PLAYER_FACTION,
            feet: Point { x: 640., y: 250. },
            size: Point { x: 50., y: 70. },
        };
        let mut base = self.clone();
        base.x = 640.;
        base.y = 400.;
        base.dir = 1.;
        base.motion.support = Support::Solid;
        base.ground.clock = 12;
        let step = |e: &mut Enemy, kind, grid: &Grid, t| {
            e.control_ground(grid, Point { x: e.x, y: e.y }, kind, Some(t), || 0.2);
        };
        let actor = |id: &str| {
            let mut e = base.clone();
            e.spec = materials.enemies[id].clone();
            let spawn = e.spawn.as_mut().unwrap();
            spawn.kind = if id == "raider1" { "raider" } else { id }.into();
            spawn.variant = id.into();
            e
        };
        for id in ["rat", "molerat", "tarakan", "raider1"] {
            let mut e = actor(id);
            let kind = e.ground_kind().unwrap();
            let mut turns = 0;
            let mut high = e.y;
            let mut far = e.x;
            for _ in 0..90 {
                let old = e.dir;
                step(&mut e, kind, grid, target);
                turns += usize::from(old != e.dir);
                high = high.min(e.y);
                far = far.max(e.x);
            }
            assert!(
                far > 720. && (1..=5).contains(&turns),
                "{kind:?} {far} {turns}"
            );
            assert_eq!(high < 400., kind != Kind::Roach);
        }
        let mut runner = actor("raider1");
        runner.raider = Some(Default::default());
        let mut far_target = target;
        far_target.feet = Point { x: 1100., y: 400. };
        for _ in 0..6 {
            step(&mut runner, Kind::Raider, grid, far_target);
        }
        let x = runner.x;
        step(&mut runner, Kind::Raider, grid, far_target);
        assert_eq!((runner.x - x, runner.anim_row), (8., 2));
        let mut e = actor("tarakan");
        let mut near = target;
        near.feet.y = 400.;
        step(&mut e, Kind::Roach, grid, near);
        assert!(e.y < 400. && e.x > 641.);
        let mut rail = grid.clone();
        for row in 4..10 {
            rail.0[row * super::WIDTH + 16].stair = 1;
        }
        let mut e = actor("raider1");
        e.ground.heading = 1.;
        step(&mut e, Kind::Raider, &rail, target);
        assert_eq!(e.motion.support, Support::Ladder);
        assert!(e.y < 400.);
        let mut low = grid.clone();
        low.0[7 * super::WIDTH + 16].phis = 1;
        let mut e = actor("raider1");
        step(&mut e, Kind::Raider, &low, target);
        assert_eq!(e.y, 400.);
        assert_eq!(e.ground.jump_wait, 0);
    }
}
