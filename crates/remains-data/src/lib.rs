//! Shared, decoded room data. Coordinates are in pixels, Y grows down.
pub mod classes;
pub const WIDTH: usize = 48;
pub const HEIGHT: usize = 25;
pub const CELL: f64 = 40.;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Tile {
    pub front: Option<char>,
    pub back: Option<char>,
    pub sprites: [u8; 2],
    pub rear: [bool; 3],
    pub material: u8,
    pub hp: u32,
    pub threshold: u32,
    pub indestructible: bool,
    pub lurk: u8,
    pub phis: u8,
    pub opacity_override: Option<f64>,
    pub shelf: bool,
    pub slope: i8,
    pub stair: i8,
    pub water: bool,
    pub quarter: u8,
}

impl Tile {
    // Compact collision grid. Flat cells use top() directly.
    pub fn slope_y(self, col: usize, row: usize, x: f64) -> Option<f64> {
        let fraction = (x / CELL - col as f64).clamp(0., 1.);
        let top = self.top(row);
        let bottom = (row + 1) as f64 * CELL;
        match self.slope.signum() {
            1 => Some(bottom - (bottom - top) * fraction),
            -1 => Some(top + (bottom - top) * fraction),
            _ => None,
        }
    }

    pub fn top(self, row: usize) -> f64 {
        (row as f64 + f64::from(self.quarter) * 0.25) * CELL
    }

    /// Light opacity matching `Tile.inForm` / `Tile.setZForm`: full solid blocks are opaque (`1.0`).
    #[inline]
    pub fn opacity(self) -> f64 {
        if let Some(value) = self.opacity_override {
            value
        } else if self.phis > 0 && self.quarter == 0 {
            1.0
        } else {
            0.0
        }
    }
}

#[derive(Clone, Debug)]
pub struct Grid(pub Box<[Tile; WIDTH * HEIGHT]>, pub RoomArt, pub Vec<Shelf>);

/// One-way support from a room object, in world coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Shelf {
    pub left: f64,
    pub right: f64,
    pub top: f64,
}

#[derive(Clone, Debug)]
pub struct EnemySpawn {
    pub trigger: String,
    pub no_drop: bool,
    pub quest_items: Vec<String>,
    pub faction: Option<i32>,
    pub index: usize,
    pub kind: String,
    pub variant: String,
    pub x: f64,
    pub y: f64,
    pub hp_scale: f64,
    pub turn: f64,
    pub ai: String,
    pub weapon: String,
    pub actions: Vec<RoomAction>,
}

#[derive(Clone, Copy, Debug)]
pub struct Spike {
    pub x: usize,
    pub y: usize,
    pub ceiling: bool,
    pub damage: f64,
    pub height: f64,
    pub anchor: Option<usize>,
}

impl Spike {
    pub fn enabled(self, grid: &Grid) -> bool {
        self.anchor
            .is_none_or(|i| grid.0[i].phis != 0 || grid.0[i].shelf)
    }
}

#[derive(Clone, Debug)]
pub struct RoomArt {
    pub spikes: Vec<Spike>,
    pub enemies: Vec<EnemySpawn>,
    pub devices: Vec<Device>,
    pub template: classes::Room,
    pub boxes: Vec<BoxSpawn>,
    pub wall: String,
    pub color: String,
    pub water_kind: usize,
    pub darkness: i32,
    pub black: bool,
    pub ret_dark: bool,
    pub visibility_multiplier: f64,
    pub light_sources: Vec<(f64, f64)>,
    pub water_opacity: f64,
    pub decorations: Vec<Decoration>,
}

impl Default for RoomArt {
    fn default() -> Self {
        Self {
            spikes: Vec::new(),
            enemies: Vec::new(),
            devices: Vec::new(),
            template: classes::Room::default(),
            boxes: Vec::new(),
            wall: String::new(),
            color: String::new(),
            water_kind: 0,
            darkness: 0,
            black: true,
            ret_dark: false,
            visibility_multiplier: 1.0,
            light_sources: Vec::new(),
            water_opacity: 0.0,
            decorations: Vec::new(),
        }
    }
}

/// Merged template and placement parameters. No live attempts or damage here.
#[derive(Clone, Debug, Default)]
pub struct LockSpec {
    pub fixed_lock: Option<u8>,
    pub mine: u8,
    pub mine_ch: Option<f64>,
    pub fixed_mine: bool,
    pub lock: f64,
    pub lock_level: u8,
    pub lock_hp: f64,
    pub lock_att: i32,
    pub lock_ch: f64,
    pub low: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Device {
    pub shot_target: bool,
    pub remote_only: bool,
    pub prize: bool,
    pub key: String,
    pub contents_kind: String,
    pub group: String,
    pub command: String,
    pub gravity: Option<f64>,
    pub code: String,
    pub npc: String,
    pub facing_left: bool,
    pub id: String,
    pub uid: String,
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub body: Option<usize>,
    pub message: String,
    pub actions: Vec<RoomAction>,
    pub disabled: bool,
    pub security: LockSpec,
    pub mine_tip: u8,
    pub at_once: bool,
    pub lock_tip: u8,
    pub time: u32,
    pub hack: bool,
    pub open: bool,
    pub autoclose: u32,
    pub gate: bool,
    pub material: u8,
    pub tile_opacity: Option<f64>,
    pub hp: u32,
    pub threshold: u32,
    pub checkpoint_main: bool,
    pub marked: bool,
    pub checkpoint_tele: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RoomAction {
    pub number: Option<usize>,
    pub event: String,
    pub target: String,
    pub action: String,
    pub value: String,
}

#[derive(Clone, Debug)]
pub struct Decoration {
    pub symbol: String,
    pub frame: usize,
    pub layer: i32,
    pub x: f32,
    pub y: f32,
    pub sx: f32,
    pub sy: f32,
    pub alpha: f32,
}
impl Default for Grid {
    fn default() -> Self {
        Self(
            Box::new([Tile::default(); WIDTH * HEIGHT]),
            RoomArt::default(),
            Vec::new(),
        )
    }
}
impl Grid {
    pub fn sample(&self, x: f64, y: f64) -> Option<Tile> {
        if !(0.0..WIDTH as f64 * CELL).contains(&x) || !(0.0..HEIGHT as f64 * CELL).contains(&y) {
            return None;
        }
        Some(self.at((x / CELL) as usize, (y / CELL) as usize))
    }

    pub fn at(&self, col: usize, row: usize) -> Tile {
        self.0[row * WIDTH + col]
    }
}

/// Coordinates within a fixed-layout land. Y increases downwards.
pub type Coord = (i32, i32);
pub struct Room {
    pub name: String,
    pub grid: Grid,
}
pub type Land = std::collections::BTreeMap<Coord, Room>;

/// Base values from AllData before equipment and Pers modifiers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerStats {
    pub width: f64,
    pub height: f64,
    pub mass: f64,
    pub speed: f64,
    pub accel: f64,
    pub hp: f64,
}

impl Default for PlayerStats {
    fn default() -> Self {
        Self {
            width: 50.,
            height: 70.,
            mass: 50.,
            speed: 7.,
            accel: 3.5,
            hp: 40.,
        }
    }
}

/// Physical properties of an AllData obj with tip="box".
#[derive(Clone, Debug)]
pub struct BoxSpec {
    pub id: String,
    pub width: f64,
    pub height: f64,
    pub cells: f64,
    pub mass: f64,
    pub buoyancy: f64,
    pub fixed: bool,
    pub shelf: bool,
}

#[derive(Clone, Debug)]
pub struct LootStack {
    pub id: String,
    pub count: u32,
    pub important: bool,
}

#[derive(Clone, Debug)]
pub struct BoxSpawn {
    /// Explicit, unlocked room XML stacks only.
    pub contents: Vec<LootStack>,
    pub spec: BoxSpec,
    pub x: f64,
    pub y: f64,
}
