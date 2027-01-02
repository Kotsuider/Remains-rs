//! Campaign chooses destinations. The session validates and installs the active room.
use super::{Coord, GameSession, HashMap, Objects, Result, World};
use remains_sim::Point;

impl GameSession {
    fn valid_destination(&self, room: Coord, at: Point) -> bool {
        at.x.is_finite()
            && at.y.is_finite()
            && self.land.contains_key(&room)
            && self.objects.contains_key(&room)
            && self.route.states.contains_key(&room)
    }
    pub(crate) fn commit_travel(&mut self, room: Coord, at: Point) -> Result<bool> {
        if !self.valid_destination(room, at) {
            self.route
                .notice(self.help_text(self.label("client.noTravel", "client.noTravel")));
            return Ok(false);
        }
        self.relocate(room, at, false)?;
        self.route.checkpoint_code = None;
        self.route.autosave = true;
        self.route.checkpoint = Some((room, at));
        Ok(true)
    }
    pub(crate) fn entry_point(&self, room: Coord) -> Option<Point> {
        let d = self.land.get(&room)?.grid.1.devices.iter().find(|d| {
            d.id == "player" || (room == (remains_import::NIO_BACK - 1, 0) && d.id == "indoor4")
        })?;
        Some(Point {
            x: d.x as f64 * 40. + 20.,
            y: (d.y + 1) as f64 * 40. - 1.,
        })
    }
    pub fn return_to_checkpoint(&mut self) -> Result<()> {
        if self.options.hardcore {
            return Ok(());
        }
        let Some((room, start)) = self.route.checkpoint else {
            return Ok(());
        };
        self.relocate(room, start, true)
    }
    pub(super) fn relocate(
        &mut self,
        room: Coord,
        start: remains_sim::Point,
        heal: bool,
    ) -> Result<()> {
        if !self.valid_destination(room, start) {
            return Err(remains_logic::Flow::Error(format!(
                "Invalid destination {room:?}"
            )));
        }
        let feel = self.world.feel();
        self.world = World::with_stats(start, self.world.stats());
        self.world.set_feel(feel);
        self.cancel_hold();
        self.room = room;
        if heal {
            self.combat.health = Default::default();
            self.combat.health.resize(self.combat.powers.level);
            if self.combat.defeated() {
                let fraction = match self.options.difficulty {
                    2 => 0.15,
                    3 => 0.25,
                    4 => 0.35,
                    _ => 0.,
                };
                if fraction > 0. {
                    self.combat.health.wound(
                        self.combat.health.organ_max * fraction,
                        0,
                        self.logic.rt.random(),
                        self.logic.rt.random(),
                        self.combat.powers.stats(&self.materials).organ_damage,
                    );
                }
            }
            self.combat.player_hp = self.combat.health.limit(self.world.stats().hp);
            self.sync_health()?;
        }
        self.logic.rt.set(
            self.logic.player.clone(),
            "hp",
            self.combat.player_hp.into(),
        )?;
        self.combat.bullets.clear();
        self.combat.lifted_by = None;
        self.combat.powers.held = None;
        self.combat.powers.thrown = None;
        self.combat.powers.queue.clear();
        self.combat.powers.targeting = false;
        self.combat.hurt_ticks = 0;
        self.enter_room()?;
        self.step_route(true)?;
        self.zoom(0)
    }
    pub(crate) fn renew_plant(&mut self) -> bool {
        use remains_import::PLANT_X;
        let run = self.materials.campaign.expedition.saturating_add(1);
        let seed = self
            .materials
            .campaign
            .plant_seed
            .wrapping_mul(1664525)
            .wrapping_add(1013904223)
            .max(1);
        let mut rooms = match remains_import::generate_plant(&self.materials, seed, run) {
            Ok(rooms) => rooms,
            Err(e) => {
                self.route.notice(format!(
                    "{} — {e}",
                    self.label("client.routeError", "Travel failed")
                ));
                return false;
            }
        };
        if !rooms
            .get(&(PLANT_X, 0))
            .is_some_and(|r| r.grid.1.devices.iter().any(|d| d.id == "player"))
        {
            self.route
                .notice(self.help_text(self.label("client.noEntry", "client.noEntry")));
            return false;
        }
        let mut objects = HashMap::new();
        for (&coord, r) in &mut rooms {
            objects.insert(coord, Objects::spawn(&mut r.grid));
        }
        let mut originals = HashMap::new();
        let route =
            crate::route::Route::load(&mut rooms, &mut originals, || self.logic.rt.random());
        self.cancel_hold();
        self.land.retain(|r, _| r.0 < PLANT_X);
        self.objects.retain(|r, _| r.0 < PLANT_X);
        self.locations.retain(|r, _| r.0 < PLANT_X);
        self.combat.original_rooms.retain(|r, _| r.0 < PLANT_X);
        self.combat.inactive.retain(|r, _| r.0 < PLANT_X);
        self.route.states.retain(|r, _| r.0 < PLANT_X);
        self.route.seen.retain(|r| r.0 < PLANT_X);
        self.inventory.forget_plant();
        self.route.emptied.retain(|(room, _)| room.0 < PLANT_X);
        self.objects.extend(objects);
        self.combat.original_rooms.extend(originals);
        self.route.generation += 1;
        self.route.states.extend(route.states);
        self.land.extend(rooms);
        self.materials.campaign.plant_seed = seed;
        self.materials.campaign.expedition = run;
        self.route.next_plant = false;
        self.route.refresh_plant = true;
        true
    }
}

#[test]
fn rejected_travel_preserves_room_and_checkpoint() {
    use remains_import::{Grid, Land, Materials, Room};
    let room = (0, 0);
    let land = Land::from([(
        room,
        Room {
            name: "origin".into(),
            grid: Grid::default(),
        },
    )]);
    let mut s = GameSession::new(World::default(), room, land, Materials::default()).unwrap();
    let at = s.world.sample(1.);
    s.route.checkpoint = Some((room, at));
    assert!(!s.commit_travel((9, 9), at).unwrap());
    assert_eq!(s.room, room);
    assert_eq!(s.route.checkpoint.unwrap().0, room);
    assert!(!s.route.autosave);
}
