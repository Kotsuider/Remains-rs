use crate::{Result, Runtime, V};
fn replay(draft: bool) -> Result<()> {
    let c = Runtime::default();
    let w = c.instance("World");
    c.set(c.class("World"), "w", w.clone())?;
    let link = |obj: &V, key: &str, name: &str| c.set(obj.clone(), key, c.instance(name));
    let cam = link(&w, "cam", "Camera")?;
    c.set(cam.clone(), "w", w.clone())?;
    for (key, n) in [
        ("screenX", 1280),
        ("screenY", 800),
        ("maxsx", 1920),
        ("maxsy", 1000),
        ("isZoom", 2),
    ] {
        c.set(cam.clone(), key, n.into())?;
    }
    link(&w, "visual", "Sprite")?;
    link(&w, "vscene", "MovieClip")?;
    link(&link(&w, "sats", "Sats")?, "vis", "MovieClip")?;
    let grafon = link(&w, "grafon", "Grafon")?;
    for k in ["ramL", "ramR", "ramT", "ramB"] {
        link(&grafon, k, "MovieClip")?;
    }
    let pip = link(&w, "pip", "PipBuck")?;
    let page = c.instance("PipPageOpt");
    c.set(page.clone(), "pip", pip.clone())?;
    c.set(page.clone(), "page2", 3.into())?;
    let e = c.instance("Event");
    let check = link(&e, "target", "CheckBox")?;
    c.set(e.clone(), "currentTarget", check.clone())?;
    let row = link(&check, "parent", "MovieClip")?;
    let id = link(&row, "id", "TextField")?;
    let flags = [
        "dialOn",
        "matFilter",
        "helpMess",
        "sysCur",
        "hintTele",
        "showFavs",
        "quakeCam",
        "errorShowOpt",
        "zoom100",
    ];
    for key in flags {
        c.set(w.clone(), key, false.into())?;
    }
    c.set(w.clone(), "showHit", 2.into())?;
    for line in include_str!("options_air.txt").lines() {
        let a: Vec<_> = line.split_whitespace().collect();
        c.set(id.clone(), "text", a[1].into())?;
        c.set(check.clone(), "selected", (a[2] == "1").into())?;
        c.set(pip.clone(), "light", (a[3] == "1").into())?;
        c.set(pip.clone(), "isSaveConf", false.into())?;
        if draft {
            #[cfg(feature = "upper-draft")]
            {
                let f = crate::upper::lookup("PipPageOpt", "optCheck").unwrap().0;
                c.call_frame(|| f(&c, page.clone(), std::slice::from_ref(&e)))?;
            }
        } else {
            c.call(page.clone(), "optCheck", vec![e.clone()])?;
        }
        let fields = std::iter::once((&w, "showHit"))
            .chain(flags.map(|k| (&w, k)))
            .chain([(&cam, "isZoom"), (&pip, "isSaveConf")]);
        assert_eq!(a.len(), 16);
        for ((obj, key), want) in fields.zip(&a[4..]) {
            assert_eq!(
                c.num(c.get(obj.clone(), key)?),
                want.parse::<f64>().unwrap(),
                "{line}: {key}"
            );
        }
    }
    Ok(())
}
#[cfg(feature = "upper-draft")]
#[test]
fn translation_matches_air() {
    replay(true).unwrap();
}
#[test]
fn native_matches_air() {
    replay(false).unwrap();
}
