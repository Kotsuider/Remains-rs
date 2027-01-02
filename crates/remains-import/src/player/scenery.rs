//! Static display lists for level artwork. No ActionScript or frame scripts.
use super::{shapes, timeline};
use crate::{
    Grid, Land, Result,
    abc::{Cursor, visit_tags},
    textures::{Bitmap, inflate},
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use swf::{ColorTransform, Matrix, Tag};
use tiny_skia::{Pixmap, Transform};

struct Draw {
    shape: u16,
    transform: Matrix,
    color: ColorTransform,
}
type ShutterMask = (std::ops::Range<usize>, std::ops::Range<usize>);
#[derive(Default)]
struct Bank {
    clips: HashMap<String, Vec<Vec<Draw>>>,
    labels: HashMap<(String, String), usize>,
    stars: Vec<Option<usize>>,
    shutter_masks: Vec<Vec<ShutterMask>>,
    parts: HashMap<String, Matrix>,
    paths: HashMap<u16, Vec<shapes::Layer>>,
    images: HashMap<u16, Pixmap>,
}
struct Source<'a> {
    clips: HashMap<u16, &'a [Tag<'a>]>,
    shapes: HashMap<u16, &'a swf::Shape>,
}

impl Source<'_> {
    fn collect(&self, draw: Draw, frame: usize, depth: u8, items: &mut Vec<Draw>) -> Result<()> {
        if depth > 20 || items.len() > 4096 {
            return Err("Invalid scenery timeline".into());
        }
        if self.shapes.contains_key(&draw.shape) {
            items.push(draw);
        } else if let Some(tags) = self.clips.get(&draw.shape) {
            let frames = timeline(tags, frame + 1);
            if let Some((_, scene)) = frames.last() {
                for p in scene.values() {
                    self.collect(
                        Draw {
                            shape: p.id,
                            transform: draw.transform * p.matrix,
                            color: draw.color * p.tint,
                        },
                        0,
                        depth + 1,
                        items,
                    )?;
                }
            }
        }
        Ok(())
    }
}

impl Bank {
    fn read(path: &Path, names: &HashSet<&str>) -> Result<Self> {
        let mut bytes = std::fs::read(path)?;
        if bytes.starts_with(b"CWS") {
            let mut header = Cursor(bytes.get(4..).ok_or("Missing CWS header")?);
            let len = (header.u32()? as usize)
                .checked_sub(8)
                .ok_or("Invalid SWF length")?;
            let body = inflate(header.0, len)?;
            bytes.truncate(8);
            bytes[0] = b'F';
            bytes.extend(body);
        }
        let buf = swf::decompress_swf(&bytes[..])?;
        let movie = swf::parse_swf(&buf)?;
        let mut source = Source {
            clips: HashMap::new(),
            shapes: HashMap::new(),
        };
        let mut symbols = Vec::new();
        for tag in &movie.tags {
            match tag {
                Tag::DefineSprite(s) => {
                    source.clips.insert(s.id, s.tags.as_slice());
                }
                Tag::DefineShape(s) => {
                    source.shapes.insert(s.id, s);
                }
                Tag::SymbolClass(entries) => {
                    for e in entries {
                        let name = std::str::from_utf8(e.class_name.as_bytes())?;
                        if names.contains(name) {
                            symbols.push((name, e.id));
                        }
                    }
                }
                _ => (),
            }
        }
        let mut bank = Bank::default();
        let mut wanted = HashSet::new();
        for (name, id) in &symbols {
            let Some(tags) = source.clips.get(id) else {
                continue;
            };
            let mut frames = Vec::new();
            for (label, scene) in timeline(tags, 128) {
                if let Ok(label) = std::str::from_utf8(label)
                    && !label.is_empty()
                {
                    bank.labels
                        .entry(((*name).to_string(), label.to_owned()))
                        .or_insert(frames.len());
                }
                let water = *name == "tileVoda";
                for sub in 0..if water { 2 } else { 1 } {
                    let mut items = Vec::new();
                    for p in scene.values() {
                        source.collect(
                            Draw {
                                shape: p.id,
                                transform: p.matrix,
                                color: p.tint,
                            },
                            sub,
                            0,
                            &mut items,
                        )?;
                    }
                    for d in &items {
                        let layers = bank
                            .paths
                            .entry(d.shape)
                            .or_insert_with(|| shapes::compile(source.shapes[&d.shape]));
                        wanted.extend(layers.iter().filter_map(shapes::Layer::bitmap_id));
                    }
                    frames.push(items);
                }
            }
            bank.clips.insert((*name).to_owned(), frames);
        }
        if let Some((_, id)) = symbols.iter().find(|(name, _)| *name == "vischeckpoint") {
            if let Some(tags) = source.clips.get(id)
                && let Some((_, scene)) = timeline(tags, 1).first()
            {
                for p in scene.values() {
                    let part_name = std::str::from_utf8(p.name).unwrap_or("");
                    if !matches!(part_name, "osn" | "fiol" | "lock") {
                        continue;
                    }
                    bank.parts.insert(part_name.to_owned(), p.matrix);
                    let Some(child_tags) = source.clips.get(&p.id) else {
                        continue;
                    };
                    let mut frames = Vec::new();
                    for (label, scene) in timeline(child_tags, 128) {
                        if let Ok(label) = std::str::from_utf8(label)
                            && !label.is_empty()
                        {
                            bank.labels
                                .entry((format!("vischeckpoint${part_name}"), label.to_owned()))
                                .or_insert(frames.len());
                        }
                        let mut items = Vec::new();
                        let mut masks = Vec::new();
                        let mut star = None;
                        let mut end_depth = 0;
                        for (&depth, p) in scene.iter() {
                            let start = items.len();
                            source.collect(
                                Draw {
                                    shape: p.id,
                                    transform: p.matrix,
                                    color: p.tint,
                                },
                                0,
                                0,
                                &mut items,
                            )?;
                            if part_name == "osn" {
                                // The illuminated star sits above the bezel on osn depth 11.
                                if depth == 11 {
                                    star = Some(start);
                                }
                                if let Some(end) = p.clip_depth {
                                    end_depth = end;
                                    masks.push((start..items.len(), items.len()..items.len()));
                                } else if depth <= end_depth
                                    && let Some((_, range)) = masks.last_mut()
                                {
                                    range.end = items.len();
                                }
                            }
                        }
                        if part_name == "osn" {
                            bank.shutter_masks.push(masks);
                            bank.stars.push(star);
                        }
                        for d in &items {
                            let layers = bank
                                .paths
                                .entry(d.shape)
                                .or_insert_with(|| shapes::compile(source.shapes[&d.shape]));
                            wanted.extend(layers.iter().filter_map(shapes::Layer::bitmap_id));
                        }
                        frames.push(items);
                    }
                    bank.clips
                        .insert(format!("vischeckpoint${part_name}"), frames);
                }
            }
        }
        let mut tables = &[][..];
        visit_tags(&bytes[8..], |kind, data| {
            if kind == 8 {
                tables = data;
            }
            if matches!(kind, 6 | 20 | 21 | 35 | 36) {
                let mut c = Cursor(data);
                let id = c.u16()?;
                if wanted.contains(&id) {
                    let image = Bitmap::decode(kind, c.0, tables)?.pixmap()?;
                    bank.images.insert(id, image);
                }
            }
            Ok(())
        })?;
        Ok(bank)
    }
    fn draw(&self, dst: &mut Pixmap, name: &str, frame: usize, tr: Transform, alpha: f32) {
        let Some(frames) = self.clips.get(name) else {
            return;
        };
        let Some(parts) = frames.get(frame).or_else(|| frames.first()) else {
            return;
        };
        self.paint(dst, parts, tr, alpha);
    }

    fn paint(&self, dst: &mut Pixmap, parts: &[Draw], tr: Transform, alpha: f32) {
        for d in parts {
            let m = d.transform;
            let matrix = tr.pre_concat(Transform::from_row(
                m.a.to_f32(),
                m.b.to_f32(),
                m.c.to_f32(),
                m.d.to_f32(),
                m.tx.to_pixels() as f32,
                m.ty.to_pixels() as f32,
            ));
            let mut color = d.color;
            color.a_multiply = swf::Fixed8::from_f32(color.a_multiply.to_f32() * alpha);
            for layer in &self.paths[&d.shape] {
                let image = layer.bitmap_id().and_then(|id| self.images.get(&id));
                layer.render(dst, matrix, color, image);
            }
        }
    }
}

fn light_symbol(base: &str) -> String {
    format!("{}_l", base.trim_end_matches("_t"))
}

pub(crate) struct Scenery {
    level: Bank,
    props: Bank,
    checkpoints: Bank,
}
impl Scenery {
    pub fn load(root: &Path, land: &Land) -> Result<Self> {
        let level = Bank::read(
            &root.join("pfe.swf"),
            &HashSet::from(["tileFront", "tileVoda"]),
        )?;
        let mut entries = land
            .values()
            .flat_map(|r| r.grid.1.decorations.iter())
            .flat_map(|d| [d.symbol.clone(), light_symbol(&d.symbol)])
            .collect::<HashSet<_>>();
        for room in land.values() {
            entries.extend(
                room.grid
                    .1
                    .devices
                    .iter()
                    .filter(|d| d.gate)
                    .map(|d| format!("vis{}", d.id)),
            );
            entries.extend(
                room.grid
                    .1
                    .boxes
                    .iter()
                    .map(|b| format!("vis{}", b.spec.id)),
            );
        }
        entries.extend(
            [
                "viswmap",
                "visexit",
                "visindoor1",
                "visindoor2",
                "visindoor3",
                "visindoor4",
                "visknop1",
                "visknop2",
                "visknop3",
                "viselpanel",
            ]
            .map(str::to_owned),
        );
        let names = entries.iter().map(String::as_str).collect();
        let props = Bank::read(&root.join("texture1.swf"), &names)?;
        let checkpoints = Bank::read(
            &root.join("pfe.swf"),
            &HashSet::from([
                "flUnlock",
                "visualSign1",
                "visualBullet",
                "visualMetal",
                "visualKusok",
                "visualSchep",
                "visualKusokB",
                "visualSteklo",
                "visualKusokD",
                "visualPole",
                "vischeckpoint",
                "vistrapspikes",
                "vistrapspikes2",
                "vistrapfspikes",
                "vistrapfspikes2",
            ]),
        )?;
        Ok(Self {
            level,
            props,
            checkpoints,
        })
    }

    pub fn objects(&self, grid: &Grid) -> Vec<u8> {
        let mut dst = Pixmap::new(1024, crate::OBJECT_HEIGHT).unwrap();
        for (i, b) in grid.1.boxes.iter().enumerate() {
            if matches!(b.spec.id.as_str(), "knop1" | "knop2") {
                continue; // Animated switches share the room fixture sheet.
            }
            let tr =
                Transform::from_translate((i % 8 * 128 + 64) as f32, (i / 8 * 128 + 112) as f32);
            self.props
                .draw(&mut dst, &format!("vis{}", b.spec.id), 0, tr, 1.);
        }
        for (j, d) in grid.1.devices.iter().filter(|d| d.gate).enumerate() {
            let i = grid.1.boxes.len() + j;
            let mut cell = Pixmap::new(128, 128).unwrap();
            let tr = Transform::from_translate(64., 122.);
            let name = format!("vis{}", d.id);
            let close = self
                .props
                .labels
                .get(&(name.clone(), "close".into()))
                .copied()
                .unwrap_or(0);
            self.props.draw(&mut cell, &name, close, tr, 1.);
            if let Some(&open) = self.props.labels.get(&(name.clone(), "open".into())) {
                let mut open_cell = Pixmap::new(128, 128).unwrap();
                self.props.draw(&mut open_cell, &name, open, tr, 1.);
                dst.draw_pixmap(
                    (i % 8 * 128) as i32,
                    ((crate::OBJECT_ROWS + i / 8) * 128) as i32,
                    open_cell.as_ref(),
                    &Default::default(),
                    Transform::identity(),
                    None,
                );
            }
            if !cell.data().as_chunks::<4>().0.iter().any(|p| p[3] != 0) {
                let mut paint = tiny_skia::Paint::default();
                paint.set_color_rgba8(97, 100, 95, 255);
                cell.fill_rect(
                    tiny_skia::Rect::from_xywh(
                        64. - 20. * d.w as f32,
                        122. - 40. * d.h as f32,
                        40. * d.w as f32,
                        40. * d.h as f32,
                    )
                    .unwrap(),
                    &paint,
                    Transform::identity(),
                    None,
                );
            }
            dst.draw_pixmap(
                (i % 8 * 128) as i32,
                (i / 8 * 128) as i32,
                cell.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
        }
        dst.take()
    }

    pub fn checkpoint_sheet(&self) -> Option<super::sprites::SpriteImage> {
        const CELL_W: u32 = 132;
        const CELL_H: u32 = 120;
        const COLS: u32 = 7;
        let osn = self.checkpoints.parts.get("osn")?;
        let frames = self
            .checkpoints
            .clips
            .get("vischeckpoint$osn")?
            .len()
            .min(45);
        let mut sheet = Pixmap::new(1024, 1792)?;
        // Main checkpoints also show fiol.gotoAndStop(25).
        for slot in 0..=frames {
            let frame = slot.min(frames.checked_sub(1)?);
            let col = slot as u32 % COLS;
            let row = slot as u32 / COLS;
            // SWF clipDepth hides the moving shutters behind the bezel. Mask
            // shapes themselves are never visible, even after both doors retract.
            let tr = Transform::from_translate(
                66. + osn.tx.to_pixels() as f32,
                120. + osn.ty.to_pixels() as f32,
            );
            let bank = &self.checkpoints;
            let parts = &bank.clips["vischeckpoint$osn"][frame];
            let mut cell = Pixmap::new(CELL_W, CELL_H)?;
            let mut next = 0;
            for (mask, content) in &bank.shutter_masks[frame] {
                bank.paint(&mut cell, &parts[next..mask.start], tr, 1.);
                if !content.is_empty() {
                    let mut layer = Pixmap::new(CELL_W, CELL_H)?;
                    bank.paint(&mut layer, &parts[mask.clone()], tr, 1.);
                    let clip =
                        tiny_skia::Mask::from_pixmap(layer.as_ref(), tiny_skia::MaskType::Alpha);
                    layer.fill(tiny_skia::Color::TRANSPARENT);
                    bank.paint(&mut layer, &parts[content.clone()], tr, 1.);
                    cell.draw_pixmap(
                        0,
                        0,
                        layer.as_ref(),
                        &Default::default(),
                        Transform::identity(),
                        Some(&clip),
                    );
                }
                next = content.end;
            }
            let star = bank.stars[frame].unwrap_or(parts.len());
            bank.paint(&mut cell, &parts[next..star], tr, 1.);
            if slot == frames
                && let Some(fiol) = bank.parts.get("fiol")
            {
                bank.draw(
                    &mut cell,
                    "vischeckpoint$fiol",
                    24,
                    Transform::from_translate(
                        66. + fiol.tx.to_pixels() as f32,
                        120. + fiol.ty.to_pixels() as f32,
                    ),
                    1.,
                );
            }
            if star < parts.len() {
                let mut glyph = Pixmap::new(CELL_W, CELL_H)?;
                bank.paint(&mut glyph, &parts[star..], tr, 1.);
                // Approximate Flash glow from the actual star silhouette.
                for pixel in glyph.data_mut().chunks_exact_mut(4) {
                    let a = pixel[3].saturating_mul(14);
                    pixel.copy_from_slice(&[a, a / 3, a, a]);
                }
                for dy in -5i32..=5 {
                    for dx in -5i32..=5 {
                        let dist = (dx * dx + dy * dy) as f32;
                        let paint = tiny_skia::PixmapPaint {
                            opacity: if dist == 0. {
                                1.
                            } else {
                                0.105 * (-dist / 9.).exp()
                            },
                            blend_mode: tiny_skia::BlendMode::Plus,
                            ..Default::default()
                        };
                        cell.draw_pixmap(
                            dx,
                            dy,
                            glyph.as_ref(),
                            &paint,
                            Transform::identity(),
                            None,
                        );
                    }
                }
            }
            sheet.draw_pixmap(
                (col * CELL_W) as i32,
                (row * CELL_H) as i32,
                cell.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
        }
        // Slots 0..45 hold checkpoint frames. Keep the original bottom anchor
        // for switches and the leading tip for visualBullet (100 px per tick).
        for (slot, symbol) in [(46, "visknop2"), (48, "visknop1")] {
            for (offset, label) in [(0, "close"), (1, "open")] {
                let frame = self
                    .props
                    .labels
                    .get(&(symbol.into(), label.into()))
                    .copied()
                    .unwrap_or(offset);
                let index = slot + offset as u32;
                let tr = Transform::from_translate(
                    (index % COLS * CELL_W + 66) as f32,
                    (index / COLS * CELL_H + 120) as f32,
                );
                self.props.draw(&mut sheet, symbol, frame, tr, 1.);
            }
        }
        self.checkpoints.draw(
            &mut sheet,
            "visualBullet",
            0,
            Transform::from_translate(234., 900.),
            1.,
        );
        // The first six frames of flUnlock are blank. Use the right margin.
        for frame in 6..17 {
            self.checkpoints.draw(
                &mut sheet, "flUnlock", frame,
                Transform::from_translate(974., (32 + (frame - 6) * 64) as f32), 1.,
            );
        }
        // Free region below the fixtures, eleven 48 × 54 px cells per row.
        // Part.initVis picks one static frame for each non-animated fragment.
        for (row, symbol) in [
            "visualMetal", "visualKusok", "visualSchep", "visualKusokB",
            "visualSteklo", "visualKusokD", "visualPole",
        ].into_iter().enumerate() {
            for frame in 0..if row == 6 { 1 } else { 5 } {
                let slot = row * 5 + frame;
                let x = 424 + (slot % 11) * 48;
                let y = 883 + (slot / 11) * 54;
                self.checkpoints.draw(
                    &mut sheet, symbol, frame,
                    Transform::from_translate(x as f32, y as f32), 1.,
                );
            }
        }
        // Interact.step emits sign1 for 20 ticks, starting at frame 1.
        for frame in 0..20 {
            let x = 96 + frame % 5 * 192;
            let y = 1024 + 96 + frame / 5 * 192;
            self.checkpoints.draw(
                &mut sheet, "visualSign1", frame,
                Transform::from_translate(x as f32, y as f32), 1.,
            );
        }
        Some(super::sprites::SpriteImage {
            width: 1024,
            height: 1792,
            rgba: sheet.take(),
        })
    }

    pub fn decorations(
        &self,
        dst: &mut Pixmap,
        grid: &Grid,
        above_shadow: bool,
        [ox, oy]: [f32; 2],
    ) {
        for obj in &grid.1.decorations {
            if (obj.layer > 0) != above_shadow {
                continue;
            }
            let tr = Transform::from_row(obj.sx, 0., 0., obj.sy, obj.x - ox, obj.y - oy);
            self.props.draw(dst, &obj.symbol, obj.frame, tr, obj.alpha);
        }
    }

    pub fn spikes(&self, dst: &mut Pixmap, spikes: impl Iterator<Item = remains_data::Spike>) {
        for trap in spikes {
            let tr = Transform::from_translate(
                (trap.x as f32 + 0.5) * 40.,
                (trap.y + 1) as f32 * 40. - 1.,
            );
            let symbols = if trap.ceiling {
                ["vistrapfspikes", "vistrapfspikes2"]
            } else {
                ["vistrapspikes", "vistrapspikes2"]
            };
            for symbol in symbols {
                self.checkpoints.draw(dst, symbol, 0, tr, 1.);
            }
        }
    }

    pub fn fixtures(&self, dst: &mut Pixmap, grid: &Grid, [ox, oy]: [f32; 2]) {
        for d in &grid.1.devices {
            let (bank, symbol) = match d.id.as_str() {
                "indoor1" => (&self.props, "visindoor1"),
                "indoor2" => (&self.props, "visindoor2"),
                "indoor3" => (&self.props, "visindoor3"),
                "indoor4" => (&self.props, "visindoor4"),
                "knop3" => (&self.props, "visknop3"),
                "elpanel" => (&self.props, "viselpanel"),
                "wmap" => (&self.props, "viswmap"),
                "plant_exit" => (&self.props, "visexit"),
                _ => continue,
            };
            let tr = Transform::from_translate(
                (d.x as f32 + d.w as f32 * 0.5) * 40. - ox,
                (d.y + 1) as f32 * 40. - oy,
            );
            bank.draw(dst, symbol, 0, tr, 1.);
        }
    }

    // @as3 partial fe.graph.Grafon.drawLoc | Static light overlays from the corresponding back_*_l clips. No dynamic occlusion.
    pub fn lights(&self, dst: &mut Pixmap, grid: &Grid) {
        let mut light = None;
        for obj in &grid.1.decorations {
            let name = light_symbol(&obj.symbol);
            if !self.props.clips.contains_key(&name) {
                continue;
            }
            let buf = light
                .get_or_insert_with(|| Pixmap::new(dst.width(), dst.height()).expect("room size"));
            self.props.draw(
                buf,
                &name,
                obj.frame,
                Transform::from_row(obj.sx, 0., 0., obj.sy, obj.x, obj.y),
                obj.alpha,
            );
        }
        if let Some(light) = light {
            for (c, l) in dst
                .data_mut()
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(light.data().as_chunks::<4>().0)
            {
                if l[3] == 0 {
                    continue;
                }
                for i in 0..3 {
                    let glow = (u16::from(l[i]) * (255 - u16::from(c[i])) / 510) as u8;
                    c[i] = c[i].saturating_add(glow).min(c[3]);
                }
            }
        }
    }

    /// Extract world-space light emitters from decorations that have a matching `back_*_l` clip.
    pub fn light_emitters(&self, grid: &Grid) -> Vec<crate::textures::LightEmitter> {
        const SCRATCH: u32 = 512;
        const HALF: f32 = 256.0;
        let mut out = Vec::new();
        for obj in &grid.1.decorations {
            let name = light_symbol(&obj.symbol);
            if !self.props.clips.contains_key(&name) {
                continue;
            }
            let Some(mut buf) = Pixmap::new(SCRATCH, SCRATCH) else {
                continue;
            };
            self.props.draw(
                &mut buf,
                &name,
                obj.frame,
                Transform::from_row(obj.sx, 0., 0., obj.sy, HALF, HALF),
                1.0,
            );
            let mut sum_a = 0.0_f64;
            let mut sum_x = 0.0_f64;
            let mut sum_y = 0.0_f64;
            let mut sum_rgb = [0.0_f64; 3];
            let mut min_x = SCRATCH as f32;
            let mut max_x = 0.0_f32;
            let mut min_y = SCRATCH as f32;
            let mut max_y = 0.0_f32;
            for (i, px) in buf.data().as_chunks::<4>().0.iter().enumerate() {
                let a = f64::from(px[3]) / 255.0;
                if a <= 0.02 {
                    continue;
                }
                let x = (i % SCRATCH as usize) as f32;
                let y = (i / SCRATCH as usize) as f32;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                sum_a += a;
                sum_x += f64::from(x) * a;
                sum_y += f64::from(y) * a;
                // Stored premultiplied: accumulate raw channels weighted by alpha recovery.
                sum_rgb[0] += f64::from(px[0]) / 255.0;
                sum_rgb[1] += f64::from(px[1]) / 255.0;
                sum_rgb[2] += f64::from(px[2]) / 255.0;
            }
            if sum_a <= 1.0 {
                continue;
            }
            let cx = (sum_x / sum_a) as f32 - HALF;
            let cy = (sum_y / sum_a) as f32 - HALF;
            let span = (max_x - min_x).max(max_y - min_y);
            let radius = (span * 0.65).clamp(165.0, 360.0);
            let mut color = [
                (sum_rgb[0] / sum_a) as f32,
                (sum_rgb[1] / sum_a) as f32,
                (sum_rgb[2] / sum_a) as f32,
            ];
            let peak = color[0].max(color[1]).max(color[2]);
            let spread = peak - color[0].min(color[1]).min(color[2]);
            if peak > 0.01 {
                for ch in &mut color {
                    *ch /= peak;
                }
            }
            // Original white/neutral lamp clips look warm incandescent yellow in-game.
            if spread < 0.08 * peak.max(0.01) {
                color = [1.0, 0.84, 0.48];
            }
            let intensity = obj.alpha.clamp(0.1, 1.0);
            out.push(crate::textures::LightEmitter {
                x: obj.x + cx,
                y: obj.y + cy,
                radius,
                color: color.map(|c| c * intensity),
            });
            if out.len() >= 24 {
                break;
            }
        }
        out
    }

    pub fn tiles(&self, dst: &mut Pixmap, grid: &Grid, rear: bool, [ox, oy]: [f32; 2]) {
        for (i, t) in grid.0.iter().enumerate() {
            let x = (i % crate::WIDTH * 40) as f32 - ox;
            let y = (i / crate::WIDTH * 40) as f32 - oy;
            // Keep neighbouring clips whose artwork crosses a tile edge.
            if x < -80. || y < -80. || x > dst.width() as f32 + 40. || y > dst.height() as f32 + 40.
            {
                continue;
            }
            for (slot, &frame) in t.sprites.iter().enumerate() {
                if frame > 0 && t.rear[1 + slot] == rear {
                    let tr = Transform::from_translate(x, y);
                    self.level
                        .draw(dst, "tileFront", usize::from(frame - 1), tr, 1.);
                }
            }
        }
    }

    // @as3 partial fe.graph.Grafon.drawWater | Surface and submerged frames for each room type. Destruction updates pending.
    pub fn water(&self, kind: usize) -> Vec<u8> {
        let mut dst = Pixmap::new(40, 80).expect("constant water size");
        for row in 0..2 {
            self.level.draw(
                &mut dst,
                "tileVoda",
                kind * 2 + row,
                Transform::from_translate(0., (row * 40) as f32),
                1.,
            );
        }
        dst.take()
    }
}
