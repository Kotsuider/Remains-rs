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
    let def = materials.definitions.get(id);
    let gate = def.filter(|attrs| attrs.get("tip").is_some_and(|s| s == "door"));
    if gate.is_none()
        && body.is_none()
        && !id.starts_with("term")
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
                | "knop1"
                | "knop2"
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
    let def_num = |key: &str| {
        def.and_then(|d| d.get(key))
            .and_then(|v| v.parse::<usize>().ok())
    };
    let default_w = if id.starts_with("indoor") {
        2
    } else if id == "wmap" {
        4
    } else {
        1
    };
    let w = num("w", num("size", def_num("size").unwrap_or(default_w))).clamp(1, WIDTH);
    let default_h = if id.starts_with("indoor") {
        2
    } else if id == "wmap" {
        3
    } else {
        1
    };
    let h =
        num("h", num("wid", def_num("wid").unwrap_or(default_h))).clamp(1, remains_data::HEIGHT);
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
    // AllData object definitions supply defaults (e.g. chest lock=1.5
    // lockch=0.85); room placement attributes override them.
    let attr = |k: &str| a.get(k).or_else(|| def.and_then(|m| m.get(k)));
    let value = |k: &str| attr(k).cloned().unwrap_or_default();
    let number = |k: &str, fallback| {
        attr(k)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|n| n.is_finite())
            .unwrap_or(fallback)
    };
    let lock = number("lock", 0.);
    let fixed_lock = (a.contains_key("lock") || a.contains_key("set")).then_some(lock as u8);
    let clear_mine = fixed_lock == Some(0) && !a.contains_key("mine");
    Ok(Some(remains_data::Device {
        shot_target: number("actdam", 0.) > 0. || id == "knop2",
        remote_only: val("inter") == "0",
        prize: val("prize") == "1",
        key: value("key"),
        contents_kind: val("cont"),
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
        checkpoint_main: id == "checkpoint" && val("main") == "1",
        marked: val("sign") == "1",
        checkpoint_tele: id == "checkpoint" && a.contains_key("tele"),
        lock_tip: number("locktip", 1.) as u8,
        time: number("time", 0.) as u32,
        hack: number("hack", 0.) > 0.,
        at_once: number("once", 0.) > 0.,
        mine_tip: number("minetip", 3.) as u8,
        security: remains_data::LockSpec {
            fixed_lock,
            lock,
            lock_level: number("locklevel", 0.) as u8,
            lock_hp: number("lockhp", 10.),
            lock_att: number("lockatt", -100.) as i32,
            lock_ch: number("lockch", 1.),
            low: if a.contains_key("lock") {
                0.
            } else {
                number("low", 0.)
            },
            mine: if clear_mine {
                0
            } else {
                number("mine", 0.) as u8
            },
            mine_ch: value("minech").parse().ok(),
            fixed_mine: a.contains_key("mine") || a.contains_key("set"),
        },
        group: value("allid"),
        command: value("allact"),
        autoclose: num("autoclose", 0) as u32,
        tile_opacity: if id == "area" {
            a.get("tileop")
        } else {
            gate.and_then(|g| g.get("opac"))
        }
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite()),
        gate: gate.is_some() && !id.starts_with("indoor"),
        hp: num("hp", 100) as u32,
        threshold: num("thre", 0) as u32,
        material: num("mat", 0).try_into()?,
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

#[test]
fn mirrored_lock_placement_preserves_zero_and_identity() {
    let mut m = Materials::default();
    let defs = HashMap::from([
        ("lock".into(), "1.5".into()),
        ("lockch".into(), "0.85".into()),
        ("hack".into(), "1".into()),
        ("mine".into(), "2".into()),
    ]);
    m.definitions.insert("chest".into(), defs);
    let mut node = BytesStart::new("obj");
    for kv in [
        ("id", "chest"),
        ("code", "one"),
        ("x", "4"),
        ("y", "7"),
        ("w", "2"),
    ] {
        node.push_attribute(kv);
    }
    let a = device(&node, &m, false, Some(3)).unwrap().unwrap();
    assert_eq!(
        (a.security.lock, a.security.lock_ch, a.security.fixed_lock),
        (1.5, 0.85, None)
    );
    assert!(a.hack);
    node.push_attribute(("lock", "0"));
    node.push_attribute(("hack", "0"));
    let b = device(&node, &m, true, Some(3)).unwrap().unwrap();
    assert_eq!(b.security.fixed_lock, Some(0));
    assert_eq!(b.security.mine, 0);
    assert!(!b.hack);
    assert_eq!(b.x, WIDTH - 6);
    assert_eq!((a.body, a.code), (b.body, b.code));
}

#[test]
fn mirrored_lock_placement_gate_overrides() {
    let mut m = Materials::default();
    m.definitions.insert(
        "door3".into(),
        HashMap::from([
            ("tip".into(), "door".into()),
            ("lock".into(), "3".into()),
            ("hack".into(), "1".into()),
            ("wid".into(), "3".into()),
        ]),
    );
    let mut node = BytesStart::new("obj");
    for kv in [
        ("id", "door3"),
        ("x", "7"),
        ("y", "5"),
        ("hack", "0"),
        ("lock", "0"),
    ] {
        node.push_attribute(kv);
    }
    let gate = device(&node, &m, true, None).unwrap().unwrap();
    assert!(gate.gate && !gate.hack);
    assert_eq!(gate.security.fixed_lock, Some(0));
    assert_eq!(gate.h, 3);
}
