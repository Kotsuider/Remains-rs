//! Live combat, projectile collisions and encounter rewards.
use crate::hud::{
    COMBAT_SIZE, MAX_BULLETS, MAX_CHECKPOINTS, MAX_DECALS, MAX_DMG_NUMS, MAX_ENEMIES, MAX_FX,
    MAX_PARTICLES,
};
use crate::session::GameSession;
use remains_import::{Coord, Grid, HEIGHT, WIDTH};
use remains_logic::Result;
use remains_sim::Point;

use remains_import::{EnemySpawn, EnemySpec};

const BULLET_LIFE: u16 = 45;
pub(crate) const PLAYER_FACTION: i32 = 100;
const SEARCH_TICKS: u8 = 75;
mod ground;
mod pursuit;
mod raider;
const DISSOLVE_TICKS: u8 = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Death {
    #[default]
    Normal,
    Burn,
    Plasma,
}

fn volley(out: &mut Vec<Bullet>, pellets: u16, spread: f64, b: Bullet) {
    let count = pellets.clamp(1, 64);
    for i in 0..count {
        let offset = if count == 1 {
            0.
        } else {
            f64::from(i) / f64::from(count - 1) - 0.5
        };
        let (sin, cos) = (offset * spread.to_radians()).sin_cos();
        out.push(Bullet {
            vx: b.vx * cos - b.vy * sin,
            vy: b.vx * sin + b.vy * cos,
            ..b
        });
    }
}

fn opponents(source: i32, target: i32) -> bool {
    source != target
        && (source == PLAYER_FACTION || target == PLAYER_FACTION || (source > 0 && target > 0))
}

#[derive(Clone, Copy)]
struct Target {
    index: Option<usize>,
    faction: i32,
    feet: Point,
    size: Point,
}

impl Target {
    fn center(self) -> Point {
        Point {
            x: self.feet.x,
            y: self.feet.y - self.size.y * 0.5,
        }
    }
}

fn visible_target(
    grid: &Grid,
    eye: Point,
    index: usize,
    faction: i32,
    sight: f64,
    covered: bool,
    candidates: impl Iterator<Item = Target>,
) -> Option<Target> {
    candidates
        .filter_map(|target| {
            if target.index == Some(index) || !opponents(faction, target.faction) {
                return None;
            }
            let center = target.center();
            let distance = (center.x - eye.x).hypot(center.y - eye.y);
            let limit = if covered && target.index.is_none() {
                sight * 0.5
            } else {
                sight
            };
            (distance <= limit && crate::route::line_clear(grid, eye, center, None))
                .then_some((target, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(target, _)| target)
}

#[derive(Clone, Debug)]
pub struct Enemy {
    pub(crate) motion: remains_sim::impulse::Motion,
    pub spec: EnemySpec,
    pub spawn: Option<EnemySpawn>,
    tele_timer: i16,
    box_immunity: u8,
    pub(crate) alerted: bool,
    shot_speed: f64,
    pellets: u16,
    spread: f64,
    shot_range: f64,
    shot_chance: f64,
    burst_left: u32,
    magazine: u32,
    reload: u16,
    last_target: Option<(Point, u8)>,
    ground: ground::Control,
    raider: Option<raider::Raider>,
    retreat: u8,
    escape_dir: f64,
    player_credit: bool,
    brood: bool,
    flying: bool,
    ranged: bool,
    fixed: bool,
    stationary: bool,
    interval: u16,
    prev_x: f64,
    recoil: u8,
    pub room: Coord,
    pub x: f64,
    pub y: f64,
    pub hp: f64,
    pub max_hp: f64,
    pub patrol_min: f64,
    pub patrol_max: f64,
    pub dir: f64,
    pub hit_flash: u8,
    shot_delay: u16,
    pub dead: bool,
    death: Death,
    death_age: u8,
    pub(crate) loot_dropped: bool,
    pub anim_row: u8,
    pub anim_frame: f32,
    pub(crate) armor_hp: f64,
}

struct EnemyHit {
    index: usize,
    damage: f64,
    at: Point,
    impulse: Point,
    effect: remains_import::AttackEffect,
    player_credit: bool,
}

impl Enemy {
    fn die(&mut self, kind: u8, overkill: bool, laser_roll: bool) {
        self.dead = true;
        self.death_age = 0;
        self.death = match kind {
            6 | 10 => Death::Plasma,
            3 | 5 if overkill || self.spec.no_corpse || (kind == 5 && laser_roll) => Death::Burn,
            _ => Death::Normal,
        };
        if self.death == Death::Normal {
            self.anim_row = 4;
            self.anim_frame = 0.;
        }
    }

    pub(crate) fn vanished(&self) -> bool {
        self.dead
            && (self.death != Death::Normal || self.spec.no_corpse || self.spec.sheet.death.1 == 0)
    }

    pub(crate) fn restore_death(&mut self, vanished: bool) {
        self.death_age = DISSOLVE_TICKS;
        self.death = if vanished { Death::Burn } else { Death::Normal };
        self.anim_frame = self.spec.sheet.death.1.saturating_sub(1) as f32;
    }

    fn after_hit(&mut self, damage: f64, effect: remains_import::AttackEffect, roll: f64) -> f64 {
        let kind = effect.kind;
        let s = &self.spec;
        if matches!(kind, 0..=7 | 9..=11 | 14 | 15 | 18) && (s.armor > 0. || s.magic_armor > 0.) {
            let wear = match kind {
                10 => 4.,
                4 => 2.,
                _ => 1.,
            };
            self.armor_hp = (self.armor_hp - damage * wear).max(0.);
        }
        let resistance = match kind {
            0..=2 | 4 | 10 | 14 => s.armor,
            3 | 5 | 6 | 9 | 11 | 18 => s.magic_armor,
            _ => return self.hp - damage,
        };
        let armor = if self.armor_hp > 0. && roll < s.armor_chance {
            resistance
        } else {
            0.
        };
        let protection = ((s.skin + armor) * (1. + effect.armor_delta) - effect.pierce).max(0.);
        self.hp - (damage - protection).max(0.)
    }

    pub(crate) fn movable(&self) -> bool {
        !self.fixed && !self.dead
    }

    fn push(&mut self, direction: Point, force: f64, roll: f64) {
        if self.movable() {
            let mass = if self.spec.mass > 0. {
                self.spec.mass
            } else {
                1.
            };
            let v = remains_sim::impulse::knockback(
                direction,
                force,
                mass,
                self.spec.knocked.unwrap_or(1.),
                roll,
            );
            self.motion.push(v);
        }
    }

    fn stride(&mut self, row: u8, frames: f32, rate: f32) {
        if self.anim_row != row {
            self.anim_row = row;
            self.anim_frame = 0.;
        } else {
            self.anim_frame = (self.anim_frame + rate) % frames;
        }
    }
}

#[derive(Clone, Debug)]
pub struct Bullet {
    pub(crate) faction: i32,
    pub effect: remains_import::AttackEffect,
    pub(crate) magic: bool,
    pub room: Coord,
    pub x: f64,
    pub y: f64,
    pub prev_x: f64,
    pub prev_y: f64,
    pub vx: f64,
    pub vy: f64,
    pub damage: f64,
    pub life: u16,
    pub max_life: u16,
}

#[derive(Clone, Debug)]
pub struct FlashFx {
    pub room: Coord,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub radius: f64,
    pub life: u8,
    pub max_life: u8,
    /// `0` = muzzle flash, `1` = hit spark/blood, `2` = wall dust/spark, `3` = muzzle smoke puff.
    pub kind: u8,
}

#[derive(Clone, Debug)]
pub struct Particle {
    pub room: Coord,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub angle: f32,
    pub spin: f32,
    pub life: u16,
    // Atlas slot and relative size for material fragments (kind 2).
    pub fragment: u8,
    pub scale: f32,
    /// 0 = casing, 1 = blood, 2 = debris, 3 = spark, 4 = flUnlock, 5/6 = burn/plasma.
    pub kind: u8,
}

#[derive(Clone, Debug)]
pub struct Decal {
    pub room: Coord,
    pub x: f64,
    pub y: f64,
    pub radius: f32,
    /// `0` = bullet hole/scorch, `1` = wall blood splatter, `2` = floor blood pool.
    pub kind: u8,
    pub seed: u8,
}

#[derive(Clone, Debug)]
pub struct DamageNumber {
    pub room: Coord,
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub amount: u32,
    pub is_kill: bool,
    pub life: u8,
    pub max_life: u8,
}

mod grip;

#[derive(Default)]
pub struct CombatState {
    player_noise: f64,
    observation: pursuit::Observation,
    grip: Option<grip::Grip>,
    pub(crate) lifted_by: Option<(Coord, usize, u8)>,
    player_box_immunity: u8,
    pub holstered: bool,
    pub lift_ticks: u8,
    pub reload_pose: u8,
    pub powers: crate::powers::Powers,
    pub health: crate::health::Health,
    pub player_hp: f64,
    pub hurt_ticks: u8,
    pub enemies: Vec<Enemy>,
    pub campaign: bool,
    pub(crate) inactive: std::collections::HashMap<Coord, Vec<Enemy>>,
    active: Option<Coord>,
    pub bullets: Vec<Bullet>,
    pub fx: Vec<FlashFx>,
    pub particles: Vec<Particle>,
    pub decals: Vec<Decal>,
    pub dmg_nums: Vec<DamageNumber>,
    pub fx_rng: u32,
    debris_rng: u32,
    pub aim_world: Option<Point>,
    pub facing_left: bool,
    pub cooldown: u16,
    pub fire_interval: u16,
    pub room_dirty: bool,
    pub relight: bool,
    pub original_rooms: std::collections::HashMap<Coord, Grid>,
    pub kick_cooldown: u16,
    pub hoof_pose: Option<crate::animation::Pose>,
    pub swinging: bool,
    pub kills: u32,
}

impl CombatState {
    pub fn draw_weapon(&mut self) {
        self.holstered = false;
        self.grip = None;
        self.swinging = false;
        self.lift_ticks = 0;
        self.reload_pose = 0;
    }

    pub fn new(player_hp: f64) -> Self {
        Self {
            powers: crate::powers::Powers::new(),
            player_hp,
            ..Default::default()
        }
    }

    pub fn defeated(&self) -> bool {
        self.player_hp <= 0.
    }
    pub(crate) fn next_rand(&mut self) -> f64 {
        Self::random(&mut self.fx_rng)
    }

    fn random(seed: &mut u32) -> f64 {
        let mut x = if *seed == 0 { 0x9e37_79b9 } else { *seed };
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *seed = x;
        f64::from(x & 0x00ff_ffff) / f64::from(0x0100_0000u32)
    }

    // Bullet.popadalo + Emitter.emit("iskr_bul"). Sparks follow Part.step
    // freely, even when the collision sample lies inside the wall.
    fn wall_sparks(&mut self, b: &Bullet, material: u8) {
        let speed = b.vx.hypot(b.vy);
        if !matches!(material, 1 | 2 | 5 | 7)
            || !(1..=6).contains(&b.effect.tip_decal)
            || b.effect.radius > 0.
            || speed == 0.
        {
            return;
        }
        let count = (self.next_rand() * 5. + b.damage / 5.).min(20.) as usize;
        for _ in 0..count {
            let a = self.next_rand() * std::f64::consts::TAU;
            let v = 5. + self.next_rand() * 3.;
            let life = 15 + (self.next_rand() * 5.) as u16;
            self.push_particle(Particle {
                room: b.room,
                x: b.x,
                y: b.y,
                vx: a.sin() * v - b.vx / speed * 10.,
                vy: a.cos() * v - b.vy / speed * 10. - 5.,
                angle: 0.,
                spin: 0.,
                fragment: 0,
                scale: 1.,
                life,
                kind: 3,
            });
        }
    }

    // Grafon.tileDie / Box.die, Emitter and Part.step. Isolate visual randomness
    // from combat rolls, including when a blast destroys several adjacent cells.
    pub(crate) fn debris(
        &mut self,
        room: Coord,
        material: u8,
        center: Point,
        size: [f64; 2],
        door: bool,
    ) {
        if !(1..=7).contains(&material) {
            return;
        }
        let field = material == 7;
        let count = if door {
            12
        } else if field {
            10
        } else {
            6
        };
        for _ in 0..count {
            let mut rand = || Self::random(&mut self.debris_rng);
            let dir = rand() * std::f64::consts::TAU;
            let speed = if field {
                3. + rand() * 8.
            } else {
                2. + rand() * 10.
            };
            let particle = Particle {
                room,
                x: center.x + (rand() - 0.5) * size[0],
                y: center.y + (rand() - 0.5) * size[1],
                vx: dir.sin() * speed,
                vy: dir.cos() * speed - if field { 0. } else { 5. },
                angle: if field {
                    0.
                } else {
                    (rand() * std::f64::consts::TAU) as f32
                },
                spin: 0.,
                life: 20 + (rand() * if field { 10. } else { 40. }) as u16,
                fragment: if field {
                    30
                } else {
                    (material - 1) * 5 + (rand() * 5.) as u8
                },
                scale: if matches!(material, 1 | 7) {
                    0.6 + rand() as f32 * 0.4
                } else {
                    1.
                },
                kind: 2,
            };
            self.push_particle(particle);
        }
    }

    // Interact.shine -> Emitter.unlock -> Part.initVis(dframe + 1).
    pub(crate) fn shine(&mut self, room: Coord, center: Point, size: [f64; 2]) {
        for _ in 0..10 {
            let mut rand = || Self::random(&mut self.debris_rng);
            let p = Particle {
                room,
                x: center.x + (rand() - 0.5) * size[0],
                y: center.y + (rand() - 0.5) * size[1],
                vx: 0.,
                vy: 0.,
                angle: 0.,
                spin: 0.,
                life: 17,
                fragment: 1 + (rand() * 6.) as u8,
                scale: 1.,
                kind: 4,
            };
            self.push_particle(p);
        }
    }

    fn push_decal(&mut self, decal: Decal) {
        if self.decals.len() >= MAX_DECALS {
            self.decals.remove(0);
        }
        self.decals.push(decal);
    }

    fn push_particle(&mut self, particle: Particle) {
        if self.particles.len() >= MAX_PARTICLES {
            self.particles.remove(0);
        }
        self.particles.push(particle);
    }
}

pub(crate) fn is_solid(grid: &Grid, x: f64, y: f64) -> bool {
    if !(0.0..(WIDTH * 40) as f64).contains(&x) || !(0.0..(HEIGHT * 40) as f64).contains(&y) {
        return true;
    }
    let tx = (x / 40.0).floor() as usize;
    let ty = (y / 40.0).floor() as usize;
    let tile = grid.0[ty * WIDTH + tx];
    if tile.phis == 0 || tile.shelf {
        return false;
    }
    let local_y = y - (ty * 40) as f64;
    let top = f64::from(tile.quarter) * 10.0;
    local_y >= top
}

enum TileHit {
    Damaged,
    Destroyed(usize, u8),
    Solid,
}

fn damage_tile_at(grid: &mut Grid, x: f64, y: f64, dmg: f64) -> TileHit {
    if !(0.0..(WIDTH * 40) as f64).contains(&x) || !(0.0..(HEIGHT * 40) as f64).contains(&y) {
        return TileHit::Solid;
    }
    let tx = (x / 40.0).floor() as usize;
    let ty = (y / 40.0).floor() as usize;
    let idx = ty * WIDTH + tx;
    let tile = &mut grid.0[idx];
    if tile.indestructible || tile.hp == 0 {
        return TileHit::Solid;
    }
    let effective = dmg.round().max(0.0) as u32;
    if effective <= tile.threshold {
        return TileHit::Solid;
    }
    tile.hp = tile.hp.saturating_sub(effective);
    if tile.hp == 0 {
        tile.phis = 0;
        tile.opacity_override = None;
        tile.front = None;
        tile.sprites = [0, 0];
        tile.shelf = false;
        tile.slope = 0;
        tile.quarter = 0;
        TileHit::Destroyed(idx, tile.material)
    } else {
        TileHit::Damaged
    }
}

fn find_floor_y(grid: &Grid, x: f64, start_y: f64) -> Option<f64> {
    if !(40.0..((WIDTH - 1) * 40) as f64).contains(&x) {
        return None;
    }
    // Check that body space around start_y is clear and scan downward for solid ground.
    let mut y = start_y.clamp(80.0, ((HEIGHT - 2) * 40) as f64);
    if is_solid(grid, x, y - 35.0) {
        return None;
    }
    while y < ((HEIGHT - 1) * 40) as f64 {
        if is_solid(grid, x, y) {
            let floor_y = (y / 40.0).floor() * 40.0;
            if !is_solid(grid, x, floor_y - 20.0) && !is_solid(grid, x, floor_y - 60.0) {
                return Some(floor_y);
            }
            return None;
        }
        y += 8.0;
    }
    None
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WeaponPose {
    pub alpha: f64,
    pub player_x: f64,
    pub player_y: f64,
    pub player_height: f64,
    pub facing_left: bool,
    pub equipped: bool,
    pub has_weapon_tex: bool,
    pub has_raider_tex: bool,
}

impl CombatState {
    pub fn pack(
        &self,
        room: Coord,
        show_crosshair: bool,
        pose: WeaponPose,
        ground: impl Iterator<Item = (Point, u32)>,
        npcs: &[(Point, u32, bool)],
        checkpoints: &[(Point, u32)],
    ) -> Vec<u32> {
        let mut out = vec![0u32; COMBAT_SIZE];
        let mut cursor = 0usize;

        let enemies: Vec<(usize, &Enemy)> = self
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                e.room == room
                    && (!e.vanished() || (e.death != Death::Normal && e.death_age < DISSOLVE_TICKS))
            })
            .take(MAX_ENEMIES)
            .collect();
        out[cursor] = (enemies.len() + npcs.len()).min(MAX_ENEMIES) as u32;
        cursor += 1;
        for i in 0..MAX_ENEMIES {
            if let Some((index, e)) = enemies.get(i) {
                let hp_ratio = (e.hp / e.max_hp.max(1.0)).clamp(0.0, 1.0) as f32;
                let mut flags = u32::from(e.hit_flash.min(7));
                if self.powers.targeting && !e.dead && e.spec.faction != PLAYER_FACTION {
                    flags |= 1 << 6;
                    flags |= (self
                        .powers
                        .queue
                        .iter()
                        .filter(|n| n.enemy == *index)
                        .count()
                        .min(255) as u32)
                        << 24;
                }
                if e.dir < 0.0 {
                    flags |= 1 << 4;
                }
                if e.dead {
                    flags |= 1 << 5;
                    flags |= (e.death as u32) << 6;
                    flags |= u32::from(e.death_age) << 24;
                }
                flags |= (u32::from(e.anim_row) & 0x0f) << 8;
                // Recoil uses bits 12..14 (0–5 ticks), player telekinesis uses bit 15.
                flags |= u32::from(e.recoil.min(7)) << 12;
                if !e.dead && self.powers.held == Some(crate::powers::Held::Enemy(room, *index)) {
                    flags |= 1 << 15;
                }
                flags |= ((e.anim_frame.floor().max(0.0) as u32) & 0xff) << 16;
                let x = e.prev_x + (e.x - e.prev_x) * pose.alpha;
                out[cursor] = (x as f32).to_bits();
                out[cursor + 1] = (e.y as f32).to_bits();
                // Keep the six-word HUD layout. Store the crop in texels, not UVs.
                let s = &e.spec.sheet;
                let raider = e.spawn.as_ref().is_none_or(|p| p.kind == "raider");
                let (mut row, mut col) = (e.anim_row as u32, e.anim_frame as u32);
                if s.rows == 1 && s.cols == 1 {
                    row = 0;
                    col = 0;
                } else if e.dead && e.death == Death::Normal {
                    row = s.death.0;
                    col = col.min(s.death.1.saturating_sub(1));
                } else if e.spawn.as_ref().is_some_and(|p| p.kind == "alicorn") {
                    row = 0;
                    col = col.min(13);
                } else if !raider {
                    col = if row == 0 {
                        0
                    } else {
                        s.walk.0 + col % s.walk.1.max(1)
                    };
                    row = 0;
                }
                let mut origin = 0;
                if let Some((x, y)) = s.atlas
                    && row < s.rows
                {
                    origin = x + col.min(s.cols - 1) * s.width + ((y + row * s.height) << 16);
                    flags |= 8;
                    if raider && !e.dead {
                        flags |= 128;
                    }
                }
                out[cursor + 2] = e.spec.width as u32
                    | ((e.spec.height as u32) << 8)
                    | (s.width.saturating_sub(1) << 16)
                    | (s.height.saturating_sub(1) << 24);
                out[cursor + 3] = origin;
                out[cursor + 4] = (hp_ratio * 65535.) as u32 | (s.dx << 16) | (s.dy << 24);
                out[cursor + 5] = flags;
                if let Some(r) = &e.raider
                    && !e.dead
                {
                    if r.swing.is_some() {
                        out[cursor + 5] |= 1 << 22;
                    }
                    out[cursor + 6] = r.sprite;
                    out[cursor + 7] = r.pose(e.ranged, e.recoil).to_bits();
                }
            } else if let Some(&(p, origin, left)) = npcs.get(i - enemies.len()) {
                out[cursor] = (p.x as f32).to_bits();
                out[cursor + 1] = (p.y as f32).to_bits();
                out[cursor + 2] = 55 | (70 << 8) | (255 << 16) | (255 << 24);
                out[cursor + 3] = origin;
                out[cursor + 4] = (128 << 16) | (128 << 24);
                out[cursor + 5] = 8 | (u32::from(left) << 4) | (1 << 23);
            }
            cursor += 8;
        }

        let bullets: Vec<&Bullet> = self
            .bullets
            .iter()
            .filter(|b| b.room == room)
            .take(MAX_BULLETS)
            .collect();
        out[cursor] = bullets.len() as u32;
        cursor += 1;
        for i in 0..MAX_BULLETS {
            if let Some(b) = bullets.get(i) {
                let life = (f32::from(b.life) / f32::from(b.max_life.max(1))).clamp(0.0, 1.0);
                out[cursor] = (b.x as f32).to_bits();
                out[cursor + 1] = (b.y as f32).to_bits();
                out[cursor + 2] = (b.prev_x as f32).to_bits();
                out[cursor + 3] = (b.prev_y as f32).to_bits();
                out[cursor + 4] = if b.magic { -life } else { life }.to_bits();
            }
            cursor += 5;
        }

        let fx: Vec<&FlashFx> = self
            .fx
            .iter()
            .filter(|f| f.room == room)
            .take(MAX_FX)
            .collect();
        out[cursor] = fx.len() as u32;
        cursor += 1;
        for i in 0..MAX_FX {
            if let Some(f) = fx.get(i) {
                let alpha = (f32::from(f.life) / f32::from(f.max_life.max(1))).clamp(0.0, 1.0);
                let packed = f32::from(f.kind.min(3)) * 2.0 + alpha;
                out[cursor] = (f.x as f32).to_bits();
                out[cursor + 1] = (f.y as f32).to_bits();
                out[cursor + 2] = (f.radius as f32).to_bits();
                out[cursor + 3] = packed.to_bits();
            }
            cursor += 4;
        }

        if show_crosshair && let Some(aim) = self.aim_world {
            out[cursor] = (aim.x as f32).to_bits();
            out[cursor + 1] = (aim.y as f32).to_bits();
            out[cursor + 2] = 1.0f32.to_bits();
            out[cursor + 3] =
                (f32::from(self.cooldown) / f32::from(self.fire_interval.max(1))).to_bits();
        }
        cursor += 4;

        let hand = self.grip.as_ref().filter(|g| g.room == room);
        let pivot_x = pose.player_x;
        let pivot_y = pose.player_y - pose.player_height * 0.7;
        let at = hand.map(|g| g.sample(pose.alpha)).unwrap_or(Point {
            x: pivot_x,
            y: pivot_y,
        });
        let aim = self.aim_world.unwrap_or(Point {
            x: pivot_x + if pose.facing_left { -200. } else { 200. },
            y: at.y,
        });
        let club = hand.is_some_and(|g| g.club);
        let aim_left = if club {
            hand.is_some_and(|g| g.left)
        } else {
            aim.x < at.x
        };
        let aim_angle = (aim.y - at.y).atan2(aim.x - at.x) as f32;
        let progress = ((f64::from(self.lift_ticks)
            + if self.holstered {
                -pose.alpha
            } else {
                pose.alpha
            })
            / 8.)
            .clamp(0., 1.);
        let lift = progress * progress * (3. - 2. * progress);
        let reload =
            (std::f64::consts::PI * (f64::from(self.reload_pose) - pose.alpha).max(0.) / 14.).sin();
        let mount_x = (pivot_x + (at.x - pivot_x) * lift * (1. - 0.35 * reload)) as f32;
        let mount_y = (pivot_y + (at.y - pivot_y) * lift + (1. - lift) * 25. + 8. * reload) as f32;
        let cd_ratio =
            (f32::from(self.cooldown) / f32::from(self.fire_interval.max(1))).clamp(0.0, 1.0);
        let recoil = if self.swinging { 0. } else { cd_ratio.powi(5) };
        let side = if aim_left { -1. } else { 1. };
        let aim_angle = if club {
            let swing = if self.swinging {
                (1. - cd_ratio).min(cd_ratio) * 2.
            } else {
                0.
            };
            -std::f32::consts::FRAC_PI_2 + side * std::f32::consts::PI * (swing - 1. / 6.)
        } else {
            aim_angle + side * ((reload * 0.85 + (1. - lift) * 0.55) as f32 - recoil * 0.20)
        };

        let mut muzzle_x = mount_x + aim_angle.cos() * 18.0;
        let mut muzzle_y = mount_y + aim_angle.sin() * 18.0;
        let mut muzzle_flash = 0.0f32;
        for f in &self.fx {
            if f.room == room && f.kind == 0 {
                let a = (f32::from(f.life) / f32::from(f.max_life.max(1))).clamp(0.0, 1.0);
                if a > muzzle_flash {
                    muzzle_flash = a;
                    muzzle_x = f.x as f32;
                    muzzle_y = f.y as f32;
                }
            }
        }

        let mut w_flags = 0u32;
        if pose.equipped {
            w_flags |= 1;
        }
        if pose.has_weapon_tex {
            w_flags |= 1 << 1;
        }
        if pose.has_raider_tex {
            w_flags |= 1 << 2;
        }
        if aim_left {
            w_flags |= 1 << 3;
        }

        out[cursor] = mount_x.to_bits();
        out[cursor + 1] = mount_y.to_bits();
        out[cursor + 2] = aim_angle.to_bits();
        out[cursor + 3] = recoil.to_bits();
        out[cursor + 4] = muzzle_x.to_bits();
        out[cursor + 5] = muzzle_y.to_bits();
        out[cursor + 6] = muzzle_flash.to_bits();
        out[cursor + 7] = w_flags;
        cursor += 8;

        // Physical particles (brass shells, blood droplets, wall chips).
        let particles: Vec<&Particle> = self
            .particles
            .iter()
            .filter(|pt| pt.room == room && (pt.kind != 4 || (6..17).contains(&pt.fragment)))
            .take(MAX_PARTICLES)
            .collect();
        out[cursor] = particles.len() as u32;
        cursor += 1;
        for i in 0..MAX_PARTICLES {
            if let Some(pt) = particles.get(i) {
                let fade = if pt.kind == 4 {
                    1.
                } else if matches!(pt.kind, 2 | 3 | 5 | 6) {
                    if pt.life < 9 {
                        f32::from(pt.life) / 10.
                    } else {
                        1.
                    }
                } else {
                    (f32::from(pt.life) / 30.0).min(1.)
                };
                out[cursor] = (pt.x as f32).to_bits();
                out[cursor + 1] = (pt.y as f32).to_bits();
                out[cursor + 2] = pt.angle.to_bits();
                out[cursor + 3] = fade.to_bits();
                out[cursor + 4] = u32::from(pt.kind)
                    | (u32::from(pt.fragment) << 8)
                    | (((pt.scale * 255.).round() as u32) << 16);
            }
            cursor += 5;
        }

        // Persistent room decals (bullet holes, blood splatters/pools).
        let decals: Vec<&Decal> = self
            .decals
            .iter()
            .filter(|d| d.room == room)
            .take(MAX_DECALS)
            .collect();
        out[cursor] = decals.len() as u32;
        cursor += 1;
        for i in 0..MAX_DECALS {
            if let Some(d) = decals.get(i) {
                let packed = u32::from(d.kind) | (u32::from(d.seed) << 8);
                out[cursor] = (d.x as f32).to_bits();
                out[cursor + 1] = (d.y as f32).to_bits();
                out[cursor + 2] = d.radius.to_bits();
                out[cursor + 3] = packed;
            }
            cursor += 4;
        }

        // Floating damage numbers.
        let nums: Vec<&DamageNumber> = self
            .dmg_nums
            .iter()
            .filter(|n| n.room == room)
            .take(MAX_DMG_NUMS)
            .collect();
        out[cursor] = nums.len() as u32;
        cursor += 1;
        for i in 0..MAX_DMG_NUMS {
            if let Some(n) = nums.get(i) {
                let alpha = (f32::from(n.life) / f32::from(n.max_life.max(1))).clamp(0.0, 1.0);
                let packed = (n.amount & 0xffff) | (u32::from(n.is_kill) << 16);
                out[cursor] = (n.x as f32).to_bits();
                out[cursor + 1] = (n.y as f32).to_bits();
                out[cursor + 2] = alpha.to_bits();
                out[cursor + 3] = packed;
            }
            cursor += 4;
        }
        let start = cursor;
        cursor += 1;
        for (pos, slot) in ground.take(crate::hud::MAX_LOOT) {
            out[start] += 1;
            out[cursor] = (pos.x as f32).to_bits();
            out[cursor + 1] = (pos.y as f32).to_bits();
            out[cursor + 2] = slot;
            cursor += 3;
        }
        // The shader reads the loot count at a fixed offset; leave the rest of
        // the 64-slot section zeroed so later sections keep their offsets.
        cursor = start + 1 + crate::hud::MAX_LOOT * 3;
        let start = cursor;
        out[start] = checkpoints.len().min(MAX_CHECKPOINTS) as u32;
        cursor += 1;
        for (pos, frame) in checkpoints.iter().take(MAX_CHECKPOINTS) {
            out[cursor] = (pos.x as f32).to_bits();
            out[cursor + 1] = (pos.y as f32).to_bits();
            out[cursor + 2] = *frame;
            out[cursor + 3] = 0;
            cursor += 4;
        }
        debug_assert!(cursor <= COMBAT_SIZE);
        out
    }
}

impl GameSession {
    pub fn spawn_alicorn(&mut self) -> Result<()> {
        let p = self.world.sample(1.);
        let Some(mut spec) = self.materials.enemies.get("alicorn2").cloned() else {
            return Err(remains_logic::Flow::Error("Missing alicorn2".into()));
        };
        spec.xp = 0.;
        let spawn = EnemySpawn {
            trigger: String::new(),
            no_drop: false,
            quest_items: Vec::new(),
            faction: None,
            kind: "alicorn".into(),
            variant: "alicorn2".into(),
            index: 0,
            x: p.x + 320.,
            y: p.y - 80.,
            hp_scale: 1.,
            turn: -1.,
            ai: String::new(),
            weapon: "alilight".into(),
            actions: Vec::new(),
        };
        self.place_enemy(self.room, spawn.x, spawn.y, p.x, spec, Some(spawn))?;
        // Start the debug encounter at the moment of capture.
        let index = self.combat.enemies.len() - 1;
        self.combat.enemies[index].tele_timer = 0;
        self.combat.lifted_by = Some((self.room, index, 90));
        Ok(())
    }

    pub fn spawn_patrol(&mut self, room: Coord, x: f64, y: f64) -> Result<()> {
        self.spawn_raider(room, x, y)?;
        // Keep the patrols on walkable stretches and give each its own firing rhythm.
        for offset in (440..=1440).step_by(40) {
            let candidate = x - f64::from(offset);
            if self
                .combat
                .enemies
                .iter()
                .any(|e| (candidate - e.x).abs() < 260.)
            {
                continue;
            }
            let Some(floor) = find_floor_y(&self.land[&room].grid, candidate, y - 40.) else {
                continue;
            };
            self.place_raider(room, candidate, floor, x)?;
            if self.combat.enemies.len() >= 3 {
                break;
            }
        }
        Ok(())
    }

    /// Spawn a live raider on solid ground facing the player (used in the Armory scenario).
    pub fn spawn_raider(&mut self, room: Coord, near_x: f64, near_y: f64) -> Result<()> {
        let grid = &self.land[&room].grid;
        let mut spawn = None;
        for offset in [-260.0, -320.0, -200.0, -380.0, -150.0, 220.0, -450.0] {
            let candidate_x = near_x + offset;
            if let Some(floor_y) = find_floor_y(grid, candidate_x, near_y - 40.0) {
                spawn = Some((candidate_x, floor_y));
                break;
            }
        }
        let (x, y) = spawn.unwrap_or((near_x - 220.0, near_y));
        self.place_raider(room, x, y, near_x)
    }

    pub(crate) fn sound_alarm(&mut self) {
        let feet = self.world.sample(1.);
        for e in &mut self.combat.enemies {
            if !e.dead && e.room == self.room && opponents(e.spec.faction, PLAYER_FACTION) {
                e.last_target = Some((feet, SEARCH_TICKS));
            }
        }
    }

    pub fn start_encounters(&mut self) -> Result<()> {
        let room = self.room;
        if !self.combat.campaign {
            let mut game = self.materials.campaign.new_game(&Default::default());
            for id in &self.route.story.game.notes {
                game.add_note(id);
            }
            self.route.story.game = game;
        }
        self.combat.campaign = true;
        if self.combat.active == Some(room) {
            return Ok(());
        }
        self.combat.powers.queue.clear();
        self.combat.powers.targeting = false;
        self.combat.bullets.clear();
        self.combat.player_noise = 0.;
        self.combat.observation = Default::default();
        if let Some(old) = self.combat.active.replace(room) {
            self.combat
                .inactive
                .insert(old, std::mem::take(&mut self.combat.enemies));
        }
        if let Some(saved) = self.combat.inactive.remove(&room) {
            self.combat.enemies = saved;
            return self.spawn_pending(true);
        }
        self.spawn_pending(false)?;
        self.restore_enemies()
    }

    pub(crate) fn spawn_pending(&mut self, conditional_only: bool) -> Result<()> {
        let room = self.room;
        let player = self.world.sample(1.);
        for mut spawn in self.land[&room].grid.1.enemies.clone() {
            if spawn.trigger.is_empty() {
                if conditional_only {
                    continue;
                }
            } else {
                let active = match self.route.story.game.triggers.get(&spawn.trigger) {
                    Some(remains_import::Value::Number(n)) => *n > 0.,
                    Some(remains_import::Value::Bool(b)) => *b,
                    _ => false,
                };
                if !active
                    || self.combat.enemies.iter().any(|e| {
                        e.spawn
                            .as_ref()
                            .is_some_and(|s| s.index == spawn.index && s.trigger == spawn.trigger)
                    })
                {
                    continue;
                }
            }
            let mut spec = self.materials.enemies[&spawn.variant].clone();
            spec.hp *= spawn.hp_scale;
            spec.armor_hp *= spawn.hp_scale;
            spec.faction = spawn.faction.unwrap_or(spec.faction);
            let level = crate::route::location_level(room, self.route.story.plant_difficulty);
            spec.hp *= 1. + f64::from(level) * 0.11;
            spec.armor_hp *= 1. + f64::from(level) * 0.1;
            if spawn.kind == "raider" {
                spec.weapon_skill = if spec.weapon_skill > 0. {
                    spec.weapon_skill
                } else {
                    1.
                };
                spec.weapon_skill *= 1. + f64::from(level) * 0.035;
            }
            if spawn.weapon.is_empty() {
                for (id, chance, minimum) in &spec.weapons {
                    if level >= *minimum && (*chance >= 1. || self.logic.random.roll() < *chance) {
                        spawn.weapon = id.clone();
                        break;
                    }
                }
            }
            if let Some(w) = self
                .materials
                .magazines
                .get(&spawn.weapon)
                .or_else(|| self.materials.enemy_weapons.get(&spawn.weapon))
                .or_else(|| self.materials.melee.get(&spawn.weapon))
                && w.damage > 0.
            {
                spec.damage = w.damage;
            }
            if spec.damage <= 0. {
                spec.damage = 6.;
            }
            spec.damage *= 1. + f64::from(level) * 0.07;
            self.place_enemy(room, spawn.x, spawn.y, player.x, spec, Some(spawn))?;
        }
        Ok(())
    }

    // UnitBloatEmitter.control limits its own offspring to five. Keep SATS
    // indices stable when replacing dead offspring in the active room.
    fn emit_bloat(&mut self, x: f64, y: f64, index: usize) -> Result<()> {
        let enemies = &self.combat.enemies;
        if enemies.iter().filter(|e| e.brood && !e.dead).count() >= 5 {
            return Ok(());
        }
        let slot = enemies.iter().enumerate().position(|(i, e)| {
            e.brood && e.loot_dropped && !self.combat.powers.queue.iter().any(|q| q.enemy == i)
        });
        if slot.is_none() && enemies.len() >= MAX_ENEMIES {
            return Ok(());
        }
        let Some(mut spec) = self.materials.enemies.get("bloat0").cloned() else {
            return Ok(());
        };
        spec.xp = 0.;
        let spawn = EnemySpawn {
            trigger: String::new(),
            no_drop: false,
            quest_items: Vec::new(),
            faction: None,
            kind: "bloat".into(),
            variant: "bloat0".into(),
            index,
            x,
            y,
            hp_scale: 1.,
            turn: 0.,
            ai: String::new(),
            weapon: String::new(),
            actions: Vec::new(),
        };
        self.place_enemy(self.room, x, y, self.world.sample(1.).x, spec, Some(spawn))?;
        let enemies = &mut self.combat.enemies;
        enemies.last_mut().unwrap().brood = true;
        if let Some(i) = slot {
            enemies.swap_remove(i);
        }
        Ok(())
    }

    fn place_raider(&mut self, room: Coord, x: f64, y: f64, near_x: f64) -> Result<()> {
        let spec = EnemySpec {
            width: 50.,
            height: 70.,
            mass: 1.,
            wall_damage: self
                .materials
                .enemies
                .get("raider1")
                .map_or(0., |s| s.wall_damage),
            hp: 50.,
            damage: 6.,
            speed: 2.2,
            run: 4.,
            xp: 100.,
            faction: 1,
            sheet: self
                .materials
                .enemies
                .get("raider1")
                .map(|s| s.sheet.clone())
                .unwrap_or_default(),
            ..Default::default()
        };
        self.place_enemy(room, x, y, near_x, spec, None)
    }

    fn place_enemy(
        &mut self,
        room: Coord,
        x: f64,
        mut y: f64,
        near_x: f64,
        spec: EnemySpec,
        spawn: Option<EnemySpawn>,
    ) -> Result<()> {
        let kind = spawn.as_ref().map_or("raider", |s| s.kind.as_str());
        let flying = matches!(kind, "bloodwing" | "bloat" | "alicorn");
        let fixed = spec.fixed || kind == "ebloat";
        let sniper = spawn.as_ref().is_some_and(|s| s.ai == "sniper");
        let stationary =
            kind == "turret" || sniper || spawn.as_ref().is_some_and(|s| s.ai == "stay");
        let weapon = spawn.as_ref().map_or("r32", |s| s.weapon.as_str());
        let gun = self
            .materials
            .magazines
            .get(weapon)
            .or_else(|| self.materials.enemy_weapons.get(weapon))
            .or_else(|| self.materials.melee.get(weapon))
            .or_else(|| self.materials.explosives.get(weapon));
        let raider = (kind == "raider").then(|| raider::Raider {
            sprite: self
                .materials
                .raider_sprites
                .get(weapon)
                .copied()
                .unwrap_or_default(),
            reach: gun.map_or(8., |w| w.reach.clamp(8., 65.)),
            skill: if sniper {
                2.
            } else if spec.weapon_skill > 0. {
                spec.weapon_skill
            } else {
                1.
            },
            sniper,
            throws: if gun.is_some_and(|g| g.kind == 4) {
                4
            } else {
                0
            },
            body_damage: spec.damage,
            burst: if spec.burst_ticks > 0 {
                spec.burst_ticks
            } else {
                gun.filter(|w| w.capacity > 10)
                    .map_or(0, |w| w.capacity.div_ceil(2) as u16)
            },
            ..Default::default()
        });
        let ranged = spawn.is_none()
            || matches!(kind, "turret" | "alicorn")
            || (matches!(kind, "bloat" | "raider")
                && gun.is_some_and(|w| w.kind != 1 && w.speed > 0.));
        let interval = gun.map_or(if ranged { 45 } else { 32 }, |w| w.rapid.max(1));
        let shot_speed = gun.map_or(24., |w| w.speed.max(1.));
        let shot_range = if spec.attack_range > 0. {
            spec.attack_range
        } else if kind == "bloat" {
            400.
        } else {
            310.
        };
        let shot_chance = spec
            .shoot_chance
            .unwrap_or(if gun.is_some_and(|w| w.kind == 4) {
                0.02
            } else if kind == "bloat" || raider.as_ref().is_some_and(|r| r.burst == 0) {
                0.1
            } else {
                1.
            });
        let magazine = gun.map_or(0, |w| w.capacity);
        let grid = &self.land[&room].grid;
        if spawn.is_some() && !flying && !fixed {
            while y < ((HEIGHT - 1) * 40) as f64
                && !is_solid(grid, x, y)
                && !grid.0[y as usize / 40 * WIDTH + x as usize / 40].shelf
            {
                y += 1.;
            }
        }
        if fixed {
            y += spec.height - 40.;
        }
        // Patrol is local. Pursuit and search use live geometry, including opened gates.
        let radius = if spawn.is_some() { 480. } else { 120. };
        let patrol_min = (x - radius).max(spec.width * 0.5);
        let patrol_max = (x + radius).min((WIDTH * 40) as f64 - spec.width * 0.5);
        let max_hp = spec.hp
            * match self.options.difficulty {
                0 => 0.4,
                1 => 0.7,
                _ => 1.,
            };
        let turn = spawn.as_ref().map_or(0., |s| s.turn);
        let mut spec = spec;
        if let Some(gun) = gun {
            if gun.kind == 4 {
                spec.damage = gun.damage;
            }
            spec.attack = gun.effect;
            spec.attack.knock = gun.knock;
        }
        self.combat.enemies.push(Enemy {
            motion: remains_sim::impulse::Motion {
                brake: spec.brake,
                buoyancy: spec.buoyancy,
                max_speed: (spec.speed > 0.).then_some(spec.speed),
                ..Default::default()
            },
            armor_hp: if spec.armor_hp > 0. {
                spec.armor_hp
            } else {
                max_hp
            },
            spec,
            spawn,
            fixed,
            stationary,
            ranged,
            tele_timer: -100,
            box_immunity: 0,
            alerted: false,
            shot_speed,
            pellets: gun.map_or(1, |g| g.pellets),
            spread: gun.map_or(0., |g| g.spread),
            shot_range,
            shot_chance,
            magazine,
            burst_left: magazine,
            reload: gun.map_or(0, |w| w.reload),
            last_target: None,
            ground: ground::Control::default(),
            raider,
            retreat: 0,
            escape_dir: 0.,
            player_credit: true,
            brood: false,
            flying,
            interval,
            prev_x: x,
            recoil: 0,
            room,
            x,
            y,
            hp: max_hp,
            max_hp,
            patrol_min,
            patrol_max,
            dir: if turn != 0. {
                turn.signum()
            } else if near_x >= x {
                1.0
            } else {
                -1.0
            },
            hit_flash: 0,
            shot_delay: 15 + 10 * self.combat.enemies.len() as u16,
            dead: false,
            death: Death::Normal,
            death_age: 0,
            loot_dropped: false,
            anim_row: 0,
            anim_frame: 0.0,
        });
        Ok(())
    }

    fn tile_debris(&mut self, cell: usize, material: u8) {
        let center = Point {
            x: (cell % WIDTH) as f64 * 40. + 20.,
            y: (cell / WIDTH) as f64 * 40. + 20.,
        };
        // Closed gates mirror a shared HP pool into every occupied cell.
        // Only step_route knows when the whole object has actually died.
        let grid = &self.land[&self.room].grid;
        if grid
            .1
            .devices
            .iter()
            .zip(&self.route.states[&self.room])
            .any(|(d, s)| {
                d.gate && !s.open && !s.broken && crate::route::overlaps(d, center, 1., 1.)
            })
        {
            return;
        }
        self.combat
            .debris(self.room, material, center, [40., 40.], false);
    }

    pub fn equipped_weapon_id(&self) -> Option<String> {
        self.logic.armory.borrow().equipped.clone()
    }

    fn spend_attack(&self) -> Result<bool> {
        if !self
            .logic
            .armory
            .borrow_mut()
            .active_mut()
            .is_some_and(|w| w.use_once())
        {
            return Ok(false);
        }
        self.logic.project_weapon()?;
        Ok(true)
    }

    /// Fire the currently equipped weapon toward `self.combat.aim_world` (or facing direction).
    pub fn fire(&mut self) -> Result<bool> {
        if self.combat.cooldown > 0 || self.combat.holstered {
            crate::fire_log::event(self, "blocked=cooldown_or_holster");
            return Ok(false);
        }
        let Some(id) = self.equipped_weapon_id() else {
            crate::fire_log::event(self, "blocked=no_weapon");
            return Ok(false);
        };
        if let Some(spec) = self.materials.explosives.get(&id) {
            let count = self
                .logic
                .armory
                .borrow()
                .reserve
                .get(&id)
                .copied()
                .unwrap_or_default();
            if count == 0 {
                crate::fire_log::event(self, "blocked=no_explosives");
                return Ok(false);
            }
            let p = self.world.sample(1.);
            let y = p.y - self.world.height() * 0.6;
            let at = self.combat.aim_world.unwrap_or(Point {
                x: p.x + if self.combat.facing_left { -200. } else { 200. },
                y,
            });
            let (dx, dy) = (at.x - p.x, at.y - y);
            let mut effect = spec.effect;
            effect.knock = spec.knock;
            let speed = if effect.proximity > 0. {
                0.
            } else {
                spec.speed.min((dx.hypot(dy) - dy) / 10.)
            };
            let angle = dy.atan2(dx) - dx / (speed + 0.0001) / 100.;
            let item = self.logic.item(&id, &self.materials)?;
            self.logic.rt.set(item, "kol", (count - 1).into())?;
            self.logic.set_reserve(&id, count - 1);
            self.logic.recount_items()?;
            self.combat.cooldown = spec.rapid.max(1);
            self.combat.fire_interval = self.combat.cooldown;
            self.combat.bullets.push(Bullet {
                faction: PLAYER_FACTION,
                effect,
                magic: false,
                room: self.room,
                x: p.x,
                y,
                prev_x: p.x,
                prev_y: y,
                vx: speed * angle.cos(),
                vy: speed * angle.sin(),
                damage: spec.damage,
                life: effect.fuse,
                max_life: effect.fuse,
            });
            self.refresh_panel(winit::keyboard::KeyCode::KeyQ)?;
            return Ok(true);
        }
        if let Some(spec) = self.materials.melee.get(&id) {
            if !self.spend_attack()? {
                crate::fire_log::event(self, "blocked=melee_unavailable");
                return Ok(false);
            }
            let attack = (
                spec.damage,
                spec.destroy.max(spec.damage),
                spec.reach,
                spec.knock,
            );
            let interval = spec.rapid.max(1);
            let left = self
                .combat
                .aim_world
                .map_or(self.combat.facing_left, |a| a.x < self.world.sample(1.).x);
            self.combat.fire_interval = interval;
            self.combat.cooldown = interval;
            self.combat.swinging = true;
            self.strike(left, false, Some(attack))?;
            self.refresh_panel(winit::keyboard::KeyCode::KeyQ)?;
            return Ok(true);
        }
        self.combat.swinging = false;
        let Some(spec) = self.materials.magazines.get(&id) else {
            crate::fire_log::event(self, "blocked=no_magazine_spec");
            return Ok(false);
        };
        if self
            .logic
            .armory
            .borrow()
            .active()
            .is_some_and(|w| w.loaded < w.cost)
        {
            self.begin_reload()?;
            crate::fire_log::event(self, "blocked=empty_magazine");
            return Ok(false);
        }
        let stats = self.combat.powers.stats(&self.materials);
        let training = self.materials.weapon(&id).map_or(1., |st| {
            let surplus = (self.combat.powers.weapon_level(st.skill) - st.level).max(0);
            stats.weapon.get(st.skill as usize).copied().unwrap_or(1.)
                * (1. + 0.1 * f64::from(surplus))
        });
        let mut effect = spec.effect;
        let noise = spec.noise.unwrap_or(0.);
        let pellets = spec.pellets;
        let spread = spec.spread;
        let (speed, mut dmg, interval, mut knock) =
            (spec.speed, spec.damage, spec.rapid, spec.knock);
        if let Some(round) = self
            .logic
            .armory
            .borrow()
            .active()
            .and_then(|w| self.materials.cartridges.get(&w.ammo))
        {
            dmg *= round.damage;
            knock *= round.knock;
            effect.pierce = round.pierce;
            effect.kind = round.damage_kind.unwrap_or(effect.kind);
            effect.armor_delta = round.armor - 1.;
        }
        if !speed.is_finite()
            || speed <= 0.
            || !dmg.is_finite()
            || (dmg <= 0. && effect.blast <= 0.)
        {
            crate::fire_log::event(self, "blocked=invalid_projectile");
            return Ok(false);
        }
        let p = self.world.sample(1.0);
        let origin = self
            .combat
            .grip
            .as_ref()
            .filter(|g| g.room == self.room && g.id == id)
            .map(|g| g.sample(1.))
            .unwrap_or(Point {
                x: p.x,
                y: p.y - self.world.height() * 0.7,
            });
        let pivot_y = origin.y;
        let aim = self.combat.aim_world.unwrap_or(Point {
            x: p.x + if self.combat.facing_left { -200. } else { 200. },
            y: pivot_y,
        });
        let dx = aim.x - origin.x;
        let dy = aim.y - pivot_y;
        let len = dx.hypot(dy);
        if !len.is_finite() || len < 0.001 {
            crate::fire_log::event(self, "blocked=invalid_aim");
            return Ok(false);
        }
        if !self.spend_attack()? {
            let reason = match self.logic.armory.borrow().active() {
                None => "blocked=no_active_weapon",
                Some(w) if w.hp <= 0. => "blocked=broken",
                Some(w) if w.loading > 0 => "blocked=reloading",
                Some(_) => "blocked=insufficient_ammo",
            };
            crate::fire_log::event(self, reason);
            return Ok(false);
        }
        self.refresh_panel(winit::keyboard::KeyCode::KeyL)?;

        let (nx, ny) = (dx / len, dy / len);
        self.combat.player_noise = self.combat.player_noise.max(noise);
        self.combat.lift_ticks = 8;
        self.combat.reload_pose = 0;
        let muzzle_x = origin.x + nx * 18.0;
        let muzzle_y = pivot_y + ny * 18.0;

        volley(
            &mut self.combat.bullets,
            pellets,
            spread,
            Bullet {
                faction: PLAYER_FACTION,
                effect: remains_import::AttackEffect { knock, ..effect },
                magic: false,
                room: self.room,
                // Trace from the grip so nearby cover stops the shot.
                x: origin.x,
                y: pivot_y,
                prev_x: muzzle_x,
                prev_y: muzzle_y,
                vx: nx * speed,
                vy: ny * speed,
                damage: dmg * self.combat.health.outgoing() * stats.damage * training,
                life: BULLET_LIFE,
                max_life: BULLET_LIFE,
            },
        );
        self.combat.fx.push(FlashFx {
            room: self.room,
            x: muzzle_x,
            y: muzzle_y,
            vx: 0.0,
            vy: 0.0,
            radius: 22.0,
            life: 4,
            max_life: 4,
            kind: 0,
        });
        self.combat.fx.push(FlashFx {
            room: self.room,
            x: muzzle_x + nx * 4.0,
            y: muzzle_y + ny * 4.0,
            vx: nx * 1.4,
            vy: ny * 0.6 - 0.9,
            radius: 16.0,
            life: 14,
            max_life: 14,
            kind: 3,
        });
        // Eject a spinning brass shell casing (mirrors Weapon.as emitShell).
        let eject_dir = if nx >= 0.0 { -1.0 } else { 1.0 };
        let r1 = self.combat.next_rand() - 0.5;
        let r2 = self.combat.next_rand() - 0.5;
        let breech_x = p.x + nx * 48.0;
        let breech_y = pivot_y + ny * 48.0 - 4.0;
        self.combat.push_particle(Particle {
            room: self.room,
            x: breech_x,
            y: breech_y,
            vx: eject_dir * (2.8 + r1 * 1.8),
            vy: -5.8 + r2 * 1.8,
            angle: (r1 * std::f64::consts::PI) as f32,
            spin: (eject_dir * (0.34 + r2.abs() * 0.25)) as f32,
            fragment: 0,
            scale: 1.,
            life: 240,
            kind: 0,
        });
        self.combat.fire_interval = interval.max(1);
        self.combat.cooldown = self.combat.fire_interval;
        Ok(true)
    }

    /// Melee hoof attack (`F`) or back-hoof kick (`Shift+F`, mirrors `WKick.as`:
    /// back kick flips strike direction, doubles damage, increases knockback and tile break).
    pub fn kick(&mut self, facing_left: bool, back_kick: bool) -> Result<bool> {
        if self.world.in_cover() || self.combat.kick_cooldown > 0 {
            return Ok(false);
        }
        use remains_import::player::Clip;
        self.combat.hoof_pose = Some(crate::animation::Pose {
            clip: if back_kick { Clip::Kick } else { Clip::Punch },
            left: facing_left,
            ..Default::default()
        });
        self.combat.kick_cooldown = if back_kick { 20 } else { 15 };
        Ok(true)
    }

    fn strike(
        &mut self,
        facing_left: bool,
        back_kick: bool,
        weapon: Option<(f64, f64, f64, f64)>,
    ) -> Result<bool> {
        let room = self.room;
        if !self.land.contains_key(&room) {
            return Ok(false);
        }
        let p = self.world.sample(1.0);
        let base_dir = if facing_left { -1.0 } else { 1.0 };
        let strike_dir = if back_kick { -base_dir } else { base_dir };
        let hoof = if back_kick { 24. } else { 12. };
        let (dmg, destruction, reach, knock) = weapon.unwrap_or((
            hoof,
            hoof,
            if back_kick { 74. } else { 62. },
            if back_kick { 10. } else { 5. },
        ));
        let dmg = dmg * self.combat.health.outgoing();
        let pivot = p.y - self.world.height() * 0.48;
        let (vx, vy) = if let (Some(_), Some(at)) = (weapon, self.combat.aim_world) {
            let len = (at.x - p.x).hypot(at.y - pivot).max(1.);
            (
                ((at.x - p.x).abs() / len).max(0.01) * strike_dir,
                (at.y - pivot) / len,
            )
        } else {
            (strike_dir, 0.)
        };
        // Project the moving grip onto the strike ray, keeping the wall check from the body.
        let reach = if weapon.is_some() {
            let extension = self
                .combat
                .grip
                .as_ref()
                .filter(|g| g.room == room)
                .map_or(66., |g| {
                    let grip = g.sample(1.);
                    ((grip.x - p.x) * vx + (grip.y - pivot) * vy).max(0.)
                });
            reach + extension
        } else {
            reach
        };
        let grid = &self.land[&room].grid;
        // The tip can extend past a thin wall. Stop at the first occupied cell.
        let contact = (1..=reach.ceil() as i32)
            .map(|i| i as f64)
            .find(|r| is_solid(grid, p.x + vx * r, pivot + vy * r));
        let distance = contact.unwrap_or(reach * 0.72);
        let sx = p.x + vx * distance;
        let sy = pivot + vy * distance;

        // Visual shockwave burst at hoof strike point.
        self.combat.fx.push(FlashFx {
            room,
            x: sx,
            y: sy,
            vx: strike_dir * 1.4,
            vy: -0.2,
            radius: if back_kick { 28.0 } else { 20.0 },
            life: if back_kick { 9 } else { 7 },
            max_life: if back_kick { 9 } else { 7 },
            kind: 2,
        });

        if contact.is_some() {
            self.combat
                .original_rooms
                .entry(room)
                .or_insert_with(|| self.land[&room].grid.clone());
            let grid = &mut self.land.get_mut(&room).unwrap().grid;
            if let TileHit::Destroyed(cell, material) = damage_tile_at(grid, sx, sy, destruction) {
                self.combat.room_dirty = true;
                self.combat.relight = true;
                self.tile_debris(cell, material);
            }
        }

        // Hit enemies within melee strike range.
        let mut hit_fx = Vec::new();
        let mut enemy_updates: Vec<(usize, f64, f64, f64, bool)> = Vec::new();
        for (idx, e) in self.combat.enemies.iter_mut().enumerate() {
            if e.dead || e.room != room || !opponents(PLAYER_FACTION, e.spec.faction) {
                continue;
            }
            let dx = e.x - p.x;
            let same_side = dx * strike_dir >= -12.0;
            let nearest = ((e.x - p.x) * vx + (e.y - e.spec.height * 0.5 - pivot) * vy)
                .clamp(0., contact.unwrap_or(reach));
            let hit = if weapon.is_some() {
                (p.x + vx * nearest - e.x).abs() <= e.spec.width * 0.5 + 15.
                    && (pivot + vy * nearest - e.y + e.spec.height * 0.5).abs()
                        <= e.spec.height * 0.5 + 15.
            } else {
                same_side
                    && dx.abs() <= contact.unwrap_or(reach) + e.spec.width * 0.5
                    && (e.y - p.y).abs() <= 68.
            };
            if hit {
                let kind = if weapon.is_some() { 1 } else { 2 };
                let next_hp = e.after_hit(
                    dmg,
                    remains_import::AttackEffect {
                        kind,
                        ..Default::default()
                    },
                    self.logic.random.roll(),
                );
                if next_hp == e.hp {
                    continue;
                }
                enemy_updates.push((
                    idx,
                    next_hp.max(0.),
                    e.x,
                    e.y - e.spec.height * 0.55,
                    next_hp <= 0.0,
                ));
            }
        }
        for (idx, next_hp, safe_x, hy, killed) in enemy_updates {
            let e = &mut self.combat.enemies[idx];
            let dealt = (e.hp - next_hp).max(0.).round() as u32;
            e.hp = next_hp;
            if !killed && knock > 0. {
                e.push(Point { x: vx, y: vy }, knock, self.logic.random.roll());
            }
            e.hit_flash = 7;
            if killed && !e.dead {
                e.die(0, false, false);
                self.combat.kills += 1;
            }
            hit_fx.push((safe_x, hy, dealt, killed));
        }
        for (hx, hy, dealt, killed) in hit_fx {
            if self.combat.dmg_nums.len() >= MAX_DMG_NUMS {
                self.combat.dmg_nums.remove(0);
            }
            self.combat.dmg_nums.push(DamageNumber {
                room,
                x: hx,
                y: hy - 18.0,
                vx: strike_dir * 0.45,
                vy: -2.6,
                amount: dealt,
                is_kill: killed,
                life: 36,
                max_life: 36,
            });
            self.combat.fx.push(FlashFx {
                room,
                x: hx,
                y: hy,
                vx: strike_dir * 0.8,
                vy: -0.4,
                radius: 26.0,
                life: 8,
                max_life: 8,
                kind: 1,
            });
        }

        Ok(true)
    }

    fn enemy_telekinesis(&mut self) {
        let Some((room, index, mut resistance)) = self.combat.lifted_by.take() else {
            return;
        };
        let Some(e) = self.combat.enemies.get_mut(index) else {
            return;
        };
        if room != self.room || room != e.room || e.dead || e.motion.stun > 0 || e.motion.active {
            return;
        }
        let strong = e.spawn.as_ref().is_some_and(|s| s.variant == "alicorn2");
        if self.world.resisting_lift() {
            resistance = resistance.saturating_sub(1);
        }
        if resistance <= 1 {
            e.tele_timer = if strong { -400 } else { -600 };
        } else if e.tele_timer >= 60 {
            self.world
                .throw_player(e.dir, if strong { 45. } else { 30. }, e.spec.damage);
            e.tele_timer = if strong { -400 } else { -600 };
        } else {
            self.world.lift_player(
                Point {
                    x: e.x + e.dir * 150.,
                    y: e.y - 40.,
                },
                strong,
            );
            self.combat.lifted_by = Some((room, index, resistance));
        }
    }

    pub(crate) fn recharge_weapon(&mut self) -> Result<()> {
        let charged = self
            .logic
            .armory
            .borrow_mut()
            .active_mut()
            .is_some_and(|w| w.tick_charge());
        if charged {
            self.logic.project_weapon()?;
            self.refresh_panel(winit::keyboard::KeyCode::KeyR)?;
        }
        Ok(())
    }

    pub fn tick_combat(&mut self) -> Result<()> {
        self.step_grip();
        let trap = self.world.take_trap_damage();
        if trap > 0. && self.combat.player_box_immunity == 0 {
            self.injure(trap, 0)?;
            self.combat.player_box_immunity = 30;
        }
        let damage = self.world.take_wall_damage();
        if damage > 0. {
            if self.logic.random.roll() < damage / self.max_hp() {
                self.world.stun_player(45);
            }
            self.injure(damage, 2)?;
        }
        self.combat.player_box_immunity = self.combat.player_box_immunity.saturating_sub(1);
        self.combat.lift_ticks = if self.combat.holstered {
            self.combat.lift_ticks.saturating_sub(1)
        } else {
            (self.combat.lift_ticks + 1).min(8)
        };
        self.combat.reload_pose = self.combat.reload_pose.saturating_sub(1);
        self.combat.hurt_ticks = self.combat.hurt_ticks.saturating_sub(1);
        self.combat.cooldown = self.combat.cooldown.saturating_sub(1);
        if self.combat.cooldown == 0 {
            self.tick_reload()?;
            self.recharge_weapon()?;
        }
        self.combat.kick_cooldown = self.combat.kick_cooldown.saturating_sub(1);
        // UnitPlayer.animate leaves the punch/kick timeline after 13 ticks.
        if let Some(pose) = &mut self.combat.hoof_pose {
            pose.index += 1;
            // WKick.actions hits at rapid - 8.
            if pose.index == 8 {
                let (left, back) = (pose.left, pose.clip == remains_import::player::Clip::Kick);
                self.strike(left, back, None)?;
            } else if pose.index >= 13 {
                self.combat.hoof_pose = None;
            }
        }
        for f in &mut self.combat.fx {
            f.life = f.life.saturating_sub(1);
            f.x += f.vx;
            f.y += f.vy;
            if f.kind == 3 || f.kind == 2 {
                f.radius += 0.9;
                f.vx *= 0.88;
                f.vy *= 0.92;
            }
        }
        self.combat.fx.retain(|f| f.life > 0);
        for n in &mut self.combat.dmg_nums {
            n.life = n.life.saturating_sub(1);
            n.x += n.vx;
            n.y += n.vy;
            n.vy *= 0.94;
        }
        self.combat.dmg_nums.retain(|n| n.life > 0);

        let room = self.room;
        if !self.land.contains_key(&room) {
            return Ok(());
        }
        let player = self.world.sample(1.0);
        let player_x = player.x;
        let height = self.world.height();
        let half_width = self.world.stats().width * 0.5;

        // Step physical particles (brass shells, blood droplets, wall chips) & stamp decals on landing.
        let mut new_decals: Vec<Decal> = Vec::new();
        {
            let grid_ro = &self.land[&room].grid;
            for pt in &mut self.combat.particles {
                pt.life = pt.life.saturating_sub(1);
                if pt.room != room {
                    continue;
                }
                if pt.kind == 4 {
                    pt.fragment += 1;
                    continue;
                }
                if matches!(pt.kind, 5 | 6) {
                    pt.x += pt.vx;
                    pt.y += pt.vy;
                    pt.vy += if pt.kind == 5 { -0.06 } else { 0.18 };
                    continue;
                }
                if matches!(pt.kind, 2 | 3) {
                    pt.x += pt.vx;
                    pt.y += pt.vy;
                    if pt.kind == 3 {
                        pt.vy += 0.7;
                    } else if pt.fragment == 30 {
                        pt.vx *= 0.92;
                        pt.vy *= 0.92;
                    } else {
                        pt.vy += 1.;
                    }
                    continue;
                }
                let prev_x = pt.x;
                let prev_y = pt.y;
                pt.vy += if pt.kind == 1 { 0.42 } else { 0.50 };
                let nx = pt.x + pt.vx;
                let ny = pt.y + pt.vy;
                if is_solid(grid_ro, nx, ny) {
                    if pt.kind == 1 {
                        // Blood droplet lands and leaves a persistent splatter/pool decal.
                        let is_floor = is_solid(grid_ro, prev_x, ny);
                        let seed = ((pt.x as i32 * 31 + pt.y as i32 * 17) & 0xff) as u8;
                        new_decals.push(Decal {
                            room,
                            x: if is_floor { prev_x } else { nx },
                            y: if is_floor {
                                (ny / 40.0).floor() * 40.0 + 1.5
                            } else {
                                ny
                            },
                            radius: if is_floor { 6.5 } else { 4.2 },
                            kind: if is_floor { 2 } else { 1 },
                            seed,
                        });
                        pt.life = 0;
                        continue;
                    }
                    // Brass shell / stone chip bounces on solid floor/wall.
                    if is_solid(grid_ro, prev_x, ny) {
                        pt.y = if pt.vy > 0.0 {
                            (ny / 40.0).floor() * 40.0 - 1.5
                        } else {
                            prev_y
                        };
                        pt.vy = -pt.vy * 0.42;
                        pt.vx *= 0.70;
                        pt.spin *= 0.62;
                        if pt.vy.abs() < 0.8 {
                            pt.vy = 0.0;
                            pt.spin = 0.0;
                        }
                    } else {
                        pt.vx = -pt.vx * 0.45;
                        pt.x = prev_x;
                    }
                } else {
                    pt.x = nx;
                    pt.y = ny;
                }
                pt.angle += pt.spin;
                if pt.kind == 1 && pt.vy.abs() > 0.1 {
                    pt.angle = pt.vy.atan2(pt.vx) as f32;
                }
            }
        }
        for d in new_decals {
            self.combat.push_decal(d);
        }
        self.combat.particles.retain(|pt| pt.life > 0);

        let mut incoming = Vec::new();
        let mut hits = Vec::new();
        let mut emit = None;
        let mut alarms = Vec::new();
        let grid = &self.land[&room].grid;
        let targets: Vec<_> = self
            .combat
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.dead && e.room == room)
            .map(|(index, e)| Target {
                index: Some(index),
                faction: e.spec.faction,
                feet: Point { x: e.x, y: e.y },
                size: Point {
                    x: e.spec.width,
                    y: e.spec.height,
                },
            })
            .collect();
        let player_target = Target {
            index: None,
            faction: PLAYER_FACTION,
            feet: player,
            size: Point {
                x: half_width * 2.,
                y: height,
            },
        };
        let covered = self.world.in_cover();
        let noise = self.combat.player_noise.max(pursuit::movement_noise(
            self.world.velocity(),
            self.world.support(),
            self.world.flying(),
        ));
        self.combat.player_noise = (noise - 20.).max(0.);
        self.combat.observation.tick();
        let sitting = height < self.world.stats().height;
        let mut embers = Vec::new();
        // Update patrolling enemies and their BlitAnim sheet row/frame.
        for (index, e) in self.combat.enemies.iter_mut().enumerate() {
            e.prev_x = e.x;
            e.recoil = e.recoil.saturating_sub(1);
            e.hit_flash = e.hit_flash.saturating_sub(1);
            if e.room != room {
                continue;
            }
            if e.dead {
                e.death_age = e.death_age.saturating_add(1);
                if e.death == Death::Normal {
                    e.anim_frame =
                        (e.anim_frame + 1.).min(e.spec.sheet.death.1.saturating_sub(1) as f32);
                } else if (11..=DISSOLVE_TICKS).contains(&e.death_age) {
                    let mut rand = || CombatState::random(&mut self.combat.fx_rng);
                    if e.spec.mass >= 0.25 || rand() < e.spec.mass * 4. {
                        embers.push(Particle {
                            room,
                            x: e.x + (rand() - 0.5) * e.spec.width,
                            y: e.y - rand() * e.spec.height,
                            vx: rand() - 0.5,
                            vy: -rand() * 1.5,
                            scale: 1.,
                            angle: 0.,
                            spin: 0.,
                            life: 15,
                            fragment: 0,
                            kind: if e.death == Death::Burn { 5 } else { 6 },
                        });
                    }
                }
                continue;
            }
            e.box_immunity = e.box_immunity.saturating_sub(1);
            let start = Point { x: e.x, y: e.y };
            e.motion.gravity = Some(crate::session::gravity_at(
                &self.land[&room],
                self.route.states.get(&room).map(Vec::as_slice),
                start,
                e.spec.height,
            ));
            let held = self.combat.powers.held == Some(crate::powers::Held::Enemy(room, index));
            if e.motion.active || e.motion.stun > 0 || held {
                if let Some(r) = &mut e.raider {
                    r.cancel();
                }
                e.motion.stun = e.motion.stun.saturating_sub(1);
                if !e.fixed {
                    let mut pos = Point { x: e.x, y: e.y };
                    let damage = e.motion.step(
                        &self.land[&room].grid,
                        &mut pos,
                        Point {
                            x: e.spec.width,
                            y: e.spec.height,
                        },
                        e.flying,
                        held,
                        e.spec.wall_damage,
                    );
                    e.x = pos.x;
                    e.y = pos.y;
                    e.patrol_min = e.patrol_min.min(e.x);
                    e.patrol_max = e.patrol_max.max(e.x);
                    if damage > 0. {
                        if self.logic.random.roll() < damage / e.max_hp {
                            e.motion.stun = 45;
                        }
                        hits.push(EnemyHit {
                            index,
                            damage,
                            at: pos,
                            impulse: Point::default(),
                            effect: remains_import::AttackEffect {
                                kind: 2,
                                ..Default::default()
                            },
                            player_credit: true,
                        });
                    }
                }
                e.stride(0, 1., 0.);
                continue;
            }
            let origin_y = e.y - e.spec.height * 0.55;
            let sight = if e.spec.sight > 0. {
                e.spec.sight
            } else {
                500.
            };
            let sight = sight * e.spec.vision.unwrap_or(1.);
            let mut target = visible_target(
                grid,
                Point {
                    x: e.x,
                    y: origin_y,
                },
                index,
                e.spec.faction,
                sight,
                covered,
                std::iter::once(player_target)
                    .chain(targets.iter().copied())
                    .filter(|candidate| {
                        let dx = candidate.feet.x - e.x;
                        !e.spec.forward_only
                            || e.last_target.is_some()
                            || dx * e.dir >= 0.
                            || dx.hypot(candidate.center().y - origin_y) <= 80.
                    }),
            );
            if opponents(e.spec.faction, PLAYER_FACTION) {
                let heard = e.hearing(player_target.center(), noise);
                let meter = &mut self.combat.observation;
                let detected = heard > 0. && meter.add(heard, -1000., covered, sitting);
                if target.is_some_and(|t| t.index.is_none()) {
                    let near = (player.x - e.x).hypot(player_target.center().y - origin_y) < 80.;
                    if !meter.add(
                        if near { 20. } else { 4. },
                        e.spec.observation,
                        covered,
                        sitting,
                    ) {
                        target = None;
                    }
                } else if target.is_none() && detected && e.last_target.is_none() {
                    let offset = || (self.logic.random.roll() - 0.5) * 200.;
                    e.last_target = Some((
                        Point {
                            x: player.x + offset(),
                            y: player.y + offset(),
                        },
                        SEARCH_TICKS,
                    ));
                }
            }
            let target_is_player = target.is_some_and(|target| target.index.is_none());
            let fly_frame = e.anim_frame;
            let alicorn = e.spawn.as_ref().is_some_and(|s| s.kind == "alicorn");
            if alicorn {
                e.tele_timer += 1;
                if e.tele_timer >= 70 {
                    e.tele_timer = -100;
                }
            }
            let ground = e.ground_kind();
            let controlled = ground.is_some();
            if let Some(target) = target {
                let center = target.center();
                let dx = center.x - e.x;
                let dy = center.y - origin_y;
                let distance = dx.hypot(dy);
                e.last_target = Some((target.feet, SEARCH_TICKS));
                if target_is_player && alicorn && e.tele_timer == 0 {
                    if self.combat.lifted_by.is_none() && self.logic.random.roll() < 0.25 {
                        let strong = e.spawn.as_ref().is_some_and(|s| s.variant == "alicorn2");
                        let resistance = [90, 60, 40, 30, 20, 10]
                            [self.combat.powers.mastery("tele").min(5) as usize];
                        self.combat.lifted_by = Some((
                            room,
                            index,
                            if strong { resistance } else { resistance / 2 },
                        ));
                    } else {
                        e.tele_timer = -50 - (self.logic.random.roll() * 100.) as i16;
                    }
                }
                // Unit.setCel refreshes World.battleNoOut while the player is visible.
                if target_is_player {
                    self.logic
                        .rt
                        .set(self.logic.world.clone(), "t_battle", 120.into())?;
                }
                if target_is_player && !e.alerted {
                    e.alerted = true;
                    if let Some(spawn) = &e.spawn
                        && spawn.actions.iter().any(|a| a.event == "alarm")
                    {
                        alarms.push(spawn.actions.clone());
                        continue;
                    }
                }
                if !controlled {
                    e.dir = if dx >= 0. { 1. } else { -1. };
                }
                let speed = if e.spec.run > 0. {
                    e.spec.run
                } else {
                    e.spec.speed
                };
                if e.fixed && !e.ranged {
                    e.shot_delay = e.shot_delay.saturating_sub(1);
                    if e.shot_delay == 0 {
                        emit = Some((e.x, e.y, e.spawn.as_ref().unwrap().index));
                        e.shot_delay = 100;
                    }
                }
                if !e.ranged {
                    let mut close = dx.abs() <= (target.size.x + e.spec.width) * 0.5 + 8.
                        && e.y >= target.feet.y - target.size.y
                        && e.y - e.spec.height <= target.feet.y;
                    if !e.fixed {
                        e.shot_delay = e.shot_delay.saturating_sub(1);
                    }
                    let hit = if let Some(r) = &mut e.raider {
                        close = r.in_range(dx, dy, e.spec.width, target);
                        if r.swing.is_none() && dx.abs() > 0.01 {
                            e.dir = dx.signum();
                        }
                        r.strike(
                            target,
                            dx,
                            close,
                            e.dir,
                            e.interval,
                            &mut e.shot_delay,
                            &mut e.recoil,
                        )
                    } else {
                        close && e.shot_delay == 0
                    };
                    if close && !e.fixed {
                        if hit {
                            if let Some(index) = target.index {
                                hits.push(EnemyHit {
                                    index,
                                    damage: e.spec.damage,
                                    at: center,
                                    impulse: Point {
                                        x: e.dir * e.spec.attack.knock,
                                        y: 0.,
                                    },
                                    effect: e.spec.attack,
                                    player_credit: e.spec.faction == PLAYER_FACTION,
                                });
                            } else {
                                incoming.push((
                                    player_x,
                                    e.spec.damage,
                                    e.spec.attack,
                                    Point { x: dx, y: dy },
                                ));
                            }
                            if e.raider.is_none() {
                                e.shot_delay = 32;
                                e.recoil = 5;
                            }
                        }
                        if !controlled {
                            e.stride(0, 1., 0.);
                        }
                    } else if !controlled && !e.fixed && !e.stationary {
                        let step = if e.flying {
                            speed * dx / distance.max(1.)
                        } else {
                            e.dir * speed
                        };
                        e.x += step;
                        if e.flying {
                            e.y += speed * dy / distance.max(1.);
                        }
                        e.stride(
                            2,
                            if e.spawn.as_ref().is_some_and(|s| s.kind == "raider") {
                                8.
                            } else {
                                e.spec.sheet.walk.1.max(1) as f32
                            },
                            1.,
                        );
                    }
                } else {
                    let mut aim = center;
                    if let Some(r) = &mut e.raider {
                        aim = r.track(target, e.ground.speed.abs() > 0.5);
                        r.aim = (aim.y - origin_y).atan2((aim.x - e.x).abs());
                        r.stance(
                            e.stationary
                                || (distance <= e.shot_range && e.ground.speed.abs() < 0.5),
                            e.stationary,
                            || self.logic.random.roll(),
                        );
                    }
                    // Ground control still closes the distance while a gunner fires.
                    if distance > e.shot_range
                        && !e.stationary
                        && !e.fixed
                        && e.raider.as_ref().is_none_or(|r| r.throws > 0)
                    {
                        if !controlled {
                            e.x += speed * dx / distance.max(1.);
                        }
                        if e.flying {
                            e.y += speed * dy / distance.max(1.);
                        }
                        if !controlled {
                            e.stride(2, 8., 1.);
                        }
                    } else {
                        if !controlled {
                            e.stride(0, 1., 0.);
                        }
                        e.shot_delay = e.shot_delay.saturating_sub(1);
                        let ready = e
                            .raider
                            .as_mut()
                            .is_none_or(|r| r.fire_window(|| self.logic.random.roll()));
                        if ready
                            && e.shot_delay == 0
                            && (e.shot_chance >= 1. || self.logic.random.roll() < e.shot_chance)
                        {
                            e.shot_delay = e.interval;
                            if e.magazine > 0 {
                                e.burst_left -= 1;
                                if e.burst_left == 0 {
                                    e.shot_delay = e.interval.max(e.reload);
                                    e.burst_left = e.magazine;
                                }
                            }
                            e.recoil = 5;
                            let mut life = BULLET_LIFE;
                            let mut speed = e.shot_speed;
                            let (nx, ny) = if let Some(r) = &e.raider {
                                let mut angle = (aim.y - origin_y).atan2(aim.x - e.x)
                                    + r.error(e.spread, self.logic.random.roll());
                                if e.spec.attack.fuse > 0 {
                                    life = e.spec.attack.fuse;
                                    speed = speed.min((distance - dy) / 10.);
                                    angle -= dx / (speed + 0.0001) / 100.;
                                    e.shot_delay = e.shot_delay.max(life);
                                }
                                (angle.cos(), angle.sin())
                            } else if distance < 1. {
                                (e.dir, 0.)
                            } else {
                                (dx / distance, dy / distance)
                            };
                            volley(
                                &mut self.combat.bullets,
                                e.pellets,
                                e.spread,
                                Bullet {
                                    faction: e.spec.faction,
                                    effect: e.spec.attack,
                                    magic: false,
                                    room,
                                    x: e.x,
                                    y: origin_y,
                                    prev_x: e.x,
                                    prev_y: origin_y,
                                    vx: nx * speed,
                                    vy: ny * speed,
                                    damage: e.spec.damage,
                                    life,
                                    max_life: life,
                                },
                            );
                            if let Some(r) = &mut e.raider
                                && r.throws > 0
                            {
                                r.throws -= 1;
                                if r.throws == 0 {
                                    e.ranged = false;
                                    e.interval = 32;
                                    e.spec.attack = Default::default();
                                    e.spec.damage = r.body_damage;
                                    r.sprite = 0;
                                    r.reach = 8.;
                                }
                            } else {
                                let muzzle = if e.raider.is_some() { 45. } else { 24. };
                                self.combat.fx.push(FlashFx {
                                    room,
                                    x: e.x + nx * muzzle,
                                    y: origin_y + ny * muzzle,
                                    vx: 0.,
                                    vy: 0.,
                                    radius: 18.,
                                    life: 4,
                                    max_life: 4,
                                    kind: 0,
                                });
                            }
                        }
                    }
                }
            } else {
                if let Some(r) = &mut e.raider {
                    r.cancel();
                }
                e.shot_delay = e.shot_delay.max(15);
                if controlled {
                    e.last_target = e.last_target.and_then(|(at, ticks)| {
                        (ticks > 1 && (at.x - e.x).hypot(at.y - e.y) >= 12.)
                            .then(|| (at, ticks - 1))
                    });
                } else if let Some((at, ticks)) = e.last_target {
                    let dx = at.x - e.x;
                    let dy = if e.flying { at.y - e.y } else { 0. };
                    let distance = dx.hypot(dy);
                    if ticks <= 1 || distance < 12. {
                        e.last_target = None;
                    } else {
                        e.last_target = Some((at, ticks - 1));
                        e.dir = dx.signum();
                        if !e.fixed && !e.stationary {
                            let step = e.spec.speed.min(distance) / distance;
                            e.x += dx * step;
                            e.y += dy * step;
                        }
                    }
                } else if !e.fixed && !e.stationary && !e.flying {
                    let next = e.x + e.dir * e.spec.speed.min(2.5);
                    if next < e.patrol_min || next > e.patrol_max {
                        e.dir = -e.dir;
                    }
                    e.x += e.dir * e.spec.speed.min(2.5);
                }
                if !controlled && e.x == e.prev_x {
                    e.stride(0, 1., 0.);
                } else if !controlled {
                    e.stride(
                        1,
                        if e.spawn.as_ref().is_none_or(|s| s.kind == "raider") {
                            17.
                        } else if e.spec.sheet.walk.1 > 0 {
                            e.spec.sheet.walk.1 as f32
                        } else {
                            17.
                        },
                        0.6,
                    );
                }
            }
            if alicorn {
                e.anim_frame = (fly_frame + 1.) % 14.;
            }
            if !e.fixed {
                // AI chooses a displacement. Resolve it once, using the same geometry as knockback.
                e.motion.drive = Point {
                    x: e.x - start.x,
                    y: e.y - start.y,
                };
                if let Some(kind) = ground {
                    e.control_ground(grid, start, kind, target, || self.logic.random.roll());
                } else {
                    e.advance(grid, start);
                }
                e.patrol_min = e.patrol_min.min(e.x);
                e.patrol_max = e.patrol_max.max(e.x);
            }
        }

        for e in &mut self.combat.enemies {
            if e.room == room
                && !e.dead
                && let Some((slot, dy)) = e.motion.impact.take()
            {
                self.objects
                    .get_mut(&room)
                    .unwrap()
                    .impact(slot, dy, e.spec.mass);
            }
        }
        for (index, e) in self.combat.enemies.iter_mut().enumerate() {
            let hit = std::mem::take(&mut e.motion.trap_hit);
            if hit > 0.
                && !e.dead
                && e.room == room
                && e.box_immunity == 0
                && !e.fixed
                && !e.spec.ignores_traps
            {
                e.box_immunity = 20;
                hits.push(EnemyHit {
                    index,
                    damage: hit * e.spec.mass,
                    at: Point { x: e.x, y: e.y },
                    impulse: Point::default(),
                    effect: remains_import::AttackEffect {
                        kind: 0,
                        ..Default::default()
                    },
                    player_credit: false,
                });
            }
        }
        for ember in embers {
            self.combat.push_particle(ember);
        }
        self.enemy_telekinesis();
        let mut box_damage = 0.;
        let thrown = self.combat.powers.thrown.take();
        for (i, b) in self
            .objects
            .get_mut(&room)
            .unwrap()
            .bodies
            .iter_mut()
            .enumerate()
        {
            if b.disabled || b.spec.fixed || b.motion == remains_sim::objects::CrateMotion::Held {
                continue;
            }
            let life = thrown
                .filter(|(r, k, _)| *r == room && *k == i)
                .map_or(0, |v| v.2);
            let speed = b.speed.x.hypot(b.speed.y);
            let mut struck = false;
            if speed * speed >= 50. {
                if life == 0
                    && self.combat.player_box_immunity == 0
                    && (player.x - b.pos.x).abs() <= half_width + b.spec.width * 0.5
                    && player.y >= b.pos.y - b.spec.height
                    && player.y - height <= b.pos.y
                {
                    box_damage = self.world.hit_by_box(&mut b.speed, b.spec.mass);
                    self.combat.player_box_immunity = 20;
                }
                for (index, e) in self.combat.enemies.iter_mut().enumerate() {
                    if e.dead
                        || e.room != room
                        || e.box_immunity > 0
                        || (e.x - b.pos.x).abs() > (e.spec.width + b.spec.width) * 0.5
                        || e.y < b.pos.y - b.spec.height
                        || e.y - e.spec.height > b.pos.y
                    {
                        continue;
                    }
                    if life > 20 {
                        e.box_immunity = 12;
                        continue;
                    }
                    let damage = remains_sim::impulse::box_impact(
                        &mut b.speed,
                        b.spec.mass,
                        &mut e.motion.velocity,
                        e.spec.mass,
                        e.spec.knocked.unwrap_or(1.),
                        e.fixed,
                    );
                    if damage > 0. {
                        e.motion.active |= !e.fixed;
                        e.box_immunity = 20;
                        hits.push(EnemyHit {
                            index,
                            damage,
                            at: b.pos,
                            impulse: Point::default(),
                            effect: remains_import::AttackEffect {
                                kind: 2,
                                ..Default::default()
                            },
                            player_credit: true,
                        });
                        struck = true;
                    }
                }
            }
            if life > 1 && !struck && speed > 4. {
                self.combat.powers.thrown = Some((room, i, life - 1));
            }
        }
        if box_damage > 0. {
            self.injure(box_damage, 2)?;
        }
        // Keep the distance per collision sample small even for fast rounds.
        let mut impacts = Vec::new();
        let mut sparks = Vec::new();
        let mut destroyed = Vec::new();
        if !self.combat.bullets.is_empty() {
            self.combat
                .original_rooms
                .entry(room)
                .or_insert_with(|| self.land[&room].grid.clone());
        }
        let mut switches = Vec::new();
        if !self.combat.bullets.is_empty() {
            for (i, d) in self.land[&room].grid.1.devices.iter().enumerate() {
                let state = &self.route.states[&room][i];
                if d.shot_target && !state.disabled && !state.broken {
                    switches.push((i, self.device_position(i).1));
                }
            }
        }
        let mut pressed = Vec::new();
        let grid_mut = &mut self.land.get_mut(&room).unwrap().grid;
        for b in &mut self.combat.bullets {
            if b.room != room || b.life == 0 {
                b.life = 0;
                continue;
            }
            if b.effect.proximity > 0. && b.life == 1 {
                let triggered = self.combat.enemies.iter().any(|e| {
                    !e.dead
                        && e.room == room
                        && opponents(b.faction, e.spec.faction)
                        && (e.x - b.x).hypot(e.y - e.spec.height * 0.5 - b.y) <= b.effect.proximity
                });
                if !triggered {
                    b.life = 2;
                }
            }
            b.vy += b.effect.gravity;
            b.prev_x = b.x;
            b.prev_y = b.y;
            let mut stopped = false;
            let samples = (b.vx.hypot(b.vy) / 8.).ceil().clamp(1., 512.) as u32;
            for _ in 0..samples {
                let (old_x, old_y) = (b.x, b.y);
                b.x += b.vx / f64::from(samples);
                b.y += b.vy / f64::from(samples);
                if is_solid(grid_mut, b.x, b.y)
                    && !grid_mut.1.devices.iter().any(|d| {
                        d.id == "grate"
                            && crate::route::overlaps(d, Point { x: b.x, y: b.y }, 0., 0.)
                    })
                {
                    if b.effect.fuse > 0 && !b.effect.on_contact {
                        if b.effect.sticky || b.effect.proximity > 0. {
                            b.vx = 0.;
                            b.vy = 0.;
                            b.effect.gravity = 0.;
                        } else if is_solid(grid_mut, b.x, old_y) {
                            b.vx *= -0.5;
                        } else {
                            b.vy *= -0.45;
                            b.vx *= 0.8;
                        }
                        b.x = old_x;
                        b.y = old_y;
                        break;
                    }
                    if (0.0..(WIDTH * 40) as f64).contains(&b.x)
                        && (0.0..(HEIGHT * 40) as f64).contains(&b.y)
                    {
                        let tile = grid_mut.0[b.y as usize / 40 * WIDTH + b.x as usize / 40];
                        sparks.push((b.clone(), tile.material));
                    }
                    let hit = damage_tile_at(
                        grid_mut,
                        b.x,
                        b.y,
                        b.effect.destruction.unwrap_or(b.damage),
                    );
                    let broke = matches!(hit, TileHit::Destroyed(..));
                    if let TileHit::Destroyed(cell, material) = hit {
                        destroyed.push((cell, material));
                    }
                    impacts.push((b.x, b.y, broke));
                    stopped = true;
                    break;
                }
                if b.effect.fuse > 0 && !b.effect.on_contact {
                    continue;
                }
                if let Some(&(i, _)) = switches.iter().find(|(_, center)| {
                    (b.x - center.x).abs() <= 20. && (b.y - center.y).abs() <= 20.
                }) {
                    pressed.push(i);
                    impacts.push((b.x, b.y, false));
                    stopped = true;
                    break;
                }
                if opponents(b.faction, PLAYER_FACTION)
                    && (b.x - player_x).abs() <= half_width
                    && (player.y - height..=player.y).contains(&b.y)
                {
                    incoming.push((b.x, b.damage, b.effect, Point { x: b.vx, y: b.vy }));
                    stopped = true;
                    break;
                }
                if let Some(idx) = self.combat.enemies.iter().position(|e| {
                    !e.dead
                        && e.room == room
                        && opponents(b.faction, e.spec.faction)
                        && b.x >= e.x - e.spec.width * 0.5
                        && b.x <= e.x + e.spec.width * 0.5
                        && b.y >= e.y - e.spec.height
                        && b.y <= e.y
                }) {
                    let len = b.vx.hypot(b.vy).max(0.001);
                    hits.push(EnemyHit {
                        index: idx,
                        damage: b.damage,
                        at: Point { x: b.x, y: b.y },
                        impulse: Point {
                            x: b.vx / len * b.effect.knock,
                            y: b.vy / len * b.effect.knock,
                        },
                        effect: b.effect,
                        player_credit: b.faction == PLAYER_FACTION,
                    });
                    stopped = true;
                    break;
                }
            }
            if (stopped || b.life == 1) && b.effect.blast > 0. && b.effect.radius > 0. {
                let center = Point { x: b.x, y: b.y };
                let splash = |at: Point| {
                    let delta = Point {
                        x: at.x - center.x,
                        y: at.y - center.y,
                    };
                    let distance = delta.x.hypot(delta.y);
                    if distance >= b.effect.radius
                        || !crate::route::line_clear(grid_mut, center, at, None)
                    {
                        return None;
                    }
                    let ratio = 1. - distance / b.effect.radius;
                    let force = b.effect.knock * ratio / distance.max(1.);
                    Some((
                        b.effect.blast * ratio,
                        Point {
                            x: delta.x * force,
                            y: delta.y * force,
                        },
                    ))
                };
                for (index, enemy) in self.combat.enemies.iter().enumerate() {
                    if enemy.dead || enemy.room != room || !opponents(b.faction, enemy.spec.faction)
                    {
                        continue;
                    }
                    let at = Point {
                        x: enemy.x,
                        y: enemy.y - enemy.spec.height * 0.5,
                    };
                    if let Some((damage, impulse)) = splash(at) {
                        hits.push(EnemyHit {
                            index,
                            damage,
                            at,
                            impulse,
                            effect: b.effect,
                            player_credit: b.faction == PLAYER_FACTION,
                        });
                    }
                }
                if let Some((damage, dir)) = splash(player_target.center()) {
                    let effect = remains_import::AttackEffect {
                        knock: dir.x.hypot(dir.y),
                        ..b.effect
                    };
                    incoming.push((b.x, damage, effect, dir));
                }
                if let Some(power) = b.effect.destruction.filter(|p| *p > 0.) {
                    let r = b.effect.radius;
                    let range = |center: f64, limit: usize| {
                        ((center - r) / 40.) as usize
                            ..=(((center + r) / 40.) as usize).min(limit - 1)
                    };
                    for y in range(b.y, HEIGHT) {
                        for x in range(b.x, WIDTH) {
                            let (tx, ty) = (x as f64 * 40. + 20., y as f64 * 40. + 20.);
                            let falloff = 1. - (tx - b.x).hypot(ty - b.y) / r;
                            if falloff > 0.
                                && let TileHit::Destroyed(cell, material) =
                                    damage_tile_at(grid_mut, tx, ty, power * falloff)
                            {
                                destroyed.push((cell, material));
                            }
                        }
                    }
                }
                self.combat.fx.push(FlashFx {
                    room,
                    x: b.x,
                    y: b.y,
                    vx: 0.,
                    vy: 0.,
                    radius: b.effect.radius,
                    life: 9,
                    max_life: 9,
                    kind: 2,
                });
            }
            b.life = if stopped { 0 } else { b.life.saturating_sub(1) };
        }
        if !destroyed.is_empty() {
            self.combat.room_dirty = true;
            self.combat.relight = true;
            for (cell, material) in destroyed {
                self.tile_debris(cell, material);
            }
        }
        self.combat.bullets.retain(|b| b.life > 0);
        for i in pressed {
            self.hit_switch(i)?;
        }

        for (bullet, material) in sparks {
            self.combat.wall_sparks(&bullet, material);
        }
        for (x, y, broke) in impacts {
            self.combat.fx.push(FlashFx {
                room,
                x,
                y,
                vx: 0.0,
                vy: -0.45,
                radius: if broke { 24.0 } else { 11.0 },
                life: if broke { 12 } else { 8 },
                max_life: if broke { 12 } else { 8 },
                kind: 2,
            });
            if !broke {
                let seed = ((x as i32 * 53 + y as i32 * 29) & 0xff) as u8;
                let r = self.combat.next_rand();
                self.combat.push_decal(Decal {
                    room,
                    x,
                    y,
                    radius: (4.2 + r * 2.2) as f32,
                    kind: 0,
                    seed,
                });
            }
        }

        let mut hit_fx_queue = Vec::new();
        for EnemyHit {
            index: idx,
            damage: dmg,
            at: Point { x: hx, y: hy },
            impulse,
            effect,
            player_credit,
        } in hits
        {
            let e = &mut self.combat.enemies[idx];
            if e.dead {
                continue;
            }
            let before_hp = e.hp;
            let remaining = e.after_hit(dmg, effect, self.logic.random.roll());
            e.hp = remaining.max(0.);
            if before_hp == e.hp {
                continue;
            }
            let dealt = (before_hp - e.hp).round().max(1.0) as u32;
            e.hit_flash = 6;
            let knock = impulse.x;
            let force = impulse.x.hypot(impulse.y);
            if force > 0. && e.hp > 0. {
                e.push(impulse, force, self.logic.random.roll());
            }
            let killed = e.hp <= 0.0;
            if killed {
                let c = &self.logic.rt;
                let world = self.logic.world.clone();
                if c.num(c.get(world.clone(), "t_battle")?) > 30. {
                    c.set(world, "t_battle", 30.into())?;
                }
                let overkill = remaining <= -3. * e.max_hp;
                let burn = effect.kind == 5
                    && !overkill
                    && !e.spec.no_corpse
                    && self.logic.random.roll() < 0.5;
                e.die(effect.kind, overkill, burn);
                e.player_credit = player_credit;
                if player_credit {
                    self.combat.kills += 1;
                }
            }
            self.combat.fx.push(FlashFx {
                room,
                x: hx,
                y: hy,
                vx: knock * 0.14,
                vy: -0.35,
                radius: 24.0,
                life: 7,
                max_life: 7,
                kind: 1,
            });
            hit_fx_queue.push((hx, hy, knock.signum(), dealt, killed, e.death));
        }

        for (hx, hy, dir_sign, dealt, killed, death) in hit_fx_queue {
            let drift = (self.combat.next_rand() - 0.5) * 1.1;
            if self.combat.dmg_nums.len() >= MAX_DMG_NUMS {
                self.combat.dmg_nums.remove(0);
            }
            self.combat.dmg_nums.push(DamageNumber {
                room,
                x: hx + drift * 10.0,
                y: hy - 22.0,
                vx: drift * 0.55,
                vy: -2.4,
                amount: dealt,
                is_kill: killed,
                life: 36,
                max_life: 36,
            });
            if death != Death::Normal {
                continue;
            }
            let drops = if killed { 16 } else { 7 };
            for _ in 0..drops {
                let spread = (self.combat.next_rand() - 0.5) * 1.5;
                let spd = 2.0 + self.combat.next_rand() * if killed { 5.2 } else { 3.8 };
                let vx_scale = 0.65 + self.combat.next_rand() * 0.55;
                self.combat.push_particle(Particle {
                    room,
                    x: hx,
                    y: hy,
                    vx: dir_sign * spd * vx_scale,
                    vy: -2.2 + spread * 2.8,
                    angle: 0.0,
                    spin: 0.0,
                    fragment: 0,
                    scale: 1.,
                    life: 75,
                    kind: 1,
                });
            }
        }
        for actions in alarms {
            self.run_actions(None, &actions, "alarm")?;
        }
        if let Some((x, y, index)) = emit {
            self.emit_bloat(x, y, index)?;
        }
        for (x, raw, effect, direction) in incoming {
            let c = &self.logic.rt;
            let mut damage = raw;
            if let Some((_, armor)) = &self.inventory.armor {
                let defense = c.num(c.get(self.logic.player.clone(), "armor")?).max(0.);
                damage = (damage - defense).max(damage * 0.2);
                if !c.truth(c.get(armor.clone(), "und")?) {
                    let hp = c.num(c.get(armor.clone(), "hp")?);
                    c.set(armor.clone(), "hp", (hp - raw).max(0.).into())?;
                }
                c.call(armor.clone(), "setArmor", vec![])?;
            }
            if effect.chance > 0. && self.logic.random.roll() < effect.chance {
                if effect.cut > 0. && self.combat.health.cut == 0. {
                    self.route
                        .inform(self.help_text(self.label("info.cut", "info.cut")));
                }
                if effect.poison > 0. && self.combat.health.poison == 0. {
                    self.route
                        .inform(self.help_text(self.label("info.poison", "info.poison")));
                }
                self.combat.health.cut += effect.cut;
                self.combat.health.poison += effect.poison;
            }
            let dealt = self.injure(damage, effect.kind)?;
            if dealt > 0. && effect.knock > 0. {
                self.world
                    .knock_back(direction, effect.knock, self.logic.random.roll());
            }
            self.combat.dmg_nums.push(DamageNumber {
                room,
                x,
                y: player.y - height,
                vx: 0.,
                vy: -2.4,
                amount: dealt.ceil() as u32,
                is_kill: self.combat.player_hp <= 0.,
                life: 36,
                max_life: 36,
            });
        }
        for i in 0..self.combat.enemies.len() {
            let e = &self.combat.enemies[i];
            if e.room == room && e.dead && !e.loot_dropped {
                let (x, y) = (e.x, e.y);
                let xp = if e.player_credit && e.spec.faction != PLAYER_FACTION {
                    e.spec.xp
                } else {
                    0.
                };
                if let Some(spawn) = e.spawn.clone() {
                    self.encounter_loot(&spawn, x, y)?;
                    self.run_actions(None, &spawn.actions, "")?;
                    self.run_actions(None, &spawn.actions, "die")?;
                } else {
                    self.raider_loot(x, y)?;
                }
                self.combat.enemies[i].loot_dropped = true;
                self.reward(xp)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn check_pursuit(mut enemy: Enemy, materials: &remains_import::Materials) {
    let mut grid = Grid::default();
    for tile in &mut grid.0[10 * WIDTH..11 * WIDTH] {
        tile.phis = 1;
    }
    enemy.x = 160.;
    enemy.y = 400.;
    enemy.check_ladder_chase(&grid, materials);
    enemy.spec.jump = Some(10.);
    enemy.spec.ear = Some(0.5);
    enemy.motion.support = remains_sim::Support::Solid;
    let source = Point { x: 250., y: 390. };
    assert!(enemy.hearing(source, 200.) > 0.);
    assert_eq!(enemy.hearing(source, 100.), 0.);
    enemy.last_target = Some((source, SEARCH_TICKS));
    let step = |e: &mut Enemy, grid: &Grid| {
        e.motion.drive = Point { x: 4., y: 0. };
        e.advance(grid, Point { x: e.x, y: e.y });
    };
    grid.0[9 * WIDTH + 5].phis = 1;
    for _ in 0..36 {
        step(&mut enemy, &grid);
    }
    assert!(enemy.x > 240., "ledge {enemy:?}");
    for row in 0..10 {
        grid.0[row * WIDTH + 8].phis = 1;
    }
    for _ in 0..30 {
        step(&mut enemy, &grid);
        assert!(enemy.x + enemy.spec.width * 0.5 <= 320.);
    }
    for row in 0..10 {
        grid.0[row * WIDTH + 8].phis = 0;
    }
    for _ in 0..50 {
        step(&mut enemy, &grid);
    }
    assert!(enemy.x > 320.);
    enemy.die(0, false, false);
    assert!(enemy.vanished());
    enemy.die(5, true, false);
    assert_eq!(enemy.death, Death::Burn);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pack_keeps_checkpoint_offset_with_empty_ground() {
        let combat = CombatState::default();
        let cp = Point { x: 960., y: 639. };
        let words = combat.pack(
            (0, 0),
            false,
            WeaponPose::default(),
            std::iter::empty(),
            &[],
            &[(cp, u32::from(crate::route::CP_OPEN_FRAME))],
        );
        assert_eq!(words.len(), crate::hud::COMBAT_SIZE);
        let at = crate::hud::COMBAT_SIZE - 1 - crate::hud::MAX_CHECKPOINTS * 4;
        assert_eq!(words[at], 1);
        assert_eq!(words[at + 1], (960f32).to_bits());
        assert_eq!(words[at + 2], (639f32).to_bits());
        assert_eq!(words[at + 3], u32::from(crate::route::CP_OPEN_FRAME));
    }
    #[test]
    fn faction_targets_respect_cover_and_walls() {
        let grid = &mut Grid::default();
        let eye = Point { x: 100., y: 100. };
        let candidate = |index, faction, x| Target {
            index,
            faction,
            feet: Point { x, y: 120. },
            size: Point { x: 40., y: 40. },
        };
        let player = candidate(None, PLAYER_FACTION, 300.);
        let teammate = candidate(Some(2), 2, 135.);
        let rival = candidate(Some(3), 1, 170.);
        let candidates = [player, teammate, rival];
        assert_eq!(
            visible_target(grid, eye, 0, 2, 300., false, candidates.into_iter())
                .unwrap()
                .index,
            Some(3)
        );
        assert!(
            visible_target(grid, eye, 0, 2, 300., true, [player, teammate].into_iter()).is_none()
        );
        grid.0[2 * WIDTH + 3].phis = 1;
        assert!(visible_target(grid, eye, 0, 2, 300., false, candidates.into_iter()).is_none());
        assert!(!opponents(PLAYER_FACTION, PLAYER_FACTION));
        assert!(!opponents(2, 2));
        assert!(opponents(2, 1));
    }
}
