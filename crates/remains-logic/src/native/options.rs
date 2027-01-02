use super::{arg, get_bool, get_num};
use crate::{Result, Runtime, V, V::U};

// @as3 verified fe.inter.PipPageOpt.optCheck | Event.CHANGE, see options_air.
pub(super) fn check(c: &Runtime, page: V, args: &[V]) -> Result<V> {
    let event = arg(args, 0);
    let row = c.get(c.get(event.clone(), "currentTarget")?, "parent")?;
    let id = c.text(c.get(c.get(row, "id")?, "text")?);
    let selected = get_bool(
        c,
        &c.cast(c.get(event, "target")?, "CheckBox", false),
        "selected",
    )?;
    let w = c.get(c.class("World"), "w")?;
    let pip = c.get(page.clone(), "pip")?;
    let hit = get_num(c, &w, "showHit")?;
    let first = if id == "show_hit1" {
        selected
    } else {
        hit > 0.
    };
    let second = if id == "show_hit2" {
        selected
    } else {
        hit == 2.
    };
    c.set(page.clone(), "hit1", first.into())?;
    c.set(page.clone(), "hit2", second.into())?;
    c.set(
        w.clone(),
        "showHit",
        (if first { 1 + i32::from(second) } else { 0 }).into(),
    )?;
    let field = match id.as_str() {
        "dial_on" => "dialOn",
        "mat_filter" => "matFilter",
        "help_mess" => "helpMess",
        "sys_cur" => "sysCur",
        "hint_tele" => "hintTele",
        "show_favs" => "showFavs",
        "quake" => "quakeCam",
        "err_show" => "errorShowOpt",
        "zoom100" => "zoom100",
        _ => "",
    };
    if !field.is_empty() {
        c.set(w.clone(), field, selected.into())?;
    }
    if id == "zoom100" {
        let cam = c.get(w.clone(), "cam")?;
        let mode = if selected { 0 } else { 2 };
        if get_bool(c, &pip, "light")? {
            c.set(cam, "isZoom", mode.into())?;
        } else {
            c.call(cam, "setZoom", vec![mode.into()])?;
        }
    }
    if get_num(c, &page, "page2")? == 6. {
        c.set(w.clone(), &id, selected.into())?;
        c.set(w, "checkLoot", true.into())?;
    }
    c.set(pip, "isSaveConf", true.into())?;
    Ok(U)
}

// @as3 verified fe.inter.PipPageApp.PipPageApp | Page and button visibility in options_swf.
pub(super) fn appearance(c: &Runtime, page: V, args: &[V]) -> Result<V> {
    c.set(page.clone(), "itemClass", c.class("visPipQuestItem"))?;
    c.call_super_ctor(page.clone(), "PipPageApp", args.to_vec())?;
    let vis = c.get(page, "vis")?;
    for i in 1..=5 {
        c.set(
            c.get(vis.clone(), &format!("but{i}"))?,
            "visible",
            false.into(),
        )?;
    }
    Ok(U)
}

// @as3 verified fe.inter.PipPageOpt.PipPageOpt | Page and log in options_swf. File picker deferred.
pub(super) fn settings(c: &Runtime, page: V, args: &[V]) -> Result<V> {
    c.set(page.clone(), "isLC", true.into())?;
    c.set(page.clone(), "itemClass", c.class("visPipOptItem"))?;
    c.call_super_ctor(page.clone(), "PipPageOpt", args.to_vec())?;
    let vis = c.get(page.clone(), "vis")?;
    let file = c.get(page.clone(), "file")?;
    for (target, event, handler) in [
        (c.get(vis.clone(), "butOk")?, "click", "transOk"),
        (c.get(vis.clone(), "butDef")?, "click", "gotoDef"),
        (file.clone(), "select", "selectHandler"),
        (file, "complete", "completeHandler"),
    ] {
        c.call(
            target,
            "addEventListener",
            vec![event.into(), c.get(page.clone(), handler)?],
        )?;
    }
    let root = c.get(c.get(page.clone(), "pip")?, "vis")?;
    c.set(c.get(root, "butHelp")?, "visible", false.into())?;
    let log = c.create("logText", vec![])?;
    c.set(page, "info", c.get(log.clone(), "text")?)?;
    c.set(log.clone(), "x", 20.into())?;
    c.set(log.clone(), "y", 85.into())?;
    c.call(vis, "addChild", vec![log])?;
    Ok(U)
}

fn field(c: &Runtime, node: &V, key: &str) -> Result<V> {
    c.get(c.get(node.clone(), key)?, "text")
}

fn preview(c: &Runtime, page: &V, index: &str) -> Result<()> {
    let slot = c.get(c.get(page.clone(), "arr")?, index)?;
    c.call(
        c.class("PipPageOpt"),
        "showSaveInfo",
        vec![slot, c.get(page.clone(), "vis")?],
    )?;
    Ok(())
}

// @as3 verified fe.inter.PipPageOpt.updateLang | menu_air compares the two actions and a base tab.
pub(super) fn update_lang(c: &Runtime, page: V, _: &[V]) -> Result<V> {
    let vis = c.get(page.clone(), "vis")?;
    for (key, id) in [("butOk", "accept"), ("butDef", "default")] {
        let text = c.call(c.class("Res"), "pipText", vec![id.into()])?;
        c.set(field(c, &vis, key)?, "text", text)?;
    }
    c.call_super(page, "PipPageOpt", "updateLang", vec![])
}

// @as3 verified fe.inter.PipPageOpt.statInfo | Hover on settings and loot rows in menu_air.
pub(super) fn stat_info(c: &Runtime, page: V, args: &[V]) -> Result<V> {
    let vis = c.get(page.clone(), "vis")?;
    let id = || field(c, &c.get(arg(args, 0), "currentTarget")?, "id");
    match get_num(c, &page, "page2")? as i32 {
        3 | 6 => {
            let value = c.call(c.class("Res"), "txt", vec!["p".into(), id()?, 1.into()])?;
            c.set(c.get(vis, "info")?, "htmlText", value)?;
        }
        1 | 2 => {
            if get_num(c, &page, "nSave")? < 0. {
                preview(c, &page, &c.text(id()?))?;
            }
        }
        _ => {
            c.set(c.get(vis, "info")?, "text", "".into())?;
        }
    }
    Ok(U)
}

// @as3 verified fe.inter.PipPageOpt.itemClick | Rebinding guard and opening loot preferences in menu_air.
pub(super) fn item_click(c: &Runtime, page: V, args: &[V]) -> Result<V> {
    let world = c.get(c.class("World"), "w")?;
    if get_bool(c, &c.get(world.clone(), "ctr")?, "setkeyOn")? {
        return Ok(U);
    }
    let event = arg(args, 0);
    let row = c.get(event.clone(), "currentTarget")?;
    match get_num(c, &page, "page2")? as i32 {
        3 => match c.text(field(c, &row, "id")?).as_str() {
            "fullscreen" => {
                c.set(
                    c.get(world, "swfStage")?,
                    "displayState",
                    "fullScreenInteractive".into(),
                )?;
            }
            "autotake" => {
                c.set(page.clone(), "page2", 6.into())?;
                c.call(page, "setStatus", vec![])?;
            }
            _ => (),
        },
        4 => {
            let target = c.get(event, "target")?;
            let parent = c.get(c.get(target.clone(), "parent")?, "name")?;
            let name = c.get(target, "name")?;
            let is_key = |k: &str| parent == k.into() || name == k.into();
            let cell = if is_key("key1") {
                1
            } else if is_key("key2") {
                2
            } else {
                return Ok(U);
            };
            c.set(page.clone(), "setkeyCell", cell.into())?;
            if cell == 1 && field(c, &c.get(row.clone(), "key1")?, "txt")? == "TAB".into() {
                return Ok(U);
            }
            c.set(page.clone(), "setkeyAction", field(c, &row, "id")?)?;
            c.call(page, "showSetKey", vec![])?;
        }
        tab @ (1 | 2) => {
            if tab == 2 {
                if get_bool(c, &c.get(page.clone(), "pip")?, "noAct")? {
                    c.call(c.get(world, "gui")?, "infoText", vec!["noAct".into()])?;
                    return Ok(U);
                }
                if get_bool(c, &c.get(c.get(page.clone(), "gg")?, "pers")?, "hardcore")? {
                    return Ok(U);
                }
            }
            let slot = super::to_i32(c.num(field(c, &row, "id")?));
            if tab == 1 && field(c, &row, "numb")? == "".into() {
                return Ok(U);
            }
            c.set(page.clone(), "nSave", slot.into())?;
            c.call(page.clone(), "setStatItems", vec![])?;
            preview(c, &page, &slot.to_string())?;
            c.set(c.get(c.get(page, "vis")?, "butOk")?, "visible", true.into())?;
        }
        _ => (),
    }
    Ok(U)
}

const DISPLAY: [(&str, &str); 16] = [
    ("fullscreen", ""),
    ("zoom100", "zoom100"),
    ("quake", "quakeCam"),
    ("opt1_1", "globalVol"),
    ("opt1_2", "musicVol"),
    ("opt1_3", "stepVol"),
    ("help_mess", "helpMess"),
    ("dial_on", "dialOn"),
    ("show_hit1", "showHit"),
    ("show_hit2", "showHit"),
    ("hint_tele", "hintTele"),
    ("sys_cur", "sysCur"),
    ("show_favs", "showFavs"),
    ("mat_filter", "matFilter"),
    ("err_show", "errorShowOpt"),
    ("autotake", ""),
];
const LOOT: [&str; 14] = [
    "vsWeaponNew",
    "vsWeaponRep",
    "vsAmmoAll",
    "vsAmmoTek",
    "vsExplAll",
    "vsMedAll",
    "vsHimAll",
    "vsEqipAll",
    "vsStuffAll",
    "vsVal",
    "vsBook",
    "vsFood",
    "vsComp",
    "vsIngr",
];

// @as3 partial fe.inter.PipPageOpt.setSubPages | Level 7 dependency for display and loot, tabs 3 and 6 only.
pub(super) fn subpages(c: &Runtime, page: V, args: &[V]) -> Result<V> {
    let tab = get_num(c, &page, "page2")? as i32;
    if !(1..=6).contains(&tab) {
        #[cfg(feature = "upper-draft")]
        return c.call_reference(page, "setSubPages", args);
        #[cfg(not(feature = "upper-draft"))]
        {
            let _ = args;
            return Err(crate::Flow::Unbound(format!("PipPageOpt subpage {tab}")));
        }
    }
    let vis = c.get(page.clone(), "vis")?;
    let head = c.get(page.clone(), "statHead")?;
    for node in [
        head.clone(),
        c.get(page.clone(), "info")?,
        c.get(vis.clone(), "butOk")?,
        c.get(vis.clone(), "butDef")?,
        c.get(vis.clone(), "pers")?,
    ] {
        c.set(node, "visible", false.into())?;
    }
    c.set(c.get(vis.clone(), "info")?, "y", 160.into())?;
    c.set(page.clone(), "nSave", (-1).into())?;
    let w = c.get(c.class("World"), "w")?;
    let arr = c.get(page.clone(), "arr")?;
    if tab == 3 {
        for key in ["nazv", "numb"] {
            c.set(c.get(head.clone(), key)?, "text", "".into())?;
        }
        for (id, key) in DISPLAY {
            let obj = c.object(&[("id", id.into())]);
            match key {
                "" => (),
                "globalVol" | "musicVol" | "stepVol" => {
                    c.set(
                        obj.clone(),
                        "numb",
                        (get_num(c, &c.class("Snd"), key)? * 100.).round().into(),
                    )?;
                }
                _ => {
                    let value = match id {
                        "show_hit1" => get_num(c, &w, key)? > 0.,
                        "show_hit2" => get_num(c, &w, key)? == 2.,
                        _ => get_bool(c, &w, key)?,
                    };
                    c.set(obj.clone(), "check", value.into())?;
                }
            }
            c.call(arr.clone(), "push", vec![obj])?;
        }
    } else if tab == 6 {
        for id in LOOT {
            let obj = c.object(&[("id", id.into()), ("check", c.get(w.clone(), id)?)]);
            c.call(arr.clone(), "push", vec![obj])?;
        }
    } else if tab == 4 {
        c.call(page.clone(), "setTopText", vec!["infokeys".into()])?;
        let ctr = c.get(w.clone(), "ctr")?;
        let key_obj = c.get(ctr, "keyObj")?;
        for index in c.keys(key_obj.clone())? {
            let entry = c.get(key_obj.clone(), &index)?;
            let id = c.get(entry.clone(), "id")?;
            let obj = c.object(&[
                ("id", id.clone()),
                ("nazv", c.call(c.class("Res"), "txt", vec!["k".into(), id])?),
                ("a1", c.get(entry.clone(), "a1")?),
                ("a2", c.get(entry, "a2")?),
            ]);
            c.call(arr.clone(), "push", vec![obj])?;
        }
        c.set(
            c.get(c.get(vis.clone(), "butOk")?, "text")?,
            "text",
            c.call(c.class("Res"), "pipText", vec!["accept".into()])?,
        )?;
        c.set(c.get(vis.clone(), "butDef")?, "visible", true.into())?;
        c.set(
            c.get(c.get(vis.clone(), "butDef")?, "text")?,
            "text",
            c.call(c.class("Res"), "pipText", vec!["default".into()])?,
        )?;
    } else if tab == 5 {
        if get_bool(c, &c.get(page.clone(), "pip")?, "light")? {
            return Ok(U);
        }
        let info = c.get(page.clone(), "info")?;
        c.set(info.clone(), "visible", true.into())?;
        let gui = c.get(w.clone(), "gui")?;
        c.set(info.clone(), "styleSheet", c.get(gui, "style")?)?;
        c.set(info.clone(), "htmlText", c.get(w, "log")?)?;
        let max = c.get(info.clone(), "maxScrollV")?;
        c.set(info, "scrollV", max)?;
    } else {
        // The client fills the SWF rows from RustSaves and handles both file actions.
        let key = if tab == 1 { "infoload" } else { "infosave" };
        c.call(page.clone(), "setTopText", vec![key.into()])?;
        c.set(c.get(vis.clone(), "butDef")?, "visible", true.into())?;
        let ok = c.get(vis.clone(), "butOk")?;
        let def = c.get(vis.clone(), "butDef")?;
        c.set(
            c.get(ok, "text")?,
            "text",
            c.call(
                c.class("Res"),
                "pipText",
                vec![if tab == 1 { "opt1" } else { "opt2" }.into()],
            )?,
        )?;
        c.set(
            c.get(def, "text")?,
            "text",
            c.call(
                c.class("Res"),
                "pipText",
                vec![if tab == 1 { "loadfile" } else { "savefile" }.into()],
            )?,
        )?;
    }
    Ok(U)
}

// @as3 ported fe.inter.PipPageOpt.transOk | Apply key bindings; other tabs are file commands.
pub(super) fn trans_ok(c: &Runtime, page: V, _: &[V]) -> Result<V> {
    if get_num(c, &page, "page2")? != 4. {
        return Ok(U);
    }
    let world = c.get(c.class("World"), "w")?;
    let ctr = c.get(world.clone(), "ctr")?;
    let key_ids = c.get(ctr.clone(), "keyIds")?;
    let arr = c.get(page.clone(), "arr")?;
    for index in c.keys(arr.clone())? {
        let entry = c.get(arr.clone(), &index)?;
        let id = c.text(c.get(entry.clone(), "id")?);
        let target = c.get(key_ids.clone(), &id)?;
        if matches!(target, V::Id(_)) {
            c.set(target.clone(), "a1", c.get(entry.clone(), "a1")?)?;
            c.set(target, "a2", c.get(entry, "a2")?)?;
        }
    }
    let vis = c.get(page.clone(), "vis")?;
    c.set(c.get(vis, "butOk")?, "visible", false.into())?;
    c.call(ctr.clone(), "updateKeys", vec![])?;
    c.call(world, "saveConfig", vec![])?;
    Ok(U)
}

// @as3 ported fe.inter.PipPageOpt.gotoDef | Reset key bindings and rebuild their table.
pub(super) fn goto_def(c: &Runtime, page: V, _: &[V]) -> Result<V> {
    if get_num(c, &page, "page2")? != 4. {
        return Ok(U);
    }
    let world = c.get(c.class("World"), "w")?;
    let ctr = c.get(world.clone(), "ctr")?;
    c.call(ctr.clone(), "gotoDef", vec![])?;
    c.call(ctr, "updateKeys", vec![])?;
    c.call(world, "saveConfig", vec![])?;
    c.call(page, "setStatus", vec![])?;
    Ok(U)
}
