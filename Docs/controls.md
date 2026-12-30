# Controls, saves and test scenarios

[README](../README.md)

| Key | Action |
| --- | --- |
| A / D or ← / → | Move left / right |
| Shift + A / D | Run on level ground |
| X or Shift + double-tap A/D | Dash on the ground, with a 30-tick cooldown. |
| W or ↑ | Climb a ladder, stand up or swim up |
| Space or Z | Jump (Z without grabbing a ladder), let go or jump off with A / D |
| S or ↓ | Crouch (W to stand), climb down or dive |
| S + S or S + Space | Drop through a one-way platform |
| F / Shift + F | Kick forward / backward |
| Right click or Q | Telekinesis. Right click cancels targeting in SATS. |
| Left click | Select a weapon in PipBuck or attack with the drawn weapon. Face the target when swinging a crowbar. |
| E | Pick up items, search a container, open or close a passage, or activate a switch or terminal. Click a target to interact while the weapon is holstered. E throws a grabbed object. Press repeatedly for basic locks. Scripted locks need a room event. |
| Tab · Esc | Open PipBuck · close it and resume play |
| 2 · 5 · 8 | Inventory · settings · appearance preview while PipBuck is open |
| PgUp / PgDn | Change inventory page |
| Y · R / U | Cycle weapons · reload / unload. Firing with an empty magazine starts reloading if enough ammunition is available. |
| PipBuck → ammunition | Select compatible rounds, a grenade, a mine or a sticky charge. Use left click in combat. [Weapon support](weapons.md). |
| Backspace | Return to the checkpoint with current inventory. In test scenarios, restart and clear inventory. |
| Left click / Space / Enter / E | Advance dialogue. Combat and movement pause while a line is on screen. |
| Tab → Status | Check injuries, radiation, bleeding and poisoning. |
| Tab → Information | Filter quests and inspect their objectives. |
| Cursor at the bottom of the window | Display quick slots and the injury diagram. |
| J | Open the quest journal. Press again to advance through entries. |
| E near Calamity | Talk after the fight, then press again to travel to camp. |
| PgUp | Toggle debug shortcuts. In the inventory, PgUp changes pages. |
| F5 / F9 | Save / load `RustSaves/quick.sav` |
| F8 | Load `RustSaves/auto.sav`. The client autosaves at checkpoints and story transitions. |
| 1–4 / Esc in a choice prompt | Select a reply or destination / cancel |
| M at the factory | Show visited sectors and discovered exits |
| PgUp → F4 | Pause and browse room templates. Left/right change rooms, up/down switch XML banks, M mirrors the room, F6 changes zoom. F4 or Esc returns to play |
| PgUp → F5 | Toggle between textures and the collision view |
| F6 | Cycle through follow, cover and whole-room views |
| F12 | Toggle responsiveness mode (`RESP` — jump buffer, coyote time, instant sprint start / `CLASSIC` — original input timing) |
| P / Esc | Pause / quit when PipBuck is closed |

To enable weight penalties, run `RemainsRust.exe --hard-inventory` from the game folder. Press Tab, then 2 to see the current load level. A restart clears your items and keeps this setting. The default mode has no weight penalties.

**Save exchange.** Export a copy of a `.sav` file from the original game and drop it onto the Rust window with PipBuck closed. To go back, load a file from `RustSaves` in the original game. Save during active play, outside dialogue. Debug mode remaps F5 and F9.

Compatibility is partial. AIR resumes at a checkpoint and discards the Rust extension on its next save. This extension tracks exact position, floor loot and enemy state. Keep a separate copy of the source file. Rust leaves AIR’s internal `.sol` slots alone.

**Debug mode** is off by default. Press PgUp outside PipBuck to enable F5, F6, F12, Home and the scenario shortcuts below. Press PgUp again to stay in the current room and disable the shortcuts. The smoke test still runs all ten scenarios.

| Scenario | Try this |
| --- | --- |
| **F1** · Tutorial | Hold A to enter `room_0_0` from `room_1_0`, then D to return. Hold S to walk right through the low tunnel. |
| **F3** · Water | Wait until the character is underwater. Hold W to surface, then S to dive. |
| **F8** · Telekinesis | An alicorn grabs the player immediately and throws them after 60 ticks. Outside debug mode, F8 loads the autosave. |
| **F9** · Platform | Land on the moving platform above the pool. Jump with Space or Z, or drop through with S + S or S + Space. |
| **F10** · Flight | Tap Space or Z in midair to toggle flight. From the ground, jump first and release. Fly up with W, down with S and sideways with A or D. |
| **F2 / G** · Armory | Press E twice to collect the revolver and ammo. Press Tab, then 2, and click the revolver in the weapons category. Press R to load and Tab to close. Press B to holster or draw the selected gun. |
| **Combat** | Close the menu, aim at the raider on the left and left-click to fire. Press F to strike forward or Shift + F to kick backward. Move left to encounter the other raiders. Health and XP appear at the top left. Press Backspace after death to restart the scenario. |
| **Loot** | Approach the fallen raider. Press E to collect anything left behind. Press H to drink a healing potion. In PipBuck, click armor in the armor category to equip or remove it, or a healing potion in consumables to drink it. |
| **Magic and telekinesis** | Hold C to cast toward the cursor. Aim at a movable crate and press E to lift it. Move the cursor to guide it. Left-click to throw or press E again to release. Use left click to search a movable container. |
| **SATS** | With a loaded gun, press V to freeze combat. Left-click enemies to queue shots. Press V to execute or right-click to cancel. Each shot costs AP and ammunition. |
| **Inventory** | Hover over an item and press 1–9 to assign or clear a quick slot. Press the same key during play to use it. Delete drops one eligible item. |
| **Progression** | Open Tab → Status and click a skill or perk to learn it. A standard level grants five skill points and one perk point. In the G armory, press N after clearing a wave to start another. |
| **Bar** | Press E near Daiquiri again after the introduction. Click a row to buy, sell or repair. |

The window title shows the current support, water state, frame rate and simulation tick. Losing focus pauses the simulation.
