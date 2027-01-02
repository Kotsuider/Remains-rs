//! Physical bindings are resolved before gameplay. Keep physical keys for overlapping aliases.
use crate::settings::KeyBinding;
use remains_sim::Input;
use std::collections::{HashMap, HashSet};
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
    ItemNext,
    ItemPrev,
    UseItem,
    Reload,
    Unload,
    Cycle,
    ToggleWeapon,
    Inventory,
    Panel(i32, u8),
    Pause,
    Exit,
    Attack,
    Kick,
    ToggleDebug,
    Range,
    Scene(usize),
    Map,
    Zoom,
    Feel,
    Lighting,
    Unbound,
}

/// One outstanding press. A tap can wait three further simulation ticks.
#[derive(Default)]
pub struct FireTrigger {
    weapon: Option<String>,
    held: bool,
    attempts: u8,
    repeating: bool,
}

impl FireTrigger {
    pub fn press_status(&self, s: &crate::session::GameSession) -> &'static str {
        if self.held {
            "ignored_already_held"
        } else if s.logic.armory.borrow().equipped.is_none() {
            "no_weapon"
        } else if self.weapon.is_some() {
            "replaced_pending_tap"
        } else {
            "armed"
        }
    }

    pub fn cancel(&mut self, s: &crate::session::GameSession, reason: &str) {
        if self.weapon.is_some() || self.held {
            crate::fire_log::event(s, format_args!("cancel={reason}"));
        }
        *self = Self::default();
    }

    pub fn press(&mut self, weapon: Option<String>) {
        if !self.held {
            self.weapon = weapon;
            self.held = true;
            self.attempts = 1 + 3;
            self.repeating = false;
        }
    }

    pub fn release(&mut self) {
        self.held = false;
        // The last combat tick may have made the weapon ready after our
        // last poll. Let the first shot check readiness once more without
        // extending the tap buffer. Automatic repeats stop immediately.
        if self.repeating {
            *self = Self::default();
        }
    }

    pub fn tick(
        &mut self,
        session: &mut crate::session::GameSession,
    ) -> remains_logic::Result<bool> {
        let Some(id) = self.weapon.as_deref() else {
            return Ok(false);
        };
        let (same, loading) = {
            let armory = session.logic.armory.borrow();
            (
                armory.equipped.as_deref() == Some(id),
                armory.active().is_some_and(|w| w.loading > 0),
            )
        };
        if !same || session.combat.holstered {
            self.cancel(session, if same { "holstered" } else { "weapon_changed" });
            return Ok(false);
        }
        if session.combat.cooldown > 0 || loading {
            self.attempts = self.attempts.saturating_sub(1);
            let wait = if loading { "reload" } else { "cooldown" };
            crate::fire_log::event(
                session,
                format_args!("wait={wait} held={} remaining={}", self.held, self.attempts),
            );
            if !self.held && self.attempts == 0 {
                self.cancel(session, "tap_expired");
            }
            return Ok(false);
        }
        let automatic = session
            .materials
            .magazines
            .get(id)
            .or_else(|| session.materials.explosives.get(id))
            .or_else(|| session.materials.melee.get(id))
            .is_some_and(|spec| spec.automatic);
        let fired = session.fire()?;
        if fired {
            crate::fire_log::event(
                session,
                format_args!("FIRED auto={automatic} held={}", self.held),
            );
        }
        // Weapon.attack refreshes t_auto while a semi-auto trigger stays down.
        // Consume this press once. Only a new down event can arm it again.
        self.attempts = 0;
        self.repeating = fired && automatic && self.held;
        if !self.repeating {
            self.weapon = None;
        }
        Ok(fired)
    }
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

pub const GRAB: KeyCode = KeyCode::KeyQ;
pub const INTERACT: KeyCode = KeyCode::KeyE;
/// Translate a winit key into the AVM1/AVM2 key code used by `Ctr`.
pub fn as3_key(key: KeyCode) -> Option<u16> {
    use KeyCode::*;
    Some(match key {
        KeyA => 65,
        KeyB => 66,
        KeyC => 67,
        KeyD => 68,
        KeyE => 69,
        KeyF => 70,
        KeyG => 71,
        KeyH => 72,
        KeyI => 73,
        KeyJ => 74,
        KeyK => 75,
        KeyL => 76,
        KeyM => 77,
        KeyN => 78,
        KeyO => 79,
        KeyP => 80,
        KeyQ => 81,
        KeyR => 82,
        KeyS => 83,
        KeyT => 84,
        KeyU => 85,
        KeyV => 86,
        KeyW => 87,
        KeyX => 88,
        KeyY => 89,
        KeyZ => 90,
        Digit0 => 48,
        Digit1 => 49,
        Digit2 => 50,
        Digit3 => 51,
        Digit4 => 52,
        Digit5 => 53,
        Digit6 => 54,
        Digit7 => 55,
        Digit8 => 56,
        Digit9 => 57,
        Numpad0 => 96,
        Numpad1 => 97,
        Numpad2 => 98,
        Numpad3 => 99,
        Numpad4 => 100,
        Numpad5 => 101,
        Numpad6 => 102,
        Numpad7 => 103,
        Numpad8 => 104,
        Numpad9 => 105,
        F1 => 112,
        F2 => 113,
        F3 => 114,
        F4 => 115,
        F5 => 116,
        F6 => 117,
        F7 => 118,
        F8 => 119,
        F9 => 120,
        F10 => 121,
        F11 => 122,
        F12 => 123,
        ArrowLeft => 37,
        ArrowUp => 38,
        ArrowRight => 39,
        ArrowDown => 40,
        Space => 32,
        Enter | NumpadEnter => 13,
        Escape => 27,
        Backspace => 8,
        Tab => 9,
        ShiftLeft | ShiftRight => 16,
        ControlLeft | ControlRight => 17,
        AltLeft | AltRight => 18,
        CapsLock => 20,
        Delete => 46,
        Insert => 45,
        Home => 36,
        End => 35,
        PageUp => 33,
        PageDown => 34,
        Minus => 189,
        Equal => 187,
        BracketLeft => 219,
        BracketRight => 221,
        Backslash => 220,
        Semicolon => 186,
        Quote => 222,
        Comma => 188,
        Period => 190,
        Slash => 191,
        Backquote => 192,
        NumpadAdd => 107,
        NumpadSubtract => 109,
        NumpadMultiply => 106,
        NumpadDivide => 111,
        NumpadDecimal => 110,
        _ => return None,
    })
}

fn action_for_id(id: &str) -> Option<Action> {
    Some(match id {
        "keyLeft" => Action::Left,
        "keyRight" => Action::Right,
        "keyBeUp" => Action::Up,
        "keySit" => Action::Down,
        "keyJump" => Action::Jump,
        "keyRun" => Action::Run,
        "keyDash" => Action::Dash,
        "keyPunch" => Action::Kick,
        "keyReload" => Action::Reload,
        // World.step shortcuts mapped to the native page and zero-based sheet.
        "keyStatus" | "keyMed" => Action::Panel(1, 0),
        "keySkills" => Action::Panel(1, 1),
        "keyInvent" => Action::Panel(2, 0),
        "keyQuest" => Action::Panel(3, 0),
        "keyMap" => Action::Panel(3, 2),
        "keyMagic" | "keyDef" => Action::Cast,
        "keyTele" => Action::Grab,
        "keyAction" => Action::Interact,
        "keyCrack" => Action::Cycle,
        "keyPip" => Action::Inventory,
        "keySats" => Action::Sats,
        "keyItemNext" => Action::ItemNext,
        "keyItemPrev" => Action::ItemPrev,
        "keyItem" => Action::UseItem,
        "keyPot" => Action::Heal,
        "keyMana" => Action::ToggleWeapon,
        "keyPet" => Action::Unload,
        "keySpell1" => Action::JumpFree,
        "keyWeapon1" => Action::Slot(0),
        "keyWeapon2" => Action::Slot(1),
        "keyWeapon3" => Action::Slot(2),
        "keyWeapon4" => Action::Slot(3),
        "keyWeapon5" => Action::Slot(4),
        "keyWeapon6" => Action::Slot(5),
        "keyWeapon7" => Action::Slot(6),
        "keyWeapon8" => Action::Slot(7),
        "keyWeapon9" => Action::Slot(8),
        _ => return None,
    })
}

#[derive(Clone, Debug, Default)]
pub struct KeyMap {
    active: bool,
    bindings: HashMap<u16, Action>,
    dash_bound: bool,
    captions: HashMap<String, String>,
}
impl KeyMap {
    pub fn caption(&self, id: &str) -> &str {
        self.captions.get(id).map_or("???", String::as_str)
    }
    pub fn from_bindings<'a>(
        bindings: impl IntoIterator<Item = (&'a str, &'a KeyBinding)>,
        names: &HashMap<u16, String>,
    ) -> Self {
        let mut layout = Self {
            active: true,
            ..Default::default()
        };
        for (id, binding) in bindings {
            for value in [binding.a1.as_deref(), binding.a2.as_deref()]
                .into_iter()
                .flatten()
                .filter(|v| !v.is_empty() && *v != "0")
            {
                let code = value
                    .trim()
                    .parse::<u16>()
                    .ok()
                    .filter(|n| (1..256).contains(n));
                layout.captions.entry(id.to_owned()).or_insert_with(|| {
                    code.and_then(|n| names.get(&n))
                        .cloned()
                        .unwrap_or_else(|| value.to_owned())
                });
                if let (Some(code), Some(action)) = (code, action_for_id(id)) {
                    layout.bindings.entry(code).or_insert(action);
                    layout.dash_bound |= id == "keyDash";
                }
            }
        }
        layout
    }
    pub fn action(&self, key: KeyCode, debug: bool) -> Action {
        if debug && key == KeyCode::PageDown {
            return Action::Range;
        }
        if !self.active {
            return binding(key, debug);
        }
        if let Some(code) = as3_key(key)
            && let Some(action) = self.bindings.get(&code)
        {
            return *action;
        }
        use KeyCode::*;
        match key {
            ArrowLeft => Action::Left,
            ArrowRight => Action::Right,
            ArrowUp => Action::Up,
            ArrowDown => Action::Down,
            Backspace => Action::Restart,
            KeyP => Action::Pause,
            Escape => Action::Exit,
            PageUp => Action::ToggleDebug,
            KeyN => Action::NextWave,
            KeyX if !self.dash_bound => Action::Dash,
            _ if debug => match key {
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
            },
            _ => Action::Unbound,
        }
    }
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
        KeyR => Action::Reload,
        KeyL | KeyO => Action::Panel(1, 0),
        KeyK => Action::Panel(1, 1),
        KeyI => Action::Panel(2, 0),
        KeyJ => Action::Panel(3, 0),
        KeyM => Action::Panel(3, 2),
        KeyC | KeyT => Action::Cast,
        GRAB => Action::Grab,
        KeyV => Action::Sats,
        k if slot(k).is_some() => Action::Slot(slot(k).unwrap()),
        KeyF => Action::Kick,
        INTERACT => Action::Interact,
        BracketLeft => Action::ItemPrev,
        BracketRight => Action::ItemNext,
        Backslash => Action::UseItem,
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
        PageDown => Action::Range,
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
            Self::Interact => INTERACT,
            Self::ItemNext => KeyCode::BracketRight,
            Self::ItemPrev => KeyCode::BracketLeft,
            Self::UseItem => KeyCode::Backslash,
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
    pub layout: KeyMap,
}

impl Controls {
    pub fn set_layout(&mut self, layout: KeyMap) {
        self.layout = layout;
    }
    pub fn action(&self, key: KeyCode, debug: bool) -> Action {
        self.layout.action(key, debug)
    }
    pub fn held(&self, action: Action) -> bool {
        self.held
            .iter()
            .any(|k| self.layout.action(*k, false) == action)
    }
    pub fn key(&mut self, key: KeyCode, down: bool) {
        let tap = match self.layout.action(key, false) {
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
        let tapped = |a| {
            self.pressed
                .iter()
                .any(|k| self.layout.action(*k, false) == a)
        };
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
