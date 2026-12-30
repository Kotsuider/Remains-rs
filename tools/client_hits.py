"""Record annotated Rust function entries during a real client smoke run."""
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from porting_map import FUNCTION, MARK, ROOT, inventory


def instrument(path, work):
    lines = path.read_text(encoding="utf8").splitlines(keepends=True)
    changed = False
    for i, line in enumerate(lines):
        mark = MARK.fullmatch(line.rstrip())
        if not mark:
            continue
        if not FUNCTION.match(lines[i+1]):
            raise ValueError(f"{path}:{i+1}: missing function")
        j = i + 1
        while "{" not in lines[j]:
            j += 1
        # A local Once is per function, including functions in separate modules.
        msg = f"HIT {path.relative_to(work).as_posix()}:{i+2} {mark[1]} {mark[2]}"
        probe = 'static HIT: std::sync::Once = std::sync::Once::new(); HIT.call_once(|| eprintln!("' + msg + '"));'
        lines[j] = lines[j].replace("{", "{" + probe, 1)
        changed = True
    if changed:
        path.write_bytes("".join(lines).encode())


def trace_dispatch(path, keys):
    """Observe resolved Runtime calls in the temporary build only."""
    source = path.read_text(encoding="utf8")
    site = "return f(self, receiver, args);"
    if source.count(site) != 1:
        raise ValueError("Runtime dispatch changed, update the call probe")
    path.with_name("audit-keys.txt").write_text("\n".join(sorted(keys)), encoding="utf8")
    probe = """
        static REGISTRY: std::sync::Once = std::sync::Once::new();
        REGISTRY.call_once(|| {
            for key in include_str!("audit-keys.txt").lines() {
                let (owner, method) = key.rsplit_once('.').unwrap();
                let owner = owner.rsplit('.').next().unwrap();
                let kind = if native::lookup(owner, method).is_some() { "native" }
                    else if generated::lookup(owner, method).is_some() { "generated" }
                    else if lookup(owner, method).is_some() { "inherited" }
                    else { "-" };
                #[cfg(feature = "upper-draft")]
                let kind = if upper::lookup(owner, method).is_some() && matches!(kind, "inherited" | "-") {
                    "draft"
                } else {kind};
                eprintln!("REG {key} {kind}");
            }
        });
        let callee = format!("{class}.{name}");
        let caller = CALLER.replace(callee.clone());
        let result = f(self, receiver, args);
        CALLER.set(caller.clone());
        if result.is_ok() || matches!(result, Err(Flow::Return(_))) {
            eprintln!("LINK {caller} -> {callee}");
        }
        return result;
    """
    source += '\nthread_local! { static CALLER: RefCell<String> = RefCell::new("client".into()); }\n'
    path.write_bytes(source.replace(site, probe).encode())
    # The translated frame is called with a scoped adapter, not via dispatch.
    frame = path.with_name("lifecycle.rs")
    source = frame.read_text(encoding="utf8")
    call = "self.call_frame(|| translated::World_step(&frame, world, &[]))?"
    if source.count(call) != 1:
        raise ValueError("World.step entry changed")
    wrapped = ('let caller = crate::CALLER.replace("World.step".into()); '
               f'let outcome = {call[:-1]}; crate::CALLER.set(caller); outcome?')
    frame.write_bytes(source.replace(call, wrapped).encode())


def check_frames(log):
    """Validate unpaused test rooms against the simulation tick count, scene by scene."""
    expected = ["Ctr.step", "Snd.step", "UnitPlayer.setSpeeds", "Sats.step2", "Camera.calc", "GUI.setCelObj", "PipBuck.step"]
    calls = []
    frames = []
    for line in log.splitlines():
        if line.startswith("LINK World.step -> "):
            calls.append(line.split(" -> ")[1])
        elif match := re.match(r"OK (F\d+|G) / .*?, (\d+) ticks,", line):
            ticks = int(match[2])
            # Only F1 crosses into another room, once during the land phase.
            if match[1] == "F1":
                if calls.count("Camera.setLoc") != 1 or calls.index("Camera.setLoc") % len(expected) != 3:
                    raise ValueError("F1: expected one camera rebind after UnitPlayer.setSpeeds")
                calls.remove("Camera.setLoc")
            if ticks < 1 or calls != expected * ticks:
                raise ValueError(f"{match[1]}: inconsistent frame phases for {ticks} physics ticks")
            frames.append(f"{match[1]} {ticks}")
            calls.clear()
    if calls or [r.split()[0] for r in frames] != "F1 F2 F3 F4 F7 F8 F9 F10 F11 G".split():
        raise ValueError("Incomplete World.step trace")
    return frames


def capture(game, draft=False):
    suffix = "-draft" if draft else ""
    keys = inventory()[1]
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target) as folder:
        work = Path(folder)
        for name in ("Cargo.toml", "Cargo.lock"):
            shutil.copyfile(ROOT / name, work / name)
        shutil.copytree(ROOT / "crates", work / "crates")
        for path in (work / "crates").glob("*/src/**/*.rs"):
            instrument(path, work)
        trace_dispatch(work / "crates/remains-logic/src/lib.rs", keys)
        manifest = work / "crates/remains-client/Cargo.toml"
        manifest.write_bytes(manifest.read_bytes().replace(b'"RemainsRust"', b'"IntegrationProbe"'))
        subprocess.run(["cargo", "build", "--release", "--locked", "-p", "remains-client",
                        "--target-dir", target, "--config", "profile.release.package.remains-logic.opt-level=0",
                        *(["--features", "remains-logic/upper-draft"] if draft else [])],
                       cwd=work, check=True)
        exe = target / "release" / ("IntegrationProbe.exe" if os.name == "nt" else "IntegrationProbe")
        run = subprocess.run([exe, "--game-dir", game, "--smoke-test"], cwd=work,
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=180,
                             creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        (target / f"integration{suffix}.log").write_bytes(run.stdout)
        run.check_returncode()
        write_reports(run.stdout.decode("utf8", errors="replace"), keys, suffix)


def write_reports(log, keys, suffix):
    scenes = check_frames(log)
    log = log.replace("\r", "")
    registry = re.findall(r"^REG (.+)$", log, re.M)
    if len(registry) != len(keys) or {r.split()[0] for r in registry} != set(keys):
        raise ValueError("Incomplete dispatch inventory")
    sites = sorted(set(re.findall(r"^HIT (.+)$", log, re.M)))
    hits = sorted({row.split(" ", 1)[1] for row in sites})
    if not hits:
        raise ValueError("No function entries recorded")
    links = sorted(set(re.findall(r"^LINK (.+)$", log.replace("\r", ""), re.M)))
    if not links:
        raise ValueError("No Runtime calls recorded")
    for name, rows in [("links", links), ("hits", hits), ("sites", sites),
                       ("registry", registry), ("frames", scenes)]:
        (ROOT / f"Docs/client-{name}{suffix}.txt").write_bytes(("\n".join(rows)+"\n").encode())
    print(len(hits), "distinct annotation records across", len(scenes), "scenes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game", type=Path)
    parser.add_argument("--draft", action="store_true", help="probe upper-draft separately")
    args = parser.parse_args()
    capture(args.game.resolve(strict=True), args.draft)
