//! Keep the campaign (including its unrevealed fog) out of the preview session.
use super::*;
use remains_import::{Coord, Land, Room};
type Lights = std::collections::HashMap<Coord, remains_sim::lighting::LightMap>;
pub(super) struct Browser {
    saved: session::GameSession,
    lights: Lights,
    banks: Vec<PathBuf>,
    bank: usize,
    mirror: bool,
    index: usize,
}

fn step(index: usize, delta: isize, n: usize) -> usize {
    (index as isize + delta).rem_euclid(n as isize) as usize
}

impl App {
    pub(super) fn browse(&mut self, key: KeyCode) -> Result<(), String> {
        use KeyCode::*;
        if self.browser.is_some() && matches!(key, F4 | Escape | PageUp) {
            self.textures
                .load_scenery(&self.root, &self.browser.as_ref().unwrap().saved.land)
                .map_err(|e| e.to_string())?;
            let b = self.browser.take().unwrap();
            self.session = b.saved;
            self.lights = b.lights;
            self.pip.dirty = true;
            self.reset_time();
            if let Some((w, _)) = &self.display {
                let size = w.inner_size();
                w.set_title("Remains Rust");
                self.session
                    .resize(size.width, size.height)
                    .map_err(|e| format!("{e:?}"))?;
            }
            self.show_room();
            return Ok(());
        }
        let (banks, mut bank, index, mirror, reload) = if let Some(b) = &self.browser {
            let (db, di) = match key {
                ArrowLeft => (0, -1),
                ArrowRight => (0, 1),
                ArrowDown => (1, 0),
                ArrowUp => (-1, 0),
                KeyM => (0, 0),
                F6 => {
                    self.session.cycle_zoom().map_err(|e| format!("{e:?}"))?;
                    (0, 0)
                }
                _ => return Ok(()),
            };
            (
                b.banks.clone(),
                step(b.bank, db, b.banks.len()),
                if db == 0 {
                    step(b.index, di, self.session.land.len())
                } else {
                    0
                },
                b.mirror ^ (key == KeyM),
                db != 0 || key == KeyM,
            )
        } else {
            let mut paths: Vec<_> = std::fs::read_dir(self.root.join("Rooms"))
                .map_err(|e| e.to_string())?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|s| s.starts_with("rooms_") && s.ends_with(".xml"))
                })
                .collect();
            paths.sort();
            if paths.is_empty() {
                return Err("Нет банков".into());
            }
            let i = paths
                .iter()
                .position(|p| p.ends_with("rooms_plant.xml"))
                .unwrap_or(0);
            (paths, i, 0, false, true)
        };
        let mut index = index;
        if reload {
            let load = |path: &PathBuf| -> Result<Land, String> {
                let xml = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
                let mut land = Land::new();
                remains_import::visit_rooms(&xml, &self.session.materials, mirror, |name, grid| {
                    if grid.1.boxes.len() + grid.1.devices.iter().filter(|d| d.gate).count()
                        <= remains_import::MAX_OBJECTS
                        && grid.1.enemies.len() <= hud::MAX_ENEMIES
                    {
                        land.insert(
                            (land.len() as i32, 0),
                            Room {
                                name: name.to_owned(),
                                grid,
                            },
                        );
                    }
                    true
                })
                .map_err(|e| e.to_string())?;
                if land.is_empty() {
                    return Err("Нет доступных комнат".to_owned());
                }
                Ok(land)
            };
            let mut attempts = 0;
            let land = loop {
                match load(&banks[bank]) {
                    Ok(land) => break land,
                    Err(_) if matches!(key, ArrowUp | ArrowDown) && attempts + 1 < banks.len() => {
                        bank = step(bank, if key == ArrowUp { -1 } else { 1 }, banks.len());
                        attempts += 1;
                    }
                    Err(e) => return Err(e),
                }
            };
            index = index.min(land.len() - 1);
            let (_, mut data) = remains_import::load_land(&self.root).map_err(|e| e.to_string())?;
            data.ui = self.session.materials.ui.clone();
            data.enemies = self.session.materials.enemies.clone();
            let world = World::with_stats(Point { x: 960., y: 540. }, data.player_stats);
            let preview = session::GameSession::new(world, (index as i32, 0), land, data)
                .map_err(|e| format!("{e:?}"))?;
            self.textures
                .load_scenery(&self.root, &preview.land)
                .map_err(|e| e.to_string())?;
            if self.browser.is_none() {
                let saved = std::mem::replace(&mut self.session, preview);
                self.browser = Some(Box::new(Browser {
                    saved,
                    lights: std::mem::take(&mut self.lights),
                    banks,
                    bank,
                    index,
                    mirror,
                }));
            } else {
                self.session = preview;
            }
        } else if key != F6 {
            self.session
                .reset((index as i32, 0), Point { x: 960., y: 540. })
                .map_err(|e| format!("{e:?}"))?;
        }
        self.reset_time();
        self.pip.dirty = true;
        let b = self.browser.as_mut().unwrap();
        b.bank = bank;
        b.index = index;
        b.mirror = mirror;
        if let Some((w, _)) = &self.display {
            let size = w.inner_size();
            self.session
                .resize(size.width, size.height)
                .map_err(|e| format!("{e:?}"))?;
            w.set_title(&format!(
                "{}  {}/{}  {} {}   |   ← → комната   ↑ ↓ банк   M зеркало   F6 масштаб   F4 выход",
                b.banks[bank].file_name().unwrap().to_string_lossy(),
                index + 1,
                self.session.land.len(),
                self.session.land[&self.session.room].name,
                if mirror { "↔" } else { "" }
            ));
        }
        self.lights.clear();
        self.show_room();
        Ok(())
    }
}
