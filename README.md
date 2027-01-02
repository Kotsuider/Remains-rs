<h1 align="center">Fallout Equestria: Remains — Rust port</h1>

<p align="center">
  <strong>English</strong> &nbsp;·&nbsp;
  <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/Kotsuider/Remains-rust/releases">Download</a> &nbsp;·&nbsp;
  <a href="#quick-start">Quick start</a> &nbsp;·&nbsp;
  <a href="#roadmap">Roadmap</a> &nbsp;·&nbsp;
  <a href="#build-from-source">Build from source</a>
</p>

An unofficial Windows x64 port of [Fallout Equestria: Remains](https://foe-remains.gitlab.io/main_en.html) written in Rust. The client loads assets from your installed copy of the game.

## Port progress

The playable route covers the tutorial, surface, camp and [early sewers](Docs/campaign.md). Basic combat, inventory, trading and character progression are available. Save compatibility with the original game is partial. Later quests and endings are still missing.

[Gameplay status](Docs/native-audit.md) · [Method audit](Docs/method-audit.md) (in Russian)

## Quick start

You need the Windows Steam version of Remains and a DirectX 12 GPU. The download excludes the original game assets.

1. [Download RemainsRust.exe](https://github.com/Kotsuider/Remains-rust/releases).
2. Browse the game's local files in Steam and place the download **next to** `Remains.exe`. Keep both files.
3. Run `RemainsRust.exe`.

[Controls, saves and test scenarios](Docs/controls.md)

## Roadmap

The [roadmap](Docs/strategy.md#очередь-работ) starts with character progression and stats, followed by status effects, abilities, combat, creatures, the economy and the campaign. The [mechanics map](Docs/mechanics.md) links gameplay to the original and Rust implementations.

## Build from source

Install PowerShell 7, [rustup](https://rustup.rs/) and Visual Studio Build Tools with the C++ workload (MSVC and Windows SDK). Run these commands from the repository root.

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc --profile minimal --component rustfmt --component clippy
pwsh -NoProfile -File ./tools/build.ps1
```

The [build script](tools/build.ps1) produces `dist/RemainsRust.exe` and `dist/SHA256SUMS.txt`.

## Related projects

- [Fallout Equestria: Remains](https://foe-remains.gitlab.io/main_en.html) — Official site of the original game.
- [h67ma/foerr](https://github.com/h67ma/foerr) — An independent rewrite in C++ and SFML.
