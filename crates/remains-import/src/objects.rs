use super::{Materials, Result};
use quick_xml::events::BytesStart;
use remains_data::{BoxSpawn, BoxSpec, CELL, WIDTH};
use std::collections::HashMap;

pub fn action(node: &BytesStart<'_>) -> Result<Option<remains_data::RoomAction>> {
    let mut a = super::attributes(node)?;
    Ok(a.remove("act").map(|action| remains_data::RoomAction {
        action,
        number: a.remove("n").and_then(|n| n.parse().ok()),
        event: a.remove("eve").unwrap_or_default(),
        target: a.remove("targ").unwrap_or_default(),
        value: a.remove("val").unwrap_or_default(),
    }))
}

pub fn device(
    node: &BytesStart<'_>,
    materials: &Materials,
    mirror: bool,
    body: Option<usize>,
) -> Result<Option<remains_data::Device>> {
    let a = super::attributes(node)?;
    let Some(id) = a.get("id") else {
        return Ok(None);
    };
    let gate = materials.gates.get(id);
    if gate.is_none()
        && body.is_none()
        && !matches!(
            id.as_str(),
            "area"
                | "elpanel"
                | "checkpoint"
                | "player"
                | "indoor1"
                | "indoor2"
                | "indoor3"
                | "indoor4"
                | "knop3"
                | "wmap"
        )
        && !a
            .get("npc")
            .is_some_and(|id| materials.campaign.npcs.contains_key(id))
    {
        return Ok(None);
    }
    let num = |key: &str, default: usize| {
        a.get(key)
            .or_else(|| gate.and_then(|g| g.get(key)))
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let w = num(
        "w",
        num(
            "size",
            if id.starts_with("indoor") {
                2
            } else if id == "wmap" {
                4
            } else {
                1
            },
        ),
    )
    .clamp(1, WIDTH);
    let h = num(
        "h",
        num(
            "wid",
            if id.starts_with("indoor") {
                2
            } else if id == "wmap" {
                3
            } else {
                1
            },
        ),
    )
    .clamp(1, remains_data::HEIGHT);
    let (x, y) = (num("x", WIDTH), num("y", remains_data::HEIGHT));
    if x >= WIDTH || y >= remains_data::HEIGHT {
        return Ok(None);
    }
    let val = |key: &str| a.get(key).cloned().unwrap_or_default();
    let actions = a
        .get("scr")
        .and_then(|s| materials.scripts.get(s))
        .cloned()
        .unwrap_or_default();
    Ok(Some(remains_data::Device {
        key: val("key"),
        contents_kind: val("cont"),
        group: val("allid"),
        command: val("allact"),
        gravity: if id == "area" {
            a.get("grav")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
        } else {
            None
        },
        code: val("code"),
        npc: val("npc"),
        facing_left: (val("turn") == "-1") != mirror,
        id: id.clone(),
        uid: val("uid"),
        x: if mirror {
            WIDTH.saturating_sub(x + w)
        } else {
            x
        },
        y,
        w,
        h,
        body,
        message: val("mess"),
        actions,
        disabled: val("off") == "1" || val("invis") == "1",
        open: val("open") == "1",
        locked: a
            .get("lock")
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| if id == "door3" { 3 } else { 0 }),
        autoclose: num("autoclose", 0) as u32,
        gate: gate.is_some() && !id.starts_with("indoor"),
        hp: num("hp", 100) as u32,
        threshold: num("thre", 0) as u32,
    }))
}

// AIR vis.width / vis.height at construction, measured for the tutorial bank.
// XML scx/scy take precedence. Ignore unmeasured kinds rather than guessing.
fn dimensions(id: &str) -> Option<(f64, f64)> {
    Some(match id {
        "woodbox" | "box" | "mcrate1" | "safe" => (60., 60.),
        "bigbox" => (100., 80.),
        "chest" => (60., 40.),
        "case" | "detonator" => (36., 30.),
        "ammobox" => (36., 27.),
        "explbox" => (38., 30.),
        "instr1" => (75., 51.),
        "instr2" => (73., 49.),
        "radbarrel" => (40., 57.),
        "weapbox" => (48., 78.),
        "weapcase" => (98., 34.),
        "work" => (80., 37.),
        "couch" => (80., 20.),
        "table" => (62., 40.),
        "wallcab" => (32., 40.),
        "medbox" => (38., 38.),
        "knop1" => (24., 40.),
        "term" | "term1" | "term2" | "term3" | "knop2" | "wallsafe" => (40., 40.),
        _ => return None,
    })
}

// @as3 partial fe.loc.Box.Box | Physical definitions. Random contents and scripts pending.
pub fn definition(id: &str, a: &HashMap<String, String>) -> Result<Option<BoxSpec>> {
    if a.get("tip").map(String::as_str) != Some("box") {
        return Ok(None);
    }
    let Some((w, h)) = dimensions(id) else {
        return Ok(None);
    };
    let val = |name: &str, default: f64| -> Result<f64> {
        let v = a
            .get(name)
            .map(|s| s.parse::<f64>())
            .transpose()?
            .unwrap_or(default);
        if !v.is_finite() {
            return Err(format!("invalid {id}.{name}").into());
        }
        Ok(v)
    };
    let width = val("scx", w)?;
    let height = val("scy", h)?;
    let fixed = val("wall", 0.)? > 0.;
    let mass = if a.contains_key("massa") {
        val("massa", 0.)? / 50.
    } else {
        width * height * height / 250000. * val("massaMult", 1.)?
    };
    if width <= 0. || height <= 0. || mass <= 0. {
        return Err(format!("invalid box {id}").into());
    }
    Ok(Some(BoxSpec {
        id: id.into(),
        width,
        height,
        mass,
        fixed,
        cells: val("size", 1.)?.max(1.),
        buoyancy: val("plav", 1.)?,
        shelf: (!fixed && width >= 40.) || a.contains_key("shelf"),
    }))
}

// @as3 partial fe.loc.Location.createObj | Fixed XML placements of Box objects.
pub fn placement(
    node: &BytesStart<'_>,
    materials: &Materials,
    mirror: bool,
) -> Result<Option<BoxSpawn>> {
    let Some(id) = node.try_get_attribute("id")? else {
        return Ok(None);
    };
    let Some(spec) = materials.boxes.get(id.unescape_value()?.as_ref()) else {
        return Ok(None);
    };
    let coord = |key: &str| -> Result<f64> {
        Ok(node
            .try_get_attribute(key)?
            .ok_or("missing object position")?
            .unescape_value()?
            .parse::<i32>()? as f64)
    };
    let x = coord("x")? + spec.cells / 2.;
    Ok(Some(BoxSpawn {
        spec: spec.clone(),
        contents: Vec::new(),
        x: if mirror { WIDTH as f64 - x } else { x } * CELL,
        y: (coord("y")? + 1.) * CELL - 1.,
    }))
}
