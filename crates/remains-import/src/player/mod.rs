//! The base visualPlayer MovieClip, rasterized locally without executing ABC.
pub mod font;
pub(crate) mod scenery;
mod shapes;
pub mod sprites;
pub mod ui_skins;
use super::Result;
use remains_data::classes::{AppearStatics, Clip as DisplayClip, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};
use swf::{ColorTransform, Matrix, PlaceObjectAction, Tag};
use tiny_skia::{Pixmap, Transform};

pub const SIZE: u32 = 160;
pub const QUAKE_SIZE: u32 = 200;
pub const PORTRAIT_SCALE: u32 = 4;
pub const ANCHOR: [f32; 2] = [80., 120.];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Clip {
    #[default]
    Stay,
    Trot,
    Run,
    Up,
    Down,
    Crawl,
    Roll,
    Jump,
    Ladder,
    Swim,
    Punch,
    Kick,
    Lurk1,
    Lurk2,
    Lurk3,
    Levitate,
}
// tail_runa*/tail_runb* redirect frame 10 to 3. After two initial ticks
// the seven tail frames and eight body frames repeat together every 56 ticks.
const RUN_INTRO: usize = 2;
const RUN_BODY: usize = 8;
const RUN_TAIL: usize = 7;
const RUN_FRAMES: usize = RUN_INTRO + RUN_BODY * RUN_TAIL;

pub fn next_run_frame(index: usize) -> usize {
    if index + 1 == RUN_FRAMES {
        RUN_INTRO
    } else {
        index + 1
    }
}

const CLIPS: [(Clip, &str, usize); 16] = [
    (Clip::Stay, "stay", 76),
    (Clip::Trot, "trot", 18),
    (Clip::Run, "run", RUN_BODY),
    (Clip::Up, "trot_up", 18),
    (Clip::Down, "trot_down", 18),
    (Clip::Crawl, "polz", 14),
    (Clip::Roll, "roll", 14),
    (Clip::Jump, "jump", 32),
    (Clip::Ladder, "laz", 13),
    (Clip::Swim, "plav", 32),
    (Clip::Punch, "punch", 20),
    (Clip::Kick, "kick", 20),
    (Clip::Lurk1, "lurk1", 20),
    (Clip::Lurk2, "lurk2", 30),
    (Clip::Lurk3, "lurk3", 31),
    // The exported body disappears after frame 75. Resume the jump pose there.
    (Clip::Levitate, "levit", 75),
];

#[derive(Default, Clone, Copy)]
struct Part<'a> {
    name: &'a [u8],
    id: u16,
    clip_depth: Option<u16>,
    knockout: bool,
    matrix: Matrix,
    tint: ColorTransform,
}
type Scene<'a> = BTreeMap<u16, Part<'a>>;

// A Modify record only replaces the fields it supplies. Depth is the draw order.
fn timeline<'a>(tags: &'a [Tag<'a>], limit: usize) -> Vec<(&'a [u8], Scene<'a>)> {
    let mut scene = Scene::new();
    let mut label: &[u8] = b"";
    let mut frames = Vec::new();
    for tag in tags {
        match tag {
            Tag::PlaceObject(p) => {
                let obj = scene.entry(p.depth).or_default();
                match p.action {
                    PlaceObjectAction::Place(id) => {
                        *obj = Part {
                            id,
                            ..Default::default()
                        }
                    }
                    PlaceObjectAction::Replace(id) => obj.id = id,
                    PlaceObjectAction::Modify => (),
                }
                if let Some(filters) = &p.filters {
                    obj.knockout=filters.iter().any(|f|matches!(f,swf::Filter::GlowFilter(glow) if glow.is_knockout() || !glow.composite_source()));
                }
                if p.clip_depth.is_some() {
                    obj.clip_depth = p.clip_depth;
                }
                if let Some(m) = p.matrix {
                    obj.matrix = m;
                }
                if let Some(c) = p.color_transform {
                    obj.tint = c;
                }
                if let Some(n) = p.name {
                    obj.name = n.as_bytes();
                }
            }
            Tag::RemoveObject(r) => {
                scene.remove(&r.depth);
            }
            Tag::FrameLabel(l) => label = l.label.as_bytes(),
            Tag::ShowFrame => {
                frames.push((label, scene.clone()));
                if frames.len() == limit {
                    break;
                }
                label = b"";
            }
            _ => (),
        }
    }
    frames
}

// AS3: Appear.colorToTransform and Obj.setColor. Use the default appearance.
// @as3 partial fe.inter.Appear.colorToTransform fe.inter.Appear.setTransforms | Default RGB multipliers without the appearance editor.
fn palette(rgb: u32) -> ColorTransform {
    let component =
        |shift: u32| swf::Fixed8::from_f32(((rgb >> shift) & 255) as f32 / 290. + 35. / 255.);
    ColorTransform {
        r_multiply: component(16),
        g_multiply: component(8),
        b_multiply: component(0),
        ..Default::default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Appearance {
    pub colors: [u32; 5],
    pub stripe: bool,
    pub hair: u8,
    pub eyes: u8,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            colors: [10724259, 8734217, 16777215, 1504067, 65280],
            stripe: false,
            hair: 1,
            eyes: 1,
        }
    }
}
fn default_appearance() -> AppearStatics {
    Appearance::default().transforms()
}
impl Appearance {
    pub fn transforms(self) -> AppearStatics {
        let rgb = |color| {
            let t = palette(color);
            Value::Native(
                "ColorTransform",
                [t.r_multiply, t.g_multiply, t.b_multiply]
                    .map(|v| Value::Number(v.to_f32().into()))
                    .to_vec(),
            )
        };
        AppearStatics {
            trFur: rgb(self.colors[0]),
            trHair: rgb(self.colors[1]),
            trHair1: rgb(self.colors[2]),
            visHair1: self.stripe,
            fHair: self.hair.into(),
            fEye: self.eyes.into(),
            trMagic: rgb(self.colors[4]),
            trEye: rgb(self.colors[3]),
            ..Default::default()
        }
    }
}
fn appearance_layer(name: &str) -> Option<usize> {
    match name.strip_prefix("pfe_fla.")?.split('_').next()? {
        "ear0" | "fleg10" | "fleg20" | "fleg30" | "fleg3a0" | "horn" | "korpus0" | "morda0"
        | "neck0" | "sleg10" | "sleg20" | "sleg2a0" => Some(0),
        "zrak" => Some(3),
        _ => None,
    }
}
fn layer_tints(appearance: &AppearStatics) -> [Option<ColorTransform>; 5] {
    std::array::from_fn(|layer| {
        let mut clip = DisplayClip {
            visible: true,
            ..Default::default()
        };
        clip.set_color(appearance, layer as i32);
        if !clip.visible {
            return None;
        }
        let Some(Value::Native("ColorTransform", values)) = clip.tint else {
            return Some(ColorTransform::default());
        };
        let component = |i: usize, default: f64| match values.get(i) {
            Some(Value::Number(n)) => *n,
            _ => default,
        };
        let mult = |i| swf::Fixed8::from_f32(component(i, 1.) as f32);
        let add = |i| component(i, 0.) as i16;
        Some(ColorTransform {
            r_multiply: mult(0),
            g_multiply: mult(1),
            b_multiply: mult(2),
            a_multiply: mult(3),
            r_add: add(4),
            g_add: add(5),
            b_add: add(6),
            a_add: add(7),
        })
    })
}

mod rig;
use rig::{Joint, Rig};

struct Library<'a> {
    rig: Option<Rig>,
    blink: bool,
    tail_clips: HashSet<u16>,
    tail_frame: usize,
    hair_style: usize,
    eyes: HashSet<u16>,
    styles: HashMap<u16, usize>,
    layers: HashMap<u16, usize>,
    tints: [Option<ColorTransform>; 5],
    magic: bool,
    horn: Option<Part<'a>>,
    tags: HashMap<u16, &'a [Tag<'a>]>,
    shapes: HashMap<u16, &'a swf::Shape>,
    compiled: HashMap<u16, Vec<shapes::Layer>>,
}

impl<'a> Library<'a> {
    fn frames(&self, id: u16, count: usize) -> Result<Vec<(&'a [u8], Scene<'a>)>> {
        let tags = self
            .tags
            .get(&id)
            .ok_or_else(|| format!("Missing MovieClip {id}"))?;
        Ok(timeline(tags, count))
    }

    // AS3: UnitPlayer.otherVisual — base appearance without equipment or spells.
    fn draw(&mut self, dst: &mut Pixmap, part: Part<'a>, left: bool, depth: u8) -> Result<()> {
        if depth > 24 {
            return Err("Cyclic player clip".into());
        }
        if let Some(shape) = self.shapes.get(&part.id) {
            let m = part.matrix;
            let tr = Transform::from_row(
                m.a.to_f32(),
                m.b.to_f32(),
                m.c.to_f32(),
                m.d.to_f32(),
                ANCHOR[0] + m.tx.to_pixels() as f32,
                ANCHOR[1] + m.ty.to_pixels() as f32,
            );
            for layer in self
                .compiled
                .entry(part.id)
                .or_insert_with(|| shapes::compile(shape))
            {
                let scale = dst.width() as f32 / SIZE as f32;
                layer.draw(
                    dst,
                    Transform::from_scale(scale, scale).pre_concat(tr),
                    part.tint,
                );
            }
        } else if self.tags.contains_key(&part.id) {
            let n = if self.blink && self.eyes.contains(&part.id) {
                3
            } else if self.tail_clips.contains(&part.id) {
                self.tail_frame
            } else {
                self.styles.get(&part.id).copied().unwrap_or(1)
            };
            if let Some((_, scene)) = self.frames(part.id, n)?.last() {
                self.scene(dst, part, scene, left, depth + 1)?;
            }
        } else {
            return Err(format!("Unknown player part {}", part.id).into());
        }
        Ok(())
    }

    // @as3 partial fe.unit.UnitPlayer.otherVisual | Colored layers and PipBuck attachment. Equipment pending.
    fn scene(
        &mut self,
        dst: &mut Pixmap,
        parent: Part<'a>,
        scene: &Scene<'a>,
        left: bool,
        depth: u8,
    ) -> Result<()> {
        let mut mask: Option<(u16, tiny_skia::Mask)> = None;
        for (&z, mut child) in scene.iter().map(|(z, p)| (z, *p)) {
            match child.name {
                b"lwing" | b"rwing" => continue,

                b"pip1" if left => continue,
                b"pip2" if !left => continue,
                b"pip1" | b"pip2" => {
                    let leg = if left { b"flleg3" } else { b"frleg3" };
                    if let Some(p) = scene.values().find(|p| p.name == leg) {
                        child.matrix = p.matrix;
                    }
                }
                _ => (),
            }
            if depth == 0
                && child.name == b"head"
                && let Some(rig) = &mut self.rig
            {
                rig.head_y = child.matrix.ty.to_pixels() as f32;
            }
            // Obj.setHair stops both tail layers on the chosen style.
            if parent.name == b"tail" && matches!(child.name, b"h0" | b"h1") {
                self.styles.insert(child.id, self.hair_style);
            }
            let layer = match child.name {
                b"h0" => Some(1),
                b"h1" => Some(2),
                b"magic" => Some(4),
                _ => self.layers.get(&child.id).copied(),
            };
            if let Some(index) = layer {
                let Some(tint) = self.tints[index] else {
                    continue;
                };
                child.tint = tint;
            }
            child.matrix = parent.matrix * child.matrix;
            child.tint = parent.tint * child.tint;
            if child.name == b"magic" && !self.magic {
                self.horn = Some(child);
                continue;
            }
            if let Some(end) = child.clip_depth {
                let mut layer =
                    Pixmap::new(dst.width(), dst.height()).ok_or("Invalid mask size")?;
                self.draw(&mut layer, child, left, depth)?;
                mask = Some((
                    end,
                    tiny_skia::Mask::from_pixmap(layer.as_ref(), tiny_skia::MaskType::Alpha),
                ));
            } else if let Some((end, mask)) = &mask
                && z <= *end
            {
                let mut layer =
                    Pixmap::new(dst.width(), dst.height()).ok_or("Invalid layer size")?;
                self.draw(&mut layer, child, left, depth)?;
                dst.draw_pixmap(
                    0,
                    0,
                    layer.as_ref(),
                    &Default::default(),
                    Transform::identity(),
                    Some(mask),
                );
            } else {
                let joint = match (parent.name, child.name) {
                    (b"head", b"morda") => Some(Joint::Head),
                    (b"morda", b"hair") => Some(Joint::Hair),
                    (b"tail", b"h0" | b"h1") => Some(Joint::Tail),
                    _ => None,
                };
                let previous =
                    joint.and_then(|j| self.rig.as_mut().map(|r| r.enter(dst, j, child.matrix)));
                self.draw(dst, child, left, depth)?;
                if let Some(old) = previous
                    && let Some(rig) = &mut self.rig
                {
                    rig.leave(dst, old);
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Horn {
    pub center: [f32; 2],
    pub pixels: Vec<(usize, [u8; 4])>,
}
impl Horn {
    fn from_image(image: Pixmap) -> Self {
        let mut h = Self::default();
        let mut weight = 0.;
        for (i, &rgba) in image.data().as_chunks::<4>().0.iter().enumerate() {
            if rgba[3] == 0 {
                continue;
            }
            let a = f32::from(rgba[3]);
            weight += a;
            h.center[0] += a * ((i % SIZE as usize) as f32 + 0.5 - ANCHOR[0]);
            h.center[1] += a * ((i / SIZE as usize) as f32 + 0.5 - ANCHOR[1]);
            h.pixels.push((4 * i, rgba));
        }
        for v in &mut h.center {
            *v /= weight.max(1.);
        }
        h
    }
}
// Full neutral frames are only needed by static consumers and diagnostics.
type StaticFrame = std::sync::OnceLock<Vec<u8>>;

pub struct Player {
    rigs: HashMap<(Clip, usize, bool, bool), Rig>,
    pub quake: Vec<Vec<u8>>,
    horns: HashMap<Clip, Vec<Horn>>,
    pub visual: remains_data::classes::visualPlayer,
    clips: HashMap<Clip, Vec<[StaticFrame; 2]>>,
    closed: Vec<[StaticFrame; 2]>,
}
impl Player {
    // @as3 partial fe.unit.UnitPlayer.UnitPlayer | Base visual only, loaded from the local SWF.
    pub fn load(root: &Path) -> Result<Self> {
        Self::load_with_magic(root, false)
    }

    pub fn load_with_magic(root: &Path, magic: bool) -> Result<Self> {
        let appearance = default_appearance();
        Self::load_with_appearance(root, &appearance, magic)
    }

    pub fn load_with_appearance(
        root: &Path,
        appearance: &AppearStatics,
        magic: bool,
    ) -> Result<Self> {
        Self::build(root, appearance, magic, false)
    }
    pub fn preview(root: &Path, appearance: Appearance) -> Result<Vec<u8>> {
        let p = Self::build(root, &appearance.transforms(), true, true)?;
        Ok(p.pixels(Clip::Stay, 0, false, false).to_vec())
    }
    fn build(root: &Path, appearance: &AppearStatics, magic: bool, preview: bool) -> Result<Self> {
        let file = std::fs::File::open(root.join("pfe.swf"))?;
        let buffer = swf::decompress_swf(file)?;
        let movie = swf::parse_swf(&buffer)?;
        let mut lib = Library {
            rig: None,
            blink: false,
            tail_clips: HashSet::new(),
            tail_frame: 1,
            hair_style: appearance.fHair.clamp(1, 5) as usize,
            eyes: HashSet::new(),
            styles: HashMap::new(),
            layers: HashMap::new(),
            tints: layer_tints(appearance),
            magic,
            horn: None,
            tags: HashMap::new(),
            shapes: HashMap::new(),
            compiled: HashMap::new(),
        };
        let mut symbol = None;
        let mut quake_id = None;
        for t in &movie.tags {
            match t {
                Tag::DefineSprite(s) => {
                    lib.tags.insert(s.id, &s.tags);
                }
                Tag::DefineShape(s) => {
                    lib.shapes.insert(s.id, s);
                }
                Tag::SymbolClass(names) => {
                    for n in names {
                        let name = std::str::from_utf8(n.class_name.as_bytes())?;
                        if name.starts_with("pfe_fla.eye0_") {
                            lib.styles
                                .insert(n.id, appearance.fEye.clamp(1, 6) as usize);
                        }
                        if name.starts_with("pfe_fla.haira0_") || name.starts_with("pfe_fla.tail0_")
                        {
                            lib.styles
                                .insert(n.id, appearance.fHair.clamp(1, 5) as usize);
                        }
                        if name.starts_with("pfe_fla.tail_runa")
                            || name.starts_with("pfe_fla.tail_runb")
                        {
                            lib.tail_clips.insert(n.id);
                        }
                        if name == "visualQuake" && !preview {
                            quake_id = Some(n.id);
                        }
                        if name == "visualPlayer" {
                            symbol = Some(n.id);
                        }
                        if let Some(layer) = appearance_layer(name) {
                            lib.layers.insert(n.id, layer);
                        }
                        if name.starts_with("pfe_fla.eye_") {
                            lib.eyes.insert(n.id);
                        }
                    }
                }
                _ => (),
            }
        }
        let root = lib.frames(symbol.ok_or("Missing visualPlayer")?, 1)?;
        let visual = remains_data::classes::visualPlayer::new(|name| {
            root.first()?.1.values().find(|p| p.name == name)?.id.into()
        });
        let osn = root
            .first()
            .and_then(|(_, s)| s.values().find(|p| p.name == b"osn"))
            .ok_or("Missing osn")?;
        let poses = lib.frames(osn.id, 64)?;
        let mut rigs = HashMap::new();
        let mut clips = HashMap::new();
        let mut horns = HashMap::new();
        let mut closed = Vec::new();
        for (clip, label, len) in CLIPS {
            if preview && clip != Clip::Stay {
                continue;
            }
            let len = if preview { 1 } else { len };
            let mut body = *poses
                .iter()
                .find(|(name, _)| *name == label.as_bytes())
                .and_then(|(_, s)| s.values().find(|p| p.name == b"body"))
                .ok_or_else(|| format!("Missing pose {label}"))?;
            body.matrix = osn.matrix * body.matrix;
            body.tint = osn.tint * body.tint;
            let frames = lib.frames(body.id, len)?;
            if frames.len() != len {
                return Err(format!("Incomplete pose {label}").into());
            }
            let mut images = Vec::new();
            let mut lights = Vec::new();
            let count = if clip == Clip::Run { RUN_FRAMES } else { len };
            for index in 0..count {
                let scene = &frames[index % len].1;
                lib.tail_frame = if index < RUN_INTRO {
                    index + 1
                } else {
                    RUN_INTRO + 1 + (index - RUN_INTRO) % RUN_TAIL
                };
                lib.horn = None;
                let mut render = |left, blink| {
                    lib.blink = blink;
                    let side = if preview { SIZE * PORTRAIT_SCALE } else { SIZE };
                    let mut dst = Pixmap::new(side, side).ok_or("Invalid sprite size")?;
                    lib.rig = (!preview).then(Rig::default);
                    lib.scene(&mut dst, body, scene, left, 0)?;
                    if let Some(mut rig) = lib.rig.take() {
                        rig.flush(&mut dst);
                        rigs.insert((clip, index, left, blink), rig);
                        return Ok::<_, Box<dyn std::error::Error>>(StaticFrame::new());
                    }
                    Ok(StaticFrame::from(dst.take()))
                };
                if preview {
                    images.push([render(false, false)?, StaticFrame::new()]);
                    break;
                }
                if clip == Clip::Stay && images.len() < 2 {
                    closed.push([render(false, true)?, render(true, true)?]);
                }
                images.push([render(false, false)?, render(true, false)?]);
                lights.push(if let Some(part) = lib.horn.take() {
                    let mut layer = Pixmap::new(SIZE, SIZE).ok_or("Invalid horn size")?;
                    lib.draw(&mut layer, part, false, 0)?;
                    Horn::from_image(layer)
                } else {
                    Horn::default()
                });
            }
            horns.insert(clip, lights);
            clips.insert(clip, images);
        }
        // The emitter lives ten ticks, even though the SWF contains fifteen frames.
        let mut quake = Vec::new();
        if let Some(id) = quake_id {
            let mut parent = Part::default();
            // Undo Library::draw's portrait scaling and center the 194 px outer ring.
            parent.matrix.a = swf::Fixed16::from_f32(SIZE as f32 / QUAKE_SIZE as f32);
            parent.matrix.d = parent.matrix.a;
            parent.matrix.ty = swf::Twips::from_pixels((ANCHOR[0] - ANCHOR[1]) as f64);
            for (_, scene) in lib.frames(id, 10)? {
                if scene.is_empty() {
                    break;
                }
                let mut image = Pixmap::new(QUAKE_SIZE, QUAKE_SIZE).ok_or("Invalid quake size")?;
                lib.scene(&mut image, parent, &scene, false, 0)?;
                quake.push(image.take());
            }
        }
        Ok(Self {
            rigs,
            quake,
            visual,
            horns,
            clips,
            closed,
        })
    }

    pub fn horn(&self, clip: Clip, index: usize) -> &Horn {
        let frames = &self.horns[&clip];
        &frames[index % frames.len()]
    }

    pub fn pixels(&self, clip: Clip, index: usize, left: bool, blink: bool) -> &[u8] {
        let frame = if blink && clip == Clip::Stay && index < 2 {
            &self.closed[index][usize::from(left)]
        } else {
            let frames = &self.clips[&clip];
            &frames[index % frames.len()][usize::from(left)]
        };
        frame.get_or_init(|| self.articulated(clip, index, left, blink, [0.; 2], 0.).0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_player_clips() {
        let game = std::env::var_os("REMAINS_GAME").unwrap();
        let player = Player::load(Path::new(&game)).unwrap();
        assert_eq!(player.quake.len(), 7); // RemoveObject on frame eight.
        assert!(
            player
                .quake
                .iter()
                .all(|f| f.as_chunks::<4>().0.iter().any(|p| p[3] > 0))
        );
        assert_ne!(player.quake[0], player.quake[6]);
        let horn = player.horn(Clip::Stay, 0);
        assert!(
            !horn.pixels.is_empty() && horn.center[1] < -45.,
            "{:?}",
            horn.center
        );
        for (clip, label, len) in CLIPS {
            for left in [false, true] {
                let first = player.pixels(clip, 0, left, false);
                assert!(
                    (1..len).any(|i| player.pixels(clip, i, left, false) != first),
                    "{label} is static"
                );
                for i in 0..len {
                    let frame = player.pixels(clip, i, left, false);
                    let visible = frame
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|p| p[3] > 128)
                        .count();
                    assert!(visible > 500, "empty {label} {i}");
                    assert!(
                        frame
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .all(|p| p[..3].iter().all(|v| *v <= p[3]))
                    );
                }
            }
        }
        assert_ne!(
            player.pixels(Clip::Stay, 0, false, true),
            player.pixels(Clip::Stay, 0, false, false)
        );
        assert_ne!(
            player.pixels(Clip::Stay, 0, true, false),
            player.pixels(Clip::Stay, 0, false, false)
        );
    }
}

#[test]
#[ignore = "requires REMAINS_GAME"]
fn installed_appearance() {
    let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
    let base = Appearance::default();
    let img = Player::preview(&root, base).unwrap();
    for i in 0..7 {
        let mut look = base;
        match i {
            5 => look.hair = 2,
            6 => look.eyes = 2,
            _ => {
                look.colors[i] = 0xff00ff;
                look.stripe = i == 2;
            }
        }
        let changed = Player::preview(&root, look).unwrap();
        eprintln!(
            "layer {i} {}",
            img.iter().zip(&changed).filter(|(a, b)| a != b).count()
        );
        assert!(img != changed, "layer {i}");
    }
}
