//! One simulation and one AS3-compatible object graph per scenario.
#[cfg(test)]
mod air;
mod tick;
mod travel;
use crate::{camera::Camera, inventory::Inventory};
use remains_import::{Coord, Land, Materials, Room};
use remains_logic::{Result, Runtime, V};
use remains_sim::{HZ, World, objects::Objects};
use std::collections::HashMap;

pub struct GameSession {
    pub options: crate::campaign_options::CampaignOptions,
    pub iron_slot: Option<String>,
    pub death_recorded: bool,
    pub(crate) played_ms: f64,
    pub(crate) started_at: std::time::Instant,
    pub(crate) air_save: Option<crate::amf::Val>,
    pub world: World,
    pub room: Coord,
    pub land: Land,
    pub objects: HashMap<Coord, Objects>,
    pub camera: Camera,
    pub(crate) viewport: (u32, u32),
    pub materials: Materials,
    pub route: crate::route::Route,
    pub inventory: Inventory,
    pub floaters: crate::floaters::Floaters,
    pub(crate) interaction: remains_game::Interaction,
    pub combat: crate::combat::CombatState,
    pub logic: Logic,
    pub settings: crate::settings::Settings,
    keymap: crate::controls::KeyMap,
    locations: HashMap<Coord, RoomState>,
}

struct RoomState {
    loc: V,
    boxes: Vec<V>,
    platforms: HashMap<usize, (V, remains_sim::Shelf)>,
}
impl RoomState {
    fn new(c: &Runtime, objects: &Objects, room: &Room) -> Result<Self> {
        let loc = c.instance("Location");
        c.set(loc.clone(), "active", false.into())?;
        for flag in ["base", "train"] {
            c.set(
                loc.clone(),
                flag,
                room.grid.1.template.has_option(flag).into(),
            )?;
        }
        let mut boxes = Vec::new();
        for body in &objects.bodies {
            let obj = c.instance("Box");
            let spec = &body.spec;
            for (field, v) in [
                ("loc", loc.clone()),
                ("id", spec.id.as_str().into()),
                ("massa", spec.mass.into()),
                ("shelf", spec.shelf.into()),
                ("ddyPlav", spec.buoyancy.into()),
            ] {
                c.set(obj.clone(), field, v)?;
            }
            let contents = &room.grid.1.boxes[boxes.len()].contents;
            if !contents.is_empty() {
                let inter = c.instance("Interact");
                for (field, v) in [
                    ("owner", obj.clone()),
                    ("loc", loc.clone()),
                    ("active", true.into()),
                    ("cont", "".into()),
                    ("saveLoot", 0.into()),
                ] {
                    c.set(inter.clone(), field, v)?;
                }
                c.set(obj.clone(), "inter", inter)?;
            }
            c.call(loc.clone(), "addObj", vec![obj.clone()])?;
            boxes.push(obj);
        }
        c.set(loc.clone(), "objs", c.array(boxes.clone()))?;
        Ok(Self {
            loc,
            boxes,
            platforms: HashMap::new(),
        })
    }

    fn publish(
        &mut self,
        c: &Runtime,
        objects: &Objects,
        grid: &remains_import::Grid,
    ) -> Result<()> {
        for (body, obj) in objects.bodies.iter().zip(&self.boxes) {
            body.publish(c, obj)?;
        }
        for (i, &s) in grid.2.iter().enumerate() {
            if objects.shelf_body(i).is_some() {
                continue;
            }
            // Standalone shelves (including the F9 lift) have no CrateBody.
            let (obj, old) = self
                .platforms
                .entry(i)
                .or_insert_with(|| (c.instance("Box"), s));
            c.set(obj.clone(), "loc", self.loc.clone())?;
            for (key, n) in [
                ("X1", s.left),
                ("X2", s.right),
                ("Y1", s.top),
                ("Y2", s.top),
                ("X", (s.left + s.right) / 2.),
                ("Y", s.top),
                ("scX", s.right - s.left),
                ("scY", 0.),
                ("cdx", s.left - old.left),
                ("cdy", s.top - old.top),
            ] {
                c.set(obj.clone(), key, n.into())?;
            }
            *old = s;
        }
        Ok(())
    }

    fn platform(&self, world: &World, objects: &Objects) -> V {
        let Some(i) = world.platform_slot() else {
            return V::Null;
        };
        if let Some(b) = objects.shelf_body(i) {
            self.boxes[b].clone()
        } else {
            self.platforms[&i].0.clone()
        }
    }
}

// Handles are valid only inside this runtime. Location identity survives round trips.
pub struct Logic {
    pub(crate) random: remains_logic::GameRandom,
    pub(crate) armory: std::cell::RefCell<crate::armory::Armory>,
    pub(crate) gear: std::cell::Cell<remains_import::GearBonus>,
    pub(crate) capacity: std::cell::Cell<[f64; 5]>,
    pub(crate) gear_rules: std::collections::HashMap<String, remains_import::GearBonus>,
    pub(crate) movement: std::cell::Cell<remains_sim::Pers>,
    pub(crate) stats: remains_sim::PlayerStats,
    pub rt: Runtime,
    pub player: V,
    pub invent: V,
    pub gui: V,
    cam: V,
    epoch: f64,
    pub(crate) world: V,
    land: V,
}

// Materialize the named first-frame display tree. Every placement gets its own identity.
fn bind_clip(
    c: &Runtime,
    tree: &remains_import::player::ui_skins::UiSkins,
    parent: V,
    id: u16,
    depth: u8,
) -> Result<()> {
    if depth > 32 {
        return Err(remains_logic::Flow::Limit);
    }
    if let Some(frames) = tree.timelines.get(&id) {
        c.set(parent.clone(), "totalFrames", (frames.len() as i32).into())?;
        c.set(parent.clone(), "currentFrame", 1.into())?;
    }
    if let Some(parts) = tree.clips.get(&id) {
        for part in parts.iter().filter(|p| !p.name.is_empty()) {
            let child = c.instance(
                if tree.roots.get("visPipOptItem") == Some(&id) && part.name == "check" {
                    "CheckBox"
                } else if tree.text_fields.contains(&part.id) {
                    "TextField"
                } else {
                    "MovieClip"
                },
            );
            c.set(child.clone(), "name", part.name.as_str().into())?;
            c.set(child.clone(), "x", V::N(part.matrix.tx.to_pixels()))?;
            c.set(child.clone(), "y", V::N(part.matrix.ty.to_pixels()))?;
            c.set(parent.clone(), &part.name, child.clone())?;
            c.call(parent.clone(), "addChild", vec![child.clone()])?;
            bind_clip(c, tree, child, part.id, depth + 1)?;
        }
    }
    Ok(())
}

impl Logic {
    fn new(stats: remains_sim::PlayerStats, materials: &Materials) -> Result<Self> {
        let ui = materials.ui.clone();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        let c = Runtime::with_host(seed, move |c, obj, name, args| {
            let class = c.class_name(obj.clone());
            match (class.as_str(), name) {
                ("", "getDefinitionByName") => {
                    let symbol = c.text(args[0].clone());
                    if c.truth(c.get(c.class("SwfSymbols"), &symbol)?) {
                        Ok(c.class(&symbol))
                    } else {
                        Err(remains_logic::Flow::Error(format!(
                            "unknown symbol {symbol}"
                        )))
                    }
                }
                (
                    "visPipInv" | "visPipInvItem" | "visPipOptItem" | "visPipQuestItem" | "logText",
                    "new",
                ) => {
                    let tree = ui
                        .as_ref()
                        .ok_or_else(|| remains_logic::Flow::Unbound(class.clone()))?;
                    let id = *tree
                        .roots
                        .get(&class)
                        .ok_or_else(|| remains_logic::Flow::Unbound(class.clone()))?;
                    let clip = c.instance("MovieClip");
                    bind_clip(c, tree, clip.clone(), id, 0)?;
                    c.set(clip.clone(), "$symbol", i32::from(id).into())?;
                    Ok(clip)
                }
                // Until PipBuck.onoff is available, closing must use the session's pause path.
                ("PipBuck", "requestClose") => {
                    let ctr = c.get(c.get(c.class("World"), "w")?, "ctr")?;
                    if !c.truth(c.get(ctr, "setkeyOn")?) {
                        c.set(obj, "$close", true.into())?;
                    }
                    Ok(V::U)
                }
                ("MovieClip", "stop") => {
                    c.set(obj, "isPlaying", false.into())?;
                    Ok(V::U)
                }
                ("Mouse", "show") => c.set(obj, "visible", true.into()),
                ("Mouse", "registerCursor") => c.set(
                    c.class("Mouse"),
                    &format!("cursor:{}", c.text(args[0].clone())),
                    args[1].clone(),
                ),
                ("Bitmap", "new") => {
                    let bitmap = c.instance("Bitmap");
                    for (field, val) in ["bitmapData", "pixelSnapping", "smoothing"]
                        .into_iter()
                        .zip(args)
                    {
                        c.set(bitmap.clone(), field, val.clone())?;
                    }
                    Ok(bitmap)
                }
                (
                    "visBlack" | "visCurArrow" | "visCurTarget" | "visCurTarget1" | "visCurTarget2",
                    "new",
                ) => Ok(c.instance("MovieClip")),
                _ => Err(remains_logic::Flow::Unbound(format!("{class}.{name}"))),
            }
        });
        if let Some(tree) = &materials.ui {
            let symbols = c.class("SwfSymbols");
            for name in &tree.symbols {
                c.set(symbols.clone(), name, true.into())?;
            }
        }
        if let Some(data) = &materials.all_data {
            c.bind_resource("fe.AllData.d", c.xml(data)?);
        } else {
            c.bind_resource("fe.AllData.d", c.xml("<all/>")?);
        }
        // The current bitmap HUD supports Latin glyphs. Res.istxt needs both tables.
        let text = c.xml(materials.english_text.as_deref().unwrap_or("<all/>"))?;
        for key in ["d", "e"] {
            c.set(c.class("Res"), key, text.clone())?;
        }
        let world = c.instance("World");
        c.set(c.class("World"), "w", world.clone())?;
        let root = |key: &str, class: &str| c.set(world.clone(), key, c.instance(class));
        let stage = root("swfStage", "Stage")?;
        c.set(stage.clone(), "stageWidth", 1280.into())?;
        c.set(stage, "stageHeight", 800.into())?;
        c.set(c.class("Tile"), "tileX", 40.into())?;
        c.set(c.class("Tile"), "tileY", 40.into())?;
        // Form.setForms is already applied to the imported grids.
        if materials.all_data.is_some() {
            for class in ["LootGen", "Emitter"] {
                c.call(c.class(class), "init", vec![])?;
            }
        }
        let visual = root("visual", "Sprite")?;
        root("vscene", "MovieClip")?;
        let black = root("vblack", "MovieClip")?;
        c.set(black.clone(), "alpha", 0.into())?;
        c.set(black, "visible", false.into())?;
        let error = root("verror", "MovieClip")?;
        c.set(error, "visible", false.into())?;
        let graphics = root("grafon", "Grafon")?;
        c.set(c.class("Grafon"), "texUrl", c.array(vec![]))?;
        c.call(graphics, "Grafon", vec![visual])?;
        let cam = root("cam", "Camera")?;
        c.call(cam.clone(), "Camera", vec![world.clone()])?;
        c.set(cam.clone(), "isZoom", 0.into())?;
        let ctr = root("ctr", "Ctr")?;
        c.call(ctr, "Ctr", vec![])?;
        let pip = root("pip", "PipBuck")?;
        c.set(pip.clone(), "active", false.into())?;
        let vpip = c.set(pip.clone(), "vis", root("vpip", "MovieClip")?)?;
        if let Some(tree) = &materials.ui {
            let id = *tree
                .roots
                .get("visPipBuck")
                .ok_or_else(|| remains_logic::Flow::Unbound("visPipBuck".into()))?;
            bind_clip(&c, tree, vpip.clone(), id, 0)?;
            // PipBuck constructs its resource readouts dynamically inside pr.
            let indicators = c.array(vec![]);
            let pr = c.get(vpip.clone(), "pr")?;
            let symbol = tree.roots["visPipRItem"];
            for i in 0..15 {
                let row = c.instance("MovieClip");
                bind_clip(&c, tree, row.clone(), symbol, 0)?;
                c.set(row.clone(), "$symbol", i32::from(symbol).into())?;
                c.set(row.clone(), "x", 5.into())?;
                c.set(row.clone(), "y", (40 + i * 30).into())?;
                c.set(c.get(row.clone(), "nazv")?, "visible", false.into())?;
                c.call(
                    c.get(row.clone(), "trol")?,
                    "gotoAndStop",
                    vec![(i + 1).into()],
                )?;
                c.call(pr.clone(), "addChild", vec![row.clone()])?;
                c.set(indicators.clone(), &i.to_string(), row)?;
            }
            c.set(pip.clone(), "ritems", indicators)?;
            c.set(pip.clone(), "$language", c.xml(&tree.pip_text)?)?;
            c.set(pip.clone(), "vishelp", c.instance("MovieClip"))?;
            let pages = c.set(pip.clone(), "pages", c.array(vec![]))?;
            for (index, class, key) in [("5", "PipPageOpt", "opt"), ("8", "PipPageApp", "app")] {
                let page = c.instance(class);
                c.set(page.clone(), "maxrows", 18.into())?;
                if key == "opt" {
                    c.set(page.clone(), "file", c.instance("FileReference"))?;
                    c.set(page.clone(), "nSave", (-1).into())?;
                    c.set(page.clone(), "setkeyCell", 1.into())?;
                }
                c.call(page.clone(), class, vec![pip.clone(), key.into()])?;
                c.set(pages.clone(), index, page)?;
            }
            // Use the common constructor until PipPageInv itself is ported.
            let inv = c.instance("PipPage");
            c.set(inv.clone(), "itemClass", c.class("visPipInvItem"))?;
            c.set(inv.clone(), "maxrows", 18.into())?;
            c.call(inv.clone(), "PipPage", vec![pip.clone(), "inv".into()])?;
            c.set(pages.clone(), "2", inv)?;
            let V::Id(owner) = pip else { unreachable!() };
            let mut last = 0;
            for part in &tree.clips[&id] {
                let Some(index) = part
                    .name
                    .strip_prefix("but")
                    .and_then(|n| n.parse::<i32>().ok())
                else {
                    continue;
                };
                let button = c.get(vpip.clone(), &part.name)?;
                last = last.max(index);
                let handler = if index == 0 {
                    V::MethodRef(owner, "requestClose".into())
                } else {
                    c.set(c.get(button.clone(), "id")?, "text", index.into())?;
                    if !c.truth(c.get(pages.clone(), &index.to_string())?) {
                        continue;
                    }
                    c.get(pip.clone(), "pageClick")?
                };
                c.call(button, "addEventListener", vec!["click".into(), handler])?;
            }
            c.set(pip.clone(), "kolPages", last.into())?;
            let app = c.get(c.get(pages, "8")?, "vis")?;
            let dialog = c.instance("MovieClip");
            let id = *tree
                .roots
                .get("dialVid")
                .ok_or_else(|| remains_logic::Flow::Unbound("dialVid".into()))?;
            bind_clip(&c, tree, dialog.clone(), id, 0)?;
            c.set(dialog.clone(), "$symbol", i32::from(id).into())?;
            // PipPageApp.setSubPages attaches the original appearance dialog here.
            c.set(dialog.clone(), "x", 444.into())?;
            c.set(dialog.clone(), "y", 400.into())?;
            c.set(app.clone(), "dialog", dialog.clone())?;
            c.call(app, "addChild", vec![dialog])?;
            let key_dialog = c.instance("MovieClip");
            let key_symbol = *tree
                .roots
                .get("visSetKey")
                .ok_or_else(|| remains_logic::Flow::Unbound("visSetKey".into()))?;
            bind_clip(&c, tree, key_dialog.clone(), key_symbol, 0)?;
            c.set(key_dialog.clone(), "$symbol", i32::from(key_symbol).into())?;
            c.set(key_dialog.clone(), "visible", false.into())?;
            c.set(key_dialog.clone(), "x", 600.into())?;
            c.set(key_dialog.clone(), "y", 400.into())?;
            c.call(vpip.clone(), "addChild", vec![key_dialog.clone()])?;
            c.set(pip.clone(), "vissetkey", key_dialog)?;
            c.set(world.clone(), "showHit", 2.into())?;
            c.set(world.clone(), "zoom100", true.into())?;
            for key in [
                "dialOn",
                "matFilter",
                "helpMess",
                "hintTele",
                "showFavs",
                "quakeCam",
                "errorShowOpt",
            ] {
                c.set(world.clone(), key, true.into())?;
            }
        }
        root("game", "Game")?;
        let gui = root("gui", "GUI")?;
        let vis = root("vgui", "MovieClip")?;
        if let Some(tree) = &materials.ui {
            let id = *tree
                .roots
                .get("visualGUI")
                .ok_or_else(|| remains_logic::Flow::Unbound("visualGUI".into()))?;
            bind_clip(&c, tree, vis.clone(), id, 0)?;
            c.call(gui.clone(), "GUI", vec![vis])?;
        } else {
            // Headless inventory tests have no SWF display list.
            for key in ["info", "holder", "weapon", "ammo"] {
                c.set(gui.clone(), key, c.instance("TextField"))?;
            }
            c.set(vis.clone(), "textWeapon", c.instance("MovieClip"))?;
            c.set(gui.clone(), "vis", vis)?;
        }
        let sats = root("sats", "Sats")?;
        c.call(sats.clone(), "Sats", vec![root("vsats", "MovieClip")?])?;
        let pers = root("pers", "Pers")?;
        c.call(pers.clone(), "Pers", vec![])?;
        c.set(pers.clone(), "manaHP", c.get(pers.clone(), "inMaxMana")?)?;
        let player = root("gg", "UnitPlayer")?;
        let hp = stats.hp;
        for (k, v) in crate::inventory::CAPACITY_KEYS
            .into_iter()
            .zip(crate::inventory::BASE_CAPACITY)
        {
            c.set(pers.clone(), k, v.into())?;
        }
        World::seed_movement(&c, &player, &pers, stats)?;
        let invent = root("invent", "Invent")?;
        let stand = root("stand", "Stand")?;
        c.set(stand.clone(), "active", false.into())?;
        c.set(stand, "invent", invent.clone())?;
        let land = root("land", "Land")?;
        c.set(land.clone(), "gameStage", 1.into())?;
        c.set(sats.clone(), "gg", player.clone())?;
        c.set(player.clone(), "sats", sats)?;
        // Standalone test rooms have no campaign save slots.
        for (field, value) in [
            ("testMode", true.into()),
            ("allStat", 1.into()),
            ("onPause", false.into()),
            ("comLoad", (-1).into()),
            ("ng_wait", 0.into()),
            ("t_save", 0.into()),
        ] {
            c.set(world.clone(), field, value)?;
        }
        for object in [&land, &gui, &pers, &invent] {
            c.set(object.clone(), "gg", player.clone())?;
        }
        for (field, v) in [
            ("player", true.into()),
            ("id", "littlepip".into()),
            ("invent", invent.clone()),
            ("pers", pers),
            ("hp", hp.into()),
            ("maxhp", hp.into()),
            ("healhp", 0.into()),
            ("rad", 0.into()),
            ("childObjs", c.array(vec![])),
            ("currentWeapon", V::Null),
        ] {
            c.set(player.clone(), field, v)?;
        }
        let movement = remains_sim::Pers::default();
        movement.speeds(stats).publish(&c, &player)?;
        for key in ["items", "weapons"] {
            c.set(invent.clone(), key, c.array(vec![]))?;
        }
        c.set(invent.clone(), "massW", 0.into())?;
        c.set(invent.clone(), "massM", 0.into())?;
        c.set(invent.clone(), "mass", c.array(vec![0.into(); 4]))?;
        Ok(Self {
            armory: Default::default(),
            gear: Default::default(),
            capacity: std::cell::Cell::new(crate::inventory::BASE_CAPACITY),
            gear_rules: materials.gear.clone(),
            movement: std::cell::Cell::new(movement),
            random: c.random_stream(),
            stats,
            cam,
            epoch: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as f64,
            rt: c,
            player,
            invent,
            gui,
            world,
            land,
        })
    }

    fn enter(
        &self,
        locations: &mut HashMap<Coord, RoomState>,
        room: Coord,
        source: &Room,
        objects: &Objects,
    ) -> Result<()> {
        let c = &self.rt;
        if let std::collections::hash_map::Entry::Vacant(slot) = locations.entry(room) {
            slot.insert(RoomState::new(c, objects, source)?);
        }
        let loc = locations[&room].loc.clone();
        let old = c.get(self.player.clone(), "loc")?;
        if !matches!(old, V::Null | V::U) && old != loc {
            c.set(old.clone(), "active", false.into())?;
            c.set(old.clone(), "gg", V::Null)?;
            c.set(old, "units", c.array(vec![]))?;
        }
        c.set(loc.clone(), "active", true.into())?;
        let (bank, offset, stage) = if let Some(bank) = remains_import::campaign_bank(room.0) {
            bank
        } else if room.0 >= remains_import::PLANT_X {
            ("random_plant", remains_import::PLANT_X, 3)
        } else if room.0 >= remains_import::BAR_X {
            ("rbl", remains_import::BAR_X, 1)
        } else if room.0 >= remains_import::CAMP_X - 1 {
            ("rbl", remains_import::CAMP_X, 1)
        } else if room.0 >= remains_import::SURFACE_X {
            ("surf", remains_import::SURFACE_X, 2)
        } else {
            ("begin", 0, 1)
        };
        let x = room.0 - offset;
        c.set(self.land.clone(), "gameStage", stage.into())?;
        c.set(self.land.clone(), "id", bank.into())?;
        c.set(loc.clone(), "units", c.array(vec![self.player.clone()]))?;
        for (key, value) in [
            ("id", source.name.as_str().into()),
            ("land", self.land.clone()),
            ("gg", self.player.clone()),
            ("limX", (remains_import::Textures::WIDTH as f64).into()),
            ("limY", (remains_import::Textures::HEIGHT as f64).into()),
            ("sky", source.grid.1.template.has_option("sky").into()),
            ("landX", x.into()),
            ("landY", room.1.into()),
        ] {
            c.set(loc.clone(), key, value)?;
        }
        c.set(self.land.clone(), "locX", x.into())?;
        c.set(self.land.clone(), "locY", room.1.into())?;
        for obj in [&self.world, &self.land, &self.player] {
            c.set(obj.clone(), "loc", loc.clone())?;
        }
        c.call(self.cam.clone(), "setLoc", vec![loc])?;
        Ok(())
    }

    fn update_camera(&self, camera: &mut Camera, snap: bool) -> Result<()> {
        let c = &self.rt;
        c.call(self.cam.clone(), "calc", vec![self.player.clone()])?;
        let visual = c.get(self.world.clone(), "visual")?;
        camera.publish(
            c.num(c.get(visual.clone(), "x")?),
            c.num(c.get(visual, "y")?),
            c.num(c.get(self.cam.clone(), "scaleV")?),
            snap,
        );
        Ok(())
    }

    // Only the script speed cap and battle timer are still authored by World.step.
    fn movement_for_tick(&self) -> Result<remains_sim::Pers> {
        let c = &self.rt;
        let mut movement = self.movement.get();
        let pers = c.get(self.player.clone(), "pers")?;
        let cap = c.num(c.get(pers, "maxSpeed")?);
        if !cap.is_finite() || cap < 0. {
            return Err(remains_logic::Flow::Error(format!(
                "Invalid speed cap: {cap}"
            )));
        }
        movement.speed_ceiling = cap;
        movement.in_battle = c.num(c.get(self.world.clone(), "t_battle")?) > 0.
            || c.truth(c.get(self.world.clone(), "testBattle")?);
        movement.speeds(self.stats).publish(c, &self.player)?;
        Ok(movement)
    }

    fn sync_motion(&self, world: &World, room: &RoomState, objects: &Objects) -> Result<()> {
        self.rt
            .elapsed_ms
            .set(world.ticks as f64 * 1000. / HZ as f64);
        self.rt
            .unix_ms
            .set(self.epoch + self.rt.elapsed_ms.get().floor());
        world.publish_player(&self.rt, &self.player, room.platform(world, objects))
    }
}

fn configure_environment(
    world: &mut World,
    land: &remains_import::Room,
    states: Option<&[crate::route::State]>,
) -> bool {
    let art = &land.grid.1;
    let (blocked, sky, limit) = match &art.template.xml {
        remains_import::Value::Xml(node) => (
            node.options.contains_key("levitoff"),
            node.options.contains_key("sky"),
            node.options
                .get("maxdy")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v > 0.)
                .unwrap_or(20.),
        ),
        _ => (false, false, 20.),
    };
    let gravity = gravity_at(land, states, world.sample(1.), world.height());
    world.set_environment(gravity, limit, sky);
    world.set_electric_field(art.devices.iter().enumerate().any(|(i, d)| {
        d.id == "elpanel"
            && states
                .and_then(|rows| rows.get(i))
                .is_some_and(|s| !s.open && !s.disabled && !s.broken)
    }));
    blocked
}

pub(crate) fn gravity_at(
    land: &remains_import::Room,
    states: Option<&[crate::route::State]>,
    pos: remains_sim::Point,
    height: f64,
) -> f64 {
    let art = &land.grid.1;
    let x = (pos.x / remains_import::CELL).floor();
    let y = ((pos.y - height * 0.25) / remains_import::CELL).floor();
    art.devices
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, d)| {
            let gravity = d.gravity?;
            (x >= d.x as f64
                && x < (d.x + d.w) as f64
                && y >= (d.y + 1) as f64 - d.h as f64
                && y <= d.y as f64
                && !states
                    .and_then(|s| s.get(i))
                    .map_or(d.disabled, |s| s.disabled || s.broken))
            .then_some(gravity)
        })
        .unwrap_or(1.)
}

impl GameSession {
    pub fn new(world: World, room: Coord, mut land: Land, materials: Materials) -> Result<Self> {
        let objects: HashMap<_, _> = land
            .iter_mut()
            .map(|(&key, r)| (key, Objects::spawn(&mut r.grid)))
            .collect();
        let logic = Logic::new(world.stats(), &materials)?;
        let mut settings = crate::settings::Settings::default();
        let keymap = settings.capture_keys(&logic)?;
        settings.publish(&logic)?;

        let locations = HashMap::new();

        let mut combat = crate::combat::CombatState::new(world.stats().hp);
        let route =
            crate::route::Route::load(&mut land, &mut combat.original_rooms, || logic.rt.random());
        let mut session = Self {
            options: Default::default(),
            iron_slot: None,
            played_ms: 0.,
            started_at: std::time::Instant::now(),
            death_recorded: false,
            air_save: None,
            settings,
            keymap,
            combat,
            route,
            floaters: crate::floaters::Floaters::default(),
            viewport: (1280, 800),
            world,
            room,
            land,
            materials,
            objects,
            logic,
            locations,
            camera: Camera::default(),
            inventory: Inventory::default(),
            interaction: Default::default(),
        };
        session.enter_room()?;
        session.zoom(0)?;
        Ok(session)
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        if width > 0 && height > 0 && self.viewport != (width, height) {
            self.viewport = (width, height);
            self.zoom(-1000)?;
        }
        Ok(())
    }

    pub fn toggle_zoom_option(&mut self) -> Result<()> {
        let c = &self.logic.rt;
        let selected = c.num(c.get(self.logic.cam.clone(), "isZoom")?) != 0.;
        self.apply_toggle("zoom100", selected)?;
        self.refresh_zoom()?;
        Ok(())
    }
    pub fn apply_toggle(&mut self, id: &str, value: bool) -> Result<()> {
        if !self.settings.toggle(id, value) {
            return Ok(());
        }
        self.settings.publish(&self.logic)?;
        if crate::settings::Settings::loot_index(id).is_some() {
            self.logic
                .rt
                .set(self.logic.world.clone(), "checkLoot", true.into())?;
        }
        let pip = self.logic.rt.get(self.logic.world.clone(), "pip")?;
        self.logic.rt.set(pip, "isSaveConf", true.into())?;
        if id == "zoom100" {
            self.refresh_zoom()?;
        }
        Ok(())
    }
    pub fn apply_volume(&mut self, id: &str, percent: f64) -> Result<()> {
        if self.settings.set_volume(id, percent) {
            self.settings.publish(&self.logic)?;
            let pip = self.logic.rt.get(self.logic.world.clone(), "pip")?;
            self.logic.rt.set(pip, "isSaveConf", true.into())?;
        }
        Ok(())
    }
    pub fn keymap(&self) -> &crate::controls::KeyMap {
        &self.keymap
    }
    pub fn sync_keymap(&mut self) -> Result<()> {
        self.keymap = self.settings.capture_keys(&self.logic)?;
        Ok(())
    }
    /// Deliver a pressed physical key to the Ctr key capture dialog.
    pub fn capture_key(&mut self, key: winit::keyboard::KeyCode) -> Result<bool> {
        let c = &self.logic.rt;
        let ctr = c.get(self.logic.world.clone(), "ctr")?;
        if !c.truth(c.get(ctr.clone(), "setkeyOn")?) {
            return Ok(false);
        }
        let Some(code) = crate::controls::as3_key(key) else {
            return Ok(true);
        };
        let event = c.object(&[("keyCode", f64::from(code).into())]);
        c.call(ctr, "onKeyboardDownEvent", vec![event])?;
        Ok(true)
    }
    /// Bind a mouse button while the key capture dialog is waiting.
    pub fn capture_mouse(&mut self, button: winit::event::MouseButton) -> Result<bool> {
        let c = &self.logic.rt;
        let ctr = c.get(self.logic.world.clone(), "ctr")?;
        if !c.truth(c.get(ctr.clone(), "setkeyOn")?) {
            return Ok(false);
        }
        let token = match button {
            winit::event::MouseButton::Left => "lmb",
            winit::event::MouseButton::Right => "rmb",
            winit::event::MouseButton::Middle => "mmb",
            _ => return Ok(true),
        };
        c.call(ctr, "requestOk", vec![token.into()])?;
        Ok(true)
    }
    /// Install settings loaded from a save file and refresh the camera.
    pub fn apply_settings(&mut self, settings: crate::settings::Settings) -> Result<()> {
        self.settings = settings;
        self.settings.publish(&self.logic)?;
        self.settings.apply_keys(&self.logic)?;
        self.sync_keymap()?;
        self.refresh_zoom()?;
        Ok(())
    }

    pub(crate) fn refresh_zoom(&mut self) -> Result<()> {
        self.logic.update_camera(&mut self.camera, true)?;
        self.frame_range();
        Ok(())
    }

    fn frame_range(&mut self) {
        if self.room == remains_import::SHOOTING_RANGE {
            let (w, h) = (self.viewport.0 as f64, self.viewport.1 as f64);
            let scale = (w / 1920.).min(h / 1000.);
            self.camera.pixels = scale;
            self.camera.publish(
                (w - 1920. * scale) / (2. * scale),
                (h - 1000. * scale) / (2. * scale),
                1.,
                true,
            );
        }
    }

    pub fn cycle_zoom(&mut self) -> Result<()> {
        self.zoom(1000)
    }

    fn zoom(&mut self, request: i32) -> Result<()> {
        let (w, h) = (self.viewport.0 as f64, self.viewport.1 as f64);
        // Keep the logical stage independent of window DPI. Camera.setZoom
        // controls the world layer; only the final pixel conversion lives here.
        let pixels = (w / 1280.).min(h / 800.).max(w / 1920.).max(h / 1000.);
        let c = &self.logic.rt;
        let cam = &self.logic.cam;
        let stage = c.get(self.logic.world.clone(), "swfStage")?;
        c.set(stage.clone(), "stageWidth", (w / pixels).into())?;
        c.set(stage, "stageHeight", (h / pixels).into())?;
        if self.materials.ui.is_some() {
            remains_logic::resize_hud(
                c,
                self.logic.gui.clone(),
                (w / pixels) as i32,
                (h / pixels) as i32,
            )?;
        }
        if request == -1000
            || c.num(c.get(cam.clone(), "screenX")?) != (w / pixels).trunc()
            || c.num(c.get(cam.clone(), "screenY")?) != (h / pixels).trunc()
        {
            c.call(
                cam.clone(),
                "setLoc",
                vec![self.locations[&self.room].loc.clone()],
            )?;
        }
        if request == 1000 {
            c.set(
                c.get(self.logic.world.clone(), "ctr")?,
                "keyZoom",
                true.into(),
            )?;
        } else if request >= 0 {
            c.call(cam.clone(), "setZoom", vec![request.into()])?;
        }
        self.camera.pixels = pixels;
        self.refresh_zoom()
    }

    fn enter_room(&mut self) -> Result<()> {
        self.route.seen.insert(self.room);
        self.show_item(0)?;
        if self.combat.campaign {
            self.start_encounters()?;
        }
        let objects = &self.objects[&self.room];
        let room = &self.land[&self.room];
        self.logic
            .enter(&mut self.locations, self.room, room, objects)?;
        self.logic.apply_load()?;
        self.restore_empty()?;
        let state = self.locations.get_mut(&self.room).unwrap();
        state.publish(&self.logic.rt, objects, &room.grid)?;
        self.logic.sync_motion(&self.world, state, objects)
    }

    pub fn enable_flight(&self) -> Result<()> {
        let c = &self.logic.rt;
        let pers = c.get(self.logic.player.clone(), "pers")?;
        c.set(pers, "ableFly", 1.into())?;
        let mut movement = self.logic.movement.get();
        movement.able_fly = true;
        self.logic.movement.set(movement);
        c.set(
            self.locations[&self.room].loc.clone(),
            "levitOn",
            true.into(),
        )?;
        Ok(())
    }

    pub(crate) fn interaction(&self, index: usize) -> Result<V> {
        let obj = self.locations[&self.room].boxes[index].clone();
        self.logic.rt.get(obj, "inter")
    }

    pub fn set_hard_inventory(&self, on: bool) -> Result<()> {
        self.logic
            .rt
            .set(self.logic.world.clone(), "hardInv", on.into())?;
        self.logic.apply_load()
    }

    pub fn reset(&mut self, room: Coord, start: remains_sim::Point) -> Result<()> {
        self.air_save = None;
        let feel = self.world.feel();
        self.world = World::with_stats(start, self.world.stats());
        self.world.set_feel(feel);
        self.room = room;
        let mode = self
            .logic
            .rt
            .num(self.logic.rt.get(self.logic.cam.clone(), "isZoom")?) as i32;
        let hard = self
            .logic
            .rt
            .truth(self.logic.rt.get(self.logic.world.clone(), "hardInv")?);
        self.logic = Logic::new(self.world.stats(), &self.materials)?;
        self.locations.clear();

        self.cancel_hold();
        let generation = self.route.generation + 1;
        self.inventory = Inventory::default();
        for (coord, grid) in self.combat.original_rooms.drain() {
            self.land.get_mut(&coord).unwrap().grid.0 = grid.0;
        }
        self.combat = crate::combat::CombatState::new(self.world.stats().hp);
        self.route =
            crate::route::Route::load(&mut self.land, &mut self.combat.original_rooms, || {
                self.logic.rt.random()
            });
        self.route.generation = generation;
        for (&coord, r) in &mut self.land {
            self.objects.get_mut(&coord).unwrap().reset(&mut r.grid);
        }
        self.enter_room()?;
        self.zoom(mode)?;
        self.set_hard_inventory(hard)
    }
}
