"""Build the offline mechanics index from local AS3, Rust and reviewed Markdown."""
import argparse
import csv
import json
import re
from collections import Counter, defaultdict
from pathlib import Path
from xml.etree import ElementTree as ET
from xml.parsers import expat

ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / "Docs"
AS = ROOT / "extracted/pfe/scripts/fe"
OUTPUT = DOC / "mechanics-data.js"


def read(path):
    return path.read_text(encoding="utf-8-sig")


def xml_data():
    raw = read(AS / "AllData.as")
    start = raw.index("<all>")
    xml = raw[start:raw.index("</all>") + 6]
    parser = expat.ParserCreate()
    lines = []
    parser.StartElementHandler = lambda *_: lines.append(
        parser.CurrentLineNumber + offset)
    offset = raw.count("\n", 0, start)
    parser.Parse(xml, True)
    root = ET.fromstring(xml)
    return root, dict(zip(root.iter(), lines, strict=True))


def as_sources():
    methods, classes = {}, {}
    strings = defaultdict(set)
    fields = defaultdict(set)
    for path in sorted(AS.rglob("*.as"), key=lambda p: p.as_posix()):
        source = read(path)
        cls = path.stem
        parent = re.search(r"\bclass\s+\w+\s+extends\s+(\w+)", source)
        classes[cls] = parent[1] if parent else ""
        method = None
        for line, text in enumerate(source.splitlines(), 1):
            match = re.match(r"\s*(?:\w+\s+)*function\s+(?:(?:get|set)\s+)?(\w+)\s*\(", text)
            if match:
                method = cls + "." + match[1]
                methods[method] = f"{path.relative_to(ROOT).as_posix()}:{line}"
            if method:
                for key in re.findall(r'"(\w+)"', text.split("//")[0]):
                    strings[key].add(method)
                for key in re.findall(r'\.(\w+)\b|\["(\w+)"\]', text.split("//")[0]):
                    fields[key[0] or key[1]].add(method)
    return methods, classes, fields, strings


def rust_sources():
    functions = defaultdict(list)
    reads = defaultdict(set)
    for package in ("client", "sim", "game", "import"):
        base = ROOT / "crates" / ("remains-" + package) / "src"
        for path in sorted(base.rglob("*.rs"), key=lambda p: p.as_posix()):
            name = path.relative_to(base).with_suffix("").as_posix()
            prefix = "" if package == "client" else package + "/"
            fn = None
            for line, text in enumerate(read(path).splitlines(), 1):
                match = re.search(r"\bfn\s+(\w+)\b", text.split("//")[0])
                if match:
                    fn = prefix + name + "." + match[1]
                    functions[fn].append(f"{path.relative_to(ROOT).as_posix()}:{line}")
                if fn and not text.lstrip().startswith("//"):
                    for key in re.findall(r'"(\w+)"', text):
                        reads[key].add(fn)
    return functions, reads


def build():
    methods, classes, fields, strings = as_sources()
    funcs, literals = rust_sources()
    rows = []
    errors = []

    def add(kind, key, title, **values):
        rows.append(dict(kind=kind, id=key, title=title,
                         **{k: v for k, v in values.items() if v and v != "—"}))

    def rust_links(names):
        links = {}
        for name in names:
            if name not in funcs:
                errors.append("Rust: " + name)
            links[name] = funcs[name]
        return links

    graph = {}
    for line in read(DOC / "mechanics.md").splitlines():
        if not re.match(r"^\| [A-Z]+ \|", line):
            continue
        key, title, deps, desc, original, rust, state, gap, test = (
            v.strip() for v in line.strip("|").split("|"))
        graph[key] = [] if deps == "—" else deps.split()
        tests = [fn for fn in funcs if fn.endswith("." + test)]
        if test != "—" and not tests:
            errors.append("Test: " + test)
        errors.extend("AS3: " + m for m in original.split() if m not in methods)
        add("Цепочки", key, title, state=state, inputs=graph[key], description=desc,
            as3=original.split(), rust=rust_links(rust.split()), gap=gap, tests=rust_links(tests))
    for row in rows:
        row["outputs"] = [k for k, deps in graph.items() if row["id"] in deps]
        errors.extend("Edge: " + d for d in row.get("inputs", []) if d not in graph)

    root, lines = xml_data()
    providers = defaultdict(list)
    unlocks = defaultdict(list)
    for perk in root.findall("perk"):
        for req in perk.findall("req"):
            for skill in (["smallguns", "energy"] if req.get("id") == "guns" else [req.get("id")]):
                unlocks[skill].append("perk:" + perk.get("id"))
    # Manually reviewed consumers. A string in a test or tooltip is not enough.
    uses = {
        "skill:lockpick": "interaction/adapter.interaction_skills",
        "skill:science": "interaction/adapter.interaction_skills",
        "skill:knowl": "progression.train", "skill:attack": "progression.train",
        "skill:defense": "progression.train",
        "skill:tele": "session/tick.step_world powers.toggle_grab powers.step_powers combat.tick_combat",
        "skill:magic": "powers.cast", "skill:barter": "commerce.offers",
        "skill:smallguns": "combat.fire", "perk:pistol": "powers.shot_cost",
        "perk:levitation": "session/tick.step_world", "perk:selflevit": "session/tick.step_world",
        "perk:telethrow": "powers.throw_held", "perk:warlock": "powers.cast",
        "perk:infiltrator": "interaction/adapter.interaction_tools",
        "perk:coolhacker": "interaction/adapter.interaction_tools",
    }
    names = {"skill": "Навыки", "perk": "Перки", "eff": "Эффекты", "item": "Предметы",
             "armor": "Броня", "weapon": "Оружие", "unit": "Варианты", "part": "Частицы"}
    for node in root:
        if node.tag not in names:
            continue
        key = node.get("id", "")
        if not key:
            continue
        props = {k: v for k, v in node.attrib.items() if k != "id"}
        changes = [sk.attrib for sk in node.findall("sk")]
        for sk in changes:
            field = {"weap": "weaponSkills", "res": "vulner"}.get(sk.get("tip"), sk["id"])
            providers[field].append(node.tag + ":" + key)
        uid = node.tag + ":" + key
        spell = node.tag == "item" and node.get("tip") == "spell"
        add("Заклинания" if spell else names[node.tag], uid, key,
            as3=["Spell.cast_" + key.removeprefix("sp_")] if spell else [],
            chains=["SPELL"] if spell else [],
            literals=sorted(strings[key]) if node.tag in ("perk", "skill", "eff", "part") else [],
            unlocks=unlocks[key] if node.tag == "skill" else [],
            rust=rust_links(uses.get(uid, "").split()),
            source=f"extracted/pfe/scripts/fe/AllData.as:{lines[node]}",
            params=props, requirements=[req.attrib for req in node.findall("req")],
            changes=changes, removes=[d.get("id") for d in node.findall("del")],
            weapons=[w.attrib for w in node.findall("w")] if node.tag == "unit" else [],
            mentions=rust_links(sorted(literals[key])) if node.tag in ("perk", "skill", "eff") else {})
    for field, sources in sorted(providers.items()):
        add("Параметры", "field:" + field, field, providers=sources,
            as3=sorted(fields[field]), mentions=rust_links(sorted(literals[field])))

    placement = read(ROOT / "crates/remains-import/src/enemies.rs")
    match = placement.split("let variant = match kind {")[1].split("_ => return Ok(None)")[0]
    accepted = set()
    for arm in match.splitlines():
        if arm.startswith('        "'):
            accepted.update(re.findall(r'"(\w+)"', arm.split("=>")[0]))
    if not {"rat", "raider", "alicorn"} <= accepted:
        errors.append("Check enemies::placement parser")
    for cls, parent in classes.items():
        if not (cls.startswith("Unit") or cls == "Mine"):
            continue
        objects = [n for n in root.findall("obj") if n.get("cl") == cls]
        ok = [n.get("id") for n in objects if n.get("id") in accepted]
        missing = [n.get("id") for n in objects if n.get("id") not in accepted]
        bases = {n.get("cid", n.get("id")) for n in objects}
        variants = [r for r in rows if r["kind"] == "Варианты" and
                    (r["title"] in bases or r.get("params", {}).get("parent") in bases)]
        for variant in variants:
            variant.setdefault("classes", []).append("class:" + cls)
        add("Классы", "class:" + cls, cls, parent=parent,
            variants=[r["id"] for r in variants],
            objects=[f"{n.get('id')} · {n.get('n', '')} · L{lines[n]}" for n in objects],
            placement=ok, skipped=missing, as3=[m for m in methods if m.startswith(cls + ".")],
            chains=[r["id"] for r in rows if r["kind"] == "Цепочки"
                    and any(m.startswith(cls + ".") for m in r["as3"])])

    with (DOC / "method-audit.tsv").open(encoding="utf-8-sig") as file:
        audit = {r["method"]: r for r in csv.DictReader(file, delimiter="\t")}
    extra = ROOT / "extracted/pfe/scripts/visualPlayer.as"
    if extra.exists():
        line = next(i for i, t in enumerate(read(extra).splitlines(), 1) if "function visualPlayer(" in t)
        methods["visualPlayer.visualPlayer"] = f"{extra.relative_to(ROOT).as_posix()}:{line}"
    for name, location in sorted(methods.items()):
        package = location.split("scripts/")[1].split(".as:")[0].replace("/", ".")
        record = audit.get(package + "." + name.split(".")[-1], {})
        evidence = {k: record[k] for k in ("translated", "typed_fragment", "client_call",
                    "trace", "AIR", "client_source", "rust_sources") if record.get(k) not in (None, "", "-")}
        add("Методы", name, name, source=location, audit=evidence,
            callers=[".".join(d.split(".")[-2:]) for d in record.get("callers", "").split(";") if d],
            calls=[".".join(d.split(".")[-2:]) for d in record.get("deps", "").split(";") if d],
            chains=[k["id"] for k in rows[:len(graph)] if name in k["as3"]])
    counts = Counter(r["kind"] for r in rows)
    keys = {r["id"] for r in rows}
    for row in rows:
        for attr in ("as3", "chains", "calls", "callers", "providers", "unlocks",
                     "literals", "classes", "variants"):
            errors.extend(f"{row['id']} -> {target}" for target in row.get(attr, []) if target not in keys)
    if sum("audit" in row for row in rows) != len(audit):
        errors.append("Not all audited methods have a local source")
    print(dict(counts))
    duplicate = [k for k, n in Counter(r["id"] for r in rows).items() if n > 1]
    if duplicate:
        errors.append("Duplicate IDs: " + str(duplicate))
    if errors:
        raise SystemExit("\n".join(errors))
    return "const mechanics = [\n" + "".join(json.dumps(r, ensure_ascii=False,
            separators=(",", ":")) + ",\n" for r in rows) + "];\n"


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("--check", action="store_true")
    args = cli.parse_args()
    content = build()
    if args.check:
        if not OUTPUT.exists() or read(OUTPUT) != content:
            raise SystemExit("Stale mechanics-data.js")
    else:
        OUTPUT.write_text(content, encoding="utf-8", newline="\n")
