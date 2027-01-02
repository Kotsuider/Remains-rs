//! First-frame SWF display list plus children created by AS3 constructors.
use super::super::font::SwfFont;
use super::{UiSkins, shapes};
use fontdue::Font;
use remains_logic::{Result, Runtime, V};
use std::collections::HashMap;
use swf::{ColorTransform, Matrix, TextAlign, Twips};
use tiny_skia::{Mask, MaskType, Pixmap, Transform};

// Logical viewport from PipBuck.visX / visY.
pub const WIDTH: u32 = 1200;
pub const HEIGHT: u32 = 800;
#[derive(Clone, Debug)]
struct Field {
    embedded: Option<u16>,
    rect: [f32; 4],
    size: f32,
    align: TextAlign,
    color: swf::Color,
}
#[derive(Clone, Debug, Default)]
pub(super) struct Art {
    pub colors: HashMap<u16, usize>,
    pub tints: [Option<ColorTransform>; 5],
    pub bounds: HashMap<u16, [f32; 4]>,
    pub layers: HashMap<u16, Vec<shapes::Layer>>,
    pub images: HashMap<u16, Pixmap>,
    pub fonts: HashMap<u16, std::sync::Arc<SwfFont>>,
    fields: HashMap<u16, Field>,
}
impl Art {
    fn typeface<'a>(&'a self, field: &Field, system: &'a Font) -> Typeface<'a> {
        Typeface {
            system,
            embedded: field
                .embedded
                .and_then(|id| self.fonts.get(&id))
                .map(|f| f.as_ref()),
        }
    }

    pub fn add_field(&mut self, t: &swf::EditText<'_>) {
        let b = t.bounds();
        let px = |n: Twips| n.to_pixels() as f32;
        self.fields.insert(
            t.id(),
            Field {
                embedded: t.font_id().filter(|_| t.use_outlines()),
                rect: [px(b.x_min), px(b.y_min), px(b.x_max), px(b.y_max)],
                size: t.height().map(px).unwrap_or(14.),
                align: t.layout().map(|l| l.align).unwrap_or_default(),
                color: t.color().copied().unwrap_or(swf::Color::WHITE),
            },
        );
    }
}
pub(super) fn labels(out: &mut HashMap<String, String>, xml: &str) -> crate::Result<()> {
    use quick_xml::{Reader, events::Event};
    // Resolve these tokens against the current Ctr bindings when showing the note.
    fn binding(key: &[u8]) -> String {
        format!("{{{}}}", String::from_utf8_lossy(key))
    }
    let mut r = Reader::from_str(xml);
    let mut entry = None;
    let mut keys = Vec::new();
    loop {
        match r.read_event()? {
            Event::Start(e)
                if matches!(
                    e.name().as_ref(),
                    b"pip"
                        | b"key"
                        | b"gui"
                        | b"item"
                        | b"weapon"
                        | b"armor"
                        | b"txt"
                        | b"map"
                        | b"eff"
                        | b"obj"
                        | b"unit"
                ) || (e.name().as_ref() == b"info" && e.try_get_attribute("id")?.is_some()) =>
            {
                keys.clear();
                if e.name().as_ref() == b"txt" {
                    for attr in ["s1", "s2", "s3"] {
                        if let Some(k) = e.try_get_attribute(attr)? {
                            keys.push(binding(k.value.as_ref()));
                        }
                    }
                }
                if let Some(id) = e.try_get_attribute("id")? {
                    entry = Some(format!(
                        "{}.{}",
                        std::str::from_utf8(e.name().as_ref())?,
                        std::str::from_utf8(&id.value)?
                    ));
                    if e.name().as_ref() == b"txt"
                        && let Some(imp) = e.try_get_attribute("imp")?
                    {
                        out.insert(
                            format!("{}.imp", entry.as_deref().unwrap()),
                            imp.unescape_value()?.into_owned(),
                        );
                    }
                }
            }
            Event::End(e)
                if matches!(
                    e.name().as_ref(),
                    b"pip"
                        | b"key"
                        | b"gui"
                        | b"item"
                        | b"weapon"
                        | b"armor"
                        | b"txt"
                        | b"map"
                        | b"eff"
                        | b"obj"
                        | b"unit"
                ) || (e.name().as_ref() == b"info"
                    && entry
                        .as_deref()
                        .is_some_and(|k: &str| k.starts_with("info."))) =>
            {
                entry = None
            }
            Event::Start(e) if matches!(e.name().as_ref(), b"n" | b"info") && entry.is_some() => {
                let mut k = entry.clone().unwrap();
                if e.name().as_ref() == b"info" {
                    k.push_str(".info");
                }
                let raw = r.read_text(e.name())?;
                if k.starts_with("txt.") && raw.contains("<r") {
                    let mut parts = Reader::from_str(&raw);
                    let mut lines = Vec::new();
                    loop {
                        match parts.read_event()? {
                            Event::Start(node) if matches!(node.name().as_ref(), b"t" | b"r") => {
                                let content = parts.read_text(node.name())?;
                                let mut line = quick_xml::escape::unescape(&content)?
                                    .trim()
                                    .replace("[br]", "\n");
                                for (i, key) in ["s1", "s2", "s3"].iter().enumerate() {
                                    if let Some(value) = node.try_get_attribute(*key)? {
                                        line = line.replace(
                                            &format!("@{}", i + 1),
                                            &binding(value.value.as_ref()),
                                        );
                                    }
                                }
                                if node.name().as_ref() == b"t" {
                                    out.insert(k.clone(), line);
                                } else {
                                    lines.push(
                                        line.split('|').next().unwrap_or_default().to_owned(),
                                    );
                                }
                            }
                            Event::Eof => break,
                            _ => (),
                        }
                    }
                    if !lines.is_empty() {
                        out.entry(k.clone()).or_insert_with(|| lines[0].clone());
                        out.insert(format!("{k}.info"), lines.join("\n"));
                    }

                    continue;
                }
                let mut label = quick_xml::escape::unescape(&raw)?.trim().to_owned();
                if k.starts_with("txt.") {
                    label = label.replace("[br]", "\n");
                    for (i, key) in keys.iter().enumerate() {
                        label = label.replace(&format!("@{}", i + 1), key);
                    }
                }
                out.insert(k, label);
            }
            Event::Eof => break,
            _ => (),
        }
    }
    Ok(())
}
struct Hit {
    action: String,
    target: V,
    bounds: [f32; 4],
}
type ResolveHit<'a> = dyn Fn(&Runtime, &V) -> Result<Option<String>> + 'a;

#[derive(Clone, Debug)]
struct Slider {
    id: String,
    bounds: [f32; 4],
    start_x: f32,
    end: f32,
    track: f32,
    thumb: f32,
}
impl Slider {
    fn value_at(&self, x: f32) -> f32 {
        let span = (self.track - self.thumb).max(1.);
        let along = x - self.start_x - self.end - self.thumb * 0.5;
        (along / span * 100.).clamp(0., 100.)
    }
}

pub struct Canvas {
    font: Font,
    pixels: Pixmap,
    hits: Vec<Hit>,
    sliders: Vec<Slider>,
}
impl Canvas {
    pub fn new() -> crate::Result<Self> {
        let dir = std::path::PathBuf::from(
            std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into()),
        )
        .join("Fonts");
        let bytes = std::fs::read(dir.join("arial.ttf"))
            .or_else(|_| std::fs::read(dir.join("segoeui.ttf")))?;
        Ok(Self {
            font: Font::from_bytes(bytes, fontdue::FontSettings::default())?,
            pixels: Pixmap::new(WIDTH, HEIGHT).unwrap(),
            hits: vec![],
            sliders: vec![],
        })
    }
    pub fn title_background(&mut self, ui: &UiSkins) {
        self.hits.clear();
        self.sliders.clear();
        if let Some(bg) = &ui.menu_bg {
            self.pixels.data_mut().copy_from_slice(&bg.image.rgba);
        } else {
            self.pixels.fill(tiny_skia::Color::BLACK);
        }
    }
    pub fn portrait(&mut self, rgba: &[u8], x: f32, y: f32, scale: f32) {
        let size = super::super::SIZE * super::super::PORTRAIT_SCALE;
        let ratio = scale / super::super::PORTRAIT_SCALE as f32;
        if let Some(image) = tiny_skia::PixmapRef::from_bytes(rgba, size, size) {
            let paint = tiny_skia::PixmapPaint {
                quality: tiny_skia::FilterQuality::Bilinear,
                ..Default::default()
            };
            self.pixels.draw_pixmap(
                0,
                0,
                image,
                &paint,
                Transform::from_row(ratio, 0., 0., ratio, x - 80. * scale, y - 120. * scale),
                None,
            );
        }
    }
    pub fn rect(&mut self, [l, t, r, b]: [f32; 4], [red, g, blue, a]: [u8; 4]) {
        if let Some(rect) = tiny_skia::Rect::from_ltrb(l, t, r, b) {
            let mut paint = tiny_skia::Paint::default();
            paint.set_color_rgba8(red, g, blue, a);
            self.pixels
                .fill_rect(rect, &paint, Transform::identity(), None);
        }
    }
    pub fn caption(&mut self, [l, t, r, b]: [f32; 4], text: &str, color: [u8; 3], size: f32) {
        let width: f32 = text
            .chars()
            .map(|ch| glyph_font(&self.font, ch).metrics(ch, size).advance_width)
            .sum();
        self.overlay_text(
            (l + r) * 0.5,
            (t + b) * 0.5,
            text,
            color,
            1.,
            size / 18. * ((r - l) / width.max(1.)).min(1.),
        );
    }
    pub fn rgba(&self) -> &[u8] {
        self.pixels.data()
    }
    pub fn slider_at(&self, x: f32, y: f32) -> Option<(String, f32)> {
        self.sliders
            .iter()
            .rev()
            .find(|slider| {
                let b = slider.bounds;
                x >= b[0] && y >= b[1] && x < b[2] && y < b[3]
            })
            .map(|slider| (slider.id.clone(), slider.value_at(x)))
    }
    pub fn slider_value(&self, id: &str, x: f32) -> Option<f32> {
        self.sliders
            .iter()
            .find(|slider| slider.id == id)
            .map(|slider| slider.value_at(x))
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<&str> {
        self.hits
            .iter()
            .rev()
            .find(|hit| {
                let b = hit.bounds;
                x >= b[0] && y >= b[1] && x < b[2] && y < b[3]
            })
            .map(|hit| hit.action.as_str())
    }
    pub fn action_bounds(&self, action: &str) -> Option<[f32; 4]> {
        self.hits
            .iter()
            .find(|h| h.action == action)
            .map(|h| h.bounds)
    }
    pub fn outline_row(&mut self, action: &str) {
        let Some(hit) = self.hits.iter().find(|h| h.action == action) else {
            return;
        };
        let [l, t, r, b] = hit.bounds.map(f32::round);
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(0, 255, 190, 255);
        for (x, y, w, h) in [
            (l, t, r - l, 1.),
            (l, b - 1., r - l, 1.),
            (l, t, 1., b - t),
            (r - 1., t, 1., b - t),
        ] {
            if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, w, h) {
                self.pixels
                    .fill_rect(rect, &paint, Transform::identity(), None);
            }
        }
    }

    pub fn target(&self, action: &str) -> Option<V> {
        self.hits
            .iter()
            .rev()
            .find(|h| h.action == action)
            .map(|h| h.target.clone())
    }
    pub fn render(&mut self, ui: &UiSkins, c: &Runtime, root: V) -> Result<()> {
        self.render_with_hits(ui, c, root, &|_, _| Ok(None))
    }
    pub fn render_with_hits(
        &mut self,
        ui: &UiSkins,
        c: &Runtime,
        root: V,
        resolve: &ResolveHit<'_>,
    ) -> Result<()> {
        self.paint(ui, c, root, "visPipBuck", resolve)
    }
    pub fn weapon_width(&self, ui: &UiSkins, text: &str) -> f64 {
        let part = |id: u16, name: &str| {
            ui.clips
                .get(&id)?
                .iter()
                .find(|p| p.name == name)
                .map(|p| p.id)
        };
        let field = part(ui.roots["visualGUI"], "textWeapon")
            .and_then(|id| part(id, "weapon"))
            .and_then(|id| ui.art.fields.get(&id));
        let Some(field) = field else {
            return 0.;
        };
        let font = ui.art.typeface(field, &self.font);
        text.chars()
            .map(|ch| f64::from(font.advance(ch, field.size)))
            .sum()
    }
    /// Two runs per line, with a contrasting outline over bright scenery.
    pub fn tooltip(&mut self, x: i32, y: i32, lines: &[(String, String)]) {
        let size = 19.;
        let width = |s: &str| {
            s.chars()
                .map(|ch| glyph_font(&self.font, ch).metrics(ch, size).advance_width)
                .sum::<f32>()
        };
        let half = lines
            .iter()
            .map(|(a, b)| ((width(a) + width(b)) / 2.).ceil() as i32)
            .max()
            .unwrap_or(0)
            + 5;
        let x = x.clamp(half, WIDTH as i32 - half);
        let y = y.clamp(4, HEIGHT as i32 - 24 * lines.len() as i32 - 5);
        for (row, (a, b)) in lines.iter().enumerate() {
            let mut glyphs = Vec::new();
            let mut pen = x as f32 - (width(a) + width(b)) / 2.;
            for (run, color) in [(a, [0u8, 255, 215]), (b, [255, 237, 42])] {
                for ch in run.chars() {
                    let (m, alpha) = glyph_font(&self.font, ch).rasterize(ch, size);
                    let top = y + row as i32 * 24 + 18 - m.ymin - m.height as i32;
                    glyphs.push((pen.round() as i32 + m.xmin, top, m.width, alpha, color));
                    pen += m.advance_width;
                }
            }
            for (dx, dy) in [
                (-2, 0),
                (2, 0),
                (0, -2),
                (0, 2),
                (-1, -1),
                (1, -1),
                (-1, 1),
                (1, 1),
                (0, 0),
            ] {
                for (left, top, w, alpha, rgb) in &glyphs {
                    let color = if dx == 0 && dy == 0 { *rgb } else { [0; 3] };
                    for (n, &v) in alpha.iter().enumerate() {
                        if v == 0 {
                            continue;
                        }
                        let px = left + dx + (n % w) as i32;
                        let py = top + dy + (n / w) as i32;
                        if !(0..WIDTH as i32).contains(&px) || !(0..HEIGHT as i32).contains(&py) {
                            continue;
                        }
                        let off = (py as usize * WIDTH as usize + px as usize) * 4;
                        let a = u32::from(v);
                        for (dst, src) in self.pixels.data_mut()[off..off + 4]
                            .iter_mut()
                            .zip([color[0], color[1], color[2], 255])
                        {
                            *dst = ((u32::from(src) * a + u32::from(*dst) * (255 - a)) / 255) as u8;
                        }
                    }
                }
            }
        }
    }

    pub fn overlay_text(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        color: [u8; 3],
        opacity: f32,
        scale: f32,
    ) {
        if opacity <= 0.01 || text.is_empty() {
            return;
        }
        let size = (18. * scale).max(6.);
        let width = |s: &str| -> f32 {
            s.chars()
                .map(|ch| glyph_font(&self.font, ch).metrics(ch, size).advance_width)
                .sum()
        };
        let baseline = y + size * 0.35;
        let mut glyphs = Vec::new();
        let mut pen = x - width(text) * 0.5;
        for ch in text.chars() {
            let (m, alpha) = glyph_font(&self.font, ch).rasterize(ch, size);
            let left = pen.round() as i32 + m.xmin;
            let top = baseline.round() as i32 - m.ymin - m.height as i32;
            glyphs.push((left, top, m.width, alpha));
            pen += m.advance_width;
        }
        let px_alpha = |v: u8, a: f32| ((f32::from(v) / 255.) * a * 255.).round() as u32;
        for (left, top, w, alpha) in &glyphs {
            let a = opacity.min(1.) * 0.85;
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                for (n, &v) in alpha.iter().enumerate() {
                    if v == 0 {
                        continue;
                    }
                    let px = *left + dx + (n % *w) as i32;
                    let py = *top + dy + (n / *w) as i32;
                    if !(0..WIDTH as i32).contains(&px) || !(0..HEIGHT as i32).contains(&py) {
                        continue;
                    }
                    let a = px_alpha(v, a);
                    let off = (py as usize * WIDTH as usize + px as usize) * 4;
                    for dst in &mut self.pixels.data_mut()[off..off + 3] {
                        *dst = ((u32::from(*dst) * (255 - a)) / 255) as u8;
                    }
                }
            }
        }
        for (left, top, w, alpha) in &glyphs {
            let a = opacity.min(1.);
            for (n, &v) in alpha.iter().enumerate() {
                if v == 0 {
                    continue;
                }
                let px = *left + (n % *w) as i32;
                let py = *top + (n / *w) as i32;
                if !(0..WIDTH as i32).contains(&px) || !(0..HEIGHT as i32).contains(&py) {
                    continue;
                }
                let a = px_alpha(v, a);
                let off = (py as usize * WIDTH as usize + px as usize) * 4;
                for (dst, src) in self.pixels.data_mut()[off..off + 4]
                    .iter_mut()
                    .zip([color[0], color[1], color[2], 255])
                {
                    *dst = ((u32::from(src) * a + u32::from(*dst) * (255 - a)) / 255) as u8;
                }
            }
        }
    }

    pub fn render_hud(&mut self, ui: &UiSkins, c: &Runtime, root: V) -> Result<()> {
        self.paint(ui, c, root, "visualGUI", &|_, _| Ok(None))
    }
    fn paint(
        &mut self,
        ui: &UiSkins,
        c: &Runtime,
        root: V,
        symbol: &str,
        resolve: &ResolveHit<'_>,
    ) -> Result<()> {
        self.hits.clear();
        self.sliders.clear();
        self.pixels.fill(tiny_skia::Color::TRANSPARENT);
        Painter {
            ui,
            c,
            hits: &mut self.hits,
            sliders: &mut self.sliders,
            resolve,
            font: &self.font,
        }
        .visit(
            &mut self.pixels,
            ui.roots[symbol],
            root,
            Matrix::IDENTITY,
            ColorTransform::IDENTITY,
            0,
        )
    }
}
struct Painter<'a> {
    ui: &'a UiSkins,
    c: &'a Runtime,
    font: &'a Font,
    hits: &'a mut Vec<Hit>,
    sliders: &'a mut Vec<Slider>,
    resolve: &'a ResolveHit<'a>,
}
fn transform(m: Matrix) -> Transform {
    Transform::from_row(
        m.a.to_f32(),
        m.b.to_f32(),
        m.c.to_f32(),
        m.d.to_f32(),
        m.tx.to_pixels() as f32,
        m.ty.to_pixels() as f32,
    )
}
impl Painter<'_> {
    // The volume controls are rotated UIScrollBars. Placement scales the track,
    // while arrows and the thumb keep their original cross-axis size.
    #[allow(clippy::too_many_arguments)]
    fn volume(
        &mut self,
        dst: &mut Pixmap,
        id: u16,
        mat: Matrix,
        tint: ColorTransform,
        level: u8,
        value: f64,
        action_id: String,
    ) -> Result<()> {
        let Some(bounds) = self.ui.art.bounds.get(&id).copied() else {
            return Ok(());
        };
        let [_, _, _, height] = bounds;
        let length = height * mat.c.to_f32().abs();
        let Some(&arrow) = self.ui.roots.get("ScrollArrowUp_upSkin") else {
            return Ok(());
        };
        let Some([_, _, end, _]) = self.ui.art.bounds.get(&arrow).copied() else {
            return Ok(());
        };
        let track = length - 2. * end;
        if track <= end {
            return Ok(());
        }
        let thumb = (track / 11.).max(end);
        let offset = end + (track - thumb) * value.clamp(0., 100.) as f32 / 100.;
        let mut points = [
            tiny_skia::Point::from_xy(bounds[0], bounds[1]),
            tiny_skia::Point::from_xy(bounds[2], bounds[1]),
            tiny_skia::Point::from_xy(bounds[0], bounds[3]),
            tiny_skia::Point::from_xy(bounds[2], bounds[3]),
        ];
        transform(mat).map_points(&mut points);
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in points {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
        if !action_id.is_empty() {
            self.sliders.push(Slider {
                id: action_id,
                bounds: [x0, y0, x1, y1],
                start_x: mat.tx.to_pixels() as f32,
                end,
                track,
                thumb,
            });
        }
        let base = Matrix {
            c: swf::Fixed16::ONE,
            ..mat
        };
        for (symbol, x, y, h) in [
            ("ScrollTrack_skin", 0., end, track),
            ("ScrollArrowUp_upSkin", 0., 0., end),
            ("ScrollArrowDown_upSkin", 0., length - end, end),
            ("ScrollThumb_upSkin", 0., offset, thumb),
            (
                "ScrollBar_thumbIcon",
                (end - 5.) / 2.,
                offset + (thumb - 7.) / 2.,
                7.,
            ),
        ] {
            let Some(&skin) = self.ui.roots.get(symbol) else {
                continue;
            };
            let Some([_, top, _, bottom]) = self.ui.art.bounds.get(&skin).copied() else {
                continue;
            };
            let local = Matrix {
                tx: Twips::from_pixels(x.into()),
                ty: Twips::from_pixels(y.into()),
                d: swf::Fixed16::from_f32(h / (bottom - top)),
                ..Matrix::IDENTITY
            };
            self.visit(dst, skin, V::U, base * local, tint, level + 1)?;
        }
        Ok(())
    }

    fn visit(
        &mut self,
        dst: &mut Pixmap,
        mut id: u16,
        obj: V,
        mat: Matrix,
        mut tint: ColorTransform,
        level: u8,
    ) -> Result<()> {
        if level > 32 {
            return Err(remains_logic::Flow::Limit);
        }
        let c = self.c;
        let get = |key: &str| {
            if matches!(obj, V::Id(_)) {
                c.get(obj.clone(), key)
            } else {
                Ok(V::U)
            }
        };
        if get("visible")? == V::B(false) {
            return Ok(());
        }
        if let V::N(value) = get("scrollPosition")?
            && get("name")? == "scr".into()
            && mat.c.to_f32() > 0.
        {
            let mut action_id = String::new();
            if let Ok(parent) = c.get(obj.clone(), "parent")
                && let Ok(id_node) = c.get(parent, "id")
                && let Ok(text) = c.get(id_node, "text")
            {
                action_id = c.text(text);
            }
            return self.volume(dst, id, mat, tint, level, value, action_id);
        }
        // Alpha affects painting only. A fully transparent hit area is still interactive.
        if let V::N(alpha) = get("alpha")? {
            tint.a_multiply =
                swf::Fixed8::from_f32(tint.a_multiply.to_f32() * alpha.clamp(0., 1.) as f32);
        }
        if c.class_name(obj.clone()) == "CheckBox" {
            let icon = if c.truth(get("selected")?) {
                "CheckBox_selectedUpIcon"
            } else {
                "CheckBox_upIcon"
            };
            id = self.ui.roots[icon];
        }
        let art = &self.ui.art;
        if let V::N(symbol) = get("$preview")?
            && let Some(bounds) = art.bounds.get(&(symbol as u16))
        {
            // PipPage.infoItem centers a weapon in the 280px icon column.
            let mut offset = Matrix::IDENTITY;
            offset.tx = Twips::from_pixels(140. - f64::from(bounds[0] + bounds[2]) * 0.5);
            offset.ty = Twips::from_pixels(-f64::from(bounds[1]));
            let mut tr = mat * offset;
            let x = tr.tx.to_pixels().floor() as i32;
            let y = tr.ty.to_pixels().floor() as i32;
            let w = ((bounds[2] - bounds[0]) * tr.a.to_f32().abs()).ceil() as u32 + 6;
            let h = ((bounds[3] - bounds[1]) * tr.d.to_f32().abs()).ceil() as u32 + 6;
            let left = x + (bounds[0] * tr.a.to_f32()).floor() as i32 - 3;
            let top = y + (bounds[1] * tr.d.to_f32()).floor() as i32 - 3;
            tr.tx -= Twips::from_pixels(left as f64);
            tr.ty -= Twips::from_pixels(top as f64);
            let mut icon = Pixmap::new(w, h).ok_or(remains_logic::Flow::Limit)?;
            self.visit(&mut icon, symbol as u16, V::U, tr, tint, level + 1)?;
            let mut edge = icon.clone();
            for pixel in edge.data_mut().as_chunks_mut::<4>().0 {
                let a = pixel[3];
                pixel.copy_from_slice(&[0, a, (a as u16 * 3 / 4) as u8, a]);
            }
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                dst.draw_pixmap(
                    left + dx,
                    top + dy,
                    edge.as_ref(),
                    &Default::default(),
                    Transform::identity(),
                    None,
                );
            }
            dst.draw_pixmap(
                left,
                top,
                icon.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
            return Ok(());
        }
        let frame = if let Some(frames) = self.ui.timelines.get(&id) {
            match get("currentFrame")? {
                V::N(n) => frames.get((n as usize).saturating_sub(1)),
                V::S(label) => frames.iter().find(|f| f.label == label),
                _ => None,
            }
        } else {
            None
        };
        let action = if matches!(obj, V::Id(_)) {
            (self.resolve)(c, &obj)?
        } else {
            None
        };
        if let Some(action) = action
            && !action.is_empty()
            && get("mouseEnabled")? != V::B(false)
            && let Some(b) = frame.map_or_else(|| art.bounds.get(&id), |f| f.bounds.as_ref())
        {
            let mut points = [
                tiny_skia::Point::from_xy(b[0], b[1]),
                tiny_skia::Point::from_xy(b[2], b[3]),
            ];
            transform(mat).map_points(&mut points);
            let [a, b] = points;
            self.hits.push(Hit {
                action,
                target: obj.clone(),
                bounds: [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)],
            });
        }
        if let Some(field) = art.fields.get(&id) {
            if let V::S(text) = get("text")? {
                field.draw(
                    dst,
                    art.typeface(field, self.font),
                    mat,
                    tint,
                    &text,
                    c.truth(get("$dim")?),
                    c.truth(get("$active")?),
                    &match get("$valueColors")? {
                        V::S(s) => s.to_string(),
                        _ => String::new(),
                    },
                );
            }
            return Ok(());
        }
        if let Some(layers) = art.layers.get(&id) {
            for layer in layers {
                let image = layer.bitmap_id().and_then(|i| art.images.get(&i));
                layer.render(dst, transform(mat), tint, image);
            }
            return Ok(());
        }
        let Some(parts) = frame.map_or_else(|| self.ui.clips.get(&id), |f| Some(&f.parts)) else {
            return Ok(());
        };
        let child_hits = self.hits.len();
        let mut mask: Option<(u16, Mask)> = None;
        for p in parts {
            let child = if p.name.is_empty() {
                V::U
            } else {
                get(&p.name)?
            };
            let mut local = p.matrix;
            if matches!(child, V::Id(_)) {
                if matches!(
                    p.name.as_str(),
                    "hp" | "healhp" | "rad" | "mana" | "xp" | "bar" | "bar2"
                ) && let V::N(scale) = c.get(child.clone(), "scaleX")?
                    && scale.is_finite()
                {
                    if scale == 0. {
                        continue;
                    }
                    local.a = swf::Fixed16::from_f32(scale as f32);
                }
                if let V::N(x) = c.get(child.clone(), "x")? {
                    local.tx = Twips::from_pixels(x);
                }
                if let V::N(y) = c.get(child.clone(), "y")? {
                    local.ty = Twips::from_pixels(y);
                }
            }
            // AIR can display pr in the margin of a wide window. Fit it into
            // the remaining logical canvas when the viewport clips its edge.
            if p.name == "pr"
                && let Some(bounds) = art.bounds.get(&p.id)
            {
                let available = WIDTH as f32 - 2. - local.tx.to_pixels() as f32;
                let width = bounds[2] * local.a.to_f32();
                if available > 0. && width > available {
                    let scale = available / width;
                    local.a = swf::Fixed16::from_f32(local.a.to_f32() * scale);
                }
            }
            // Flash components use placement scale to size their container, not the icon.
            if c.class_name(child.clone()) == "CheckBox" {
                local = Matrix {
                    tx: local.tx,
                    ty: local.ty,
                    ..Matrix::IDENTITY
                };
            }
            let layer = match p.name.as_str() {
                "magic" | "lwing" | "rwing" if self.ui.roots.get("status.pon") != Some(&id) => {
                    continue;
                }
                "h0" | "colorHair" => Some(1),
                "h1" => Some(2),
                "colorFur" => Some(0),
                "colorEye" => Some(3),
                "colorMagic" => Some(4),
                _ => art.colors.get(&p.id).copied(),
            };
            // These monochrome SWF icons also contain bitmap fills, so tint
            // the composited alpha silhouette instead of individual paths.
            if p.name == "trol"
                && ["visPipRItem", "visPipInvItem"]
                    .iter()
                    .any(|key| self.ui.roots.get(*key) == Some(&id))
            {
                let mut m = mat * local;
                let left = m.tx.to_pixels().floor() as i32 - 24;
                let top = m.ty.to_pixels().floor() as i32 - 24;
                m.tx = Twips::from_pixels(m.tx.to_pixels() - f64::from(left));
                m.ty = Twips::from_pixels(m.ty.to_pixels() - f64::from(top));
                let mut icon = Pixmap::new(64, 64).unwrap();
                self.visit(
                    &mut icon,
                    p.id,
                    child,
                    m,
                    ColorTransform::IDENTITY,
                    level + 1,
                )?;
                // Some frames store the glyph at very low opacity.
                let peak = icon
                    .data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| p[3])
                    .max()
                    .unwrap_or(0);
                if peak == 0 {
                    continue;
                }
                for pixel in icon.data_mut().as_chunks_mut::<4>().0 {
                    let a = (u16::from(pixel[3]) * 255 / u16::from(peak)) as u8;
                    pixel[3] = a;
                    pixel[0] = 0;
                    pixel[1] = a;
                    pixel[2] = (u16::from(a) * 190 / 255) as u8;
                }
                dst.draw_pixmap(
                    left,
                    top,
                    icon.as_ref(),
                    &Default::default(),
                    Transform::identity(),
                    None,
                );
                continue;
            }
            let color = if let Some(index) = layer {
                let Some(t) = self.ui.art_tints.as_ref().unwrap_or(&art.tints)[index] else {
                    continue;
                };
                t
            } else {
                p.tint
            };
            let draw = |out: &mut Pixmap| {
                self.visit(out, p.id, child, mat * local, tint * color, level + 1)
            };
            if let Some(end) = p.clip_depth {
                let mut tmp = Pixmap::new(WIDTH, HEIGHT).unwrap();
                draw(&mut tmp)?;
                mask = Some((end, Mask::from_pixmap(tmp.as_ref(), MaskType::Alpha)));
            } else if let Some((end, m)) = &mask
                && p.depth <= *end
            {
                let mut tmp = Pixmap::new(WIDTH, HEIGHT).unwrap();
                draw(&mut tmp)?;
                dst.draw_pixmap(
                    0,
                    0,
                    tmp.as_ref(),
                    &Default::default(),
                    Transform::identity(),
                    Some(m),
                );
            } else {
                draw(dst)?;
            }
        }
        // Only addChild instances carry a symbol. Placed children were visited above.
        if let V::N(count) = get("numChildren")? {
            for i in 0..count as i32 {
                let child = c.call(obj.clone(), "getChildAt", vec![i.into()])?;
                if let V::N(symbol) = c.get(child.clone(), "$symbol")? {
                    let mut m = Matrix::IDENTITY;
                    if let V::N(x) = c.get(child.clone(), "x")? {
                        m.tx = Twips::from_pixels(x);
                    }
                    if let V::N(y) = c.get(child.clone(), "y")? {
                        m.ty = Twips::from_pixels(y);
                    }
                    self.visit(dst, symbol as u16, child, mat * m, tint, level + 1)?;
                }
            }
        }
        if get("mouseChildren")? == V::B(false) {
            self.hits.truncate(child_hits);
        }
        Ok(())
    }
}
// Only load a CJK fallback when the selected translation needs it.
fn glyph_font(system: &Font, ch: char) -> &Font {
    if system.lookup_glyph_index(ch) != 0 {
        return system;
    }
    static FONTS: [std::sync::OnceLock<Option<Font>>; 4] =
        [const { std::sync::OnceLock::new() }; 4];
    for (cell, name) in FONTS
        .iter()
        .zip(["seguisym.ttf", "msyh.ttc", "msgothic.ttc", "msjh.ttc"])
    {
        if (ch as u32 >= 0x3000) == (name == "seguisym.ttf") {
            continue;
        }
        if let Some(font) = cell.get_or_init(|| {
            let dir = std::path::PathBuf::from(
                std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into()),
            );
            Font::from_bytes(
                std::fs::read(dir.join("Fonts").join(name)).ok()?,
                fontdue::FontSettings::default(),
            )
            .ok()
        }) && font.lookup_glyph_index(ch) != 0
        {
            return font;
        }
    }
    system
}
// Use the SWF outline only for characters actually present in this field's font.
// Line wrapping, alignment and painting must agree on every glyph advance.
struct Typeface<'a> {
    system: &'a Font,
    embedded: Option<&'a SwfFont>,
}

impl Typeface<'_> {
    fn advance(&self, ch: char, size: f32) -> f32 {
        if let Some(font) = self.embedded.filter(|f| f.covers(ch)) {
            font.advance_of(ch, size.round() as u16) as f32
        } else {
            glyph_font(self.system, ch).metrics(ch, size).advance_width
        }
    }

    fn rasterize(&self, ch: char, size: f32) -> (i32, i32, usize, Vec<u8>) {
        if let Some(font) = self.embedded.filter(|f| f.covers(ch)) {
            let px = size.round() as u16;
            let g = font.rasterize(ch, px);
            return (
                g.offset_x,
                g.offset_y - font.baseline(px),
                g.width as usize,
                g.alpha,
            );
        }
        let (g, alpha) = glyph_font(self.system, ch).rasterize(ch, size);
        (g.xmin, -g.ymin - g.height as i32, g.width, alpha)
    }
}

impl Field {
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        dst: &mut Pixmap,
        font: Typeface<'_>,
        m: Matrix,
        tint: ColorTransform,
        text: &str,
        dim: bool,
        active: bool,
        colors: &str,
    ) {
        let [l, t, r, b] = self.rect;
        let size = self.size * m.d.to_f32().abs();
        if !(4.0..=96.0).contains(&size) {
            return;
        }
        let width = (r - l - 4.) * m.a.to_f32().abs();
        let x = m.tx.to_pixels() as f32 + (l + 2.) * m.a.to_f32();
        let y = m.ty.to_pixels() as f32 + (t + 2.) * m.d.to_f32();
        let bottom = y + (b - t - 4.) * m.d.to_f32().abs();
        let color = &tint * self.color;
        let rgb = if active {
            [255, 255, 153]
        } else {
            [color.r, color.g, color.b]
        };
        let size = if bottom - y < 1.6 * size {
            let len: f32 = text.chars().map(|ch| font.advance(ch, size)).sum();
            size * ((width - 2.) / len.max(1.)).clamp(0.65, 1.)
        } else {
            size
        };
        let stride = size * 1.16;
        let mut baseline = y + font
            .embedded
            .map_or(size * 0.91, |f| f.baseline(size.round() as u16) as f32);
        let advance = |c| font.advance(c, size);
        for (row, paragraph) in text.lines().enumerate() {
            if paragraph.is_empty() && !colors.is_empty() {
                baseline += stride;
            }
            let value = match colors.as_bytes().get(row) {
                Some(b'y') => [255, 255, 0],
                Some(b'c') => [0, 255, 255],
                Some(b'p') => [255, 119, 229],
                _ => rgb,
            };
            let start = paragraph.find(": ").map_or(usize::MAX, |i| i + 2);
            let mut chars = paragraph.char_indices().peekable();
            while chars.peek().is_some() && baseline <= bottom + 1. {
                let mut line = Vec::new();
                let mut len = 0.;
                let mut next = chars.clone();
                while let Some(&(index, ch)) = chars.peek() {
                    let dx = advance(ch);
                    if len + dx > width && !line.is_empty() {
                        if let Some(space) = line.iter().rposition(|&(_, x)| x == ' ') {
                            line.truncate(space);
                            chars = next;
                        }
                        break;
                    }
                    chars.next();
                    if ch == ' ' {
                        next = chars.clone();
                    }
                    len += dx;
                    line.push((index, ch));
                }
                let space = width - line.iter().map(|&(_, ch)| advance(ch)).sum::<f32>();
                let mut pen = x + match self.align {
                    TextAlign::Center => space * 0.5,
                    TextAlign::Right => space,
                    _ => 0.,
                };
                for (index, ch) in line {
                    let rgb = if index >= start && !matches!(ch, '(' | ')') {
                        value
                    } else {
                        rgb
                    };
                    let (dx, dy, glyph_width, alpha) = font.rasterize(ch, size);
                    let left = pen.round() as i32 + dx;
                    let top = baseline.round() as i32 + dy;
                    for (i, cov) in alpha.into_iter().enumerate() {
                        let px = left + (i % glyph_width) as i32;
                        let py = top + (i / glyph_width) as i32;
                        if !(0..WIDTH as i32).contains(&px) || !(0..HEIGHT as i32).contains(&py) {
                            continue;
                        }
                        let off = (py as usize * WIDTH as usize + px as usize) * 4;
                        let a = u32::from(cov) * u32::from(color.a) / if dim { 560 } else { 255 };
                        for (v, src) in dst.data_mut()[off..off + 4]
                            .iter_mut()
                            .zip([rgb[0], rgb[1], rgb[2], 255])
                        {
                            *v = ((u32::from(src) * a + u32::from(*v) * (255 - a)) / 255) as u8;
                        }
                    }
                    pen += advance(ch);
                }
                baseline += stride;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires REMAINS_GAME and Windows fonts"]
    fn installed_menu_glyphs() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let canvas = Canvas::new().unwrap();
        for code in ["ru", "en", "ua", "de", "es", "pl", "zh", "tw", "jp"] {
            let t = super::super::translation(&root, code).unwrap();
            let mut chars = std::collections::BTreeSet::new();
            for (key, value) in &t.labels {
                if key.starts_with("gui.") || key.starts_with("pip.") || key.starts_with("client.")
                {
                    chars.extend(value.chars().filter(|ch| !ch.is_whitespace()));
                }
            }
            let missing: String = chars
                .into_iter()
                .filter(|&ch| !glyph_font(&canvas.font, ch).has_glyph(ch))
                .collect();
            assert!(missing.is_empty(), "{code}: {missing:?}");
        }
    }

    #[test]
    #[ignore = "requires original assets in REMAINS_GAME and Windows fonts"]
    fn field_fonts_follow_swf_and_fall_back_per_glyph() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let ui = super::super::load_layout(&root).unwrap();
        let art = &ui.art;
        let canvas = Canvas::new().unwrap();
        let mut outlined = 0;
        for field in art.fields.values() {
            let face = art.typeface(field, &canvas.font);
            if field.embedded.is_none() {
                assert!(face.embedded.is_none());
                continue;
            }
            outlined += 1;
            let font = face.embedded.unwrap();
            assert_eq!(font.name, "Lucida Console");
            for ch in ['A', '\u{428}'] {
                assert!(font.covers(ch));
                let glyph = font.rasterize(ch, 16);
                assert_eq!(face.advance(ch, 16.), glyph.advance as f32);
                assert_eq!(face.rasterize(ch, 16.).3, glyph.alpha);
                assert!(glyph.alpha.iter().any(|&a| a > 0));
            }
            let missing = ['\u{20ac}', '\u{2192}', '\u{3a9}']
                .into_iter()
                .find(|&ch| !font.covers(ch) && canvas.font.has_glyph(ch))
                .unwrap();
            let (metrics, alpha) = canvas.font.rasterize(missing, 16.);
            assert_eq!(face.advance(missing, 16.), metrics.advance_width);
            assert_eq!(face.rasterize(missing, 16.).3, alpha);
        }
        eprintln!("outlined fields: {outlined} / {}", art.fields.len());
        assert!(outlined > 0 && outlined < art.fields.len());
    }
}
