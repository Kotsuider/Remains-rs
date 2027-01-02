//! Deterministic stepping, independent of windowing and wall-clock time.
mod cover;
pub mod impulse;
pub mod lighting;
mod motion;
pub mod objects;
mod pers;
pub mod pony;
pub use pers::Pers;
mod terrain;
mod travel;
use std::time::Duration;
use terrain::slope_near;
use travel::{Exit, Side};

pub const HZ: u32 = 30;
const SECOND: u128 = 1_000_000_000;
const MAX_STALL: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Clock {
    // Nanoseconds multiplied by HZ. No rounding of 1/30 to whole nanoseconds.
    phase: u128,
}

impl Clock {
    pub fn advance(&mut self, elapsed: Duration) -> u32 {
        self.phase += elapsed.min(MAX_STALL).as_nanos() * HZ as u128;
        let ticks = self.phase / SECOND;
        self.phase %= SECOND;
        ticks as u32
    }

    pub fn alpha(&self) -> f64 {
        self.phase as f64 / SECOND as f64
    }
}

#[derive(Clone, Copy, Default)]
pub struct Input {
    pub horizontal: i8,
    pub run: bool,
    pub dash: bool,
    pub up: bool,
    pub jump: bool,
    pub down: bool,
    pub double_down: bool,
    pub interact: bool,
    pub reset: bool,
}

/// Optional responsiveness aids layered on top of classic AIR movement rules.
/// `Feel::CLASSIC` (the default) matches the original timing 1:1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Feel {
    /// Ticks after leaving a ledge during which a jump press still fires.
    pub coyote_ticks: u8,
    /// Ticks before landing during which a jump press is buffered.
    pub jump_buffer_ticks: u8,
    /// Allow walking acceleration during the 4-tick sprint wind-up instead of waiting idle.
    pub instant_sprint_start: bool,
}

impl Feel {
    pub const CLASSIC: Self = Self {
        coyote_ticks: 0,
        jump_buffer_ticks: 0,
        instant_sprint_start: false,
    };
    pub const RESPONSIVE: Self = Self {
        coyote_ticks: 3,
        jump_buffer_ticks: 4,
        instant_sprint_start: true,
    };
}

use remains_data::{CELL, Grid, HEIGHT, WIDTH};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

// Effective UnitPlayer.jumpdy for the default AIR character, before Pers.jumpMult.
const JUMP_SPEED: f64 = 12.;
const START: Point = Point { x: 220., y: 300. };
pub use remains_data::{PlayerStats, Shelf};

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
pub enum Support {
    #[default]
    Air,
    Solid,
    Shelf,
    Slope,
    Ladder,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Water {
    #[default]
    Dry,
    Wading,
    Swimming,
}

pub struct World {
    start: Point,
    pub ticks: u64,
    feel: Feel,
    body: Body,
    prev: Point,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum AirJump {
    Waiting,
    Ready,
    Rising(u8),
    Spent,
}

struct Body {
    trap_hit: f64,
    trap_immunity: u8,
    cover: Option<cover::Cover>,
    up_ticks: u8,
    wall: impulse::WallImpact,
    lift: Option<(Point, bool)>,
    stun: u8,
    gravity: f64,
    fall_limit: f64,
    sky: bool,
    electric: bool,
    can_air_jump: bool,
    tele: u8,
    hover_rank: u8,
    hovering: bool,
    jump_active: bool,
    glow_timer: i8,
    glow_level: u8,
    quake: Option<(Point, u8)>,
    hover_cost: f64,
    air_jump: AirJump,
    pers: Pers,
    impact: Option<(usize, f64)>,
    platform: Option<(usize, remains_data::Shelf)>,
    carry: Point,
    breath: f64,
    drowning: bool,
    stamina: f64,
    exhausted: bool,
    dash_left: u8,
    flying: bool,
    fly_time: f64,
    jump_held: bool,
    coyote_left: u8,
    jump_buffer_left: u8,
    facing: i8,
    stats: PlayerStats,
    pos: Point,
    speed: Point,
    height: f64,
    support: Support,
    water: Water,
    walk: i8,
    ladder_side: i8,
    climbing_input: bool,
    running: bool,
    roll_start: bool,
    walk_ticks: u8,
    down_ticks: u8,
    up: bool,
    speed_limit: f64,
    jump_left: u8,
    swim_jump_held: bool,
    refresh_swim_jump: bool,
    pass_shelf: bool,
    drop_top: Option<f64>,
    exit: Option<Exit>,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            pos: START,
            pers: Pers::default(),
            trap_hit: 0.,
            trap_immunity: 0,
            cover: None,
            up_ticks: 0,
            wall: Default::default(),
            lift: None,
            stun: 0,
            gravity: 1.,
            fall_limit: 20.,
            sky: false,
            electric: false,
            can_air_jump: false,
            tele: 0,
            hover_rank: 0,
            hovering: false,
            jump_active: false,
            glow_timer: -1,
            glow_level: 0,
            quake: None,
            hover_cost: 0.,
            air_jump: AirJump::Waiting,
            platform: None,
            impact: None,
            carry: Point::default(),
            breath: 1000.,
            drowning: false,
            stamina: 1000.,
            exhausted: false,
            dash_left: 0,
            flying: false,
            fly_time: 0.,
            jump_held: false,
            coyote_left: 0,
            jump_buffer_left: 0,
            facing: 1,
            speed: Point::default(),
            stats: PlayerStats::default(),
            height: PlayerStats::default().height,
            support: Support::Air,
            water: Water::Dry,
            walk: 0,
            ladder_side: 0,
            climbing_input: false,
            running: false,
            roll_start: false,
            walk_ticks: 0,
            down_ticks: 0,
            up: false,
            speed_limit: 0.,
            jump_left: 0,
            swim_jump_held: false,
            refresh_swim_jump: false,
            pass_shelf: false,
            drop_top: None,
            exit: None,
        }
    }
}

impl Default for World {
    fn default() -> Self {
        Self::at(START)
    }
}
impl World {
    pub fn at(start: Point) -> Self {
        Self::with_stats(start, PlayerStats::default())
    }
    pub fn set_base_hp(&mut self, hp: f64) {
        self.body.stats.hp = hp;
    }
    pub fn stats(&self) -> PlayerStats {
        self.body.stats
    }
    pub fn with_stats(start: Point, stats: PlayerStats) -> Self {
        Self {
            start,
            feel: Feel::CLASSIC,
            body: Body {
                pos: start,
                stats,
                height: stats.height,
                ..Default::default()
            },
            prev: start,
            ticks: 0,
        }
    }
    pub fn feel(&self) -> Feel {
        self.feel
    }
    pub fn set_feel(&mut self, feel: Feel) {
        self.feel = feel;
    }
    pub fn pers_mut(&mut self) -> &mut Pers {
        &mut self.body.pers
    }
    pub fn set_air_jump(&mut self, enabled: bool) {
        self.body.can_air_jump = enabled;
    }
    pub fn set_electric_field(&mut self, active: bool) {
        self.body.electric = active;
    }
    pub fn set_environment(&mut self, gravity: f64, fall_limit: f64, sky: bool) {
        self.body.gravity = gravity;
        self.body.fall_limit = fall_limit;
        self.body.sky = sky;
    }
    pub fn set_air_skills(&mut self, tele: u8, hover_rank: u8) {
        self.body.tele = tele;
        self.body.hover_rank = hover_rank;
    }
    pub fn hover_cost(&self) -> f64 {
        self.body.hover_cost
    }
    pub fn jump_visual(&self) -> (u8, Option<(Point, u8)>) {
        (self.body.glow_level, self.body.quake)
    }

    pub fn flying(&self) -> bool {
        self.body.flying
    }
    pub fn carry(&self) -> Point {
        self.body.carry
    }
    pub fn breath(&self) -> f64 {
        self.body.breath
    }
    pub fn take_trap_damage(&mut self) -> f64 {
        std::mem::take(&mut self.body.trap_hit) * self.body.stats.mass / 50.
    }
    pub fn drowning(&self) -> bool {
        self.body.drowning
    }
    pub fn stamina(&self) -> f64 {
        self.body.stamina
    }
    pub fn dash_left(&self) -> u8 {
        self.body.dash_left
    }
    pub fn water(&self) -> Water {
        self.body.water
    }
    // @as3 partial fe.World.step fe.unit.Unit.step | Fixed player tick only, no entity scheduling or effects.
    pub fn tick(&mut self, grid: &Grid, input: Input) {
        self.ticks += 1;
        if input.reset {
            self.body = Body {
                pos: self.start,
                pers: self.body.pers,
                stats: self.body.stats,
                height: self.body.stats.height,
                ..Default::default()
            };
            self.prev = self.start;
            return;
        }
        self.prev = self.body.pos;
        self.body.exit = None;
        self.body.impact = None;
        self.body.trap_immunity = self.body.trap_immunity.saturating_sub(1);
        self.body.roll_start = false;
        self.body.hover_cost = 0.;
        self.body.jump_active = false;
        self.body.quake = self
            .body
            .quake
            .and_then(|(p, i)| (i < 9).then_some((p, i + 1)));
        self.body.flying = self.body.sky || (self.body.flying && self.body.pers.able_fly);
        self.body.hovering &= input.jump && self.body.hover_rank > 0;
        if let Some((target, strong)) = self.body.lift.take() {
            self.body.pull_towards(target, strong, input);
        } else {
            let input = if self.body.stun > 0 {
                Input::default()
            } else {
                input
            };
            self.body.forces(input.run);
            self.body.hovering = false;
            self.body.platform_motion(grid);
            if !self.body.control_cover(input) {
                self.body.control(grid, input, self.feel);
            }
        }
        self.body.stun = self.body.stun.saturating_sub(1);
        self.body.pass_shelf |= self.body.wall.ticks > 0;
        self.body.run(grid);
        self.body.wall.ticks = self.body.wall.ticks.saturating_sub(1);
        self.body.check_water(grid);
        if matches!(self.body.support, Support::Air | Support::Ladder) {
            self.body.cover = None;
        }
        self.body.actions();
        // UnitPlayer: keep the previous filter while the timer overshoots 20.
        let b = &mut self.body;
        if b.hovering && b.glow_timer <= 20 {
            b.glow_timer += 2;
        }
        if b.jump_active && b.glow_timer <= 20 {
            b.glow_timer += 10;
        }
        if !b.hovering && !b.jump_active && b.glow_timer >= 0 {
            b.glow_timer -= 1;
        }
        if (0..=20).contains(&b.glow_timer) {
            b.glow_level = b.glow_timer as u8;
        }
        if b.support != Support::Air || b.water == Water::Swimming {
            b.glow_level = 0;
            b.glow_timer = -1;
        }
        if self.body.support != Support::Air || self.body.water == Water::Swimming {
            self.body.air_jump = AirJump::Waiting;
        }
        if self.body.support != Support::Air {
            // Holding the mapped jump action re-arms takeoff on landing only.
            if self.body.support != Support::Ladder || !input.jump || self.body.jump_buffer_left > 0
            {
                self.body.jump_left = 8;
            }
            self.body.coyote_left = self.feel.coyote_ticks;
        } else {
            self.body.coyote_left = self.body.coyote_left.saturating_sub(1);
        }
    }
    // @as3 partial fe.loc.Location.step | Resolve the player's weight before stepping boxes.
    pub fn step_objects(&mut self, grid: &mut Grid, objects: &mut objects::Objects) {
        if let Some((index, dy)) = self.body.impact.take() {
            objects.impact(index, dy, self.body.stats.mass / 50.);
        }
        objects.tick(grid);
    }
    pub fn started_roll(&self) -> bool {
        self.body.roll_start
    }
    pub fn running(&self) -> bool {
        self.body.running
    }
    pub fn ladder_side(&self) -> i8 {
        self.body.ladder_side
    }
    pub fn velocity(&self) -> Point {
        self.body.speed
    }
    pub fn displacement(&self) -> Point {
        Point {
            x: self.body.pos.x - self.prev.x,
            y: self.body.pos.y - self.prev.y,
        }
    }
    pub fn height(&self) -> f64 {
        self.body.height
    }
    /// Eye position used for `Location.lighting` raycasting (`gg.X + storona*12, Y1 + stayY*0.247`).
    pub fn eye_pos(&self) -> Point {
        Point {
            x: self.body.pos.x + f64::from(self.body.facing) * 12.,
            y: (self.body.pos.y - self.body.height) + self.body.stats.height * 0.247,
        }
    }
    pub fn support(&self) -> Support {
        self.body.support
    }
    pub fn sample(&self, alpha: f64) -> Point {
        let prev = self.prev;
        Point {
            x: prev.x + (self.body.pos.x - prev.x) * alpha,
            y: prev.y + (self.body.pos.y - prev.y) * alpha,
        }
    }
}

fn subdivisions(v: Point) -> u32 {
    (v.x.abs().max(v.y.abs()) / 9.).floor() as u32 + 1
}

// Unit coordinates use the centre of the bottom edge. Visit only the nearby
// cells, keeping the original strict inequalities at all four boundaries.
fn overlaps(
    half_width: f64,
    grid: &Grid,
    p: Point,
    h: f64,
    mut hit: impl FnMut(usize, usize, f64, bool),
) {
    let left = p.x - half_width;
    let right = p.x + half_width;
    let head = p.y - h;
    for x in (left / CELL).floor() as usize..=((right / CELL).floor() as usize).min(WIDTH - 1) {
        if right <= x as f64 * CELL || left >= (x + 1) as f64 * CELL {
            continue;
        }
        for y in (head / CELL).floor() as usize..=((p.y / CELL).floor() as usize).min(HEIGHT - 1) {
            let tile = grid.at(x, y);
            if tile.phis == 0 && !tile.shelf {
                continue;
            }
            let top = tile.top(y);
            if p.y > top && head < ((y + 1) as f64) * CELL {
                hit(x, y, top, tile.phis != 0);
            }
        }
    }
}

// @as3 partial fe.unit.Unit.collisionAll fe.unit.Unit.collisionTile | Solid geometry only, no interactive objects.
fn blocked(half_width: f64, grid: &Grid, p: Point, h: f64) -> bool {
    let mut result = p.y < h;
    overlaps(half_width, grid, p, h, |_, _, _, solid| result |= solid);
    result
}

impl Body {
    // @as3 partial fe.unit.Unit.forces fe.unit.UnitPlayer.forces | Gravity, flight drag and water. Perks pending.
    fn forces(&mut self, run: bool) {
        if self.hovering {
            self.speed.x *= 0.8;
            self.speed.y *= 0.8;
            return;
        }
        if self.flying {
            let drag = if run {
                0.96
            } else if self.wall.ticks > 0 {
                1.
            } else {
                0.9
            };
            self.fly_time += 0.1;
            self.speed.x *= drag;
            self.speed.y *= drag;
            if self.electric {
                self.speed.y += self.fly_time.sin() * 0.7;
                self.speed.x += f64::from(self.facing) * self.fly_time.cos() * 0.5;
            } else {
                self.speed.y += self.fly_time.sin() / 5.;
            }
            return;
        }
        if self.support == Support::Ladder {
            self.speed.y = 0.;
            self.speed.x *= 0.8;
            return;
        }
        if self.water == Water::Wading {
            self.speed.x *= 0.5;
        }
        if self.water == Water::Swimming {
            self.speed.y = (self.speed.y + 1.) * 0.8;
        } else {
            let limit = self.gravity * self.fall_limit;
            if (limit - self.speed.y) * self.gravity > 0. {
                self.speed.y += self.gravity * if self.dash_left > 19 { 0.1 } else { 1. };
            }
            if self.gravity < 0. {
                self.speed.x *= 0.8;
            }
        }
        let brake = if self.support == Support::Air {
            0.2
        } else if self.height == self.stats.height / 2. {
            0.8
        } else {
            2.
        };
        let limit = self.speed_limit;
        let vx = self.speed.x;
        if self.walk == 0 {
            self.speed.x = vx.signum() * (vx.abs() - brake).max(0.);
        } else if vx * f64::from(self.walk) > limit {
            self.speed.x -= f64::from(self.walk) * brake;
        }
    }

    // @as3 partial fe.unit.UnitPlayer.actions | Dash cooldown and movement stamina.
    fn actions(&mut self) {
        self.drowning = self.water == Water::Swimming && self.breath <= 0.;
        if self.water == Water::Swimming {
            self.flying = false;
            self.breath = (self.breath - self.pers.breath_drain).max(0.);
        } else {
            self.breath = (self.breath + 10.).min(1000.);
        }
        self.dash_left = self.dash_left.saturating_sub(1);
        if self.running && self.support != Support::Air && self.speed.x != 0. {
            if self.stamina <= 0. {
                self.exhausted = true;
            } else if self.pers.in_battle {
                self.stamina -= 5.;
            }
        } else {
            self.stamina = (self.stamina + 2.).min(1000.);
            if self.stamina > 200. {
                self.exhausted = false;
            }
        }
    }

    // Shelf slots are stable for the lifetime of a room. Sample once per tick.
    fn platform_motion(&mut self, grid: &Grid) {
        self.carry = Point::default();
        if let Some((index, old)) = self.platform.take()
            && self.support == Support::Shelf
        {
            if let Some(new) = grid.2.get(index) {
                let delta = Point {
                    x: new.left - old.left,
                    y: new.top - old.top,
                };
                if delta.x.abs() <= 10. && delta.y.abs() <= 10. {
                    self.carry = delta;
                    return;
                }
            }
            self.support = Support::Air;
        }
    }

    // @as3 partial fe.unit.UnitPlayer.control fe.unit.Unit.sit fe.unit.UnitPlayer.sit fe.unit.Unit.unsit | Movement, dash and flight. Special abilities and equipment effects pending.
    fn control(&mut self, grid: &Grid, mut input: Input, feel: Feel) {
        let was_running = self.running;
        self.running = false;
        let pressed = input.jump && !self.jump_held;
        self.jump_held = input.jump;
        if pressed && feel.jump_buffer_ticks > 0 && self.support == Support::Air {
            self.jump_buffer_left = feel.jump_buffer_ticks;
        } else if !pressed {
            self.jump_buffer_left = self.jump_buffer_left.saturating_sub(1);
        }
        if input.horizontal != 0 {
            self.facing = input.horizontal;
        }
        if self.dash_left >= 15 {
            input.jump = false;
        }
        if self.dash_left < 15
            && self.pers.able_fly
            && pressed
            && self.jump_left == 0
            && self.water == Water::Dry
            && self.support == Support::Air
        {
            self.flying = self.sky || !self.flying;
            self.fly_time = 0.;
            input.jump = false;
        }
        self.up = input.up;
        self.down_ticks = if input.down {
            self.down_ticks.saturating_add(1)
        } else {
            0
        };
        if !input.up {
            self.climbing_input = false;
        }
        if input.up && self.climbing_input {
            input.jump = false;
        }
        if !self.flying && self.pers.load < 3 && self.climb(grid, input) {
            self.climbing_input = input.up;
            self.walk_ticks = 0;
            return;
        }
        let grounded = self.support != Support::Air;
        let swimming = self.water == Water::Swimming;
        if input.down
            && self.down_ticks == if self.support == Support::Shelf { 6 } else { 2 }
            && grounded
            && !input.jump
            && self.support != Support::Slope
            && self.water == Water::Dry
        {
            // UnitPlayer.animate sees the run limit before sitSpeed replaces it.
            self.roll_start = was_running
                && self.height == self.stats.height
                && input.run
                && self.speed_limit > self.speeds().walk * 1.6
                && self.speed.x * f64::from(input.horizontal) > 0.;
            self.height = self.stats.height / 2.;
        } else if ((input.up && !input.down) || input.jump || !grounded)
            && !blocked(self.stats.width / 2., grid, self.pos, self.stats.height)
        {
            self.height = self.stats.height;
        }
        // UnitPlayer.control counts continuous horizontal input even before Shift.
        // Stamina drain is restricted to combat in UnitPlayer.actions.
        let moving = input.horizontal != 0;
        let winding_up = input.run && self.walk_ticks < 4;
        self.walk_ticks = if moving {
            self.walk_ticks.saturating_add(1)
        } else {
            0
        };
        self.running = input.run
            && self.breath > 0.
            && !self.exhausted
            && moving
            && grounded
            && self.height == self.stats.height
            && self.support != Support::Slope
            && !swimming
            && !winding_up;
        let speeds = self.speeds();
        let careful = grounded && input.interact && speeds.walk > 3.;
        let walk = if careful { 3. } else { speeds.walk } * if self.sky { 3. } else { 1. };
        // UnitPlayer.control permits self-levitation after the last jump.
        let hover = !grounded
            && self.water == Water::Dry
            && !self.pers.able_fly
            && self.hover_rank > 0
            && input.jump
            && self.jump_left == 0
            && self.pers.load < 3
            && self.dash_left < 15
            && (self.air_jump == AirJump::Spent
                || (!self.can_air_jump && self.air_jump == AirJump::Ready && pressed));
        let speed = if hover {
            1000.
        } else if self.flying {
            walk * 1.3
        } else if self.running {
            self.pers.run_speed(speeds)
        } else if swimming {
            speeds.swim * self.pers.swim_mult
        } else if self.support == Support::Slope {
            speeds.walk * 0.75
        } else if self.height == self.stats.height / 2. && grounded {
            speeds.crouch
        } else {
            walk
        };
        self.speed_limit = speed;
        let accel = if hover {
            self.stats.accel * 0.3
        } else if self.flying {
            self.stats.accel * 0.5
        } else if swimming {
            self.stats.accel * 0.3 * self.pers.swim_mult
        } else if careful {
            self.stats.accel * 0.4
        } else if grounded {
            self.stats.accel * self.pers.accel()
        } else {
            self.stats.accel * 0.1
        };
        let dir = f64::from(input.horizontal);
        let accel_cap = if winding_up && feel.instant_sprint_start {
            walk
        } else {
            speed
        };
        if (!winding_up || feel.instant_sprint_start) && dir != 0. && self.speed.x * dir < accel_cap
        {
            self.speed.x = dir * (self.speed.x * dir + accel).min(accel_cap);
        }
        self.walk = input.horizontal;
        if hover {
            self.hovering = true;
            self.air_jump = AirJump::Spent;
            self.hover_cost =
                if self.hover_rank == 1 { 5. } else { 1. } * if input.up { 5. } else { 1. };
            self.speed.y +=
                (f64::from(input.down) - 0.7 * f64::from(input.up)) * self.stats.accel * 0.25;
            self.pass_shelf = input.down;
            self.jump_buffer_left = 0;
            return;
        }
        if self.flying {
            self.speed.y += (f64::from(input.down) - f64::from(input.up)) * self.stats.accel * 0.25;
            self.pass_shelf = true;
            self.support = Support::Air;
            return;
        }
        if input.dash
            && grounded
            && !swimming
            && self.pers.load == 0
            && self.stamina > 200.
            && self.height == self.stats.height
            && self.dash_left == 0
        {
            let sign = f64::from(self.facing);
            self.speed.x = sign * (self.speed.x * sign).max(22.);
            self.speed.y -= 2.;
            self.dash_left = 30;
            self.air_jump = AirJump::Spent;
            if self.pers.in_battle {
                self.stamina -= 200.;
            }
            self.support = Support::Air;
            self.jump_left = 0;
            self.pass_shelf = false;
            return;
        }
        let first_swim_press = swimming && input.jump && !self.swim_jump_held;
        self.swim_jump_held = swimming && input.jump;
        let refresh = std::mem::replace(&mut self.refresh_swim_jump, first_swim_press);
        if swimming {
            // UnitPlayer.control refreshes jumpp to 5 in water. One count
            // is spent before the first airborne jump impulse.
            self.jump_left = if input.jump && !refresh && self.jump_left > 2 {
                self.jump_left - 1
            } else {
                4
            };
            self.pass_shelf = true;
            if input.up || input.jump {
                self.speed.y -= self.stats.accel * 0.5 * self.pers.swim_mult;
            }
            if input.down {
                self.speed.y += self.stats.accel * 0.25 * self.pers.swim_mult;
            }
            return;
        }
        let buffered_jump = feel.jump_buffer_ticks > 0
            && self.jump_buffer_left > 0
            && self.support != Support::Air
            && !input.down;
        let coyote_jump = feel.coyote_ticks > 0
            && pressed
            && self.support == Support::Air
            && self.coyote_left > 0
            && self.jump_left == 0;
        let want_jump = input.jump || buffered_jump;
        if !input.jump && !buffered_jump {
            self.jump_left = 0;
        }
        // UnitPlayer.control: keyDubSit drops straight through stayPhis == 2 shelves with dy += 10.
        if input.double_down && self.support == Support::Shelf {
            self.support = Support::Air;
            self.drop_top = Some(self.pos.y);
            self.jump_left = 0;
            self.coyote_left = 0;
            self.jump_buffer_left = 0;
            self.speed.y += 10.;
        } else if matches!(self.support, Support::Shelf | Support::Slope)
            && input.down
            && input.jump
        {
            self.drop_top = Some(self.pos.y);
            self.jump_left = 0;
            self.coyote_left = 0;
            self.jump_buffer_left = 0;
        } else if self.control_air_jump(input, pressed, coyote_jump) {
            self.jump_left = 0;
            self.jump_buffer_left = 0;
        } else if want_jump
            && (self.jump_left > 0 || coyote_jump)
            && self.pers.load < 3
            && self.height == self.stats.height
        {
            if (grounded || coyote_jump) && self.pers.in_battle && self.stamina > -100. {
                self.stamina -= 100.;
            }
            if coyote_jump {
                self.jump_left = 8;
            }
            self.speed.y = -JUMP_SPEED * self.pers.jump();
            self.jump_left -= 1;
            self.coyote_left = 0;
            self.jump_buffer_left = 0;
            self.support = Support::Air;
        }
        if self.drop_top.is_some_and(|top| self.pos.y > top + 4.) {
            self.drop_top = None;
        }
        self.pass_shelf = self.drop_top.is_some() || (input.down && !grounded);
    }

    // UnitPlayer.control arms the perk on release. The original decrements
    // maxdjumpp (10) before applying the first impulse, leaving nine ticks.
    fn control_air_jump(&mut self, input: Input, pressed: bool, coyote: bool) -> bool {
        if self.support != Support::Air || self.water != Water::Dry || self.flying {
            return false;
        }
        if self.pers.able_fly || self.pers.load >= 3 {
            if matches!(self.air_jump, AirJump::Rising(_)) {
                self.air_jump = AirJump::Spent;
            }
            return false;
        }
        if !input.jump {
            self.air_jump = match self.air_jump {
                AirJump::Waiting | AirJump::Ready => AirJump::Ready,
                _ => AirJump::Spent,
            };
            return false;
        }
        if !self.can_air_jump {
            return false;
        }
        let impulse = 6. + f64::from(self.tele);
        let left = match self.air_jump {
            AirJump::Ready if pressed && !coyote && self.height == self.stats.height => {
                self.speed.x =
                    (self.speed.x + impulse * 0.5 * f64::from(input.horizontal)).clamp(-25., 25.);
                if self.pers.in_battle && self.stamina > -100. {
                    self.stamina -= 100.;
                }
                self.quake = Some((self.pos, 0));
                9
            }
            AirJump::Rising(left) => left,
            _ => return false,
        };
        self.jump_active = true;
        self.speed.y = -impulse * self.pers.jump();
        self.air_jump = if left > 1 {
            AirJump::Rising(left - 1)
        } else {
            AirJump::Spent
        };
        true
    }

    // @as3 partial fe.unit.Unit.run | Substeps and axis resolution for the player.
    fn run(&mut self, grid: &Grid) {
        if self.support == Support::Ladder {
            self.move_ladder(grid);
            return;
        }
        let count = subdivisions(Point {
            x: self.speed.x + self.carry.x,
            y: self.speed.y + self.carry.y,
        });
        // Move with the support before resolving gravity against its new top.
        if self.carry.y != 0. {
            let target = self.pos.y + self.carry.y;
            self.move_y(grid, self.carry.y);
            // A one-way support cannot force the rider through a solid ceiling.
            if self.carry.y < 0. && self.pos.y > target {
                self.carry = Point::default();
                self.platform = None;
                self.support = Support::Air;
                self.speed.y = 0.;
            }
        }
        for _ in 0..count {
            let dx = (self.speed.x + self.carry.x) / f64::from(count);
            let last_x = self.pos.x;
            if dx != 0. {
                self.move_x(grid, dx);
            }
            if self.follow_slope(grid, last_x) {
                continue;
            }
            let dy = self.speed.y / f64::from(count);
            if dy != 0. {
                self.move_y(grid, dy);
            }
        }
        if self.support != Support::Air && self.speed.y == 0. {
            self.drop_top = None;
        }
    }

    fn move_x(&mut self, grid: &Grid, dx: f64) {
        let mut next = Point {
            x: self.pos.x + dx,
            ..self.pos
        };
        if next.x < self.stats.width / 2. {
            self.request_exit(Side::Left);
        } else if next.x >= WIDTH as f64 * CELL - self.stats.width / 2. {
            self.request_exit(Side::Right);
        }
        let mut x = next.x.clamp(
            self.stats.width / 2.,
            WIDTH as f64 * CELL - self.stats.width / 2.,
        );
        // Unit.run probes the leading edge at head height. A one-cell
        // opening can fit the crouched body even when standing is blocked.
        if self.up
            && self.support != Support::Air
            && self.height == self.stats.height
            && self.speed.y >= 0.
            && next.x == x
        {
            let half = self.stats.width / 2.;
            let edge = next.x + dx.signum() * half;
            let head = next.y - self.height;
            let top = ((head / CELL).floor() + 1.) * CELL;
            let raised = Point { x: next.x, y: top };
            if top < next.y
                && next.y - top <= CELL
                && grid.sample(edge, head).is_some_and(|t| t.phis == 0)
                && grid
                    .sample(edge, top)
                    .is_some_and(|t| t.phis != 0 && t.quarter == 0)
                && !blocked(half, grid, raised, self.stats.height / 2.)
            {
                next = raised;
                if blocked(half, grid, raised, self.stats.height) {
                    self.height = self.stats.height / 2.;
                }
            }
        }
        let mut highest = next.y;
        overlaps(
            self.stats.width / 2.,
            grid,
            next,
            self.height,
            |col, _, top, solid| {
                if !solid {
                    return;
                }
                highest = highest.min(top);
                if dx > 0. {
                    x = x.min(col as f64 * CELL - self.stats.width / 2.);
                } else {
                    x = x.max((col + 1) as f64 * CELL + self.stats.width / 2.);
                }
            },
        );
        let tolerance = if self.support == Support::Air {
            0.
        } else {
            20.
        };
        if highest < next.y
            && next.y - highest <= tolerance
            && !blocked(
                self.stats.width / 2.,
                grid,
                Point {
                    x: next.x + 20. * dx.signum(),
                    y: highest,
                },
                self.height,
            )
            && !blocked(
                self.stats.width / 2.,
                grid,
                Point {
                    x: next.x,
                    y: highest,
                },
                self.height,
            )
        {
            next.y = highest;
        } else if x != next.x {
            if x != next.x.clamp(
                self.stats.width / 2.,
                WIDTH as f64 * CELL - self.stats.width / 2.,
            ) {
                self.wall.contact(self.speed, self.speed.x);
            }
            next.x = x;
            self.speed.x = 0.;
        }
        self.pos = next;
    }

    // @as3 partial fe.unit.Unit.checkShelf | One-way object tops in AIR order, including moving supports.
    fn move_y(&mut self, grid: &Grid, dy: f64) {
        if self.trap_immunity == 0 && !self.flying {
            self.trap_hit =
                terrain::spike_hit(grid, self.pos, self.height, self.speed.y, self.carry.y, dy);
            if self.trap_hit > 0. {
                self.trap_immunity = 30;
            }
        }
        let next = Point {
            y: self.pos.y + dy,
            ..self.pos
        };
        if next.y < self.height {
            self.request_exit(Side::Up);
        } else if next.y > HEIGHT as f64 * CELL {
            self.request_exit(Side::Down);
        }
        let mut y = next.y.clamp(self.height, HEIGHT as f64 * CELL);
        let mut support = if next.y > y {
            Support::Solid
        } else {
            Support::Air
        };
        let shelf_tolerance = if self.support == Support::Slope {
            self.stats.speed
        } else {
            4.
        };
        overlaps(
            self.stats.width / 2.,
            grid,
            next,
            self.height,
            |_, row, top, solid| {
                if dy < 0. {
                    if solid {
                        y = y.max((row + 1) as f64 * CELL + self.height);
                    }
                } else if (solid || (!self.pass_shelf && self.pos.y <= top + shelf_tolerance))
                    && (top < y || (top == y && solid))
                {
                    y = top;
                    support = if solid {
                        Support::Solid
                    } else {
                        Support::Shelf
                    };
                }
            },
        );
        if dy > 0.
            && support == Support::Air
            && !self.pass_shelf
            && let Some(top) = slope_near(grid, self.pos, self.pos.y - 4., y)
            && top < y
            && !blocked(
                self.stats.width / 2.,
                grid,
                Point { y: top, ..self.pos },
                self.height,
            )
        {
            y = top;
            support = Support::Slope;
        }
        if dy > 0. && support == Support::Air && !self.pass_shelf {
            let half = self.stats.width / 2.;
            if let Some((index, shelf)) = grid.2.iter().enumerate().find(|(_, s)| {
                self.pos.x + half >= s.left
                    && self.pos.x - half <= s.right
                    && self.pos.y <= s.top
                    && y > s.top
            }) {
                self.platform = Some((index, *shelf));
                self.impact = Some((index, self.speed.y));
                y = shelf.top;
                support = Support::Shelf;
            }
        }
        self.support = if self.flying { Support::Air } else { support };
        if next.y != y {
            if y != next.y.clamp(self.height, HEIGHT as f64 * CELL)
                && (dy < 0. || support == Support::Solid)
                && dy.signum() == self.speed.y.signum()
            {
                self.wall.contact(self.speed, self.speed.y);
            }
            self.speed.y = 0.;
        }
        self.pos.y = y;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn floor() -> Grid {
        let mut grid = Grid::default();
        for tile in &mut grid.0[WIDTH * 8..WIDTH * 9] {
            tile.phis = 1;
        }
        grid
    }
    fn settle(grid: &Grid) -> World {
        let mut w = World::default();
        for _ in 0..12 {
            w.tick(grid, Input::default());
        }
        w
    }
    #[test]
    fn same_trace_at_different_refresh_rates() {
        let grid = floor();
        for fps in [30, 60, 144, 165] {
            let mut w = World::default();
            let mut clock = Clock::default();
            let mut last = Duration::ZERO;
            for frame in 1..=fps * 5 {
                let now = Duration::from_nanos(frame * 1_000_000_000 / fps);
                for _ in 0..clock.advance(now - last) {
                    w.tick(
                        &grid,
                        Input {
                            horizontal: i8::from(w.ticks >= 10),
                            ..Default::default()
                        },
                    );
                }
                assert!((0.0..1.0).contains(&clock.alpha()));
                last = now;
            }
            assert_eq!(w.ticks, 150);
            assert_eq!(
                w.body.pos,
                Point {
                    x: START.x + 140. * 7. - 3.5,
                    y: 320.
                }
            );
            assert_eq!(clock.alpha(), 0.);
        }
    }
    #[test]
    fn caps_backlog_and_preserves_fraction() {
        let mut clock = Clock::default();
        assert_eq!(clock.advance(Duration::from_secs(20)), 7);
        assert_eq!(clock.alpha(), 0.5);
        assert_eq!(clock.advance(Duration::from_millis(17)), 1);
    }
    #[test]
    fn reset_does_not_interpolate_across_teleport() {
        let g = floor();
        let mut w = settle(&g);
        w.tick(
            &g,
            Input {
                reset: true,
                ..Default::default()
            },
        );
        assert_eq!(w.sample(0.), START);
        assert_eq!(w.sample(1.), START);
    }
    #[test]
    fn strict_contact_and_partial_floor() {
        let mut g = floor();
        g.0[8 * WIDTH..9 * WIDTH]
            .iter_mut()
            .for_each(|t| t.quarter = 2);
        let p = Point { x: 220., y: 340. };
        assert!(!blocked(25., &g, p, 70.));
        assert!(blocked(25., &g, Point { y: 340.1, ..p }, 70.));
        assert_eq!(settle(&g).body.pos, p);
    }
    #[test]
    fn wall_and_ceiling() {
        let mut g = floor();
        for y in 0..8 {
            g.0[y * WIDTH + 8].phis = 1;
        }
        for x in 0..8 {
            g.0[4 * WIDTH + x].phis = 1;
        }
        let mut w = settle(&g);
        for _ in 0..20 {
            w.tick(
                &g,
                Input {
                    horizontal: 1,
                    ..Default::default()
                },
            );
        }
        assert_eq!(w.body.pos.x, 295.);
        for _ in 0..4 {
            w.tick(
                &g,
                Input {
                    jump: true,
                    ..Default::default()
                },
            );
        }
        assert_eq!(w.body.pos.y, 272.);
        w.tick(
            &g,
            Input {
                jump: true,
                ..Default::default()
            },
        );
        assert_eq!(w.body.pos.y, 270.);
        assert_eq!(w.body.speed.y, 0.);
    }
    #[test]
    fn one_way_platform() {
        let mut g = floor();
        for t in &mut g.0[8 * WIDTH..9 * WIDTH] {
            t.phis = 0;
            t.shelf = true;
        }
        let mut w = settle(&g);
        assert_eq!(w.support(), Support::Shelf);
        w.tick(
            &g,
            Input {
                jump: true,
                down: true,
                ..Default::default()
            },
        );
        for _ in 0..6 {
            w.tick(&g, Input::default());
        }
        assert!(w.body.pos.y > 330.);
        w.body.pos.y = 365.;
        w.body.move_y(&g, -8.);
        assert_eq!(w.body.pos.y, 357.);
    }
    #[test]
    fn cannot_stand_inside_low_passage() {
        let mut g = floor();
        g.0[6 * WIDTH + 7].phis = 1;
        let mut w = settle(&g);
        for _ in 0..20 {
            w.tick(
                &g,
                Input {
                    horizontal: 1,
                    down: true,
                    ..Default::default()
                },
            );
        }
        w.tick(&g, Input::default());
        assert_eq!(w.height(), 35.);
        assert!(w.body.pos.x > 280.);
    }
    #[test]
    fn roll_only_on_sprint_to_crouch() {
        let grid = floor();
        for (run, direction, expected) in [
            (true, 1, true),
            (false, 1, false),
            (true, -1, false),
            (true, 0, false),
        ] {
            let mut w = settle(&grid);
            let mut input = Input {
                horizontal: 1,
                run,
                ..Default::default()
            };
            for _ in 0..14 {
                w.tick(&grid, input);
            }
            input.down = true;
            w.tick(&grid, input);
            assert!(!w.started_roll());
            input.horizontal = direction;
            w.tick(&grid, input);
            assert_eq!(w.started_roll(), expected);
            assert_eq!(w.height(), 35.);
            w.tick(&grid, input);
            assert!(!w.started_roll());
        }
    }
    #[test]
    fn crouch_requires_two_ticks_and_an_explicit_stand() {
        let grid = floor();
        let mut w = settle(&grid);
        let down = Input {
            down: true,
            ..Default::default()
        };
        w.tick(&grid, down);
        assert_eq!(w.height(), 70.);
        w.tick(&grid, down);
        assert_eq!(w.height(), 35.);
        w.tick(&grid, Input::default());
        assert_eq!(w.height(), 35.);
        w.tick(
            &grid,
            Input {
                up: true,
                ..Default::default()
            },
        );
        assert_eq!(w.height(), 70.);
    }
    #[test]
    fn player_parameters_survive_reset() {
        let grid = floor();
        let stats = PlayerStats {
            width: 40.,
            height: 60.,
            speed: 4.,
            accel: 2.,
            ..Default::default()
        };
        let mut w = World::with_stats(START, stats);
        w.tick(
            &grid,
            Input {
                reset: true,
                ..Default::default()
            },
        );
        assert_eq!(w.stats(), stats);
        assert_eq!(w.height(), 60.);
        for _ in 0..10 {
            w.tick(&grid, Input::default())
        }
        let right = Input {
            horizontal: 1,
            ..Default::default()
        };
        w.tick(&grid, right);
        assert_eq!(w.velocity().x, 2.);
        w.tick(&grid, right);
        assert_eq!(w.velocity().x, 4.);
    }
    #[test]
    fn crawl_into_raised_gap_from_both_sides() {
        for dir in [-1, 1] {
            let mut g = floor();
            let col = if dir == 1 { 6 } else { 4 };
            g.0[7 * WIDTH + col].phis = 1;
            g.0[5 * WIDTH + col].phis = 1;
            let mut w = World::at(Point {
                x: 220. - 10. * f64::from(dir),
                y: 320.,
            });
            w.tick(&g, Input::default());
            let toward = Input {
                horizontal: dir,
                ..Default::default()
            };
            for _ in 0..3 {
                w.tick(&g, toward)
            }
            assert_eq!(w.sample(1.).y, 320.);
            w.tick(&g, Input { up: true, ..toward });
            assert_eq!(w.sample(1.).y, 280.);
            assert_eq!(w.height(), 35.);
            assert!(!blocked(25., &g, w.sample(1.), w.height()));
        }
    }
    #[test]
    fn object_shelf_only_catches_descending_feet() {
        let mut g = Grid::default();
        g.2.push(remains_data::Shelf {
            left: 245.,
            right: 310.,
            top: 305.5,
        });
        let mut w = World::default();
        w.body.move_y(&g, 6.);
        assert_eq!(w.support(), Support::Shelf);
        assert_eq!(w.body.pos.y, 305.5);
        w.body.pos.y = 310.;
        w.body.move_y(&g, -10.);
        assert_eq!(w.body.pos.y, 300.);
    }
    #[test]
    fn support_releases_rider_at_ceiling() {
        let mut g = Grid::default();
        for col in 4..7 {
            g.0[5 * WIDTH + col].phis = 1;
        }
        g.2.push(Shelf {
            left: 170.,
            right: 270.,
            top: 312.,
        });
        let mut w = World::at(Point { x: 220., y: 312. });
        w.tick(&g, Input::default());
        assert_eq!(w.support(), Support::Shelf);
        g.2[0].top -= 6.;
        w.tick(&g, Input::default());
        assert_eq!(w.support(), Support::Air);
        assert_eq!(w.sample(1.).y - w.height(), 240.);
        assert_eq!(w.carry(), Point::default());
    }

    #[test]
    fn support_transfer_threshold_and_reset() {
        for dx in [-10.01, -10., 10., 10.01] {
            let mut g = Grid::default();
            g.2.push(Shelf {
                left: 170.,
                right: 270.,
                top: 310.,
            });
            let mut w = settle(&g);
            g.2[0].left += dx;
            g.2[0].right += dx;
            g.2[0].top -= 2.;
            w.tick(&g, Input::default());
            assert_eq!(
                w.carry(),
                if dx.abs() <= 10. {
                    Point { x: dx, y: -2. }
                } else {
                    Point::default()
                }
            );
            w.tick(
                &g,
                Input {
                    reset: true,
                    ..Default::default()
                },
            );
            assert_eq!(w.carry(), Point::default());
        }
    }
    #[test]
    fn dash_cost_and_burden() {
        let g = floor();
        let mut w = settle(&g);
        w.pers_mut().in_battle = true;
        let dash = Input {
            dash: true,
            horizontal: -1,
            ..Default::default()
        };
        w.pers_mut().load = 1;
        w.tick(&g, dash);
        assert_eq!(w.dash_left(), 0);
        w.pers_mut().load = 0;
        w.tick(&g, dash);
        assert_eq!(w.velocity().x, -22.);
        assert_eq!(w.stamina(), 802.);
        assert_eq!(w.dash_left(), 29);
    }
    #[test]
    fn levitation_requires_release_and_recharges_on_landing() {
        let grid = floor();
        let mut w = settle(&grid);
        w.set_air_jump(true);
        w.set_air_skills(2, 0);
        let jump = Input {
            jump: true,
            ..Default::default()
        };
        for _ in 0..10 {
            w.tick(&grid, jump);
        }
        assert_eq!(w.body.air_jump, AirJump::Waiting);
        w.tick(&grid, Input::default());
        assert_eq!(w.jump_visual(), (0, None));
        let origin = w.sample(1.);
        for frame in 0..9 {
            w.tick(&grid, jump);
            assert_eq!(
                w.jump_visual(),
                (if frame == 0 { 9 } else { 19 }, Some((origin, frame)))
            );
            assert_eq!(w.velocity().y, -8.);
        }
        w.tick(&grid, Input::default());
        w.tick(&grid, jump);
        assert!(w.velocity().y > -8. && !w.flying());
        assert_eq!(w.jump_visual().1, None);
        for _ in 0..90 {
            w.tick(&grid, Input::default());
        }
        assert_eq!(w.body.air_jump, AirJump::Waiting);
        assert_eq!(w.jump_visual(), (0, None));
    }
    #[test]
    fn levitation_after_jump_and_lift_gravity() {
        let grid = floor();
        let mut w = settle(&grid);
        w.set_air_skills(2, 1);
        let jump = Input {
            jump: true,
            ..Default::default()
        };
        w.tick(&grid, jump);
        assert_eq!(w.hover_cost(), 0.);
        w.tick(&grid, Input::default());
        w.tick(&grid, Input { up: true, ..jump });
        assert_eq!(w.hover_cost(), 25.);
        w.set_air_skills(5, 2);
        w.tick(&grid, jump);
        assert_eq!(w.hover_cost(), 1.);
        let before = w.velocity().y;
        w.set_environment(-0.5, 20., false);
        w.tick(&grid, Input::default());
        assert_eq!(w.hover_cost(), 0.);
        assert_eq!(w.velocity().y, before - 0.5);
    }
    #[test]
    fn flight_requires_ability_and_fresh_press() {
        let mut w = World::default();
        let g = Grid::default();
        let jump = Input {
            jump: true,
            ..Default::default()
        };
        w.tick(&g, jump);
        assert!(!w.flying());
        w.pers_mut().able_fly = true;
        w.tick(&g, Input::default());
        w.tick(&g, jump);
        w.tick(&g, jump);
        assert!(w.flying());
        w.tick(&g, Input::default());
        w.tick(&g, jump);
        assert!(!w.flying());
    }
    #[test]
    fn held_jump_repeats_on_landing_and_stops_on_release() {
        let grid = floor();
        let mut w = settle(&grid);
        let mut launches = 0;
        for _ in 0..180 {
            let grounded = w.support() == Support::Solid;
            w.tick(
                &grid,
                Input {
                    jump: launches < 3,
                    ..Default::default()
                },
            );
            if grounded && w.support() == Support::Air {
                launches += 1;
            }
        }
        assert_eq!(launches, 3);
        assert_eq!(w.support(), Support::Solid);
    }

    #[test]
    fn substeps_and_jump_duration() {
        assert_eq!(
            [8.99, 9., 17.99, 18.].map(|x| subdivisions(Point { x, y: 0. })),
            [1, 2, 2, 3]
        );
        let grid = floor();
        let height = |hold| {
            let mut w = settle(&grid);
            for i in 0..10 {
                w.tick(
                    &grid,
                    Input {
                        jump: i < hold,
                        ..Default::default()
                    },
                );
            }
            w.body.pos.y
        };
        assert!(height(8) < height(1));
    }

    #[test]
    fn double_down_drops_through_shelf_with_impulse() {
        let mut g = Grid::default();
        for x in 0..WIDTH {
            g.0[10 * WIDTH + x].phis = 0;
            g.0[10 * WIDTH + x].shelf = true;
            g.0[15 * WIDTH + x].phis = 1;
        }
        let mut w = World::at(Point { x: 200., y: 400. });
        assert_eq!(w.support(), Support::Air);
        w.tick(&g, Input::default());
        assert_eq!(w.support(), Support::Shelf);
        let top = w.sample(1.).y;
        w.tick(
            &g,
            Input {
                double_down: true,
                down: true,
                ..Default::default()
            },
        );
        assert_eq!(w.support(), Support::Air);
        assert!(w.velocity().y >= 10.);
        assert!(w.sample(1.).y > top);
        // Solid floor still catches the player after dropping through the shelf.
        for _ in 0..20 {
            w.tick(&g, Input::default());
        }
        assert_eq!(w.support(), Support::Solid);
    }

    #[test]
    fn responsive_feel_coyote_buffer_and_instant_sprint() {
        let g = floor();

        // Instant sprint start accelerates immediately on tick 1 instead of stalling 4 ticks.
        let mut classic = settle(&g);
        let mut responsive = settle(&g);
        responsive.set_feel(Feel::RESPONSIVE);
        let sprint_right = Input {
            horizontal: 1,
            run: true,
            ..Default::default()
        };
        classic.tick(&g, sprint_right);
        responsive.tick(&g, sprint_right);
        assert_eq!(classic.velocity().x, 0.);
        assert!(responsive.velocity().x > 0.);

        // Jump buffer: pressing jump just before landing fires on touchdown.
        let mut w_buf = World::at(Point { x: 200., y: 398. });
        w_buf.set_feel(Feel::RESPONSIVE);
        w_buf.tick(
            &g,
            Input {
                jump: true,
                ..Default::default()
            },
        );
        // First tick lands on y=400 and buffers; next tick launches upward.
        w_buf.tick(&g, Input::default());
        assert!(w_buf.velocity().y < 0.);

        // Coyote time: walking off a ledge still permits a jump within coyote_ticks.
        let mut ledge = Grid::default();
        for x in 0..5 {
            ledge.0[10 * WIDTH + x].phis = 1;
        }
        let mut w_coy = World::at(Point { x: 199., y: 400. });
        w_coy.set_feel(Feel::RESPONSIVE);
        w_coy.tick(&ledge, Input::default());
        assert_eq!(w_coy.support(), Support::Solid);
        // Step off the edge without jumping.
        w_coy.tick(
            &ledge,
            Input {
                horizontal: 1,
                run: true,
                ..Default::default()
            },
        );
        w_coy.tick(
            &ledge,
            Input {
                horizontal: 1,
                run: true,
                ..Default::default()
            },
        );
        w_coy.body.support = Support::Air;
        w_coy.body.jump_left = 0;
        w_coy.body.coyote_left = Feel::RESPONSIVE.coyote_ticks;
        w_coy.tick(
            &ledge,
            Input {
                jump: true,
                ..Default::default()
            },
        );
        assert!(w_coy.velocity().y < 0.);
    }
}
