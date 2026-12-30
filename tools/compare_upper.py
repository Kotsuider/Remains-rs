"""Compare generated AS3 methods with the local Antigravity reference commit."""

import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
UPPER = Path("crates/remains-logic/src/upper")
REFERENCE = "ea28469"
METHOD = re.compile(r"^// @as3 generated (\S+) .*?^}", re.M | re.S)


def methods(reference):
    result = {}
    for level in range(6, 28):
        path = UPPER / f"level_{level:02}.rs"
        if reference:
            src = subprocess.check_output(
                ["git", "show", f"{REFERENCE}:{path.as_posix()}"], cwd=ROOT
            ).decode("utf-8")
        else:
            src = (ROOT / path).read_text(encoding="utf-8")
        found = list(METHOD.finditer(src))
        if not found or len(found) != src.count("// @as3 generated "):
            raise ValueError(f"unrecognized method layout in {path}")
        for match in found:
            name = match[1]
            if name in result:
                raise ValueError(f"duplicate method {name}")
            result[name] = (level, match[0].splitlines())
    return result


def normalized(lines):
    """Compare generator templates only. Never write the normalized tokens as Rust."""
    tokens = re.findall(r'"(?:[^"\\]|\\.)*"|\w+|[^\s]', "\n".join(lines))
    # Ignore trailing argument commas and formatting, including unformatted deep loops.
    tokens = [t for i, t in enumerate(tokens) if t != "," or tokens[i+1] not in (")", "]")]

    def close(start):
        depth = 1
        for pos in range(start + 1, len(tokens)):
            depth += (tokens[pos] == "{") - (tokens[pos] == "}")
            if depth == 0:
                return pos
        raise ValueError("unbalanced generated loop")

    prefix = "let mut first_iteration = true ; loop { if ! first_iteration {".split()
    guard = "first_iteration = false ; if ! c . truth (".split()
    for i in reversed(range(len(tokens))):
        if tokens[i:i+len(prefix)] != prefix:
            continue
        step_start = i + len(prefix)
        step_end = close(step_start - 1)
        if tokens[step_end+1:step_end+1+len(guard)] != guard:
            continue
        condition = step_end + 1 + guard.index("c")
        check = tokens.index("{", condition)
        end = close(i + prefix.index("{"))
        if tokens[check:check+4] != ["{", "break", ";", "}"]:
            continue
        body = tokens[check+4:end]
        if "continue" in body:
            continue
        tokens[i:end] = ["while"] + tokens[condition:check+1] + body + tokens[step_start:step_end]
    return tokens


def report():
    original, local = methods(True), methods(False)
    if original.keys() != local.keys():
        raise ValueError(f"unmatched methods: {sorted(original.keys() ^ local.keys())}")
    changes = []
    for name, (level, before) in original.items():
        new_level, after = local[name]
        if level != new_level:
            raise ValueError(f"changed level for {name}")
        if before == after:
            continue
        loops = normalized(before) == normalized(after)
        changes.append((level, name, loops))
    print(f"{REFERENCE}: {len(original)} methods, {len(original)-len(changes)} identical,"
          f" {len(changes)} different, {sum(row[2] for row in changes)} match after loop and layout normalization")
    for level, name, loops in changes:
        print(f"{level:02}\t{name}\t{'normalized' if loops else 'other'}")


if __name__ == "__main__":
    report()
