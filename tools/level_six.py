"""Level 6 work packages. Every class is assigned exactly once."""
BLOCKS = [
    ("Камера", "Camera", "Вход в комнату, слежение, границы, привязка цели и три режима F6. Сравнить координаты с AIR и применить их при отрисовке."),
    ("Настройки и оболочка", "PipPageOpt PipPageApp PipPage MainMenu World", "Проверить создание страниц на дереве SWF и изменение одного параметра. Запись настроек и слотов проверять только в изоляции."),
    ("Инвентарь и торговля", "PipPageInv PipPageVault PipPageVend PipPageWork Stand Invent Vendor", "Сверить выбор предмета, горячую клавишу и массу. Проверить возврат из хранилища и границы количества покупки."),
    ("Статус и информация", "PipPageStat PipPageInfo PipPageMed GUI Sats", "Сверить категории, информацию о персонаже и сообщения. Подключать обработчики только к существующим узлам SWF."),
    ("Мир и взаимодействия", "Game Land Interact CheckPoint NPC Loot", "Проверить выбор комнаты, сигнал, доступность добычи и сброс. Сохранить идентичность объектов Location."),
    ("Физика и графика", "Box Grafon PhisBullet Desintegr Appear", "Сопоставить результаты с remains-sim и импортом. Не запускать второй шаг ящиков. Проверить воду, сетку и границы рисунка."),
    ("Оружие и магия", "WMagic WPaint WPunch WThrow Bullet Mine Spell", "Сверить владельца и параметры конструкторов, взрыв и стену. Полный выстрел зависит от Weapon.shoot уровня 17."),
    ("Общие действия персонажей", "Unit UnitPlayer UnitPet UnitNPC UnitTrigger UnitDamager UnitTrap UnitDestr", "Проверить смену координат, шум, команду, статус и взаимодействие с игроком."),
    ("Противники", "UnitAlicorn UnitAnt UnitBat UnitBloat UnitFish UnitGutsy UnitMWall UnitPonPon UnitRaider UnitRoller UnitScythe UnitSentinel UnitSlime UnitSpriteBot UnitThunderHead UnitTrain UnitTurret UnitVortex UnitZombie", "Сверить инициализацию и повторный сброс по классам. Отдельно проверить анимацию и специальные действия."),
    ("Боссы", "UnitBossAlicorn UnitBossDron UnitBossEncl UnitBossNecr UnitBossRaider UnitBossUltra", "Сравнить сброс, телепортацию и тряску камеры. Повторить после подключения Unit.step."),
]


def plan_six(levels, states):
    keys = {k for k, level in levels.items() if level == 6}
    rows, detail, seen = [], [], set()
    for i, (name, classes, goal) in enumerate(BLOCKS, 1):
        block = sorted(k for k in keys if k.split(".")[-2] in classes.split())
        if not block or seen.intersection(block):
            raise ValueError(f"Empty or overlapping level 6 block {name}")
        seen.update(block)
        done = sum(states.get(k) in ("verified", "ported") for k in block)
        partial = sum(states.get(k) == "partial" for k in block)
        rows.append(f"| 6.{i:02} | {name} | {len(block)} | {done} | {partial} |")
        detail.extend(["", f"## 6.{i:02} · {name}", "", goal, ""])
        for cls in classes.split():
            methods = [k.split(".")[-1] for k in block if k.split(".")[-2] == cls]
            if not methods:
                raise ValueError(f"Unknown level 6 class {cls}")
            detail.append(f"- **{cls}** — " + ", ".join(f"`{m}`" for m in methods))
    if seen != keys:
        raise ValueError(f"Unassigned level 6 methods {keys - seen}")
    return "\n".join(["# Уровень 6 · план реализации", "",
        "[Иерархия](porting-levels.md#level-6) · [Аудит](integration-audit.md) · [Эталонный перевод](../crates/remains-logic/src/upper/level_06.rs)",
        "", "Блоки группируют зависимости. [Очередь игровых сценариев](strategy.md) определяет, какие методы берём в работу. Сверка и подключение отмечаются в [отчёте](level-6-results.md).",
        "", "| Блок | Подсистема | Методов | Основной код | Частично |", "|---|---|---:|---:|---:|", *rows,
        f"| | **Всего** | **{len(keys)}** | **{sum(states.get(k) in ('verified', 'ported') for k in keys)}** | **{sum(states.get(k)=='partial' for k in keys)}** |",
        *detail, ""])
