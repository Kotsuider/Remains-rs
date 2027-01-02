//! Read bitmap symbols from the local texture bank, without running Flash.
use super::{
    Grid, HEIGHT, Materials, Result, WIDTH,
    abc::{Cursor, visit_tags},
};
use flate2::read::ZlibDecoder;
use std::{collections::HashMap, io::Read};
use zune_jpeg::{JpegDecoder, zune_core::bytestream::ZCursor};

const TILE: usize = remains_data::CELL as usize;
const LIMIT: usize = 128 * 1024 * 1024;

pub(crate) fn inflate(bytes: &[u8], len: usize) -> Result<Vec<u8>> {
    if len > LIMIT {
        return Err("Слишком большой блок SWF".into());
    }
    let mut buf = Vec::new();
    ZlibDecoder::new(bytes)
        .take(len as u64 + 1)
        .read_to_end(&mut buf)?;
    if buf.len() != len {
        return Err("Неверная длина распакованного блока SWF".into());
    }
    Ok(buf)
}

pub(crate) struct Bitmap {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Bitmap {
    pub(crate) fn pixmap(self) -> Result<tiny_skia::Pixmap> {
        let size = tiny_skia::IntSize::from_wh(self.width as u32, self.height as u32)
            .ok_or("Bad image size")?;
        tiny_skia::Pixmap::from_vec(self.rgba, size).ok_or_else(|| "Bad RGBA length".into())
    }
    pub(crate) fn decode(kind: u16, bytes: &[u8], tables: &[u8]) -> Result<Self> {
        let mut c = Cursor(bytes);
        if matches!(kind, 20 | 36) {
            if c.take(1)?[0] != 5 {
                return Err("Ожидался формат RGB32".into());
            }
            let width = c.u16()? as usize;
            let height = c.u16()? as usize;
            if width == 0 || height == 0 {
                return Err("Пустое изображение".into());
            }
            let mut rgba = inflate(c.0, width * height * 4)?;
            for px in rgba.as_chunks_mut::<4>().0 {
                px.rotate_left(1);
                if kind == 20 {
                    px[3] = 255;
                }
            }
            return Ok(Self {
                width,
                height,
                rgba,
            });
        }
        let combined;
        let jpeg = if kind == 35 {
            let size = c.u32()? as usize;
            c.take(size)?
        } else if kind == 6 && !tables.is_empty() {
            let start = tables.strip_suffix(&[255, 217]).unwrap_or(tables);
            combined = [start, bytes.strip_prefix(&[255, 216]).unwrap_or(bytes)].concat();
            &combined
        } else {
            bytes
        };
        let mut decoder = JpegDecoder::new(ZCursor::new(jpeg));
        decoder.decode_headers()?;
        let info = decoder.info().ok_or("Нет размеров JPEG")?;
        let (width, height) = (info.width as usize, info.height as usize);
        let count = width * height;
        if count == 0 || count > LIMIT / 4 {
            return Err("Недопустимый размер JPEG".into());
        }
        let rgb = decoder.decode()?;
        if rgb.len() != count * 3 {
            return Err("Ожидался RGB JPEG".into());
        }
        let alpha = if kind == 35 {
            Some(inflate(c.0, count)?)
        } else {
            None
        };
        let mut rgba = Vec::with_capacity(count * 4);
        for (i, pixel) in rgb.as_chunks::<3>().0.iter().enumerate() {
            let a = alpha.as_ref().map_or(255, |v| v[i]);
            // Lossless2 stores premultiplied colors. Use the same layout here.
            for &ch in pixel {
                rgba.push((u16::from(ch) * u16::from(a) / 255) as u8);
            }
            rgba.push(a);
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    fn pixel(&self, x: usize, y: usize) -> &[u8] {
        let offset = 4 * ((y % self.height) * self.width + x % self.width);
        &self.rgba[offset..offset + 4]
    }
}

pub struct LightEmitter {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub color: [f32; 3],
}

pub struct Textures {
    recessed: Vec<char>,
    scenery: Option<crate::player::scenery::Scenery>,
    pub checkpoint: Option<crate::player::sprites::SpriteImage>,
    walls: HashMap<String, Bitmap>,
    images: HashMap<(bool, char), Bitmap>,
}
fn color_filter(name: &str) -> [f32; 3] {
    remains_logic::color_filter(name).map(|x| x as f32)
}

fn tint(mut rgba: Vec<u8>, name: &str) -> Vec<u8> {
    let factors = color_filter(name);
    if factors != [1.; 3] {
        for px in rgba.as_chunks_mut::<4>().0 {
            for i in 0..3 {
                px[i] = ((f32::from(px[i]) * factors[i]) as u8).min(px[3]);
            }
        }
    }
    rgba
}

impl Textures {
    pub const WIDTH: u32 = (WIDTH * TILE) as u32;
    pub const HEIGHT: u32 = (HEIGHT * TILE) as u32;

    pub fn read(swf: &[u8], materials: &Materials) -> Result<Self> {
        let mut c = Cursor(swf);
        let signature = c.take(3)?;
        c.take(1)?;
        let size = (c.u32()? as usize)
            .checked_sub(8)
            .ok_or("Неверный размер SWF")?;
        let inflated;
        let body = match signature {
            b"CWS" => {
                inflated = inflate(c.0, size)?;
                &inflated[..]
            }
            b"FWS" if c.0.len() == size => c.0,
            _ => return Err("Неподдерживаемый банк текстур".into()),
        };
        let mut tags = HashMap::new();
        let mut symbols = HashMap::new();
        let mut tables = &[][..];
        visit_tags(body, |kind, bytes| {
            let mut c = Cursor(bytes);
            match kind {
                8 => tables = bytes,
                6 | 20 | 21 | 35 | 36 => {
                    tags.insert(c.u16()?, (kind, c.0));
                }
                76 => {
                    for _ in 0..c.u16()? {
                        let id = c.u16()?;
                        let n =
                            c.0.iter()
                                .position(|&v| v == 0)
                                .ok_or("Неполный SymbolClass")?;
                        let name = std::str::from_utf8(c.take(n)?)?;
                        c.take(1)?;
                        symbols.insert(name, id);
                    }
                }
                _ => (),
            }
            Ok(())
        })?;
        let mut images = HashMap::new();
        for (&key, name) in &materials.textures {
            let Some(&(kind, raw)) = symbols.get(name.as_str()).and_then(|id| tags.get(id)) else {
                continue;
            };
            let bitmap = Bitmap::decode(kind, raw, tables).map_err(|e| format!("{name} — {e}"))?;
            images.insert(key, bitmap);
        }
        if images.is_empty() {
            return Err("В texture.swf нет текстур материалов".into());
        }
        let mut walls = HashMap::new();
        for name in [
            "tBackWall",
            "tConcreteDirt",
            "tMossy",
            "tLeaking",
            "tDirt",
            "tCave",
        ] {
            if let Some(&(kind, raw)) = symbols.get(name).and_then(|id| tags.get(id)) {
                walls.insert(name.to_owned(), Bitmap::decode(kind, raw, tables)?);
            }
        }
        Ok(Self {
            recessed: materials.recessed.clone(),
            images,
            walls,
            scenery: None,
            checkpoint: None,
        })
    }

    pub fn load_scenery(&mut self, root: &std::path::Path, land: &crate::Land) -> Result<()> {
        let scenery = crate::player::scenery::Scenery::load(root, land)?;
        self.checkpoint = scenery.checkpoint_sheet();
        self.scenery = Some(scenery);
        Ok(())
    }

    pub fn object_atlas(&self, grid: &Grid) -> Vec<u8> {
        tint(
            self.scenery.as_ref().map_or_else(
                || vec![0; 1024 * crate::OBJECT_HEIGHT as usize * 4],
                |s| s.objects(grid),
            ),
            &grid.1.color,
        )
    }
    pub fn water(&self, grid: &Grid) -> Vec<u8> {
        tint(
            self.scenery
                .as_ref()
                .map_or_else(|| vec![0; 40 * 80 * 4], |s| s.water(grid.1.water_kind)),
            &grid.1.color,
        )
    }

    // @as3 partial fe.graph.Grafon.drawBackWall | Repeat the room wall or default concrete, excluding sky and cutout variants.
    fn backdrop(&self, grid: &Grid) -> tiny_skia::Pixmap {
        let mut dst =
            tiny_skia::Pixmap::new(Self::WIDTH, Self::HEIGHT).expect("constant room size");
        let wall = self
            .walls
            .get(&grid.1.wall)
            .or_else(|| self.walls.get("tBackWall"));
        let base_dark = (170 + grid.1.darkness).clamp(0, 255) as f32 / 255.0;
        let back_dim = (1.0 - base_dark * 0.52).clamp(0.15, 1.0);
        for (i, t) in grid.0.iter().enumerate() {
            let tex = t.back.and_then(|key| self.images.get(&(true, key)));
            let dim = if tex.is_some() {
                (back_dim * 1.25).min(1.0)
            } else {
                back_dim * 0.82
            };
            let has_overlay = tex.is_some();
            let Some(tex) = tex.or(wall) else { continue };
            let x0 = i % WIDTH * TILE;
            let y0 = i / WIDTH * TILE;
            for y in y0..y0 + TILE {
                let start = (y * WIDTH * TILE + x0) * 4;
                for (dx, out) in dst.data_mut()[start..start + TILE * 4]
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .enumerate()
                {
                    let c = tex.pixel(x0 + dx, y);
                    for j in 0..3 {
                        out[j] = (f32::from(c[j]) * dim) as u8;
                    }
                    out[3] = c[3];
                    // Grafon.drawBackWall precedes drawKusok. Both sources are premultiplied.
                    if c[3] < 255
                        && has_overlay
                        && grid.1.wall != "sky"
                        && let Some(base) = wall
                    {
                        let under = base.pixel(x0 + dx, y);
                        let weight = f32::from(255 - c[3]) / 255.;
                        for j in 0..3 {
                            out[j] = out[j].saturating_add(
                                (f32::from(under[j]) * back_dim * 0.82 * weight) as u8,
                            );
                        }
                        out[3] += (f32::from(under[3]) * weight) as u8;
                    }
                }
            }
        }
        for &id in &self.recessed {
            if self.images.contains_key(&(true, id)) && grid.0.iter().any(|t| t.back == Some(id)) {
                recess(&mut dst, grid, id);
            }
        }
        if let Some(s) = &self.scenery {
            s.decorations(&mut dst, grid, false, [0.; 2]);
            s.lights(&mut dst, grid);
        }
        dst
    }

    /// Extract up to 24 tinted room light emitters from `back_*_l` decoration clips.
    pub fn light_emitters(&self, grid: &Grid) -> Vec<LightEmitter> {
        let tint = color_filter(&grid.1.color);
        self.scenery
            .as_ref()
            .map_or_else(Vec::new, |s| s.light_emitters(grid))
            .into_iter()
            .map(|mut l| {
                for (c, t) in l.color.iter_mut().zip(tint) {
                    *c *= t;
                }
                l
            })
            .collect()
    }

    // @as3 partial fe.graph.Grafon.drawLoc | Material fills, back objects, layered stair and ladder clips. Border masks pending.
    pub fn compose(&self, grid: &Grid) -> Vec<u8> {
        self.region(grid, self.backdrop(grid), [0, 0], &mut None)
    }

    pub fn cache_room(&self, grid: &Grid) -> (RoomCache, Vec<u8>) {
        let back = self.backdrop(grid);
        let pixels = self.region(grid, back.clone(), [0, 0], &mut None);
        (
            RoomCache {
                back,
                tiles: grid.0.clone(),
                scratch: None,
            },
            pixels,
        )
    }

    fn region(
        &self,
        grid: &Grid,
        mut dst: tiny_skia::Pixmap,
        origin: [usize; 2],
        scratch: &mut Option<tiny_skia::Pixmap>,
    ) -> Vec<u8> {
        let offset = origin.map(|v| v as f32);
        let mut front = tiny_skia::Pixmap::new(dst.width(), dst.height()).expect("room region");
        self.materials_layer(&mut front, grid, false, origin);
        if let Some(s) = &self.scenery {
            s.tiles(&mut front, grid, false, offset);
        }
        cast_shadow(&mut dst, &front);
        if let Some(s) = &self.scenery {
            s.decorations(&mut dst, grid, true, offset);
            let [x, y] = origin;
            let (w, h) = (dst.width() as usize, dst.height() as usize);
            let mut spikes = grid
                .1
                .spikes
                .iter()
                .copied()
                .filter(|t| {
                    t.enabled(grid)
                        && t.x * TILE + 3 * TILE >= x
                        && t.y * TILE + 3 * TILE >= y
                        && t.x * TILE <= x + w + 2 * TILE
                        && t.y * TILE <= y + h + 2 * TILE
                })
                .peekable();
            // The spike outlines need original SWF coordinates for exact
            // subpixel coverage. Allocate scratch space only near spikes.
            if origin != [0, 0] && spikes.peek().is_some() {
                let full = scratch.get_or_insert_with(|| {
                    tiny_skia::Pixmap::new(Self::WIDTH, Self::HEIGHT).unwrap()
                });
                let stride = Self::WIDTH as usize * 4;
                let row = w * 4;
                let start = y * stride + x * 4;
                for (src, out) in dst
                    .data()
                    .chunks_exact(row)
                    .zip(full.data_mut()[start..].chunks_mut(stride))
                {
                    out[..row].copy_from_slice(src);
                }
                s.spikes(full, spikes);
                for (src, out) in full.data()[start..]
                    .chunks(stride)
                    .zip(dst.data_mut().chunks_exact_mut(row))
                {
                    out.copy_from_slice(&src[..row]);
                }
            } else {
                s.spikes(&mut dst, spikes);
            }
            s.fixtures(&mut dst, grid, offset);
        }
        self.materials_layer(&mut dst, grid, true, origin);
        if let Some(s) = &self.scenery {
            s.tiles(&mut dst, grid, true, offset);
        }
        dst.draw_pixmap(
            0,
            0,
            front.as_ref(),
            &Default::default(),
            Default::default(),
            None,
        );
        tint(dst.take(), &grid.1.color)
    }

    fn materials_layer(
        &self,
        dst: &mut tiny_skia::Pixmap,
        grid: &Grid,
        rear: bool,
        [ox, oy]: [usize; 2],
    ) {
        for (i, t) in grid.0.iter().enumerate() {
            if t.rear[0] != rear {
                continue;
            }
            let Some(tex) = t.front.and_then(|k| self.images.get(&(false, k))) else {
                continue;
            };
            let x0 = i % WIDTH * TILE;
            let y0 = i / WIDTH * TILE;
            if x0 < ox
                || y0 < oy
                || x0 >= ox + dst.width() as usize
                || y0 >= oy + dst.height() as usize
            {
                continue;
            }
            let height = if t.shelf && t.phis == 0 { 12 } else { TILE };
            for y in y0 + usize::from(t.quarter) * TILE / 4..y0 + height {
                let start = ((y - oy) * dst.width() as usize + x0 - ox) * 4;
                for (dx, out) in dst.data_mut()[start..start + TILE * 4]
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .enumerate()
                {
                    let p = tex.pixel(x0 + dx, y);
                    let inv = 255 - u16::from(p[3]);
                    for j in 0..4 {
                        out[j] = p[j].saturating_add((u16::from(out[j]) * inv / 255) as u8);
                    }
                }
            }
        }
    }
}

/// Only the current room retains its lit background. Gates and damage change
/// the foreground, never the wall, static lights or room colour.
pub struct RoomCache {
    back: tiny_skia::Pixmap,
    tiles: Box<[crate::Tile; WIDTH * HEIGHT]>,
    scratch: Option<tiny_skia::Pixmap>,
}

#[derive(Clone, Copy)]
struct Area {
    x: usize,
    y: usize,
    right: usize,
    bottom: usize,
}
impl Area {
    fn grow(self, n: usize) -> Self {
        Self {
            x: self.x.saturating_sub(n),
            y: self.y.saturating_sub(n),
            right: (self.right + n).min(WIDTH),
            bottom: (self.bottom + n).min(HEIGHT),
        }
    }
    fn rect(self) -> tiny_skia::IntRect {
        tiny_skia::IntRect::from_xywh(
            (self.x * TILE) as i32,
            (self.y * TILE) as i32,
            ((self.right - self.x) * TILE) as u32,
            ((self.bottom - self.y) * TILE) as u32,
        )
        .unwrap()
    }
    fn include(areas: &mut Vec<Self>, x: usize, y: usize, pad: usize) {
        let mut a = Self {
            x,
            y,
            right: x + 1,
            bottom: y + 1,
        }
        .grow(pad);
        let mut i = 0;
        while i < areas.len() {
            let b = areas[i];
            if a.x <= b.right && b.x <= a.right && a.y <= b.bottom && b.y <= a.bottom {
                areas.swap_remove(i);
                a = Self {
                    x: a.x.min(b.x),
                    y: a.y.min(b.y),
                    right: a.right.max(b.right),
                    bottom: a.bottom.max(b.bottom),
                };
                i = 0;
            } else {
                i += 1;
            }
        }
        areas.push(a);
    }
}

impl RoomCache {
    /// Coalesce nearby edits but keep distant impacts independent. Pass the
    /// padded row stride to the uploader to avoid a second copy of the pixels.
    pub fn update(
        &mut self,
        bank: &Textures,
        grid: &Grid,
        mut upload: impl FnMut([u32; 2], [u32; 2], u32, &[u8]),
    ) {
        let mut areas = Vec::new();
        let visual = |t: &crate::Tile| {
            (
                t.sprites,
                t.front.map(|id| (id, t.quarter, t.shelf && t.phis == 0)),
                t.rear,
            )
        };
        for (i, (a, b)) in self.tiles.iter().zip(grid.0.iter()).enumerate() {
            if visual(a) != visual(b) {
                // Three 8px blur passes and a 7px drop. Allow extra
                // overhang for SWF clips extending outside their cell.
                let pad = if a.sprites != b.sprites { 2 } else { 1 };
                Area::include(&mut areas, i % WIDTH, i / WIDTH, pad);
            }
        }
        for spike in &grid.1.spikes {
            if let Some(i) = spike.anchor {
                let t = self.tiles[i];
                if (t.phis != 0 || t.shelf) != spike.enabled(grid) {
                    Area::include(&mut areas, spike.x, spike.y, 2);
                }
            }
        }
        self.tiles.copy_from_slice(&grid.0[..]);
        for area in areas {
            // Shadow samples need a further 31 pixels beyond the output.
            let outer = area.grow(1).rect();
            let inner = area.rect();
            let back = self.back.clone_rect(outer).unwrap();
            let rgba = bank.region(
                grid,
                back,
                [outer.x() as usize, outer.y() as usize],
                &mut self.scratch,
            );
            let stride = outer.width() * 4;
            let start =
                (inner.y() - outer.y()) as u32 * stride + (inner.x() - outer.x()) as u32 * 4;
            upload(
                [inner.x() as u32, inner.y() as u32],
                [inner.width(), inner.height()],
                stride,
                &rgba[start as usize..],
            );
        }
    }
}

// Grafon.dsFilter: black, 75%, 7 px down, blur 16, quality 3.
// Blur the rendered alpha once per room, including transparent edges and slopes.
fn cast_shadow(back: &mut tiny_skia::Pixmap, front: &tiny_skia::Pixmap) {
    let w = front.width() as usize;
    let h = front.height() as usize;
    let mut mask: Vec<u8> = front
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p[3])
        .collect();
    blur::<8>(&mut mask, w, h);
    for (px, a) in back
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .skip(7 * w)
        .zip(mask)
    {
        let factor = 1020 - 3 * u32::from(a);
        for c in &mut px[..3] {
            *c = ((u32::from(*c) * factor + 510) / 1020) as u8;
        }
    }
}

// Material.fils["dyrka"]: inner shadow (10 px at 70 degrees) and a 2 px bevel.
// Each material casts along its outer contour, including concave corners.
fn recess(dst: &mut tiny_skia::Pixmap, grid: &Grid, id: char) {
    let w = dst.width() as usize;
    let h = dst.height() as usize;
    let mut mask = vec![0u8; w * h];
    for (i, t) in grid.0.iter().enumerate() {
        if t.back != Some(id) {
            continue;
        }
        let start = i / WIDTH * TILE * w + i % WIDTH * TILE;
        for dy in 0..TILE {
            let row = start + dy * w;
            mask[row..row + TILE].fill(255);
        }
    }
    let mut soft = mask.clone();
    blur::<5>(&mut soft, w, h);
    for (i, px) in dst.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if mask[i] == 0 {
            continue;
        }
        let (x, y) = (i % w, i / w);
        let sample = |buf: &[u8], dx: isize, dy: isize| {
            let sx = x.wrapping_add_signed(dx);
            let sy = y.wrapping_add_signed(dy);
            if sx < w && sy < h {
                i32::from(buf[sy * w + sx])
            } else {
                0
            }
        };
        let light = sample(&soft, -3, -9);
        let bevel = sample(&mask, 1, 2) - sample(&mask, -1, -2);
        let alpha = i32::from(px[3]);
        for c in &mut px[..3] {
            let shaded = i32::from(*c) * light / 255;
            *c = (shaded
                + if bevel < 0 {
                    (alpha - shaded) * 3 / 10
                } else if bevel > 0 {
                    -shaded * 3 / 10
                } else {
                    0
                }) as u8;
        }
    }
}

fn blur<const R: usize>(mask: &mut [u8], w: usize, h: usize) {
    let mut tmp = vec![0; mask.len()];
    for _ in 0..3 {
        blur_transpose::<R>(mask, &mut tmp, w, h);
        blur_transpose::<R>(&tmp, mask, h, w);
    }
}

// Sliding box with transparent padding. Transpose for the next axis.
fn blur_transpose<const R: usize>(src: &[u8], dst: &mut [u8], width: usize, height: usize) {
    let radius = R as u16;
    for (y, row) in src.chunks_exact(width).enumerate() {
        let mut sum: u16 = row.iter().take(R).map(|&v| u16::from(v)).sum();
        for x in 0..width {
            if let Some(&v) = row.get(x + R) {
                sum += u16::from(v);
            }
            dst[x * height + y] = ((sum + radius) / (radius * 2 + 1)) as u8;
            if x >= R {
                sum -= u16::from(row[x - R]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recessed_panels_share_edges() {
        let mut grid = Grid::default();
        grid.0[WIDTH + 1].back = Some('O');
        grid.0[WIDTH + 2].back = Some('O');
        let mut dst = tiny_skia::Pixmap::new(Textures::WIDTH, Textures::HEIGHT).unwrap();
        dst.fill(tiny_skia::Color::WHITE);
        recess(&mut dst, &grid, 'O');
        let red = |x, y| dst.pixel(x, y).unwrap().red();
        assert!(red(80, 43) < red(80, 53));
        assert!(red(43, 65) < red(60, 65));
        assert_eq!(red(79, 65), 255);
        assert_eq!(red(80, 65), 255);
        assert_eq!(red(39, 65), 255);
    }

    #[test]
    fn shadow_follows_alpha_and_falls_downward() {
        use tiny_skia::{Color, Pixmap};
        let mut back = Pixmap::new(120, 100).unwrap();
        back.fill(Color::WHITE);
        let mut front = back.clone();
        for row in front.data_mut().as_chunks_mut::<{ 120 * 4 }>().0 {
            row[60 * 4..].fill(0);
        }
        front.data_mut()[50 * 120 * 4..].fill(0);
        cast_shadow(&mut back, &front);
        let red = |x, y| back.pixel(x, y).unwrap().red();
        assert_eq!(red(30, 32), 64);
        assert!(red(30, 50) < red(30, 57) && red(30, 57) < red(30, 64));
        assert!(red(60, 32) < red(70, 32));
        assert_eq!(red(90, 32), 255);
        assert_eq!(back.pixel(30, 32).unwrap().alpha(), 255);
    }

    #[test]
    fn malformed_bank_is_rejected() {
        assert!(Textures::read(b"CWS\x0f\xff\xff\xff\xff", &Materials::default()).is_err());
        assert!(Bitmap::decode(36, &[5, 0, 0, 0, 0], &[]).is_err());
    }

    #[test]
    #[ignore = "requires REMAINS_GAME pointing to the base installation"]
    fn installed_room_patches() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, mats) = crate::load_land(&root).unwrap();
        let mut bank =
            Textures::read(&std::fs::read(root.join("texture.swf")).unwrap(), &mats).unwrap();
        bank.load_scenery(&root, &land).unwrap();
        let mut g = land[&(4, 0)].grid.clone();
        let check = |cache: &mut RoomCache, pixels: &mut [u8], g: &Grid, door: bool| {
            let mut n = 0;
            let start = std::time::Instant::now();
            cache.update(&bank, g, |[x, y], [w, h], stride, data| {
                n += 1;
                for line in 0..h {
                    let a = ((y + line) * Textures::WIDTH + x) as usize * 4;
                    let b = (line * stride) as usize;
                    pixels[a..a + w as usize * 4].copy_from_slice(&data[b..b + w as usize * 4]);
                }
            });
            let elapsed = start.elapsed();
            let full = bank.compose(g);
            let diff = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .zip(full.as_chunks::<4>().0)
                .filter(|(a, b)| a != b)
                .count();
            eprintln!("patches {n} elapsed {elapsed:?} differing pixels {diff}");
            assert_eq!(n == 0, door);
            assert_eq!(diff, 0);
        };
        let (mut cache, mut pixels) = bank.cache_room(&g);
        let d =
            g.1.devices
                .iter()
                .find(|d| d.id == "door3" && d.x == 43)
                .unwrap();
        for y in d.y..d.y + d.h {
            for x in d.x..d.x + d.w {
                g.0[y * WIDTH + x].phis = 1;
            }
        }
        check(&mut cache, &mut pixels, &g, true);
        g.0.clone_from(&land[&(4, 0)].grid.0);
        check(&mut cache, &mut pixels, &g, true);
        let break_tile = |t: &mut crate::Tile| {
            t.phis = 0;
            t.shelf = false;
            t.front = None;
            t.sprites = [0, 0];
            t.quarter = 0;
        };
        let i =
            g.0.iter()
                .position(|t| {
                    !t.indestructible && t.hp > 0 && (t.front.is_some() || t.sprites != [0, 0])
                })
                .unwrap();
        break_tile(&mut g.0[i]);
        check(&mut cache, &mut pixels, &g, false);
        for i in [
            0,
            WIDTH - 1,
            WIDTH * HEIGHT - 1,
            WIDTH * 12 + 24,
            WIDTH * 12 + 25,
        ] {
            g.0[i].front = Some('D');
            g.0[i].quarter = 1;
        }
        check(&mut cache, &mut pixels, &g, false);
        for t in g.0.iter_mut().filter(|t| t.sprites != [0, 0]).take(4) {
            break_tile(t);
        }
        check(&mut cache, &mut pixels, &g, false);
        for (coord, room) in &land {
            let mut g = room.grid.clone();
            let anchor =
                g.1.spikes
                    .iter()
                    .filter(|s| s.enabled(&g))
                    .find_map(|s| s.anchor);
            let Some(i) = anchor.or_else(|| {
                g.0.iter()
                    .enumerate()
                    .filter(|(_, t)| {
                        !t.indestructible && t.hp > 0 && (t.front.is_some() || t.sprites != [0, 0])
                    })
                    .min_by_key(|(i, _)| {
                        (i % WIDTH).abs_diff(WIDTH / 2) + (i / WIDTH).abs_diff(HEIGHT / 2)
                    })
                    .map(|(i, _)| i)
            }) else {
                continue;
            };
            let (mut cache, mut pixels) = bank.cache_room(&g);
            break_tile(&mut g.0[i]);
            eprint!("{coord:?} tile {i} spike {anchor:?} ");
            check(&mut cache, &mut pixels, &g, false);
        }
    }

    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_textures() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, mats) = crate::load_land(&root).unwrap();
        let mut bank =
            Textures::read(&std::fs::read(root.join("texture.swf")).unwrap(), &mats).unwrap();
        for id in ['O', 'S'] {
            assert!(bank.recessed.contains(&id) && bank.images.contains_key(&(true, id)));
        }
        let grid = &land[&(3, 0)].grid;
        let mut bare = grid.clone();
        let k = grid.0.iter().position(|t| t.back == Some('K')).unwrap();
        bare.0[k].back = None;
        let mesh = bank.backdrop(grid);
        let wall = bank.backdrop(&bare);
        let alpha = &bank.images[&(true, 'K')];
        let mut holes = 0;
        for y in k / WIDTH * TILE..(k / WIDTH + 1) * TILE {
            for x in k % WIDTH * TILE..(k % WIDTH + 1) * TILE {
                if alpha.pixel(x, y)[3] == 0 {
                    let i = y * WIDTH * TILE + x;
                    assert_eq!(mesh.pixels()[i], wall.pixels()[i]);
                    holes += 1;
                }
            }
        }
        assert!(holes > 0 && holes < TILE * TILE);
        assert_eq!(land.len(), 20);
        bank.load_scenery(&root, &land).unwrap();
        let sheet = &bank.checkpoint.as_ref().unwrap().rgba;
        assert!(
            land.values()
                .any(|r| r.grid.1.devices.iter().any(|d| d.marked))
        );
        let sign = |frame: usize| {
            let x = frame % 5 * 192;
            let y = 1024 + frame / 5 * 192;
            (y..y + 192)
                .flat_map(|row| {
                    let i = (row * 1024 + x) * 4;
                    sheet[i..i + 192 * 4]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| p[3])
                })
                .collect::<Vec<_>>()
        };
        assert!(sign(5).iter().any(|&a| a > 0));
        assert_ne!(sign(5), sign(12), "sign arrows must move");
        let mut shine = Vec::new();
        for slot in 0..11 {
            let mut count = 0;
            for dy in 0..64 {
                for dx in 0..44 {
                    if sheet[((slot * 64 + dy) * 1024 + 952 + dx) * 4 + 3] != 0 {
                        assert!(
                            dx > 0 && dx < 43 && dy > 0 && dy < 63,
                            "clipped shine {slot}"
                        );
                        count += 1;
                    }
                }
            }
            shine.push(count);
        }
        assert!(shine.iter().all(|n| *n > 0), "{shine:?}");
        assert!(shine.windows(2).any(|p| p[0] != p[1]));
        for slot in 0..31 {
            let x = 400 + (slot % 11) * 48;
            let y = 856 + (slot / 11) * 54;
            let mut visible = false;
            for dy in 0..54 {
                for dx in 0..48 {
                    if sheet[((y + dy) * 1024 + x + dx) * 4 + 3] != 0 {
                        assert!(
                            dx > 0 && dx < 47 && dy > 0 && dy < 53,
                            "clipped debris {slot}"
                        );
                        visible = true;
                    }
                }
            }
            assert!(visible, "empty debris {slot}");
        }
        let pixel = |frame: usize, x: usize, y: usize| {
            let at = ((frame / 7 * 120 + y) * 1024 + frame % 7 * 132 + x) * 4;
            &sheet[at..at + 4]
        };
        for slot in [46, 48] {
            assert!(
                (80..120).any(|y| (46..86).any(|x| pixel(slot, x, y) != pixel(slot + 1, x, y)))
            );
        }
        assert!((57..63).any(|y| (10..110).any(|x| pixel(50, x, y)[3] > 0)));
        // At open, the dark screen and light keyboard must be visible through the shutters.
        assert_ne!(pixel(0, 60, 32), pixel(14, 60, 32));
        assert!(pixel(44, 49, 32)[1] < 65);
        assert!(pixel(44, 60, 90)[1] > 60);
        assert!((20..50).any(|y| (52..80).any(|x| {
            let rgba = pixel(44, x, y);
            rgba[0] > 200 && rgba[2] > 200
        })));
        let mut missing = std::collections::BTreeSet::new();
        for room in land.values() {
            let atlas = bank.object_atlas(&room.grid);
            for (i, b) in room.grid.1.boxes.iter().enumerate() {
                if matches!(b.spec.id.as_str(), "knop1" | "knop2") {
                    continue; // Covered by the animated fixture checks above.
                }
                let x = i % 8 * 128;
                let y = i / 8 * 128;
                if !(y..y + 128)
                    .any(|row| (x..x + 128).any(|col| atlas[4 * (row * 1024 + col) + 3] > 0))
                {
                    missing.insert(b.spec.id.clone());
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
        let grid = &land[&(2, 0)].grid;
        let gate = grid
            .1
            .devices
            .iter()
            .filter(|d| d.gate)
            .position(|d| d.uid == "begDoor")
            .unwrap()
            + grid.1.boxes.len();
        let atlas = bank.object_atlas(grid);
        let x = gate % 8 * 128;
        let y = gate / 8 * 128;
        let pixels = |offset: usize| {
            (y + offset..y + offset + 128)
                .flat_map(|row| {
                    atlas[(row * 1024 + x) * 4..(row * 1024 + x + 128) * 4]
                        .iter()
                        .copied()
                })
                .collect::<Vec<_>>()
        };
        let opened = pixels(crate::OBJECT_ROWS * 128);
        assert!(opened.as_chunks::<4>().0.iter().any(|rgba| rgba[3] > 0));
        assert_ne!(opened, pixels(0));
        assert_eq!(bank.images.len(), mats.textures.len());
        let grid = &land[&(1, 0)].grid;
        let image = bank.compose(grid);
        assert_eq!(image.len(), 1920 * 1000 * 4);
        assert!(image.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count() > 788 * 1600);
        assert_ne!(
            bank.images[&(false, 'C')].rgba,
            bank.images[&(true, 'C')].rgba
        );
    }
}
