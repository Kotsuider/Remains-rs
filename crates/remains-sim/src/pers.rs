//! Movement-related Pers modifiers, independent of the inventory UI.
use super::PlayerStats;

#[derive(Clone, Copy, Debug)]
pub struct Pers {
    pub speed_mult: f64,
    pub weapon_mass: f64,
    pub speed_ceiling: f64,
    pub run_mult: f64,
    pub swim_mult: f64,
    pub breath_drain: f64,
    pub able_fly: bool,
    pub in_battle: bool,
    pub load: u8,
}

impl Default for Pers {
    fn default() -> Self {
        Self {
            speed_mult: 1.,
            weapon_mass: 0.,
            speed_ceiling: 100.,
            run_mult: 2.,
            swim_mult: 1.,
            breath_drain: 1.,
            able_fly: false,
            in_battle: false,
            load: 0,
        }
    }
}

impl Pers {
    // @as3 partial fe.unit.Pers.invMassParam | Movement thresholds outside base and training rooms.
    pub fn burden(weapons: f64, other: [f64; 2], limits: [f64; 3]) -> u8 {
        let weapons_over = [0., 2., 4.]
            .into_iter()
            .filter(|d| weapons > limits[0] + d)
            .count();
        let other_over = other
            .into_iter()
            .zip(&limits[1..])
            .map(|(mass, limit)| usize::from(mass > *limit) + usize::from(mass > limit * 1.2))
            .sum::<usize>();
        (weapons_over + other_over) as u8
    }
    pub fn cap(self) -> f64 {
        match self.load {
            0 => 100.,
            1 => 7.,
            2 => 3.5,
            _ => 0.,
        }
    }
    pub fn accel(self) -> f64 {
        match self.load {
            0 => 1.,
            1 => 0.7,
            2 => 0.5,
            _ => 0.1,
        }
    }
    pub fn jump(self) -> f64 {
        match self.load {
            0 | 1 => 1.,
            2 => 0.5,
            _ => 0.,
        }
    }
    pub fn set_leg_injury(&mut self, stage: usize) {
        (self.speed_mult, self.run_mult) =
            [(1., 2.), (1., 1.7), (0.9, 1.4), (0.75, 1.)][stage.min(3)];
    }

    // UnitPlayer.control applies the penalty after the load cap, only above walking pace.
    pub(super) fn run_speed(self, speeds: remains_logic::PlayerSpeeds) -> f64 {
        if speeds.run > speeds.walk && self.weapon_mass >= 0.1 {
            speeds.run * (1. - self.weapon_mass).max(0.)
        } else {
            speeds.run
        }
    }

    pub fn speeds(self, stats: PlayerStats) -> remains_logic::PlayerSpeeds {
        remains_logic::compute_player_speeds(
            stats.speed,
            self.speed_mult,
            self.run_mult,
            self.cap().min(self.speed_ceiling),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn movement_limits_combine_injury_load_and_weapon() {
        let stats = PlayerStats {
            speed: 8.,
            ..Default::default()
        };
        let mut p = Pers {
            weapon_mass: 0.2,
            ..Default::default()
        };
        p.set_leg_injury(2);
        let speeds = p.speeds(stats);
        assert_eq!(speeds.walk, 7.2);
        assert!((p.run_speed(speeds) - 7.2 * 1.4 * 0.8).abs() < 1e-9);
        p.load = 2;
        let capped = p.speeds(stats);
        assert_eq!(
            (capped.walk, p.run_speed(capped), p.jump()),
            (3.5, 3.5, 0.5)
        );
        p.load = 0;
        p.set_leg_injury(0);
        p.weapon_mass = 0.09;
        assert_eq!(p.run_speed(p.speeds(stats)), 16.);
    }

    #[test]
    fn exact_limits_are_not_overweight() {
        let limits = [10., 10., 10.];
        assert_eq!(Pers::burden(10., [10., 10.], limits), 0);
        assert_eq!(Pers::burden(12., [12., 10.], limits), 2);
        assert_eq!(Pers::burden(14.1, [12.1, 13.], limits), 7);
    }
}
