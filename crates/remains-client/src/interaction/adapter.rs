//! Read the current Invent and Pers values at the boundary of the typed rules.
use crate::session::GameSession;
use remains_game::lock::{Skills, Tools};
use remains_logic::Result;
impl GameSession {
    pub(super) fn interaction_skills(&self, key: &str) -> Result<Skills> {
        let c = &self.logic.rt;
        let pers = c.get(self.logic.world.clone(), "pers")?;
        let ranks = c.get(pers.clone(), "skills")?;
        let stat = |k: &str| -> Result<i32> { Ok(c.num(c.get(pers.clone(), k)?) as i32) };
        let rank = |k: &str| -> Result<i32> { Ok(c.num(c.get(ranks.clone(), k)?) as i32) };
        let owns = |id: &str| self.quantity(id).is_ok_and(|n| n > 0);
        let pick = rank("lockpick")?;
        let hack = rank("science")?;
        let st = self.combat.powers.stimulants;
        let gear = self.logic.gear.get();
        Ok(Skills {
            key: !key.is_empty() && owns(key),
            can_pick: stat("possLockPick")? > 0 || gear.can_pick,
            pick: stat("lockPick")?.max(pick) + st.skill() + gear.pick,
            hack: stat("hacker")?.max(hack) + st.skill() + gear.hack,
            pick_master: stat("unlockMaster")?.max(pick) + st.mastery(),
            hack_master: stat("hackerMaster")?.max(hack) + st.mastery(),
            signal: stat("signal")?,
            remine: stat("remine")? + st.mastery(),
            up: stat("upChance")? > 0 || gear.up,
            ticks: stat("lockPickTime")?.max(0) as u32,
        })
    }
    pub(super) fn interaction_tools(&self) -> Result<Tools> {
        let c = &self.logic.rt;
        let pers = c.get(self.logic.world.clone(), "pers")?;
        let stat = |k: &str| -> Result<f64> { Ok(c.num(c.get(pers.clone(), k)?)) };
        let perk = |id: &str| self.combat.powers.perk(id) > 0;
        let tools = Tools {
            pin: self.quantity("pin")? > 0,
            pin_break: stat("pinBreak")?.min(if perk("infiltrator") { 0.5 } else { 1. }),
            damage: if perk("infiltrator") {
                0.75
            } else {
                stat("lockAtt")?
            },
            attempts: if perk("coolhacker") {
                5
            } else {
                stat("hackAtt")? as i32
            },
        };
        Ok(tools)
    }
    pub(super) fn spend_pin(&self) -> Result<()> {
        let c = &self.logic.rt;
        let item = self.logic.item("pin", &self.materials)?;
        c.set(item, "kol", self.quantity("pin")?.saturating_sub(1).into())?;
        self.logic.recount_items()?;
        Ok(())
    }
}
