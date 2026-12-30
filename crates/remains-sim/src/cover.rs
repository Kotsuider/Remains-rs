//! UnitPlayer.lurk and unlurk. The animation uses zero-based SWF frames.
use super::{
    Body, CELL, Grid, Input, Support, World,
    objects::{CrateMotion, Objects},
};

pub(super) struct Cover {
    kind: u8,
    object: Option<usize>,
    x: f64,
    elapsed: u8,
    leaving: bool,
}

impl World {
    pub fn in_cover(&self) -> bool {
        self.body.cover.as_ref().is_some_and(|c| !c.leaving)
    }

    pub fn cover_pose(&self) -> Option<(u8, usize, bool)> {
        let c = self.body.cover.as_ref()?;
        let un = if c.kind == 1 { 9 } else { 19 };
        let frame = usize::from(c.elapsed.saturating_sub(1));
        Some((
            c.kind,
            if c.leaving {
                un + frame
            } else {
                frame.min(un - 1)
            },
            self.body.facing < 0,
        ))
    }

    pub fn prepare_cover(
        &mut self,
        grid: &Grid,
        objects: &Objects,
        input: Input,
        kind: impl Fn(&str) -> u8,
    ) {
        let b = &mut self.body;
        let valid = |i: usize| {
            objects.bodies.get(i).is_some_and(|body| {
                !body.disabled && body.grounded && body.motion != CrateMotion::Held
            })
        };
        let standing = matches!(b.support, Support::Solid | Support::Shelf | Support::Slope)
            && b.height == b.stats.height
            && b.stun == 0
            && b.lift.is_none();
        if let Some(c) = &b.cover {
            if !standing
                || c.object.is_some_and(|i| !valid(i))
                || (c.elapsed >= 20 && (c.x - b.pos.x).abs() > 10.)
            {
                b.cover = None;
            }
            b.up_ticks = 0;
            return;
        }
        let held = b.up_ticks;
        b.up_ticks = if standing && input.up {
            held.saturating_add(1)
        } else {
            0
        };
        if !standing
            || input.up
            || input.down
            || input.jump
            || input.horizontal != 0
            || !(1..=7).contains(&held)
            || b.speed.x.abs() >= 5.
        {
            return;
        }
        let (x, y) = (b.pos.x, b.pos.y - 10.);
        let mut best = 0;
        for (i, body) in objects.bodies.iter().enumerate() {
            let bounds = body.top();
            if !valid(i)
                || x <= bounds.left
                || x >= bounds.right
                || y <= bounds.top
                || y >= body.pos.y
            {
                continue;
            }
            let k = kind(&body.spec.id);
            if k <= best || k > 3 {
                continue;
            }
            best = k;
            let target = if k == 2 {
                b.facing = if x > body.pos.x { 1 } else { -1 };
                if b.facing > 0 {
                    bounds.right - 10.
                } else {
                    bounds.left + 10.
                }
            } else {
                body.pos.x
            };
            b.cover = Some(Cover {
                kind: k,
                object: Some(i),
                x: target,
                elapsed: 0,
                leaving: false,
            });
        }
        if best == 0
            && [x - 20., x + 20.]
                .iter()
                .all(|&px| grid.sample(px, y).is_some_and(|t| t.lurk > 0))
        {
            b.cover = Some(Cover {
                kind: 1,
                object: None,
                x: (x / CELL).round() * CELL,
                elapsed: 0,
                leaving: false,
            });
        }
    }
}

impl Body {
    pub(super) fn control_cover(&mut self, input: Input) -> bool {
        let Some(c) = self.cover.as_mut() else {
            return false;
        };
        if c.leaving && c.elapsed >= 10 {
            self.cover = None;
            return false;
        }
        self.running = false;
        self.walk = 0;
        self.up = false;
        self.jump_held = input.jump;
        self.speed.x = 0.;
        if !c.leaving && c.elapsed < 20 {
            let dx = c.x - self.pos.x;
            if dx.abs() > 3. {
                self.speed.x = dx.signum() * 4.;
            }
        } else if !c.leaving {
            if input.jump || input.up || input.down {
                c.leaving = true;
                c.elapsed = 0;
            } else if input.horizontal != 0 && c.kind != 2 {
                self.facing = input.horizontal;
            }
        }
        c.elapsed = c.elapsed.saturating_add(1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Point, WIDTH};
    #[test]
    fn cover_requires_short_tap_and_exits_after_un_animation() {
        let mut grid = Grid::default();
        for t in &mut grid.0[7 * WIDTH..8 * WIDTH] {
            t.lurk = 1;
        }
        for t in &mut grid.0[8 * WIDTH..9 * WIDTH] {
            t.phis = 1;
        }
        let mut w = World::at(Point { x: 220., y: 320. });
        let step = |w: &mut World, up| {
            let input = Input {
                up,
                ..Default::default()
            };
            w.prepare_cover(&grid, &Objects::default(), input, |_| 0);
            w.tick(&grid, input);
        };
        step(&mut w, false);
        for _ in 0..8 {
            step(&mut w, true);
        }
        step(&mut w, false);
        assert!(!w.in_cover());
        step(&mut w, true);
        for _ in 0..20 {
            step(&mut w, false);
        }
        assert!(w.in_cover());
        assert_eq!(w.sample(1.).x, 240.);
        step(&mut w, true);
        assert_eq!(w.cover_pose().unwrap().1, 9);
        for _ in 0..10 {
            step(&mut w, false);
        }
        assert!(w.cover_pose().is_none());
    }
}
