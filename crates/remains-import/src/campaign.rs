//! Campaign definitions are independent of an active session and the loaded room banks.
use super::{Result, abc, attributes};
use quick_xml::{Reader, events::Event};
use remains_data::classes::{Game, Node, QuestSave, Value};
use std::collections::HashMap;

#[derive(Default)]
pub struct Npc {
    pub visual: String,
    pub weapon: String,
    pub dialogue: String,
    pub actions: Vec<remains_data::RoomAction>,
    pub atlas: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub portrait: String,
    pub text: String,
}

#[derive(Default)]
pub struct CampaignData {
    pub plant_seed: u32,
    pub expedition: u32,
    pub(crate) plant_xml: String,
    pub replies: HashMap<String, Vec<remains_data::RoomAction>>,
    pub plant_task: Vec<remains_data::RoomAction>,
    pub bar_stock: Vec<(String, u32, u32)>,
    pub npcs: HashMap<String, Npc>,
    pub dialogues: HashMap<String, Vec<Line>>,
    pub lands: Vec<Node>,
    pub pickups: HashMap<String, Vec<remains_data::RoomAction>>,
    pub scripts: HashMap<String, Vec<remains_data::RoomAction>>,
    pub quests: HashMap<String, Node>,
}

impl CampaignData {
    pub fn from_swf(bytes: &[u8]) -> Result<Self> {
        let mut reader = Reader::from_str(abc::game_data(bytes)?);
        let mut data = Self::default();
        let mut depth = 0usize;
        let mut current: Option<Node> = None;
        let mut script = None;
        let mut npc = None;
        let mut bar = false;
        let mut reply = None;
        let mut task = false;
        let mut talking = false;
        let mut pickup = None;
        loop {
            let event = reader.read_event()?;
            if let Event::Start(ref e) | Event::Empty(ref e) = event {
                match (depth, e.name().as_ref()) {
                    (1, b"vendor") => {
                        bar = attributes(e)?
                            .get("id")
                            .is_some_and(|id| id == "vendor_bar")
                    }
                    (2, b"buy") if bar => {
                        let a = attributes(e)?;
                        if let Some(id) = a.get("id") {
                            let num =
                                |key: &str| a.get(key).and_then(|v| v.parse().ok()).unwrap_or(0);
                            data.bar_stock.push((id.clone(), num("n"), num("barter")));
                        }
                    }
                    (1, b"npc") => {
                        let a = attributes(e)?;
                        let id = a.get("id").map(String::as_str).unwrap_or_default();
                        if matches!(
                            id,
                            "calam" | "calam2" | "vendor_bar" | "mainframe" | "vendor_medic"
                        ) {
                            npc = Some(id.to_owned());
                            data.npcs.insert(
                                id.to_owned(),
                                Npc {
                                    visual: format!("visual{}", a["vis"]),
                                    weapon: a.get("weap").cloned().unwrap_or_default(),
                                    ..Default::default()
                                },
                            );
                        }
                    }
                    (2, b"dial") if npc.is_some() => {
                        let id = attributes(e)?.remove("id").unwrap_or_default();
                        talking = matches!(
                            id.as_str(),
                            "dialCalam2"
                                | "dialCalam3"
                                | "vendor_bar_hi"
                                | "storyDial2"
                                | "vendor_medic_hi"
                        );
                        if matches!(id.as_str(), "vendor_bar_stable" | "velvetDial3") {
                            reply = Some(id.clone());
                        }
                        task = id == "vendor_bar_task";
                        if talking {
                            data.npcs.get_mut(npc.as_ref().unwrap()).unwrap().dialogue = id;
                        }
                    }
                    (4, b"s") if reply.is_some() => {
                        if let Some(action) = crate::objects::action(e)? {
                            data.replies
                                .entry(reply.clone().unwrap())
                                .or_default()
                                .push(action);
                        }
                    }
                    (4, b"s") if task => {
                        if let Some(action) = crate::objects::action(e)? {
                            data.plant_task.push(action);
                        }
                    }
                    (4, b"s") if talking => {
                        if let Some(action) = crate::objects::action(e)? {
                            data.npcs
                                .get_mut(npc.as_ref().unwrap())
                                .unwrap()
                                .actions
                                .push(action);
                        }
                    }
                    (1, b"scr") => script = attributes(e)?.remove("id"),
                    (2, b"s") if script.is_some() => {
                        if let Some(action) = crate::objects::action(e)? {
                            data.scripts
                                .entry(script.clone().unwrap())
                                .or_default()
                                .push(action);
                        }
                    }
                    (1, b"land" | b"quest") => {
                        current = Some(Node {
                            attrs: attributes(e)?,
                            ..Default::default()
                        })
                    }
                    (3, b"s" | b"s1") if pickup.is_some() => {
                        if let Some(action) = crate::objects::action(e)? {
                            data.pickups
                                .entry(pickup.clone().unwrap())
                                .or_default()
                                .push(action);
                        }
                    }
                    (2, tag) if current.is_some() => {
                        let node = current.as_mut().unwrap();
                        match tag {
                            b"scr"
                                if node.attrs.get("id").is_some_and(|id| {
                                    matches!(id.as_str(), "begin" | "random_sewer" | "raiders")
                                }) =>
                            {
                                let mut a = attributes(e)?;
                                if a.get("eve").is_some_and(|s| s == "take") {
                                    pickup = a.remove("item").map(|item| {
                                        match node.attrs["id"].as_str() {
                                            "begin" => item,
                                            bank => format!("{bank}/{item}"),
                                        }
                                    });
                                }
                            }
                            b"options" => node.options = attributes(e)?,
                            b"prob" => node
                                .trials
                                .push(attributes(e)?.remove("id").unwrap_or_default()),
                            b"q" => node.quests.push(Node {
                                attrs: attributes(e)?,
                                ..Default::default()
                            }),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            let end = match &event {
                Event::Start(_) => {
                    depth += 1;
                    continue;
                }
                Event::End(e) => {
                    depth = depth.checked_sub(1).ok_or("Unexpected closing tag")?;
                    e.name()
                }
                Event::Empty(e) => e.name(),
                Event::Eof if depth == 0 => break,
                Event::Eof => return Err("Incomplete GameData".into()),
                _ => continue,
            };
            if depth == 1 {
                npc = None;
                script = None;
            }
            if depth == 2 {
                reply = None;
                task = false;
                talking = false;
                pickup = None;
            }
            if depth == 1
                && let Some(node) = current.take()
            {
                match end.as_ref() {
                    b"land" => data.lands.push(node),
                    b"quest" => {
                        data.quests.insert(
                            node.attrs.get("id").ok_or("Missing quest id")?.clone(),
                            node,
                        );
                    }
                    _ => return Err("Invalid GameData element".into()),
                }
            }
        }
        Ok(data)
    }

    pub fn load_lines(&mut self, xml: &str) -> Result<()> {
        self.load_localized_lines(xml, "Литлпип")
    }
    pub(crate) fn load_localized_lines(&mut self, xml: &str, hero: &str) -> Result<()> {
        let mut reader = Reader::from_str(xml);
        let mut id = None;
        let mut lines = Vec::new();
        loop {
            match reader.read_event()? {
                Event::Start(e) if e.name().as_ref() == b"txt" => {
                    id = attributes(&e)?.remove("id");
                    lines.clear();
                }
                Event::Start(e) if id.is_some() && e.name().as_ref() == b"r" => {
                    let portrait = attributes(&e)?.remove("p").unwrap_or_default();
                    let raw = reader.read_text(e.name())?;
                    let text = quick_xml::escape::unescape(&raw)?;
                    let text = text
                        .split('|')
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .replace("@lp", hero)
                        .replace("[br]", "\n");
                    lines.push(Line { portrait, text });
                }
                Event::End(e) if e.name().as_ref() == b"txt" => {
                    if let Some(key) = id.take()
                        && !lines.is_empty()
                    {
                        self.dialogues.insert(key, std::mem::take(&mut lines));
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(())
    }

    pub fn new_game(&self, banks: &HashMap<String, Value>) -> Game {
        Game::new(self.lands.iter().cloned(), banks)
    }

    pub fn add_quest(&self, game: &mut Game, id: &str, save: Option<&QuestSave>) -> Option<usize> {
        Some(
            game.quests
                .add(&mut game.triggers, self.quests.get(id)?, save, None),
        )
    }
}
