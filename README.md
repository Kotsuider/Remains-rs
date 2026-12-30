# *Fallout Equestria: Remains* — Rust port

**English** · [Русский](README.ru.md)　|　[Download](https://github.com/Kotsuider/Remains-rust/releases) · [Quick start](#quick-start) · [Roadmap](#roadmap) · [Build from source](#build-from-source)

**Remains Rust** is an unofficial Windows x64 port of the original Adobe AIR game. It reads rooms, textures and character animations from your installed copy and runs the simulation in Rust at 30 ticks per second.

> **Port in development.** The current campaign includes the tutorial, surface, camp and [the route to the early sewers](Docs/campaign.md). Save compatibility is partial. The late campaign and endings are still missing.

## Port progress

**[Gameplay status](Docs/native-audit.md)** · [Method audit](Docs/method-audit.md) · [Strategy](Docs/strategy.md) · [Encounters](Docs/encounters.md) · [Weapons](Docs/weapons.md)

The register tracks what players can do, which parts run on typed Rust state, remaining Runtime dependencies and the available checks. The development notes are in Russian.

[Translation metrics](Docs/metrics.md) and the [AS3 → Rust map](Docs/porting-map.md) group methods by dependency level. A method can pass an isolated check before the client uses it.

<details>
<summary><strong>What works today</strong> · Client, importer and development tools</summary>

| Area | Available now |
| :--- | :--- |
| Rooms | Cross open exits in all four directions. The importer can read 658 room templates from 29 XML files in both orientations. |
| Movement | Run, dash, crouch, jump, crawl into low passages, climb ladders and swim ashore. Dedicated scenes cover flight, moving platforms and floating crates. |
| [Game session](crates/remains-client/src/session.rs) | One runtime per scenario links the player, rooms, inventory and HUD. [Recorded method calls](Docs/client-links.txt) show which connections run in the client. |
| PipBuck | The client reads named clips, graphics and text fields from your local `pfe.swf`. Hover over a setting to see its description. Select automatic pickup to configure 14 filters and press 5 to go back. Container looting does not use these filters yet. Changes last for the current session. Disabled tabs, sound controls and appearance editing are pending. |
| Inventory | Collect container items and randomized raider loot, equip armor, drink potions and reload weapons. The HUD shows the magazine, reserve and weapon condition. |
| Rendering | Original textures, background objects, water, room tints, nine character animation clips and three camera modes. Rendering interpolates between simulation ticks. |
| Verification | Replay 2,900 movement ticks across [20 AIR scenarios](Docs/port.md#запись-движения-air). Compare individual methods and record which Rust functions run in the client. |
| Builds | Windows x64 pre-releases with SHA-256 checksums and a [GitHub Actions workflow](.github/workflows/windows.yml). |

</details>

## Quick start

You need the Windows Steam version of Remains and a DirectX 12 GPU. The port ships without the original game assets.

1. Download `RemainsRust.exe` from a [GitHub pre-release](https://github.com/Kotsuider/Remains-rust/releases). The checksum is in `SHA256SUMS.txt`.
2. In Steam, browse the game's local files. Place the new executable **next to** `Remains.exe` and keep both launchers.
3. Launch `RemainsRust.exe`. Outside PipBuck, press **PgUp**, then **F3** to swim or **F8** to try the alicorn encounter.

The client reads the files in its own directory. No manual extraction, Java or FFDec is needed to play.

Normal play starts in `room_0_0`. Move right, jump over the obstacle and climb the ladder. Tutorial hints appear as you enter trigger areas. The exit in `room_3_2` leads to the surface. Some story events are skipped. Selecting a test scenario starts a fresh session.

<details>
<summary><strong>Controls and all ten scenarios</strong></summary>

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
| PipBuck → ammunition | Select compatible rounds, a grenade, a mine or a sticky charge. Use left click in combat. [Weapon support](Docs/weapons.md). |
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

</details>

## Roadmap

The current priorities are [enemy AI and factions](Docs/encounters.md), followed by [weapons](Docs/weapons.md). Both have working gameplay paths and outstanding integration and native Rust work. The [strategy](Docs/strategy.md) sets the order and acceptance criteria.

Release work also covers campaign traversal, later quests and endings, UI, animation, audio, save compatibility, performance and clean installation.

### Planned enhancements

- **RTX lighting** — Explore optional ray-traced light and shadows in 2D rooms, with a standard rendering path for other GPUs.
- **Ragdoll physics** — Explore how characters react to impacts, falls and explosions, including how they land on slopes and platforms.

Both features are planned experiments. See the [technical plan and acceptance criteria](Docs/port.md) for the base port.

## Build from source

Use Windows x64, [Rust via rustup](https://rustup.rs/), Visual Studio Build Tools with **Desktop development with C++** (MSVC and Windows SDK), and PowerShell 7. Open a terminal in the repository root. Building and running the default tests requires no game files.

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc --profile minimal --component rustfmt --component clippy
pwsh -NoProfile -File ./tools/build.ps1
```

The [build script](tools/build.ps1) checks formatting, runs Clippy and tests, then builds the release executable with the MSVC runtime linked statically. Outputs are `dist/RemainsRust.exe` and `dist/SHA256SUMS.txt`. To build just the executable, use the following command. Its output is `target/release/RemainsRust.exe`.

```powershell
cargo +stable-x86_64-pc-windows-msvc rustc --release --locked -p remains-client --bin RemainsRust -- -C target-feature=+crt-static
```

<details>
<summary><strong>Local tests and continuous integration</strong></summary>

### Test with a local installation

Change the example path to your Steam library. The first command after setting the path runs all tests, including local room and movement checks. The last command opens a window, cycles through F1–F4, F7–F11 and G and exits. Exit code 0 means all ten scenarios passed. Omit `--smoke-test` to play interactively without copying the executable.

```powershell
$env:REMAINS_GAME = 'C:\Program Files (x86)\Steam\steamapps\common\Remains'
cargo +stable-x86_64-pc-windows-msvc test --workspace --release --locked -- --include-ignored
& .\dist\RemainsRust.exe --game-dir $env:REMAINS_GAME --smoke-test 2>&1 | Out-String
$LASTEXITCODE
```

### Continuous integration

The [Windows workflow](.github/workflows/windows.yml) runs the shared build script for pull requests targeting `main`, pushes to `main` and manual runs. All successful builds provide a downloadable artifact. Tests that require a local game installation or a GPU run separately on a developer machine.

Only a successful **push to main** publishes a GitHub pre-release. Each release points to the tested commit and includes the EXE and its SHA-256 checksum. Tags follow `ci-<run>-<attempt>-<short-commit>`. The workflow uses the built-in GitHub token and leaves the stable Latest release unchanged.

</details>

<details>
<summary><strong>Workspace and developer notes</strong></summary>

| Crate | Responsibility |
| --- | --- |
| [remains-data](crates/remains-data) | Shared tile, room and class layout types |
| [remains-import](crates/remains-import) | SWF assets, material definitions, XML room decoding and player rasterization |
| [remains-logic](crates/remains-logic) | Game logic for levels 1–5, the session runtime and reference translations for AIR comparisons |
| [remains-sim](crates/remains-sim) | Fixed-step simulation and tile collisions |
| [remains-replay](crates/remains-replay) | Tick-by-tick comparison with AIR recordings |
| [remains-client](crates/remains-client) | Window, input and GPU rendering with winit and wgpu |

Russian development notes cover [the original engine](Docs/original.md), [architecture history](Docs/port.md), [trade logic](Docs/archive/trade-review.md) and [optional local extraction](Docs/extraction.md). Please keep game assets, decompiled files and saves out of contributions.

</details>

## Related projects

- [Fallout Equestria: Remains](https://foe-remains.gitlab.io/main_en.html) — Official site of the original game.
- [h67ma/foerr](https://github.com/h67ma/foerr) — An independent rewrite in C++ and SFML.
