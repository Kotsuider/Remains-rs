//! UnitPlayer.animate and getStayFrame. Advance once per simulation tick.
//! Indices here are zero-based, unlike MovieClip.currentFrame.
use remains_import::player::{Clip, next_run_frame};
use remains_sim::{Point, Support, Water, World};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pose {
    pub clip: Clip,
    pub index: usize,
    pub left: bool,
    pub blink: bool,
}

impl Pose {
    // Aim belongs to the weapon. Momentum and knockback must not turn the body.
    pub fn face_movement(&mut self, horizontal: i8) {
        if horizontal != 0 {
            self.left = horizontal < 0;
        }
    }

    pub fn tick(&mut self, world: &World) {
        // Four ticks closed. Use a fixed interval until AIR random playback is available.
        self.blink = world.ticks >= 295 && (world.ticks - 295) % 150 < 4;
        if let Some((kind, frame, left)) = world.cover_pose() {
            self.clip = match kind {
                1 => Clip::Lurk1,
                2 => Clip::Lurk2,
                _ => Clip::Lurk3,
            };
            self.index = frame;
            self.left = left;
            return;
        }
        if world.hover_cost() > 0. {
            self.index = if self.clip != Clip::Levitate {
                0
            } else if self.index >= 65 {
                16
            } else {
                self.index + 1
            };
            self.clip = Clip::Levitate;
            return;
        }
        if self.clip == Clip::Levitate && self.index < 74 && world.support() == Support::Air {
            self.index = (self.index + 1).max(66);
            return;
        }
        let previous = *self;
        let mut delta = world.displacement();
        delta.x -= world.carry().x;
        delta.y -= world.carry().y;
        self.advance(
            world.support(),
            world.water(),
            world.height() < 50.,
            delta,
            world.velocity(),
        );
        if self.clip == Clip::Crawl {
            if world.started_roll() {
                self.clip = Clip::Roll;
                self.index = 0;
            } else if previous.clip == Clip::Roll && previous.index < 13 {
                self.clip = Clip::Roll;
                self.index = previous.index + 1;
            }
        }
        if self.clip == Clip::Ladder && world.ladder_side() != 0 {
            self.left = world.ladder_side() < 0;
        }
        if self.clip == Clip::Trot && world.running() && world.velocity().x.abs() > 7. {
            self.clip = Clip::Run;
            self.index = if previous.clip == Clip::Run {
                next_run_frame(previous.index)
            } else {
                0
            };
        }
    }

    // @as3 partial fe.unit.UnitPlayer.animate fe.unit.UnitPlayer.getStayFrame | Locomotion and stance changes. No combat, aim or idle variants.
    fn advance(&mut self, support: Support, water: Water, crouch: bool, delta: Point, v: Point) {
        use Clip::*;
        let moving = delta.x.abs() > 0.1;
        let clip = match support {
            Support::Ladder => Ladder,
            _ if water == Water::Swimming => Swim,
            Support::Air => Jump,
            _ if !moving => Stay,
            _ if crouch => Crawl,
            Support::Slope if delta.y < 0. => Up,
            Support::Slope if delta.y > 0. => Down,
            _ => Trot,
        };
        let previous = self.clip;
        let i = if previous == clip { self.index } else { 0 };
        self.index = match clip {
            Punch | Kick => unreachable!("attack poses are rendered over locomotion"),
            Jump => (15. + v.y).round().clamp(0., 31.) as usize,
            Ladder if delta.y == 0. => 0,
            Ladder if delta.y < 0. => i % 12 + 1,
            Ladder if i < 2 => 12,
            Ladder => i - 1,
            // body_stay_441 frame scripts stop on stay or sit.
            Stay if crouch => match (previous, i) {
                (Jump, _) => 20,
                (Crawl | Roll, _) | (_, 1 | 9 | 24) => 1,
                (_, 2..=8 | 20..=23) => i + 1,
                _ => 2,
            },
            Stay => match (previous, i) {
                (Jump, _) => 70,
                (Crawl | Roll, _) | (_, 1..=9 | 20..=24) => 11,
                (_, 11..=17 | 70..=73) => i + 1,
                _ => 0,
            },
            _ if previous != clip => 0,
            // The final frame redirects to the second frame.
            Trot | Up | Down => i % 16 + 1,
            Run => next_run_frame(i),
            Swim => (i + 1) % 32,
            Crawl => (i + 1) % 14,
            Roll | Levitate | Lurk1 | Lurk2 | Lurk3 => unreachable!(),
        };
        self.clip = clip;
    }
}

// UnitPlayer.animate / otherVisual. Angles are in local SWF degrees.
pub struct Motion {
    pub angles: [f32; 2],
    last_aim: f32,
    target: f32,
    idle: u8,
    previous: Option<f32>,
    speed: f32,
    seed: u32,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            angles: [0.; 2],
            last_aim: 0.,
            target: 0.,
            idle: 100,
            previous: None,
            speed: 0.,
            seed: 0x918c_53ad,
        }
    }
}

impl Motion {
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f32 / 16777216.
    }

    pub fn tick(&mut self, y: f64, cursor: Option<Point>, head_y: f32, cover: bool) {
        let aim = cursor.map_or(0., |p| ((y - p.y) / 10.).clamp(-85., 85.) as f32);
        let mut divisor = 3.;
        if cover {
            self.target = 25.;
        } else if (aim - self.last_aim).abs() <= 1. {
            divisor = 6.;
            self.idle -= 1;
            if self.idle == 0 {
                self.idle = 10 + (self.random() * 100.) as u8;
                self.target = self.random() * 70. - 25.;
            }
        } else {
            self.target = aim;
            self.idle = 100;
        }
        self.last_aim = aim;
        let delta = self.target - self.angles[0];
        self.angles[0] = (self.angles[0]
            + if delta.abs() <= 1. {
                delta
            } else {
                delta / divisor
            })
        .clamp(-35., 55.);
        let input = y as f32 / 5. + head_y * 4. - self.angles[0];
        if let Some(prev) = self.previous {
            self.speed += (input - prev) / 4.;
            let hair = self.angles[1] + self.speed;
            self.speed = (self.speed - hair / 4.) * 0.8;
            self.angles[1] = hair.clamp(-8., 8.);
            // Stop uploading identical idle poses once motion is subpixel.
            if self.speed.abs() < 0.001 && hair.abs() < 0.001 {
                self.speed = 0.;
                self.angles[1] = 0.;
            }
        }
        self.previous = Some(input);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn head_tracks_aim_and_hair_settles() {
        let mut m = Motion::default();
        m.tick(500., None, -44., false);
        let aim = Some(Point { x: 0., y: 200. });
        m.tick(500., aim, -44., false);
        assert_eq!(m.angles, [10., -2.5]);
        for _ in 0..80 {
            m.tick(500., aim, -44., false);
            assert!(m.angles[1].abs() <= 8.);
        }
        assert_eq!(m.angles[0], 30.);
        assert!(m.angles[1].abs() < 0.01);
        m.tick(500., aim, -41., false);
        assert!(m.angles[1] > 2.9);
    }

    use super::*;
    #[test]
    fn sprint_keeps_tail_phase_across_strides() {
        use remains_import::{Grid, WIDTH};
        use remains_sim::Input;
        let mut grid = Grid::default();
        for tile in &mut grid.0[WIDTH * 8..WIDTH * 9] {
            tile.phis = 1;
        }
        let mut world = World::default();
        let mut pose = Pose::default();
        let mut frames = Vec::new();
        for t in 0..90 {
            world.tick(
                &grid,
                Input {
                    horizontal: i8::from(t >= 12),
                    run: t >= 12,
                    ..Default::default()
                },
            );
            pose.tick(&world);
            if pose.clip == Clip::Run {
                frames.push(pose.index);
            }
        }
        assert!(
            frames.starts_with(&(0..58).chain(2..6).collect::<Vec<_>>()),
            "{frames:?}"
        );
    }

    #[test]
    fn sprint_roll_plays_once_then_crawls() {
        use remains_import::{Grid, WIDTH};
        use remains_sim::Input;
        let mut grid = Grid::default();
        for tile in &mut grid.0[WIDTH * 8..WIDTH * 9] {
            tile.phis = 1;
        }
        let mut world = World::default();
        let mut pose = Pose::default();
        for t in 0..44 {
            let input = Input {
                horizontal: i8::from(t >= 12),
                run: t >= 12,
                down: t >= 26,
                ..Default::default()
            };
            world.tick(&grid, input);
            pose.tick(&world);
            match t {
                27..=40 => assert_eq!((pose.clip, pose.index), (Clip::Roll, t - 27)),
                41.. => assert_eq!(pose.clip, Clip::Crawl),
                _ => assert_ne!(pose.clip, Clip::Roll),
            }
        }
    }

    #[test]
    fn crouch_stops_and_reverses() {
        let mut pose = Pose::default();
        for sit in [true, false] {
            for _ in 0..12 {
                pose.advance(
                    Support::Solid,
                    Water::Dry,
                    sit,
                    Point::default(),
                    Point::default(),
                );
            }
            assert_eq!(pose.index, usize::from(sit));
        }
    }
    #[test]
    fn ladder_reverses_and_stops() {
        let mut pose = Pose::default();
        for (y, i) in [(-1., 1), (-1., 2), (1., 1), (1., 12), (0., 0)] {
            pose.advance(
                Support::Ladder,
                Water::Dry,
                false,
                Point { x: 0., y },
                Point::default(),
            );
            assert_eq!((pose.clip, pose.index), (Clip::Ladder, i));
        }
    }
    #[test]
    fn movement_turns_even_against_a_wall_and_drift_keeps_facing() {
        let mut pose = Pose::default();
        for (key, dx, left) in [
            (-1, 0., true),
            (0, 5., true),
            (1, -3., false),
            (0, -2., false),
        ] {
            pose.face_movement(key);
            let v = Point { x: dx, y: 0. };
            pose.advance(Support::Solid, Water::Dry, false, v, v);
            assert_eq!(pose.left, left);
        }
    }

    #[test]
    fn locomotion_selects_clips_and_keeps_facing() {
        let mut pose = Pose::default();
        for (support, water, x, y, sit, clip) in [
            (Support::Solid, Water::Dry, -7., 0., false, Clip::Trot),
            (Support::Slope, Water::Dry, -5., -5., false, Clip::Up),
            (Support::Slope, Water::Dry, -5., 5., false, Clip::Down),
            (Support::Solid, Water::Dry, -3., 0., true, Clip::Crawl),
            (Support::Air, Water::Dry, 0., -18., false, Clip::Jump),
            (Support::Air, Water::Swimming, 0., 1., false, Clip::Swim),
        ] {
            let v = Point { x, y };
            pose.face_movement(x as i8);
            pose.advance(support, water, sit, v, v);
            assert_eq!(pose.clip, clip);
            assert!(pose.left);
            assert_eq!(pose.index, 0);
        }
    }
}
