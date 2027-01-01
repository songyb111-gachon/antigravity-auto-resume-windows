"""Run a disabled watcher twice. Reopen a copy with the 0.1.4 reference."""
from programs import (PRODUCT, REFERENCE, SCRATCH, Path, child, environment, installation,
                      json, shutil, sqlite3, sys, tempfile)


def inspect(config):
    with sqlite3.connect((config / "state.sqlite").as_uri() + "?mode=ro&immutable=1", uri=True) as db:
        assert db.execute("PRAGMA user_version").fetchone() == (7,)
        assert db.execute("SELECT enabled FROM settings").fetchone() == (0,)
        assert db.execute("SELECT count(*) FROM interruptions").fetchone() == (0,)
        assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
    db.close()
    [backup] = config.glob("state.v6-backup-*.sqlite")
    relay = config / "relay-seen.json"
    assert json.loads(relay.read_bytes())["code_version"] == "0.1.4"
    return [(f.name, f.stat().st_mtime_ns, f.read_bytes()) for f in (backup, relay)]


def check(root):
    # Both mutex inputs (profile and state directory) are unique to this run.
    env = environment(root)
    home = Path(env[PRODUCT])
    core = installation(home)
    config = home / "config"
    assert not config.exists()
    first = child([core, "--quiet", "run", "--once"], root, env)
    assert first.returncode == 0, first.stderr
    before = inspect(config)
    [backup] = config.glob("state.v6-backup-*.sqlite")
    for dbfile, folders in ((backup, False), (config / "state.sqlite", True)):
        db = sqlite3.connect(dbfile.as_uri() + "?mode=ro&immutable=1", uri=True)
        assert db.execute("PRAGMA user_version").fetchone() == ((7 if folders else 6),)
        assert bool(db.execute("SELECT 1 FROM sqlite_master WHERE name='record_folders'").fetchone()) == folders
        db.close()
    again = child([core, "--quiet", "run", "--once"], root, env)
    assert again.returncode == 0 and inspect(config) == before, again.stderr
    assert len(list(root.rglob("*.lock"))) == 2
    copy = root / "copy"
    shutil.copytree(home, copy)
    env[PRODUCT] = str(copy)
    out = copy / "reopened.json"
    py = child([sys.executable, "-B", REFERENCE, "diagnostics", "--out", out], root, env)
    assert py.returncode == 0, py.stderr
    report = json.loads(out.read_bytes())
    assert report["product"]["version"] == "0.1.4"
    assert report["schema_version"] == 7 and "state_error" not in report
    assert report["status"]["enabled"] is False and report["records"] == []
    assert inspect(copy / "config") == before
    print("two disabled starts, one backup, unchanged relay file, 0.1.4 reopened copy")


if __name__ == "__main__":
    check(Path(tempfile.mkdtemp(dir=SCRATCH, prefix="reopen-")))
