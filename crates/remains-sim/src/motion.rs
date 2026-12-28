//! Pers supplies movement limits. Only World advances bodies. The object graph
//! exposes completed ticks, never interpolated render positions.
use super::{Body, Point, Support, Water, World, objects::CrateBody};
use remains_logic::{Flow, PlayerSpeeds, Result, Runtime, V};

impl Body {
    pub(super) fn speeds(&self) -> PlayerSpeeds {
        self.runtime_speeds
            .unwrap_or_else(|| self.pers.speeds(self.stats))
    }
}

fn bounds(c: &Runtime, obj: &V, pos: Point, speed: Point, w: f64, h: f64) -> Result<()> {
    for (field, v) in [
        ("X", pos.x),
        ("Y", pos.y),
        ("dx", speed.x),
        ("dy", speed.y),
        ("scX", w),
        ("scY", h),
        ("X1", pos.x - w / 2.),
        ("X2", pos.x + w / 2.),
        ("Y1", pos.y - h),
        ("Y2", pos.y),
    ] {
        c.set(obj.clone(), field, v.into())?;
    }
    Ok(())
}

impl World {
    pub fn seed_movement(
        c: &Runtime,
        player: &V,
        pers: &V,
        stats: super::PlayerStats,
    ) -> Result<()> {
        // Test rooms skip the campaign character reset.
        for (key, value) in [
            ("allSpeedMult", 1.),
            ("runSpeedMult", 2.),
            ("speedPlavMult", 1.),
            ("maxSpeed", 100.),
            ("speedShtr", 0.),
            ("ableFly", 0.),
        ] {
            c.set(pers.clone(), key, value.into())?;
        }
        for (key, value) in [
            ("osnSpeed", stats.speed),
            ("stayY", stats.height),
            ("massa", stats.mass),
            ("accel", stats.accel),
        ] {
            c.set(player.clone(), key, value.into())?;
        }
        Ok(())
    }

    pub fn read_movement(&mut self, c: &Runtime, player: &V, world: &V) -> Result<()> {
        let pers = c.get(player.clone(), "pers")?;
        c.call(player.clone(), "setSpeeds", vec![])?;
        let number = |obj: &V, key: &str| {
            let v = c.num(c.get(obj.clone(), key)?);
            if v.is_finite() && v >= 0. {
                Ok(v)
            } else {
                Err(Flow::Error(format!("Invalid movement field {key}: {v}")))
            }
        };
        let speeds = PlayerSpeeds {
            walk: number(player, "walkSpeed")?,
            run: number(player, "runSpeed")?,
            swim: number(player, "plavSpeed")?,
            crouch: number(player, "sitSpeed")?,
            climb: number(player, "lazSpeed")?,
        };
        let mut modifiers = self.body.pers;
        modifiers.swim_mult = number(&pers, "speedPlavMult")?;
        modifiers.able_fly = c.truth(c.get(pers.clone(), "ableFly")?);
        modifiers.load = number(&pers, "speedShtr")? as u8;
        modifiers.in_battle = c.num(c.get(world.clone(), "t_battle")?) > 0.
            || c.truth(c.get(world.clone(), "testBattle")?);
        self.body.pers = modifiers;
        self.body.runtime_speeds = Some(speeds);
        Ok(())
    }

    pub fn platform_slot(&self) -> Option<usize> {
        self.body
            .platform
            .filter(|_| self.body.support == Support::Shelf)
            .map(|p| p.0)
    }

    pub fn publish_player(&self, c: &Runtime, player: &V, platform: V) -> Result<()> {
        let b = &self.body;
        bounds(c, player, b.pos, b.speed, b.stats.width, b.height)?;
        let material = match b.support {
            Support::Solid => 1,
            Support::Slope | Support::Shelf => 2,
            _ => 0,
        };
        if material != 0 {
            c.set(player.clone(), "stayPhis", material.into())?;
        }
        let ladder = if b.support == Support::Ladder {
            b.ladder_side
        } else {
            0
        };
        for (field, v) in [
            ("stay", (material != 0).into()),
            ("stayOsn", platform),
            ("osndx", b.carry.x.into()),
            ("osndy", b.carry.y.into()),
            ("isLaz", i32::from(ladder).into()),
            ("inWater", (b.water != Water::Dry).into()),
            ("isPlav", (b.water == Water::Swimming).into()),
            ("isSit", (b.height < b.stats.height).into()),
            ("isRun", b.running.into()),
            ("walk", i32::from(b.walk).into()),
            ("storona", i32::from(b.facing).into()),
            ("stam", b.stamina.into()),
            ("dash_t", i32::from(b.dash_left).into()),
            ("isFly", b.flying.into()),
            ("jumpp", i32::from(b.jump_left).into()),
            ("inBattle", b.pers.in_battle.into()),
        ] {
            c.set(player.clone(), field, v)?;
        }
        Ok(())
    }
}

impl CrateBody {
    pub fn publish(&self, c: &Runtime, obj: &V) -> Result<()> {
        bounds(
            c,
            obj,
            self.pos,
            self.speed,
            self.spec.width,
            self.spec.height,
        )?;
        for (field, v) in [
            ("cdx", (self.pos.x - self.prev.x).into()),
            ("cdy", (self.pos.y - self.prev.y).into()),
            ("stay", self.grounded.into()),
            ("isPlav", self.wet.into()),
            ("isPlav2", self.submerged.into()),
            ("fixPlav", self.floating.into()),
        ] {
            c.set(obj.clone(), field, v)?;
        }
        Ok(())
    }
}
