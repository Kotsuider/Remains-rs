use crate::{
    route::{apply_gate, overlaps},
    session::GameSession,
};
use remains_logic::Result;
use remains_sim::Point;

impl GameSession {
    pub(crate) fn gate(&mut self, i: usize, open: bool) -> bool {
        let d = &self.land[&self.room].grid.1.devices[i];
        let st = &mut self.route.states.get_mut(&self.room).unwrap()[i];
        if !d.gate || st.broken || st.security.locked > 0 {
            return false;
        }
        if !open
            && (overlaps(
                d,
                self.world.sample(1.),
                self.world.stats().width,
                self.world.height(),
            ) || self.objects[&self.room]
                .bodies
                .iter()
                .any(|b| !b.spec.fixed && overlaps(d, b.pos, b.spec.width, b.spec.height))
                || self.combat.enemies.iter().any(|e| {
                    !e.dead
                        && e.room == self.room
                        && overlaps(d, Point { x: e.x, y: e.y }, e.spec.width, e.spec.height)
                }))
        {
            if d.autoclose > 0 && st.close_in == 0 {
                st.close_in = 5;
            }
            return false;
        }
        st.open = open;
        st.close_in = if open { d.autoclose } else { 0 };
        apply_gate(
            &mut self.land.get_mut(&self.room).unwrap().grid,
            &self.combat.original_rooms[&self.room],
            i,
            st,
        );
        self.combat.room_dirty = true;
        self.combat.relight = true;
        true
    }

    pub(crate) fn command_device(&mut self, j: usize, action: &str, value: &str) -> Result<()> {
        let state = &mut self.route.states.get_mut(&self.room).unwrap()[j];
        match action {
            "off" => {
                state.disabled = true;
                state.marked = false;
            }
            "onoff" => state.disabled = !state.disabled,
            "on" => state.disabled = false,
            "sign" => state.marked = value == "1",
            "unlock" | "hack" => {
                let d = &self.land[&self.room].grid.1.devices[j];
                if action == "hack" && !d.hack {
                    return Ok(());
                }
                let changed = state.security.protected() || state.disabled;
                state.disabled = false;
                state.security.disarm();
                let at_once = changed && action == "hack" && d.at_once;
                let size = d.body.map_or([d.w as f64 * 40., d.h as f64 * 40.], |i| {
                    let spec = &self.objects[&self.room].bodies[i].spec;
                    [spec.width, spec.height]
                });
                let center = self.device_position(j).1;
                self.combat.shine(self.room, center, size);
                if at_once {
                    self.activate_unlocked(j)?;
                }
            }
            "open" | "close" | "swap" => {
                let open = if action == "swap" {
                    !state.open
                } else {
                    action == "open"
                };
                self.gate(j, open);
            }
            _ => {}
        }
        Ok(())
    }
    pub(crate) fn hit_switch(&mut self, i: usize) -> Result<()> {
        let st = &self.route.states[&self.room][i];
        if st.disabled || st.broken || st.open || st.security.protected() {
            return Ok(());
        }
        self.activate_unlocked(i)?;
        if self.room == remains_import::SHOOTING_RANGE {
            let devices = &self.land[&self.room].grid.1.devices;
            let states = &self.route.states[&self.room];
            let solved = (1..=6).all(|n| {
                let uid = format!("buttons6F{n}");
                devices
                    .iter()
                    .zip(states)
                    .any(|(d, s)| d.uid == uid && s.open)
            });
            if solved {
                let prizes: Vec<_> = devices
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| d.prize)
                    .map(|(j, d)| (j, d.gate))
                    .collect();
                for (j, gate) in prizes {
                    self.command_device(j, "unlock", "")?;
                    if gate {
                        self.gate(j, true);
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn requires_hold(&self, i: usize) -> bool {
        let d = &self.land[&self.room].grid.1.devices[i];
        self.route.states[&self.room][i].security.protected()
            || (d.id.starts_with("term") && d.time > 0)
    }
    pub fn use_device(&mut self, i: usize) -> Result<()> {
        let st = &self.route.states[&self.room][i];
        let d = &self.land[&self.room].grid.1.devices[i];
        if d.remote_only || d.shot_target || st.disabled || st.broken {
            return Ok(());
        }
        if self.requires_hold(i) {
            return self.start_hold(i);
        }
        self.activate_unlocked(i)
    }
}
