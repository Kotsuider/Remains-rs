//! Lockpick / hack attempt resolution.
//! Mirrors fe.serv.Interact.act and Interact.getChance for both the HUD
//! preview and attempt resolution. No RNG is used for the preview.

/// Unlock chance tables indexed by `d + 2`, where `d = lock - skill`.
const CHANCE_NORMAL: [f64; 7] = [0.90, 0.75, 0.50, 0.30, 0.15, 0.05, 0.01];
const CHANCE_UP: [f64; 7] = [0.95, 0.80, 0.55, 0.35, 0.20, 0.08, 0.03];

use remains_data::Device;

/// A single room instance owns this state. AIR service codes never enter the rules.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub mine: u8,
    pub locked: u8,
    pub lock_level: u8,
    pub lock_att: i32,
    pub lock_hp: f64,
}

impl State {
    pub fn from_device(d: &Device, level: Option<f64>, rng: impl FnMut() -> f64) -> Self {
        let spec = &d.security;
        let (locked, lock_level, mine) = match level {
            Some(level) => generate(d, level, rng),
            None => (
                spec.fixed_lock.unwrap_or(spec.lock as u8),
                spec.lock_level,
                spec.mine,
            ),
        };
        Self {
            locked,
            lock_level,
            mine,
            lock_att: spec.lock_att,
            lock_hp: spec.lock_hp,
        }
    }
    pub fn protected(&self) -> bool {
        self.locked > 0 || self.mine > 0
    }
    pub fn disarm(&mut self) {
        self.locked = 0;
        self.mine = 0;
    }
}

#[derive(Default)]
pub struct Skills {
    pub key: bool,
    pub can_pick: bool,
    pub pick: i32,
    pub hack: i32,
    pub pick_master: i32,
    pub hack_master: i32,
    pub signal: i32,
    pub remine: i32,
    pub up: bool,
    pub ticks: u32,
}

pub fn plan(d: &Device, st: &State, skills: &Skills) -> Option<(Task, u32)> {
    let duration = |delta: i32| {
        d.time.saturating_add(if delta < 0 {
            skills.ticks * 3 / 5
        } else {
            skills.ticks
        })
    };
    if st.mine > 0 {
        let n = i32::from(st.mine);
        return Some((
            Task::Mine(
                n - if d.mine_tip == 6 {
                    skills.signal
                } else {
                    skills.remine
                },
            ),
            duration(n - skills.remine),
        ));
    }
    if st.locked == 0 {
        return Some((Task::Use, d.time));
    }
    if skills.key {
        return Some((Task::Key, 20));
    }
    if st.locked >= 100 {
        return None;
    }
    let (skill, master) = match d.lock_tip {
        1 if skills.can_pick => (skills.pick, skills.pick_master),
        2 => (skills.hack, skills.hack_master),
        _ => return None,
    };
    let delta = i32::from(st.locked) - skill;
    Some((
        Task::Pick {
            delta,
            master: master >= i32::from(st.lock_level),
            up: skills.up,
        },
        duration(delta),
    ))
}

pub fn chance(d: i32, up: bool) -> f64 {
    match d {
        ..=-3 => 1.,
        -2..=4 => (if up { CHANCE_UP } else { CHANCE_NORMAL })[(d + 2) as usize],
        _ => 0.,
    }
}

pub fn chance_percent(d: i32, up: bool) -> u32 {
    (chance(d, up) * 100.).round() as u32
}

pub fn generate(d: &Device, level: f64, mut rng: impl FnMut() -> f64) -> (u8, u8, u8) {
    let mech = level / 4.;
    let normal = matches!(d.lock_tip, 1 | 2);
    let mut lock = d.security.fixed_lock.unwrap_or_else(|| {
        if d.security.lock <= 0. {
            return 0;
        }
        let base = if d.security.lock_ch >= 1. || rng() < d.security.lock_ch {
            (d.security.lock
                + if normal {
                    (0.3 + rng()) * level * 0.7
                } else {
                    rng() * mech
                })
            .floor()
        } else {
            0.
        };
        (base + f64::from(rng() < d.security.lock.fract())) as u8
    });
    let mut mine = d.security.mine;
    if mine > 0 && !d.security.fixed_mine {
        let n = f64::from(mine);
        mine = match d.security.mine_ch {
            Some(ch) if rng() < ch => (rng() * (n + rng() * mech + 1.)) as u8,
            Some(_) => 0,
            None => (n + rng() * mech) as u8,
        };
        if mine >= 2 && rng() < 0.25 {
            mine -= 1;
        }
    }
    let mut master = d.security.lock_level;
    if lock < 100 {
        if normal {
            if d.security.low > 0. && rng() < d.security.low {
                lock = lock.div_ceil(2);
            }
            lock = lock.min(24);
            if lock > 2 && master == 0 {
                master = ((rng() * f64::from(lock - 2) / 3.2).round() as u8).min(5);
            }
        } else {
            lock = lock.min(7);
        }
    }
    (lock, master, mine.min(7))
}

pub fn hack_targets(room: &[Device]) -> Vec<usize> {
    room.iter()
        .enumerate()
        .filter_map(|(i, d)| d.hack.then_some(i))
        .collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Task {
    Key,
    Mine(i32),
    Pick { delta: i32, master: bool, up: bool },
    Use,
}

impl Task {
    pub fn percent(self) -> Option<u32> {
        match self {
            Self::Pick { delta, master, up } => {
                Some(if master { chance_percent(delta, up) } else { 0 })
            }
            _ => None,
        }
    }
}

pub struct Tools {
    pub pin: bool,
    pub pin_break: f64,
    pub damage: f64,
    pub attempts: i32,
}

#[derive(Debug, PartialEq)]
pub enum Notice {
    Silent,
    Key,
    MineFailed,
    Triggered,
    Disarmed,
    Hacked,
    Unlocked,
    Failed,
    Remaining(i32),
    LastAttempt,
    Blocked,
    Broken,
    PinBroken,
    Resisted,
}
pub struct Outcome {
    pub activate: bool,
    pub triggered: bool,
    pub pin_broken: bool,
    pub notice: Notice,
}

pub fn resolve(
    st: &mut State,
    d: &Device,
    task: Task,
    tools: Tools,
    mut rng: impl FnMut() -> f64,
) -> Outcome {
    let mut out = Outcome {
        activate: false,
        triggered: false,
        pin_broken: false,
        notice: Notice::Silent,
    };
    match task {
        Task::Key => {
            st.locked = 0;
            out.notice = Notice::Key;
        }
        Task::Use => out.activate = true,
        Task::Mine(delta) => {
            let triggered = rng()
                < if delta > 0 {
                    f64::from(delta + 1) * 0.15
                } else {
                    0.
                };
            out.triggered = triggered;
            if !triggered && rng() < f64::from(delta + 2) * 0.2 {
                out.notice = Notice::MineFailed;
            } else {
                st.mine = 0;
                out.activate = d.at_once && st.locked == 0;
                out.notice = if triggered {
                    Notice::Triggered
                } else {
                    Notice::Disarmed
                };
            }
        }
        Task::Pick { delta, .. } => {
            if rng() >= 1. - f64::from(task.percent().unwrap()) / 100. {
                st.locked = 0;
                out.notice = if d.lock_tip == 2 {
                    Notice::Hacked
                } else {
                    Notice::Unlocked
                };
                out.activate = d.at_once;
            } else if d.lock_tip == 2 {
                if st.lock_att == -100 {
                    st.lock_att = tools.attempts;
                }
                st.lock_att = st.lock_att.saturating_sub(1);
                out.notice = match st.lock_att {
                    11.. => Notice::Failed,
                    2..=10 => Notice::Remaining(st.lock_att),
                    1 => Notice::LastAttempt,
                    _ => {
                        st.locked = 100;
                        Notice::Blocked
                    }
                };
            } else {
                out.pin_broken =
                    tools.pin && (tools.pin_break >= 1. || pin_breaks(tools.pin_break, rng()));
                let (base, spread) = damage_pair(delta);
                st.lock_hp -= (f64::from(base + if tools.pin { 0 } else { 2 })
                    + rng() * f64::from(spread))
                    * tools.damage;
                out.notice = if st.lock_hp <= 0. {
                    st.locked = 100;
                    Notice::Broken
                } else if out.pin_broken {
                    Notice::PinBroken
                } else if st.lock_hp > 100. {
                    Notice::Resisted
                } else {
                    Notice::Failed
                };
            }
        }
    }
    out
}

/// Mechanical damage base/spread by delta `d = lock - skill`.
pub fn damage_pair(d: i32) -> (i32, i32) {
    match d {
        d if d <= 0 => (0, 2),
        1 => (1, 3),
        _ => (2, 4),
    }
}

/// Whether a pin breaks: `pinBreak >= 1 || random < pinBreak`.
pub fn pin_breaks(pin_break: f64, random: f64) -> bool {
    pin_break >= 1.0 || random < pin_break
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chance_table_edges() {
        assert_eq!(chance_percent(-3, false), 100);
        assert_eq!(chance_percent(-2, false), 90);
        assert_eq!(chance_percent(-1, false), 75);
        assert_eq!(chance_percent(0, false), 50);
        assert_eq!(chance_percent(1, false), 30);
        assert_eq!(chance_percent(2, false), 15);
        assert_eq!(chance_percent(3, false), 5);
        assert_eq!(chance_percent(4, false), 1);
        assert_eq!(chance_percent(5, false), 0);
    }

    #[test]
    fn chance_table_up() {
        assert_eq!(chance_percent(-3, true), 100);
        assert_eq!(chance_percent(-2, true), 95);
        assert_eq!(chance_percent(-1, true), 80);
        assert_eq!(chance_percent(0, true), 55);
        assert_eq!(chance_percent(1, true), 35);
        assert_eq!(chance_percent(2, true), 20);
        assert_eq!(chance_percent(3, true), 8);
        assert_eq!(chance_percent(4, true), 3);
        assert_eq!(chance_percent(5, true), 0);
    }

    #[test]
    fn chance_float_matches_table() {
        // d=1: 0.30 -> 30%
        assert!((chance(1, false) - 0.30).abs() < 1e-9);
        // d=1 up: 0.35
        assert!((chance(1, true) - 0.35).abs() < 1e-9);
    }

    #[test]
    fn damage_pairs() {
        assert_eq!(damage_pair(-5), (0, 2));
        assert_eq!(damage_pair(0), (0, 2));
        assert_eq!(damage_pair(1), (1, 3));
        assert_eq!(damage_pair(2), (2, 4));
        assert_eq!(damage_pair(9), (2, 4));
    }

    #[test]
    fn pin_break_rules() {
        assert!(pin_breaks(1.0, 0.9));
        assert!(!pin_breaks(0.0, 0.9));
        assert!(pin_breaks(0.5, 0.2));
    }

    fn tools(pin: bool) -> Tools {
        Tools {
            pin,
            pin_break: 0.5,
            damage: 1.,
            attempts: 5,
        }
    }
    fn pick(up: bool) -> Task {
        Task::Pick {
            delta: 1,
            master: true,
            up,
        }
    }

    #[test]
    fn mechanical_rolls_and_wear() {
        let d = Device {
            lock_tip: 1,
            ..Default::default()
        };
        let mut st = State {
            locked: 1,
            lock_hp: 10.,
            ..Default::default()
        };
        let mut rolls = [0.68, 0.2, 0.5].into_iter();
        let out = resolve(&mut st, &d, pick(false), tools(true), || {
            rolls.next().unwrap()
        });
        assert!(out.pin_broken);
        assert_eq!((st.locked, st.lock_hp), (1, 7.5));
        resolve(&mut st, &d, pick(false), tools(false), || 0.);
        assert_eq!(st.lock_hp, 4.5);
        let out = resolve(&mut st, &d, pick(false), tools(true), || 0.6);
        assert!(!out.pin_broken);
        resolve(&mut st, &d, pick(true), tools(true), || 0.68);
        assert_eq!(st.locked, 0);
        st.locked = 1;
        st.lock_hp = 1.;
        resolve(
            &mut st,
            &d,
            Task::Pick {
                delta: -4,
                master: false,
                up: true,
            },
            tools(false),
            || 0.99,
        );
        assert_eq!(st.locked, 100);
        let out = resolve(&mut st, &d, Task::Key, tools(false), || panic!());
        assert!(!out.activate);
        assert_eq!(st.locked, 0);
    }
    #[test]
    fn terminal_budget_and_lockout() {
        let d = Device {
            lock_tip: 2,
            ..Default::default()
        };
        let mut st = State {
            locked: 1,
            lock_att: -100,
            ..Default::default()
        };
        for left in (0..5).rev() {
            let out = resolve(&mut st, &d, pick(false), tools(true), || 0.);
            assert!(!out.pin_broken && !out.activate);
            assert_eq!(st.lock_att, left);
            assert_eq!(st.locked, if left == 0 { 100 } else { 1 });
        }
        st.locked = 1;
        st.lock_att = 1000;
        resolve(&mut st, &d, pick(false), tools(true), || 0.);
        assert_eq!(st.lock_att, 999);
    }
    #[test]
    fn room_targets_ignore_uid_and_group() {
        let mut d = Device {
            hack: true,
            ..Default::default()
        };
        let other = [d.clone()];
        let mut room = vec![d.clone(), Device::default()];
        d.uid = "named".into();
        d.group = "a".into();
        room.push(d);
        assert_eq!(hack_targets(&room), [0, 2]);
        assert!(hack_targets(&room[1..2]).is_empty());
        assert_eq!(hack_targets(&other), [0]);
    }
}
