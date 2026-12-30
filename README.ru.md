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

> [!IMPORTANT]
> **Разработка порта заморожена.** Продолжать работу стало слишком дорого из-за объёма необходимых вычислительных ресурсов.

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

На момент заморозки ближайшими задачами были доработка [ИИ противников и фракций](Docs/encounters.md), а затем [оружия](Docs/weapons.md). Остальные задачи описаны в [стратегии](Docs/strategy.md).

## Сборка из исходников

Установите PowerShell 7, [rustup](https://rustup.rs/) и Visual Studio Build Tools с компонентами C++ (MSVC и Windows SDK). Выполните в корне репозитория

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc --profile minimal --component rustfmt --component clippy
pwsh -NoProfile -File ./tools/build.ps1
```

[Скрипт сборки](tools/build.ps1) создаст `dist/RemainsRust.exe` и `dist/SHA256SUMS.txt`.
