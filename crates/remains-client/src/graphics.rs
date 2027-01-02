use crate::animation::Pose;
use remains_import::player::sprites::SpriteImage;
use remains_import::player::{ANCHOR, Player, QUAKE_SIZE, SIZE};
use remains_import::{Grid, Textures};
use remains_sim::Point;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;

pub const WEAPON_TEX_SIZE: u32 = 96;
const RAIDER_SHEET_W: u32 = 4608;
const BODY_HEIGHT: u32 = 7168;
const RAIDER_SHEET_H: u32 = BODY_HEIGHT + 2 * WEAPON_TEX_SIZE;

// Pack only rows used by the client. Keep vector MovieClips on a shared strip.
pub fn enemy_atlas(
    root: &std::path::Path,
    materials: &mut remains_import::Materials,
    bank: &remains_import::player::sprites::WeaponBank,
) -> SpriteImage {
    let mut atlas = SpriteImage {
        width: RAIDER_SHEET_W,
        height: RAIDER_SHEET_H,
        rgba: vec![0; (RAIDER_SHEET_W * RAIDER_SHEET_H * 4) as usize],
    };
    let mut top = 256;
    let mut side = 256;
    let mut left = 0;
    for id in [
        "rat",
        "tarakan",
        "molerat",
        "slaver1",
        "slaver2",
        "slaver3",
        "slaver4",
        "slaver5",
        "slaver6",
        "raider1",
        "raider2",
        "raider3",
        "raider4",
        "raider5",
        "raider6",
        "raider7",
        "raider8",
        "raider9",
        "bossraider",
        "bloat0",
        "bloat1",
        "bloat2",
        "bloat3",
        "bloat4",
        "bloat5",
        "bloat6",
        "ebloat",
        "bloodwing",
        "turret0",
        "turret1",
        "turret2",
        "turret3",
        "alicorn2",
        "alicorn1",
        "alicorn3",
    ] {
        let Some(unit) = materials.enemies.get_mut(id) else {
            continue;
        };
        let s = &mut unit.sheet;
        let vector = s.symbol.starts_with("visual");
        let right = id.starts_with("slaver");
        let raider = right || id.starts_with("raider");
        let image = if vector {
            s.width = 256;
            s.height = 256;
            s.dx = 128;
            s.dy = 128;
            bank.unit(&s.symbol, 256)
        } else if s.width > 0 && s.height > 0 {
            remains_import::player::sprites::load_unit_sheet(root, &s.symbol, s.width, s.height, 5)
        } else {
            continue;
        };
        let img = match image {
            Ok(img) => img,
            Err(e) => {
                eprintln!("Enemy {id}: {e}");
                continue;
            }
        };
        let (x, y) = if vector {
            (left, 0)
        } else if right {
            (2304, side)
        } else {
            (0, top)
        };
        let rows = if id.starts_with("alicorn") {
            vec![1, 2]
        } else if raider {
            vec![0, 1, 2, 4]
        } else {
            (0..img.height / s.height)
                .take(if id == "molerat" { 4 } else { 1 })
                .collect()
        };
        let available = if !vector && top < side {
            2304
        } else {
            RAIDER_SHEET_W - x
        };
        let width = (img.width / s.width).min(available / s.width) * s.width;
        let height = rows.len() as u32 * s.height;
        if x + width > atlas.width
            || y + height > BODY_HEIGHT
            || rows.iter().any(|r| (r + 1) * s.height > img.height)
            || !img.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0)
        {
            eprintln!("Invalid enemy sheet {id}: {}x{}", img.width, img.height);
            continue;
        }
        for (row, src) in rows.iter().enumerate() {
            for j in 0..s.height {
                let a = ((src * s.height + j) * img.width * 4) as usize;
                let b = (((y + row as u32 * s.height + j) * atlas.width + x) * 4) as usize;
                atlas.rgba[b..b + width as usize * 4]
                    .copy_from_slice(&img.rgba[a..a + width as usize * 4]);
            }
        }
        s.cols = width / s.width;
        s.rows = rows.len() as u32;
        // The atlas omits unused source rows (e.g. raider die row 4 becomes 3).
        if s.death.1 > 0 {
            if let Some(row) = rows.iter().position(|&src| src == s.death.0) {
                s.death = (row as u32, s.death.1.min(s.cols));
            } else {
                s.death = (0, 0);
            }
        }
        s.atlas = Some((x, y));
        if vector {
            left += width;
        } else if right {
            side += height;
        } else {
            top += height;
        }
    }
    let mut visuals = std::collections::HashMap::new();
    for npc in materials.campaign.npcs.values_mut() {
        if let Some(&offset) = visuals.get(&npc.visual) {
            npc.atlas = Some(offset);
            continue;
        }
        if left + 256 > atlas.width {
            break;
        }
        match bank.unit(&npc.visual, 256) {
            Ok(img) if img.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0) => {
                for row in 0..256 {
                    let offset = ((row * atlas.width + left) * 4) as usize;
                    let src = row as usize * 1024;
                    atlas.rgba[offset..offset + 1024].copy_from_slice(&img.rgba[src..src + 1024]);
                }
                visuals.insert(npc.visual.clone(), left);
                npc.atlas = Some(left);
                left += 256;
            }
            _ => eprintln!("Missing NPC art {}", npc.visual),
        }
    }
    // Separate strip of grip-centred weapon clips, shared across all poses.
    let mut ids = std::collections::BTreeSet::from(["r32"]);
    for (id, unit) in &materials.enemies {
        if id.starts_with("raider") || id.starts_with("slaver") || id == "bossraider" {
            ids.extend(unit.weapons.iter().map(|(name, ..)| name.as_str()));
        }
    }
    materials.raider_sprites.clear();
    let size = WEAPON_TEX_SIZE;
    let cols = atlas.width / size;
    for id in ids {
        let slot = materials.raider_sprites.len() as u32;
        let x = slot % cols * size;
        let y = BODY_HEIGHT + slot / cols * size;
        if y + size > atlas.height {
            eprintln!("No atlas slot for {id}");
            break;
        }
        let Ok(img) = bank.render(id, size, 1.) else {
            continue;
        };
        if !img.rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0) {
            continue;
        }
        for row in 0..size {
            let at = (((y + row) * atlas.width + x) * 4) as usize;
            let from = (row * size * 4) as usize;
            let len = (size * 4) as usize;
            atlas.rgba[at..at + len].copy_from_slice(&img.rgba[from..from + len]);
        }
        materials
            .raider_sprites
            .insert(id.to_owned(), x | (y << 16));
    }
    atlas
}

/// Shared with room.wgsl. The title is opaque and can skip the world pass.
#[derive(Clone, Copy)]
#[repr(u8)]
pub enum UiLayer {
    Hud = 0,
    PipBuck = 1,
    Title = 2,
}
pub struct Graphics {
    weapon_tex: wgpu::Texture,
    raider_tex: wgpu::Texture,
    pub has_weapon_tex: bool,
    pub has_raider_tex: bool,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    bindings: wgpu::BindGroup,
    panel: Vec<String>,
    pip: wgpu::Texture,
    ui_layer: UiLayer,
    pub health: [f32; 3],
    pub magic_color: u32,
    jump: [f32; 4],
    debris_tint: [f32; 3],
    quake_tex: wgpu::Texture,

    tiles: wgpu::Buffer,
    params: wgpu::Buffer,
    layer: wgpu::Texture,
    sprite: wgpu::Texture,
    water: wgpu::Texture,
    boxes: wgpu::Texture,
    room_cache: Option<remains_import::RoomCache>,
    checkpoint_tex: wgpu::Texture,
    fog: wgpu::Texture,
    pose: Option<Pose>,
    horn: [f32; 4],
    horn_alpha: u8,
    angles: [f32; 2],
    pub textured: bool,
    pub rtx: bool,
    pub adapter: String,
}

impl Graphics {
    pub async fn new(
        window: Arc<Window>,
        grid: &Grid,
        label: &str,
        loot: &SpriteImage,
    ) -> Result<Self, String> {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window).map_err(|e| e.to_string())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .ok_or("Не найден совместимый графический адаптер")?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default(), None)
            .await
            .map_err(|e| e.to_string())?;
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("Не удалось настроить поверхность окна")?;
        let caps = surface.get_capabilities(&adapter);
        config.present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else if caps.present_modes.contains(&wgpu::PresentMode::AutoNoVsync) {
            wgpu::PresentMode::AutoNoVsync
        } else {
            wgpu::PresentMode::Fifo
        };
        config.desired_maximum_frame_latency = 1;
        surface.configure(&device, &config);
        let shader = device.create_shader_module(wgpu::include_wgsl!("room.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Room preview"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                targets: &[Some(config.format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let tiles = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Room tiles"),
            contents: bytemuck::cast_slice(&crate::hud::scene_data(grid, label)),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let layer = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Room materials"),
            size: wgpu::Extent3d {
                width: Textures::WIDTH,
                height: Textures::HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        });
        let sprite = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("visualPlayer"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        });
        let quake_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("visualQuake"),
            size: wgpu::Extent3d {
                width: QUAKE_SIZE,
                height: QUAKE_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: sprite.format(),
            view_formats: &[],
            usage: sprite.usage(),
        });
        let quake_view = quake_tex.create_view(&Default::default());
        let water = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tileVoda"),
            size: wgpu::Extent3d {
                width: 40,
                height: 80,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        });
        let boxes = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Room objects"),
            size: wgpu::Extent3d {
                width: 1024,
                height: remains_import::OBJECT_HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        });
        let checkpoint_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Checkpoint animation"),
            size: wgpu::Extent3d {
                width: 1024,
                height: 1792,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        });
        let fog = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Fog of war (lightBmp)"),
            size: wgpu::Extent3d {
                width: remains_sim::lighting::LIGHT_WIDTH as u32,
                height: remains_sim::lighting::LIGHT_HEIGHT as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        });
        let weapon_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Weapon sprite"),
            size: wgpu::Extent3d {
                width: WEAPON_TEX_SIZE,
                height: WEAPON_TEX_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        });
        let raider_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Raider sprite sheet"),
            size: wgpu::Extent3d {
                width: RAIDER_SHEET_W,
                height: RAIDER_SHEET_H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        });
        let loot_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Ground items"),
            size: wgpu::Extent3d {
                width: loot.width,
                height: loot.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        });
        queue.write_texture(
            loot_tex.as_image_copy(),
            &loot.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(loot.width * 4),
                rows_per_image: Some(loot.height),
            },
            loot_tex.size(),
        );
        let loot_view = loot_tex.create_view(&Default::default());
        let weapon_view = weapon_tex.create_view(&Default::default());
        let raider_view = raider_tex.create_view(&Default::default());
        let pip = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("PipBuck display list"),
            size: wgpu::Extent3d {
                width: remains_import::player::ui_skins::WIDTH,
                height: remains_import::player::ui_skins::HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            view_formats: &[],
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        });
        let pip_view = pip.create_view(&Default::default());
        let fog_view = fog.create_view(&Default::default());
        let props = boxes.create_view(&Default::default());
        let checkpoint_view = checkpoint_tex.create_view(&Default::default());
        let liquid = water.create_view(&Default::default());
        let avatar = sprite.create_view(&Default::default());
        let view = layer.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Frame data"),
            size: 160,
            mapped_at_creation: false,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: tiles.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&avatar),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&props),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&liquid),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&weapon_view),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: wgpu::BindingResource::TextureView(&loot_view),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&raider_view),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&pip_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&fog_view),
                },
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: wgpu::BindingResource::TextureView(&quake_view),
                },
                wgpu::BindGroupEntry {
                    binding: 12,
                    resource: wgpu::BindingResource::TextureView(&checkpoint_view),
                },
            ],
        });
        Ok(Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            bindings,
            panel: Vec::new(),
            pip,
            ui_layer: UiLayer::Hud,
            health: [0.; 3],
            magic_color: 0x00ff00,
            jump: [0.; 4],
            debris_tint: [1.; 3],
            quake_tex,

            weapon_tex,
            raider_tex,
            has_weapon_tex: false,
            has_raider_tex: false,
            tiles,
            params,
            layer,
            sprite,
            water,
            boxes,
            room_cache: None,
            checkpoint_tex,
            fog,
            pose: None,
            horn: [0.; 4],
            horn_alpha: 0,
            angles: [0.; 2],
            textured: true,
            rtx: false,
            adapter: adapter.get_info().name,
        })
    }

    // @as3 partial fe.unit.Unit.setVisPos | Foot anchor and facing, without camera effects.
    pub fn set_jump(&mut self, player: &Player, (level, wave): (u8, Option<(Point, u8)>)) {
        self.jump[3] = f32::from(level);
        let Some((origin, frame)) = wave else {
            self.jump[2] = 0.;
            return;
        };
        let Some(pixels) = player.quake.get(frame as usize) else {
            self.jump[2] = 0.;
            return;
        };
        self.jump[0] = origin.x as f32;
        self.jump[1] = origin.y as f32;
        if self.jump[2] != f32::from(frame + 1) {
            self.jump[2] = f32::from(frame + 1);
            self.queue.write_texture(
                self.quake_tex.as_image_copy(),
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(QUAKE_SIZE * 4),
                    rows_per_image: Some(QUAKE_SIZE),
                },
                self.quake_tex.size(),
            );
        }
    }

    pub fn invalidate_pose(&mut self) {
        self.pose = None;
    }
    pub fn set_pose(&mut self, player: &Player, pose: Pose, alpha: u8, angles: [f32; 2]) {
        if self.pose == Some(pose) && self.horn_alpha == alpha && self.angles == angles {
            return;
        }
        self.horn_alpha = alpha;
        let horn = player.horn(pose.clip, pose.index);
        let opacity = if horn.pixels.is_empty() {
            0.
        } else {
            f32::from(alpha) / 100.
        };
        self.angles = angles;
        let (pixels, center) = player.articulated(
            pose.clip, pose.index, pose.left, pose.blink, angles, opacity,
        );
        self.horn = [center[0], center[1], opacity, 0.];
        self.queue.write_texture(
            self.sprite.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE * 4),
                rows_per_image: Some(SIZE),
            },
            self.sprite.size(),
        );
        self.pose = Some(pose);
    }
    pub fn set_weapon_sprite(&mut self, img: &SpriteImage) {
        if img.width != WEAPON_TEX_SIZE || img.height != WEAPON_TEX_SIZE {
            return;
        }
        self.queue.write_texture(
            self.weapon_tex.as_image_copy(),
            &img.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WEAPON_TEX_SIZE * 4),
                rows_per_image: Some(WEAPON_TEX_SIZE),
            },
            self.weapon_tex.size(),
        );
        self.has_weapon_tex = true;
    }

    pub fn set_raider_sprite(&mut self, img: &SpriteImage) {
        if img.width != RAIDER_SHEET_W || img.height != RAIDER_SHEET_H {
            return;
        }
        self.queue.write_texture(
            self.raider_tex.as_image_copy(),
            &img.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(RAIDER_SHEET_W * 4),
                rows_per_image: Some(RAIDER_SHEET_H),
            },
            self.raider_tex.size(),
        );
        self.has_raider_tex = true;
    }

    pub fn update_combat(&self, words: &[u32]) {
        debug_assert_eq!(words.len(), crate::hud::COMBAT_SIZE);
        self.queue.write_buffer(
            &self.tiles,
            (crate::hud::COMBAT_OFFSET * 4) as u64,
            bytemuck::cast_slice(words),
        );
    }

    pub fn update_ui(&mut self, layer: UiLayer, canvas: &remains_import::player::ui_skins::Canvas) {
        self.ui_layer = layer;

        self.queue.write_texture(
            self.pip.as_image_copy(),
            canvas.rgba(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.pip.width() * 4),
                rows_per_image: Some(self.pip.height()),
            },
            self.pip.size(),
        );
    }
    pub fn update_panel(&mut self, lines: Vec<String>) {
        if lines != self.panel {
            self.queue.write_buffer(
                &self.tiles,
                (crate::hud::PANEL_OFFSET * 4) as u64,
                bytemuck::cast_slice(&crate::hud::panel_data(&lines)),
            );
            self.panel = lines;
        }
    }
    pub fn update_objects(&self, session: &crate::session::GameSession, alpha: f64) {
        let objects = &session.objects[&session.room];
        let devices = &session.land[&session.room].grid.1.devices;
        let states = &session.route.states[&session.room];
        let mut words = [0f32; 1 + remains_import::MAX_OBJECTS * 4];
        words[0] = objects.bodies.len() as f32;
        for (i, b) in objects.bodies.iter().enumerate() {
            let x = b.prev.x + (b.pos.x - b.prev.x) * alpha;
            let y = b.prev.y + (b.pos.y - b.prev.y) * alpha;
            words[1 + i * 4..5 + i * 4].copy_from_slice(&[
                x as f32,
                y as f32,
                b.spec.width as f32,
                b.spec.height as f32,
            ]);
        }
        let mut next = objects.bodies.len();
        for (d, s) in devices.iter().zip(states) {
            if d.gate {
                let x = (d.x as f32 + d.w as f32 * 0.5) * 40.;
                let y = if s.broken {
                    -1000.
                } else {
                    (d.y + 1) as f32 * 40.
                };
                words[1 + next * 4..5 + next * 4].copy_from_slice(&[
                    x,
                    y,
                    -(d.w as f32) * 40.,
                    d.h as f32 * if s.open { -40. } else { 40. },
                ]);
                next += 1;
            }
        }
        let mut signs = [0f32; 1 + crate::hud::MAX_SIGNS * 3];
        for (i, (pos, age)) in states
            .iter()
            .filter_map(|s| s.sign_pulse)
            .take(crate::hud::MAX_SIGNS)
            .enumerate()
        {
            signs[0] += 1.;
            signs[1 + i * 3..4 + i * 3].copy_from_slice(&[pos.x as f32, pos.y as f32, age as f32]);
        }
        self.queue.write_buffer(
            &self.tiles,
            (crate::hud::SIGN_OFFSET * 4) as u64,
            bytemuck::cast_slice(&signs),
        );
        words[0] = next as f32;
        self.queue.write_buffer(
            &self.tiles,
            (crate::hud::OBJECT_OFFSET * 4) as u64,
            bytemuck::cast_slice(&words),
        );
    }
    pub fn update_fog(&self, pixels: &[u8]) {
        self.queue.write_texture(
            self.fog.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(remains_sim::lighting::LIGHT_WIDTH as u32),
                rows_per_image: Some(remains_sim::lighting::LIGHT_HEIGHT as u32),
            },
            self.fog.size(),
        );
    }

    pub fn update_room(&mut self, grid: &Grid, textures: &Textures) {
        let Some(cache) = &mut self.room_cache else {
            return;
        };
        cache.update(textures, grid, |[x, y], [width, height], stride, rgba| {
            let mut dest = self.layer.as_image_copy();
            dest.origin = wgpu::Origin3d { x, y, z: 0 };
            self.queue.write_texture(
                dest,
                rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        });
        let data = crate::hud::scene_data(grid, "");
        self.queue
            .write_buffer(&self.tiles, 0, bytemuck::cast_slice(&data[..grid.0.len()]));
    }

    pub fn set_room(&mut self, grid: &Grid, label: &str, textures: &Textures) {
        self.debris_tint = remains_logic::color_filter(&grid.1.color).map(|v| v as f32);
        if self.room_cache.is_none()
            && let Some(img) = &textures.checkpoint
            && img.width == 1024
            && img.height == 1792
        {
            self.queue.write_texture(
                self.checkpoint_tex.as_image_copy(),
                &img.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(1024 * 4),
                    rows_per_image: Some(img.height),
                },
                self.checkpoint_tex.size(),
            );
        }
        self.queue.write_texture(
            self.boxes.as_image_copy(),
            &textures.object_atlas(grid),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4096),
                rows_per_image: Some(remains_import::OBJECT_HEIGHT),
            },
            self.boxes.size(),
        );
        self.queue.write_texture(
            self.water.as_image_copy(),
            &textures.water(grid),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(160),
                rows_per_image: Some(80),
            },
            self.water.size(),
        );
        let (cache, pixels) = textures.cache_room(grid);
        self.room_cache = Some(cache);
        self.queue.write_texture(
            self.layer.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(Textures::WIDTH * 4),
                rows_per_image: Some(Textures::HEIGHT),
            },
            self.layer.size(),
        );
        self.queue.write_buffer(
            &self.tiles,
            0,
            bytemuck::cast_slice(&crate::hud::scene_data(grid, label)[..crate::hud::PANEL_OFFSET]),
        );
        let lights = textures.light_emitters(grid);
        let mut words = [0f32; 1 + crate::hud::MAX_LIGHTS * 6];
        let count = lights.len().min(crate::hud::MAX_LIGHTS);
        words[0] = count as f32;
        for (i, l) in lights.iter().take(count).enumerate() {
            let base = 1 + i * 6;
            words[base..base + 6]
                .copy_from_slice(&[l.x, l.y, l.radius, l.color[0], l.color[1], l.color[2]]);
        }
        self.queue.write_buffer(
            &self.tiles,
            (crate::hud::LIGHTS_OFFSET * 4) as u64,
            bytemuck::cast_slice(&words),
        );
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
        }
    }

    pub fn draw(
        &self,
        point: Point,
        height: f32,
        time: f32,
        paused: bool,
        view: (&crate::camera::Camera, f64),
        platform: [f32; 4],
    ) -> Result<bool, String> {
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                return Ok(false);
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(false),
            Err(e) => return Err(e.to_string()),
        };
        let [x, y, scale, _] = view.0.view(view.1);
        let data = [
            self.config.width as f32,
            self.config.height as f32,
            point.x as f32,
            point.y as f32,
            time,
            paused as u32 as f32,
            self.config.format.is_srgb() as u32 as f32,
            height,
            self.textured as u32 as f32,
            if self.pose.is_some_and(|p| p.left) {
                -1.
            } else {
                1.
            },
            ANCHOR[0],
            ANCHOR[1],
            x,
            y,
            scale,
            f32::from(self.rtx),
            platform[0],
            platform[1],
            platform[2],
            platform[3],
            f32::from(self.ui_layer as u8),
            self.health[0],
            self.health[1],
            self.health[2],
            ((self.magic_color >> 16) & 255) as f32 / 255.,
            ((self.magic_color >> 8) & 255) as f32 / 255.,
            (self.magic_color & 255) as f32 / 255.,
            0.,
            self.horn[0],
            self.horn[1],
            self.horn[2],
            self.horn[3],
            self.jump[0],
            self.jump[1],
            self.jump[2],
            self.jump[3],
            self.debris_tint[0],
            self.debris_tint[1],
            self.debris_tint[2],
            0.,
        ];
        self.queue
            .write_buffer(&self.params, 0, bytemuck::cast_slice(&data));
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bindings, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        frame.present();
        Ok(true)
    }
}
