//! PipPageOpt tabs 1 and 2. Only explicit commands touch save files.
use super::*;
use remains_import::player::{Appearance, Player};
use std::path::{Path, PathBuf};

struct Slot {
    path: PathBuf,
    title: String,
    name: String,
    level: String,
    land: String,
    date: String,
    detail: String,
    look: Option<Appearance>,
    enabled: bool,
}
#[derive(Default)]
pub(crate) struct Files {
    slots: Vec<Slot>,
    pub saving: bool,
    selected: Option<usize>,
    first: usize,
    count: usize,
    portrait: Option<(Appearance, Vec<u8>)>,
    pub message: String,
}
// AIR Res.getDate formats a Unix timestamp in the player's local time zone.
fn local_date(ms: f64) -> Option<String> {
    use windows_sys::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    };
    if !ms.is_finite() || ms <= 0. {
        return None;
    }
    let ticks = (ms as u64)
        .checked_add(11_644_473_600_000)?
        .checked_mul(10_000)?;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut t = SYSTEMTIME::default();
    // Both calls write to local structs. A null zone selects the current Windows zone.
    unsafe {
        if FileTimeToSystemTime(&file, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut t) == 0
        {
            return None;
        }
    }
    Some(format!(
        "{}.{:02}.{:02}  {}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute
    ))
}
fn index(action: &str) -> Option<usize> {
    action.strip_prefix("slot/")?.parse().ok()
}
impl Files {
    pub fn open(root: &Path, s: &GameSession, saving: bool) -> Self {
        let dir = root.join("RustSaves");
        let iron = s.iron_slot.as_ref();
        let mut paths = vec![dir.join(iron.map_or("auto.sav", String::as_str))];
        paths.extend((1..=10).map(|i| dir.join(format!("slot{i}.sav"))));
        if !saving {
            for path in crate::front::saves(root) {
                if !paths
                    .iter()
                    .any(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
                {
                    paths.push(path);
                }
            }
        }
        let slots = paths
            .into_iter()
            .enumerate()
            .map(|(i, path)| {
                let mut slot = Slot {
                    title: if i == 0 {
                        s.label("pip.autoslot", "Auto").into()
                    } else if i <= 10 {
                        format!("{} {i}", s.label("pip.saveslot", "Slot"))
                    } else {
                        path.file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    },
                    enabled: saving && (iron.is_none() || i == 0),
                    path,
                    name: String::new(),
                    level: String::new(),
                    land: String::new(),
                    date: String::new(),
                    detail: String::new(),
                    look: None,
                };
                let Ok(v) = crate::save::read_save(&slot.path) else {
                    if slot.path.exists() {
                        slot.enabled = false;
                        slot.detail = s.label("info.noLoadGame", "Load failed").into();
                        slot.title.push_str(" ×");
                    } else {
                        slot.title = s.label("pip.freeslot", "Empty").into();
                    }
                    return slot;
                };
                let p = &v["pers"];
                let g = &v["game"];
                if !saving {
                    slot.enabled = true;
                }
                if p["hardcore"].flag() {
                    slot.title.push_str(" {!}");
                    if saving && iron.is_none() {
                        slot.enabled = false;
                    }
                }
                slot.name = p["persName"].text().to_owned();
                slot.level = format!("{}", p["level"].num());
                let id = g["land"].text();
                slot.land = s.label(&format!("map.{id}"), id).into();
                slot.date = local_date(v["date"].num()).unwrap_or_else(|| "-------".into());
                let diff = s.label(&format!("gui.dif{}", g["dif"].num()), "—");
                slot.detail = format!(
                    "{}: {}\n{}\n\n{}: {}",
                    s.label("pip.level", "Level"),
                    slot.level,
                    slot.land,
                    s.label("pip.diff", "Difficulty"),
                    diff
                );
                for (on, label) in [
                    (p["hardcore"].flag(), "gui.opt2"),
                    (v["hardInv"].flag(), "gui.opt6"),
                    (p["rndpump"].flag(), "gui.opt4"),
                ] {
                    if on {
                        slot.detail.push_str(&format!("\n{}", s.label(label, "")));
                    }
                }
                if !v["ver"].text().is_empty() {
                    slot.detail.push_str(&format!(
                        "\n{}: {}",
                        s.label("gui.version", "Version"),
                        v["ver"].text()
                    ));
                }
                slot.detail.push_str(&format!(
                    "\n{}: {}\n{}: {}",
                    s.label("pip.tgame", "Time"),
                    remains_logic::format_game_time(g["t_save"].num()),
                    s.label("pip.saved", "Saved"),
                    slot.date
                ));
                slot.look = Some(crate::save::saved_look(&v));
                slot
            })
            .collect();
        Self {
            slots,
            saving,
            selected: (saving && iron.is_some()).then_some(0),
            ..Default::default()
        }
    }
    pub fn select(&mut self, action: &str) {
        if let Some(i) = index(action)
            && self.slots.get(i).is_some_and(|s| s.enabled)
        {
            self.selected = Some(i);
            self.message.clear();
        }
    }
    pub fn path(&self) -> Option<&Path> {
        self.slots
            .get(self.selected?)
            .filter(|s| s.enabled)
            .map(|s| s.path.as_path())
    }
    pub fn scroll(&mut self, delta: i32) {
        self.first = self
            .first
            .saturating_add_signed(delta as isize)
            .min(self.slots.len().saturating_sub(self.count));
    }
    fn current(&self, hover: &str) -> Option<&Slot> {
        self.slots.get(self.selected.or_else(|| index(hover))?)
    }
    pub fn preview(&mut self, root: &Path, hover: &str) {
        if let Some(look) = self.current(hover).and_then(|s| s.look)
            && self.portrait.as_ref().map(|p| p.0) != Some(look)
        {
            self.portrait = Player::preview(root, look).ok().map(|p| (look, p));
        }
    }
    pub(super) fn paint(
        &mut self,
        s: &GameSession,
        page: &V,
        hover: &str,
        targets: &mut Vec<(V, String)>,
    ) -> Result<()> {
        let c = &s.logic.rt;
        let vis = c.get(page.clone(), "vis")?;
        let rows = c.get(page.clone(), "statArr")?;
        self.count = c.num(c.get(rows.clone(), "length")?) as usize;
        for i in 0..self.count {
            let k = self.first + i;
            let row = c.get(rows.clone(), &i.to_string())?;
            let slot = self.slots.get(k);
            c.set(row.clone(), "visible", slot.is_some().into())?;
            let Some(slot) = slot else { continue };
            let action = format!("slot/{k}");
            for key in ["id", "scr", "check", "key1", "key2"] {
                visible(c, &row, key, false)?;
            }
            visible(
                c,
                &row,
                "ramka",
                self.selected == Some(k) || hover == action,
            )?;
            text(c, &row, "id", &action)?;
            text(c, &row, "nazv", &slot.title)?;
            text(
                c,
                &row,
                "ggName",
                &if slot.level.is_empty() {
                    String::new()
                } else {
                    format!("{} ({})", slot.name, slot.level)
                },
            )?;
            text(
                c,
                &row,
                "land",
                &slot.land.chars().take(18).collect::<String>(),
            )?;
            text(c, &row, "numb", "")?;
            let title = c.get(row.clone(), "nazv")?;
            c.set(title.clone(), "$dim", (!slot.enabled).into())?;
            c.set(title, "$active", (hover == action).into())?;
            targets.push((c.get(row, "back")?, action));
        }
        let current = self.current(hover);
        c.set(c.get(vis.clone(), "info")?, "y", 225.into())?;
        text(c, &vis, "nazv", current.map_or("", |r| &r.name))?;
        text(
            c,
            &vis,
            "info",
            if self.message.is_empty() {
                current.map_or("", |r| &r.detail)
            } else {
                &self.message
            },
        )?;
        visible(c, &vis, "butOk", self.path().is_some())?;
        visible(c, &vis, "butDef", !self.saving || !s.options.hardcore)?;
        Ok(())
    }
    pub fn draw(&self, canvas: &mut Canvas, hover: &str) {
        for (i, slot) in self
            .slots
            .iter()
            .enumerate()
            .skip(self.first)
            .take(self.count)
        {
            let action = format!("slot/{i}");
            if let Some([_, t, r, b]) = canvas.action_bounds(&action) {
                if !slot.date.is_empty() {
                    canvas.caption([r - 145., t, r - 3., b], &slot.date, [0, 255, 190], 14.);
                }
                if self.selected == Some(i) || hover == action {
                    canvas.outline_row(&action);
                }
            }
        }
        if let Some((look, pixels)) = &self.portrait
            && self.current(hover).and_then(|r| r.look) == Some(*look)
        {
            canvas.portrait(pixels, 936., 283., 1.15);
        }
    }
}

impl crate::App {
    pub(crate) fn open_files(&mut self, saving: bool) {
        let mut files = Files::open(&self.root, &self.session, saving);
        files.preview(&self.root, "");
        self.pip.files = Some(files);
    }
    pub(crate) fn file_action(&mut self, action: &str) {
        let Some(files) = &mut self.pip.files else {
            return;
        };
        if index(action).is_some() {
            files.select(action);
            files.preview(&self.root, action);
            return;
        }
        let saving = files.saving;
        let external = action == "butDef";
        let path = if external {
            if saving && self.session.options.hardcore {
                return;
            }
            let name = format!(
                "{}({}).sav",
                self.session.options.name, self.session.combat.powers.level
            );
            dialog(
                self.display.as_ref().map(|(w, _)| w.as_ref()),
                saving,
                &name,
            )
        } else {
            files.path().map(Path::to_owned)
        };
        let Some(path) = path else { return };
        if !saving {
            self.load_file(&path);
            return;
        }
        let c = &self.session.logic.rt;
        if c.get(self.session.logic.world.clone(), "pip")
            .and_then(|pip| c.get(pip, "noAct"))
            .is_ok_and(|v| c.truth(v))
        {
            files.message = self.session.label("info.noAct", "Unavailable").into();
            return;
        }
        let result = self.session.write_save(&path);
        if result.is_ok() {
            self.open_files(true);
        }
        let msg = match result {
            Ok(()) => format!(
                "{} — {}",
                self.session.label("pip.saved", "Saved"),
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
            Err(e) => self.session.file_error("info.noSaveGame", &e),
        };
        if let Some(files) = &mut self.pip.files {
            files.message = msg.clone();
        }
        self.session.route.notice(msg);
    }
}
fn dialog(window: Option<&winit::window::Window>, saving: bool, name: &str) -> Option<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::Win32(handle) = window?.window_handle().ok()?.as_raw() else {
        return None;
    };
    let mut buffer = vec![0u16; 32768];
    if saving {
        for (out, ch) in buffer.iter_mut().zip(
            name.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_")
                .encode_utf16()
                .take(240),
        ) {
            *out = ch;
        }
    }
    let filter: Vec<u16> = "*.sav\0*.sav\0\0".encode_utf16().collect();
    let mut params = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: handle.hwnd.get() as _,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        lpstrDefExt: windows_sys::w!("sav"),
        Flags: OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_EXPLORER
            | if saving {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    // The modal call borrows the owner and both buffers only until it returns.
    let ok = unsafe {
        if saving {
            GetSaveFileNameW(&mut params)
        } else {
            GetOpenFileNameW(&mut params)
        }
    };
    if ok == 0 {
        return None;
    }
    let path = PathBuf::from(OsString::from_wide(
        &buffer[..buffer.iter().position(|&x| x == 0)?],
    ));
    path.extension()?
        .eq_ignore_ascii_case("sav")
        .then_some(path)
}
