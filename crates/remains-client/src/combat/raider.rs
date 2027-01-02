//! UnitRaider attack timing and aim. All timers are simulation ticks.
use super::Target;

#[derive(Clone, Debug, Default)]
pub(super) struct Raider {
    pub sprite: u32,
    pub reach: f64,
    pub skill: f64,
    pub sniper: bool,
    pub aim: f64,
    pub swing: Option<Swing>,
    pub stance_ticks: u8,
    pub aimed: bool,
    pub burst: u16,
    pub throws: u8,
    pub body_damage: f64,
    pub(super) cycle: u16,
    pub(super) tracked: Option<(Option<usize>, super::Point, u8)>,
}

#[derive(Clone, Debug)]
pub(super) struct Swing {
    target: Option<usize>,
    pub facing: f64,
    left: u16,
    duration: u16,
}

impl Raider {
    // Refresh the sight picture in steps so fast changes of direction can evade fire.
    pub fn track(&mut self, target: Target, moving: bool) -> super::Point {
        if let Some((id, point, ticks)) = &mut self.tracked
            && *id == target.index
            && *ticks > 0
        {
            *ticks -= 1;
            return *point;
        }
        let point = target.center();
        self.tracked = Some((
            target.index,
            point,
            if self.sniper {
                1
            } else if moving {
                5
            } else {
                3
            },
        ));
        point
    }

    pub fn stance(&mut self, still: bool, stationary: bool, mut roll: impl FnMut() -> f64) {
        if !still {
            self.aimed = false;
            self.stance_ticks = 0;
        } else if self.stance_ticks == 0 {
            self.aimed = stationary || roll() >= 0.3;
            self.stance_ticks = 40 + (50. * roll()) as u8;
        } else {
            self.stance_ticks -= 1;
        }
    }

    pub fn fire_window(&mut self, mut roll: impl FnMut() -> f64) -> bool {
        if self.burst == 0 {
            return true;
        }
        if self.cycle == 0 {
            self.cycle = ((0.8 + 0.4 * roll()) * f64::from(self.burst)).round() as u16;
        }
        let open = self.cycle > self.burst / 4;
        self.cycle = self.cycle.saturating_sub(1);
        open
    }

    pub fn pose(&self, ranged: bool, recoil: u8) -> f32 {
        if let Some(s) = &self.swing {
            return -0.25 - 1.15 * (1. - s.left as f32 / s.duration as f32);
        }
        if ranged {
            self.aim as f32 - f32::from(recoil) * 0.035
        } else {
            -0.25 + 0.15 * f32::from(recoil)
        }
    }

    pub fn in_range(&self, dx: f64, dy: f64, width: f64, target: Target) -> bool {
        dx.abs() <= (width + target.size.x) * 0.5 + self.reach
            && dy.abs() < target.size.y * 0.5 + 12.
    }

    // Commit to one target and one direction. Recovery also applies on a miss.
    pub fn strike(
        &mut self,
        target: Target,
        dx: f64,
        close: bool,
        facing: f64,
        interval: u16,
        delay: &mut u16,
        recoil: &mut u8,
    ) -> bool {
        if let Some(s) = &mut self.swing {
            s.left -= 1;
            if s.left != 0 {
                return false;
            }
            let hit = close && s.target == target.index && dx * s.facing >= 0.;
            *delay = interval.saturating_sub(s.duration).max(6);
            *recoil = 5;
            self.swing = None;
            return hit;
        }
        if *delay == 0 && close && dx * facing >= 0. {
            let duration = (interval / 2).clamp(5, 12);
            self.swing = Some(Swing {
                target: target.index,
                facing,
                left: duration,
                duration,
            });
        }
        false
    }

    // Weapon.shoot adds the owner's aim error once per volley.
    pub fn error(&self, deviation: f64, roll: f64) -> f64 {
        let extra = if self.sniper {
            0.
        } else if self.aimed {
            5.
        } else {
            16.
        };
        ((roll - 0.5) * (deviation / (self.skill + 0.01) + extra)).to_radians()
    }

    pub fn cancel(&mut self) {
        self.swing = None;
        self.stance_ticks = 0;
        self.aimed = false;
        self.tracked = None;
        self.cycle = 0;
        self.aim = 0.;
    }
}

#[cfg(test)]
impl super::GameSession {
    pub(crate) fn check_raider_attacks(&mut self) {
        use super::Point;
        let mut spawn = self.combat.enemies[0].spawn.clone().unwrap();
        spawn.kind = "raider".into();
        spawn.variant = "raider1".into();
        spawn.weapon = "knife".into();
        spawn.ai = "stay".into();
        spawn.actions.clear();
        let p = self.world.sample(1.);
        self.combat.enemies.clear();
        self.combat.bullets.clear();
        let spec = self.materials.enemies["raider1"].clone();
        self.place_enemy(self.room, p.x + 15., p.y, p.x, spec, Some(spawn))
            .unwrap();
        let e = &mut self.combat.enemies[0];
        e.y = p.y;
        e.shot_delay = 0;
        assert!(!e.ranged);
        let hp = self.combat.player_hp;
        let packed = |s: &Self| {
            s.combat.pack(
                s.room,
                false,
                Default::default(),
                std::iter::empty(),
                &[],
                &[],
            )
        };
        assert_eq!(packed(self)[7], self.materials.raider_sprites["knife"]);
        for _ in 0..20 {
            self.tick_combat().unwrap();
            assert_eq!(hp, self.combat.player_hp);
            if self.combat.enemies[0]
                .raider
                .as_ref()
                .unwrap()
                .swing
                .is_some()
            {
                break;
            }
        }
        let e = &self.combat.enemies[0];
        let r = e.raider.as_ref().unwrap();
        let duration = r.swing.as_ref().unwrap().duration;
        let angle = packed(self)[8];
        for _ in 1..duration {
            self.tick_combat().unwrap();
            assert_eq!(hp, self.combat.player_hp);
        }
        assert_ne!(packed(self)[8], angle);
        // Crossing the attacker during the wind-up must evade this swing.
        self.combat.enemies[0].x = p.x - 15.;
        self.tick_combat().unwrap();
        assert_eq!(hp, self.combat.player_hp);
        for _ in 0..45 {
            self.tick_combat().unwrap();
            if self.combat.player_hp < hp {
                break;
            }
        }
        let after = self.combat.player_hp;
        assert!(after < hp);
        self.tick_combat().unwrap();
        assert_eq!(after, self.combat.player_hp);

        let r = Raider {
            skill: self.materials.enemies["raider5"].weapon_skill,
            ..Default::default()
        };
        let spread = self.materials.magazines["r32"].spread;
        let distance = 280.;
        assert!(r.error(spread, 0.99).tan() * distance > self.world.height() / 2.);
        assert_eq!(r.error(spread, 0.5), 0.);
        let mut r = r;
        let mut target = Target {
            index: None,
            faction: super::PLAYER_FACTION,
            feet: p,
            size: Point { x: 50., y: 70. },
        };
        let old = r.track(target, false);
        target.feet.y -= 80.;
        assert_eq!(r.track(target, false).y, old.y);
        r.cancel();
        assert_eq!(r.track(target, false).y, old.y - 80.);

        // A live gunner at 400 px fires during pursuit. Isolate the lane from
        // room props, let the simulation resolve the trajectory and player hit.
        let mut spawn = self.combat.enemies[0].spawn.clone().unwrap();
        spawn.variant = "raider5".into();
        spawn.weapon = "r32".into();
        spawn.ai.clear();
        let grid = &mut self.land.get_mut(&self.room).unwrap().grid;
        grid.0.fill(Default::default());
        let floor = (p.y / 40.).ceil() as usize;
        for t in &mut grid.0[floor * super::WIDTH..(floor + 1) * super::WIDTH] {
            t.phis = 1;
        }
        self.combat.enemies.clear();
        let spec = self.materials.enemies["raider5"].clone();
        self.place_enemy(self.room, p.x - 400., p.y, p.x, spec, Some(spawn))
            .unwrap();
        assert_eq!(packed(self)[7], self.materials.raider_sprites["r32"]);
        let mut shooter = self.combat.enemies[0].clone();
        shooter.y = p.y;
        shooter.dir = 1.;
        shooter.shot_delay = 0;
        shooter.shot_chance = 1.;
        self.logic.random = remains_logic::GameRandom::new(71823);
        let mut hits = 0;
        for _ in 0..20 {
            self.combat.enemies[0] = shooter.clone();
            self.combat.bullets.clear();
            self.combat.player_hp = hp;
            self.tick_combat().unwrap();
            assert_eq!(self.combat.bullets.len(), 1);
            assert!(self.combat.enemies[0].x > shooter.x);
            for _ in 0..3 {
                self.tick_combat().unwrap();
            }
            hits += usize::from(self.combat.player_hp < hp);
        }
        assert!((1..20).contains(&hits), "hits: {hits}/20");
    }
}
