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
