<h1 align="center">Fallout Equestria: Remains — порт на Rust</h1>

<p align="center">
  <a href="README.md">English</a> &nbsp;·&nbsp;
  <strong>Русский</strong>
</p>

<p align="center">
  <a href="https://github.com/Kotsuider/Remains-rust/releases">Скачать</a> &nbsp;·&nbsp;
  <a href="#быстрый-старт">Быстрый старт</a> &nbsp;·&nbsp;
  <a href="#план-разработки">План разработки</a> &nbsp;·&nbsp;
  <a href="#сборка-из-исходников">Сборка из исходников</a>
</p>

Неофициальный порт [Fallout Equestria: Remains](https://foe-remains.gitlab.io/main_en.html) на Rust для Windows x64. Клиент загружает ресурсы из установленной игры.

## Прогресс переноса

Доступны обучение, поверхность, лагерь и [маршрут до начала канализации](Docs/campaign.md). Реализованы базовые механики боя, инвентаря, торговли и развития персонажа. Совместимость сохранений с оригиналом частичная. Поздние задания и финалы пока недоступны.

[Готовность механик](Docs/native-audit.md) · [Аудит методов](Docs/method-audit.md)

## Быстрый старт

Понадобятся версия Remains для Windows из Steam и видеокарта с поддержкой DirectX 12. Ресурсы оригинала в сборку не входят.

1. [Скачайте RemainsRust.exe](https://github.com/Kotsuider/Remains-rust/releases).
2. В Steam откройте папку игры и положите файл **рядом с** `Remains.exe`. Сохраните оба файла.
3. Запустите `RemainsRust.exe`.

[Управление, сохранения и тестовые сценарии](Docs/controls.ru.md)

## План разработки

[План разработки](Docs/strategy.md#очередь-работ) начинается с прокачки и характеристик персонажа. Далее идут состояния, способности, бой, существа, экономика и кампания. [Карта механик](Docs/mechanics.md) связывает игровые действия с кодом оригинала и Rust.

## Сборка из исходников

Установите PowerShell 7, [rustup](https://rustup.rs/) и Visual Studio Build Tools с компонентами C++ (MSVC и Windows SDK). Выполните в корне репозитория

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc --profile minimal --component rustfmt --component clippy
pwsh -NoProfile -File ./tools/build.ps1
```

[Скрипт сборки](tools/build.ps1) создаст `dist/RemainsRust.exe` и `dist/SHA256SUMS.txt`.

## Связанные проекты

- [Fallout Equestria: Remains](https://foe-remains.gitlab.io/main_en.html) — официальный сайт оригинальной игры.
- [h67ma/foerr](https://github.com/h67ma/foerr) — независимый проект переноса игры на C++ и SFML.
