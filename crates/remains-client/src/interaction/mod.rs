//! A press selects one target. Only simulation ticks can finish a hold.
mod adapter;
mod devices;
mod target;
use crate::session::GameSession;
use remains_game::{
    DeviceId,
    lock::{self, Task},
};
use remains_logic::Result;
use remains_sim::Point;

#[derive(Clone, Copy)]
pub(crate) enum Target {
    Drop(usize),
    Container(usize),
    Device(usize, &'static str),
}

impl GameSession {
    pub(crate) fn interact(&mut self, throw_held: bool) -> Result<()> {
        if self.inventory.open || self.route.story.line.is_some() {
            return Ok(());
        }
        if throw_held && self.combat.powers.held.is_some() {
            self.throw_held();
            return Ok(());
        }
        if let Some(target) = self.target() {
            self.perform(target)?;
        }
        self.refresh_interaction()
    }
    fn perform(&mut self, target: Target) -> Result<()> {
        if self.interaction.hold.is_some() {
            return Ok(());
        }
        match target {
            Target::Drop(i) => self.collect_drop(i)?,
            Target::Container(i) => self.take_container(i)?,
            Target::Device(i, _) => self.use_device(i)?,
        }
        Ok(())
    }

    pub(crate) fn click_world(&mut self, at: Point) -> Result<bool> {
        if self.inventory.open || self.route.story.line.is_some() {
            return Ok(false);
        }
        let Some(target) = self.aimed_target(at) else {
            return Ok(false);
        };
        if let Target::Device(i, _) = target
            && self.requires_hold(i)
        {
            return Ok(true);
        }
        self.perform(target)?;
        self.refresh_interaction()?;
        Ok(true)
    }

    pub(crate) fn lock_task(&self, i: usize) -> Result<Option<(Task, u32)>> {
        let d = &self.land[&self.room].grid.1.devices[i];
        let st = &self.route.states[&self.room][i];
        if !st.security.protected() {
            return Ok(Some((Task::Use, d.time)));
        }
        let skills = self.interaction_skills(&d.key)?;
        Ok(lock::plan(d, &st.security, &skills))
    }
    fn device_id(&self, slot: usize) -> DeviceId {
        DeviceId {
            room: self.room,
            generation: self.route.generation,
            slot,
        }
    }
    pub(crate) fn start_hold(&mut self, i: usize) -> Result<()> {
        if self.interaction.hold.is_some() || !self.reaches(i) {
            return Ok(());
        }
        let Some((task, total)) = self.lock_task(i)? else {
            self.route
                .inform(self.help_text(self.label("client.noHack", "client.noHack")));
            return Ok(());
        };
        self.interaction.begin(self.device_id(i), task, total);
        Ok(())
    }
    pub(crate) fn cancel_hold(&mut self) {
        self.interaction.cancel();
    }

    fn reaches(&self, i: usize) -> bool {
        let Some(d) = self.land[&self.room].grid.1.devices.get(i) else {
            return false;
        };
        let st = &self.route.states[&self.room][i];
        if st.disabled
            || st.broken
            || d.body.is_some_and(|b| {
                self.objects[&self.room]
                    .bodies
                    .get(b)
                    .is_none_or(|b| b.disabled)
            })
        {
            return false;
        }
        let (base, target) = self.device_position(i);
        self.action_distance(base, target, Some(d)).is_some()
    }

    pub(crate) fn tick_hold(&mut self) -> Result<()> {
        let Some(held) = self.interaction.hold else {
            return Ok(());
        };
        let i = held.id.slot;
        let current = (self.device_id(i) == held.id
            && self.reaches(i)
            && !self.combat.defeated()
            && self.combat.powers.held.is_none())
        .then_some(held.id);
        let Some(h) = self.interaction.advance(current) else {
            return Ok(());
        };
        if self.lock_task(i)?.map(|v| v.0) != Some(h.task) {
            return Ok(());
        }
        let tools = self.interaction_tools()?;
        let d = &self.land[&self.room].grid.1.devices[i];
        let st = &mut self.route.states.get_mut(&self.room).unwrap()[i];
        let mine = st.security.mine;
        let out = lock::resolve(&mut st.security, d, h.task, tools, || {
            self.logic.rt.random()
        });
        if out.pin_broken {
            self.spend_pin()?;
        }
        if out.triggered && d.mine_tip != 6 {
            let level = crate::route::location_level(self.room, self.route.story.plant_difficulty);
            let damage = f64::from(mine)
                * 50.
                * (0.8 + self.logic.rt.random() * 0.4)
                * (1. + f64::from(level) * 0.1);
            self.injure(damage, 2)?;
        }
        if let Some(text) = remains_ui::Labels(self.materials.ui.as_ref().map(|ui| &ui.labels))
            .notification(out.notice)
        {
            self.route.inform(text);
        }
        if out.activate {
            self.activate_unlocked(i)?;
        }
        self.refresh_interaction()
    }
}

impl GameSession {
    pub(crate) fn interaction_view(&self) -> Result<(String, Option<remains_game::Preview>)> {
        if self.inventory.open
            || self.route.story.line.is_some()
            || self.combat.powers.held.is_some()
        {
            return Ok((String::new(), None));
        }
        let target = self.target();
        let devices = &self.land[&self.room].grid.1.devices;
        let slot = match target {
            Some(Target::Device(i, _)) => Some(i),
            Some(Target::Container(b)) => devices.iter().position(|d| d.body == Some(b)),
            _ => None,
        };
        let Some(i) = slot else {
            return Ok((self.target_label(target), None));
        };
        let d = &devices[i];
        let st = &self.route.states[&self.room][i];
        if !d.id.starts_with("term")
            && !d.gate
            && !st.security.protected()
            && !matches!(target, Some(Target::Container(_)))
        {
            return Ok((self.target_label(target), None));
        }
        let id = self.device_id(i);
        let held = self.interaction.hold.filter(|h| h.id == id);
        let task = match held {
            Some(h) => Some(h.task),
            None => self.lock_task(i)?.map(|v| v.0),
        };
        let (kind, status, action) = remains_game::describe(d, &st.security, st.open, task);
        let pos = self.device_position(i).0;
        let can_grab = d
            .body
            .is_some_and(|b| self.combat.aim_world.and_then(|a| self.grabbable_body(a)) == Some(b));
        let progress =
            held.map(|h| ((100 * u64::from(h.total - h.left)) / u64::from(h.total.max(1))) as u32);
        Ok((
            String::new(),
            Some(remains_game::Preview {
                id,
                anchor: [pos.x, pos.y],
                kind,
                status,
                action,
                can_grab,
                progress,
            }),
        ))
    }
}
