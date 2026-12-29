"""The writer stays alive in this process while each reader runs in its own process."""
import ctypes
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from contextlib import closing, contextmanager
from tempfile import TemporaryDirectory

from test_antigravity_source import (MeasuredFixture, NOW, USER_EPOCH, USER_ISO, _raw_summary,
                                     _step_metadata, _step, _stop, _field, paths)

RUST = [sys.argv[1]]
PYTHON = [sys.executable, "-B", str(Path(__file__).with_name("look_python.py"))]
PRIVATE = ["PrivateDialogue", "Sample conversation", "Sample", "gemini-synthetic", "Sample error.",
           "PrivateWords", "PRIVATE_CODE", "claude-synthetic", "PrivateFolder"]
TRAPS = ("app_storage.json", "Cookies", "Local State", "Network", "Local Storage", "Session Storage",
         "IndexedDB", "auth", "oauth", "cookie", "cred", "csrf", "token", "secret", "password",
         "api_key", "apikey", "daemon/hub_private.json", ".codex", ".codex-auto-resume")


def run(command, args, code=0):
    p = subprocess.run(command + args, creationflags=subprocess.CREATE_NO_WINDOW,
                       capture_output=True, timeout=600)
    assert p.returncode == code, (p.returncode, p.stderr.decode(errors="replace"))
    if code:
        assert len(p.stderr.splitlines()) == 1 and not p.stdout
        return
    assert len(p.stdout) <= 65536 and not p.stderr, p.stderr
    for word in PRIVATE:
        assert word.encode() not in p.stdout, word
    def sorted_map(items):
        assert items == sorted(items)
        return dict(items)
    answer = json.loads(p.stdout, object_pairs_hook=sorted_map)
    assert answer["format"] == "antigravity-auto-resume/look/1"
    times = answer.pop("took")
    assert set(times) == (set(answer) - {"format"}) | {"usage"} and all(isinstance(t, int) and t >= 0 for t in times.values())
    return answer


@contextmanager
def trapped(home):
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateFileW.restype = ctypes.c_void_p
    handles = []
    stamps = {}
    try:
        for name in TRAPS:
            path = home / name
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(b"PrivateWords")
            stamps[path] = path.stat().st_mtime_ns
            handle = kernel.CreateFileW(str(path), 0x80000000, 0, None, 3, 0, None)
            assert handle != ctypes.c_void_p(-1).value
            handles.append(handle)
        yield
    finally:
        for handle in handles:
            kernel.CloseHandle(ctypes.c_void_p(handle))
        for path, stamp in stamps.items():
            assert path.stat().st_mtime_ns == stamp


def snapshot(root, shm):
    def item(p):
        if p.is_dir():
            return None
        m = p.stat()
        return (m.st_size, m.st_mtime_ns, None if p == shm else p.read_bytes())
    return {p: item(p) for p in root.rglob("*")}


def compare(root, args, shm=None, difference=None):
    before = snapshot(root, shm)
    answers = []
    for cmd in (RUST, PYTHON):
        homes = [Path(args[args.index(flag)+1]) for flag in ("--desktop", "--cli") if flag in args]
        from contextlib import ExitStack
        with ExitStack() as stack:
            for home in homes:
                stack.enter_context(trapped(home))
            answers.append(run(cmd, args))
        for home in homes:
            for name in TRAPS:
                path = home / name
                assert path.read_bytes() == b"PrivateWords"
                path.unlink()
            (home / "daemon").rmdir()
        after = snapshot(root, shm)
        assert before == after, [p.name for p in before.keys() | after.keys() if before.get(p) != after.get(p)]
    rust, python = answers
    if difference:
        difference(rust, python)
    def differences(a, b, key=""):
        if isinstance(a, dict) and isinstance(b, dict):
            for k in sorted(a.keys() | b.keys()):
                yield from differences(a.get(k), b.get(k), key + "/" + k)
        elif a != b:
            yield key, a, b
    assert rust == python, list(differences(rust, python))
    return rust


def seed(f, n, error=None, **options):
    cid = f"00000000-0000-4000-8000-{n:012x}"
    PRIVATE.append(cid)
    turns = [dict(type="USER_INPUT", step_index=34, status="DONE", created_at=USER_ISO, content="PrivateWords")]
    steps = [(34, 14, 3, _step_metadata(created=USER_EPOCH), None)]
    if error:
        steps.append((35, 17, 3, _step_metadata(created=USER_EPOCH+1, completed=USER_EPOCH+2), error))
        options.setdefault("raw_summary", _raw_summary(termination_reason=1))
    else:
        turns.append(dict(type="PLANNER_RESPONSE", step_index=35, status="DONE", created_at=USER_ISO,
                          model="gemini-synthetic", content="PrivateDialogue", input_tokens=21))
        steps.append((35, 15, 3, _step_metadata(created=USER_EPOCH+1), None))
    if options.pop("queue", False):
        steps.append((36, 15, 11, _step_metadata(created=USER_EPOCH+2), None))
    f.set_conversation(cid, turns=turns, steps=steps, step_count=36, **options)
    return cid


def quota(reset="2027-01-15T09:00:00Z", model="gemini-synthetic"):
    return _stop(reset=reset, model=model, delay=None)


def advanced_readings(rust, python):
    # DIFFERENCES.md, Advanced readings, power tasks. A queued newer database
    # turn absent from the transcript cannot establish the latest user turn.
    for surface in ("desktop", "agy"):
        turns = python[surface]["by"]["turns"]
        assert turns.pop("running") == 1 and "running" not in rust[surface]["by"]["turns"]
        turns["unknown"] += 1


def damaged_readings(rust, python):
    # DIFFERENCES.md, Advanced readings, chat refuses unknown visibility.
    assert python["desktop"]["counts"]["shown"] == 5
    assert rust["desktop"]["by"]["app_continues"]["unknown"] == 1
    python["desktop"]["counts"]["shown"] -= 1
    # DIFFERENCES.md, a program file Windows cannot judge. It can leave the
    # trust undetermined. Python collapses verification failures to False.
    assert python["program"]["signed"] is False
    if rust["program"]["signed"] is None:
        python["program"]["signed"] = None


def populated(root):
    desktop, cli = MeasuredFixture(root), MeasuredFixture(root/"other")
    for f, base in ((desktop, 0), (cli, 100)):
        work = f.home / "PrivateFolder"
        (work/".git").mkdir(parents=True)
        (work/".git/HEAD").write_bytes(b"ref: refs/heads/synthetic\n")
        for i, payload in enumerate([quota(), quota("2027-01-15T07:30:00Z", "claude-synthetic"),
                                     _step(code=503), _step(code=4), _step(code=429, reason="RATE_LIMIT_EXCEEDED"),
                                     _step(code=403), _step(code=777, reason="PRIVATE_CODE"), _step(code=None)]):
            seed(f, base+i+1, payload, workspace=work)
        seed(f, base+11, status="CASCADE_RUN_STATUS_RUNNING", raw_summary=_raw_summary(status_enum=2, background_tasks=2), queue=True)
        seed(f, base+12, raw_summary=_raw_summary(interrupted=1))
        seed(f, base+13, raw_summary=_raw_summary()+_field(22, 22))
        seed(f, base+14, nesting_depth=1)
    with closing(sqlite3.connect(paths.summaries_db(cli.home))) as db, db:
        db.execute("ALTER TABLE conversation_summaries ADD COLUMN app_data_dir TEXT DEFAULT 'antigravity-cli'")
    desktop.write_heartbeat()
    (desktop.product/"config").mkdir()
    (desktop.product/"config/desktop-compat.json").write_text(json.dumps(dict(
        format="antigravity-auto-resume-desktop-compat/1", sequence=2, published="2026-12-15",
        default="INCOMPATIBLE", versions={})))
    plug = root/"plugins"/"antigravity-auto-resume"
    side = plug/"sidecars/relay/sidecar.json"
    side.parent.mkdir(parents=True)
    (plug/"plugin.json").write_text(json.dumps(dict(name=plug.name)))
    side.write_text(json.dumps(dict(env=dict(ANTIGRAVITY_AUTO_RESUME_RELAY_HOME=str(desktop.product),
                                            ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION="standard"))))
    args = ["--desktop", str(desktop.home), "--now", str(NOW), "--cli", str(cli.home),
            "--product", str(desktop.product), "--plugins", str(plug.parent), "--programs", str(root)]
    out = compare(root, args, difference=advanced_readings)
    assert out["program"]["source"] == "cache"
    assert out["plugin"] == "present" and out["relay"] == "on"
    assert out["desktop"]["by"]["kind"] == dict(usage_limit=2, timeout=1, server_5xx=1, rate_limit_transient=1)
    assert out["agy"]["by"]["kind"] == dict(usage_limit=2)
    assert out["desktop"]["counts"]["ready"] == 1 and out["desktop"]["counts"]["waiting"] >= 1
    assert out["desktop"]["counts"]["queued"] == 1
    assert out["desktop"]["by"]["head"]["yes"] == 8
    assert out["desktop"]["by"]["tokens"] == {"yes": 4, "no": 8}
    assert out["desktop"]["nearest_seconds"] == 3600
    assert out["desktop"]["by"]["unknown_tag"] == {"yes": 2, "no": 1}


def cases(root, name):
    if name == "populated":
        return populated(root)
    f = MeasuredFixture(root)
    args = ["--desktop", str(f.home), "--now", str(NOW)]
    db = paths.summaries_db(f.home)
    if name == "empty":
        for cmd in (RUST, PYTHON):
            for bad in ([], args[:2], args+args, args[:-1]+["NaN"]):
                run(cmd, bad, 2)
        with closing(sqlite3.connect(db)) as conn:
            conn.execute("pragma journal_mode=wal")
        assert compare(root, args)["relay"] == "not asked"
        Path(str(db)+"-wal").write_bytes(b"")
        assert compare(root, args)["desktop"]["whole"]
    elif name == "live":
        seed(f, 1, quota())
        with closing(sqlite3.connect(db)) as writer:
            writer.execute("pragma journal_mode=wal")
            writer.execute("pragma wal_autocheckpoint=0")
            writer.execute("UPDATE conversation_summaries SET killed=1")
            writer.commit()
            writer.execute("pragma wal_checkpoint(truncate)")
            writer.execute("UPDATE conversation_summaries SET killed=0")
            writer.commit()
            assert Path(str(db)+"-wal").stat().st_size
            assert compare(root, args, Path(str(db)+"-shm"))["desktop"]["counts"]["waiting"] == 1
    elif name == "journals":
        for suffix in ("-journal", "-wal"):
            side = Path(str(db)+suffix)
            side.write_bytes(b"outstanding")
            assert compare(root, args)["desktop"]["fault"] == "held_by_another"
            side.unlink()
    elif name == "damaged":
        seed(f, 1, quota())
        paths.conversation_db(f.home, seed(f, 2)).write_bytes(b"broken"*100)
        paths.transcript_full_path(f.home, seed(f, 3)).write_bytes(b"{\n")
        seed(f, 4, raw_summary=b"\xff")
        bad = paths.conversation_db(f.home, seed(f, 5))
        Path(str(bad)+"-journal").write_bytes(b"")
        (f.product/"relay").mkdir()
        (f.product/"relay/heartbeat.json").write_bytes(b"{")
        (root/"plugins/antigravity-auto-resume").mkdir(parents=True)
        exe = root/"Programs/Antigravity/Antigravity.exe"
        exe.parent.mkdir(parents=True)
        exe.write_bytes(b"invalid")
        args += ["--product", str(f.product), "--plugins", str(root/"plugins"), "--programs", str(root)]
        out = compare(root, args, difference=damaged_readings)
        assert out["desktop"]["counts"]["unreadable"] == 4
        assert out["desktop"]["counts"]["waiting"] == 1
        exe.unlink()
        db.write_bytes(b"bad"*200)
        assert compare(root, args)["desktop"]["fault"] == "list_unreadable"
    elif name == "conflict":
        seed(f, 1, quota("2027-01-15T06:00:00Z"))
        seed(f, 2, quota("2027-01-15T07:00:00Z"))
        def conflict(rust, python):
            # DIFFERENCES.md, Conflicting resets. Both have now passed.
            counts = python["desktop"]["counts"]
            assert counts["disagree"] == counts["reset_unknown"] == 2
            counts.update(ready=2, reset_unknown=0)
        assert compare(root, args, difference=conflict)["desktop"]["counts"]["ready"] == 2
    elif name == "ownership":
        cli = MeasuredFixture(root/"other")
        seed(f, 1, quota())
        seed(cli, 1, quota())
        seed(f, 2, quota("2027-01-15T06:00:00Z", "claude-synthetic"))
        seed(cli, 3, quota("2027-01-15T09:00:00Z", "claude-synthetic"))
        with closing(sqlite3.connect(paths.summaries_db(cli.home))) as db, db:
            db.execute("ALTER TABLE conversation_summaries ADD COLUMN app_data_dir TEXT DEFAULT 'antigravity-cli'")
        out = compare(root, args+["--cli", str(cli.home), "--product", str(f.product)])
        for name in ("desktop", "agy"):
            assert out[name]["by"]["kind"] == {"usage_limit": 1}
            assert out[name]["counts"]["disagree"] == 1
        assert out["desktop"]["by"]["open"] == {"loaded_state_unknown": 1, "no": 1}
    elif name == "many":
        write = f._write_summaries
        f._write_summaries = lambda: None
        for n in range(300):
            seed(f, n+1)
        write()
        out = compare(root, args)["desktop"]
        assert out["counts"]["shown"] == out["by"]["tokens"]["yes"] == 300


with TemporaryDirectory(dir=sys.argv[2]) as folder:
    PRIVATE.append(folder)
    cases(Path(folder), sys.argv[3])
