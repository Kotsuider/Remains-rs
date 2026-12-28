use crate::{Runtime, V};

fn replay(draft: bool) {
    let c = Runtime::default();
    let w = c.instance("World");
    c.set(c.class("World"), "w", w.clone()).unwrap();
    let link = |obj: &V, key: &str, name: &str| c.set(obj.clone(), key, c.instance(name)).unwrap();
    let cam = link(&w, "cam", "Camera");
    let g = link(&w, "gg", "UnitPlayer");
    let loc = link(&w, "loc", "Location");
    let ctr = link(&w, "ctr", "Ctr");
    let stage = link(&w, "swfStage", "Stage");
    let vis = link(&w, "visual", "Sprite");
    link(&w, "vscene", "MovieClip");
    let sats = link(&w, "sats", "Sats");
    link(&sats, "vis", "MovieClip");
    let grafon = link(&w, "grafon", "Grafon");
    for key in ["ramL", "ramR", "ramT", "ramB"] {
        link(&grafon, key, "MovieClip");
    }
    let gui = link(&w, "gui", "GUI");
    link(&gui, "info", "TextField");
    link(&gui, "vis", "MovieClip");
    let put = |obj: &V, key: &str, v: V| {
        c.set(obj.clone(), key, v).unwrap();
    };
    put(&gui, "gg", g.clone());
    put(&cam, "w", w.clone());
    put(&cam, "celX", 907.into());
    put(&cam, "celY", 333.into());
    let call = |name: &str, arg: &V| {
        if draft {
            #[cfg(feature = "upper-draft")]
            {
                let f = crate::upper::lookup("Camera", name).unwrap().0;
                c.call_frame(|| f(&c, cam.clone(), std::slice::from_ref(arg)))
                    .unwrap();
                return;
            }
        }
        c.call(cam.clone(), name, vec![arg.clone()]).unwrap();
    };
    let rows = include_str!("camera_air.txt").lines();
    assert_eq!(rows.clone().count(), 12);
    for (i, line) in rows.enumerate() {
        let a: Vec<f64> = line
            .split_whitespace()
            .skip(1)
            .map(|x| x.parse().unwrap())
            .collect();
        assert_eq!(a.len(), 19);
        assert_eq!(a[0], i as f64);
        if i == 0 || i == 11 {
            put(&stage, "stageWidth", a[1].into());
            put(&stage, "stageHeight", a[2].into());
            put(&loc, "limX", a[3].into());
            put(&loc, "limY", a[4].into());
            put(&cam, "isZoom", 0.into());
            call("setLoc", &loc);
        }
        put(&g, "X", a[5].into());
        put(&g, "Y", a[6].into());
        put(&ctr, "keyLook", matches!(i, 5 | 6).into());
        put(&ctr, "keyZoom", matches!(i, 9 | 10).into());
        put(&cam, "showOn", (i == 7).into());
        if i == 7 {
            put(&cam, "showX", 1200.into());
            put(&cam, "showY", 100.into());
        }
        call("calc", &g);
        for ((obj, key), want) in [
            (&cam, "moved"),
            (&cam, "isZoom"),
            (&cam, "scaleV"),
            (&cam, "X"),
            (&cam, "Y"),
            (&cam, "vx"),
            (&cam, "vy"),
            (&cam, "otryv"),
            (&vis, "x"),
            (&vis, "y"),
            (&w, "celX"),
            (&w, "celY"),
        ]
        .into_iter()
        .zip(&a[7..])
        {
            let actual = c.num(c.get(obj.clone(), key).unwrap());
            assert!(
                (actual - want).abs() < 1e-8,
                "frame {i} {key} AIR={want} Rust={actual}"
            );
        }
    }
}

#[cfg(feature = "upper-draft")]
#[test]
fn translation_matches_air() {
    replay(true);
}

#[test]
fn native_matches_air() {
    replay(false);
}
