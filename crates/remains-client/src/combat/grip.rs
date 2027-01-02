use super::{Coord, GameSession, Point, is_solid};

pub(super) struct Grip {
    pub room: Coord,
    pub id: String,
    pub club: bool,
    pub left: bool,
    previous: Point,
    current: Point,
}

impl Grip {
    pub fn sample(&self, t: f64) -> Point {
        toward(self.previous, self.current, t, f64::INFINITY)
    }
}

fn toward(from: Point, to: Point, fraction: f64, limit: f64) -> Point {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let k = fraction.min(limit / dx.hypot(dy));
    Point {
        x: from.x + dx * k,
        y: from.y + dy * k,
    }
}

fn clear_path(start: Point, end: Point, solid: impl Fn(Point) -> bool) -> Point {
    let n = (end.x - start.x).hypot(end.y - start.y).ceil() as i32;
    let mut last = start;
    for i in 1..=n {
        let p = toward(start, end, i as f64 / n as f64, f64::INFINITY);
        if solid(p) {
            break;
        }
        last = p;
    }
    last
}

impl GameSession {
    // UnitPlayer.setWeaponPos, Weapon.actions and WClub.actions, once per simulation tick.
    pub(super) fn step_grip(&mut self) {
        let Some(id) = self.equipped_weapon_id() else {
            self.combat.grip = None;
            return;
        };
        let melee = self.materials.melee.get(&id);
        let club = melee.is_some() && self.materials.weapon(&id).is_none_or(|w| w.mtip == 0);
        let p = self.world.sample(1.);
        let h = self.world.height();
        let width = self.world.stats().width;
        let dir = if self.combat.facing_left { -1. } else { 1. };
        let center = Point {
            x: p.x,
            y: p.y - h * if melee.is_some() { 0.4 } else { 0.7 },
        };
        let aim = self.combat.aim_world.unwrap_or(Point {
            x: p.x + 200. * dir,
            y: center.y,
        });
        let grid = &self.land[&self.room].grid;
        let solid = |v: Point| is_solid(grid, v.x, v.y);
        let mut anchor = center;
        if (aim.x - p.x) * dir > width * 0.5 && !is_solid(grid, p.x + (width + 15.) * dir, center.y)
        {
            anchor.x += width * dir;
            anchor = clear_path(center, anchor, solid);
        }
        let old = self.combat.grip.as_ref().filter(|g| {
            g.room == self.room
                && g.id == id
                && (g.current.x - p.x).hypot(g.current.y - center.y) < 240.
        });
        let previous = old.map_or(anchor, |g| g.current);
        let left = if club {
            aim.x <= p.x - 100. * dir
        } else {
            aim.x < p.x
        };
        let next = if let Some(spec) = melee {
            let mut cursor = aim;
            if club {
                let side = if old.map_or(left, |g| g.left) {
                    -1.
                } else {
                    1.
                };
                cursor.x -= spec.reach * 0.8 * side;
                cursor.y += spec.reach * 0.3;
            }
            let shoulder = Point {
                x: p.x,
                y: p.y - h * 0.75,
            };
            let base = Point {
                x: p.x + 40. * dir,
                y: center.y,
            };
            let target = toward(base, cursor, 1., 100.);
            let target = clear_path(shoulder, target, solid);
            let speed = spec
                .handling_mass
                .filter(|m| *m > 0.)
                .map_or(10., |m| 10_f64.max(1. / m));
            toward(previous, target, 0.5, speed)
        } else {
            toward(previous, anchor, 0.2, f64::INFINITY)
        };
        let current = clear_path(center, next, solid);
        self.combat.grip = Some(Grip {
            room: self.room,
            id,
            club,
            left,
            previous,
            current,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grip_limits_motion_and_stops_before_cover() {
        let start = Point { x: 40., y: 0. };
        let far = Point { x: 340., y: 0. };
        let limit = toward(start, far, 1., 100.);
        assert_eq!(limit.x, 140.);
        assert_eq!(toward(start, limit, 0.5, 10.).x, 50.);
        assert_eq!(toward(start, Point::default(), 0.2, f64::INFINITY).x, 32.);
        assert_eq!(clear_path(start, limit, |p| p.x >= 75.).x, 74.);
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_grip() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (mut land, data) = remains_import::load_land(&root).unwrap();
        let room = (4, 0);
        for tile in &mut land.get_mut(&room).unwrap().grid.0 {
            tile.phis = 0;
        }
        let p = Point { x: 500., y: 500. };
        let mut s = GameSession::new(
            remains_sim::World::with_stats(p, data.player_stats),
            room,
            land,
            data,
        )
        .unwrap();
        for id in ["mont", "rech"] {
            s.logic.receive(id, 1, &s.materials).unwrap();
            s.logic.select_weapon(id).unwrap();
            s.combat.draw_weapon();
            for frame in 1..=12 {
                s.step_horn();
                assert_eq!(s.combat.powers.horn_alpha, (frame * 5).min(50));
            }
            s.combat.holstered = true;
            for _ in 0..10 {
                s.step_horn();
            }
            assert_eq!(s.combat.powers.horn_alpha, 0);
            s.combat.draw_weapon();
            s.combat.aim_world = Some(Point { x: 900., y: 470. });
            for _ in 0..30 {
                s.step_grip();
            }
            let grip = s.combat.grip.as_ref().unwrap();
            if id == "mont" {
                assert!(grip.club);
                assert!((630. ..=640.).contains(&grip.current.x));
                let i = 11 * remains_import::WIDTH + 15;
                s.land.get_mut(&room).unwrap().grid.0[i].phis = 1;
                s.land.get_mut(&room).unwrap().grid.0[i].hp = 150;
                assert!(s.fire().unwrap());
                assert!(s.land[&room].grid.0[i].hp < 150);
                s.combat.cooldown = 0;
            } else {
                assert_eq!(grip.current.x, p.x + s.world.stats().width);
                s.combat.aim_world = Some(Point { x: 100., y: 470. });
                s.step_grip();
                let at = s.combat.grip.as_ref().unwrap().current;
                assert!((at.x - p.x - s.world.stats().width * 0.8).abs() < 0.001);
                assert!(s.fire().unwrap());
                let b = s.combat.bullets.last().unwrap();
                assert_eq!((b.x, b.y), (at.x, at.y));
                assert!(b.vx < 0.);
            }
        }
    }
}
