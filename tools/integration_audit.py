"""Reconcile source dependencies with two instrumented client builds and AIR reports."""
import argparse
import re
from collections import Counter, defaultdict, deque

from porting_map import ROOT, MARK, FUNCTION, graph, inventory, mappings, tiers, upper_drafts

DOC = ROOT / "Docs"
CORE = {"ported", "verified"}
RUNTIME = {"native", "generated", "draft"}


def paths(edges, roots):
    """Shortest static path per node. A path in AS3 is not a trace of Rust."""
    found = {key: (key,) for key in sorted(roots)}
    todo = deque(found)
    while todo:
        key = todo.popleft()
        for other in sorted(edges[key]):
            if other not in found:
                found[other] = found[key] + (other,)
                todo.append(other)
    return found


def air_reports(names, levels):
    evidence = {}
    for level in range(1, max(levels.values()) + 1):
        path = DOC / f"level-{level}-air.md"
        if not path.exists():
            continue
        for line, row in enumerate(path.read_text(encoding="utf8").splitlines(), 1):
            if not re.match(r"^\| \x60?\w+\.\w+\x60? \|", row):
                continue
            fields = [s.strip(" \x60") for s in row.strip("|").split("|")]
            key = names[fields[0]]
            if key in evidence or levels[key] != level:
                raise ValueError(f"Check AIR row {key}")
            kind = {"пустое тело": "empty", "undefined": "undefined", "null": "null"}.get(
                fields[-1], "sample")
            evidence[key] = (kind, f"{path.name}#L{line}")
    return evidence


def read_probe(suffix, names, sources, parents):
    def lines(kind):
        return (DOC / f"client-{kind}{suffix}.txt").read_text(encoding="utf8").splitlines()
    registry = {}
    for item in lines("registry"):
        key, status = item.split()
        if status not in RUNTIME | {"inherited", "-"} or key in registry:
            raise ValueError(item)
        registry[key] = status
    if set(registry) != set(names.values()):
        raise ValueError("Stale registry, refresh client_hits.py")
    sites = defaultdict(list)
    records = set()
    for row in lines("sites"):
        loc, record = row.split(" ", 1)
        if sources.get(loc) != record:
            raise ValueError(f"Stale {loc}, refresh client_hits.py")
        records.add(record)
        status, *keys = record.split()
        for key in keys:
            sites[key].append((status, loc, len(keys)))
    if records != set(lines("hits")):
        raise ValueError("Inconsistent hit and site inventories")
    # The trace records the receiver class even for inherited methods.
    def declaration(label):
        owner, method = label.rsplit(".", 1)
        while owner:
            key = names.get(f"{owner}.{method}")
            if key and registry[key] != "inherited":
                return key
            owner = parents.get(owner)
        raise ValueError(f"Unresolved dispatch: {label}")

    calls = defaultdict(set)
    for row in lines("links"):
        caller, receiver = row.split(" -> ")
        key = declaration(receiver)
        if registry[key] not in RUNTIME:
            raise ValueError(f"Unregistered receiver: {row}")
        calls[key].add("client" if caller == "client" else declaration(caller))
    return registry, sites, calls


def scan_sources():
    sources, locations = {}, defaultdict(list)
    for file in sorted((ROOT / "crates").glob("*/src/**/*.rs")):
        lines = file.read_text(encoding="utf8").splitlines()
        for i, line in enumerate(lines):
            if match := MARK.fullmatch(line):
                loc = f"{file.relative_to(ROOT).as_posix()}:{i+2}"
                sources[loc] = f"{match[1]} {match[2]}"
                fn = FUNCTION.match(lines[i+1])[1]
                for key in match[2].split():
                    locations[key].append((file.relative_to(ROOT / "crates").parts[0][8:],
                                           match[1], loc, fn))
    return sources, locations


def run():
    classes, methods = inventory()
    bases = {}
    edges = graph(classes, methods, parents=bases)
    parents = {k.split(".")[-1]: v.split(".")[-1] if v else None for k, v in bases.items()}
    if len(parents) != len(bases):
        raise ValueError("Ambiguous class names in dispatch trace")
    levels, cycles = tiers(edges)
    drafts = upper_drafts(levels)
    names = {".".join(k.split(".")[-2:]): k for k in methods}
    if len(names) != len(methods):
        raise ValueError("Ambiguous dispatch keys")
    air = air_reports(names, levels)
    mapped = mappings(methods)
    core = {k for k, rows in mapped.items() if any(s in CORE for s, _, _ in rows)}
    sources, locations = scan_sources()
    if set(locations) != set(methods):
        raise ValueError(f"Unmatched source inventory: {set(methods) ^ set(locations)}")
    normal, hits, calls = read_probe("", names, sources, parents)
    trial, exp_hits, exp_calls = read_probe("-draft", names, sources, parents)
    if any(normal[k] == "draft" or trial[k] != (
            "draft" if k in drafts and normal[k] not in RUNTIME else normal[k]) for k in methods):
        raise ValueError("Check upper-draft isolation and dispatch precedence")
    reverse = {k: set() for k in methods}
    for key, deps in edges.items():
        for dep in deps:
            reverse[dep].add(key)
    direct = {k for k, parents in calls.items() if "client" in parents}
    routes = paths(edges, direct)
    observed = {k: set() for k in methods}
    for k, parents in calls.items():
        for parent in parents - {"client"}:
            observed[parent].add(k)
    # The scoped frame driver bypasses lookup, but its children go through dispatch.
    frame = {"fe.World.step"} if any(status == "generated" for status, _, _ in hits.get("fe.World.step", [])) else set()
    trace_paths = paths(observed, direct | frame)
    if set(trace_paths) != set(calls) | frame:
        raise ValueError("Incomplete dispatch trace. Check nested calls and failed callers.")
    extra = sorted((src, dst) for src in methods for dst in observed[src] - edges[src])
    world = paths(edges, ["fe.World.step"])
    blocked = {k for k in methods if normal[k] not in RUNTIME}
    # Search backwards from missing registrations to find one nearest blocker per caller.
    nearest = paths(reverse, blocked)
    draft_blocked = {k for k in methods if trial[k] not in RUNTIME}
    trial_nearest = paths(reverse, draft_blocked)
    overlap, alternatives = set(), set()
    for k in methods:
        packages = {p for p, status, _, _ in locations[k] if status != "generated"}
        if packages & {"sim", "client"}:
            if "logic" in packages:
                overlap.add(k)
            if k in drafts:
                alternatives.add(k)

    def sites_for(key, observed):
        return ";".join(f"{s}{'*' if size > 1 else ''}@{loc}" for s, loc, size in observed.get(key, []))

    def action(k):
        if k in frame:
            return "frame", "Сверить фазы с AIR и проверить отложенные ветки кампании"
        if normal[k] == "inherited" and k not in drafts:
            return "ancestor", "Сравнить переопределение с методом предка и проверить диспетчеризацию"
        if k in overlap or k in alternatives:
            return "owner", "Сопоставить две реализации и закрепить одного владельца состояния"
        if k in calls:
            return "dispatch", "Проверить эффекты цепочки с AIR в игровом сценарии"
        if k in hits:
            return "site", "Уточнить исполненную ветку и проверить поля объекта"
        if k in drafts:
            return "draft", f"Сверить перевод уровня {levels[k]} с AIR до включения"
        if k in routes:
            return "route", "Добавить сценарий по пути AS3 и проверить фактический вызов"
        if k in blocked:
            return "external", "Проверить прямой Rust-вызов или необходимость адаптера Runtime"
        if k in world:
            return "world", "Подключить вызывающую фазу World.step и проверить условия вызова"
        if not reverse[k]:
            return "root", "Проверить конструкторы, обработчики событий и динамические вызовы"
        return "caller", "Проверить точку входа у вызывающего метода"

    def join(items):
        return ";".join(sorted(items))

    rows = ["\t".join(("method level as3_line implementation runtime runtime_draft called_by called_by_draft "
                      "sites sites_draft AIR report deps callers client_AS3_path world_AS3_path missing_direct "
                      "nearest_missing nearest_missing_draft dispatch_path cycle rust_sources group next").split())]
    for k in sorted(methods, key=lambda x: (levels[x], x)):
        group, next_step = action(k)
        status = "core" if k in core else "partial" if k in mapped else "-"
        if k in drafts:
            status = "draft" if status == "-" else status + "+draft"
        fields = [k, levels[k], methods[k], status, normal[k], trial[k],
                  join(calls.get(k, [])), join(exp_calls.get(k, [])),
                  sites_for(k, hits), sites_for(k, exp_hits), *air.get(k, ("-", "")),
                  join(edges[k]), join(reverse[k]), " > ".join(routes.get(k, [])),
                  " > ".join(world.get(k, [])), join(edges[k] & blocked),
                  " > ".join(reversed(nearest.get(k, []))),
                  " > ".join(reversed(trial_nearest.get(k, []))),
                  " > ".join(trace_paths.get(k, [])), cycles.get(k, ""),
                  join(f"{s}@{loc}" for _, s, loc, _ in locations[k]), group, next_step]
        rows.append("\t".join(map(str, fields)))
    report = ["# Аудит интеграции Remains", "",
              "[Все методы по механикам](method-audit.md) · [Все методы и пути (TSV)](integration-methods.tsv) · [Метрики переноса](metrics.md) · "
              "[Обычные вызовы](client-links.txt) · [Вызовы с черновиками](client-links-draft.txt)", "",
              f"Проверено {len(methods)} методов из {len(classes)} классов. В основном коде {len(core)}, "
              f"переводов верхних уровней {len(drafts)}. Из них уже в основном коде {len(set(drafts).intersection(core))}. По исходникам AS3 найдено {sum(map(len, edges.values()))} "
              f"направленных связей. В группах взаимных вызовов {len(cycles)} методов.", "",
              "## Две сборки", "",
              "Регистрация проверяется запросом по классу и имени без выполнения тела. "
              "Вызовы записаны отдельно на F1–F4, F7–F11 и G. Один метод учитывается один раз в столбце.", "",
              "| Конфигурация | Собственная запись | Только предок | Без записи | Успешный dispatch | Основная аннотация | Частичная | Черновик |",
              "|---|---:|---:|---:|---:|---:|---:|---:|"]
    for title, registry, trace, seen in [("Обычная", normal, calls, hits),
                                         ("upper-draft", trial, exp_calls, exp_hits)]:
        def count(statuses):
            return sum(any(s in statuses for s, _, _ in sites) for sites in seen.values())
        report.append(f"| {title} | {sum(s in RUNTIME for s in registry.values())} | "
                      f"{list(registry.values()).count('inherited')} | {list(registry.values()).count('-')} | "
                      f"{len(trace)} | {count(CORE)} | {count({'partial'})} | {count({'generated'})} |")
    frames = [(DOC / f"client-frames{suffix}.txt").read_text(encoding="utf8").splitlines()
              for suffix in ("", "-draft")]
    if not frames[0] or frames[0] != frames[1]:
        raise ValueError("Check differences between frame traces")
    ticks = sum(int(s.split()[1]) for s in frames[0])
    report += ["", f"Число проверенных тиков в каждой сборке — {ticks}. В тестовых комнатах без паузы на один "
               "шаг физики приходится одна последовательность Ctr.step → Snd.step → UnitPlayer.setSpeeds → Sats.step2 → Camera.calc → "
               "GUI.setCelObj → PipBuck.step. Это наблюдаемые вызовы внутри World.step, включая "
               "вызов setSpeeds из адаптера Land и setCelObj из частичного GUI.step. "
               "[Обычные сцены](client-frames.txt) · [Сцены upper-draft](client-frames-draft.txt)"]
    missing_core = core & blocked
    inherited = sorted(k for k in missing_core if normal[k] == "inherited")
    save_fields = {"fe.loc.Area.save": "enabled", "fe.loc.Bonus.save": "sost"}
    air_counts = Counter(kind for kind, _ in air.values())
    report += ["", f"Основных методов без собственной записи в таблице Runtime — {len(missing_core)}. "
               f"Из них поиск переходит в базовый класс в {len(inherited)} случаях. "
               "Отсутствие записи не исключает "
               "прямой реализации на Rust или обработки в host.rs (например, Tile.Tile и Tile.updVisi).",
               "", f"Опубликовано {len(air)} строк AIR. Значения, поля или класс объекта — {air_counts['sample']}, "
               f"отдельный null — {air_counts['null']}, undefined — {air_counts['undefined']}, "
               f"пустое тело — {air_counts['empty']}. Это прежние индивидуальные сценарии, "
               "без оценки покрытия веток. Проверки уровня 0 и игровые записи вне матриц сюда не входят.", "",
               "## Точки входа", "",
               f"Из клиента через Runtime наблюдалось {len(direct)} прямых точек входа. "
               f"От них в графе AS3 достижимы {len(routes)} методов, включая сами точки входа. "
               f"От World.step — {len(world)}. Прямые вызовы Rust, super, события и динамические ссылки "
               "могут идти другими путями. Граф учитывает типы, видимые в экспорте, и не доказывает вызов в Rust.", "",
               "| Получатель | Обычная сборка, вызывающие методы | upper-draft |",
               "|---|---|---|"]
    for k in sorted(set(calls) | set(exp_calls)):
        report.append(f"| {k} | {join(calls.get(k, [])) or '—'} | {join(exp_calls.get(k, [])) or '—'} |")
    report += ["", "Пары вызовов, отсутствующие в статическом графе AS3 — "
               + (", ".join(f"{a} → {b}" for a, b in extra) or "нет") + ". "
               "Вызов GUI.setCelObj идёт через адаптер GUI.step. UnitPlayer.setSpeeds вызывается в адаптере Land.step перед симуляцией. В Weapon.avail обращение к pers идёт через приведение owner к UnitPlayer. "
               "Такие конструкции не учитываются в исходной иерархии. "
               "Статические кандидаты без успешного dispatch в этих сценах — "
               + (", ".join(sorted(set(routes) - set(calls))) or "нет") + "."]
    report += ["", "## Жизненный цикл", "",
               "В [GameSession](../crates/remains-client/src/session.rs) вызов [World.step](../crates/remains-logic/src/lifecycle.rs) "
               "идёт напрямую через адаптер. Он не является вызовом через lookup. "
               f"Вход в перевод в основной сборке — {'да' if frame else 'нет'}. "
               "Вложенные вызовы через Runtime учитываются в таблице выше. "
               "Наличие записи конструктора не подтверждает его выполнение. "
               "В таблице учтены прямые зависимости AS3 без собственной записи в обычной сборке. "
               "После включения черновиков остаётся проверить исходные поля, адаптеры Flash и события.", "",
               "| Точка | Прямых зависимостей | Без своей записи | Из них остаётся с upper-draft |",
               "|---|---:|---|---|"]
    for name in ["World.World", "World.step", "Land.Land", "Location.Location", "UnitPlayer.UnitPlayer",
                 "Pers.Pers", "Invent.Invent", "Camera.Camera", "GUI.GUI", "PipBuck.PipBuck", "Land.step"]:
        key = names[name]
        gap = edges[key] & blocked
        remaining = {k for k in gap if trial[k] not in RUNTIME}
        report.append(f"| {name} | {len(edges[key])} | {join(gap).replace(';', ', ') or '—'} | "
                      f"{join(remaining).replace(';', ', ') or '—'} |")
    gaps = set(world) & draft_blocked
    report += ["", f"На графе от World.step даже с черновиками остаётся {len(gaps)} методов без "
               "собственной записи. Для каждого показан один из кратчайших путей. "
               "Это кандидаты для проверки при достижении ветки, а не обязательные ошибки запуска. "
               "Реальный получатель у виртуального вызова может быть подклассом.", "",
               "| Зависимость | Путь от World.step |", "|---|---|"]
    for k in sorted(gaps, key=lambda x: (len(world[x]), x)):
        report.append(f"| {k} | {' → '.join(world[k][1:])} |")
    report += ["", "### Методы уровней 0–5 без собственной записи", "",
               "Сначала проверить обход через host или прямую функцию Rust. "
               "Для вызовов через Runtime проверить состояние после вызова, особенно при наследовании.", "",
               "| Класс | Методы | Результат lookup |", "|---|---|---|"]
    for cls in sorted(classes):
        for status in ("inherited", "-"):
            group = [k.rsplit('.', 1)[1] for k in sorted(missing_core)
                     if k.rsplit('.', 1)[0] == cls and normal[k] == status]
            if group:
                report.append(f"| {cls} | {', '.join(group)} | {status} |")
    for k in inherited:
        if k in save_fields:
            report += ["", f"**{k}**. В [remains-data](../crates/remains-data/src/classes/objects.rs) "
                       f"сохраняется поле `{save_fields[k]}`. При вызове через Runtime выбирается "
                       "[Obj.save](../crates/remains-logic/src/native/base.rs#L126), возвращающий null. "
                       "Вывод основан на реестре и коде обработчика. Проверить возврат объекта с этим "
                       "полем через Runtime.call до подключения сохранений."]
    report += ["", "## Пересечения ответственности", "",
               f"Общая AS3-метка обнаружена у {len(overlap)} методов клиента или симуляции с основной "
               f"логикой. Ещё {len(alternatives)} пересекаются с черновиками. "
               "Это список для ревизии. Он не означает, что обе версии выполняются за один тик. "
               "Эталонные переводы уровней 1–5 исключены.", "",
               "| Метод | Клиент или симуляция | Логика | Какой код наблюдался |", "|---|---|---|---|"]
    for k in sorted(overlap | alternatives):
        groups = [[], []]
        for package, status, loc, fn in locations[k]:
            if package not in ('client', 'sim', 'logic') or status == "generated" and k not in drafts:
                continue
            path, line = loc.split(":")
            groups[package == "logic"].append(f"[{package}::{fn}](../{path}#L{line})")
        observed = {loc.split('/')[1][8:] for _, loc, _ in hits.get(k, [])}
        report.append(f"| {k} | {', '.join(groups[0])} | {', '.join(groups[1])} | {join(observed) or '—'} |")
    report += ["", "### Порядок устранения", "",
               "1. В GameSession.tick оставить один вызов физики на тик. При подключении Land.step "
               "сравнить X, Y, scX, scY, опору и состояние воды до и после sync_motion. "
               "Повторный шаг игрока или ящиков приведёт к двойному перемещению.",
               "2. [Camera.calc и setLoc](level-6-results.md) работают через Runtime. "
               "При подключении ввода проверить наведение мышью и преобразование координат.",
               "3. В [inventory.rs](../crates/remains-client/src/inventory.rs) работают адаптеры calcMass и "
               "calcWeaponMass. [Сверка с AIR](integration-results.md) охватывает r32 и p32. Повторить "
               "её после подключения Pers.invMassParam, Invent.take и Weapon.create.",
               "4. Для освещения сравнить сетки sim и logic на одной комнате. Для анимации сверить "
               "кадр и позицию на одинаковом тике. Отдельно проверить GUI с деревом из SWF.", "",
               "## Как читать таблицу методов", "",
               "- implementation показывает основной код, частичную реализацию и черновик. "
               "runtime и runtime_draft содержат источник регистрации. inherited означает выбор предка, "
               "прочерк означает отсутствие записи в lookup.",
               "- called_by перечисляет подтверждённые успешные вызовы через dispatch. sites содержит "
               "точные места входа в функции. Звёздочка означает общую аннотацию нескольких методов. "
               "Пустая ячейка означает отсутствие наблюдения. Суффикс _draft обозначает отдельный прогон.",
               "- deps и callers содержат исходящие и входящие связи AS3. client_AS3_path и world_AS3_path "
               "показывают по одному кратчайшему пути. missing_direct и nearest_missing относятся к реестру "
               "обычной сборки, nearest_missing_draft относится к экспериментальной. Путь из одного имени "
               "указывает на отсутствие записи у самого метода. dispatch_path собирается из наблюдавшихся "
               "пар вызовов за все сцены, включая отдельный корень World.step. Путь не гарантирует "
               "выполнения всей цепочки за один тик.",
               "- cycle обозначает группу взаимных вызовов. rust_sources содержит аннотированные реализации "
               "и эталоны. AIR и report указывают тип наблюдения и строку отчёта. group и next дают первое "
               "действие по приоритету, остальные признаки сохраняются независимо.", "",
               "## Повторная проверка", "",
               "Выполнять последовательно из корня проекта после изменений кода или экспорта.", "",
               "```powershell", "python tools/client_hits.py C:\\Remains", "python tools/client_hits.py C:\\Remains --draft",
               "python tools/porting_map.py", "python tools/integration_audit.py", "python tools/integration_audit.py --check",
               "```", ""]
    return {"integration-methods.tsv": "\n".join(rows)+"\n", "integration-audit.md": "\n".join(report)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    for name, text in run().items():
        file = DOC / name
        if args.check:
            if not file.exists() or file.read_text(encoding="utf8") != text:
                raise SystemExit(f"Stale {name}, run python tools/integration_audit.py")
        else:
            file.write_bytes(text.encode())
