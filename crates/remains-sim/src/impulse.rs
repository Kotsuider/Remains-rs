//! Unit.otbros and Unit.damageWall. A projectile impulse alone never arms wall damage.
use super::{Body, Grid, PlayerStats, Point, Shelf, Support, Water, World};

#[derive(Default)]
pub(super) struct WallImpact {
    pub ticks: u8,
    damage: f64,
    hit: f64,
}

impl WallImpact {
    pub fn contact(&mut self, velocity: Point, normal: f64) {
        if self.ticks > 0 && normal.abs() > 12. && self.damage > 0. {
            self.hit = velocity.x.hypot(velocity.y) / 12. * self.damage;
            self.ticks = 0;
        }
    }
}

pub fn knockback(direction: Point, force: f64, mass: f64, susceptibility: f64, roll: f64) -> Point {
    let len = direction.x.hypot(direction.y);
    if len == 0. || mass <= 0. || force <= 0. {
        return Point::default();
    }
    let scale = force * ((0.8 + 0.4 * roll) * susceptibility / mass).min(3.) / len;
    Point {
        x: direction.x * scale,
        y: direction.y * scale,
    }
}

impl Body {
    pub(super) fn pull_towards(&mut self, target: Point, strong: bool, input: super::Input) {
        self.support = Support::Air;
        self.platform = None;
        self.carry = Point::default();
        self.hovering = false;
        self.pass_shelf = true;
        self.running = false;
        self.jump_left = 0;
        self.jump_held = input.jump;
        let (limit, accel) = if strong { (20., 5.) } else { (16., 4.) };
        for (speed, delta) in [
            (&mut self.speed.x, target.x - self.pos.x),
            (&mut self.speed.y, target.y - self.pos.y),
        ] {
            if delta.abs() > 15. && *speed * delta.signum() < limit {
                *speed += delta.signum() * accel;
            }
            *speed *= 0.8;
        }
        self.speed.x += f64::from(input.horizontal) * self.stats.accel * 0.3;
    }
}

impl World {
    pub fn resisting_lift(&self) -> bool {
        self.body.jump_held && self.body.hover_rank > 0 && !self.body.pers.able_fly
    }
    pub fn lift_player(&mut self, target: Point, strong: bool) {
        self.body.lift = Some((target, strong));
    }
    pub fn stun_player(&mut self, ticks: u8) {
        self.body.stun = self.body.stun.max(ticks);
    }
    pub fn hit_by_box(&mut self, speed: &mut Point, mass: f64) -> f64 {
        let damage = box_impact(
            speed,
            mass,
            &mut self.body.speed,
            self.body.stats.mass / 50.,
            1.,
            false,
        );
        if self.body.speed.y < 0. {
            self.body.support = Support::Air;
            self.body.platform = None;
        }
        damage
    }

    pub fn take_wall_damage(&mut self) -> f64 {
        std::mem::take(&mut self.body.wall.hit)
    }

    pub fn throw_player(&mut self, facing: f64, force: f64, damage: f64) {
        let scale = force / (self.body.stats.mass / 50.).max(1.).sqrt() / 1.0_f64.hypot(0.3);
        self.body.speed.x += facing.signum() * scale;
        self.body.speed.y -= 0.3 * scale;
        self.body.support = Support::Air;
        self.body.platform = None;
        self.body.wall = WallImpact {
            ticks: 30,
            damage: damage / 2.,
            hit: 0.,
        };
    }
    pub fn knock_back(&mut self, direction: Point, force: f64, roll: f64) {
        let v = knockback(direction, force, self.body.stats.mass / 50., 1., roll);
        self.body.speed.x += v.x;
        self.body.speed.y += v.y;
        if v.y < 0. {
            self.body.support = Support::Air;
            self.body.platform = None;
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Motion {
    pub velocity: Point,
    pub thrown: u8,
    pub stun: u8,
    pub active: bool,
    pub trap_hit: f64,
    pub gravity: Option<f64>,
    pub brake: Option<f64>,
    pub buoyancy: Option<f64>,
    pub max_speed: Option<f64>,
    pub impact: Option<(usize, f64)>,
    pub drive: Point,
    pub support: Support,
    pub platform: Option<(usize, Shelf)>,
    pub water: Water,
}

impl Motion {
    /// Share the player's rail alignment and collision checks with UnitRaider.
    pub fn climb_rail(&mut self, grid: &Grid, pos: &mut Point, size: Point, down: bool) -> bool {
        let mut body = Body {
            pos: *pos,
            height: size.y,
            stats: PlayerStats {
                width: size.x,
                height: size.y,
                ..Default::default()
            },
            support: self.support,
            water: self.water,
            ..Default::default()
        };
        if !body.climb(
            grid,
            super::Input {
                up: !down,
                down,
                ..Default::default()
            },
        ) {
            return false;
        }
        let speed = if down { 5. } else { -5. };
        body.speed.y = if self.support == Support::Ladder {
            (self.velocity.y + speed / 3.).clamp(-5., 5.)
        } else {
            speed / 3.
        };
        body.move_ladder(grid);
        body.check_water(grid);
        self.water = body.water;
        self.support = body.support;
        self.velocity = body.speed;
        self.platform = None;
        self.trap_hit = body.trap_hit;
        self.impact = body.impact;
        *pos = body.pos;
        true
    }

    pub fn push(&mut self, v: Point) {
        self.velocity.x += v.x;
        self.velocity.y += v.y;
        self.active |= v.x != 0. || v.y != 0.;
    }

    /// Move the full bounding box in short axis-separated steps. Shelves only catch
    /// downward motion from above and never trigger damageWall.
    pub fn step(
        &mut self,
        grid: &Grid,
        pos: &mut Point,
        size: Point,
        flying: bool,
        held: bool,
        damage: f64,
    ) -> f64 {
        let drive = std::mem::take(&mut self.drive);
        let mut body = Body {
            pos: *pos,
            height: size.y,
            speed: self.velocity,
            stats: PlayerStats {
                width: size.x,
                height: size.y,
                ..Default::default()
            },
            support: self.support,
            platform: self.platform,
            flying,
            pass_shelf: flying || held || self.thrown > 0,
            wall: WallImpact {
                ticks: self.thrown,
                damage,
                hit: 0.,
            },
            ..Default::default()
        };
        if held {
            body.speed.x *= 0.8;
            body.speed.y *= 0.8;
        }
        if self.water == Water::Swimming {
            if !held {
                body.speed.y += self.buoyancy.unwrap_or(1.);
            }
            body.speed.x *= 0.8;
            body.speed.y *= 0.8;
        } else if !flying {
            if self.water == Water::Wading {
                body.speed.x *= 0.5;
            }
            let g = self.gravity.unwrap_or(1.);
            if !held && (20. * g - body.speed.y) * g > 0. {
                body.speed.y += g;
            }
        }
        let brake = self.brake.unwrap_or(1.);
        if !held && self.water != Water::Swimming {
            if flying && self.thrown == 0 {
                if body.speed.x.hypot(body.speed.y) > self.max_speed.unwrap_or(10.) {
                    body.speed.x *= 0.7;
                    body.speed.y *= 0.7;
                }
                if body.speed.x.abs() < brake {
                    body.speed.x = 0.;
                }
                if body.speed.y.abs() < brake {
                    body.speed.y = 0.;
                }
            } else if !flying && self.support != Support::Air {
                body.speed.x = body.speed.x.signum() * (body.speed.x.abs() - brake).max(0.);
            }
        }
        body.platform_motion(grid);
        body.speed.x += drive.x;
        body.speed.y += drive.y;
        body.run(grid);
        body.check_water(grid);
        *pos = body.pos;
        self.support = body.support;
        self.water = body.water;
        self.platform = body.platform;
        self.impact = body.impact;
        self.trap_hit = body.trap_hit;
        self.velocity = Point {
            x: if body.speed.x == 0. {
                0.
            } else {
                body.speed.x - drive.x
            },
            y: if body.speed.y == 0. {
                0.
            } else {
                body.speed.y - drive.y
            },
        };
        self.thrown = body.wall.ticks.saturating_sub(1);
        if !held {
            let landed = self.support != Support::Air;
            if (landed || flying || self.water == Water::Swimming)
                && self.velocity.x.hypot(self.velocity.y) < 0.5
            {
                self.active = false;
                self.velocity = Point::default();
                self.thrown = 0;
            }
        }
        body.wall.hit
    }
}

/// Unit.udarBox uses the incoming speed for damage, before exchanging momentum.
pub fn box_impact(
    box_speed: &mut Point,
    box_mass: f64,
    target: &mut Point,
    mass: f64,
    knocked: f64,
    fixed: bool,
) -> f64 {
    let v2 = box_speed.x * box_speed.x + box_speed.y * box_speed.y;
    if v2 < 50. || box_mass <= 0. {
        return 0.;
    }
    for (b, u) in [
        (&mut box_speed.x, &mut target.x),
        (&mut box_speed.y, &mut target.y),
    ] {
        if fixed {
            *b *= 0.5;
        } else {
            let mean = (*b * box_mass + *u * mass) / (box_mass + mass);
            *u = (mean - *u) * knocked + mean;
            *b = (mean - *b) * 0.25 + mean;
        }
    }
    box_mass * (v2 - 50.) * 0.2
}

#[cfg(test)]
mod tests {
    use super::super::WIDTH;
    use super::*;
    #[test]
    fn player_throw_only_damages_once() {
        let mut grid = Grid::default();
        for row in 0..10 {
            grid.0[row * WIDTH + 8].phis = 1;
        }
        let mut w = World::at(Point { x: 260., y: 300. });
        w.throw_player(1., 30., 18.);
        for _ in 0..3 {
            w.tick(&grid, Default::default());
        }
        assert!(w.take_wall_damage() > 0.);
        assert_eq!(w.take_wall_damage(), 0.);
        assert_eq!(w.body.wall.ticks, 0);
    }

    #[test]
    fn box_impact_exchanges_momentum() {
        let mut b = Point { x: 10., y: 0. };
        let mut target = Point::default();
        assert_eq!(box_impact(&mut b, 1., &mut target, 1., 1., false), 10.);
        assert_eq!((b.x, target.x), (3.75, 10.));
    }

    #[test]
    fn npc_rides_moving_support_and_falls_when_removed() {
        let mut grid = Grid::default();
        grid.2.push(Shelf {
            left: 100.,
            right: 200.,
            top: 200.,
        });
        let mut m = Motion::default();
        let mut pos = Point { x: 150., y: 200. };
        let size = Point { x: 40., y: 60. };
        m.step(&grid, &mut pos, size, false, false, 0.);
        grid.2[0].left += 3.;
        grid.2[0].right += 3.;
        grid.2[0].top -= 2.;
        m.step(&grid, &mut pos, size, false, false, 0.);
        assert_eq!(pos, Point { x: 153., y: 198. });
        grid.2.clear();
        m.step(&grid, &mut pos, size, false, false, 0.);
        assert_eq!(pos.y, 199.);
    }

    #[test]
    fn wall_impact_requires_throw_and_strict_threshold() {
        let mut grid = Grid::default();
        grid.0[3 * WIDTH + 5].phis = 1;
        for (ticks, speed, expected) in [(0, 24., 0.), (45, 12., 0.), (45, 24., 50.)] {
            let mut m = Motion {
                thrown: ticks,
                ..Default::default()
            };
            m.push(Point { x: speed, y: 0. });
            let mut pos = Point { x: 185., y: 155. };
            let size = Point { x: 20., y: 25. };
            assert_eq!(m.step(&grid, &mut pos, size, true, false, 25.), expected);
            assert_eq!(pos.x, 190.);
            assert_eq!(m.step(&grid, &mut pos, size, true, false, 25.), 0.);
        }
    }
}
