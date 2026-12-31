"""The 0.1.4 oracle for joined/state.rs. All inputs and goldens live in its scratch scene."""
from contextlib import closing
import json
from pathlib import Path
import shutil
import sqlite3
import sys
from types import SimpleNamespace

from antigravity_auto_resume import config, managed, notice_kinds, settings
from antigravity_auto_resume.domain import errors
from antigravity_auto_resume.store import Store
from antigravity_auto_resume.store.validate import _validated_notice
from export_evening import export as export_evening

PUBLISHED = Path(__file__).resolve().parents[3] / "fixtures/published"
sys.path.insert(0, str(PUBLISHED))
from make_published import TAGS, _home_from

NOW = 1767000400.0


def dump(directory):
    with closing(sqlite3.connect(directory / "state.sqlite")) as db:
        return (db.execute("PRAGMA application_id").fetchone()[0],
                db.execute("PRAGMA user_version").fetchone()[0], list(db.iterdump()))


def snapshot(store):
    records = store.all_records()
    for row in records:
        assert row == store.get(row["interruption_id"])
    threads = {row["thread_id"] for row in records}
    with closing(sqlite3.connect(store.path)) as db:
        db.row_factory = sqlite3.Row
        notices = [_validated_notice(dict(row)) for row in db.execute("SELECT * FROM notices")]
    return dict(records=records, visible=store.history(), history=store.history(include_hidden=True),
                events=store.events(), settings=store.settings(), tiers=store.thread_tiers(),
                disabled=sorted(store.disabled_threads()), notices=notices, watcher=store.watcher_status(),
                usage=store.usage_checks_asked(NOW),
                claims={t: [store.recent_claims(t, 0.), store.recent_claim_count(t, 0.),
                            store.thread_enabled(t)] for t in threads})


def preferences(path):
    values = settings.read(path)
    policy = managed.parse([{managed.DISABLE_STATUS_FILE: (1, 4), managed.MAX_RECOVERY_ATTEMPTS: (2, 4)},
                            {managed.FORCE_OBSERVE_ONLY: (1, 4)}])
    notices = [event for kind in notice_kinds.kinds() for event in kind.notices] + ["unlisted"]
    return dict(values=values, managed=managed.clamp(values, policy), codes=policy.codes(),
                stays={event: notice_kinds.stays(event, values) for event in notices})


def rollback(store):
    # Do the same writes independently, including two empty pool columns.
    stops = []
    for n in (91, 92, 93):
        row = dict(thread_id=f"11111111-1111-4111-8111-{n:012x}", turn_id=f"22222222-2222-4222-8222-{n:012x}",
                   ordinal=3, started_at=NOW, completed_at=NOW + 2, reset_at=NOW + 10,
                   limit_type="five_hour", uncertain=False)
        key = errors.identify(row)
        row["interruption_id"] = key
        pool = "gemini" if n == 91 else ""
        assert store.register(row, NOW + 3, conversation_pool=pool, blocked_pool=pool)
        stops.append(row)
    key = stops[0]["interruption_id"]
    assert store.reserve(key, NOW + 100)
    assert store.correlate(key, "33333333-3333-4333-8333-000000000091", NOW + 110, status="inProgress")
    store.update(key, at=NOW + 120, state="turn_completed", recovery_turn_status="completed")
    store.update(key, at=NOW + 130, state="recovered", outcome_at=NOW + 130)
    store.set_enabled(False, NOW + 140)
    store.set_enabled(True, NOW + 150)
    store.hide_history(NOW + 160, actor="gui")
    store.cancel_interruption(stops[1]["interruption_id"], NOW + 170, actor="gui")
    assert store.raise_notice(key, stops[0]["thread_id"], "terminal_auth", NOW + 180)
    return stops


def write(path, value):
    path.write_text(json.dumps(value, allow_nan=False), encoding="utf-8")


def run(root):
    # Keep the engine input reproducible without spawning a second interpreter.
    evening = root / "evening"
    export_evening(evening)
    checked = Path(__file__).resolve().parents[1] / "tests/joined/upgrade.sql"
    assert (evening / "upgrade.sql").read_text(encoding="utf-8") == checked.read_text(encoding="utf-8")
    broken = root / "damaged.json"
    broken.write_bytes(b"{")
    assert config.load_settings(SimpleNamespace(settings_file=broken)) == settings.defaults()
    # Nondefault values for the two categories the shared product table
    # classifies as historical. The ignored Rust checks use this same input.
    switches = root / "switches.json"
    switches.write_text('{"config_version":2,"recover_network_transient":false,'
                        '"recover_stream_interrupted":false}', encoding="utf-8")
    for category in ("network_transient", "stream_interrupted"):
        assert not settings.category_enabled(settings.read(switches), category)
    originals = {}
    for tag in TAGS:
        home = root / tag
        _home_from(PUBLISHED / tag, home)
        directory = home / "config"
        originals[tag] = dump(directory)
        assert originals[tag][:2] == (1128334853, 6)
        with closing(Store(directory, migrate=True, check=True)) as store:
            assert store.migrated_from is None
            write(root / (tag + ".json"), snapshot(store))
        assert dump(directory) == originals[tag]
        path = directory / "settings.json"
        write(root / (tag + "-settings.json"), preferences(path))
        edited = root / (tag + "-edited.json")
        shutil.copyfile(path, edited)
        settings.update(edited, {"notices_stay": ["failed", "needs_you"]})
        write(root / (tag + "-notices.json"), preferences(edited))

    for name in ("rust", "python"):
        _home_from(PUBLISHED / TAGS[-1], root / name)
    with closing(Store(root / "python/config", check=True)) as store:
        write(root / "stops.json", rollback(store))
        expected = snapshot(store)
    print("ready", flush=True)
    if sys.stdin.readline().strip() != "closed":
        return

    for tag in TAGS:
        directory = root / tag / "config"
        mark, version, lines = dump(directory)
        # The shared core builds this derived table on first use. No other
        # SQL, even a sequence number or index, may change with it.
        keep = [line for line in lines if not line.startswith((
            "CREATE TABLE sqlite5_one_open_reservation (",
            'INSERT INTO "sqlite5_one_open_reservation" VALUES('))]
        assert (mark, version, keep) == originals[tag], tag
        with closing(sqlite3.connect(directory / "state.sqlite")) as db:
            old = json.loads((root / (tag + ".json")).read_text(encoding="utf-8"))
            claims = sorted((r["thread_id"], "core", r["interruption_id"], 0) for r in old["records"]
                            if r["state"] in ("submitting", "queued", "withdrawn_unconfirmed")
                            or (r["state"] == "submission_unknown" and r["queue_id"] is not None))
            if len(lines) != len(keep):
                assert len(lines) - len(keep) == 1 + len(claims)
                assert db.execute("SELECT * FROM sqlite5_one_open_reservation ORDER BY thread_id").fetchall() == claims
        with closing(Store(directory, migrate=False, check=True)) as store:
            assert snapshot(store) == old, tag
        assert json.loads((directory / "settings.json").read_text(encoding="utf-8"))["config_version"] == 2
        saved = preferences(directory / "settings.json")
        wanted = json.loads((root / (tag + "-settings.json")).read_text(encoding="utf-8"))
        for key in ("values", "managed"):
            wanted[key]["reduce_motion"] = not wanted[key]["reduce_motion"]
        assert saved == wanted, tag
        write(root / (tag + "-saved.json"), saved)
    directory = root / "rust/config"
    before = dump(directory)
    with closing(Store(directory, migrate=False, check=True)) as store:
        assert store.migrated_from is None
        actual = snapshot(store)
        # A pause outlives re-enabling in the core. Python accepts that
        # withdrawal reason but its own set_enabled never adds it.
        paused = {r["interruption_id"] for r in expected["records"]
                  if r["state"] in ("submitting", "queued", "submission_unknown")
                  and r["withdraw_reason"] is None}
        assert len(paused) == 4
        for name in ("records", "history", "visible"):
            for row in expected[name]:
                if row["interruption_id"] in paused:
                    row["withdraw_reason"] = "paused"
        for name in expected:
            assert actual[name] == expected[name], name
        write(root / "rollback.json", actual)
    assert dump(directory) == before


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("the oracle requires Python assertions")
    run(Path(sys.argv[1]))
