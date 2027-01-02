//! Portable game rules, independent of the window, rendering and Flash.
pub mod lock;

use lock::Task;
use remains_data::Coord;

/// Slot order follows the imported room and the legacy save format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceId {
    pub room: Coord,
    pub generation: u64,
    pub slot: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Hold {
    pub id: DeviceId,
    pub task: Task,
    pub total: u32,
    pub left: u32,
}

#[derive(Default)]
pub struct Interaction {
    pub hold: Option<Hold>,
}
impl Interaction {
    pub fn begin(&mut self, id: DeviceId, task: Task, total: u32) {
        self.hold.get_or_insert(Hold {
            id,
            task,
            total,
            left: total,
        });
    }
    pub fn cancel(&mut self) {
        self.hold = None;
    }
    /// AS3 commits on the tick following the last decrement.
    pub fn advance(&mut self, current: Option<DeviceId>) -> Option<Hold> {
        let hold = self.hold.as_mut()?;
        if Some(hold.id) != current {
            self.cancel();
            return None;
        }
        if hold.left > 0 {
            hold.left -= 1;
            return None;
        }
        self.hold.take()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Chest,
    Container,
    Terminal,
    Door,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ready,
    Locked,
    Blocked,
    Trapped,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Key,
    Disarm,
    Pick(u32),
    MasterRequired,
    Open,
    Close,
    Use { hold: bool },
    ToolRequired,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preview {
    pub id: DeviceId,
    pub anchor: [f64; 2],
    pub kind: Kind,
    pub status: Status,
    pub action: Action,
    pub can_grab: bool,
    pub progress: Option<u32>,
}

pub fn describe(
    d: &remains_data::Device,
    st: &lock::State,
    open: bool,
    task: Option<Task>,
) -> (Kind, Status, Action) {
    let kind = if d.id.starts_with("term") {
        Kind::Terminal
    } else if d.gate {
        Kind::Door
    } else if d.id == "chest" {
        Kind::Chest
    } else {
        Kind::Container
    };
    let status = if st.mine > 0 {
        Status::Trapped
    } else if st.locked >= 100 {
        Status::Blocked
    } else if st.locked > 0 {
        Status::Locked
    } else {
        Status::Ready
    };
    let action = match task {
        Some(Task::Pick { master: false, .. }) => Action::MasterRequired,
        Some(t @ Task::Pick { .. }) => Action::Pick(t.percent().unwrap()),
        Some(Task::Key) => Action::Key,
        Some(Task::Mine(_)) => Action::Disarm,
        Some(Task::Use) if kind == Kind::Terminal => Action::Use { hold: d.time > 0 },
        Some(Task::Use) if open => Action::Close,
        Some(Task::Use) => Action::Open,
        None if d.lock_tip == 1 && status == Status::Locked => Action::ToolRequired,
        None => Action::Unavailable,
    };
    (kind, status, action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lock::{Skills, State, Tools};
    use remains_data::Device;
    #[test]
    fn one_press_one_commit_or_cancellation() {
        let a = DeviceId {
            room: (3, 0),
            slot: 4,
            generation: 2,
        };
        let mut input = Interaction::default();
        for other in [
            DeviceId { room: (4, 0), ..a },
            DeviceId { slot: 5, ..a },
            DeviceId { generation: 3, ..a },
        ] {
            input.begin(a, Task::Key, 20);
            input.begin(other, Task::Use, 1);
            assert_eq!(input.hold.unwrap().id, a);
            assert!(input.advance(Some(other)).is_none());
            assert!(input.hold.is_none());
        }
        input.begin(a, Task::Key, 20);
        for _ in 0..20 {
            assert!(input.advance(Some(a)).is_none());
        }
        assert_eq!(input.advance(Some(a)).unwrap().task, Task::Key);
        assert!(input.advance(Some(a)).is_none());
    }
    #[test]
    fn trap_precedes_key_and_preview_is_read_only() {
        let d = Device {
            lock_tip: 1,
            time: 15,
            ..Default::default()
        };
        let mut st = State {
            mine: 1,
            locked: 1,
            ..Default::default()
        };
        let mut skills = Skills {
            key: true,
            ticks: 30,
            ..Default::default()
        };
        assert_eq!(lock::plan(&d, &st, &skills), Some((Task::Mine(1), 45)));
        st.mine = 0;
        assert_eq!(lock::plan(&d, &st, &skills), Some((Task::Key, 20)));
        skills.key = false;
        assert_eq!(lock::plan(&d, &st, &skills), None);
        skills.can_pick = true;
        let original = st;
        for up in [false, true] {
            skills.up = up;
            let (task, ticks) = lock::plan(&d, &original, &skills).unwrap();
            assert_eq!(ticks, 45);
            assert_eq!(
                describe(&d, &original, false, Some(task)).2,
                Action::Pick(if up { 35 } else { 30 })
            );
            st = original;
            let out = lock::resolve(
                &mut st,
                &d,
                task,
                Tools {
                    pin: true,
                    pin_break: 1.,
                    damage: 1.,
                    attempts: 3,
                },
                || 0.68,
            );
            assert_eq!(st.locked, if up { 0 } else { 100 });
            assert_eq!(out.pin_broken, !up);
        }
    }
}
