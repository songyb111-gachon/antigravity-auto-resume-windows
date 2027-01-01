"""Run after cargo build -j 3 -p aar-bin -p aar-host, from rust, with python -B."""
import difflib
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
RUST = HERE.parents[2]
ROOT = RUST.parent
DEBUG = RUST / "target/debug"
SCRATCH = RUST / "target/scratch"
SLUG = "antigravity-auto-resume"
EXE = SLUG + ".exe"
PRODUCT = "ANTIGRAVITY_AUTO_RESUME_HOME"
DESKTOP = "ANTIGRAVITY_HOME"
AGY = "ANTIGRAVITY_AUTO_RESUME_AGY_EXE"
MARK = ".owned-by-" + SLUG
FIXTURE = RUST / "fixtures/published/v0.1.4"
REFERENCE = HERE / "reference.py"


def environment(root):
    env = {key: os.environ[key] for key in ("SYSTEMROOT", "WINDIR") if key in os.environ}
    for key in ("USERPROFILE HOME APPDATA LOCALAPPDATA TEMP TMP CODEX_HOME GEMINI_HOME "
                "ANTIGRAVITY_HOME ANTIGRAVITY_AUTO_RESUME_HOME PATH").split():
        path = root / key
        path.mkdir()
        env[key] = str(path)
    env.update(PYTHONPATH=os.pathsep.join(str(ROOT / p) for p in ("src", "advanced/src")),
               PYTHONUTF8="1", PYTHONNOUSERSITE="1", ANTIGRAVITY_AUTO_RESUME_LANG="en")
    env[AGY] = str(root / "missing.exe")
    for name in "POWER ENGINE IPC TOAST PROCESSES SECRETS NETWORK LAUNCH".split():
        env["AAR_NO_REAL_" + name] = "1"
    env["AAR_NO_REAL_REGISTRY"] = str(root / "hives")
    return env


def child(cmd, root, env, data=b""):
    assert root.is_relative_to(SCRATCH) and root.resolve() == root
    assert all(Path(env[key]).is_relative_to(root) for key in (PRODUCT, DESKTOP, "USERPROFILE", AGY))
    assert not Path(env[AGY]).exists()
    # run kills and waits on its own process handle on timeout.
    return subprocess.run(cmd, cwd=root, env=env, input=data, capture_output=True,
                          timeout=90, creationflags=subprocess.CREATE_NO_WINDOW)


def installation(home):
    core = home / "app/bin" / EXE
    core.parent.mkdir(parents=True)
    shutil.copyfile(DEBUG / EXE, core)
    app = home / "app"
    (app / "plugin").mkdir()
    (app / "plugin/plugin.json").write_bytes(b'{"version":"0.1.4"}')
    data = Path("src/antigravity_auto_resume/data")
    shutil.copytree(ROOT / data, app / data)
    return core


def scene(root, command, env):
    home = Path(env[PRODUCT])
    desktop = Path(env[DESKTOP])
    args = []
    if command in ("status", "run"):
        home = root / "product override"
        desktop = root / "desktop override"
        desktop.mkdir()
        args.extend(["--home", str(home), "--antigravity-home", str(desktop)])
    if command in ("pending", "status"):
        config = home / "config"
        config.mkdir(parents=True)
        shutil.copyfile(FIXTURE / "home-config" / MARK, config / MARK)
        db = sqlite3.connect(config / "state.sqlite")
        db.executescript((FIXTURE / "home-config/state.sql").read_text("utf8").replace("-- PRAGMA ", "PRAGMA "))
        db.close()
    if command == "logs":
        (home / "logs").mkdir()
        (home / "logs/auto-resume.log").write_bytes(b"old\r\nread this line\r\n")
    if command in ("compat", "compat-json"):
        fake = root / "named.exe"
        fake.write_bytes(b"not an executable")
        args += ["--agy-exe", str(fake)]
    options = {"activate": ["invalid:"], "diagnostics": ["--out", str(home / "report.json")],
               "run": ["--once"], "pending": ["--json"], "logs": ["-n", "1"]}
    if command == "compat-json":
        return home, desktop, [*args, "compat", "--json"]
    if command == "doctor":
        return home, desktop, [command]
    return home, desktop, [*args, "--quiet", command, *options.get(command, [])]


def clean(text, root):
    text = text.replace(str(root), "<root>").replace("\r\n", "\n")
    return text


def observe(folder, command, native):
    root = folder / ("rust" if native else "python")
    root.mkdir()
    env = environment(root)
    home, desktop, args = scene(root, command, env)
    cmd = [installation(home)] if native else [sys.executable, "-B", REFERENCE]
    result = child([*cmd, *args], root, env)
    out, err = (clean(stream.decode("utf8"), root) for stream in (result.stdout, result.stderr))
    assert not (Path(env["USERPROFILE"]) / ("." + SLUG)).exists()
    if home != Path(env[PRODUCT]):
        assert not list(Path(env[PRODUCT]).iterdir())
    files = sorted(p.relative_to(home).as_posix() for p in home.rglob("*")
                   if p.is_file() and not p.is_relative_to(home / "app"))
    if command in ("status", "doctor", "compat"):
        assert clean(str(desktop), root) in out, (command, out[:500], err[-500:])
    if command in ("enable", "disable", "run"):
        assert "config/state.sqlite" in files, (command, files, err[-500:])
    if command == "compat-json":
        view = json.loads(result.stdout)
        assert view["home"] == str(desktop) and view["agy_found"] is True
        out = clean(json.dumps(view, sort_keys=True).replace("\\\\", "\\"), root)
    if command == "diagnostics":
        assert "report.json" in files, (command, files, err[-500:])
        report = json.loads((home / "report.json").read_bytes())
        assert report["format"] == "antigravity-auto-resume-diagnostics/1"
        assert report["product"]["version"] == "0.1.4" and report["schema_version"] == 6
        assert "compatibility" in report and ("compatibility_report" in report) == (not native)
        assert str(root).replace("\\", "\\\\") not in (home / "report.json").read_text("utf8")
    log = home / "logs/auto-resume.log"
    lines = clean(log.read_text("utf8"), root) if log.exists() else ""
    lines = re.sub(r"(?m)^\[\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\] ", "", lines)
    lines = re.sub(r"pid \d+", "pid <number>", lines)
    if command == "run":
        assert "watcher started" in lines and "watcher stopped" in lines
        assert len(list(root.rglob("*.lock"))) == 2
        # The shared store backs up schema 6 as it adds the reservation
        # index. The desktop adapter persists its relay version at bind.
        if native:
            [backup] = (home / "config").glob("state.v6-backup-*.sqlite")
            assert backup.stat().st_size > 0
            files.remove(backup.relative_to(home).as_posix())
            seen = json.loads((home / "config/relay-seen.json").read_bytes())
            assert seen["code_version"] == "0.1.4" and not seen["unseen_after_update"]
            files.remove("config/relay-seen.json")
    if "config/state.sqlite" in files:
        path = home / "config/state.sqlite"
        db = sqlite3.connect(path.as_uri() + "?mode=ro&immutable=1", uri=True)
        try:
            assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
            if command in ("enable", "disable", "run"):
                assert db.execute("SELECT enabled FROM settings").fetchone() == (int(command == "enable"),)
            count, = db.execute("SELECT count(*) FROM interruptions").fetchone()
            assert count == (36 if command in ("status", "pending") else 0)
        finally:
            db.close()
    return result.returncode, out, err, files, lines


def compare(folder, command):
    folder.mkdir()
    py = observe(folder, command, False)
    rs = observe(folder, command, True)
    if py != rs:
        print(command, "codes", py[0], rs[0], "files", py[3], rs[3])
        for left, right in zip(py[1:3] + py[4:], rs[1:3] + rs[4:]):
            print("\n".join(difflib.unified_diff(left.splitlines(), right.splitlines(), n=0))[:750])
    assert py[0] == (1 if command == "activate" else 0), (command, py[2][-500:])
    return py == rs


def launchers(root):
    root.mkdir()
    env = environment(root)
    home = Path(env[PRODUCT])
    core = installation(home)
    for file, code in [(SLUG + "-setup.exe", 2), ("python.exe", 2), ("pythonw.exe", 2),
                       (SLUG + "-link.exe", 1)]:
        refused = child([DEBUG / file, "--invalid"], root, env)
        assert refused.returncode == code, (file, refused.returncode)
    wire = b'{"jsonrpc":"2.0","id":7,"method":"ping"}\n'
    launcher = child([DEBUG / (SLUG + "-mcp.exe")], root, env, wire)
    assert launcher.returncode == 0 and json.loads(launcher.stdout)["result"] == {}, launcher.stderr
    # A file is present but cannot run: the middle copy asks Windows, and its refusal comes back in words.
    (core.parent / "AntigravityAutoResume.exe").write_bytes(b"invalid")
    request = {"jsonrpc": "2.0", "id": 8, "method": "tools/call",
               "params": {"name": "start_watcher", "arguments": {}}}
    reply = child([core, "mcp", "--home", home], root, env, json.dumps(request).encode() + b"\n")
    assert b"Windows refused to start it" in reply.stdout, reply.stdout[:500]
    # One that starts and ends at once is started, and is not said to run.
    shutil.copyfile(DEBUG / "python.exe", core.parent / "AntigravityAutoResume.exe")
    reply = child([core, "mcp", "--home", home], root, env, json.dumps(request).encode() + b"\n")
    assert b"refused" not in reply.stdout and b"exited" in reply.stdout, reply.stdout[:500]
    # The hidden starter takes a program of its own folder, and no other.
    away = child([core, "start-apart", home, DEBUG / "python.exe"], root, env)
    assert (away.returncode, away.stdout) == (1, b""), away
    # What the refresh hands a downloaded file to (scripts/bootstrap.ps1, Update-CompatibilityData).
    data = json.loads((ROOT / "src/antigravity_auto_resume/data/antigravity_compat.json").read_text("utf8"))
    for step, answer in ((1, {"imported": True, "reason": None}), (-1, {"imported": False, "reason": "rollback"})):
        data["sequence"] += step
        new = root / "new.json"
        new.write_text(json.dumps(data), "utf8")
        done = child([core, "bridge", "--home", home, "compat-import", "--file", new, "--origin", "main"], root, env)
        reply = json.loads(done.stdout.splitlines()[-1])
        assert reply["ok"] and answer.items() <= reply["result"].items(), (reply, done.stderr)
    # The command line's own removal keeps what it is told to keep; the installer's word has no such options.
    for word in ("--keep-state", "--keep-logs"):
        gone = child([core, "--quiet", "uninstall", word], root, env), child([core, "uninstall", word], root, env)
        assert all(b"unrecognized" not in each.stderr for each in gone), gone
        assert gone[0].returncode == gone[1].returncode, gone
    empty = root / "no installation"
    empty.mkdir()
    for words in (["plugin-check", empty, "remove"], ["plugin-remove", empty]):
        answer = child([DEBUG / EXE, *words], root, env)
        assert (answer.returncode, answer.stdout.split(), answer.stderr) == (1, [b"home"], b""), answer
    assert not list(empty.iterdir())
    print("launcher checks passed")


def cases(requested):
    allowed = ("status doctor compat compat-json diagnostics pending logs enable disable "
               "stop activate run launchers").split()
    if any(name not in allowed for name in requested) or len(set(requested)) != len(requested):
        raise ValueError("choose each listed scene at most once")
    return requested or allowed


def main():
    commands = cases(sys.argv[1:])
    assert shutil.disk_usage(RUST).free >= 15 * 1024**3
    SCRATCH.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="programs-", dir=SCRATCH))
    failures = []
    for command in commands:
        try:
            if command == "launchers":
                launchers(work / command)
            elif not compare(work / command, command):
                failures.append(command)
            else:
                print(command, "matched")
        except Exception as error:
            failures.append(command)
            print(command, repr(error)[:850])
    assert not failures, failures
    print("program checks passed")


if __name__ == "__main__":
    main()
