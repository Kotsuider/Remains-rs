//! Cache cropped layers in SWF depth order. Only composite when a pose changes.
use super::{ANCHOR, Clip, Matrix, Pixmap, Player, SIZE, Transform};
use tiny_skia::{FilterQuality, IntRect, PixmapPaint, Point};

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Joint {
    #[default]
    Body,
    Head,
    Hair,
    Tail,
}

#[derive(Clone, Copy, Default)]
struct Pivot {
    x: f32,
    y: f32,
    sign: f32,
}

impl Pivot {
    fn rotation(self, angle: f32) -> Transform {
        Transform::from_rotate_at(self.sign * angle, self.x, self.y)
    }
}

struct Layer {
    joint: Joint,
    left: i32,
    top: i32,
    image: Pixmap,
}

#[derive(Default)]
pub(super) struct Rig {
    pub head_y: f32,
    joint: Joint,
    head: Pivot,
    hair: Pivot,
    tail: Pivot,
    layers: Vec<Layer>,
}

impl Rig {
    pub fn enter(&mut self, dst: &mut Pixmap, joint: Joint, m: Matrix) -> Joint {
        self.flush(dst);
        let pivot = Pivot {
            x: ANCHOR[0] + m.tx.to_pixels() as f32,
            y: ANCHOR[1] + m.ty.to_pixels() as f32,
            sign: (m.a.to_f32() * m.d.to_f32() - m.b.to_f32() * m.c.to_f32()).signum(),
        };
        match joint {
            Joint::Head => self.head = pivot,
            Joint::Hair => self.hair = pivot,
            Joint::Tail => self.tail = pivot,
            Joint::Body => {}
        }
        std::mem::replace(&mut self.joint, joint)
    }

    pub fn leave(&mut self, dst: &mut Pixmap, old: Joint) {
        self.flush(dst);
        self.joint = old;
    }

    pub fn flush(&mut self, dst: &mut Pixmap) {
        let (mut l, mut t, mut r, mut b) = (SIZE, SIZE, 0, 0);
        for (i, p) in dst.pixels().iter().enumerate() {
            if p.alpha() != 0 {
                let (x, y) = (i as u32 % SIZE, i as u32 / SIZE);
                l = l.min(x);
                t = t.min(y);
                r = r.max(x + 1);
                b = b.max(y + 1);
            }
        }
        if l >= r {
            return;
        }
        // Transparent gutter for bilinear sampling after rotation.
        let (l, t) = (l.saturating_sub(1) as i32, t.saturating_sub(1) as i32);
        let rect =
            IntRect::from_ltrb(l, t, (r + 1).min(SIZE) as i32, (b + 1).min(SIZE) as i32).unwrap();
        self.layers.push(Layer {
            joint: self.joint,
            left: l,
            top: t,
            image: dst.clone_rect(rect).unwrap(),
        });
        dst.data_mut().fill(0);
    }

    fn paint(&self, dst: &mut Pixmap, angles: [f32; 2]) -> Transform {
        let head = self.head.rotation(angles[0]);
        let hair = head.pre_concat(self.hair.rotation(angles[1]));
        let tail = self.tail.rotation(-angles[1]);
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            ..Default::default()
        };
        for l in &self.layers {
            let tr = match l.joint {
                Joint::Body => Transform::identity(),
                Joint::Head => head,
                Joint::Hair => hair,
                Joint::Tail => tail,
            };
            dst.draw_pixmap(l.left, l.top, l.image.as_ref(), &paint, tr, None);
        }
        head
    }
}

impl Player {
    fn rig(&self, clip: Clip, index: usize, left: bool, blink: bool) -> &Rig {
        let i = index % self.clips[&clip].len();
        &self.rigs[&(clip, i, left, blink && clip == Clip::Stay && index < 2)]
    }

    pub fn head_y(&self, clip: Clip, index: usize) -> f32 {
        self.rig(clip, index, false, false).head_y
    }

    pub fn articulated(
        &self,
        clip: Clip,
        index: usize,
        left: bool,
        blink: bool,
        angles: [f32; 2],
        opacity: f32,
    ) -> (Vec<u8>, [f32; 2]) {
        let rig = self.rig(clip, index, left, blink);
        let mut dst = Pixmap::new(SIZE, SIZE).unwrap();
        let head = rig.paint(&mut dst, angles);
        let horn = self.horn(clip, index);
        let mut center = Point::from_xy(ANCHOR[0] + horn.center[0], ANCHOR[1] + horn.center[1]);
        head.map_point(&mut center);
        if opacity > 0. && !horn.pixels.is_empty() {
            let mut light = Pixmap::new(SIZE, SIZE).unwrap();
            for &(i, src) in &horn.pixels {
                light.data_mut()[i..i + 4].copy_from_slice(&src);
            }
            let paint = PixmapPaint {
                opacity,
                quality: FilterQuality::Bilinear,
                ..Default::default()
            };
            dst.draw_pixmap(0, 0, light.as_ref(), &paint, head, None);
        }
        (dst.take(), [center.x - ANCHOR[0], center.y - ANCHOR[1]])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_rig() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let player = Player::load(&root).unwrap();
        // Measure the tip relative to its root, without the spring or body translation.
        let tip = |i| {
            let rig = player.rig(Clip::Run, i, false, false);
            let layer = rig.layers.iter().find(|l| l.joint == Joint::Tail).unwrap();
            let mut sum = 0.;
            let mut weight = 0.;
            for (y, row) in layer
                .image
                .pixels()
                .chunks(layer.image.width() as usize)
                .enumerate()
            {
                for pixel in row.iter().take(6) {
                    let a = pixel.alpha() as f32;
                    sum += a * (layer.top as f32 + y as f32 + 0.5 - rig.tail.y);
                    weight += a;
                }
            }
            sum / weight
        };
        let heights = (0..10).map(tip).collect::<Vec<_>>();
        let range = heights.iter().copied().fold(f32::MIN, f32::max)
            - heights.iter().copied().fold(f32::MAX, f32::min);
        eprintln!("tail tip y {heights:.2?}, range {range:.2}");
        assert!(range > 3.);
        assert!((tip(2) - tip(9)).abs() < 1.);
        assert!((tip(0) - tip(8)).abs() > 1.);
        for hair in 1..=5 {
            let look = super::super::Appearance {
                hair,
                stripe: true,
                ..Default::default()
            };
            let styled = Player::load_with_appearance(&root, &look.transforms(), false).unwrap();
            for left in [false, true] {
                let layers = |i| {
                    styled
                        .rig(Clip::Run, i, left, false)
                        .layers
                        .iter()
                        .filter(|l| l.joint == Joint::Tail)
                        .collect::<Vec<_>>()
                };
                let first = layers(0);
                let next = layers(1);
                assert_eq!(first.len(), 2);
                assert_eq!(next.len(), 2);
                for j in 0..2 {
                    assert!(
                        first[j].image.data() != next[j].image.data(),
                        "style {hair} layer {j}"
                    );
                }
            }
        }
        for clip in [Clip::Stay, Clip::Run] {
            let rig = player.rig(clip, 0, false, false);
            for joint in [Joint::Head, Joint::Hair, Joint::Tail] {
                assert!(rig.layers.iter().any(|l| l.joint == joint));
            }
            let (base, h) = player.articulated(clip, 0, false, false, [0., 0.], 1.);
            let (turned, t) = player.articulated(clip, 0, false, false, [25., 0.], 1.);
            assert_ne!(h, t);
            assert!(base != turned);
            let (sway, center) = player.articulated(clip, 0, false, false, [25., 8.], 1.);
            assert_eq!(center, t);
            assert!(sway != turned);
        }
    }
}
