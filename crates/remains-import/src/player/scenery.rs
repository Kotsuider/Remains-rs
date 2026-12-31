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
#[derive(Default)]
struct Bank {
    clips: HashMap<String, Vec<Vec<Draw>>>,
    labels: HashMap<(String, String), usize>,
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
        for (name, id) in symbols {
            let Some(tags) = source.clips.get(&id) else {
                continue;
            };
            let mut frames = Vec::new();
            for (label, scene) in timeline(tags, 128) {
                if let Ok(label) = std::str::from_utf8(label)
                    && !label.is_empty()
                {
                    bank.labels
                        .entry((name.to_owned(), label.to_owned()))
                        .or_insert(frames.len());
                }
                let water = name == "tileVoda";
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
            bank.clips.insert(name.to_owned(), frames);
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

    pub fn background(&self, dst: &mut Pixmap, grid: &Grid) {
        for obj in &grid.1.decorations {
            let tr = Transform::from_row(obj.sx, 0., 0., obj.sy, obj.x, obj.y);
            self.props.draw(dst, &obj.symbol, obj.frame, tr, obj.alpha);
        }
        for trap in &grid.1.spikes {
            if !trap.enabled(grid) {
                continue;
            }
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
                "checkpoint" if d.uid.starts_with("plant_") => (&self.checkpoints, "vischeckpoint"),
                _ => continue,
            };
            let tr = Transform::from_translate(
                (d.x as f32 + d.w as f32 * 0.5) * 40.,
                (d.y + 1) as f32 * 40.,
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

    pub fn tiles(&self, dst: &mut Pixmap, grid: &Grid, rear: bool) {
        for (i, t) in grid.0.iter().enumerate() {
            for (slot, &frame) in t.sprites.iter().enumerate() {
                if frame > 0 && t.rear[1 + slot] == rear {
                    let tr = Transform::from_translate(
                        (i % crate::WIDTH * 40) as f32,
                        (i / crate::WIDTH * 40) as f32,
                    );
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
