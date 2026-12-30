//! Live combat, projectile collisions and encounter rewards.
use crate::hud::{
    COMBAT_SIZE, MAX_BULLETS, MAX_DECALS, MAX_DMG_NUMS, MAX_ENEMIES, MAX_FX, MAX_PARTICLES,
};
use crate::session::GameSession;
use remains_import::{Coord, Grid, HEIGHT, WIDTH};
use remains_logic::Result;
use remains_sim::Point;

use remains_import::{EnemySpawn, EnemySpec};

const BULLET_LIFE: u16 = 45;
pub(crate) const PLAYER_FACTION: i32 = 100;
const SEARCH_TICKS: u8 = 75;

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
            _ => return (self.hp - damage).max(0.),
        };
        let armor = if self.armor_hp > 0. && roll < s.armor_chance {
            resistance
        } else {
            0.
        };
        let protection = ((s.skin + armor) * (1. + effect.armor_delta) - effect.pierce).max(0.);
        (self.hp - (damage - protection).max(0.)).max(0.)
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
    /// `0` = brass shell casing, `1` = blood droplet, `2` = stone/brick chip.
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

#[derive(Default)]
pub struct CombatState {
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
    pub aim_world: Option<Point>,
    pub facing_left: bool,
    pub cooldown: u16,
    pub fire_interval: u16,
    pub room_dirty: bool,
    pub original_rooms: std::collections::HashMap<Coord, Grid>,
    pub kick_cooldown: u16,
    pub hoof_pose: Option<crate::animation::Pose>,
    pub swinging: bool,
    pub kills: u32,
}

impl CombatState {
    pub fn draw_weapon(&mut self) {
        self.holstered = false;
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
    fn next_rand(&mut self) -> f64 {
        let mut x = if self.fx_rng == 0 {
            0x9e37_79b9
        } else {
            self.fx_rng
        };
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.fx_rng = x;
        f64::from(x & 0x00ff_ffff) / f64::from(0x0100_0000u32)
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
    Destroyed,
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
        tile.front = None;
        tile.sprites = [0, 0];
        tile.shelf = false;
        tile.slope = 0;
        tile.quarter = 0;
        TileHit::Destroyed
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
    pub time: f64,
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
    ) -> Vec<u32> {
        let mut out = vec![0u32; COMBAT_SIZE];
        let mut cursor = 0usize;

        let enemies: Vec<(usize, &Enemy)> = self
            .enemies
            .iter()
            .enumerate()
            .filter(|(_, e)| e.room == room)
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
                        .filter(|n| *n == index)
                        .count()
                        .min(255) as u32)
                        << 24;
                }
                if e.dir < 0.0 {
                    flags |= 1 << 4;
                }
                if e.dead {
                    flags |= 1 << 5;
                }
                flags |= (u32::from(e.anim_row) & 0x0f) << 8;
                flags |= u32::from(e.recoil) << 12;
                flags |= ((e.anim_frame.floor().max(0.0) as u32) & 0xff) << 16;
                let x = e.prev_x + (e.x - e.prev_x) * pose.alpha;
                out[cursor] = (x as f32).to_bits();
                out[cursor + 1] = (e.y as f32).to_bits();
                // Keep the six-word HUD layout. Store the crop in texels, not UVs.
                let s = &e.spec.sheet;
                let raider = e.spawn.as_ref().is_none_or(|p| p.kind == "raider");
                let (mut row, mut col) = (e.anim_row as u32, e.anim_frame as u32);
                if !e.dead && s.rows == 1 && s.cols == 1 {
                    row = 0;
                    col = 0;
                } else if e.dead {
                    row = if e.spawn.as_ref().is_some_and(|p| p.kind == "alicorn") {
                        1
                    } else {
                        3
                    };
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
                    if raider {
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
            } else if let Some(&(p, origin, left)) = npcs.get(i - enemies.len()) {
                out[cursor] = (p.x as f32).to_bits();
                out[cursor + 1] = (p.y as f32).to_bits();
                out[cursor + 2] = 55 | (70 << 8) | (255 << 16) | (255 << 24);
                out[cursor + 3] = origin;
                out[cursor + 4] = (128 << 16) | (128 << 24);
                out[cursor + 5] = 8 | (u32::from(left) << 4) | (1 << 23);
            }
            cursor += 6;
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

        // The weapon floats from the shoulder to the aim line over eight ticks.
        let pivot_x = pose.player_x;
        let pivot_y = pose.player_y - pose.player_height * 0.66;
        let (aim_angle, aim_left) = if let Some(aim) = self.aim_world {
            let dx = aim.x - pivot_x;
            let dy = aim.y - pivot_y;
            (dy.atan2(dx) as f32, dx < 0.0)
        } else if pose.facing_left {
            (std::f32::consts::PI, true)
        } else {
            (0.0, false)
        };
        let (cos_a, sin_a) = (aim_angle.cos() as f64, aim_angle.sin() as f64);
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
        let radius = 12. + 36. * lift - 13. * reload;
        let mount_x = (pivot_x + cos_a * radius) as f32;
        let mount_y = (pivot_y
            + sin_a * radius
            + (1. - lift) * 25.
            + lift * 2.6 * (pose.time * 4.).sin()
            + 8. * reload) as f32;
        let cd_ratio =
            (f32::from(self.cooldown) / f32::from(self.fire_interval.max(1))).clamp(0.0, 1.0);
        let recoil = cd_ratio.powi(5);
        let swing = if self.swinging {
            (cd_ratio * std::f32::consts::TAU).sin() * cd_ratio * 1.6
        } else {
            0.
        };
        let tilt = (reload * 0.85 + (1. - lift) * 0.55) as f32 - recoil * 0.20 + swing;
        let aim_angle = aim_angle + if aim_left { -tilt } else { tilt };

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
            .filter(|pt| pt.room == room)
            .take(MAX_PARTICLES)
            .collect();
        out[cursor] = particles.len() as u32;
        cursor += 1;
        for i in 0..MAX_PARTICLES {
            if let Some(pt) = particles.get(i) {
                let fade = (f32::from(pt.life) / 30.0).clamp(0.0, 1.0);
                out[cursor] = (pt.x as f32).to_bits();
                out[cursor + 1] = (pt.y as f32).to_bits();
                out[cursor + 2] = pt.angle.to_bits();
                out[cursor + 3] = fade.to_bits();
                out[cursor + 4] = u32::from(pt.kind);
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
            self.route.story.game = self.materials.campaign.new_game(&Default::default());
        }
        self.combat.campaign = true;
        if self.combat.active == Some(room) {
            return Ok(());
        }
        self.combat.powers.queue.clear();
        self.combat.powers.targeting = false;
        self.combat.bullets.clear();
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
            let level = match crate::save::land_id(room) {
                "random_plant" => self.route.story.plant_difficulty,
                "nio" => 7,
                "random_sewer" | "raiders" => 10,
                _ => 0,
            };
            spec.hp *= 1. + f64::from(level) * 0.11;
            spec.armor_hp *= 1. + f64::from(level) * 0.1;
            if spawn.weapon.is_empty() {
                for (id, chance) in &spec.weapons {
                    if self.logic.rt.random() < *chance {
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
        let slot = enemies
            .iter()
            .enumerate()
            .position(|(i, e)| e.brood && e.loot_dropped && !self.combat.powers.queue.contains(&i));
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
        let gun = spawn.as_ref().and_then(|s| {
            self.materials
                .magazines
                .get(&s.weapon)
                .or_else(|| self.materials.enemy_weapons.get(&s.weapon))
        });
        let ranged = spawn.is_none()
            || matches!(kind, "turret" | "alicorn")
            || (matches!(kind, "bloat" | "raider") && gun.is_some_and(|w| w.speed > 0.));
        let interval = gun.map_or(45, |w| w.rapid.max(1));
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
            .unwrap_or(if kind == "bloat" { 0.1 } else { 1. });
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
        // The patrol range is independent of the current gate state.
        // Each movement tick still tests the live collision grid.
        let grid = self.combat.original_rooms.get(&room).unwrap_or(grid);
        let mut patrol_min = x;
        let mut patrol_max = x;
        let steps = if fixed || flying {
            0
        } else if spawn.is_some() {
            24
        } else {
            6
        };
        for (dir, bound) in [(-1., &mut patrol_min), (1., &mut patrol_max)] {
            for step in 1..=steps {
                let px = x + dir * f64::from(step) * 20.;
                if is_solid(grid, px, y - spec.height * 0.5) || !is_solid(grid, px, y + 6.) {
                    break;
                }
                *bound = px;
            }
        }

        if flying {
            patrol_min = spec.width * 0.5;
            patrol_max = (WIDTH * 40) as f64 - spec.width * 0.5;
        }
        let max_hp = spec.hp;
        let turn = spawn.as_ref().map_or(0., |s| s.turn);
        let mut spec = spec;
        if let Some(gun) = gun {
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
            loot_dropped: false,
            anim_row: 0,
            anim_frame: 0.0,
        });
        Ok(())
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
            return Ok(false);
        }
        let Some(id) = self.equipped_weapon_id() else {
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
                return Ok(false);
            }
            let attack = (
                spec.damage,
                spec.destroy.max(spec.damage),
                spec.reach + 66.,
                spec.knock,
            );
            let interval = spec.rapid.max(1);
            let left = self.combat.facing_left;
            self.combat.fire_interval = interval;
            self.combat.cooldown = interval;
            self.combat.swinging = true;
            self.strike(left, false, Some(attack))?;
            self.refresh_panel(winit::keyboard::KeyCode::KeyQ)?;
            return Ok(true);
        }
        self.combat.swinging = false;
        let Some(spec) = self.materials.magazines.get(&id) else {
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
            return Ok(false);
        }
        let mut effect = spec.effect;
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
            effect.armor_delta = round.armor - 1.;
        }
        if !speed.is_finite()
            || speed <= 0.
            || !dmg.is_finite()
            || (dmg <= 0. && effect.blast <= 0.)
        {
            return Ok(false);
        }
        let p = self.world.sample(1.0);
        let pivot_y = p.y - self.world.height() * 0.66;
        let aim = self.combat.aim_world.unwrap_or(Point {
            x: p.x + if self.combat.facing_left { -200. } else { 200. },
            y: pivot_y,
        });
        let dx = aim.x - p.x;
        let dy = aim.y - pivot_y;
        let len = dx.hypot(dy);
        if !len.is_finite() || len < 0.001 {
            return Ok(false);
        }
        if !self.spend_attack()? {
            return Ok(false);
        }
        self.refresh_panel(winit::keyboard::KeyCode::KeyL)?;

        let (nx, ny) = (dx / len, dy / len);
        self.combat.lift_ticks = 8;
        self.combat.reload_pose = 0;
        let muzzle_x = p.x + nx * 66.0;
        let muzzle_y = pivot_y + ny * 66.0;

        volley(
            &mut self.combat.bullets,
            pellets,
            spread,
            Bullet {
                faction: PLAYER_FACTION,
                effect: remains_import::AttackEffect { knock, ..effect },
                magic: false,
                room: self.room,
                // Trace the space between the player and the floating muzzle too.
                x: p.x,
                y: pivot_y,
                prev_x: muzzle_x,
                prev_y: muzzle_y,
                vx: nx * speed,
                vy: ny * speed,
                damage: dmg
                    * self.combat.health.outgoing()
                    * (1. + 0.15 * f64::from(self.combat.powers.ranks[0])),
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
            if matches!(
                damage_tile_at(grid, sx, sy, destruction),
                TileHit::Destroyed
            ) {
                self.combat.room_dirty = true;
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
                    self.logic.rt.random(),
                );
                if next_hp == e.hp {
                    continue;
                }
                enemy_updates.push((
                    idx,
                    next_hp,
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
                e.push(Point { x: vx, y: vy }, knock, self.logic.rt.random());
            }
            e.hit_flash = 7;
            if killed && !e.dead {
                e.dead = true;
                e.anim_row = 4;
                e.anim_frame = 0.0;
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
        let trap = self.world.take_trap_damage();
        if trap > 0. && self.combat.player_box_immunity == 0 {
            self.injure(trap, 0)?;
            self.combat.player_box_immunity = 30;
        }
        let damage = self.world.take_wall_damage();
        if damage > 0. {
            if self.logic.rt.random() < damage / self.max_hp() {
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
        // Update patrolling enemies and their BlitAnim sheet row/frame.
        for (index, e) in self.combat.enemies.iter_mut().enumerate() {
            e.prev_x = e.x;
            e.recoil = e.recoil.saturating_sub(1);
            e.hit_flash = e.hit_flash.saturating_sub(1);
            if e.room != room {
                continue;
            }
            if e.dead {
                // Row 4 = `die` (20 frames, plays once and holds at frame 19).
                e.anim_row = 4;
                if e.anim_frame < 19.0 {
                    e.anim_frame = (e.anim_frame + 1.).min(19.0);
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
                        if self.logic.rt.random() < damage / e.max_hp {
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
            let target = visible_target(
                grid,
                Point {
                    x: e.x,
                    y: origin_y,
                },
                index,
                e.spec.faction,
                sight,
                covered,
                std::iter::once(player_target).chain(targets.iter().copied()),
            );
            let target_is_player = target.is_some_and(|target| target.index.is_none());
            let fly_frame = e.anim_frame;
            let alicorn = e.spawn.as_ref().is_some_and(|s| s.kind == "alicorn");
            if alicorn {
                e.tele_timer += 1;
                if e.tele_timer >= 70 {
                    e.tele_timer = -100;
                }
            }
            if let Some(target) = target {
                let center = target.center();
                let dx = center.x - e.x;
                let dy = center.y - origin_y;
                let distance = dx.hypot(dy);
                e.last_target = Some((target.feet, SEARCH_TICKS));
                if target_is_player && alicorn && e.tele_timer == 0 {
                    if self.combat.lifted_by.is_none() && self.logic.rt.random() < 0.25 {
                        let strong = e.spawn.as_ref().is_some_and(|s| s.variant == "alicorn2");
                        let resistance =
                            [90, 60, 40, 30, 20, 10][self.combat.powers.tele.min(5) as usize];
                        self.combat.lifted_by = Some((
                            room,
                            index,
                            if strong { resistance } else { resistance / 2 },
                        ));
                    } else {
                        e.tele_timer = -50 - (self.logic.rt.random() * 100.) as i16;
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
                e.dir = if dx >= 0. { 1. } else { -1. };
                let speed = if e.spec.run > 0. {
                    e.spec.run
                } else {
                    e.spec.speed
                };
                let grid = &self.land[&room].grid;
                if e.fixed && !e.ranged {
                    e.shot_delay = e.shot_delay.saturating_sub(1);
                    if e.shot_delay == 0 {
                        emit = Some((e.x, e.y, e.spawn.as_ref().unwrap().index));
                        e.shot_delay = 100;
                    }
                }
                if !e.ranged {
                    let close = dx.abs() <= (target.size.x + e.spec.width) * 0.5 + 8.
                        && e.y >= target.feet.y - target.size.y
                        && e.y - e.spec.height <= target.feet.y;
                    if !e.fixed {
                        e.shot_delay = e.shot_delay.saturating_sub(1);
                    }
                    if close && !e.fixed {
                        if e.shot_delay == 0 {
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
                            e.shot_delay = 32;
                            e.recoil = 5;
                        }
                        e.stride(0, 1., 0.);
                    } else if !e.fixed && !e.stationary {
                        let step = if e.flying {
                            speed * dx / distance.max(1.)
                        } else {
                            e.dir * speed
                        };
                        let next = (e.x + step).clamp(e.patrol_min, e.patrol_max);
                        if !is_solid(grid, next + e.dir * e.spec.width * 0.45, origin_y) {
                            e.x = next;
                        }
                        if e.flying {
                            let next_y = e.y + speed * dy / distance.max(1.);
                            if !is_solid(
                                grid,
                                e.x,
                                next_y - e.spec.height * 0.5 + dy.signum() * e.spec.height * 0.45,
                            ) {
                                e.y = next_y;
                            }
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
                    let next = (e.x + e.dir * speed).clamp(e.patrol_min, e.patrol_max);
                    if distance > e.shot_range
                        && !e.stationary
                        && next != e.x
                        && !is_solid(&self.land[&room].grid, next, origin_y)
                    {
                        e.x = next;
                        e.stride(2, 8., 1.);
                    } else {
                        e.stride(0, 1., 0.);
                        e.shot_delay = e.shot_delay.saturating_sub(1);
                        if e.shot_delay == 0
                            && (e.shot_chance >= 1. || self.logic.rt.random() < e.shot_chance)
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
                            let (nx, ny) = if distance < 1. {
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
                                    vx: nx * e.shot_speed,
                                    vy: ny * e.shot_speed,
                                    damage: e.spec.damage,
                                    life: BULLET_LIFE,
                                    max_life: BULLET_LIFE,
                                },
                            );
                            self.combat.fx.push(FlashFx {
                                room,
                                x: e.x + nx * 24.,
                                y: origin_y + ny * 24.,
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
            } else {
                e.shot_delay = e.shot_delay.max(15);
                if let Some((at, ticks)) = e.last_target {
                    let dx = at.x - e.x;
                    if ticks <= 1 || dx.abs() < 12. {
                        e.last_target = None;
                    } else {
                        e.last_target = Some((at, ticks - 1));
                        e.dir = dx.signum();
                        if !e.fixed && !e.stationary {
                            e.x += e.dir * e.spec.speed;
                        }
                    }
                } else if !e.fixed && !e.stationary && !e.flying {
                    e.x += e.dir * e.spec.speed.min(2.5);
                }
                if e.x <= e.patrol_min {
                    e.x = e.patrol_min;
                    e.dir = 1.0;
                } else if e.x >= e.patrol_max {
                    e.x = e.patrol_max;
                    e.dir = -1.0;
                }
                if e.x == e.prev_x {
                    e.stride(0, 1., 0.);
                } else {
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
                let mut pos = start;
                e.motion.step(
                    &self.land[&room].grid,
                    &mut pos,
                    Point {
                        x: e.spec.width,
                        y: e.spec.height,
                    },
                    e.flying,
                    false,
                    0.,
                );
                e.x = pos.x;
                e.y = pos.y;
                if target.is_none()
                    && e.last_target.is_none()
                    && !e.stationary
                    && !e.flying
                    && (start.x - e.x).abs() < 0.01
                {
                    e.dir = -e.dir;
                    e.stride(0, 1., 0.);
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
        let mut impacts: Vec<(f64, f64, bool)> = Vec::new();
        let mut destroyed_any = false;
        if !self.combat.bullets.is_empty() {
            self.combat
                .original_rooms
                .entry(room)
                .or_insert_with(|| self.land[&room].grid.clone());
        }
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
                if is_solid(grid_mut, b.x, b.y) {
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
                    let hit = damage_tile_at(
                        grid_mut,
                        b.x,
                        b.y,
                        b.effect.destruction.unwrap_or(b.damage),
                    );
                    let broke = match hit {
                        TileHit::Damaged => false,
                        TileHit::Destroyed => true,
                        TileHit::Solid => false,
                    };
                    if broke {
                        destroyed_any = true;
                    }
                    impacts.push((b.x, b.y, broke));
                    stopped = true;
                    break;
                }
                if b.effect.fuse > 0 && !b.effect.on_contact {
                    continue;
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
                                && matches!(
                                    damage_tile_at(grid_mut, tx, ty, power * falloff),
                                    TileHit::Destroyed
                                )
                            {
                                destroyed_any = true;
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
        if destroyed_any {
            self.combat.room_dirty = true;
        }
        self.combat.bullets.retain(|b| b.life > 0);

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
            let chip_count = if broke { 8 } else { 4 };
            for _ in 0..chip_count {
                let a = (self.combat.next_rand() - 0.5) * std::f64::consts::TAU;
                let spd = 1.6 + self.combat.next_rand() * 3.8;
                let spin = ((self.combat.next_rand() - 0.5) * 0.6) as f32;
                self.combat.push_particle(Particle {
                    room,
                    x,
                    y,
                    vx: a.cos() * spd,
                    vy: -2.0 + a.sin() * spd * 0.65,
                    angle: a as f32,
                    spin,
                    life: 48,
                    kind: 2,
                });
            }
        }

        let mut hit_fx_queue: Vec<(f64, f64, f64, u32, bool)> = Vec::new();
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
            e.hp = e.after_hit(dmg, effect, self.logic.rt.random());
            if before_hp == e.hp {
                continue;
            }
            let dealt = (before_hp - e.hp).round().max(1.0) as u32;
            e.hit_flash = 6;
            let knock = impulse.x;
            let force = impulse.x.hypot(impulse.y);
            if force > 0. && e.hp > 0. {
                e.push(impulse, force, self.logic.rt.random());
            }
            let killed = e.hp <= 0.0;
            if killed {
                let c = &self.logic.rt;
                let world = self.logic.world.clone();
                if c.num(c.get(world.clone(), "t_battle")?) > 30. {
                    c.set(world, "t_battle", 30.into())?;
                }
                e.dead = true;
                e.player_credit = player_credit;
                e.anim_row = 4;
                e.anim_frame = 0.0;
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
            hit_fx_queue.push((hx, hy, knock.signum(), dealt, killed));
        }

        for (hx, hy, dir_sign, dealt, killed) in hit_fx_queue {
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
            if effect.chance > 0. && c.random() < effect.chance {
                if effect.cut > 0. && self.combat.health.cut == 0. {
                    self.route.inform("Кровотечение".into());
                }
                if effect.poison > 0. && self.combat.health.poison == 0. {
                    self.route.inform("Отравление".into());
                }
                self.combat.health.cut += effect.cut;
                self.combat.health.poison += effect.poison;
            }
            let dealt = self.injure(damage, effect.kind)?;
            if dealt > 0. && effect.knock > 0. {
                self.world
                    .knock_back(direction, effect.knock, self.logic.rt.random());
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
mod tests {
    use super::*;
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
