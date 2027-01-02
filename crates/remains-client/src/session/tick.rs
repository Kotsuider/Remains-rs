//! Advance each phase once. The existing lifecycle orders motion, mass and camera.
use super::{GameSession, Logic, configure_environment};
use remains_logic::{Phase, Result};
use remains_sim::Input;

impl Logic {
    fn publish_input(&self, input: Input) -> Result<()> {
        let ctr = self.rt.get(self.world.clone(), "ctr")?;
        for (field, pressed) in [
            ("keyLeft", input.horizontal < 0),
            ("keyRight", input.horizontal > 0),
            ("keyDubLeft", input.dash && input.horizontal < 0),
            ("keyDubRight", input.dash && input.horizontal > 0),
            ("keyAction", input.interact),
            ("keyJump", input.jump),
            ("keyRun", input.run),
            ("keySit", input.down),
            ("keyDubSit", input.double_down),
            ("keyBeUp", input.up),
        ] {
            self.rt.set(ctr.clone(), field, pressed.into())?;
        }
        Ok(())
    }
}

struct StepResult {
    changed: bool,
    stepped: bool,
    weighed: bool,
}

impl GameSession {
    fn step_world(&mut self, input: Input) -> Result<StepResult> {
        let mut changed = false;
        let mut stepped = false;
        let mut weighed = false;
        let logic = &self.logic;
        logic.publish_input(input)?;
        logic.rt.step_world(logic.world.clone(), |phase| {
            match phase {
                Phase::Land => {
                    stepped = true;
                    let mut movement = logic.movement_for_tick()?;
                    let from = self.room;
                    let blocked = configure_environment(
                        &mut self.world,
                        &self.land[&from],
                        self.route.states.get(&from).map(Vec::as_slice),
                    );
                    let powers = &mut self.combat.powers;
                    let armor = self.inventory.armor_movement;
                    movement.able_fly =
                        !blocked && (movement.able_fly || powers.flight_ticks > 0 || armor.flight);
                    movement.breath_drain *= armor.breath;
                    if powers.swim_ticks > 0 {
                        movement.swim_mult *= 2.;
                        movement.breath_drain = 0.;
                    }
                    self.world.begin_movement(movement);
                    self.world
                        .set_air_jump(powers.perk("levitation") > 0 && !blocked);
                    self.world.set_air_skills(
                        powers.mastery("tele") as u8,
                        if blocked || powers.magic <= 0. {
                            0
                        } else {
                            powers.perk("selflevit") as u8
                        },
                    );
                    let objects = self.objects.get_mut(&from).unwrap();
                    for (i, body) in objects.bodies.iter_mut().enumerate() {
                        use remains_sim::objects::CrateMotion;
                        body.motion = if powers.held == Some(crate::powers::Held::Crate(from, i)) {
                            CrateMotion::Held
                        } else if powers
                            .thrown
                            .is_some_and(|(room, index, _)| (room, index) == (from, i))
                        {
                            CrateMotion::Thrown
                        } else {
                            CrateMotion::Free
                        };
                    }
                    let grid = &mut self.land.get_mut(&from).unwrap().grid;
                    if let Some(states) = self.route.states.get(&from) {
                        for (device, state) in grid.1.devices.iter().zip(states) {
                            if let Some(i) = device.body {
                                objects.bodies[i].disabled = state.disabled || state.broken;
                            }
                        }
                    }
                    objects.publish_shelves(grid);
                    self.world.prepare_cover(grid, objects, input, |id| {
                        self.materials.cover.get(id).copied().unwrap_or_default()
                    });
                    self.world.tick(&self.land[&from].grid, input);
                    let delay = logic.rt.num(logic.rt.get(logic.land.clone(), "loc_t")?);
                    if delay > 0. {
                        logic
                            .rt
                            .set(logic.land.clone(), "loc_t", (delay - 1.).into())?;
                    }
                    if self.world.exit_requested() {
                        let status = logic.rt.num(logic.rt.call(
                            logic.world.clone(),
                            "possiblyOut",
                            vec![],
                        )?);
                        let held = powers.held.is_some()
                            || self.combat.lifted_by.is_some()
                            || self.world.in_cover();
                        changed =
                            self.world
                                .finish_exit(&self.land, &mut self.room, held, status > 0.);
                        if changed {
                            // Changing rooms cancels any pending hold attempt.
                            self.interaction.cancel();
                            logic.rt.set(logic.land.clone(), "loc_t", 150.into())?;
                        } else if status == 2. && !held {
                            self.route.inform(
                                self.materials
                                    .ui
                                    .as_ref()
                                    .and_then(|ui| ui.labels.get("info.noOutLoc"))
                                    .cloned()
                                    .unwrap_or_else(|| "Cannot leave during combat".into()),
                            );
                        }
                    }
                    powers.magic =
                        (powers.magic - self.world.hover_cost() * self.options.tele_cost()).max(0.);
                    powers.stimulants.tick();
                    powers.flight_ticks = powers.flight_ticks.saturating_sub(1);
                    powers.swim_ticks = powers.swim_ticks.saturating_sub(1);
                    self.world
                        .step_objects(&mut self.land.get_mut(&from).unwrap().grid, objects);
                    self.locations.get_mut(&from).unwrap().publish(
                        &logic.rt,
                        &self.objects[&from],
                        &self.land[&from].grid,
                    )?;
                    let objects = &self.objects[&self.room];
                    if changed {
                        let room = &self.land[&self.room];
                        logic.enter(&mut self.locations, self.room, room, objects)?;
                        logic.apply_load()?;
                        self.locations
                            .get_mut(&self.room)
                            .unwrap()
                            .publish(&logic.rt, objects, &room.grid)?;
                    }
                    logic.sync_motion(&self.world, &self.locations[&self.room], objects)?;
                }
                Phase::ItemMass => {
                    logic.recount_items()?;
                    weighed = true;
                }
                Phase::WeaponMass => {
                    logic.recount_weapons()?;
                    weighed = true;
                }
                Phase::Camera => logic.update_camera(&mut self.camera, changed)?,
            }
            Ok(())
        })?;
        Ok(StepResult {
            changed,
            stepped,
            weighed,
        })
    }
    pub fn tick(&mut self, input: Input) -> Result<bool> {
        if self.route.story.line.is_some() {
            return Ok(false);
        }
        let StepResult {
            mut changed,
            stepped,
            weighed,
        } = self.step_world(input)?;
        self.frame_range();
        if stepped {
            self.inventory.item_ticks = self.inventory.item_ticks.saturating_sub(1);
            if changed {
                self.show_item(0)?;
            }
            if let Some((room, at)) = self.route.story.travel.take()
                && self.commit_travel(room, at)?
            {
                self.refresh_load()?;
                return Ok(true);
            }
            if changed {
                self.restore_empty()?;
                if self.combat.campaign {
                    self.start_encounters()?;
                }
            }
            self.step_ally();
            self.step_powers()?;
            self.retry_pickup()?;
            self.tick_combat()?;
            self.step_health()?;
            self.step_route(changed)?;
            if input.interact {
                self.tick_hold()?;
            } else {
                self.cancel_hold();
            }
            if self.route.surface_pending {
                self.route.surface_pending = false;
                let entry = (remains_import::SURFACE_X, 1);
                if let Some(at) = self.entry_point(entry) {
                    changed |= self.commit_travel(entry, at)?;
                }
            }
        }
        if weighed || changed {
            self.refresh_load()?;
        }
        if changed {
            self.floaters.clear();
        }
        self.floaters.step(self.room);
        Ok(changed)
    }
}
