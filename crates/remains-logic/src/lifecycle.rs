//! Execute the translated World.step with a scoped host for the client-owned phases.
//! Only the frame driver is compiled here. Nested calls still use the real Runtime.
use crate::{Flow, Result, V, V::*};
use std::cell::RefCell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Land,
    ItemMass,
    WeaponMass,
    Camera,
}

// The generator takes &Runtime. This view intercepts only direct calls made by
// World.step, without storing a reference to a GameSession inside the VM.
struct Runtime<'a> {
    vm: &'a crate::Runtime,
    phase: RefCell<&'a mut dyn FnMut(Phase) -> Result<()>>,
}

impl std::ops::Deref for Runtime<'_> {
    type Target = crate::Runtime;
    fn deref(&self) -> &Self::Target {
        self.vm
    }
}

#[allow(
    non_snake_case,
    unused_assignments,
    unused_variables,
    clippy::collapsible_if
)]
#[path = "upper/level_26.rs"]
mod translated;

impl crate::Runtime {
    pub fn step_world(&self, world: V, mut phase: impl FnMut(Phase) -> Result<()>) -> Result<()> {
        let frame = Runtime {
            vm: self,
            phase: RefCell::new(&mut phase),
        };
        self.call_frame(|| translated::World_step(&frame, world, &[]))?;
        Ok(())
    }
}

impl Runtime<'_> {
    fn call(&self, obj: V, name: &str, args: Vec<V>) -> Result<V> {
        let class = self.class_name(obj.clone());
        match (class.as_str(), name) {
            ("Land", "step") => (self.phase.borrow_mut())(Phase::Land)?,
            ("Invent", "calcMass") => (self.phase.borrow_mut())(Phase::ItemMass)?,
            ("Invent", "calcWeaponMass") => (self.phase.borrow_mut())(Phase::WeaponMass)?,
            ("Camera", "calc") => (self.phase.borrow_mut())(Phase::Camera)?,
            ("GUI", "step") => self.info_tick(obj)?,
            ("Sats", "step") if !self.truth(self.get(obj.clone(), "active")?) => {}
            ("World", "showError") => return Err(Flow::Error(self.text(args[0].clone()))),
            ("Ctr" | "Snd" | "PipBuck", "step") | ("Sats", "step2") => {
                return self.vm.call(obj, name, args);
            }
            // Never accidentally run campaign code because upper-draft was enabled.
            _ => return Err(Flow::Unbound(format!("World.step -> {class}.{name}"))),
        }
        Ok(U)
    }

    // @as3 partial fe.inter.GUI.step | Target selection on a bound HUD, message lifetime and alpha. Dialog and animation phases pending.
    fn info_tick(&self, gui: V) -> Result<()> {
        if self.truth(self.get(gui.clone(), "levit_poss")?) {
            self.vm.call(gui.clone(), "setCelObj", vec![])?;
        }
        let num = |key| self.get(gui.clone(), key).map(|v| self.num(v));
        if num("kolStr")? > 0. {
            let script = self.get(gui.clone(), "dialScript")?;
            if !self.truth(script.clone()) || !self.truth(self.get(script, "running")?) {
                let t = num("t_info")? - 1.;
                self.set(gui.clone(), "t_info", N(t))?;
                if t == 0. {
                    self.vm.call(gui.clone(), "remStr", vec![])?;
                }
                if t == 100. {
                    self.set(gui.clone(), "prevInfoText", "".into())?;
                }
                if t <= 0. && num("kolStr")? > 0. {
                    self.set(gui.clone(), "t_info", 60.into())?;
                }
            }
        }
        let (target, mut actual) = (num("infoAlpha")?, num("realAlpha")?);
        if (target - actual).abs() > 0.01 {
            if target > actual {
                actual += 0.1;
            }
            if target < actual {
                actual -= 0.1;
            }
            self.set(gui, "realAlpha", N(actual))?;
        }
        Ok(())
    }
}
