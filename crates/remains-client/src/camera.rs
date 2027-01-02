use remains_sim::Point;

/// Interpolate the world layer published by Camera.calc between fixed ticks.
#[derive(Default)]
pub struct Camera {
    previous: Point,
    origin: Point,
    pub pixels: f64,
    pub scale: f32,
}

impl Camera {
    pub fn publish(&mut self, x: f64, y: f64, zoom: f64, snap: bool) {
        let scale = (self.pixels * zoom) as f32;
        let origin = Point {
            x: -x / zoom,
            y: -y / zoom,
        };
        self.previous = if snap || self.scale != scale {
            origin
        } else {
            self.origin
        };
        self.origin = origin;
        self.scale = scale;
    }

    pub fn view(&self, alpha: f64) -> [f32; 4] {
        let lerp = |a: f64, b: f64| (a + (b - a) * alpha) as f32;
        [
            lerp(self.previous.x, self.origin.x),
            lerp(self.previous.y, self.origin.y),
            self.scale,
            0.,
        ]
    }
}

use remains_import::player::ui_skins::{HEIGHT, WIDTH};

pub fn canvas_point([x, y]: [f32; 2], [w, h]: [f32; 2]) -> [f32; 2] {
    let fit = (w / WIDTH as f32).min(h / HEIGHT as f32).max(f32::EPSILON);
    [
        (x - w / 2.) / fit + WIDTH as f32 / 2.,
        (y - h / 2.) / fit + HEIGHT as f32 / 2.,
    ]
}
impl Camera {
    pub fn aim(&self, [x, y]: [f32; 2], alpha: f64) -> Option<Point> {
        let [vx, vy, scale, _] = self.view(alpha);
        (scale > 0. && x >= 0. && y >= 0.).then(|| Point {
            x: f64::from(vx + x / scale),
            y: f64::from(vy + y / scale),
        })
    }
    pub fn anchor(&self, [x, y]: [f64; 2], alpha: f64, size: (u32, u32)) -> [f32; 2] {
        let [vx, vy, scale, _] = self.view(alpha);
        canvas_point(
            [(x as f32 - vx) * scale, (y as f32 - vy) * scale],
            [size.0 as f32, size.1 as f32],
        )
    }
}
#[test]
fn aim_and_anchor_share_interpolation() {
    let mut camera = Camera {
        pixels: 1.6,
        ..Default::default()
    };
    camera.publish(-300., -40., 1.25, true);
    camera.publish(-400., -60., 1.25, false);
    for (w, h) in [(1200, 800), (1920, 1080), (900, 1200)] {
        for a in [0., 0.4, 1.] {
            let at = [425., 378.];
            let p = camera.aim(at, a).unwrap();
            let projected = camera.anchor([p.x, p.y], a, (w, h));
            let hit = canvas_point(at, [w as f32, h as f32]);
            for i in 0..2 {
                assert!((hit[i] - projected[i]).abs() < 0.001);
            }
        }
    }
    assert!(camera.aim([-1., 0.], 1.).is_none());
}
