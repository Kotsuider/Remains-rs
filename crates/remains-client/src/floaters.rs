//! World-anchored pickup names and experience numbers (`GUI.floatText`, `Pers.expa`).
use crate::session::GameSession;
use remains_import::Coord;
use remains_sim::Point;

pub const TAKE_LIFE: u16 = 50;
pub const NUMB_LIFE: u16 = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Floater {
    pub room: Coord,
    pub x: f64,
    pub y: f64,
    pub dy: f64,
    pub brake: f64,
    pub life: u16,
    pub max_life: u16,
    pub text: String,
    pub color: [u8; 3],
    pub alpha: f32,
    pub fade: bool,
    pub scale: f32,
}

impl Floater {
    pub fn draw_alpha(&self) -> f32 {
        if self.fade {
            if self.life < 9 {
                (f32::from(self.life) / 10.).clamp(0., 1.)
            } else {
                1.
            }
        } else {
            self.alpha
        }
    }
}

#[derive(Default)]
pub struct Floaters {
    pub items: Vec<Floater>,
    t_bulb: u8,
    float_dy: f64,
    revision: u64,
}

pub fn take_color(index: i32) -> [u8; 3] {
    match index {
        0 => [0x99, 0x99, 0x99],
        1 => [0x00, 0xFF, 0xFF],
        2 => [0xFF, 0xFF, 0x00],
        3 => [0xFF, 0x99, 0x00],
        4 => [0xFC, 0x7F, 0xED],
        5 => [0xFF, 0x33, 0x33],
        6 => [0xBB, 0x99, 0xFF],
        7 => [0xC4, 0x92, 0x6C],
        8 => [0x98, 0xBD, 0x34],
        9 => [0xFF, 0x33, 0x33],
        _ => [0x00, 0xFF, 0x99],
    }
}

pub fn numb_color(frame: u32) -> [u8; 3] {
    match frame {
        1 => [0xFF, 0x92, 0x0E],
        2 => [0xFF, 0x66, 0x66],
        3 => [0xC8, 0x6D, 0xFF],
        4 => [0x66, 0xFF, 0x00],
        5 => [0xB4, 0xFF, 0x16],
        6 => [0x25, 0xD5, 0xFF],
        7 => [0xFF, 0xFF, 0x00],
        8 | 9 => [0xFF, 0xE1, 0x98],
        10 => [0x99, 0x99, 0x99],
        11 => [0xFA, 0xB0, 0xF7],
        _ => [0xFF, 0xE1, 0x98],
    }
}

impl Floaters {
    pub fn clear(&mut self) {
        if !self.items.is_empty() {
            self.items.clear();
            self.revision = self.revision.wrapping_add(1);
        }
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn current(&self, room: Coord) -> impl Iterator<Item = &Floater> {
        self.items.iter().filter(move |f| f.room == room)
    }
    pub fn push_take(&mut self, room: Coord, feet: Point, lim_x: f64, text: String, color: i32) {
        if self.t_bulb == 0 {
            self.float_dy = 0.;
        } else {
            self.float_dy -= 20.;
        }
        let mut y = feet.y - 80. + self.float_dy;
        if y < 40. {
            y -= 100.;
        }
        let x = feet.x.clamp(50., (lim_x - 50.).max(50.));
        self.items.push(Floater {
            room,
            x,
            y,
            dy: -1.,
            brake: 1.,
            life: TAKE_LIFE,
            max_life: TAKE_LIFE,
            text,
            color: take_color(color),
            alpha: 1.,
            fade: true,
            scale: 1.,
        });
        self.t_bulb = 10;
        self.revision = self.revision.wrapping_add(1);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn push_numb(
        &mut self,
        room: Coord,
        x: f64,
        y: f64,
        text: String,
        frame: u32,
        alpha: f32,
        scale: f32,
        mut rand: impl FnMut() -> f64,
    ) {
        let x = x + (rand() - 0.5) * 20.;
        let y = y + (rand() - 0.5) * 20.;
        self.items.push(Floater {
            room,
            x,
            y,
            dy: -1.,
            brake: 0.98,
            life: NUMB_LIFE,
            max_life: NUMB_LIFE,
            text,
            color: numb_color(frame),
            alpha,
            fade: false,
            scale,
        });
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn step(&mut self, room: Coord) {
        if self.t_bulb > 0 {
            self.t_bulb -= 1;
        }
        let mut changed = false;
        self.items.retain_mut(|f| {
            changed = true;
            f.y += f.dy;
            f.dy *= f.brake;
            if f.room == room {
                f.life = f.life.saturating_sub(1);
            }
            f.life > 0
        });
        if changed {
            self.revision = self.revision.wrapping_add(1);
        }
    }
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn t_bulb(&self) -> u8 {
        self.t_bulb
    }
}

impl GameSession {
    pub(crate) fn float_pickup(&mut self, id: &str, count: u32) -> remains_logic::Result<()> {
        let c = &self.logic.rt;
        let item = self.logic.item(id, &self.materials)?;
        let tip = c.text(c.get(item.clone(), "tip")?);
        let fc = c.num(c.get(item.clone(), "fc")?);
        let mut color = match tip.as_str() {
            "weapon" | "spell" => 5,
            "armor" | "e" | "a" => 3,
            "scheme" => 7,
            "med" => 1,
            "book" => 4,
            "instr" | "art" | "impl" => 6,
            "valuables" => 2,
            "him" | "pot" => 1,
            "key" | "spec" => 6,
            "equip" => 8,
            _ => 0,
        };
        if fc > 0. && fc <= 9. {
            color = fc as i32;
        }
        let name = self.item_name(id);
        let text = if count > 1 {
            format!("{name} ({count})")
        } else {
            name
        };
        let feet = self.world.sample(1.);
        let lim_x = remains_import::WIDTH as f64 * 40.;
        let room = self.room;
        self.floaters.push_take(room, feet, lim_x, text, color);
        Ok(())
    }

    pub(crate) fn float_xp(&mut self, amount: f64) {
        let amount = amount.round() as i64;
        if amount <= 0 {
            return;
        }
        let p = self.world.sample(1.);
        let height = self.world.height();
        let room = self.room;
        let mut rand = || self.logic.rt.random();
        self.floaters.push_numb(
            room,
            p.x,
            p.y - height,
            format!("+{amount}xp"),
            8,
            0.5,
            1.5,
            &mut rand,
        );
    }

    pub(crate) fn float_mana(&mut self, amount: f64) {
        let amount = amount.round();
        if amount <= 5. {
            return;
        }
        let p = self.world.sample(1.);
        let height = self.world.height();
        let room = self.room;
        let mut rand = || self.logic.rt.random();
        self.floaters.push_numb(
            room,
            p.x,
            p.y - height / 2.,
            format!("+{amount:.0}"),
            6,
            1.,
            1.,
            &mut rand,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_text_floats_up_stacks_and_fades() {
        let mut f = Floaters::default();
        let feet = Point { x: 400., y: 300. };
        f.push_take((0, 0), feet, 1920., "Патрон".into(), 3);
        assert_eq!(f.items[0].y, 220.);
        assert_eq!(f.items[0].color, take_color(3));
        f.push_take((0, 0), feet, 1920., "Аптечка".into(), 1);
        assert_eq!(f.items[1].y, 200.);
        for _ in 0..40 {
            f.step((0, 0));
        }
        assert!(f.items[1].y < f.items[0].y + 20.);
        for _ in 0..20 {
            f.step((0, 0));
        }
        assert!(f.items.is_empty());
    }

    #[test]
    fn xp_number_uses_numb_palette_and_slows_down() {
        let mut f = Floaters::default();
        f.push_numb((0, 0), 100., 200., "+300xp".into(), 8, 0.5, 1.5, || 0.5);
        let n = &f.items[0];
        assert_eq!((n.x, n.y, n.alpha, n.scale), (100., 200., 0.5, 1.5));
        assert_eq!(n.color, [0xFF, 0xE1, 0x98]);
        let y0 = n.y;
        f.step((0, 0));
        assert!(f.items[0].y < y0);
        assert!(f.items[0].dy.abs() < 1.);
        assert_eq!(f.items[0].draw_alpha(), 0.5);
    }
}
