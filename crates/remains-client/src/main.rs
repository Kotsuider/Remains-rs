#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod amf;
mod animation;
mod armory;
mod browser;
mod camera;
mod combat;
mod commerce;
mod controls;
mod save;
use controls::{Action, Controls};
mod graphics;
mod health;
mod hud;
mod inventory;
mod pipbuck;
mod powers;
mod route;
mod session;
mod story;

use graphics::Graphics;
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

const SCENARIOS: [Scenario; 10] = [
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
    browser: Option<Box<browser::Browser>>,
    loot: remains_import::player::sprites::LootAtlas,
    root: PathBuf,
    weapons: Option<remains_import::player::sprites::WeaponBank>,
    weapon_image: Option<String>,
    raider: Option<remains_import::player::sprites::SpriteImage>,
    firing: bool,
    fire_tap: bool,
    session: session::GameSession,
    pip: pipbuck::PipBuck,
    cursor: [f32; 2],
    lights: std::collections::HashMap<remains_import::Coord, remains_sim::lighting::LightMap>,
    textures: remains_import::Textures,
    origins: [remains_import::Coord; SCENARIOS.len()],
    scenario: usize,
    debug_keys: bool,
    campaign: bool,
    display: Option<(Arc<Window>, Graphics)>,
    pose: animation::Pose,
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
    error: Option<String>,
}

impl App {
    fn show_room(&mut self) {
        let grid = &self.session.land[&self.session.room].grid;
        let eye = self.session.world.eye_pos();
        let black = self.browser.is_none() && grid.1.black;
        let light = self
            .lights
            .entry(self.session.room)
            .or_insert_with(|| remains_sim::lighting::LightMap::new(black));
        light.reveal_instant(grid, eye.x, eye.y);
        if let Some((window, gpu)) = &self.display {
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
                if index == 9 {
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
        if key == KeyCode::KeyE {
            self.update_aim(1.);
        }
        if let Err(e) = self.session.action(key) {
            self.fail(events, format!("Inventory {key:?}: {e:?}"));
            return;
        }
        if self.session.inventory.trading && key == KeyCode::KeyE {
            self.pip.navigate(6);
            self.reset_time();
        } else if key == KeyCode::Tab && self.pip.page == 6 {
            self.pip.navigate(1);
        }
        if (key == KeyCode::Tab || self.session.route.story.line.is_some()) && !self.smoke {
            self.reset_time();
            self.pip.hover.clear();
        }
        self.redraw_menu();
    }

    fn menu_action(&mut self, events: &ActiveEventLoop, action: &str) {
        match action {
            "appearance" => self.pip.navigate(8),
            "but1" => self.pip.navigate(1),
            "but3" => self.pip.navigate(3),
            name if self.pip.page == 3 && name.starts_with("quest/") => {
                self.pip.selected_quest = name[6..].parse().ok()
            }
            "but4" if self.session.inventory.trading => self.pip.navigate(6),
            "but2" if matches!(self.pip.page, 1 | 3 | 6) => {
                self.pip.navigate(2);
                if self.session.inventory.category == 0
                    && let Err(e) = self.session.select_category(1)
                {
                    self.fail(events, format!("Inventory {e:?}"));
                }
            }
            name if matches!(self.pip.page, 1 | 3 | 6) && name.starts_with("sheet/") => {
                if let Ok(i @ 0..=2) = name[6..].parse() {
                    self.pip.sheet = i;
                    self.pip.selected_quest = None;
                    self.pip.offset = 0;
                    self.session.inventory.feedback.clear();
                    self.pip.hover.clear();
                }
            }
            name if self.pip.page == 1 && name.starts_with("train/") => {
                if let Ok(i) = name[6..].parse()
                    && let Err(e) = self.session.train(i)
                {
                    self.fail(events, format!("Skill {e:?}"));
                }
            }
            name if self.pip.page == 1 && name.starts_with("perk/") => {
                if let Err(e) = self.session.learn_perk(&name[5..]) {
                    self.fail(events, format!("Perk {e:?}"));
                }
            }
            name if self.pip.page == 6 && name.starts_with("trade/") => {
                if let Err(e) = self.session.trade(self.pip.sheet, &name[6..]) {
                    self.fail(events, format!("Trade {e:?}"));
                }
            }
            name if self.pip.page == 2 && name.starts_with("category/") => {
                if let Ok(category) = name["category/".len()..].parse()
                    && let Err(e) = self.session.select_category(category)
                {
                    self.fail(events, format!("Inventory tab {e:?}"));
                }
                self.pip.hover.clear();
            }
            name if self.pip.page == 2 && name.starts_with("equip/") => {
                if let Err(e) = self.session.equip_visible(&name["equip/".len()..]) {
                    self.fail(events, format!("Equip {e:?}"));
                }
            }
            name if name.starts_with("but") || name.starts_with("tab") => {
                match self.pip.click_button(&self.session, name) {
                    Ok(true) => self.interact(events, KeyCode::Tab),
                    Ok(false)
                        if self.pip.page == 2
                            && name == "but2"
                            && self.session.inventory.category == 0 =>
                    {
                        if let Err(e) = self.session.select_category(1) {
                            self.fail(events, format!("Inventory tab {e:?}"));
                        }
                    }
                    Ok(false) => (),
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
        self.browser.is_none()
            && self.session.route.story.line.is_none()
            && !self.session.combat.defeated()
            && !self.session.inventory.open
            && (self.smoke || (!self.paused && self.focused && !self.minimized))
    }

    fn reset_time(&mut self) {
        self.firing = false;
        self.fire_tap = false;
        self.controls = Controls::default();
        self.last = Instant::now();
        self.stats = self.last;
        self.frames = 0;
    }

    fn fail(&mut self, events: &ActiveEventLoop, reason: String) {
        self.error = Some(reason);
        events.exit();
    }

    fn update_aim(&mut self, alpha: f64) {
        let [vx, vy, scale, _] = self.session.camera.view(alpha);
        let [x, y] = self.cursor;
        self.session.combat.aim_world = (scale > 0. && x >= 0. && y >= 0.).then(|| Point {
            x: f64::from(vx + x / scale),
            y: f64::from(vy + y / scale),
        });
    }

    fn render(&mut self, events: &ActiveEventLoop) {
        let now = Instant::now();
        let running = self.running();
        if running {
            for _ in 0..self.clock.advance(now - self.last) {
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
                            jump: self.scenario == 5,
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
                    if let Err(e) = self.session.execute_sats() {
                        return self.fail(events, format!("SATS {e:?}"));
                    }
                } else if self.controls.held(Action::Cast) {
                    self.session.cast();
                } else if probe || self.firing || self.fire_tap {
                    self.fire_tap = false;
                    match self.session.fire() {
                        Err(e) => return self.fail(events, format!("Fire: {e:?}")),
                        Ok(false) if probe => return self.fail(events, "G failed to fire".into()),
                        _ => (),
                    }
                }
                let changed = match self.session.tick(input) {
                    Ok(changed) => changed,
                    Err(e) => {
                        self.fail(events, format!("Session tick: {e:?}"));
                        return;
                    }
                };
                if std::mem::take(&mut self.session.route.refresh_plant) {
                    self.lights
                        .retain(|coord, _| coord.0 < remains_import::PLANT_X);
                    if let Err(e) = self.textures.load_scenery(&self.root, &self.session.land) {
                        self.session
                            .route
                            .notice(format!("Оформление завода — {e}"));
                    }
                }
                if self.campaign && self.session.route.autosave && self.running() {
                    self.session.route.autosave = false;
                    self.save_file("auto.sav");
                }
                if changed || std::mem::take(&mut self.session.combat.room_dirty) {
                    self.show_room();
                } else {
                    self.pose.tick(&self.session.world);
                    self.session.combat.facing_left = self.pose.left;
                    let eye = self.session.world.eye_pos();
                    let grid = &self.session.land[&self.session.room].grid;
                    let light = self
                        .lights
                        .entry(self.session.room)
                        .or_insert_with(|| remains_sim::lighting::LightMap::new(grid.1.black));
                    light.step_fade();
                    light.cast(grid, eye.x, eye.y);
                }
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
        if self.pip.dirty
            || (!self.session.inventory.open
                && self
                    .pip
                    .hud_changed(&self.session, &self.session.panel()[0]))
        {
            if let Err(e) = self.pip.refresh(&self.session) {
                return self.fail(events, format!("PipBuck {e:?}"));
            }
            gpu.update_pip(self.session.inventory.open, &self.pip.canvas);
        }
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
            gpu.update_panel(vec!["YOU DIED   R RESTART".into()]);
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
            time: t,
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
            ),
        );
        gpu.set_pose(
            &self.player,
            self.session.combat.hoof_pose.unwrap_or(self.pose),
        );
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
                    if self.pip.page != 2 {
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
                        .visible_ids
                        .iter()
                        .any(|id| id == "p32")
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
        if self.smoke
            && self.session.world.ticks
                >= if self.scenario == 5 {
                    62
                } else if self.scenario == 0 {
                    72
                } else {
                    u64::from(HZ)
                }
            && self.frames >= 2
        {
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
                self.fail(events, report);
                return;
            }
            eprintln!("OK {report}");
            if self.scenario + 1 < SCENARIOS.len() {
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
                self.show_room();
                self.reset_time();
            }
            Err(e) => self.fail(events, e),
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Focused(focus) => {
                self.focused = focus;
                if !focus {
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
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::KeyM),
                        state: winit::event::ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if self.running() && self.session.room.0 >= remains_import::PLANT_X => {
                self.session.route.map_open ^= true;
                self.pip.dirty = true;
            }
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
                    && matches!(
                        event.physical_key,
                        PhysicalKey::Code(
                            KeyCode::Space
                                | KeyCode::Enter
                                | KeyCode::KeyE
                                | KeyCode::KeyF
                                | KeyCode::KeyJ
                        )
                    )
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
            WindowEvent::KeyboardInput { event, .. }
                if self.campaign
                    && self.running()
                    && event.physical_key == PhysicalKey::Code(KeyCode::KeyJ)
                    && event.state.is_pressed()
                    && !event.repeat =>
            {
                self.reset_time();
                if let Err(e) = self.session.journal() {
                    return self.fail(events, format!("Journal {e:?}"));
                }
                self.redraw_menu();
            }
            WindowEvent::CursorLeft { .. } if !self.session.inventory.open => {
                self.cursor = [-1.; 2];
                self.firing = false;
                self.fire_tap = false;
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
                                self.fire_tap = false;
                                self.firing = false;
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
                self.firing = state.is_pressed() && self.running();
                self.fire_tap |= self.firing;
            }
            WindowEvent::MouseInput {
                state: winit::event::ElementState::Pressed,
                button,
                ..
            } if controls::mouse(button) == Action::Grab && self.running() && !self.smoke => {
                if self.session.combat.powers.targeting {
                    self.session.combat.powers.targeting = false;
                    self.session.combat.powers.queue.clear();
                    self.reset_time();
                    return;
                }
                self.update_aim(1.);
                self.session.toggle_grab();
            }
            WindowEvent::CursorLeft { .. } if self.session.inventory.open && !self.smoke => {
                self.pip.hover.clear();
                self.redraw_menu();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let cursor = [position.x as f32, position.y as f32];
                if cursor != self.cursor {
                    self.cursor = cursor;
                    if self.running() && !self.session.world.in_cover() {
                        self.update_aim(1.);
                        let player = self.session.world.sample(1.);
                        if let Some(aim) = self.session.combat.aim_world
                            && (aim.x - player.x).abs() > 3.
                        {
                            self.pose.left = aim.x < player.x;
                            self.session.combat.facing_left = self.pose.left;
                        }
                    }
                }
                if self.session.inventory.open
                    && !self.smoke
                    && let Some((w, _)) = &self.display
                {
                    let size = w.inner_size();
                    let hit = self
                        .pip
                        .hit(self.cursor, [size.width as f32, size.height as f32]);
                    if hit != self.pip.hover {
                        self.pip.hover = hit;
                        self.redraw_menu();
                    }
                }
            }
            WindowEvent::MouseInput {
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
                ..
            } if self.session.inventory.open && !self.smoke => {
                if let Some((w, _)) = &self.display {
                    let size = w.inner_size();
                    let action = self
                        .pip
                        .hit(self.cursor, [size.width as f32, size.height as f32]);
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
                    match key {
                        KeyCode::Escape | KeyCode::Tab => self.menu_action(events, "but0"),
                        k if self.pip.page == 2
                            && self.pip.hover.starts_with("equip/")
                            && (controls::slot(k).is_some() || k == KeyCode::Delete) =>
                        {
                            if let Err(e) = self.session.inventory_key(&self.pip.hover[6..], k) {
                                self.fail(events, format!("Inventory {e:?}"));
                            }
                            if k == KeyCode::Delete {
                                self.pip.hover.clear();
                            }
                            self.redraw_menu();
                        }
                        KeyCode::PageUp | KeyCode::PageDown if matches!(self.pip.page, 3 | 6) => {
                            if key == KeyCode::PageUp {
                                self.pip.offset = self.pip.offset.saturating_sub(1);
                            } else {
                                self.pip.offset += 1;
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
                            if self.pip.page == 2 =>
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
            } => match controls::binding(key, self.debug_keys) {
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
                Action::ToggleWeapon
                    if self.running()
                        && state.is_pressed()
                        && !self.smoke
                        && self.session.combat.powers.queue.is_empty()
                        && self.session.equipped_weapon_id().is_some() =>
                {
                    self.session.combat.holstered = !self.session.combat.holstered;
                    self.session.combat.reload_pose = 0;
                    self.firing = false;
                    self.fire_tap = false;
                    self.pip.dirty = true;
                }
                Action::Cycle
                | Action::Reload
                | Action::Unload
                | Action::Inventory
                | Action::Slot(_)
                | Action::Interact
                    if !self.session.combat.powers.queue.is_empty() =>
                {
                    ()
                }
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
                            "Remains Rust  [DEBUG]  F2 / G - Armory"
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

fn run(smoke: bool) -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let mut root = env::current_exe().map_err(|e| e.to_string())?;
    root.pop();
    let mut hard_inventory = false;
    while let Some(arg) = args.next() {
        if arg == "--game-dir" {
            root = PathBuf::from(args.next().ok_or("Укажите каталог после --game-dir")?);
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
        let r = land.get(&(0, 0)).ok_or("Missing starting room")?;
        let d = r
            .grid
            .1
            .devices
            .iter()
            .find(|d| d.id == "player")
            .ok_or("Missing player spawn")?;
        (
            (0, 0),
            Point {
                x: d.x as f64 * 40. + 20.,
                y: (d.y + 1) as f64 * 40. - 1.,
            },
        )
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
        browser: None,
        loot,
        root,
        weapons: Some(weapons),
        weapon_image: None,
        raider,
        firing: false,
        fire_tap: false,
        pip: pipbuck::PipBuck::new()?,
        cursor: [-1.; 2],
        session: session::GameSession::new(world, spawn_room, land, materials)
            .map_err(|e| format!("Session: {e:?}"))?,
        lights: std::collections::HashMap::new(),
        textures,
        player,
        pose: Default::default(),

        origins,
        scenario: 0,
        debug_keys: false,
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
        error: None,
    };
    if app.campaign {
        app.session
            .start_encounters()
            .map_err(|e| format!("Campaign: {e:?}"))?;
    }
    app.session
        .set_hard_inventory(hard_inventory)
        .map_err(|e| format!("Inventory mode: {e:?}"))?;
    events.run_app(&mut app).map_err(|e| e.to_string())?;
    if let Some(e) = app.error {
        return Err(e);
    }
    if smoke
        && (app.scenario + 1 != SCENARIOS.len()
            || app.session.world.ticks < u64::from(HZ)
            || app.frames < 2)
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
        let rooms = remains_import::load_begin(&root, &SCENARIOS.map(|s| s.name)).unwrap();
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
