"""Audit one row per AS3 declaration, independently of Rust build features."""
import argparse
import csv
import io
import re
from collections import defaultdict
from functools import lru_cache

from integration_audit import scan_sources
from porting_map import ROOT, SCRIPTS, inventory

DOC = ROOT / "Docs"
CLIENT = ROOT / "crates/remains-client/src"

# Evidence for completed reviews, keyed by full AS3 name and linked to a check.
# Keep decisions independent when a typed replacement still lacks a client path.
NATIVE_ACCEPTED = {}
INTEGRATION_ACCEPTED = {}

# Primary ownership is for counting only. Cross-cutting dependencies stay in the TSV.
GROUPS = {
    "base": ("Запуск, данные и игровой цикл", "01", "AllData GameData MainMenu Obj Pt Res TextLoader World"),
    "visual": ("Графика, анимация и звук", "01 02 18", "BackObj Displ Emitter GrLoader Grafon Material Part Snd BlitAnim Desintegr Camera visualPlayer"),
    "ui": ("Управление, HUD и PipBuck", "18", "Appear Consol Ctr GUI PipBuck PipPage PipPageApp PipPageInfo PipPageInv PipPageMed PipPageOpt PipPageStat PipPageVault PipPageVend PipPageWork Stand"),
    "move": ("Движение и физика", "02 03", "Coord"),
    "doors": ("Взаимодействия, двери и ловушки", "04", "Box Interact Trap Mine UnitTrap UnitTrigger UnitDamager UnitDestr"),
    "items": ("Инвентарь и экипировка", "05", "Invent Item Armor"),
    "gun": ("Оружие, боеприпасы и снаряды", "06 07", "Weapon Bullet PhisBullet SmartBullet Trasser WPaint WThrow"),
    "melee": ("Ближний бой", "08", "WClub WKick WPunch"),
    "magic": ("Телекинез и магия", "09 10", "Spell WMagic MagSymbol"),
    "sats": ("SATS", "11", "Sats SatsCel"),
    "hp": ("Урон, здоровье и эффекты", "12", "Effect"),
    "pers": ("Развитие персонажа", "13", "Pers"),
    "units": ("Общая логика юнитов и игрока", "02 12 14", "Unit UnitPlayer VirtualUnit"),
    "enemy": ("Противники и встречи", "14 15", ""),
    "loot": ("Добыча и награды", "16", "Loot LootGen Bonus"),
    "trade": ("Торговля", "17", "Vendor"),
    "world": ("Локации и комнаты", "19", "Location Area Room Tile Form LandLoader"),
    "travel": ("Экспедиции и переходы", "20", "Land LandAct Probation"),
    "story": ("Кампания, NPC и сценарии", "21 24", "Game Quest Script NPC UnitPet UnitNPC UnitCaptive"),
    "save": ("Сохранение и восстановление", "22 23", "CheckPoint"),
}
OWNERS = {c: k for k, (_, _, classes) in GROUPS.items() for c in classes.split()}
OVERRIDES = {
    "move": """Unit.checkShelf Unit.collisionTile Unit.otbros Unit.run2 Unit.sit Unit.checkDiagon Unit.checkStairs Unit.collisionAll Unit.forces Unit.unsit Unit.setPos Unit.teleport Unit.checkWater Unit.run UnitPlayer.setSpeeds UnitPlayer.forces UnitPlayer.sit UnitPlayer.lurk UnitPlayer.unlurk Box.checkShelf Box.collisionTile Box.forces Box.collisionAll Box.checkWater Location.collisionUnit""",
    "visual": """Unit.animate Unit.blit Unit.setHpbarPos Unit.setVisPos Unit.sndFall Unit.sndRunPlay Unit.sound Unit.visDetails Unit.addVisual Unit.initBlit Unit.remVisual Unit.newPart UnitPlayer.getStayFrame UnitPlayer.refreshVis UnitPlayer.setFilters UnitPlayer.stopAnim UnitPlayer.otherVisual UnitPlayer.visDetails UnitPlayer.anim UnitPlayer.sndFall UnitPlayer.sndStep UnitPlayer.addVisual UnitPlayer.animate World.quake World.resizeScreen Location.lighting Location.lighting2 Location.lightAll""",
    "doors": "Unit.checkTrig Unit.hack Unit.udarBox UnitPlayer.udarBox UnitPlayer.actAction UnitPlayer.crackAction Location.setDoor Location.signal Pers.getLockMaster Pers.getLockTip Pers.getLockPickTime",
    "items": "UnitPlayer.changeArmor UnitPlayer.armorAbil Pers.invMassParam Pers.setInvParameters Pers.armorParameters",
    "gun": """Unit.setWeaponPos Unit.getXmlWeapon Unit.findGrenades Unit.udarBullet UnitPlayer.getInvAmmo UnitPlayer.setWeaponPos UnitPlayer.changeWeaponNow UnitPlayer.changePaintWeapon UnitPlayer.changeWeapon Invent.addAllAmmo Invent.getKolAmmos Invent.repWeapon Invent.repairWeapon Invent.calcWeaponMass Invent.addWeapon Invent.remWeapon Invent.updWeapon Invent.addAllWeapon Invent.respectWeapon World.weaponWrite Location.newGrenade Location.remGrenade""",
    "melee": "Unit.setPunchWeaponPos UnitPlayer.setPunchWeaponPos Unit.udarUnit UnitPlayer.udarUnit",
    "magic": """Unit.findLevit UnitPlayer.castSpell UnitPlayer.otbrosTele UnitPlayer.spellDisact UnitPlayer.throwForceRelat UnitPlayer.dropTeleObj UnitPlayer.changeSpell UnitPlayer.manaSpell UnitPlayer.throwTele UnitPlayer.actTele Invent.addSpell Invent.addAllSpells Pers.manaDamage""",
    "hp": """Unit.remEffect Unit.setHeroVulners Unit.setEffParams Unit.initBurn Unit.heal Unit.addEffect Unit.damage Unit.die Unit.explosion UnitPlayer.clearAddictions UnitPlayer.endAllEffect UnitPlayer.raddamage UnitPlayer.heal UnitPlayer.setAddictions UnitPlayer.resurect UnitPlayer.damage UnitPlayer.die UnitPlayer.electroDamage Pers.checkHP Pers.healAll Pers.traumaParameters Pers.trauma Pers.heal Pers.bloodDamage Pers.damage Pers.die""",
    "enemy": """Unit.listen Unit.look Unit.setCel Unit.alarma Unit.findCel Unit.makeNoise Unit.budilo Location.addEnSpawn Location.randomUnit Location.resetUnits Location.setKolEn Location.createUnit Location.enemySpawn Location.waveSpawn Location.setRandomUnits Game.Encounter Interact.alarm Interact.alarm2 Interact.genRobot""",
    "loot": "Unit.dropLoot Interact.loot Location.createHealBonus Location.openAllPrize Location.putRandomLoot Location.createXpBonuses Location.takeXP",
    "trade": "Game.refillVendors PipPageVend.trade PipPageVend.sell PipPageVend.sellAll PipPageVend.transOk",
    "travel": """UnitPlayer.checkPort UnitPlayer.actPort UnitPlayer.inLoc UnitPlayer.outLoc UnitPlayer.setLocPos World.exitLand World.ativateLand World.ativateLoc Game.checkTravel Game.gotoLand Game.gotoNextLevel Game.enterToCurLand Location.createExit""",
    "story": "Unit.runScript Unit.replic UnitPlayer.replic UnitPlayer.callPet UnitPlayer.uncallPet World.endgame World.showScene World.unshowScene",
    "save": "World.getSave World.saveToObj World.saveGame World.loadGame Location.saveObjs",
}

# Reviewed fragments only. Each record names a local implementation and a caller.
# A local typed operation does not certify the surrounding session or all AS3 branches.
FRAGMENTS = [
    ("Weapon.attack", "armory.use_once", "combat.spend_attack", "расход и износ"),
    ("Weapon.actions", "armory.tick_charge", "combat.recharge_weapon", "восстановление заряда"),
    ("Weapon.actions", "armory.tick_reload", "inventory.tick_reload", "таймер перезарядки"),
    ("Weapon.initReload", "armory.begin_reload", "inventory.begin_reload", "начало перезарядки"),
    ("Weapon.reloadWeapon Weapon.unloadWeapon", "armory.transfer", "inventory.transfer", "перенос патронов между запасом и магазином"),
    ("Unit.damage", "combat.after_hit", "combat.tick_combat", "обработка попадания по врагу, случайное число передаётся извне"),
    ("Unit.damage", "combat.after_hit", "combat.strike", "урон при ударе"),
    ("Unit.findCel UnitTurret.findCel", "combat.visible_target", "combat.tick_combat", "поиск видимой цели"),
    ("Box.setDoor", "route.apply_gate", "route.gate", "изменение клеток прохода"),
    ("Interact.setDoor Box.attDoor", "route.gate", "route.use_device", "блокировка закрытия занятой двери"),
    ("UnitPlayer.castSpell", "powers.cast", "main.render", "применение заклинания"),
    ("UnitPlayer.throwTele", "powers.throw_held", "main.window_event", "бросок предмета"),
    ("UnitPlayer.actTele", "powers.toggle_grab", "main.window_event", "захват предмета"),
]

# These sites establish a local client call only, regardless of Runtime usage.
CALLS = [
    ("World.step", "session.tick", "main.render", "тик мира"),
    ("UnitPlayer.actAction", "inventory.action", "main.interact", "обработка взаимодействия"),
    ("Weapon.attack Weapon.shoot", "combat.fire", "main.render", "стрельба"),
    ("WKick.attack", "combat.kick", "main.window_event", "удар копытом"),
    ("Weapon.actions", "combat.recharge_weapon", "combat.tick_combat", "тик заряда"),
    ("UnitBloatEmitter.emit", "combat.emit_bloat", "combat.tick_combat", "появление противника"),
    ("Unit.dropLoot", "inventory.encounter_loot", "combat.tick_combat", "добыча после боя"),
    ("Sats.onoff", "powers.start_sats", "main.window_event", "включение SATS"),
    ("Sats.setCel", "powers.mark_target", "main.window_event", "отметка цели"),
    ("Sats.act", "powers.execute_sats", "main.render", "исполнение очереди"),
    ("Pers.addPerk", "powers.learn_perk", "main.menu_action", "изучение перка"),
    ("Pers.upSkill", "powers.train", "main.menu_action", "обучение"),
    ("PipPageVend.trade", "commerce.trade", "main.menu_action", "сделка"),
    ("Game.addQuest", "story.start_quest", "story.advance_story", "выдача задания"),
    ("Game.closeQuest", "story.complete_quest", "story.advance_story", "завершение задания"),
]


def check(condition, message):
    if not condition:
        raise ValueError(message)


@lru_cache(None)
def lines(path):
    return (ROOT / path).read_text(encoding="utf8").splitlines()


def function(symbol):
    module, name = symbol.split(".")
    path = (CLIENT / f"{module}.rs").relative_to(ROOT).as_posix()
    src = lines(path)
    indices = [i for i, line in enumerate(src) if re.search(rf"\bfn {name}\(", line)]
    check(len(indices) == 1, symbol)
    i = indices[0]
    indent = len(src[i]) - len(src[i].lstrip())
    end = next(j for j in range(i + 1, len(src)) if src[j] == " " * indent + "}")
    return f"{path}:{i+1}", src[i:end+1]


def fragments():
    result = defaultdict(list)
    for names, target, caller, note in FRAGMENTS + CALLS:
        dst, body = function(target)
        src, context = function(caller)
        typed = (names, target, caller, note) in FRAGMENTS
        if typed:
            check(not re.search(r"\b(Runtime|V|rt)\b", "\n".join(body)), target)
        call = next((i for i, line in enumerate(context)
                     if re.search(rf"\b{target.split('.')[1]}\(", line) and "fn " not in line), None)
        check(call is not None, (target, caller))
        path, line = src.split(":")
        for key in names.split():
            result[key].append((dst, f"{path}:{int(line)+call}", note, typed))
    return result


def signature(location):
    path, n = location.split(":")
    src = lines(path)
    start = int(n) - 1
    head, brace, _ = " ".join(src[start:start+40]).partition("{")
    check(brace, location)
    return bool(re.search(r"\b(Runtime|V|Value)\b", head))


def annotated_parts(entries):
    parts = {}
    for package, state, loc, _ in entries:
        if state != "partial" or signature(loc):
            continue
        path, n = loc.split(":")
        src = lines(path)
        i = int(n) - 1
        indent = len(src[i]) - len(src[i].lstrip())
        end = next(j for j in range(i + 1, len(src)) if src[j] == " " * indent + "}")
        if not re.search(r"\b(Runtime|V|Value|rt|logic)\b", "\n".join(src[i:end+1])):
            parts[loc] = src[i-1].partition("|")[2].strip()
    return parts


def audit():
    with (DOC / "integration-methods.tsv").open(encoding="utf8", newline="") as file:
        rows = list(csv.DictReader(file, delimiter="\t"))
    keys = {r["method"]: int(r["as3_line"]) for r in rows}
    check(len(rows) == len(keys) == 1769, "Duplicate or changed AS3 inventory")
    for decisions in (NATIVE_ACCEPTED, INTEGRATION_ACCEPTED):
        check(decisions.keys() <= keys.keys() and all(decisions.values()), "Invalid acceptance record")
    if (SCRIPTS / "fe").is_dir():
        check(inventory()[1] == keys, "AS3 inventory differs from snapshot")
    _, locations = scan_sources()
    check(set(keys) == set(locations), "Rust annotations differ from AS3 inventory")
    short = {k: ".".join(k.split(".")[-2:]) for k in keys}
    check(len(set(short.values())) == len(keys), "Ambiguous shorthand")
    overrides = {}
    for group, names in OVERRIDES.items():
        for name in names.split():
            check(name not in overrides, name)
            overrides[name] = group
    links = fragments()
    check(not (unknown := (set(links) | set(overrides)) - set(short.values())), sorted(unknown))
    owners = {}
    for key, name in short.items():
        cls, method = name.split(".")
        default = OWNERS.get(cls)
        if key.startswith("fe.rooms."):
            default = "world"
        elif not default and key.startswith("fe.unit.Unit"):
            default = "enemy"
        check(default, key)
        owners[key] = overrides.get(name, "save" if method == "save" else default)
    hits = defaultdict(set)
    for line in lines("Docs/client-hits.txt"):
        _, *names = line.split()
        for key in names:
            hits[key].add("single" if len(names) == 1 else "shared")
    check(set(hits) == {r["method"] for r in rows if r["sites"]}, "Trace snapshot mismatch")
    result = []
    for r in rows:
        key = r["method"]
        group = owners[key]
        entries = locations[key]
        upper = any("/upper/" in loc for _, _, loc, _ in entries)
        direct = any(state in ("ported", "verified") for _, state, _, _ in entries)
        check(upper or direct, key)
        deps = r["deps"].split(";") if r["deps"] else []
        fragments_for_key = links[short[key]]
        parts = annotated_parts(entries)
        typed = [loc for _, _, loc, _ in entries if not signature(loc)]
        trace = "single" if "single" in hits[key] else "shared" if hits[key] else ""
        result.append(dict(
            method=key, mechanic=GROUPS[group][0], chains=GROUPS[group][1],
            translated=1, typed_fragment=int(bool(parts) or any(x[3] for x in fragments_for_key)),
            client_call=int(bool(fragments_for_key)), trace=trace, AIR=r["AIR"], report=r["report"],
            native_acceptance=NATIVE_ACCEPTED.get(key, "open"),
            integration_acceptance=INTEGRATION_ACCEPTED.get(key, "open"),
            next_step=("принято" if key in NATIVE_ACCEPTED and key in INTEGRATION_ACCEPTED else
                       "проверить остальные ветки и зависимости" if fragments_for_key or parts else
                       "сверить сигнатуру, тело и путь вызова" if typed else
                       "найти типизированный эквивалент и проверить путь вызова"),
            annotated_scope=" | ".join(parts.values()),
            fragment=" | ".join(x[2] for x in fragments_for_key),
            typed_source=";".join(dict.fromkeys([*parts, *(x[0] for x in fragments_for_key if x[3])])),
            client_source=";".join(x[0] for x in fragments_for_key),
            call_site=";".join(x[1] for x in fragments_for_key),
            signature_candidates=";".join(typed),
            rust_sources=";".join(f"{state}@{loc}" for _, state, loc, _ in entries),
            level=r["level"], as3_line=r["as3_line"], upper=int(upper), ported_or_verified=int(direct),
            other_mechanics=";".join(sorted({GROUPS[owners[d]][0] for d in deps if owners[d] != group})),
            deps=r["deps"], callers=r["callers"]))
    baseline = {r["method"] for r in rows if r["implementation"] in ("partial+draft", "draft")}
    check(len(baseline) == 733 and baseline <= {r["method"] for r in result}, "Review baseline")
    return sorted(result, key=lambda r: (r["mechanic"], r["method"]))


def report(rows):
    out = [
        "# Аудит методов по механикам",
        "",
        "[Реестр TSV](method-audit.tsv) · [Приёмка игровых действий](native-audit.md) · [Стратегия](strategy.md)",
        "",
        "Одна строка на полное имя AS3. Все методы входят в объём работы с одинаковым весом. "
        "Основная механика определена по назначению метода или класса. Общие зависимости видны в "
        "`deps`, `callers` и `other_mechanics`. Поле `chains` даёт ориентиры по группе в реестре игровых действий.",
        "",
        "## Что удалось установить",
        "",
        "| Механика | Всего | Перевод | Сигнатура | Типизированный фрагмент | Вызов в коде | Трасса с одним именем | Общая метка | AIR | Без свидетельств вызова | К приёмке |",
        "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|",
    ]

    def count(group):
        return [
            len(group), sum(r["translated"] for r in group),
            sum(bool(r["signature_candidates"]) for r in group),
            sum(r["typed_fragment"] for r in group), sum(r["client_call"] for r in group),
            sum(r["trace"] == "single" for r in group), sum(r["trace"] == "shared" for r in group),
            sum(r["AIR"] != "-" for r in group),
            sum(not r["trace"] and not r["client_call"] for r in group),
            sum(r["native_acceptance"] == "open" or r["integration_acceptance"] == "open" for r in group),
        ]

    for label, _, _ in GROUPS.values():
        group = [r for r in rows if r["mechanic"] == label]
        out.append(f"| {label} | " + " | ".join(map(str, count(group))) + " |")
    total = count(rows)
    out.append("| **Все методы** | " + " | ".join(f"**{n}**" for n in total) + " |")
    upper = sum(r["upper"] for r in rows)
    primary = sum(r["ported_or_verified"] for r in rows)
    extra = len(rows) - primary
    out.extend([
        "",
        f"**Учёт всех {len(rows)} методов.** В исходниках {primary} имён с меткой `ported` или `verified`, "
        f"в каталоге `upper` найдено {upper} имён. Пересечение составляет {upper-extra}. "
        f"Оставшиеся {extra} входят во все итоги, включая поиск прямых реализаций. "
        "Флаг сборки `upper-draft` влияет на исполнение перевода. Для учёта достаточно наличия реализации в исходниках.",
        "",
        f"**К приёмке остаётся {total[-1]} методов.** В этом реестре оформлено решений о полной нативизации — {len(NATIVE_ACCEPTED)}, "
        f"о полной интеграции — {len(INTEGRATION_ACCEPTED)}. Для закрытия нужны основания по обеим осям. "
        "Открытый статус включает работающие методы, границы которых ещё не проверены. "
        "Состояние сквозных сценариев ведётся [отдельно](native-audit.md).",
        "",
        "### Как читать столбцы",
        "",
        "- **Перевод** означает наличие функции Rust с меткой AS3. Полноту алгоритма и доступность в обычной сборке проверяем отдельно.",
        "- **Сигнатура** отмечает наличие хотя бы одной размеченной функции без явных `Runtime`, `V` или `Value` в объявлении. "
        "Это кандидаты для проверки тела и зависимостей. Прямые реализации могут обходиться без меток.",
        "- **Типизированный фрагмент** учитывает ручные сопоставления и размеченные в коде части правил "
        "(`partial`, границы в `annotated_scope`) без явных динамических ссылок в теле. "
        "Косвенные вызовы и зависимости требуют проверки. "
        "**Вызов в коде** означает найденное место вызова соответствующей функции в клиенте. "
        "Обе колонки отражают выборочную проверку. Пустое поле или ноль оставляют вопрос открытым.",
        "- **Трасса** взята из [сохранённого запуска](client-hits.txt). При наличии обеих меток выбираем одиночную. "
        "Общая метка подтверждает вход в общую функцию. Какой участок выполнялся, по ней определить нельзя.",
        "- **AIR** учитывает индивидуальную запись в отчёте, включая пустой результат, null и undefined. "
        "Ссылки, зависимости и уровни взяты из [технического среза](integration-methods.tsv).",
        f"- **Без свидетельств вызова** означает, что для {total[-2]} методов нет ни одной из двух меток трассы и пока не указан прямой вызов. "
        "Это очередь поиска. Остальные столбцы могут пересекаться, складывать их нельзя.",
        "",
        "## Примеры для проверки",
        "",
    ])
    for key in ("fe.unit.Unit.damage", "fe.weapon.Weapon.attack", "fe.weapon.Weapon.actions",
                "fe.weapon.Weapon.reloadWeapon", "fe.loc.Box.setDoor", "fe.serv.Interact.setDoor"):
        r = next(r for r in rows if r["method"] == key)
        notes = r["fragment"].split(" | ")
        for note, dst, src in zip(notes, r["client_source"].split(";"), r["call_site"].split(";")):
            out.append(f"- `{key}` — {note}. [Реализация](../{dst.replace(':', '#L')}) и [вызов](../{src.replace(':', '#L')}).")
    out.extend([
        "",
        "## Обновление",
        "",
        "В [генераторе](../tools/method_audit.py) уточняем назначение методов и пары функций в `FRAGMENTS` и `CALLS`. "
        "После приёмки записываем ссылку на основание по полному имени метода в `NATIVE_ACCEPTED` и `INTEGRATION_ACCEPTED` независимо. "
        "После изменения кода запускаем `python -B tools/method_audit.py`, проверяем `python -B tools/method_audit.py --check`. "
        "При наличии извлечённого AS3 дополнительно сверяются имена и номера строк. "
        "Генератор проверяет наличие функций и текста вызова внутри указанного тела. Семантику сверяем вручную.",
        "",
    ])
    return "\n".join(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    rows = audit()
    buffer = io.StringIO()
    writer = csv.DictWriter(buffer, fieldnames=rows[0], delimiter="\t", lineterminator="\n")
    writer.writeheader()
    writer.writerows(rows)
    for path, content in [(DOC / "method-audit.md", report(rows)),
                          (DOC / "method-audit.tsv", buffer.getvalue())]:
        if args.check:
            check(path.read_text(encoding="utf8") == content, f"Stale {path}")
        else:
            path.write_bytes(content.encode("utf8"))
    print(f"{len(rows)} AS3 methods, {len(GROUPS)} groups, AS3 sources checked: {(SCRIPTS / 'fe').is_dir()}")


if __name__ == "__main__":
    main()
