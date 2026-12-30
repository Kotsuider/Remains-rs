//! Physical bindings are resolved before gameplay. Keep physical keys for overlapping aliases.
use remains_sim::Input;
use std::collections::HashSet;
use winit::{event::MouseButton, keyboard::KeyCode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Left,
    Right,
    Down,
    Up,
    Run,
    Dash,
    Jump,
    JumpFree,
    Restart,
    Cast,
    Grab,
    Sats,
    Slot(usize),
    NextWave,
    Alicorn,
    Interact,
    Heal,
    Reload,
    Unload,
    Cycle,
    ToggleWeapon,
    Inventory,
    Pause,
    Exit,
    Attack,
    Kick,
    ToggleDebug,
    Scene(usize),
    Map,
    Zoom,
    Feel,
    Lighting,
    Unbound,
}

pub fn mouse(button: MouseButton) -> Action {
    match button {
        MouseButton::Left => Action::Attack,
        MouseButton::Right => Action::Grab,
        _ => Action::Unbound,
    }
}

pub fn slot(key: KeyCode) -> Option<usize> {
    use KeyCode::*;
    [
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ]
    .iter()
    .position(|k| *k == key)
}

pub fn binding(key: KeyCode, debug: bool) -> Action {
    use KeyCode::*;
    match key {
        KeyA | ArrowLeft => Action::Left,
        KeyD | ArrowRight => Action::Right,
        KeyW | ArrowUp => Action::Up,
        KeyS | ArrowDown => Action::Down,
        ShiftLeft | ShiftRight => Action::Run,
        KeyX => Action::Dash,
        Space => Action::Jump,
        KeyZ => Action::JumpFree,
        Backspace => Action::Restart,
        KeyR | KeyL => Action::Reload,
        KeyC | KeyT => Action::Cast,
        KeyQ => Action::Grab,
        KeyV => Action::Sats,
        k if slot(k).is_some() => Action::Slot(slot(k).unwrap()),
        KeyF => Action::Kick,
        KeyE => Action::Interact,
        KeyH => Action::Heal,
        KeyU => Action::Unload,
        KeyY => Action::Cycle,
        KeyB => Action::ToggleWeapon,
        Tab => Action::Inventory,
        KeyP => Action::Pause,
        Escape => Action::Exit,
        PageUp => Action::ToggleDebug,
        KeyN => Action::NextWave,
        _ if !debug => Action::Unbound,
        F1 => Action::Scene(0),
        F2 | KeyG => Action::Scene(9),
        F3 => Action::Scene(2),
        F8 => Action::Alicorn,
        F9 => Action::Scene(6),
        F10 => Action::Scene(7),
        F5 => Action::Map,
        F6 => Action::Zoom,
        F12 => Action::Feel,
        Home => Action::Lighting,
        _ => Action::Unbound,
    }
}

impl Action {
    // Bridge the existing inventory API until its menu commands are migrated.
    pub fn inventory_key(self) -> Option<KeyCode> {
        Some(match self {
            Self::Interact => KeyCode::KeyE,
            Self::Heal => KeyCode::KeyH,
            Self::Reload => KeyCode::KeyR,
            Self::Unload => KeyCode::KeyU,
            Self::Cycle => KeyCode::KeyQ,
            Self::Inventory => KeyCode::Tab,
            _ => return None,
        })
    }
}
#[derive(Default)]
pub struct Controls {
    held: HashSet<KeyCode>,
    pressed: HashSet<KeyCode>,
    tap_window: [u8; 3],
    last_horizontal: i8,
    dash_latched: bool,
    double_down: bool,
}

impl Controls {
    pub fn held(&self, action: Action) -> bool {
        self.held.iter().any(|k| binding(*k, false) == action)
    }
    pub fn key(&mut self, key: KeyCode, down: bool) {
        let tap = match binding(key, false) {
            Action::Left => Some(0),
            Action::Right => Some(1),
            Action::Down => Some(2),
            _ => None,
        };
        if down {
            if self.held.insert(key) {
                self.pressed.insert(key);
                match tap {
                    Some(i @ (0 | 1)) => {
                        self.last_horizontal = if i == 0 { -1 } else { 1 };
                        let shift = self.held(Action::Run);
                        if shift && self.tap_window[i] > 0 {
                            self.dash_latched = true;
                        }
                    }
                    Some(2) => self.double_down |= self.tap_window[2] > 0,
                    _ => {}
                }
            }
        } else if self.held.remove(&key)
            && let Some(i) = tap
        {
            self.tap_window[i] = 5;
        }
    }
    pub fn consume(&mut self) -> Input {
        use Action::*;
        let tapped = |a| self.pressed.iter().any(|k| binding(*k, false) == a);
        let pressed = |a| self.held(a) || tapped(a);
        let run = pressed(Run);
        let interact = pressed(Interact);
        let left = pressed(Left);
        let right = pressed(Right);
        let down = pressed(Down);
        let up = pressed(Up) && !pressed(JumpFree) && !down;
        let jump = pressed(Jump) || pressed(JumpFree);
        let horizontal = match (left, right) {
            (true, true) => self.last_horizontal,
            (true, false) => -1,
            (false, true) => 1,
            (false, false) => 0,
        };
        let dash_latched = std::mem::take(&mut self.dash_latched);
        let double_down = std::mem::take(&mut self.double_down);
        let input = Input {
            horizontal,
            dash: tapped(Dash) || dash_latched,
            run,
            up,
            jump,
            down,
            double_down,
            interact,
            reset: tapped(Restart),
        };
        self.tap_window = self.tap_window.map(|n| n.saturating_sub(1));
        self.pressed.clear();
        input
    }
}
