//! End-to-end comparison with tools/integration.as.in. A fresh log can replace
//! the checked-in snapshots without changing the scenario or expected labels.
use super::*;
use remains_sim::Input;
use winit::keyboard::KeyCode::*;

const FIELDS: &str = "locX locY table.saveLoot table.active table.empty ammo.saveLoot p32.kol p32.mass hold status holder mass2 massW calcMass calcMassW speedShtr maxSpeed walkSpeed noStairs t_battle";

fn snapshot(s: &GameSession) -> Vec<String> {
    let l = &s.logic;
    let c = &l.rt;
    let get = |obj: &V, key: &str| c.get(obj.clone(), key).unwrap();
    let num = |obj: &V, key: &str| c.num(get(obj, key)).to_string();
    let bit = |v: V| u8::from(c.truth(v)).to_string();
    let mut row = vec![num(&l.land, "locX"), num(&l.land, "locY")];
    let interact = |id: &str| {
        s.land[&s.room]
            .grid
            .1
            .boxes
            .iter()
            .enumerate()
            .find(|(_, b)| b.spec.id == id && b.x > 1600. && b.y > 550. && !b.contents.is_empty())
            .map(|(i, _)| s.interaction(i).unwrap())
    };
    if let Some(t) = interact("table") {
        row.extend([
            num(&t, "saveLoot"),
            bit(get(&t, "active")),
            u8::from(c.text(get(&t, "cont")) == "empty").to_string(),
        ]);
    } else {
        row.extend(vec!["-1".into(); 3]);
    }
    row.push(interact("ammobox").map_or_else(|| "-1".into(), |v| num(&v, "saveLoot")));
    let rounds = get(&get(&l.invent, "items"), "p32");
    if c.truth(rounds.clone()) {
        row.extend([num(&rounds, "kol"), num(&rounds, "mass")]);
    } else {
        row.extend(["0".into(), s.materials.ammo_mass["p32"].to_string()]);
    }
    let gun = get(&l.player, "currentWeapon");
    if c.truth(gun.clone()) {
        assert_eq!(get(&gun, "id"), "r32".into());
        let html = c.text(get(&get(&l.gui, "holder"), "htmlText"));
        let text = html
            .split_once('>')
            .unwrap()
            .1
            .strip_suffix("</span>")
            .unwrap();
        assert!(s.panel()[1].contains(text));
        row.extend([
            num(&gun, "hold"),
            c.text(c.call(gun, "status", vec![]).unwrap()),
            text.replace(' ', "_"),
        ]);
    } else {
        row.extend(["-1".to_owned(), "-1".to_owned(), "-".to_owned()]);
    }
    let p = get(&l.player, "pers");
    row.extend([
        num(&get(&l.invent, "mass"), "2"),
        num(&l.invent, "massW"),
        bit(get(&l.world, "calcMass")),
        bit(get(&l.world, "calcMassW")),
        num(&p, "speedShtr"),
        num(&p, "maxSpeed"),
        num(&l.player, "walkSpeed"),
        bit(get(&l.player, "noStairs")),
        num(&l.world, "t_battle"),
    ]);
    row
}

#[test]
#[ignore = "requires REMAINS_GAME"]
fn air_inventory_chain() {
    let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
    let (land, data) = remains_import::load_land(&root).unwrap();
    let start = crate::SCENARIOS[9].start;
    let mut s = GameSession::new(
        World::with_stats(start, data.player_stats),
        (4, 0),
        land,
        data,
    )
    .unwrap();
    let trace = std::env::var_os("REMAINS_CHAIN_LOG")
        .map(|path| std::fs::read_to_string(path).unwrap())
        .unwrap_or_else(|| include_str!("integration.txt").to_owned());
    let mut rows = trace.lines().filter_map(|line| line.strip_prefix("CHAIN "));
    let fields = FIELDS.split_whitespace().collect::<Vec<_>>();
    let mut differences = Vec::new();
    let stages = "start ammo table paused tick load loaded unload unloaded reload away back light heavy blocked normal disabled reset soft_pick soft_tick";
    for label in stages.split_whitespace() {
        let set = |s: &GameSession, key: &str, v: V| {
            s.logic.rt.set(s.logic.world.clone(), key, v).unwrap();
        };
        let step = |s: &mut GameSession| {
            assert!(!s.tick(Input::default()).unwrap());
        };
        match label {
            "start" | "reset" => {
                if label == "reset" {
                    s.reset((4, 0), start).unwrap();
                }
                s.set_hard_inventory(true).unwrap();
                set(&s, "t_battle", 30.into());
            }
            "ammo" => s.action(KeyF).unwrap(),
            "table" => {
                s.action(KeyF).unwrap();
                // tools/integration.as.in calls g.changeWeapon("r32", true) after takeChain.
                s.logic.select_weapon("r32").unwrap();
                s.refresh_panel(KeyQ).unwrap();
            }
            "paused" | "tick" => {
                set(&s, "onPause", (label == "paused").into());
                step(&mut s);
            }
            "soft_pick" => {
                set(&s, "hardInv", false.into());
                s.action(KeyF).unwrap();
            }
            "soft_tick" => step(&mut s),
            "load" => s.action(KeyL).unwrap(),
            "unload" => s.action(KeyU).unwrap(),
            "loaded" | "unloaded" => step(&mut s),
            "reload" => {
                s.action(KeyL).unwrap();
                step(&mut s);
            }
            "away" | "back" => {
                s.room = if label == "away" { (3, 0) } else { (4, 0) };
                s.enter_room().unwrap();
                s.logic.apply_load().unwrap();
            }
            "light" | "heavy" | "blocked" | "normal" | "disabled" => {
                let c = &s.logic.rt;
                let p = c.get(s.logic.player.clone(), "pers").unwrap();
                match label {
                    "blocked" => {
                        c.set(p, "maxmW", 0.into()).unwrap();
                    }
                    "normal" => {
                        c.set(p.clone(), "maxm2", 1000.into()).unwrap();
                        c.set(p, "maxmW", 7.into()).unwrap();
                    }
                    _ => {
                        if label == "disabled" {
                            set(&s, "hardInv", false.into());
                        }
                        c.set(
                            p,
                            "maxm2",
                            if label == "light" {
                                4.5.into()
                            } else {
                                0.into()
                            },
                        )
                        .unwrap();
                    }
                }
                set(
                    &s,
                    if label == "blocked" {
                        "calcMassW"
                    } else {
                        "calcMass"
                    },
                    true.into(),
                );
                step(&mut s);
            }
            _ => unreachable!(),
        }
        let mut expected = rows
            .next()
            .expect("missing AIR snapshot")
            .split_whitespace();
        assert_eq!(expected.next(), Some(label));
        let expected = expected.collect::<Vec<_>>();
        let actual = snapshot(&s);
        assert_eq!(expected.len(), fields.len(), "{label}");
        assert_eq!(actual.len(), fields.len());
        for ((key, air), rust) in fields.iter().zip(expected).zip(actual) {
            if air != rust {
                differences.push(format!("{label} {key} AIR={air} Rust={rust}"));
            }
        }
    }
    assert!(rows.next().is_none());
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}
