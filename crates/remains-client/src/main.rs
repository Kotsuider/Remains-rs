#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod amf;
mod animation;
mod armory;
mod browser;
mod camera;
mod campaign_options;
mod combat;
mod commerce;
mod controls;
mod fire_log;
mod floaters;
mod save;
use controls::{Action, Controls};
mod front;
mod graphics;
mod health;
mod hud;
mod interaction;
mod inventory;
mod pipbuck;
mod powers;
mod progression;
mod route;
mod session;
mod settings;
mod story;
mod weapon_info;

use graphics::{Graphics, UiLayer};
use remains_sim::{Clock, Feel, HZ, Input, Point, World};
use std::{
    env,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{KeyEvent, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

struct Scenario {
    name: &'static str,
    label: &'static str,
    start: Point,
}

const RANGE: usize = 10;
const SCENARIOS: [Scenario; RANGE + 1] = [
    Scenario {
        name: remains_import::ROOM,
        label: "F1 / TUTORIAL",
        start: Point { x: 220., y: 300. },
    },
    Scenario {
        name: "room_2_1",
        label: "F2 / SLOPES",
        start: Point { x: 980., y: 470. },
    },
    Scenario {
        name: "room_4_1",
        label: "F3 / WATER",
        start: Point { x: 460., y: 410. },
    },
    Scenario {
        name: remains_import::ROOM,
        label: "F4 / LADDER",
        start: Point { x: 1420., y: 630. },
    },
    Scenario {
        name: "room_2_1",
        label: "F7 / CRAWL / W + D",
        start: Point { x: 610., y: 750. },
    },
    Scenario {
        name: "room_4_1",
        label: "F8 / SHORE / SPACE + D",
        start: Point { x: 660., y: 540. },
    },
    Scenario {
        name: "room_4_1",
        label: "F9 / LIFT",
        start: Point { x: 460., y: 370. },
    },
    Scenario {
        name: "room_0_0",
        label: "F10 / FLIGHT / Z",
        start: Point { x: 220., y: 585. },
    },
    Scenario {
        name: "room_4_1",
        label: "F11 / FLOATING BOX",
        start: Point { x: 640., y: 370. },
    },
    Scenario {
        name: "room_4_0",
        label: "G / ARMORY",
        start: Point { x: 1745., y: 610. },
    },
    Scenario {
        name: "buttons6",
        label: "PGDN / RANGE",
        start: Point { x: 940., y: 559. },
    },
];

// A diagnostic platform above the pool, independent of room art.
fn lift(tick: u64) -> remains_sim::Shelf {
    let phase = std::f64::consts::TAU * tick.saturating_sub(8) as f64 / 120.;
    let x = 460. + 130. * phase.sin();
    remains_sim::Shelf {
        left: x - 60.,
        right: x + 60.,
        top: 380. + 20. * (1. - phase.cos()),
    }
}

struct App {
    front: front::Front,
    browser: Option<Box<browser::Browser>>,
    loot: remains_import::player::sprites::LootAtlas,
    root: PathBuf,
    weapons: Option<remains_import::player::sprites::WeaponBank>,
    weapon_image: Option<String>,
    raider: Option<remains_import::player::sprites::SpriteImage>,
    trigger: controls::FireTrigger,
    session: session::GameSession,
    pip: pipbuck::PipBuck,
    cursor: [f32; 2],
    lights: std::collections::HashMap<remains_import::Coord, remains_sim::lighting::LightMap>,
    textures: remains_import::Textures,
    origins: [remains_import::Coord; SCENARIOS.len()],
    scenario: usize,
    debug_keys: bool,
    range_test: bool,
    campaign: bool,
    display: Option<(Arc<Window>, Graphics)>,
    pose: animation::Pose,
    motion: animation::Motion,
    player: remains_import::player::Player,
    clock: Clock,
    controls: Controls,
    last: Instant,
    stats: Instant,
    frames: u64,
    paused: bool,
    focused: bool,
    minimized: bool,
    smoke: bool,
    menu_frame: u8,
    slider_drag: Option<String>,
    error: Option<String>,
}

impl App {
    fn show_room(&mut self) {
        self.motion = Default::default();
        let grid = &self.session.land[&self.session.room].grid;
        let eye = self.session.world.eye_pos();
        let black = self.browser.is_none() && grid.1.black;
        let light = self
            .lights
            .entry(self.session.room)
            .or_insert_with(|| remains_sim::lighting::LightMap::new(black));
        light.light_sources(grid, &grid.1.light_sources);
        light.cast(grid, eye.x, eye.y);
        self.session.combat.relight = false;
        self.session.combat.room_dirty = false;
        if let Some((window, gpu)) = &mut self.display {
            let (x, y) = self.session.room;
            let label = format!("{}   ROOM {x}-{y}", SCENARIOS[self.scenario].label);
            gpu.set_room(grid, &label, &self.textures);
            gpu.update_fog(light.pixels());
            light.take_dirty();
            window.request_redraw();
        }
    }

    fn select(&mut self, events: &ActiveEventLoop, index: usize) {
        if let Err(e) = self
            .session
            .reset(self.origins[index], SCENARIOS[index].start)
            .and_then(|_| {
                if index == RANGE {
                    self.session.equip_range()
                } else if index == 9 {
                    let start = SCENARIOS[index].start;
                    self.session
                        .spawn_patrol(self.session.room, start.x, start.y)
                } else if index == 7 {
                    self.session.enable_flight()
                } else {
                    Ok(())
                }
            })
        {
            self.error = Some(format!("Session reset: {e:?}"));
            events.exit();
            return;
        }
        let grid = &self.session.land[&self.session.room].grid;
        self.lights.clear();
        self.lights.insert(
            self.session.room,
            remains_sim::lighting::LightMap::new(grid.1.black),
        );
        self.campaign = false;
        self.scenario = index;
        if index == 6 {
            self.session
                .land
                .get_mut(&self.session.room)
                .unwrap()
                .grid
                .2
                .push(lift(0));
        }
        self.pip.navigate(5);
        self.pose = Default::default();
        self.clock = Clock::default();
        self.reset_time();
        self.show_room();
    }

    fn interact(&mut self, events: &ActiveEventLoop, key: KeyCode) {
        if matches!(key, KeyCode::PageUp | KeyCode::PageDown) {
            self.pip.nav.hover.clear();
        }
        if key == controls::INTERACT {
            self.update_aim(self.clock.alpha());
        }
        if let Err(e) = self.session.action(key) {
            self.fail(events, format!("Inventory {key:?}: {e:?}"));
            return;
        }
        if self.session.inventory.trading && key == KeyCode::KeyE {
            self.pip.navigate(6);
            self.reset_time();
        } else if key == KeyCode::Tab && self.pip.nav.page == 6 {
            self.pip.navigate(1);
        }
        if (key == KeyCode::Tab || self.session.route.story.line.is_some()) && !self.smoke {
            self.reset_time();
            self.pip.nav.hover.clear();
        }
        self.redraw_menu();
    }

    fn panel_shortcut(&mut self, events: &ActiveEventLoop, page: i32, sheet: u8) {
        if self.session.inventory.open && (self.pip.nav.page, self.pip.nav.sheet) == (page, sheet) {
            self.menu_action(events, "but0");
            return;
        }
        if !self.session.inventory.open {
            self.interact(events, KeyCode::Tab);
            if !self.session.inventory.open {
                return;
            }
        }
        self.pip.navigate(page);
        self.pip.nav.switch_sheet(sheet);
        self.session.inventory.feedback.clear();
        if page == 2
            && self.session.inventory.category == 0
            && let Err(e) = self.session.select_category(1)
        {
            self.fail(events, format!("Inventory {e:?}"));
            return;
        }
        self.redraw_menu();
    }

    fn menu_action(&mut self, events: &ActiveEventLoop, action: &str) {
        match action {
            name if self.pip.files.is_some()
                && (name.starts_with("slot/") || matches!(name, "butOk" | "butDef")) =>
            {
                self.file_action(name)
            }
            "appearance" => self.pip.navigate(8),
            "but1" => self.pip.navigate(1),
            "but3" => self.pip.navigate(3),
            name if self.pip.nav.page == 3
                && ["quest/", "note/", "land/"]
                    .iter()
                    .any(|prefix| name.starts_with(prefix)) =>
            {
                self.pip.nav.selected = name.into()
            }
            "but4" if self.session.inventory.trading => self.pip.navigate(6),
            "but2" if matches!(self.pip.nav.page, 1 | 3 | 6) => {
                self.pip.navigate(2);
                if self.session.inventory.category == 0
                    && let Err(e) = self.session.select_category(1)
                {
                    self.fail(events, format!("Inventory {e:?}"));
                }
            }
            name if matches!(self.pip.nav.page, 1 | 3 | 6) && name.starts_with("sheet/") => {
                if let Ok(i @ 0..=3) = name[6..].parse()
                    && (i < 3 || self.pip.nav.page == 3)
                {
                    self.pip.nav.switch_sheet(i);
                    self.session.inventory.feedback.clear();
                }
            }
            name if self.pip.nav.page == 1
                && self.pip.nav.sheet == 0
                && name.starts_with("treat/") =>
            {
                if let Err(e) = self.session.treat(&name[6..]) {
                    self.fail(events, format!("Treatment {e:?}"));
                }
            }
            name if self.pip.nav.page == 1
                && self.pip.nav.sheet == 1
                && name.starts_with("train/") =>
            {
                if let Err(e) = self.session.train(&name[6..]) {
                    self.fail(events, format!("Skill {e:?}"));
                }
            }
            name if self.pip.nav.page == 1
                && self.pip.nav.sheet == 2
                && name.starts_with("perk/") =>
            {
                if let Err(e) = self.session.learn_perk(&name[5..]) {
                    self.fail(events, format!("Perk {e:?}"));
                }
            }
            name if self.pip.nav.page == 6 && name.starts_with("trade/") => {
                if let Err(e) = self.session.trade(self.pip.nav.sheet, &name[6..]) {
                    self.fail(events, format!("Trade {e:?}"));
                }
            }
            name if self.pip.nav.page == 2 && name.starts_with("category/") => {
                if let Ok(category) = name["category/".len()..].parse()
                    && let Err(e) = self.session.select_category(category)
                {
                    self.fail(events, format!("Inventory tab {e:?}"));
                }
                self.pip.nav.hover.clear();
            }
            name if self.pip.nav.page == 2 && name.starts_with("equip/") => {
                if let Err(e) = self.session.equip_visible(&name["equip/".len()..]) {
                    self.fail(events, format!("Equip {e:?}"));
                }
            }
            name if self.pip.nav.page == 5
                && (name.starts_with("key1:") || name.starts_with("key2:")) =>
            {
                if let Err(e) = self.pip.click_key(&self.session, name) {
                    self.fail(events, format!("Key bindings {e:?}"));
                }
            }
            name if name.starts_with("but") || name.starts_with("tab") => {
                match self.pip.click_button(&self.session, name) {
                    Ok(true) => self.interact(events, KeyCode::Tab),
                    Ok(false)
                        if self.pip.nav.page == 2
                            && name == "but2"
                            && self.session.inventory.category == 0 =>
                    {
                        if let Err(e) = self.session.select_category(1) {
                            self.fail(events, format!("Inventory tab {e:?}"));
                        }
                    }
                    Ok(false) => {
                        if self.pip.nav.page == 5 && matches!(name, "tab1" | "tab2") {
                            self.open_files(name == "tab2");
                        }
                        if self.pip.nav.page == 5 && matches!(name, "butOk" | "butDef") {
                            if let Err(e) = self.session.sync_keymap() {
                                self.fail(events, format!("Key bindings {e:?}"));
                                return;
                            }
                            self.controls.set_layout(self.session.keymap().clone());
                        }
                    }
                    Err(e) => self.fail(events, format!("PipBuck {name} {e:?}")),
                }
            }
            id => match self.pip.toggle(&mut self.session, id) {
                Ok(true) => {
                    if let Some((w, _)) = &self.display {
                        w.set_fullscreen(if w.fullscreen().is_some() {
                            None
                        } else {
                            Some(winit::window::Fullscreen::Borderless(None))
                        });
                    }
                }
                Ok(false) => (),
                Err(e) => self.fail(events, format!("PipBuck {e:?}")),
            },
        }
        self.redraw_menu();
    }
    fn next_line(&mut self, events: &ActiveEventLoop) {
        self.reset_time();
        if let Err(e) = self.session.advance_story() {
            return self.fail(events, format!("Dialogue {e:?}"));
        }
        self.redraw_menu();
    }

    fn redraw_menu(&mut self) {
        self.pip.dirty = true;
        if let Some((w, _)) = &self.display {
            w.request_redraw();
        }
    }
    fn running(&self) -> bool {
        !self.front.active
            && self.browser.is_none()
            && self.session.route.story.line.is_none()
            && !self.session.combat.defeated()
            && !self.session.inventory.open
            && (self.smoke || (!self.paused && self.focused && !self.minimized))
    }

    fn reset_time(&mut self) {
        self.trigger.cancel(&self.session, "reset");
        self.controls = Controls::default();
        self.controls.set_layout(self.session.keymap().clone());
        self.slider_drag = None;
        self.last = Instant::now();
        self.stats = self.last;
        self.frames = 0;
    }
    fn window_size(&self) -> Option<[f32; 2]> {
        let (window, _) = self.display.as_ref()?;
        let size = window.inner_size();
        Some([size.width as f32, size.height as f32])
    }

    fn fail(&mut self, events: &ActiveEventLoop, reason: String) {
        self.error = Some(reason);
        events.exit();
    }

    fn menu_target(&self) -> Option<String> {
        let (window, _) = self.display.as_ref()?;
        let size = window.inner_size();
        Some(
            self.pip
                .hit(self.cursor, [size.width as f32, size.height as f32]),
        )
    }

    fn update_aim(&mut self, alpha: f64) {
        self.session.combat.aim_world = self.session.camera.aim(self.cursor, alpha);
    }

    fn render(&mut self, events: &ActiveEventLoop) {
        let now = Instant::now();
        let running = self.running();
        let smoke_end = match self.scenario {
            0 => 72,
            5 => 62,
            // Raiders can delay or miss a shot. Allow follow-up fire, but still
            // require damage on both sides and exactly one player round spent.
            9 if self.session.combat.player_hp >= self.session.world.stats().hp => 180,
            _ => u64::from(HZ),
        };
        if running {
            for _ in 0..self.clock.advance(now - self.last) {
                // A slow frame can otherwise advance the floating box past its probe.
                if self.smoke && self.session.world.ticks >= smoke_end {
                    break;
                }
                if self.session.combat.powers.targeting {
                    break;
                }
                if self.smoke && self.scenario == 9 {
                    match self.session.world.ticks {
                        6 | 9 => self.interact(events, KeyCode::KeyF),
                        10 if self.menu_frame == 0 => {
                            self.interact(events, KeyCode::Tab);
                            break;
                        }
                        _ => (),
                    }
                }
                let input = if self.smoke {
                    match self.scenario {
                        7 => Input {
                            jump: self.session.world.ticks == 2,
                            up: self.session.world.ticks >= 3 && self.session.world.ticks < 17,
                            ..Default::default()
                        },
                        4 | 5 if self.session.world.ticks >= 10 => Input {
                            horizontal: 1,
                            up: true,
                            // Test reaching the shore. Release jump on dry land
                            // so held jump does not launch a second time.
                            jump: self.scenario == 5
                                && !(self.session.world.water() == remains_sim::Water::Dry
                                    && self.session.world.support() == remains_sim::Support::Solid),
                            ..Default::default()
                        },
                        0 if self.session.world.ticks >= 30 => Input {
                            horizontal: -1,
                            ..Default::default()
                        },
                        1 if self.session.world.ticks >= 8 => Input {
                            up: true,
                            horizontal: 1,
                            ..Default::default()
                        },
                        3 if self.session.world.ticks >= 10 => Input {
                            up: true,
                            ..Default::default()
                        },
                        _ => Input::default(),
                    }
                } else {
                    self.controls.consume()
                };
                if input.reset {
                    self.select(events, self.scenario);
                    break;
                }
                if self.scenario == 6 {
                    *self
                        .session
                        .land
                        .get_mut(&self.origins[6])
                        .unwrap()
                        .grid
                        .2
                        .last_mut()
                        .unwrap() = lift(self.session.world.ticks + 1);
                }
                let probe = self.smoke && self.scenario == 9 && self.session.world.ticks == 11;
                if probe {
                    let e = &self.session.combat.enemies[0];
                    self.session.combat.aim_world = Some(Point {
                        x: e.x,
                        y: e.y - e.spec.height * 0.5,
                    });
                } else if !self.smoke {
                    self.update_aim(1.);
                }
                if !self.session.combat.powers.queue.is_empty() {
                    self.trigger.cancel(&self.session, "SATS_queue");
                    if let Err(e) = self.session.execute_sats() {
                        return self.fail(events, format!("SATS {e:?}"));
                    }
                } else if self.controls.held(Action::Cast) {
                    self.session.cast();
                    self.trigger.cancel(&self.session, "cast");
                } else {
                    let result = if probe {
                        self.session.fire()
                    } else {
                        self.trigger.tick(&mut self.session)
                    };
                    match result {
                        Err(e) => return self.fail(events, format!("Fire: {e:?}")),
                        Ok(false) if probe => return self.fail(events, "G failed to fire".into()),
                        _ => (),
                    }
                }
                let support = self.session.world.support();
                let flying = self.session.world.flying();
                let changed = match self.session.tick(input) {
                    Ok(changed) => changed,
                    Err(e) => {
                        self.fail(events, format!("Session tick: {e:?}"));
                        return;
                    }
                };
                if support != self.session.world.support() || flying != self.session.world.flying()
                {
                    fire_log::event(&self.session, "motion_changed");
                }
                if std::mem::take(&mut self.session.route.refresh_plant) {
                    self.lights
                        .retain(|coord, _| coord.0 < remains_import::PLANT_X);
                    if let Err(e) = self.textures.load_scenery(&self.root, &self.session.land) {
                        self.session.route.notice(format!(
                            "{} — {e}",
                            self.session.label("client.scenery", "Room graphics")
                        ));
                    }
                }
                if self.campaign && self.session.route.autosave && self.running() {
                    self.session.route.autosave = false;
                    self.save_file("auto.sav");
                }
                self.session.step_horn();
                self.pose.face_movement(input.horizontal);
                if changed {
                    self.show_room();
                } else {
                    self.pose.tick(&self.session.world);
                    let eye = self.session.world.eye_pos();
                    let grid = &self.session.land[&self.session.room].grid;
                    let light = self
                        .lights
                        .entry(self.session.room)
                        .or_insert_with(|| remains_sim::lighting::LightMap::new(grid.1.black));
                    light.tick(
                        grid,
                        eye,
                        self.session.world.displacement(),
                        std::mem::take(&mut self.session.combat.relight),
                    );
                }
                let pose = self.session.combat.hoof_pose.unwrap_or(self.pose);
                self.motion.tick(
                    self.session.world.sample(1.).y,
                    self.session.combat.aim_world,
                    self.player.head_y(pose.clip, pose.index),
                    self.session.world.in_cover(),
                );
                self.session.combat.facing_left = self.pose.left;
                if self.session.route.story.line.is_some() {
                    self.pip.dirty = true;
                    self.reset_time();
                    break;
                }
                if self.session.combat.defeated() {
                    self.reset_time();
                    break;
                }
            }
        }
        if self.session.options.hardcore
            && self.session.combat.defeated()
            && !self.session.death_recorded
            && !self.smoke
        {
            self.save_file("auto.sav");
            self.session.death_recorded = true;
        }
        self.last = now;
        let alpha = self.clock.alpha();
        if !self.smoke && running {
            self.update_aim(alpha);
        }
        let Some((window, gpu)) = &mut self.display else {
            return;
        };
        let show_favorites = running && self.cursor[1] > window.inner_size().height as f32 - 15.;
        if self.pip.show_favorites != show_favorites {
            self.pip.show_favorites = show_favorites;
            self.pip.dirty = true;
        }
        let t = (self.session.world.ticks as f64 + alpha) / HZ as f64;
        if self.front.active {
            self.front.paint(
                &mut self.pip.canvas,
                self.session.materials.ui.as_ref().unwrap(),
            );
            gpu.update_ui(UiLayer::Title, &self.pip.canvas);
        } else {
            match self.pip.refresh_if_changed(&self.session, alpha) {
                Ok(true) => gpu.update_ui(
                    if self.session.inventory.open {
                        UiLayer::PipBuck
                    } else {
                        UiLayer::Hud
                    },
                    &self.pip.canvas,
                ),
                Ok(false) => {}
                Err(e) => return self.fail(events, format!("PipBuck {e:?}")),
            }
        }
        gpu.magic_color = self.session.options.look.colors[4];
        gpu.health = [
            self.session.combat.player_hp as f32,
            self.session
                .combat
                .powers
                .held
                .map_or(0., |target| match target {
                    crate::powers::Held::Crate(_, i) => (i + 1) as f32,
                    crate::powers::Held::Enemy(..) => 0.,
                }),
            f32::from(self.session.combat.hurt_ticks) / 9.,
        ];
        if self.session.combat.defeated() {
            gpu.update_panel(vec![
                if self.session.options.hardcore {
                    "GAME OVER   ESC"
                } else {
                    "YOU DIED   R RESTART"
                }
                .into(),
            ]);
        }
        let weapon = self.session.equipped_weapon_id();
        if self.weapon_image != weapon {
            gpu.has_weapon_tex = false;
            if let (Some(bank), Some(id)) = (&self.weapons, &weapon)
                && let Ok(img) = bank.render(id, graphics::WEAPON_TEX_SIZE, 1.)
            {
                gpu.set_weapon_sprite(&img);
            }
            self.weapon_image = weapon;
        }
        let player = self.session.world.sample(alpha);
        let armed = self.weapon_image.is_some()
            && !self.session.combat.holstered
            && !self.session.combat.defeated();
        let pose = combat::WeaponPose {
            alpha: if self.session.combat.powers.targeting {
                1.
            } else {
                alpha
            },
            player_x: player.x,
            player_y: player.y,
            player_height: self.session.world.height(),
            facing_left: self.pose.left,
            equipped: armed
                || (self.weapon_image.is_some()
                    && self.session.combat.lift_ticks > 0
                    && !self.session.combat.defeated()),
            has_weapon_tex: gpu.has_weapon_tex,
            has_raider_tex: gpu.has_raider_tex,
        };
        gpu.update_combat(
            &self.session.combat.pack(
                self.session.room,
                running
                    && !self.smoke
                    && (armed
                        || self.session.combat.powers.held.is_some()
                        || self.controls.held(Action::Cast)),
                pose,
                self.session
                    .inventory
                    .ground_items()
                    .filter(|(room, ..)| *room == self.session.room)
                    .map(|(_, pos, id, _)| (pos, self.loot.cells.get(id).copied().unwrap_or(0))),
                &self.session.npc_sprites(),
                &self.session.checkpoint_sprites(),
            ),
        );
        gpu.set_jump(&self.player, self.session.world.jump_visual());
        gpu.set_pose(
            &self.player,
            self.session.combat.hoof_pose.unwrap_or(self.pose),
            self.session.combat.powers.horn_alpha,
            self.motion.angles,
        );
        if std::mem::take(&mut self.session.combat.room_dirty) {
            gpu.update_room(&self.session.land[&self.session.room].grid, &self.textures);
        }
        gpu.update_objects(&self.session, alpha);
        if let Some(light) = self.lights.get_mut(&self.session.room)
            && light.take_dirty()
        {
            gpu.update_fog(light.pixels());
        }
        let platform = if self.scenario == 6 && self.session.room == self.origins[6] {
            let from = lift(self.session.world.ticks.saturating_sub(1));
            let to = lift(self.session.world.ticks);
            [
                (from.left + alpha * (to.left - from.left)) as f32,
                (from.top + alpha * (to.top - from.top)) as f32,
                120.,
                1.,
            ]
        } else {
            [0.; 4]
        };
        match gpu.draw(
            self.session.world.sample(alpha),
            self.session.world.height() as f32,
            t as f32,
            !running && self.session.route.story.line.is_none(),
            (&self.session.camera, alpha),
            platform,
        ) {
            Ok(true) => self.frames += 1,
            Ok(false) => {
                window.request_redraw();
                return;
            }
            Err(e) => {
                self.fail(events, e);
                return;
            }
        }
        if self.smoke && self.front.active {
            self.enter_game();
            return;
        }
        // Drive the paused menu by presented frames. World.step must stay at tick 10.
        if self.smoke && self.scenario == 9 && self.session.inventory.open {
            if self.session.world.ticks != 10 {
                return self.fail(events, "World advanced while PipBuck was open".into());
            }
            self.menu_frame += 1;
            match self.menu_frame {
                1 => self.menu_action(events, "autotake"),
                2 => {
                    if self.pip.hit([245., 184.], [1200., 800.]) != "vsWeaponNew" {
                        return self.fail(events, "Missing automatic pickup options".into());
                    }
                    self.menu_action(events, "vsWeaponNew");
                }
                3 => self.menu_action(events, "tab3"),
                4 => self.menu_action(events, "appearance"),
                5 => self.menu_action(events, "but2"),
                6 => {
                    if self.pip.nav.page != 2 {
                        return self.fail(events, "Inventory button did not open page 2".into());
                    }
                    if self.pip.canvas.target("equip/r32").is_none()
                        || self.pip.canvas.target("category/5").is_none()
                    {
                        return self.fail(events, "Missing inventory controls".into());
                    }
                    if self.session.equipped_weapon_id().is_some() {
                        return self
                            .fail(events, "Pickup equipped the weapon before selection".into());
                    }
                    self.menu_action(events, "equip/r32");
                    self.menu_action(events, "category/5");
                    self.interact(events, KeyCode::KeyL)
                }
                7..=9 => {
                    if !self
                        .session
                        .inventory
                        .stacks
                        .iter()
                        .any(|stack| stack.id == "p32")
                    {
                        return self.fail(events, "Missing p32 in ammo tab".into());
                    }
                    if !self.session.smoke_ok(self.menu_frame == 8) {
                        return self.fail(
                            events,
                            format!("Ammo transfer check failed: {:?}", self.session.panel()),
                        );
                    }
                    match self.menu_frame {
                        7 => self.interact(events, KeyCode::KeyU),
                        8 => self.interact(events, KeyCode::KeyL),
                        _ => self.menu_action(events, "but0"),
                    }
                }
                _ => return self.fail(events, "PipBuck failed to close".into()),
            }
            return;
        }
        let elapsed = now - self.stats;
        if self.smoke && self.session.world.ticks >= smoke_end && self.frames >= 2 {
            use remains_sim::{Support, Water};
            let point = self.session.world.sample(1.);
            use remains_import::player::Clip;
            let expected = [
                Clip::Trot,
                Clip::Up,
                Clip::Swim,
                Clip::Ladder,
                Clip::Crawl,
                Clip::Trot,
                Clip::Stay,
                Clip::Jump,
                Clip::Stay,
                Clip::Stay,
            ][self.scenario];
            let ok = self.pose.clip == expected
                && match self.scenario {
                    0 => {
                        self.session.room == (0, 0)
                            && self.session.world.support() == Support::Solid
                            && point.x > 1700.
                    }
                    1 => {
                        self.session.world.support() == Support::Slope
                            && (point.x + point.y - 1520.).abs() < 1e-6
                    }
                    2 => self.session.world.water() == Water::Swimming,
                    3 => self.session.world.support() == Support::Ladder && point.x == 1415.,
                    4 => self.session.world.height() == 35. && point.y == 720. && point.x > 660.,
                    5 => {
                        self.session.world.water() == Water::Dry
                            && self.session.world.support() == Support::Solid
                            && point.x > 720.
                            && point.y == 400.
                    }
                    6 => {
                        self.session.world.support() == Support::Shelf
                            && point.x > 540.
                            && (point.y - lift(self.session.world.ticks).top).abs() < 1e-6
                    }
                    7 => self.session.world.flying() && point.y < 585.,
                    9 => {
                        self.menu_frame == 9
                            && !self.session.inventory.open
                            && self
                                .session
                                .panel()
                                .iter()
                                .any(|line| line.contains("4/5 (5)"))
                            && self.session.combat.enemies.iter().any(|e| e.hp < e.max_hp)
                            && self.session.combat.player_hp < self.session.world.stats().hp
                    }
                    8 => {
                        self.session.world.support() == Support::Shelf
                            && point.y > 410.
                            && point.y < 435.
                    }
                    _ => false,
                };
            let report = format!(
                "{} / {}: {:?} {:?}, {:?}, {point:?}, {} ticks, {} frames, {}",
                SCENARIOS[self.scenario].label,
                self.session.land[&self.session.room].name,
                self.session.world.support(),
                self.session.world.water(),
                self.pose,
                self.session.world.ticks,
                self.frames,
                gpu.adapter
            );
            if !ok {
                if self.scenario == 9 {
                    eprintln!(
                        "Armory: menu={}, open={}, panel={:?}, player HP={}/{}, enemies={:?}",
                        self.menu_frame,
                        self.session.inventory.open,
                        self.session.panel(),
                        self.session.combat.player_hp,
                        self.session.world.stats().hp,
                        self.session
                            .combat
                            .enemies
                            .iter()
                            .map(|e| (e.x, e.y, e.hp, e.max_hp))
                            .collect::<Vec<_>>()
                    );
                }
                self.fail(events, report);
                return;
            }
            eprintln!("OK {report}");
            if self.scenario + 1 < RANGE {
                self.select(events, self.scenario + 1);
            } else {
                events.exit();
            }
            return;
        }
        if !self.smoke && (elapsed >= Duration::from_secs(1) || !running) {
            let fps = self.frames as f64 / elapsed.as_secs_f64().max(0.001);
            let mode = if self.session.world.feel() == Feel::RESPONSIVE {
                "RESP"
            } else {
                "CLASSIC"
            };
            if self.browser.is_some() {
                return;
            }
            let rtx = if gpu.rtx { "   /   RTX" } else { "" };
            if self.debug_keys {
                window.set_title(&format!(
                "Remains Rust  [DEBUG]   /   {}   /   {:?} · {:?}   /   {mode}{rtx}   /   {fps:.0} FPS   /   tick {}   /   {}",
                self.session.land[&self.session.room].name,
                self.session.world.support(),
                self.session.world.water(),
                self.session.world.ticks,
                gpu.adapter
            ));
            } else {
                window.set_title("Remains Rust");
            }
            self.frames = 0;
            self.stats = now;
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.display.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Remains Rust")
            .with_inner_size(PhysicalSize::new(1280, 800))
            .with_min_inner_size(PhysicalSize::new(640, 400))
            .with_active(!self.smoke);
        let window = match events.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => return self.fail(events, e.to_string()),
        };
        match pollster::block_on(Graphics::new(
            window.clone(),
            &self.session.land[&self.session.room].grid,
            SCENARIOS[self.scenario].label,
            &self.loot.image,
        )) {
            Ok(mut gpu) => {
                self.weapon_image = None;
                if let Some(img) = &self.raider {
                    gpu.set_raider_sprite(img);
                }
                let size = window.inner_size();
                if let Err(e) = self.session.resize(size.width, size.height) {
                    return self.fail(events, format!("Camera: {e:?}"));
                }
                if self.campaign && self.session.route.checkpoint.is_none() {
                    self.session.route.checkpoint =
                        Some((self.session.room, self.session.world.sample(1.)));
                }
                self.display = Some((window, gpu));
                if std::mem::take(&mut self.range_test) {
                    self.enter_game();
                    self.select(events, RANGE);
                    fire_log::event(&self.session, "RANGE_READY");
                    return;
                }
                self.show_room();
                self.reset_time();
            }
            Err(e) => self.fail(events, e),
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match &event {
            WindowEvent::MouseInput {
                button: winit::event::MouseButton::Left,
                state,
                ..
            } => {
                let mode = if self.front.active {
                    "menu"
                } else if self.browser.is_some() {
                    "browser"
                } else if self.session.inventory.open {
                    "inventory"
                } else if self.session.route.story.line.is_some() {
                    "dialogue"
                } else if !self.running() {
                    "inactive"
                } else if self.session.combat.powers.targeting {
                    "SATS"
                } else if self.session.combat.powers.held.is_some() {
                    "throw"
                } else {
                    "game"
                };
                fire_log::event(&self.session, format_args!("LMB_{state:?} mode={mode}"));
            }
            WindowEvent::KeyboardInput { event, .. } if !event.repeat && self.running() => {
                if let PhysicalKey::Code(key) = event.physical_key
                    && matches!(
                        self.controls.action(key, self.debug_keys),
                        Action::Jump | Action::JumpFree
                    )
                {
                    fire_log::event(&self.session, format_args!("jump_{:?}", event.state));
                }
            }
            WindowEvent::Focused(f) => fire_log::event(&self.session, format_args!("focus={f}")),
            WindowEvent::CursorLeft { .. } => fire_log::event(&self.session, "cursor_left"),
            _ => {}
        }
        if self.front_input(events, &event) {
            return;
        }
        if let WindowEvent::KeyboardInput {
            event:
                KeyEvent {
                    physical_key: PhysicalKey::Code(key),
                    state,
                    ..
                },
            ..
        } = &event
            && !state.is_pressed()
            && self.controls.action(*key, false) == Action::Interact
        {
            self.session.cancel_hold();
            self.controls.key(*key, false);
        }
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Focused(focus) => {
                self.focused = focus;
                if !focus {
                    self.session.cancel_hold();
                    self.reset_time();
                } else {
                    self.last = Instant::now();
                    self.stats = self.last;
                    self.frames = 0;
                }
                if let Some((w, _)) = &self.display {
                    w.request_redraw();
                }
            }
            WindowEvent::Resized(size) => {
                if let Err(e) = self.session.resize(size.width, size.height) {
                    return self.fail(events, format!("Camera: {e:?}"));
                }
                let minimized = size.width == 0 || size.height == 0;
                if minimized != self.minimized {
                    self.minimized = minimized;
                    self.reset_time();
                }
                if let Some((w, gpu)) = &mut self.display {
                    gpu.resize(size.width, size.height);
                    if !minimized {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(key),
                        state: winit::event::ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if self.browser.is_some()
                || (self.debug_keys
                    && key == KeyCode::F4
                    && !self.smoke
                    && !self.session.inventory.open
                    && self.session.route.story.line.is_none()) =>
            {
                if let Err(e) = self.browse(key)
                    && let Some((w, _)) = &self.display
                {
                    w.set_title(&format!("Rooms: {e}"));
                }
            }
            WindowEvent::KeyboardInput { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::DroppedFile(_)
                if self.browser.is_some() => {}
            WindowEvent::DroppedFile(path)
                if self.campaign
                    && !self.session.inventory.open
                    && path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("sav")) =>
            {
                self.load_file(&path)
            }
            WindowEvent::KeyboardInput { event, .. }
                if self.campaign
                    && !self.debug_keys
                    && !self.session.inventory.open
                    && event.state.is_pressed()
                    && !event.repeat
                    && matches!(
                        event.physical_key,
                        PhysicalKey::Code(KeyCode::F5 | KeyCode::F8 | KeyCode::F9)
                    ) =>
            {
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::F5) if self.running() => self.save_file("quick.sav"),
                    _ if self.session.options.hardcore => {}
                    PhysicalKey::Code(KeyCode::F8) => {
                        self.load_file(&self.root.join("RustSaves/auto.sav"))
                    }
                    PhysicalKey::Code(KeyCode::F9) => {
                        self.load_file(&self.root.join("RustSaves/quick.sav"))
                    }
                    _ => {}
                }
            }
            WindowEvent::KeyboardInput { event, .. } if self.session.route.story.line.is_some() => {
                if self.session.choosing() {
                    if event.state.is_pressed() && !event.repeat {
                        let n = match event.physical_key {
                            PhysicalKey::Code(KeyCode::Escape) => 0,
                            PhysicalKey::Code(KeyCode::Digit1) => 1,
                            PhysicalKey::Code(KeyCode::Digit2) => 2,
                            PhysicalKey::Code(KeyCode::Digit3) => 3,
                            PhysicalKey::Code(KeyCode::Digit4) => 4,
                            _ => return,
                        };
                        self.reset_time();
                        if let Err(e) = self.session.choose(n) {
                            return self.fail(events, format!("Choice {e:?}"));
                        }
                        self.redraw_menu();
                    }
                    return;
                }
                if event.state.is_pressed()
                    && !event.repeat
                    && let PhysicalKey::Code(key) = event.physical_key
                    && (matches!(key, KeyCode::Space | KeyCode::Enter)
                        || matches!(
                            self.controls.action(key, false),
                            Action::Interact | Action::Kick | Action::Panel(3, 0)
                        ))
                {
                    self.next_line(events)
                }
            }
            WindowEvent::MouseInput { button, state, .. }
                if self.session.route.story.line.is_some() =>
            {
                if state.is_pressed() && controls::mouse(button) == Action::Attack {
                    self.next_line(events)
                }
            }
            WindowEvent::CursorLeft { .. } if !self.session.inventory.open => {
                self.cursor = [-1.; 2];
                self.trigger.cancel(&self.session, "cursor_left");
            }
            WindowEvent::MouseInput { state, button, .. }
                if controls::mouse(button) == Action::Attack
                    && !self.smoke
                    && !self.session.inventory.open =>
            {
                if state.is_pressed() && self.running() {
                    self.update_aim(1.);
                    if self.session.combat.powers.targeting {
                        if let Err(e) = self.session.mark_target() {
                            return self.fail(events, format!("SATS {e:?}"));
                        }
                        return;
                    }
                    if self.session.combat.powers.held.is_some() {
                        self.session.throw_held();
                        return;
                    }
                    if self
                        .session
                        .equipped_weapon_id()
                        .is_none_or(|_| self.session.combat.holstered)
                        && let Some(at) = self.session.combat.aim_world
                    {
                        match self.session.click_world(at) {
                            Ok(true) => {
                                fire_log::event(&self.session, "world_interaction");
                                self.trigger.cancel(&self.session, "interaction");
                                if self.session.inventory.trading {
                                    self.pip.navigate(6);
                                    self.reset_time();
                                }
                                if self.session.route.story.line.is_some() {
                                    self.reset_time();
                                }
                                self.redraw_menu();
                                return;
                            }
                            Ok(false) => {}
                            Err(e) => return self.fail(events, format!("Interaction {e:?}")),
                        }
                    }
                }
                if state.is_pressed() && self.running() {
                    fire_log::event(&self.session, self.trigger.press_status(&self.session));
                    self.trigger.press(self.session.equipped_weapon_id());
                } else {
                    self.trigger.release();
                }
            }
            WindowEvent::MouseInput {
                state: winit::event::ElementState::Pressed,
                button,
                ..
            } if controls::mouse(button) == Action::Grab && self.running() && !self.smoke => {
                if self.session.combat.powers.targeting {
                    self.session.combat.powers.cancel_target();
                    self.reset_time();
                    return;
                }
                self.update_aim(1.);
                self.session.toggle_grab();
            }
            WindowEvent::CursorLeft { .. } if self.session.inventory.open && !self.smoke => {
                self.pip.nav.hover.clear();
                self.redraw_menu();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let cursor = [position.x as f32, position.y as f32];
                if cursor != self.cursor {
                    self.cursor = cursor;
                    if self.running() && !self.session.world.in_cover() {
                        self.update_aim(1.);
                    }
                }
                if self.session.inventory.open && !self.smoke {
                    if let Some(id) = self.slider_drag.clone()
                        && let Some(size) = self.window_size()
                        && let Some(value) = self.pip.slider_value(&id, self.cursor, size)
                    {
                        if let Err(e) = self.session.apply_volume(&id, f64::from(value)) {
                            self.fail(events, format!("Settings {e:?}"));
                            return;
                        }
                        self.redraw_menu();
                    } else if let Some(hit) = self.menu_target()
                        && hit != self.pip.nav.hover
                    {
                        if let Some(files) = &mut self.pip.files {
                            files.preview(&self.root, &hit);
                        }
                        self.pip.nav.hover = hit;
                        self.redraw_menu();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. }
                if self.session.inventory.open && !self.smoke && self.slider_drag.is_none() =>
            {
                let y = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => y,
                    winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                let step = if y > 0. {
                    -1
                } else if y < 0. {
                    1
                } else {
                    0
                };
                if step != 0 && self.pip.nav.page == 2 {
                    self.interact(
                        events,
                        if step < 0 {
                            KeyCode::PageUp
                        } else {
                            KeyCode::PageDown
                        },
                    );
                } else if step != 0 && matches!(self.pip.nav.page, 1 | 3 | 6) {
                    self.pip.nav.scroll(step as isize);
                    self.redraw_menu();
                } else if step != 0 && self.pip.nav.page == 5 {
                    if let Err(e) = self.pip.scroll_page(&self.session, step) {
                        self.fail(events, format!("Settings scroll {e:?}"));
                    }
                    self.redraw_menu();
                }
            }
            WindowEvent::MouseInput {
                state: winit::event::ElementState::Released,
                button: winit::event::MouseButton::Left,
                ..
            } if self.slider_drag.is_some() => {
                self.slider_drag = None;
            }
            WindowEvent::MouseInput {
                state: winit::event::ElementState::Pressed,
                button,
                ..
            } if self.session.inventory.open && !self.smoke => {
                match self.session.capture_mouse(button) {
                    Ok(true) => {
                        self.redraw_menu();
                        return;
                    }
                    Ok(false) => (),
                    Err(e) => {
                        self.fail(events, format!("Key bindings {e:?}"));
                        return;
                    }
                }
                if let Some(size) = self.window_size()
                    && let Some((id, value)) = self.pip.slider_at(self.cursor, size)
                {
                    if let Err(e) = self.session.apply_volume(&id, f64::from(value)) {
                        self.fail(events, format!("Settings {e:?}"));
                        return;
                    }
                    self.slider_drag = Some(id);
                    self.redraw_menu();
                    return;
                }
                if let Some(action) = self.menu_target() {
                    self.menu_action(events, &action);
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(key),
                        state,
                        repeat: false,
                        ..
                    },
                is_synthetic: false,
                ..
            } if self.session.inventory.open && !self.smoke => {
                if state.is_pressed() {
                    match self.session.capture_key(key) {
                        Ok(true) => {
                            self.redraw_menu();
                            return;
                        }
                        Ok(false) => (),
                        Err(e) => {
                            self.fail(events, format!("Key bindings {e:?}"));
                            return;
                        }
                    }
                    if self.campaign
                        && matches!(self.pip.nav.page, 1..=3)
                        && let Action::Panel(page, sheet) = self.controls.action(key, false)
                    {
                        self.panel_shortcut(events, page, sheet);
                        return;
                    }
                    match key {
                        KeyCode::ArrowLeft
                        | KeyCode::ArrowRight
                        | KeyCode::ArrowUp
                        | KeyCode::ArrowDown
                        | KeyCode::Home
                            if self.pip.nav.page == 3 && self.pip.nav.sheet == 2 =>
                        {
                            let pan = &mut self.pip.nav.pan;
                            match key {
                                KeyCode::ArrowLeft => pan[0] -= 12,
                                KeyCode::ArrowRight => pan[0] += 12,
                                KeyCode::ArrowUp => pan[1] -= 8,
                                KeyCode::ArrowDown => pan[1] += 8,
                                _ => *pan = [0, 0],
                            }
                            self.redraw_menu();
                        }
                        KeyCode::Escape | KeyCode::Tab => self.menu_action(events, "but0"),
                        k if self.pip.nav.page == 2
                            && self.pip.nav.hover.starts_with("equip/")
                            && (controls::slot(k).is_some() || k == KeyCode::Delete) =>
                        {
                            if let Err(e) = self.session.inventory_key(&self.pip.nav.hover[6..], k)
                            {
                                self.fail(events, format!("Inventory {e:?}"));
                            }
                            if k == KeyCode::Delete {
                                self.pip.nav.hover.clear();
                            }
                            self.redraw_menu();
                        }
                        KeyCode::PageUp | KeyCode::PageDown
                            if matches!(self.pip.nav.page, 1 | 3 | 6) =>
                        {
                            self.pip
                                .nav
                                .scroll(if key == KeyCode::PageUp { -1 } else { 1 });
                            self.redraw_menu();
                        }
                        KeyCode::PageUp | KeyCode::PageDown if self.pip.nav.page == 5 => {
                            let step = if key == KeyCode::PageUp { -1 } else { 1 };
                            if let Err(e) = self.pip.scroll_page(&self.session, step) {
                                self.fail(events, format!("Settings scroll {e:?}"));
                            }
                            self.redraw_menu();
                        }
                        KeyCode::Digit1 => self.menu_action(events, "but1"),
                        KeyCode::Digit2 => self.menu_action(events, "but2"),
                        KeyCode::Digit3 => self.menu_action(events, "but3"),
                        KeyCode::Digit5 => self.menu_action(events, "but5"),
                        KeyCode::Digit8 => self.menu_action(events, "appearance"),
                        KeyCode::PageUp
                        | KeyCode::PageDown
                        | KeyCode::KeyQ
                        | KeyCode::KeyR
                        | KeyCode::KeyL
                        | KeyCode::KeyU
                        | KeyCode::KeyF
                            if self.pip.nav.page == 2 =>
                        {
                            self.interact(events, key)
                        }
                        _ => (),
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(key),
                        state,
                        repeat: false,
                        ..
                    },
                is_synthetic: false,
                ..
            } => match self.controls.action(key, self.debug_keys) {
                Action::Exit if state.is_pressed() && self.campaign => self.pause_menu(),
                Action::Exit if state.is_pressed() => events.exit(),
                Action::Sats if self.running() && state.is_pressed() && !self.smoke => {
                    if self.session.combat.holstered {
                        return;
                    }
                    self.reset_time();
                    if let Err(e) = self.session.start_sats() {
                        self.fail(events, format!("SATS {e:?}"));
                    }
                }
                _ if self.session.combat.powers.targeting => (),
                Action::Panel(page, sheet)
                    if self.running()
                        && state.is_pressed()
                        && !self.smoke
                        && self.session.combat.powers.queue.is_empty() =>
                {
                    if (page, sheet) == (3, 2) && self.session.room.0 >= remains_import::PLANT_X {
                        self.session.route.map_open ^= true;
                        self.pip.dirty = true;
                    } else if self.campaign {
                        self.panel_shortcut(events, page, sheet);
                    }
                }
                Action::ToggleWeapon
                    if self.running()
                        && state.is_pressed()
                        && !self.smoke
                        && self.session.combat.powers.queue.is_empty()
                        && self.session.equipped_weapon_id().is_some() =>
                {
                    self.session.combat.holstered = !self.session.combat.holstered;
                    self.session.combat.reload_pose = 0;
                    self.trigger.cancel(&self.session, "holster_toggle");
                    self.pip.dirty = true;
                }
                Action::Cycle
                | Action::Reload
                | Action::Unload
                | Action::Inventory
                | Action::Slot(_)
                | Action::Interact
                    if !self.session.combat.powers.queue.is_empty() => {}
                Action::Kick if self.running() && state.is_pressed() && !self.smoke => {
                    let back = self.controls.held(Action::Run);
                    if let Err(e) = self.session.kick(self.pose.left, back) {
                        self.fail(events, format!("Kick: {e:?}"))
                    }
                }
                Action::Grab if self.running() && state.is_pressed() && !self.smoke => {
                    self.update_aim(1.);
                    self.session.toggle_grab();
                }
                Action::Slot(index) if self.running() && state.is_pressed() && !self.smoke => {
                    if let Err(e) = self.session.activate_slot(index) {
                        self.fail(events, format!("Quick slot {e:?}"));
                    }
                }
                Action::NextWave
                    if self.scenario == 9
                        && self.running()
                        && state.is_pressed()
                        && !self.smoke
                        && self.session.room == self.origins[9]
                        && self.session.combat.enemies.iter().all(|e| e.loot_dropped) =>
                {
                    self.session.combat.powers.wave += 1;
                    self.session.combat.powers.queue.clear();
                    self.session.combat.enemies.clear();
                    let p = SCENARIOS[9].start;
                    if let Err(e) = self.session.spawn_patrol(self.session.room, p.x, p.y) {
                        self.fail(events, format!("Patrol {e:?}"));
                    }
                }

                Action::Restart if self.campaign && state.is_pressed() => {
                    if let Err(e) = self.session.return_to_checkpoint() {
                        return self.fail(events, format!("Checkpoint {e:?}"));
                    }
                    self.pose = Default::default();
                    self.clock = Clock::default();
                    self.reset_time();
                    self.show_room();
                }
                Action::Restart
                    if state.is_pressed() && !self.smoke && self.session.combat.defeated() =>
                {
                    self.select(events, self.scenario)
                }
                action
                    if action.inventory_key().is_some()
                        && state.is_pressed()
                        && self.running()
                        && !self.smoke =>
                {
                    if action == Action::Interact {
                        self.controls.key(key, true);
                    }
                    self.interact(events, action.inventory_key().unwrap())
                }
                Action::Alicorn if state.is_pressed() && !self.smoke => {
                    self.select(events, 7);
                    if let Err(e) = self.session.spawn_alicorn() {
                        self.fail(events, format!("Alicorn {e:?}"));
                    }
                }
                Action::Range
                    if state.is_pressed()
                        && !self.smoke
                        && self.running()
                        && self
                            .session
                            .land
                            .contains_key(&remains_import::SHOOTING_RANGE) =>
                {
                    self.select(events, RANGE)
                }
                Action::Scene(index) if state.is_pressed() && !self.smoke => {
                    self.select(events, index)
                }
                Action::ToggleDebug if state.is_pressed() && !self.smoke => {
                    self.debug_keys = !self.debug_keys;
                    self.pip.debug_keys = self.debug_keys;
                    self.pip.dirty = true;
                    if let Some((w, gpu)) = &mut self.display {
                        if !self.debug_keys {
                            gpu.textured = true;
                        }
                        w.set_title(if self.debug_keys {
                            "Remains Rust  [DEBUG]  F2 / G - Armory   PgDn - Range"
                        } else {
                            "Remains Rust"
                        });
                        w.request_redraw();
                    }
                }
                Action::Zoom if state.is_pressed() && !self.smoke => {
                    let shift = self.controls.held(Action::Run);
                    let result = if shift {
                        self.session.toggle_zoom_option()
                    } else {
                        self.session.cycle_zoom()
                    };
                    if let Err(e) = result {
                        return self.fail(events, format!("Camera: {e:?}"));
                    }
                    if let Some((window, _)) = &self.display {
                        window.request_redraw();
                    }
                }
                Action::Map if state.is_pressed() && !self.smoke => {
                    if let Some((window, gpu)) = &mut self.display {
                        gpu.textured = !gpu.textured;
                        window.request_redraw();
                    }
                }
                Action::Lighting if state.is_pressed() && !self.smoke => {
                    if let Some((window, gpu)) = &mut self.display {
                        gpu.rtx = !gpu.rtx;
                        window.request_redraw();
                    }
                }
                Action::Feel if state.is_pressed() && !self.smoke => {
                    let next = if self.session.world.feel() == Feel::RESPONSIVE {
                        Feel::CLASSIC
                    } else {
                        Feel::RESPONSIVE
                    };
                    self.session.world.set_feel(next);
                    if let Some((window, _)) = &self.display {
                        window.request_redraw();
                    }
                }
                Action::Pause if state.is_pressed() => {
                    self.paused = !self.paused;
                    self.reset_time();
                    if let Some((w, _)) = &self.display {
                        w.request_redraw();
                    }
                }
                Action::Unbound => (),
                _ if self.running() && !self.smoke => self.controls.key(key, state.is_pressed()),
                _ => (),
            },
            WindowEvent::RedrawRequested if !self.minimized => self.render(events),
            _ => (),
        }
    }

    fn about_to_wait(&mut self, _events: &ActiveEventLoop) {
        if self.running()
            && let Some((w, _)) = &self.display
        {
            w.request_redraw();
        }
    }
}

fn start_point(land: &remains_import::Land) -> Result<Point, String> {
    let r = land.get(&(0, 0)).ok_or("Missing starting room")?;
    let d = r
        .grid
        .1
        .devices
        .iter()
        .find(|d| d.id == "player")
        .ok_or("Missing player spawn")?;
    Ok(Point {
        x: d.x as f64 * 40. + 20.,
        y: (d.y + 1) as f64 * 40. - 1.,
    })
}
fn run(smoke: bool) -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let mut root = env::current_exe().map_err(|e| e.to_string())?;
    root.pop();
    let mut hard_inventory = false;
    let mut range_test = false;
    while let Some(arg) = args.next() {
        if arg == "--game-dir" {
            root = PathBuf::from(args.next().ok_or("Укажите каталог после --game-dir")?);
        } else if arg == "--fire-log" {
            let path = args.next().ok_or("Missing --fire-log path")?;
            fire_log::start(std::path::Path::new(&path))?;
        } else if arg == "--range-test" && !smoke {
            range_test = true;
        } else if arg == "--hard-inventory" {
            hard_inventory = true;
        } else if arg != "--smoke-test" {
            return Err(format!("Неизвестный аргумент {arg:?}"));
        }
    }
    let (land, mut materials) = remains_import::load_route(&root).map_err(|e| {
        format!(
            "{}\n{e}\nПоместите RemainsRust.exe рядом с Remains.exe и проверьте файлы игры.",
            root.display()
        )
    })?;
    for room in land.values() {
        if room.grid.1.boxes.len() + room.grid.1.devices.iter().filter(|d| d.gate).count()
            > remains_import::MAX_OBJECTS
        {
            return Err(format!(
                "{} exceeds the atlas capacity of {} objects",
                room.name,
                remains_import::MAX_OBJECTS
            ));
        }
    }
    let mut origins = [(0, 0); SCENARIOS.len()];
    for (index, case) in SCENARIOS.iter().enumerate() {
        if index == RANGE {
            origins[index] = remains_import::SHOOTING_RANGE;
            continue;
        }
        origins[index] = land
            .iter()
            .find_map(|(&key, room)| (room.name == case.name).then_some(key))
            .ok_or_else(|| format!("Rooms/rooms_begin.xml — нет {}", case.name))?;
    }
    let bank = std::fs::read(root.join("texture.swf")).map_err(|e| format!("texture.swf — {e}"))?;
    let mut textures = remains_import::Textures::read(&bank, &materials)
        .map_err(|e| format!("texture.swf — {e}"))?;
    drop(bank);
    textures
        .load_scenery(&root, &land)
        .map_err(|e| format!("Room graphics — {e}"))?;
    let player = remains_import::player::Player::load(&root)
        .map_err(|e| format!("pfe.swf visualPlayer — {e}"))?;
    let events = EventLoop::new().map_err(|e| e.to_string())?;
    events.set_control_flow(ControlFlow::Wait);
    let (spawn_room, start) = if smoke {
        (origins[0], SCENARIOS[0].start)
    } else {
        ((0, 0), start_point(&land)?)
    };
    let mut world = World::with_stats(start, materials.player_stats);
    if !smoke {
        world.set_feel(Feel::RESPONSIVE);
    }
    let weapons = remains_import::player::sprites::WeaponBank::open(&root)
        .map_err(|e| format!("Weapon art: {e}"))?;
    if land
        .values()
        .any(|r| r.grid.1.enemies.len() > hud::MAX_ENEMIES)
    {
        return Err("Room exceeds enemy rendering capacity".into());
    }
    let raider = Some(graphics::enemy_atlas(&root, &mut materials, &weapons));
    let loot = weapons
        .loot_atlas(&materials)
        .map_err(|e| format!("Loot art: {e}"))?;
    let mut app = App {
        front: front::Front::new(&root),
        browser: None,
        loot,
        root,
        weapons: Some(weapons),
        weapon_image: None,
        raider,
        trigger: Default::default(),
        pip: pipbuck::PipBuck::new()?,
        cursor: [-1.; 2],
        session: session::GameSession::new(world, spawn_room, land, materials)
            .map_err(|e| format!("Session: {e:?}"))?,
        lights: std::collections::HashMap::new(),
        textures,
        player,
        pose: Default::default(),
        motion: Default::default(),

        origins,
        scenario: 0,
        debug_keys: range_test,
        range_test,
        campaign: !smoke,
        display: None,
        clock: Clock::default(),
        controls: Controls::default(),
        last: Instant::now(),
        stats: Instant::now(),
        frames: 0,
        paused: false,
        focused: true,
        minimized: false,
        smoke,
        menu_frame: 0,
        slider_drag: None,
        error: None,
    };
    app.front.initialize(&app.root, &mut app.session, smoke);
    app.controls.set_layout(app.session.keymap().clone());
    app.front.initial_limited = hard_inventory;
    app.front.draft.limited = hard_inventory;
    app.session
        .set_hard_inventory(hard_inventory)
        .map_err(|e| format!("Inventory mode: {e:?}"))?;
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    if let Some(e) = app.error {
        return Err(e);
    }
    if smoke
        && (app.scenario + 1 != RANGE || app.session.world.ticks < u64::from(HZ) || app.frames < 2)
    {
        return Err("Проверка прервана".into());
    }
    Ok(())
}

fn main() {
    let smoke = env::args_os().any(|a| a == "--smoke-test");
    if let Err(e) = run(smoke) {
        eprintln!("{e}");
        if !smoke {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
            let msg: Vec<u16> = e.encode_utf16().chain([0]).collect();
            // Both UTF-16 strings are NUL-terminated and live until the dialog returns.
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    msg.as_ptr(),
                    windows_sys::w!("Remains Rust"),
                    MB_ICONERROR,
                );
            }
        }
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dash_on_second_tap_within_five_ticks() {
        for delay in [1, 4, 5, 8] {
            let mut c = Controls::default();
            c.key(KeyCode::ShiftLeft, true);
            c.key(KeyCode::KeyD, true);
            c.key(KeyCode::KeyD, false);
            for _ in 0..delay {
                assert!(!c.consume().dash);
            }
            c.key(KeyCode::KeyD, true);
            c.key(KeyCode::KeyD, false);
            assert_eq!(c.consume().dash, delay < 5);
            assert!(!c.consume().dash);
        }
    }
    #[test]
    fn brief_tap_reaches_one_tick_and_held_key_repeats() {
        let mut c = Controls::default();
        c.key(KeyCode::KeyA, true);
        c.key(KeyCode::KeyA, false);
        assert_eq!(c.consume().horizontal, -1);
        assert_eq!(c.consume().horizontal, 0);
        c.key(KeyCode::ArrowRight, true);
        c.key(KeyCode::Backspace, true);
        assert!(c.consume().reset);
        let next = c.consume();
        assert!(!next.reset);
        assert_eq!(next.horizontal, 1);
    }

    #[test]
    fn space_jumps_w_climbs_and_double_s_drops() {
        let mut c = Controls::default();
        c.key(KeyCode::Space, true);
        let inp = c.consume();
        assert!(inp.jump);
        assert!(!inp.up);
        c.key(KeyCode::Space, false);

        c.key(KeyCode::KeyW, true);
        let inp = c.consume();
        assert!(inp.up);
        assert!(!inp.jump);
        c.key(KeyCode::KeyW, false);

        for delay in [1, 4, 5, 8] {
            let mut c = Controls::default();
            c.key(KeyCode::KeyS, true);
            c.key(KeyCode::KeyS, false);
            for _ in 0..delay {
                assert!(!c.consume().double_down);
            }
            c.key(KeyCode::KeyS, true);
            c.key(KeyCode::KeyS, false);
            assert_eq!(c.consume().double_down, delay < 5);
            assert!(!c.consume().double_down);
        }
    }

    #[test]
    fn horizontal_overlap_uses_last_key_and_dash_survives_shift_release() {
        let mut c = Controls::default();
        c.key(KeyCode::KeyA, true);
        assert_eq!(c.consume().horizontal, -1);
        c.key(KeyCode::KeyD, true);
        assert_eq!(c.consume().horizontal, 1);
        c.key(KeyCode::KeyD, false);
        assert_eq!(c.consume().horizontal, -1);
        c.key(KeyCode::KeyA, false);

        c.key(KeyCode::ShiftLeft, true);
        c.key(KeyCode::KeyD, true);
        c.key(KeyCode::KeyD, false);
        c.consume();
        c.key(KeyCode::KeyD, true);
        c.key(KeyCode::KeyD, false);
        c.key(KeyCode::ShiftLeft, false);
        assert!(c.consume().dash);
    }

    #[test]
    #[ignore = "requires REMAINS_GAME pointing to the base installation"]
    fn installed_tutorial_route() {
        let root = PathBuf::from(env::var_os("REMAINS_GAME").unwrap());
        let grid = remains_import::load(&root).unwrap();
        let mut w = World::default();
        let right = Input {
            horizontal: 1,
            ..Default::default()
        };
        for _ in 0..40 {
            w.tick(&grid, right);
        }
        assert_eq!(w.sample(1.).x, 335.);
        for _ in 0..65 {
            w.tick(
                &grid,
                Input {
                    down: true,
                    ..right
                },
            );
        }
        assert_eq!(w.height(), 35.);
        for _ in 0..18 {
            w.tick(&grid, Input { up: true, ..right });
        }
        for _ in 0..8 {
            w.tick(&grid, Input::default());
        }
        let p = w.sample(1.);
        assert_eq!(w.height(), 70.);
        assert!((665.0..=735.).contains(&p.x), "{p:?}");
        assert_eq!(w.support(), remains_sim::Support::Shelf);
        w.tick(
            &grid,
            Input {
                down: true,
                jump: true,
                ..Default::default()
            },
        );
        for _ in 0..40 {
            w.tick(&grid, Input::default());
        }
        assert_eq!(w.sample(1.).y, 640.);
        assert_eq!(w.support(), remains_sim::Support::Solid);
    }

    #[test]
    #[ignore = "requires REMAINS_GAME pointing to the base installation"]
    fn installed_terrain_routes() {
        use remains_sim::{Support, Water};
        let root = PathBuf::from(env::var_os("REMAINS_GAME").unwrap());
        let rooms = remains_import::load_begin(
            &root,
            &SCENARIOS[..RANGE]
                .iter()
                .map(|s| s.name)
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let idle = Input::default();
        let up = Input { up: true, ..idle };
        let down = Input { down: true, ..idle };
        let step = |w: &mut World, index: usize, input: Input, ticks: usize| {
            for _ in 0..ticks {
                w.tick(&rooms[index], input);
            }
        };

        let mut ladder = World::at(SCENARIOS[3].start);
        step(&mut ladder, 3, idle, 10);
        step(&mut ladder, 3, up, 12);
        assert_eq!(ladder.support(), Support::Ladder);
        let p = ladder.sample(1.);
        assert_eq!(p, Point { x: 1415., y: 577. });
        step(&mut ladder, 3, idle, 10);
        assert_eq!(ladder.sample(1.), p);
        step(&mut ladder, 3, up, 23);
        assert_eq!(ladder.sample(1.).y, 480.);
        assert_eq!(ladder.support(), Support::Shelf);
        step(&mut ladder, 3, down, 26);
        assert_eq!(ladder.sample(1.).y, 640.);
        assert_eq!(ladder.support(), Support::Solid);

        let mut water = World::at(SCENARIOS[2].start);
        step(&mut water, 2, idle, 10);
        assert_eq!(water.water(), Water::Wading);
        step(&mut water, 2, idle, 22);
        assert_eq!(water.water(), Water::Swimming);
        let before = water.sample(1.).y;
        step(&mut water, 2, down, 8);
        assert!(water.sample(1.).y > before);
        step(&mut water, 2, up, 55);
        assert_ne!(water.water(), Water::Swimming, "{:?}", water.sample(1.));

        let mut shore = World::at(SCENARIOS[5].start);
        step(&mut shore, 5, idle, 10);
        step(
            &mut shore,
            5,
            Input {
                horizontal: 1,
                up: true,
                jump: true,
                ..idle
            },
            52,
        );
        assert_eq!(shore.water(), Water::Dry);
        assert_eq!(shore.support(), Support::Solid);
        assert!(shore.sample(1.).x > 720.);
        assert_eq!(shore.sample(1.).y, 400.);
        let mut slope = World::at(SCENARIOS[1].start);
        step(&mut slope, 1, idle, 8);
        let right = Input {
            up: true,
            horizontal: 1,
            ..idle
        };
        step(&mut slope, 1, right, 24);
        let p = slope.sample(1.);
        assert_eq!(slope.support(), Support::Slope, "{p:?}");
        assert!((p.x + p.y - 1520.).abs() < 1e-6);
        step(&mut slope, 1, right, 35);
        let p = slope.sample(1.);
        assert_eq!(p.y, 240., "{p:?}");
        assert_eq!(slope.support(), Support::Shelf);
        step(
            &mut slope,
            1,
            Input {
                horizontal: -1,
                ..idle
            },
            70,
        );
        assert_eq!(slope.sample(1.).y, 480., "{:?}", slope.sample(1.));
    }

    #[test]
    #[ignore = "requires REMAINS_GAME pointing to the base installation"]
    fn installed_floating_box() {
        let root = PathBuf::from(env::var_os("REMAINS_GAME").unwrap());
        let (mut land, materials) = remains_import::load_land(&root).unwrap();
        assert_eq!(
            land.values().map(|r| r.grid.1.boxes.len()).sum::<usize>(),
            117
        );
        let grid = &mut land.get_mut(&(4, 1)).unwrap().grid;
        let mut objects = remains_sim::objects::Objects::spawn(grid);
        let mut world = World::with_stats(SCENARIOS[8].start, materials.player_stats);
        for tick in 1..=120 {
            world.tick(grid, Input::default());
            world.step_objects(grid, &mut objects);
            assert_eq!(world.support() == remains_sim::Support::Shelf, tick >= 9);
            let expected = match tick {
                9 => 412.41840315121283,
                30 => 434.3456281849507,
                110 => 474.34697457978405,
                _ => continue,
            };
            assert!((world.sample(1.).y - expected).abs() < 1e-6);
        }
    }

    #[test]
    #[ignore = "requires REMAINS_GAME pointing to the base installation"]
    fn installed_room_exits() {
        let root = PathBuf::from(env::var_os("REMAINS_GAME").unwrap());
        let (land, _) = remains_import::load_land(&root).unwrap();
        let mut key = (1, 0);
        let mut w = World::default();
        let step = |world: &mut World, key: &mut remains_import::Coord, input: Input| {
            for _ in 0..90 {
                if world.tick_land(&land, key, input) {
                    assert_eq!(world.sample(0.), world.sample(1.));
                    return;
                }
            }
            panic!("No exit at {key:?} {:?}", world.sample(1.));
        };
        step(
            &mut w,
            &mut key,
            Input {
                horizontal: -1,
                ..Input::default()
            },
        );
        assert_eq!(key, (0, 0));
        assert_eq!(w.sample(1.).x, 1886.);
        step(
            &mut w,
            &mut key,
            Input {
                horizontal: 1,
                ..Input::default()
            },
        );
        assert_eq!(key, (1, 0));
        assert_eq!(w.sample(1.).x, 34.);
        key = (2, 1);
        w = World::at(Point { x: 950., y: 980. });
        step(&mut w, &mut key, Input::default());
        assert_eq!(key, (2, 2));
        assert_eq!(w.sample(1.).y, 80.);
        key = (4, 1);
        w = World::at(Point { x: 1615., y: 180. });
        step(
            &mut w,
            &mut key,
            Input {
                up: true,
                ..Input::default()
            },
        );
        assert_eq!(key, (4, 0));
        assert_eq!(w.sample(1.).y, 990.);
        assert_eq!(w.support(), remains_sim::Support::Ladder);
    }
}
