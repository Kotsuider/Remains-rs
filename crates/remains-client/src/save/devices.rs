//! AIR keys by object code. The native extension preserves the old slot order
//! and stores current wear and remaining attempts separately from AIR.
use super::{Val, Val::*, list, location, number, position};
use crate::route::State;
use remains_import::{Coord, Device, Land};

fn difficulty(value: u8) -> u8 {
    match value {
        101 => 0,
        102 => 100,
        n => n,
    }
}

pub(super) fn store(
    g: &mut Val,
    deltas: &mut Vec<Val>,
    coord: Coord,
    i: usize,
    d: &Device,
    s: &State,
    empty: bool,
) {
    let changed = s.open != d.open
        || s.disabled != d.disabled
        || d.security.lock > 0.
        || s.security.locked > 0
        || d.security.mine > 0
        || s.security.mine > 0
        || s.marked != d.marked
        || s.broken
        || s.inside
        || s.hp != d.hp
        || s.pos.is_some()
        || s.close_in > 0;
    if !d.code.is_empty() && (changed || empty || !matches!(g["objs"][&d.code], Null)) {
        let o = &mut g["objs"][&d.code];
        if d.gate
            || d.security.lock > 0.
            || s.security.locked > 0
            || d.security.mine > 0
            || s.security.mine > 0
        {
            o["lock"] = number(match s.security.locked {
                100 => 102,
                0 if d.security.lock > 0. => 101,
                n => n,
            });
            o["lockLevel"] = number(s.security.lock_level);
            o["mine"] = number(if s.security.mine == 0 && d.security.mine > 0 {
                101
            } else {
                s.security.mine
            });
            o["open"] = number(s.open as u8)
        }
        if empty {
            o["loot"] = Num(1.)
        }
        if d.marked || s.marked || o["sign"].flag() {
            o["sign"] = number(s.marked as u8)
        }
    }
    if changed {
        deltas.push(list([
            Num(i as f64),
            Bool(s.open),
            Bool(s.disabled),
            number(s.security.locked),
            Bool(s.marked),
            Bool(s.broken),
            Bool(s.inside),
            number(s.hp),
            number(s.close_in),
            s.pos.map(|p| location(coord, p)).unwrap_or_default(),
            number(s.security.lock_level),
            number(s.security.mine),
            number(s.security.lock_hp),
            number(s.security.lock_att),
        ]))
    }
}

pub(super) fn restore_air(s: &mut State, d: &Device, o: &Val) {
    s.activated = d.id == "checkpoint" && o["act"].flag();
    if d.id == "checkpoint" {
        let act = o["act"].num();
        s.cp_active = if act >= 2. || d.checkpoint_main {
            2
        } else if s.activated {
            1
        } else {
            0
        };
        s.cp_frame = if act >= 2. || d.checkpoint_main {
            crate::route::CP_OPEN_FRAME
        } else if s.activated {
            crate::route::CP_REOPEN_FRAME
        } else {
            0
        };
        s.cp_playing = false;
    }
    if !matches!(o["open"], Null) {
        s.open = o["open"].flag()
    }
    if !matches!(o["lock"], Null) {
        s.security.locked = difficulty(o["lock"].num() as u8)
    }
    if let Num(n) = o["lockLevel"] {
        s.security.lock_level = n as u8;
    }
    if let Num(n) = o["mine"] {
        s.security.mine = if n >= 100. { 0 } else { n as u8 };
    }
    if !matches!(o["sign"], Null) {
        s.marked = o["sign"].flag();
    }
}

pub(super) fn restore_delta(states: &mut [State], v: &Val, land: &Land) {
    if let [
        i,
        open,
        off,
        lock,
        mark,
        broken,
        inside,
        hp,
        close,
        pos,
        extra @ ..,
    ] = v.rows()
        && let Some(s) = states.get_mut(i.num() as usize)
    {
        s.open = open.flag();
        s.disabled = off.flag();
        s.security.locked = difficulty(lock.num() as u8);
        if let [level, mine, hp, att, ..] = extra {
            s.security.lock_level = level.num() as u8;
            s.security.mine = mine.num() as u8;
            s.security.lock_hp = hp.num();
            s.security.lock_att = att.num() as i32;
        }
        s.marked = mark.flag();
        s.broken = broken.flag();
        s.inside = inside.flag();
        s.hp = hp.num() as u32;
        s.close_in = close.num() as u32;
        s.pos = position(pos, land).map(|(_, p)| p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_rows_and_air_codes() {
        let d = Device {
            code: "chest".into(),
            ..Default::default()
        };
        let mut st = State::default();
        st.security.lock_hp = 16.;
        st.security.lock_att = 7;
        for (code, expected) in [(101, 0), (102, 100), (3, 3)] {
            let mut air = Null;
            air["lock"] = number(code);
            restore_air(&mut st, &d, &air);
            assert_eq!(st.security.locked, expected);
            st.security.locked = 99;
            let row = list([
                number(0),
                Bool(false),
                Bool(false),
                number(code),
                Bool(false),
                Bool(false),
                Bool(false),
                number(10),
                number(0),
                Null,
            ]);
            restore_delta(std::slice::from_mut(&mut st), &row, &Land::new());
            assert_eq!(
                (
                    st.security.locked,
                    st.security.lock_hp,
                    st.security.lock_att
                ),
                (expected, 16., 7)
            );
        }
    }

    #[test]
    fn checkpoint_air_codes_restore_animation_state() {
        let d = Device {
            id: "checkpoint".into(),
            code: "cp".into(),
            ..Default::default()
        };
        for (act, active, frame) in [
            (0, 0, 0),
            (1, 1, crate::route::CP_REOPEN_FRAME),
            (2, 2, crate::route::CP_OPEN_FRAME),
        ] {
            let mut st = State::default();
            let mut air = Null;
            air["act"] = number(act);
            restore_air(&mut st, &d, &air);
            assert_eq!(
                (st.cp_active, st.cp_frame, st.cp_playing),
                (active, frame, false)
            );
        }
        let main = Device {
            checkpoint_main: true,
            ..d
        };
        let mut st = State::default();
        restore_air(&mut st, &main, &Null);
        assert_eq!(st.cp_active, 2);
        assert_eq!(st.cp_frame, crate::route::CP_OPEN_FRAME);
    }

    #[test]
    fn identical_devices_use_independent_slots() {
        let mut rows = vec![];
        let d = Device::default();
        for (i, n) in [1, 100].into_iter().enumerate() {
            let mut st = State::default();
            st.security.locked = n;
            st.security.lock_att = i as i32;
            store(&mut Null, &mut rows, (0, 0), i, &d, &st, false);
        }
        let mut result = [State::default(), State::default()];
        for row in rows.iter().rev() {
            restore_delta(&mut result, row, &Land::new());
        }
        assert_eq!(result[0].security.locked, 1);
        assert_eq!(result[1].security.locked, 100);
        assert_eq!(result[1].security.lock_att, 1);
    }
}
