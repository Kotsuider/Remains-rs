//! Typed settings persisted in the Rust extension of each save.
//! `GameSession` owns this value. `World`, `Snd` and `Ctr` receive a mirror for
//! the existing translated handlers and `Item.checkAuto`.
use crate::amf::Val;
use crate::session::Logic;
use remains_logic::{Result, V};
use std::collections::BTreeMap;

pub const LOOT: [&str; 14] = [
    "vsWeaponNew",
    "vsWeaponRep",
    "vsAmmoAll",
    "vsAmmoTek",
    "vsExplAll",
    "vsMedAll",
    "vsHimAll",
    "vsEqipAll",
    "vsStuffAll",
    "vsVal",
    "vsBook",
    "vsFood",
    "vsComp",
    "vsIngr",
];
pub const DEFAULT_GLOBAL_VOL: f64 = 0.4;
pub const DEFAULT_MUSIC_VOL: f64 = 0.2;
pub const DEFAULT_STEP_VOL: f64 = 0.5;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyBinding {
    pub a1: Option<String>,
    pub a2: Option<String>,
}
pub type KeyBindings = BTreeMap<String, KeyBinding>;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub zoom100: bool,
    pub quake_cam: bool,
    pub help_mess: bool,
    pub dial_on: bool,
    pub show_hit: u8,
    pub hint_tele: bool,
    pub sys_cur: bool,
    pub show_favs: bool,
    pub mat_filter: bool,
    pub error_show: bool,
    pub global_vol: f64,
    pub music_vol: f64,
    pub step_vol: f64,
    pub loot: [bool; 14],
    pub keys: KeyBindings,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            zoom100: true,
            quake_cam: true,
            help_mess: true,
            dial_on: true,
            show_hit: 2,
            hint_tele: true,
            sys_cur: false,
            show_favs: true,
            mat_filter: true,
            error_show: true,
            global_vol: DEFAULT_GLOBAL_VOL,
            music_vol: DEFAULT_MUSIC_VOL,
            step_vol: DEFAULT_STEP_VOL,
            loot: [true; 14],
            keys: KeyBindings::new(),
        }
    }
}

impl Settings {
    pub fn loot_index(id: &str) -> Option<usize> {
        LOOT.iter().position(|key| *key == id)
    }

    /// Apply a checkbox/row toggle. Returns false for rows that are navigation
    /// only or unknown.
    pub fn toggle(&mut self, id: &str, value: bool) -> bool {
        if let Some(index) = Self::loot_index(id) {
            self.loot[index] = value;
            return true;
        }
        match id {
            "zoom100" => self.zoom100 = value,
            "quake" => self.quake_cam = value,
            "help_mess" => self.help_mess = value,
            "dial_on" => self.dial_on = value,
            "hint_tele" => self.hint_tele = value,
            "sys_cur" => self.sys_cur = value,
            "show_favs" => self.show_favs = value,
            "mat_filter" => self.mat_filter = value,
            "err_show" => self.error_show = value,
            "show_hit1" | "show_hit2" => {
                let first = if id == "show_hit1" {
                    value
                } else {
                    self.show_hit > 0
                };
                let second = if id == "show_hit2" {
                    value
                } else {
                    self.show_hit == 2
                };
                self.show_hit = if first { 1 + u8::from(second) } else { 0 };
            }
            _ => return false,
        }
        true
    }

    /// Apply a 0..=100 slider position to one of the sound rows.
    pub fn set_volume(&mut self, id: &str, percent: f64) -> bool {
        let value = (percent.clamp(0., 100.) / 100.).min(1.);
        let target = match id {
            "opt1_1" => &mut self.global_vol,
            "opt1_2" => &mut self.music_vol,
            "opt1_3" => &mut self.step_vol,
            _ => return false,
        };
        // The original slider stores `toFixed(2)`.
        *target = (value * 100.).round() / 100.;
        true
    }

    pub fn volume(&self, id: &str) -> Option<f64> {
        Some(match id {
            "opt1_1" => self.global_vol,
            "opt1_2" => self.music_vol,
            "opt1_3" => self.step_vol,
            _ => return None,
        })
    }

    /// Publish the setting values into the translated game objects.
    pub fn publish(&self, logic: &Logic) -> Result<()> {
        let c = &logic.rt;
        let world = logic.world.clone();
        for (key, value) in [
            ("zoom100", self.zoom100),
            ("quakeCam", self.quake_cam),
            ("helpMess", self.help_mess),
            ("dialOn", self.dial_on),
            ("hintTele", self.hint_tele),
            ("sysCur", self.sys_cur),
            ("showFavs", self.show_favs),
            ("matFilter", self.mat_filter),
            ("errorShowOpt", self.error_show),
        ] {
            c.set(world.clone(), key, value.into())?;
        }
        c.set(world.clone(), "showHit", i32::from(self.show_hit).into())?;
        for (index, key) in LOOT.iter().enumerate() {
            c.set(world.clone(), key, self.loot[index].into())?;
        }
        let snd = c.class("Snd");
        for (key, value) in [
            ("globalVol", self.global_vol),
            ("musicVol", self.music_vol),
            ("stepVol", self.step_vol),
        ] {
            c.set(snd.clone(), key, value.into())?;
        }
        c.set(snd.clone(), "onSnd", (self.global_vol > 0.).into())?;
        c.set(snd, "onMusic", (self.music_vol > 0.).into())?;
        let mode = if self.zoom100 { 0 } else { 2 };
        let cam = c.get(world, "cam")?;
        c.call(cam, "setZoom", vec![mode.into()])?;
        Ok(())
    }

    pub fn apply_keys(&self, logic: &Logic) -> Result<()> {
        if self.keys.is_empty() {
            return Ok(());
        }
        let c = &logic.rt;
        let ctr = c.get(logic.world.clone(), "ctr")?;
        let obj = c.object(&[]);
        for (id, binding) in &self.keys {
            let entry = c.object(&[]);
            let a1 = match &binding.a1 {
                Some(value) => V::S(value.clone()),
                None => V::Null,
            };
            let a2 = match &binding.a2 {
                Some(value) => V::S(value.clone()),
                None => V::Null,
            };
            c.set(entry.clone(), "a1", a1)?;
            c.set(entry.clone(), "a2", a2)?;
            c.set(obj.clone(), id, entry)?;
        }
        c.call(ctr.clone(), "load", vec![obj])?;
        c.call(ctr, "updateKeys", vec![])?;
        Ok(())
    }

    /// Read the live key table from `Ctr` into typed storage.
    pub fn capture_keys(&mut self, logic: &Logic) -> Result<crate::controls::KeyMap> {
        let c = &logic.rt;
        let ctr = c.get(logic.world.clone(), "ctr")?;
        let names = c.get(ctr.clone(), "keyNames")?;
        let mut captions = std::collections::HashMap::new();
        let ids = c.get(ctr, "keyIds")?;
        let order = c.keys(ids.clone())?;
        self.keys.clear();
        for id in &order {
            let entry = c.get(ids.clone(), id)?;
            if !matches!(entry, V::Id(_)) {
                continue;
            }
            self.keys.insert(
                id.clone(),
                KeyBinding {
                    a1: value_text(c, &c.get(entry.clone(), "a1")?),
                    a2: value_text(c, &c.get(entry, "a2")?),
                },
            );
        }
        for code in self
            .keys
            .values()
            .flat_map(|b| [&b.a1, &b.a2])
            .flatten()
            .filter_map(|s| s.parse::<u16>().ok())
        {
            let name = c.get(names.clone(), &code.to_string())?;
            if c.truth(name.clone()) {
                captions.insert(code, c.text(name));
            }
        }
        // Keep Ctr order for bindings shared by several actions.
        Ok(crate::controls::KeyMap::from_bindings(
            order
                .iter()
                .filter_map(|id| self.keys.get(id).map(|b| (id.as_str(), b))),
            &captions,
        ))
    }
}

fn value_text(c: &remains_logic::Runtime, value: &V) -> Option<String> {
    match value {
        V::Null | V::U => None,
        _ => Some(c.text(value.clone())),
    }
}

fn flag(value: &Val, default: bool) -> bool {
    match value {
        Val::Bool(value) => *value,
        Val::Num(value) => *value != 0.,
        _ => default,
    }
}
fn number(value: &Val, default: f64) -> f64 {
    match value {
        Val::Num(value) if value.is_finite() => *value,
        Val::Bool(value) => f64::from(u8::from(*value)),
        Val::Text(value) => value.trim().parse().unwrap_or(default),
        _ => default,
    }
}
fn text_value(value: &Val) -> Option<String> {
    match value {
        Val::Text(value) => Some(value.clone()),
        Val::Num(value) if value.is_finite() => Some((*value as i64).to_string()),
        _ => None,
    }
}

pub fn save(settings: &Settings, logic: &Logic, extra: &mut Val) -> Result<()> {
    let mut settings = settings.clone();
    // The key table is edited in the translated page before the OK button.
    settings.capture_keys(logic)?;
    let out = &mut extra["settings"];
    for (key, value) in [
        ("zoom100", settings.zoom100),
        ("quakeCam", settings.quake_cam),
        ("helpMess", settings.help_mess),
        ("dialOn", settings.dial_on),
        ("hintTele", settings.hint_tele),
        ("sysCur", settings.sys_cur),
        ("showFavs", settings.show_favs),
        ("matFilter", settings.mat_filter),
        ("errorShowOpt", settings.error_show),
        ("vsWeaponNew", settings.loot[0]),
    ] {
        out[key] = Val::Bool(value);
    }
    out["showHit"] = Val::Num(f64::from(settings.show_hit));
    out["globalVol"] = Val::Num(settings.global_vol);
    out["musicVol"] = Val::Num(settings.music_vol);
    out["stepVol"] = Val::Num(settings.step_vol);
    for (index, key) in LOOT.iter().enumerate().skip(1) {
        out[*key] = Val::Bool(settings.loot[index]);
    }
    for (id, binding) in &settings.keys {
        let entry = &mut out["keys"][id.as_str()];
        entry["a1"] = binding
            .a1
            .as_ref()
            .map_or(Val::Null, |value| Val::Text(value.clone()));
        entry["a2"] = binding
            .a2
            .as_ref()
            .map_or(Val::Null, |value| Val::Text(value.clone()));
    }
    Ok(())
}

pub fn read(extra: &Val) -> Settings {
    let default = Settings::default();
    let s = &extra["settings"];
    let mut settings = Settings {
        zoom100: flag(&s["zoom100"], default.zoom100),
        quake_cam: flag(&s["quakeCam"], default.quake_cam),
        help_mess: flag(&s["helpMess"], default.help_mess),
        dial_on: flag(&s["dialOn"], default.dial_on),
        hint_tele: flag(&s["hintTele"], default.hint_tele),
        sys_cur: flag(&s["sysCur"], default.sys_cur),
        show_favs: flag(&s["showFavs"], default.show_favs),
        mat_filter: flag(&s["matFilter"], default.mat_filter),
        error_show: flag(&s["errorShowOpt"], default.error_show),
        show_hit: match &s["showHit"] {
            Val::Num(value) if value.is_finite() => (*value as i64).clamp(0, 2) as u8,
            _ => default.show_hit,
        },
        global_vol: number(&s["globalVol"], default.global_vol).clamp(0., 1.),
        music_vol: number(&s["musicVol"], default.music_vol).clamp(0., 1.),
        step_vol: number(&s["stepVol"], default.step_vol).clamp(0., 1.),
        loot: default.loot,
        keys: KeyBindings::new(),
    };
    for (index, key) in LOOT.iter().enumerate() {
        // Older saves only stored vsWeaponNew.
        let field = if index == 0 {
            &s["vsWeaponNew"]
        } else {
            &s[*key]
        };
        settings.loot[index] = flag(field, default.loot[index]);
    }
    for (id, binding) in s["keys"].fields() {
        let a1 = text_value(&binding["a1"]);
        let a2 = text_value(&binding["a2"]);
        settings.keys.insert(id.clone(), KeyBinding { a1, a2 });
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_original_world_and_sound() {
        let s = Settings::default();
        assert!(s.zoom100);
        assert_eq!(s.show_hit, 2);
        assert!(s.loot.iter().all(|value| *value));
        assert_eq!(
            (s.global_vol, s.music_vol, s.step_vol),
            (DEFAULT_GLOBAL_VOL, DEFAULT_MUSIC_VOL, DEFAULT_STEP_VOL)
        );
        assert!(s.keys.is_empty());
    }

    #[test]
    fn hit_options_keep_the_two_checkboxes_consistent() {
        let mut s = Settings::default();
        assert!(s.toggle("show_hit1", false));
        assert_eq!(s.show_hit, 0);
        assert!(s.toggle("show_hit2", true));
        assert_eq!(s.show_hit, 0);
        assert!(s.toggle("show_hit1", true));
        assert_eq!(s.show_hit, 1);
        assert!(s.toggle("show_hit2", true));
        assert_eq!(s.show_hit, 2);
        assert!(s.toggle("show_hit2", false));
        assert_eq!(s.show_hit, 1);
        assert!(s.toggle("show_hit1", false));
        assert_eq!(s.show_hit, 0);
    }

    #[test]
    fn loot_and_volume_updates_are_clamped() {
        let mut s = Settings::default();
        assert!(s.toggle("vsWeaponNew", false));
        assert!(!s.loot[0]);
        assert!(!s.toggle("autotake", true));
        assert!(s.set_volume("opt1_1", 137.4));
        assert_eq!(s.global_vol, 1.);
        assert!(s.set_volume("opt1_2", -4.));
        assert_eq!(s.music_vol, 0.);
        assert!(s.set_volume("opt1_3", 37.4));
        assert_eq!(s.step_vol, 0.37);
        assert!(!s.set_volume("unknown", 50.));
        assert_eq!(s.volume("opt1_3"), Some(0.37));
    }

    #[test]
    fn old_save_extension_reads_weapon_flag_and_defaults() {
        let mut extra = crate::amf::obj();
        extra["settings"]["vsWeaponNew"] = Val::Bool(false);
        let s = read(&extra);
        assert!(!s.loot[0]);
        assert!(s.loot[1..].iter().all(|value| *value));
        assert_eq!(s.show_hit, 2);
        assert_eq!(s.global_vol, 0.4);
    }

    #[test]
    fn settings_extension_round_trips() {
        let mut s = Settings::default();
        s.toggle("quake", false);
        s.set_volume("opt1_2", 65.);
        s.toggle("vsIngr", false);
        s.keys.insert(
            "keyLeft".into(),
            KeyBinding {
                a1: Some("90".into()),
                a2: None,
            },
        );
        let mut extra = crate::amf::obj();
        let out = &mut extra["settings"];
        for (key, value) in [("zoom100", s.zoom100), ("quakeCam", s.quake_cam)] {
            out[key] = Val::Bool(value);
        }
        out["showHit"] = Val::Num(f64::from(s.show_hit));
        out["globalVol"] = Val::Num(s.global_vol);
        out["musicVol"] = Val::Num(s.music_vol);
        out["stepVol"] = Val::Num(s.step_vol);
        for (index, key) in LOOT.iter().enumerate() {
            out[*key] = Val::Bool(s.loot[index]);
        }
        out["keys"]["keyLeft"]["a1"] = Val::Text("90".into());
        out["keys"]["keyLeft"]["a2"] = Val::Null;
        let back = read(&extra);
        assert!(!back.quake_cam);
        assert_eq!(back.music_vol, 0.65);
        assert!(!back.loot[13]);
        assert_eq!(back.keys["keyLeft"].a1.as_deref(), Some("90"));
    }
}
