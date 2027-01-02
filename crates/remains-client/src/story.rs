//! Ordered script execution. A visible line suspends the world until acknowledged.
use crate::session::GameSession;
use remains_import::{BAR_X, CAMP_X, Game, Line, RoomAction, SURFACE_X, Value};
use remains_logic::Result;
use remains_sim::Point;
use std::collections::{HashSet, VecDeque};

#[derive(Clone, Copy)]
enum Choice {
    Reply(usize, &'static str),
    Trade,
    Travel(&'static str),
    Boss,
    Cancel,
}
enum Step {
    Line(Line),
    Action(Option<usize>, RoomAction),
}
#[derive(Default)]
pub struct Story {
    pub game: Game,
    pub line: Option<Line>,
    pending: VecDeque<Step>,
    choices: Vec<Choice>,
    pub read: HashSet<String>,
    pub(crate) stages: HashSet<(String, usize)>,
    pub travel: Option<(remains_import::Coord, Point)>,
    pub ally: bool,
    pub plant_difficulty: u32,
    cooldown: u16,
}
impl GameSession {
    fn enqueue_dialogue(&mut self, key: &str, n: Option<usize>) {
        let Some(lines) = self.materials.campaign.dialogues.get(key) else {
            return;
        };
        let story = &mut self.route.story;
        if key == "storyDial1" && story.read.contains(key) {
            return;
        }
        story.read.insert(key.to_owned());
        story.game.add_note(key);
        self.route.revision = self.route.revision.wrapping_add(1);
        for (i, line) in lines.iter().enumerate() {
            if n.is_some_and(|v| v != i) {
                continue;
            }
            // Keep long translated lines within the original text field.
            let mut page = String::new();
            let hero = if self.options.name.is_empty() {
                self.materials
                    .ui
                    .as_ref()
                    .and_then(|ui| ui.labels.get("unit.littlepip"))
                    .map_or("Littlepip", String::as_str)
            } else {
                &self.options.name
            };
            for word in line.text.replace("@lp", hero).split_whitespace() {
                if page.chars().count() + word.chars().count() > 155 && !page.is_empty() {
                    story.pending.push_back(Step::Line(Line {
                        portrait: line.portrait.clone(),
                        text: std::mem::take(&mut page),
                    }));
                }
                if !page.is_empty() {
                    page.push(' ')
                }
                page.push_str(word);
            }
            if !page.is_empty() {
                story.pending.push_back(Step::Line(Line {
                    portrait: line.portrait.clone(),
                    text: page,
                }));
            }
        }
    }

    pub(crate) fn script(
        &mut self,
        source: Option<usize>,
        actions: &[RoomAction],
        event: &str,
    ) -> Result<()> {
        for a in actions.iter().filter(|a| a.event == event) {
            match a.action.as_str() {
                "dialog"
                    if actions
                        .iter()
                        .any(|b| b.event == event && b.action == "dial" && b.value == a.value) =>
                {
                    // A leading timed line and its conversation share the first line.
                    let count = self
                        .materials
                        .campaign
                        .dialogues
                        .get(&a.value)
                        .map_or(0, Vec::len);
                    for i in 1..count {
                        self.enqueue_dialogue(&a.value, Some(i));
                    }
                }
                "dialog" => self.enqueue_dialogue(&a.value, None),
                "dial" => self.enqueue_dialogue(&a.value, a.number),
                _ => self
                    .route
                    .story
                    .pending
                    .push_back(Step::Action(source, a.clone())),
            }
        }
        if self.route.story.line.is_none() {
            self.advance_story()?;
        }
        Ok(())
    }

    pub fn advance_story(&mut self) -> Result<()> {
        if self.choosing() {
            return Ok(());
        }
        self.route.story.line = None;
        while let Some(step) = self.route.story.pending.pop_front() {
            let (source, a) = match step {
                Step::Line(line) => {
                    self.route.story.line = Some(line);
                    break;
                }
                Step::Action(source, a) => (source, a),
            };
            let id = a.value.as_str();
            match a.action.as_str() {
                "quest" => self.start_quest(id)?,
                "stage" if a.number.is_none() => self.complete_quest(id)?,
                "stage" => self.stage(id, a.number.unwrap())?,
                "showstage" => {
                    let log = &mut self.route.story.game.quests;
                    if let Some(i) = log
                        .entries
                        .iter()
                        .position(|q| !q.sub && q.id.as_deref() == Some(id))
                    {
                        self.route.revision = self.route.revision.wrapping_add(1);
                        log.show_child(i, a.number.map(|n| n.to_string()).as_deref());
                    }
                }
                "xp" => self.reward(id.parse().unwrap_or_default())?,
                "gotoland"
                    if id == "random_sewer" && crate::save::land_id(self.room) == "raiders" =>
                {
                    if let Some(l) = self.route.story.game.lands.get_mut(id) {
                        l.access = true;
                    }
                    self.depart(id)?;
                }
                "alarm" => self.sound_alarm(),
                "trigger" => {
                    self.route
                        .story
                        .game
                        .set_trigger(id, Value::Number(a.number.unwrap_or(1) as f64));
                    self.spawn_pending(true)?;
                }
                "passed" | "openland" => {
                    let land = if a.action == "passed" {
                        crate::save::land_id(self.room)
                    } else {
                        id
                    };
                    if let Some(l) = self.route.story.game.lands.get_mut(land) {
                        l.access = true;
                        if a.action == "passed" {
                            l.passed = true;
                        }
                    }
                    if id == "random_plant" {
                        self.route.notice(
                            self.help_text(self.label("client.plantOpen", "client.plantOpen")),
                        );
                    }
                    if id == "rbl" {
                        self.route.notice(
                            self.help_text(self.label("client.campOpen", "client.campOpen")),
                        );
                    }
                }
                "fly" | "show" | "ai" if !a.target.is_empty() => {
                    if let Some(j) = self.land[&self.room]
                        .grid
                        .1
                        .devices
                        .iter()
                        .position(|d| d.uid == a.target)
                    {
                        let state = &mut self.route.states.get_mut(&self.room).unwrap()[j];
                        match a.action.as_str() {
                            "fly" => {
                                if let Some((x, y)) = id.split_once(':')
                                    && let (Ok(x), Ok(y)) = (x.parse::<f64>(), y.parse::<f64>())
                                {
                                    state.pos = Some(Point {
                                        x: x * 40. + 20.,
                                        y: (y + 1.) * 40.,
                                    });
                                }
                            }
                            "show" => state.disabled = false,
                            "ai" if id == "agro" => self.route.story.ally = true,
                            _ => {}
                        }
                    }
                }
                "unlock" if a.target == "doorRBL1" && self.room.0 == BAR_X => {
                    for room in [(CAMP_X, 0), (BAR_X, 0)] {
                        if let Some(r) = self.land.get(&room) {
                            for (i, d) in r.grid.1.devices.iter().enumerate() {
                                if d.id == "indoor2" && d.y == 15 {
                                    self.route.states.get_mut(&room).unwrap()[i].security.locked =
                                        0;
                                }
                            }
                        }
                    }
                }
                _ => self.apply_actions(source, std::slice::from_ref(&a), &a.event)?,
            }
        }
        Ok(())
    }

    fn start_quest(&mut self, id: &str) -> Result<()> {
        let story = &mut self.route.story;
        if story
            .game
            .quests
            .entries
            .iter()
            .any(|q| !q.sub && q.id.as_deref() == Some(id))
        {
            return Ok(());
        }
        if self
            .materials
            .campaign
            .add_quest(&mut story.game, id, None)
            .is_some()
        {
            let name = self.quest_name(id);
            self.route.notice(format!(
                "{}   [J]",
                self.label("info.addTask", "@1").replace("@1", &name)
            ));
            let stages: Vec<_> = self
                .route
                .story
                .stages
                .iter()
                .filter(|(k, _)| k == id)
                .map(|(_, n)| *n)
                .collect();
            for n in stages {
                self.stage(id, n)?;
            }
        }
        Ok(())
    }
    fn complete_quest(&mut self, id: &str) -> Result<()> {
        let log = &mut self.route.story.game.quests;
        if let Some(q) = log
            .entries
            .iter_mut()
            .find(|q| !q.sub && q.id.as_deref() == Some(id))
            && q.gived == 0
        {
            q.state = 2;
            q.gived = 1;
            let xp = q.xp;
            self.reward(xp as f64)?;
            self.route.notice(format!(
                "{}   +{xp} XP",
                self.label("info.doneTask", "@1")
                    .replace("@1", &self.quest_name(id))
            ));
        }
        Ok(())
    }
    pub(crate) fn stage(&mut self, id: &str, n: usize) -> Result<()> {
        let story = &mut self.route.story;
        story.stages.insert((id.to_owned(), n));
        let log = &mut story.game.quests;
        let Some(index) = log
            .entries
            .iter()
            .position(|q| !q.sub && q.id.as_deref() == Some(id))
        else {
            return Ok(());
        };
        let Value::Object(ids) = &log.entries[index].subsId else {
            return Ok(());
        };
        let Some(&Value::Handle(i)) = ids.get(&n.to_string()) else {
            return Ok(());
        };
        if log.entries[i as usize].state == 2 {
            return Ok(());
        }
        log.entries[i as usize].state = 2;
        log.reveal_results(index);
        let done = log.save(index).subs.values().all(|q| q.state == 2);
        if done {
            return self.complete_quest(id);
        }
        let name = self.quest_name(id);
        self.route.notice(format!(
            "{}   [J]",
            self.label("info.addTask2", "@1").replace("@1", &name)
        ));
        Ok(())
    }
    pub(crate) fn quest_name(&self, id: &str) -> String {
        self.materials
            .ui
            .as_ref()
            .and_then(|ui| ui.labels.get(&format!("txt.{id}")))
            .map(|text| self.help_text(text))
            .unwrap_or_else(|| id.to_owned())
    }
    pub fn choosing(&self) -> bool {
        !self.route.story.choices.is_empty()
    }

    fn prompt(&mut self, title: &str, options: &[(&str, Choice)]) {
        let mut text = self.label(title, title).to_owned();
        for (i, (label, _)) in options.iter().enumerate() {
            text.push_str(&format!("   [{}] {}", i + 1, self.label(label, label)));
        }
        text.push_str("   [Esc] ");
        text.push_str(self.label("gui.cancel", "Back"));
        self.route.story.line = Some(Line {
            portrait: "pip".into(),
            text,
        });
        self.route.story.choices = options.iter().map(|(_, c)| *c).collect();
    }
    pub fn choose(&mut self, n: usize) -> Result<()> {
        let choice = if n == 0 {
            Choice::Cancel
        } else if let Some(c) = self.route.story.choices.get(n - 1) {
            *c
        } else {
            return Ok(());
        };
        self.route.story.line = None;
        self.route.story.choices.clear();
        match choice {
            Choice::Boss => {
                self.travel_to((remains_import::NIO_BACK - 1, 0));
                Ok(())
            }
            Choice::Cancel => Ok(()),
            Choice::Trade => {
                self.action(winit::keyboard::KeyCode::Tab)?;
                self.inventory.trading = true;
                Ok(())
            }
            Choice::Reply(i, key) => {
                self.enqueue_dialogue(key, None);
                let actions = self
                    .materials
                    .campaign
                    .replies
                    .get(key)
                    .cloned()
                    .unwrap_or_default();
                self.script(Some(i), &actions, "")
            }
            Choice::Travel(id) => self.depart(id),
        }
    }

    pub fn talk(&mut self, i: usize) -> Result<()> {
        let d = &self.land[&self.room].grid.1.devices[i];
        if d.id == "indoor2" {
            let target = if self.room.0 == BAR_X { CAMP_X } else { BAR_X };
            if self.route.states[&self.room][i].security.locked > 0 {
                self.route
                    .notice(self.help_text(self.label("client.insideLock", "client.insideLock")));
            } else {
                self.route.story.travel = Some((
                    (target, 0),
                    Point {
                        x: d.x as f64 * 40. + 20.,
                        y: (d.y + 1) as f64 * 40. - 1.,
                    },
                ));
            }
            return Ok(());
        }
        let Some(npc) = self.materials.campaign.npcs.get(&d.npc) else {
            return Ok(());
        };
        let story = &self.route.story;
        let reply = match d.npc.as_str() {
            "mainframe" if story.read.contains("storyDial2") => {
                Some(("velvetDial1", "client.velvet"))
            }
            "calam2" if story.read.contains("velvetDial1") => {
                Some(("velvetDial2", "client.velvet"))
            }
            "vendor_medic" if story.read.contains("velvetDial2") => {
                Some(("velvetDial3", "client.velvet"))
            }
            "vendor_bar" if matches!(story.game.triggers.get("story_stable"),Some(Value::Number(n)) if *n > 0.) => {
                Some(("vendor_bar_stable", "client.stable"))
            }
            _ => None,
        };
        if let Some((key, label)) = reply
            && !story.read.contains(key)
        {
            let mut options = vec![(label, Choice::Reply(i, key))];
            if d.npc == "vendor_bar" {
                options.push(("pip.main4", Choice::Trade));
            }
            self.prompt("client.talk", &options);
            return Ok(());
        }
        if self.route.story.read.contains(&npc.dialogue) {
            if d.npc == "vendor_bar" {
                if self.plant_task_pending() {
                    return self.plant_dialogue(i);
                }
                self.action(winit::keyboard::KeyCode::Tab)?;
                self.inventory.trading = true;
                return Ok(());
            }
            if d.npc == "calam"
                && self
                    .route
                    .story
                    .game
                    .lands
                    .get("rbl")
                    .is_some_and(|l| l.access)
            {
                let room = (CAMP_X, 0);
                if let Some(p) = self
                    .land
                    .get(&room)
                    .and_then(|r| r.grid.1.devices.iter().find(|d| d.id == "player"))
                {
                    self.route.story.travel = Some((
                        room,
                        Point {
                            x: p.x as f64 * 40. + 20.,
                            y: (p.y + 1) as f64 * 40. - 1.,
                        },
                    ));
                } else {
                    self.route
                        .notice(self.help_text(self.label("client.noBank", "client.noBank")));
                }
            } else {
                self.route
                    .notice(self.help_text(self.label("client.noLines", "client.noLines")));
            }
            return Ok(());
        }
        let key = npc.dialogue.clone();
        let actions = npc.actions.clone();
        if self.materials.campaign.dialogues.contains_key(&key) {
            self.enqueue_dialogue(&key, None);
            self.script(Some(i), &actions, "")?;
            if key == "vendor_bar_hi" && self.plant_task_pending() {
                self.plant_dialogue(i)?;
            }
        }
        Ok(())
    }

    fn plant_task_pending(&self) -> bool {
        self.materials.campaign.plant_seed != 0
            && !self.route.story.read.contains("vendor_bar_task")
            && !self
                .route
                .story
                .game
                .lands
                .get("random_plant")
                .is_some_and(|l| l.access)
    }
    fn plant_dialogue(&mut self, i: usize) -> Result<()> {
        self.enqueue_dialogue("vendor_bar_task", None);
        let actions = self.materials.campaign.plant_task.clone();
        self.script(Some(i), &actions, "")
    }

    pub(crate) fn nio_entry(&mut self) {
        self.prompt(
            "map.nio",
            &[
                ("map.bossraider", Choice::Boss),
                ("pip.retr", Choice::Travel("rbl")),
            ],
        );
    }
    pub(crate) fn world_map(&mut self) -> Result<()> {
        let options: Vec<_> = [
            ("map.random_plant", "random_plant"),
            ("map.nio", "nio"),
            ("map.raiders1", "raiders"),
            ("map.random_sewer", "random_sewer"),
        ]
        .into_iter()
        .filter(|(_, id)| {
            self.route
                .story
                .game
                .lands
                .get(*id)
                .is_some_and(|l| l.access)
        })
        .map(|(name, id)| (name, Choice::Travel(id)))
        .collect();
        if options.len() <= 1 {
            return self.depart(match options.first() {
                Some((_, Choice::Travel(id))) => id,
                _ => "random_plant",
            });
        }
        self.prompt("obj.wmap", &options);
        Ok(())
    }

    pub(crate) fn depart(&mut self, id: &str) -> Result<()> {
        if id == "random_plant" {
            return self.travel_plant(true, false);
        }
        if id != "rbl"
            && !self
                .route
                .story
                .game
                .lands
                .get(id)
                .is_some_and(|l| l.access)
        {
            return Ok(());
        }
        let Some(room) = remains_import::entry(id) else {
            return Ok(());
        };
        self.travel_to(room);
        Ok(())
    }
    pub(crate) fn travel_to(&mut self, room: remains_import::Coord) {
        let Some(pos) = self.entry_point(room) else {
            self.route
                .notice(self.help_text(self.label("client.noEntry", "client.noEntry")));
            return;
        };
        self.route.story.travel = Some((room, pos));
        if let Some(l) = self
            .route
            .story
            .game
            .lands
            .get_mut(crate::save::land_id(room))
        {
            l.visited = true;
        }
    }

    pub(crate) fn travel_plant(&mut self, depart: bool, completed: bool) -> Result<()> {
        if depart
            && !self
                .route
                .story
                .game
                .lands
                .get("random_plant")
                .is_some_and(|l| l.access)
        {
            self.route
                .notice(self.help_text(self.label("client.ask", "client.ask")));
            return Ok(());
        }
        if depart && self.route.next_plant {
            if !self.renew_plant() {
                return Ok(());
            }
            self.route.story.plant_difficulty = 0;
            if let Some(l) = self.route.story.game.lands.get_mut("random_plant") {
                l.upStage = false;
            }
        }
        if depart && self.route.story.plant_difficulty == 0 {
            self.route.story.plant_difficulty = self.combat.powers.level.saturating_sub(1).max(1);
            for (&coord, r) in &self.land {
                if crate::save::land_id(coord) != "random_plant" {
                    continue;
                }
                let states = self.route.states.get_mut(&coord).unwrap();
                for (st, d) in states.iter_mut().zip(&r.grid.1.devices) {
                    (st.security.locked, st.security.lock_level, st.security.mine) =
                        remains_game::lock::generate(
                            d,
                            f64::from(self.route.story.plant_difficulty),
                            || self.logic.rt.random(),
                        );
                }
            }
        }
        let target = if depart {
            (remains_import::PLANT_X, 0)
        } else {
            (CAMP_X, 0)
        };
        let Some(pos) = self.entry_point(target) else {
            self.route
                .notice(self.help_text(self.label("client.routeError", "client.routeError")));
            return Ok(());
        };
        if completed && !self.route.next_plant {
            let game = &mut self.route.story.game;
            game.curLandId = Some("random_plant".into());
            game.advance_land();
            let xp = game.lands["random_plant"].xp * 3;
            self.reward(f64::from(xp))?;
            if self.materials.campaign.expedition == 0 {
                let actions = self
                    .materials
                    .scripts
                    .get("plantStory1")
                    .cloned()
                    .unwrap_or_default();
                self.script(None, &actions, "")?;
            } else if self.materials.campaign.expedition >= 2
                && !self
                    .route
                    .story
                    .game
                    .lands
                    .get("nio")
                    .is_some_and(|l| l.access)
            {
                if let Some(l) = self.route.story.game.lands.get_mut("nio") {
                    l.access = true;
                }
                self.enqueue_dialogue("plantNio", None);
                self.advance_story()?;
            }
            self.route.inform(format!(
                "{}   +{xp} XP",
                self.label("info.checkPoint", "Checkpoint")
            ));
        }
        if let Some(act) = self.route.story.game.lands.get_mut("random_plant") {
            act.visited = true;
            if completed {
                act.passed = true;
                self.route.next_plant = true;
            }
        }
        self.route.story.travel = Some((target, pos));
        let key = if depart {
            "client.depart"
        } else if completed {
            "client.complete"
        } else {
            "client.return"
        };
        self.route.notice(self.help_text(self.label(key, key)));
        Ok(())
    }

    pub fn npc_sprites(&self) -> Vec<(Point, u32, bool)> {
        if !self.combat.campaign {
            return Vec::new();
        }
        self.land[&self.room]
            .grid
            .1
            .devices
            .iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let npc = self.materials.campaign.npcs.get(&d.npc)?;
                let state = &self.route.states[&self.room][i];
                if state.disabled {
                    return None;
                }
                Some((
                    state.pos.unwrap_or(Point {
                        x: d.x as f64 * 40. + 20.,
                        y: (d.y + 1) as f64 * 40.,
                    }),
                    npc.atlas?,
                    d.facing_left,
                ))
            })
            .collect()
    }
    pub fn step_ally(&mut self) {
        if !self.route.story.ally || self.room != (SURFACE_X + 12, 1) {
            return;
        }
        let Some((i, d)) = self.land[&self.room]
            .grid
            .1
            .devices
            .iter()
            .enumerate()
            .find(|(_, d)| d.npc == "calam")
        else {
            return;
        };
        let st = &mut self.route.states.get_mut(&self.room).unwrap()[i];
        let Some(p) = st.pos.as_mut() else { return };
        let Some(e) = self
            .combat
            .enemies
            .iter()
            .find(|e| !e.dead && e.spec.faction != crate::combat::PLAYER_FACTION)
        else {
            let player = self.world.sample(1.);
            p.x += (player.x + 60. - p.x).clamp(-12., 12.);
            p.y += (player.y - 15. - p.y).clamp(-10., 10.);
            return;
        };
        let dx = e.x - p.x;
        let dy = e.y - e.spec.height * 0.5 - p.y + 36.;
        let dist = dx.hypot(dy).max(1.);
        self.route.story.cooldown = self.route.story.cooldown.saturating_sub(1);
        if self.route.story.cooldown == 0 {
            let gun = self
                .materials
                .magazines
                .get(&self.materials.campaign.npcs[&d.npc].weapon);
            self.route.story.cooldown = gun.map_or(50, |w| w.rapid.max(30));
            self.combat.bullets.push(crate::combat::Bullet {
                faction: crate::combat::PLAYER_FACTION,
                effect: Default::default(),
                magic: false,
                room: self.room,
                x: p.x,
                y: p.y - 36.,
                prev_x: p.x,
                prev_y: p.y - 36.,
                vx: dx / dist * 36.,
                vy: dy / dist * 36.,
                damage: gun.map_or(30., |w| w.damage.max(1.)),
                life: 60,
                max_life: 60,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires REMAINS_GAME"]
    fn installed_story() {
        let root = std::path::PathBuf::from(std::env::var_os("REMAINS_GAME").unwrap());
        let (land, mut data) = remains_import::load_route_seeded(&root, 637404800).unwrap();
        for run in [2, 3] {
            let deep = remains_import::generate_plant(&data, 42, run).unwrap();
            assert_eq!(
                deep.iter()
                    .filter(|((x, y), r)| *x < remains_import::BACK_X
                        && *y == 2 + run as i32
                        && r.grid.1.devices.iter().any(|d| d.id == "plant_exit"))
                    .count(),
                2
            );
            assert!(
                deep.values()
                    .any(|r| r.grid.1.boxes.iter().any(|b| !b.contents.is_empty()))
            );
        }
        let bank = remains_import::player::sprites::WeaponBank::open(&root).unwrap();
        let _atlas = crate::graphics::enemy_atlas(&root, &mut data, &bank);
        assert!(data.campaign.npcs.len() >= 3);
        for (id, npc) in &data.campaign.npcs {
            assert!(npc.atlas.is_some(), "{id}");
            assert!(data.campaign.dialogues.contains_key(&npc.dialogue), "{id}");
        }
        let start = Point { x: 710., y: 639. };
        let mut s = GameSession::new(
            remains_sim::World::with_stats(start, data.player_stats),
            (2, 0),
            land,
            data,
        )
        .unwrap();
        s.start_encounters().unwrap();
        let finish = |s: &mut GameSession| {
            for _ in 0..100 {
                if s.route.story.line.is_none() {
                    return;
                }
                s.advance_story().unwrap();
            }
            panic!("stuck dialogue")
        };
        s.step_route(false).unwrap();
        assert_eq!(s.route.story.line.as_ref().unwrap().portrait, "pip");
        let ui = s.materials.ui.as_ref().unwrap();
        let dial = ui.clips[&ui.roots["visualGUI"]]
            .iter()
            .find(|p| p.name == "dial")
            .unwrap()
            .id;
        let portrait = ui.clips[&dial]
            .iter()
            .find(|p| p.name == "portret")
            .unwrap()
            .id;
        assert!(ui.timelines[&portrait].iter().any(|f| f.label == "calam"));
        let xp = |s: &GameSession| {
            let c = &s.logic.rt;
            c.num(
                c.get(c.get(s.logic.player.clone(), "pers").unwrap(), "xpCur")
                    .unwrap(),
            )
        };
        let initial = xp(&s);
        let mut hud = crate::pipbuck::PipBuck::new().unwrap();
        hud.refresh(&s).unwrap();
        let pixels = hud.canvas.rgba().to_vec();
        s.advance_story().unwrap();
        hud.refresh(&s).unwrap();
        assert!(pixels != hud.canvas.rgba());
        finish(&mut s);
        for key in ["begDialExit", "storyDial1"] {
            let actions = s
                .land
                .values()
                .flat_map(|r| &r.grid.1.devices)
                .find(|d| d.actions.iter().any(|a| a.value == key))
                .unwrap()
                .actions
                .clone();
            s.run_actions(None, &actions, "").unwrap();
            finish(&mut s);
        }
        assert_eq!(s.route.story.game.quests.entries[0].state, 2);
        assert_eq!(xp(&s), initial + 5000.);
        s.route.checkpoint = Some(((SURFACE_X + 12, 1), Point { x: 60., y: 919. }));
        s.return_to_checkpoint().unwrap();
        assert!(s.npc_sprites().is_empty());
        finish(&mut s);
        assert_eq!(s.npc_sprites().len(), 1);
        let npc = |s: &GameSession, key: &str| {
            s.land[&s.room]
                .grid
                .1
                .devices
                .iter()
                .position(|d| d.npc == key)
                .unwrap()
        };
        let calam = npc(&s, "calam");
        s.talk(calam).unwrap();
        finish(&mut s);
        assert!(s.route.story.game.lands["rbl"].access);
        s.talk(calam).unwrap();
        s.tick(Default::default()).unwrap();
        assert_eq!(s.room, (CAMP_X, 0));
        finish(&mut s);
        let door = s.land[&s.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.id == "indoor2" && d.y == 7)
            .unwrap();
        s.use_device(door).unwrap();
        s.tick(Default::default()).unwrap();
        assert_eq!(s.room, (BAR_X, 0));
        finish(&mut s);
        let bartender = npc(&s, "vendor_bar");
        s.talk(bartender).unwrap();
        finish(&mut s);
        assert!(
            s.route
                .story
                .game
                .quests
                .entries
                .iter()
                .any(|q| q.id.as_deref() == Some("storyContact") && q.state == 2)
        );
        assert_eq!(xp(&s), initial + 6000.);
        s.talk(bartender).unwrap();
        assert!(s.inventory.trading && s.inventory.open);
        s.action(winit::keyboard::KeyCode::Tab).unwrap();
        assert_eq!(xp(&s), initial + 6000.);
        assert!(s.route.story.game.lands["random_plant"].access);
        assert!(s.route.story.stages.contains(&("storyMain".into(), 1)));
        let lower = s.land[&s.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.id == "indoor2" && d.y == 15)
            .unwrap();
        s.use_device(lower).unwrap();
        s.tick(Default::default()).unwrap();
        assert_eq!(s.room, (CAMP_X, 0));
        let map = s.land[&s.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.id == "wmap")
            .unwrap();
        s.world = remains_sim::World::with_stats(Point { x: 960., y: 639. }, s.world.stats());
        assert_eq!(s.nearby_device().unwrap().0, map);
        s.action(winit::keyboard::KeyCode::KeyE).unwrap();
        s.tick(Default::default()).unwrap();
        assert_eq!(s.room, (remains_import::PLANT_X, 0));
        assert_eq!(
            s.land
                .keys()
                .filter(|(x, _)| (remains_import::PLANT_X..remains_import::BACK_X).contains(x))
                .count(),
            12
        );
        let mut loaded = s.reload_campaign(&root).unwrap();
        assert_eq!(loaded.room, s.room);
        for (&coord, r) in &s.land {
            if coord.0 >= remains_import::PLANT_X {
                assert_eq!(loaded.land[&coord].name, r.name);
                assert_eq!(loaded.land[&coord].grid.0, r.grid.0);
            }
        }
        let sector = (remains_import::PLANT_X + 3, 0);
        let back = remains_import::paired_room(sector);
        for (from, to) in [(sector, back), (back, sector)] {
            s.room = from;
            let door = s.land[&from]
                .grid
                .1
                .devices
                .iter()
                .position(|d| d.id == "indoor1")
                .unwrap();
            s.use_device(door).unwrap();
            assert_eq!(s.route.story.travel.take().unwrap().0, to);
        }
        s.room = (remains_import::PLANT_X, 0);
        // beg0 has only one compatible slot, right at row 15.
        loaded.world =
            remains_sim::World::with_stats(Point { x: 1870., y: 639. }, loaded.world.stats());
        for _ in 0..18 {
            loaded
                .tick(remains_sim::Input {
                    horizontal: 1,
                    ..Default::default()
                })
                .unwrap();
            if loaded.room != s.room {
                break;
            }
        }
        assert_eq!(loaded.room, (remains_import::PLANT_X + 1, 0));
        let end = (remains_import::PLANT_X, 2);
        let exit = loaded.land[&end]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.id == "plant_exit")
            .unwrap();
        let d = &loaded.land[&end].grid.1.devices[exit];
        let pos = Point {
            x: d.x as f64 * 40. + 20.,
            y: (d.y + 1) as f64 * 40. - 1.,
        };
        loaded.route.checkpoint = Some((end, pos));
        loaded.return_to_checkpoint().unwrap();
        loaded.use_device(exit).unwrap();
        finish(&mut loaded);
        loaded.tick(Default::default()).unwrap();
        assert_eq!(loaded.room, (CAMP_X, 0));
        assert!(loaded.route.story.game.lands["random_plant"].passed);
        let guards = |s: &GameSession| {
            s.combat
                .enemies
                .iter()
                .filter(|e| e.spawn.as_ref().is_some_and(|s| s.trigger == "helpcamp"))
                .count()
        };
        assert_eq!(guards(&loaded), 0);
        loaded
            .route
            .story
            .game
            .set_trigger("helpcamp", Value::Number(1.));
        loaded.spawn_pending(true).unwrap();
        loaded.spawn_pending(true).unwrap();
        assert_eq!(guards(&loaded), 4);
        let guard = loaded
            .combat
            .enemies
            .iter_mut()
            .find(|e| e.spawn.as_ref().is_some_and(|s| s.trigger == "helpcamp"))
            .unwrap();
        guard.hp = 5.;
        guard.alerted = true;
        let mut next = loaded.reload_campaign(&root).unwrap();
        assert_eq!(guards(&next), 4);
        assert!(next.combat.enemies.iter().any(|e| e.alerted && e.hp == 5.));
        assert!(next.route.next_plant);
        assert!(next.route.story.game.lands["random_plant"].access);
        let seed = next.materials.campaign.plant_seed;
        next.travel_plant(true, false).unwrap();
        assert!(next.route.story.travel.is_some(), "{}", next.route.hint);
        next.tick(Default::default()).unwrap();
        assert_ne!(next.materials.campaign.plant_seed, seed);
        assert!(next.land.contains_key(&(remains_import::PLANT_X, 3)));
        assert_eq!(
            next.plant_map(),
            next.reload_campaign(&root).unwrap().plant_map()
        );
        assert!(next.route.story.stages.contains(&("storyMain".into(), 2)));
        for run in 1..=2 {
            next.travel_plant(false, true).unwrap();
            finish(&mut next);
            next.tick(Default::default()).unwrap();
            assert_eq!(
                next.route.story.game.lands["random_plant"].landStage,
                run + 1
            );
            assert_eq!(next.route.story.game.lands["nio"].access, run == 2);
            if run == 1 {
                next.travel_plant(true, false).unwrap();
                next.tick(Default::default()).unwrap();
            }
        }
        next.world_map().unwrap();
        assert!(next.choosing());
        next.choose(2).unwrap();
        next.tick(Default::default()).unwrap();
        assert_eq!(next.room, (remains_import::NIO_X - 1, 0));
        next.nio_entry();
        next.choose(1).unwrap();
        next.tick(Default::default()).unwrap();
        assert_eq!(next.room, (remains_import::NIO_BACK - 1, 0));
        assert!(
            next.land[&next.room]
                .grid
                .1
                .enemies
                .iter()
                .any(|e| e.quest_items.iter().any(|id| id == "key_sewer"))
        );
        next.pickup_event("key_sewer", 1).unwrap();
        let talk = |s: &mut GameSession, npc: &str| {
            let (room, i) = s
                .land
                .iter()
                .find_map(|(&k, r)| {
                    r.grid
                        .1
                        .devices
                        .iter()
                        .position(|d| d.npc == npc)
                        .map(|i| (k, i))
                })
                .unwrap();
            let d = &s.land[&room].grid.1.devices[i];
            s.route.checkpoint = Some((
                room,
                Point {
                    x: d.x as f64 * 40. + 20.,
                    y: (d.y + 1) as f64 * 40. - 1.,
                },
            ));
            s.return_to_checkpoint().unwrap();
            finish(s);
            s.use_device(i).unwrap();
            if s.choosing() {
                s.choose(1).unwrap();
            }
            finish(s);
        };
        for npc in [
            "mainframe",
            "mainframe",
            "calam2",
            "vendor_medic",
            "vendor_bar",
        ] {
            talk(&mut next, npc);
        }
        assert!(next.route.story.game.lands["raiders"].access);
        assert!(next.route.story.stages.contains(&("storyFind".into(), 1)));
        next.depart("raiders").unwrap();
        next.tick(Default::default()).unwrap();
        assert_eq!(next.room, (remains_import::RAIDERS_X, 1));
        // Use the room placement and the real reward path instead of injecting a pickup.
        let (&boss_room, _) = next
            .land
            .iter()
            .find(|(_, r)| {
                r.grid
                    .1
                    .enemies
                    .iter()
                    .any(|e| e.quest_items.iter().any(|id| id == "sl_note1"))
            })
            .unwrap();
        next.route.checkpoint = Some((boss_room, Point { x: 900., y: 879. }));
        next.return_to_checkpoint().unwrap();
        let boss = next
            .combat
            .enemies
            .iter_mut()
            .find(|e| {
                e.spawn
                    .as_ref()
                    .is_some_and(|s| s.quest_items.iter().any(|id| id == "sl_note1"))
            })
            .unwrap();
        boss.dead = true;
        boss.hp = 0.;
        next.tick_combat().unwrap();
        next.collect_quest_drop("sl_note1").unwrap();
        next.tick_combat().unwrap();
        assert!(
            !next
                .inventory
                .ground_items()
                .any(|(_, _, id, _)| id == "sl_note1")
        );
        finish(&mut next);
        let actions = next
            .land
            .values()
            .flat_map(|r| &r.grid.1.devices)
            .find(|d| {
                d.actions
                    .iter()
                    .any(|a| a.action == "gotoland" && a.value == "random_sewer")
            })
            .unwrap()
            .actions
            .clone();
        next.script(None, &actions, "").unwrap();
        finish(&mut next);
        next.tick(Default::default()).unwrap();
        assert_eq!(next.room, (remains_import::SEWER_X, 0));
        next.travel_to(remains_import::CAMP_TRIAL);
        next.tick(Default::default()).unwrap();
        assert!(
            next.land[&next.room]
                .grid
                .1
                .boxes
                .iter()
                .any(|b| b.contents.iter().any(|s| s.id == "diary"))
        );
        next.pickup_event("diary", 1).unwrap();
        finish(&mut next);
        let mut saved = next.reload_campaign(&root).unwrap();
        assert_eq!(saved.room, remains_import::CAMP_TRIAL);
        assert!(saved.route.story.stages.contains(&("storyFind".into(), 2)));
        assert!(saved.route.story.game.lands["random_sewer"].access);
        saved.depart("rbl").unwrap();
        saved.tick(Default::default()).unwrap();
        assert_eq!(saved.room, (CAMP_X, 0));
        let back = s.land[&s.room]
            .grid
            .1
            .devices
            .iter()
            .position(|d| d.id == "checkpoint")
            .unwrap();
        assert_eq!(s.nearby_device().unwrap().0, back);
        s.action(winit::keyboard::KeyCode::KeyE).unwrap();
        s.tick(Default::default()).unwrap();
        assert_eq!(s.room, (CAMP_X, 0));
        assert!(!s.route.story.game.lands["random_plant"].passed);
        assert!(!crate::pipbuck::info::quests(&s).is_empty());
    }
}
