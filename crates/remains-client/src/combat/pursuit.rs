use super::{Enemy, Grid, Point};
use remains_sim::Support;

pub(super) fn movement_noise(v: Point, support: Support, flying: bool) -> f64 {
    let speed = v.x.abs();
    if flying && speed.max(v.y.abs()) > 3. {
        100.
    } else if support == Support::Air {
        0.
    } else if speed > 12. {
        200.
    } else if speed > 7. {
        100.
    } else if speed > 3. {
        50.
    } else {
        0.
    }
}

#[derive(Default)]
pub(super) struct Observation {
    value: f64,
    hold: u8,
}

impl Observation {
    pub(super) fn tick(&mut self) {
        if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.value = (self.value - 0.1).max(0.);
        }
    }

    pub(super) fn add(&mut self, amount: f64, skill: f64, hidden: bool, sitting: bool) -> bool {
        let result = remains_logic::compute_observation(
            amount, skill, 0., 0., 1., 1., hidden, sitting, 5., self.value, 20.,
        );
        self.value = result.next_obs;
        if result.trigger_is_obs {
            self.hold = 30;
        }
        result.spotted
    }
}

impl Enemy {
    pub(super) fn hearing(&self, source: Point, noise: f64) -> f64 {
        // Unit.listen compares squared distances. Sound can pass through cover.
        let radius = noise * self.spec.ear.unwrap_or(1.);
        let dx = source.x - self.x;
        let dy = source.y - (self.y - self.spec.height * 0.5);
        remains_logic::hearing_strength(radius, dx * dx + dy * dy)
    }

    // Predict on a copy so a failed route cannot move the actor or fire a trap.
    fn can_hop(&self, grid: &Grid, mut pos: Point, size: Point, dx: f64) -> bool {
        let start = pos;
        let mut probe = self.motion.clone();
        let jump = self.spec.jump.unwrap_or(15.);
        if jump <= 0. {
            return false;
        }
        probe.velocity.y = -jump;
        probe.support = Support::Air;
        probe.platform = None;
        for _ in 0..40 {
            probe.drive = Point { x: dx, y: 0. };
            probe.step(grid, &mut pos, size, false, false, 0.);
            if probe.support != Support::Air {
                return (pos.x - start.x) * dx.signum() > 5.
                    && pos.y >= start.y - 40.
                    && pos.y <= start.y + 40.
                    && probe.trap_hit == 0.;
            }
        }
        false
    }

    pub(super) fn advance(&mut self, grid: &Grid, start: Point) {
        let size = Point {
            x: self.spec.width,
            y: self.spec.height,
        };
        let tracking = self.last_target.is_some();
        let drive = self.motion.drive;
        let grounded = !self.flying && self.motion.support != Support::Air;
        if self.stationary || (drive.x == 0. && drive.y == 0.) {
            self.retreat = 0;
        } else if self.retreat > 0 {
            self.retreat -= 1;
            self.motion.drive = if self.flying {
                Point {
                    x: 0.,
                    y: self.escape_dir * self.spec.speed,
                }
            } else {
                Point {
                    x: self.escape_dir * self.spec.speed,
                    y: 0.,
                }
            };
        }
        if grounded && self.motion.drive.x != 0. && (!tracking || self.retreat > 0) {
            // Look under the leading foot, including shelves and sloping terrain.
            let dx = self.motion.drive.x;
            let mut probe = self.motion.clone();
            let mut foot = Point {
                x: start.x + dx + dx.signum() * size.x * 0.45,
                y: start.y,
            };
            probe.drive = Point { x: 0., y: 20. };
            probe.step(
                grid,
                &mut foot,
                Point { x: 2., y: size.y },
                false,
                false,
                0.,
            );
            if probe.support == Support::Air || probe.trap_hit > 0. {
                self.motion.drive.x = 0.;
                self.dir = -dx.signum();
                self.retreat = 0;
            }
        }
        let requested = self.motion.drive;
        let mut pos = start;
        self.motion
            .step(grid, &mut pos, size, self.flying, false, 0.);
        self.x = pos.x;
        self.y = pos.y;
        if (pos.x - start.x).hypot(pos.y - start.y) >= 0.01 {
            return;
        }
        if self.stationary || requested.x.hypot(requested.y) < 0.01 {
            return;
        }
        self.stride(0, 1., 0.);
        if !tracking {
            self.dir = -self.dir;
        } else if self.flying {
            self.escape_dir = if self.escape_dir == 0. {
                -1.
            } else {
                -self.escape_dir
            };
            self.retreat = 12;
        } else if grounded
            && self.motion.gravity.unwrap_or(1.) == 1.
            && self.can_hop(grid, pos, size, requested.x)
        {
            self.motion.velocity.y = -self.spec.jump.unwrap_or(15.);
            self.motion.support = Support::Air;
            self.motion.platform = None;
        } else if grounded {
            self.escape_dir = -requested.x.signum();
            self.retreat = 10;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observation_accumulates_and_decays_after_hold() {
        let mut meter = Observation::default();
        for _ in 0..4 {
            assert!(!meter.add(4., 0., false, false));
        }
        assert!(meter.add(4., 0., false, false));
        for _ in 0..30 {
            meter.tick();
        }
        assert_eq!(meter.value, 20.);
        meter.tick();
        assert!(!meter.add(4., 0., true, true));
    }

    #[test]
    fn movement_noise_thresholds() {
        for (x, expected) in [(3., 0.), (-4., 50.), (8., 100.), (13., 200.)] {
            let v = Point { x, y: 0. };
            assert_eq!(movement_noise(v, Support::Solid, false), expected);
            assert_eq!(movement_noise(v, Support::Air, false), 0.);
        }
        assert_eq!(
            movement_noise(Point { x: 0., y: -4. }, Support::Air, true),
            100.
        );
    }
}
