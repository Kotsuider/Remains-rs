use super::{arg, get_bool, get_num, is_nullish, to_i32};
use crate::{Result, Runtime, V, V::U};

fn publish(c: &Runtime, w: &V, x: f64, y: f64) -> Result<()> {
    for layer in [
        c.get(w.clone(), "visual")?,
        c.get(c.get(w.clone(), "sats")?, "vis")?,
    ] {
        c.set(layer.clone(), "x", x.into())?;
        c.set(layer, "y", y.into())?;
    }
    Ok(())
}

// @as3 verified fe.inter.Camera.setLoc | Stage and location bounds, static rooms and zoom. See camera_air.
pub(super) fn set_location(c: &Runtime, cam: V, args: &[V]) -> Result<V> {
    let loc = arg(args, 0);
    if is_nullish(&loc) {
        return Ok(U);
    }
    let w = c.get(cam.clone(), "w")?;
    let stage = c.get(w.clone(), "swfStage")?;
    let mut moved = false;
    for (screen, size, limit, max, range, shake) in [
        ("screenX", "stageWidth", "limX", "maxsx", "maxvx", "quakeX"),
        ("screenY", "stageHeight", "limY", "maxsy", "maxvy", "quakeY"),
    ] {
        let span = to_i32(get_num(c, &stage, size)?) as f64;
        let end = get_num(c, &loc, limit)?;
        moved |= end - 40. > span;
        c.set(cam.clone(), screen, span.into())?;
        c.set(cam.clone(), max, end.into())?;
        c.set(cam.clone(), range, (end.trunc() - span).into())?;
        c.set(cam.clone(), shake, 0.into())?;
    }
    c.set(cam.clone(), "moved", moved.into())?;
    if !moved {
        let x = (-get_num(c, &cam, "maxvx")? / 2.).trunc();
        let y = (-get_num(c, &cam, "maxvy")? / 2.).trunc();
        c.set(cam.clone(), "vx", x.into())?;
        c.set(cam.clone(), "vy", y.into())?;
        publish(c, &w, x, y)?;
    }
    c.call(cam, "setZoom", vec![])?;
    Ok(U)
}

fn offset(focus: f64, center: f64, limit: f64) -> f64 {
    if limit < 0. {
        (-limit / 2.).trunc()
    } else {
        (center - focus).trunc().clamp(-limit, 0.)
    }
}

fn track(c: &Runtime, cam: &V, player: &V, look: bool) -> Result<()> {
    let n = |key: &str| get_num(c, cam, key);
    let show = get_bool(c, cam, "showOn")?;
    let mut weight = n("otryv")?;
    if look || show {
        if weight < 1. {
            weight += if show { 0.2 } else { 0.05 };
        }
    } else if weight > 0. {
        weight = (weight - 0.2).max(0.);
    }
    c.set(cam.clone(), "otryv", weight.into())?;
    if look {
        c.set(cam.clone(), "showX", (-1).into())?;
    }
    let cx = n("screenX")? / 2.;
    let cy = n("screenY")? / 2.;
    if !get_bool(c, cam, "camRun")? {
        let scale = n("scaleV")?;
        let mut x = get_num(c, player, "X")? * scale;
        let mut y = get_num(c, player, "Y")? * scale;
        if weight > 0. {
            let (tx, ty, gain) = if n("showX")? >= 0. {
                ("showX", "showY", 1.3)
            } else {
                ("celX", "celY", 1.)
            };
            x += weight * (n(tx)? - cx) * gain;
            y += weight * (n(ty)? - cy) * gain;
        } else {
            let last = n("ovy")?;
            let rise = last - y;
            if rise > 5. && rise < 50. {
                y = last - rise / 4.;
            }
        }
        c.set(cam.clone(), "X", to_i32(x).into())?;
        c.set(cam.clone(), "Y", to_i32(y).into())?;
    }
    c.set(cam.clone(), "ovy", n("Y")?.into())?;
    c.set(cam.clone(), "vx", offset(n("X")?, cx, n("maxvx")?).into())?;
    c.set(
        cam.clone(),
        "vy",
        offset(n("Y")?, cy + 100., n("maxvy")?).into(),
    )?;
    Ok(())
}

fn shake(c: &Runtime, cam: &V, key: &str) -> Result<f64> {
    let mut value = get_num(c, cam, key)?;
    if value != 0. {
        if c.random() > 0.2 {
            value *= -(c.random() * 0.3 + 0.5);
        }
        if value.abs() < 1. {
            value = 0.;
        }
        c.set(cam.clone(), key, value.into())?;
    }
    Ok(value)
}

// @as3 verified fe.inter.Camera.calc | Follow, look, scripted focus and zoom compared with AIR.
pub(super) fn calculate(c: &Runtime, cam: V, args: &[V]) -> Result<V> {
    let w = c.get(cam.clone(), "w")?;
    let ctr = c.get(w.clone(), "ctr")?;
    if get_bool(c, &ctr, "keyZoom")? {
        let loc = c.get(c.get(c.class("World"), "w")?, "loc")?;
        let mode = if !is_nullish(&loc) && get_bool(c, &loc, "sky")? {
            2
        } else {
            1000
        };
        c.call(cam.clone(), "setZoom", vec![mode.into()])?;
        c.set(ctr.clone(), "keyZoom", false.into())?;
    }
    if get_bool(c, &cam, "moved")? {
        track(c, &cam, &arg(args, 0), get_bool(c, &ctr, "keyLook")?)?;
    }
    let n = |key: &str| get_num(c, &cam, key);
    let vx = n("vx")?;
    let vy = n("vy")?;
    publish(
        c,
        &w,
        vx + shake(c, &cam, "quakeX")?,
        vy + shake(c, &cam, "quakeY")?,
    )?;
    c.set(c.class("Snd"), "centrX", n("X")?.into())?;
    c.set(c.class("Snd"), "centrY", n("Y")?.into())?;
    let scale = n("scaleV")?;
    c.set(w.clone(), "celX", ((n("celX")? - vx) / scale).into())?;
    c.set(w.clone(), "celY", ((n("celY")? - vy) / scale).into())?;
    let delta = n("dblack")?;
    if delta != 0. {
        let layer = c.get(w, "vblack")?;
        if delta > 0. {
            c.set(layer.clone(), "visible", true.into())?;
        }
        let alpha = get_num(c, &layer, "alpha")? + delta / 100.;
        c.set(layer.clone(), "alpha", alpha.into())?;
        if (delta > 0. && alpha >= 1.) || (delta < 0. && alpha <= 0.) {
            c.set(cam, "dblack", 0.into())?;
            if delta < 0. {
                c.set(layer, "visible", false.into())?;
            }
        }
    }
    Ok(U)
}
