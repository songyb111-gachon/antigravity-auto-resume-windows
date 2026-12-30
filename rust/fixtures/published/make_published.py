"""Generate published 0.1.0 to 0.1.4 store and settings fixtures using each tag's own code."""
from __future__ import annotations

import argparse
import contextlib
import hashlib
import importlib.util
import itertools
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from types import SimpleNamespace
from unittest import mock
import uuid
import zipfile

TAGS = ("v0.1.0", "v0.1.1", "v0.1.2", "v0.1.3", "v0.1.4")
WITH_ADVANCED = TAGS[2:]  # the releases with an advanced edition: their sample is that edition
PLUGIN_TAGS = ("v0.1.0-alpha", "v0.1.0-beta", *TAGS)
ADVANCED = "antigravity_auto_resume_advanced"
NOW = 1767000000.0  # 2025-12-29T09:20:00Z, fixed for reproducible fixtures.
PID = 4242
RELAY_STARTED = NOW - 100.0
FOLDERS = ("USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP")
KEPT_FOLDERS = {"config": "home-config", "logs": "home-logs"}

EXAMPLE_USER = r"C:\Users\Example User"
EXAMPLE_HOME = EXAMPLE_USER + r"\.antigravity-auto-resume"
EXAMPLE_DESKTOP = EXAMPLE_USER + r"\.gemini\antigravity"
EXAMPLE_CLI = EXAMPLE_USER + r"\.gemini\antigravity-cli"
EXAMPLE_PLUGIN = EXAMPLE_USER + r"\.gemini\config\plugins\antigravity-auto-resume"
EXAMPLE_WORKSPACE = EXAMPLE_USER + r"\Work\sample-app"

_tid = lambda n: f"11111111-1111-4111-8111-{n:012x}"
_turn = lambda n: f"22222222-2222-4222-8222-{n:012x}"
_qid = lambda n: f"33333333-3333-4333-8333-{n:012x}"

def _dump_sqlite(db_path: Path, sql_path: Path) -> dict:
    with contextlib.closing(sqlite3.connect(db_path)) as conn:
        uv = conn.execute("PRAGMA user_version").fetchone()[0]
        aid = conn.execute("PRAGMA application_id").fetchone()[0]
        lines = [f"-- PRAGMA user_version = {uv};", f"-- PRAGMA application_id = {aid};", *conn.iterdump()]
    sql_path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    return {"user_version": uv, "application_id": aid}

def _restore_sqlite(sql_path: Path, db_path: Path) -> None:
    """The database a dump of `_dump_sqlite` came from, with its two identifying pragmas."""
    text = sql_path.read_text(encoding="utf-8")
    first, second, _body = text.split("\n", 2)
    with contextlib.closing(sqlite3.connect(db_path)) as conn:
        conn.executescript(text)
        for line in (first, second):
            name, value = line.removeprefix("-- PRAGMA ").rstrip(";").split(" = ")
            assert name in ("user_version", "application_id")
            conn.execute(f"PRAGMA {name} = {int(value)}")
        conn.commit()

def _as_kept(stage: Path, work: Path) -> None:
    """What the repository keeps of a home: text only, in folders that are not named as a real home's are.

    tests/test_repo_hygiene.py refuses every tracked database, `config/` and `logs/`, since those would be somebody's own
    state. So each database stays as its dump, once the dump has given the same database again.
    """
    for database in sorted(stage.rglob("*.sqlite")):
        dump, again = database.with_suffix(".sql"), work / "again.sqlite"
        again.unlink(missing_ok=True)
        _restore_sqlite(dump, again)
        _dump_sqlite(again, work / "again.sql")
        if (work / "again.sql").read_bytes() != dump.read_bytes():
            raise ValueError(f"{dump.name} does not give the same database again")
        database.unlink()
    for name, kept in KEPT_FOLDERS.items():
        (stage / name).rename(stage / kept)

def _home_from(fixture: Path, out: Path) -> None:
    """A home as the published version left it, from what the repository keeps."""
    shutil.copytree(fixture, out)
    for name, kept in KEPT_FOLDERS.items():
        (out / kept).rename(out / name)
    for dump in sorted(out.rglob("*.sql")):
        _restore_sqlite(dump, dump.with_suffix(".sqlite"))

def _write_json(path: Path, value: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(value, indent=2, sort_keys=True, allow_nan=False, ensure_ascii=False) + "\n"
    path.write_text(text, encoding="utf-8", newline="\n")

def _populate_store(store, tag: str, ids, machine, desktop_key: str, cli_key: str) -> dict:
    """Populate state.sqlite through Store's public methods across every writable state and pool."""
    store.set_enabled(True, NOW - 7200.0)
    store.set_thread_enabled(_tid(19), False, actor="gui", at=NOW - 3600.0)
    store.set_thread_tier(_tid(9), "ask_first", NOW - 3500.0, actor="gui")
    store.enrol_conversation(_tid(31), "objection_window", NOW - 3300.0)
    limits = {"max_recovery_attempts": 6, "max_no_progress": 4, "max_chain_continuations": 8}

    def reg(n, ordinal, at, *, tid=None, turn=None, cat="usage_limit", reset=None, ltype="five_hour",
            state="waiting_reset", nra=None, hk=desktop_key, pool="gemini", **kw):
        tid, turn = tid or _tid(n), turn or _turn(n)
        key = ids.interruption_id(tid, turn, at - 5.0, ordinal, hk)
        rec = {"thread_id": tid, "turn_id": turn, "completed_at": at - 5.0, "started_at": at - 20.0,
               "ordinal": ordinal, "interruption_id": key, "reset_at": reset, "limit_type": ltype,
               "uncertain": False, "category": cat}
        assert store.register(rec, at, state=state, next_retry_at=nra, home_key=hk,
                              conversation_pool=pool, blocked_pool=pool, **kw)
        return key

    # Hide only the first failure.
    id_term = reg(14, 2, NOW - 4000.0, cat="timeout", ltype=None, state="waiting_backoff", pool="claude_gpt")
    store.update(id_term, at=NOW - 3900.0, state="terminal_failure", last_error="unsupported_failure", outcome_at=NOW - 3900.0)
    store.hide_history(NOW - 3800.0, actor="gui")

    tp = hashlib.sha256(b"model=gemini-2.5-pro\napproval=-\nhead=none").hexdigest()
    id_wait = reg(1, 4, NOW - 1200.0, reset=NOW + 3600.0, nra=NOW + 3600.0, task_print=tp, context_tokens=48200)
    store.postpone(id_wait, _tid(1), NOW + 7200.0, NOW - 600.0, actor="gui")
    store.request_retry_now(id_wait, NOW - 300.0, actor="gui")
    assert store.ask_usage_check(id_wait, NOW - 10.0)

    id_temp = reg(2, 6, NOW - 900.0, cat="server_5xx", ltype=None, state="waiting_backoff", nra=NOW + 180.0, pool="claude_gpt")
    id_due = reg(3, 8, NOW - 1500.0, reset=NOW - 60.0, state="waiting_poll", nra=NOW - 30.0)
    gates_due = {g: machine.gate(machine.PASS) for g in
                 ("consent", "submission_safe", "schedule", "chain_budget", "attempt_budget", "no_progress_budget")}
    gates_due["usage"] = machine.gate(machine.WAIT, "usage_unknown")
    store.record_gates(id_due, gates_due, NOW - 20.0)
    assert store.rescan_apply(id_due, store.get(id_due), "rechecked", NOW - 15.0, actor="gui")

    for n, st, err, pool in ((20, "waiting_for_app", "app_not_running", "gemini"),
                             (21, "waiting_for_loaded_thread", "notLoaded", "claude_gpt"),
                             (22, "waiting_for_usage", "usage_unknown", "unknown")):
        k = reg(n, 2, NOW - 800.0 + n, reset=NOW - 10.0, state="waiting_poll", pool=pool)
        store.update(k, at=NOW - 750.0 + n, state=st, last_error=err)
    id_retry = reg(23, 2, NOW - 740.0, cat="network_transient", ltype=None, state="waiting_backoff")
    assert store.reserve_detailed(id_retry, NOW - 730.0, limits=limits)[0]
    assert store.release_claim(id_retry, "waiting_retry", "queue_process_not_started", NOW - 725.0, next_retry_at=NOW + 120.0)

    id_sub = reg(4, 10, NOW - 600.0, reset=NOW - 60.0, state="waiting_poll")
    assert store.reserve_detailed(id_sub, NOW - 5.0, limits=limits)[0]
    id_msw = None
    if tag in WITH_ADVANCED:
        id_msw = reg(33, 4, NOW - 550.0, reset=NOW - 30.0, state="waiting_poll")
        assert store.reserve_detailed(id_msw, NOW - 4.0, limits=limits)[0]

    id_q = reg(24, 4, NOW - 700.0, reset=NOW - 660.0, state="waiting_poll", pool="claude_gpt")
    assert store.reserve_detailed(id_q, NOW - 650.0, limits=limits)[0]
    store.update(id_q, at=NOW - 645.0, state="queued", queue_id=_qid(1), first_queued_at=NOW - 645.0)
    id_wd = reg(25, 4, NOW - 680.0, reset=NOW - 650.0, state="waiting_poll")
    assert store.reserve_detailed(id_wd, NOW - 640.0, limits=limits)[0]
    store.update(id_wd, at=NOW - 630.0, state="withdrawn_unconfirmed", withdraw_reason="paused",
                 withdrawn_at=NOW - 630.0, withdraw_deleted=True)
    id_ts = reg(26, 4, NOW - 660.0, reset=NOW - 630.0, state="waiting_poll")
    assert store.reserve_detailed(id_ts, NOW - 620.0, limits=limits)[0]
    assert store.correlate(id_ts, _turn(126), NOW - 610.0, status="inProgress", state="turn_started")
    id_tc = reg(27, 4, NOW - 650.0, reset=NOW - 620.0, state="waiting_poll", pool="claude_gpt")
    assert store.reserve_detailed(id_tc, NOW - 615.0, limits=limits)[0]
    assert store.correlate(id_tc, _turn(127), NOW - 605.0, status="inProgress", state="turn_started")
    store.update(id_tc, at=NOW - 600.0, state="turn_completed", recovery_turn_status="completed")

    # Sent and proven (`recovered`), then delivered and stopped again as a chain.
    id_parent = reg(5, 4, NOW - 2400.0, reset=NOW - 2000.0, state="waiting_poll")
    assert store.reserve_detailed(id_parent, NOW - 1900.0, limits=limits)[0]
    chain_rec_turn = _turn(105)
    assert store.correlate(id_parent, chain_rec_turn, NOW - 1890.0, status="inProgress", state="turn_started")
    store.update(id_parent, at=NOW - 1850.0, state="turn_completed", recovery_turn_status="completed")
    store.update(id_parent, at=NOW - 1840.0, state="recovered", outcome_at=NOW - 1840.0)
    child_kw = {"owner_id": id_parent, "failed_turn_progress": True, "limits": limits}
    child_turn = chain_rec_turn if tag == "v0.1.0" else _turn(205)
    if tag != "v0.1.0":
        child_kw["user_turn_id"] = chain_rec_turn
    id_child = reg(5, 8, NOW - 1800.0, tid=_tid(5), turn=child_turn, reset=NOW + 1800.0, nra=NOW + 1800.0, **child_kw)

    # Sent and unclear (`submission_unknown`, `outcome_unverified`) and remaining outcomes.
    id_unk = reg(6, 6, NOW - 1100.0, reset=NOW - 900.0, state="waiting_poll", pool="claude_gpt")
    assert store.reserve_detailed(id_unk, NOW - 890.0, limits=limits)[0]
    store.update(id_unk, at=NOW - 880.0, state="submission_unknown", last_error="relay_result_unknown", outcome_at=NOW - 880.0)
    id_unv = reg(7, 6, NOW - 1080.0, reset=NOW - 850.0, state="waiting_poll")
    assert store.reserve_detailed(id_unv, NOW - 840.0, limits=limits)[0]
    assert store.correlate(id_unv, _turn(107), NOW - 830.0, status="inProgress", state="turn_started")
    store.update(id_unv, at=NOW - 820.0, state="outcome_unverified", last_error="outcome_unverified", outcome_at=NOW - 820.0)

    for n, end_st, tstat, pool, via_tc in (
        (28, "completed_no_progress", "completed", "claude_gpt", True),
        (29, "recovery_turn_failed", "failed", "gemini", True),
        (30, "stopped_by_user", "interrupted", "gemini", False),
    ):
        k = reg(n, 4, NOW - 1060.0 + n, reset=NOW - 800.0 + n, state="waiting_poll", pool=pool)
        assert store.reserve_detailed(k, NOW - 790.0 + n, limits=limits)[0]
        assert store.correlate(k, _turn(100 + n), NOW - 780.0 + n, status="inProgress", state="turn_started")
        if via_tc:
            store.update(k, at=NOW - 775.0 + n, state="turn_completed", recovery_turn_status=tstat)
        store.update(k, at=NOW - 770.0 + n, state=end_st, outcome_at=NOW - 770.0 + n)
    id_hand = reg(10, 4, NOW - 1020.0, reset=NOW - 720.0, state="waiting_poll")
    assert store.reserve_detailed(id_hand, NOW - 710.0, limits=limits)[0]
    assert store.correlate(id_hand, _turn(110), NOW - 700.0, status="inProgress", state="handed_over",
                           user_joined=True, after_user_work=True)

    # Put aside by a person: cancelled (unknown pool), held (ask, workspace_changed), objection window.
    id_cancel = reg(8, 4, NOW - 980.0, reset=NOW + 900.0, pool="unknown")
    store.cancel_interruption(id_cancel, NOW - 970.0, actor="gui")
    id_held = reg(9, 4, NOW - 960.0, reset=NOW + 900.0, hold="ask")
    id_chg = reg(32, 4, NOW - 950.0, reset=NOW + 900.0, task_print=tp)
    assert store.hold_changed(id_chg, hashlib.sha256(b"model=gemini-2.5-pro\napproval=-\nhead=1234").hexdigest(),
                              NOW - 940.0, actor="engine")
    id_obj = reg(31, 4, NOW - 930.0, reset=NOW - 10.0, state="waiting_poll")
    assert store.open_objection_window(id_obj, NOW + 300.0, NOW - 10.0)

    # Given up (exhausted, failed) + budget restored; rescan retired; second home (agy); disabled thread.
    id_exh1 = reg(11, 4, NOW - 920.0, cat="timeout", ltype=None, state="waiting_backoff", pool="claude_gpt")
    store.update(id_exh1, at=NOW - 910.0, state="retry_budget_exhausted", last_error="retry_budget_exhausted",
                 recovery_attempts=6, outcome_at=NOW - 910.0)
    id_exh2 = reg(12, 4, NOW - 900.0, cat="network_transient", ltype=None, state="waiting_backoff")
    store.update(id_exh2, at=NOW - 890.0, state="no_progress_exhausted", last_error="no_progress_budget",
                 no_progress_count=4, outcome_at=NOW - 890.0)
    id_fail = reg(13, 4, NOW - 880.0, cat="stream_interrupted", ltype=None, state="waiting_backoff")
    assert store.reserve_detailed(id_fail, NOW - 870.0, limits=limits)[0]
    store.update(id_fail, at=NOW - 865.0, state="failed", submitted_at=None,
                 last_error="queue_process_not_started", outcome_at=NOW - 865.0)
    id_rest = reg(15, 4, NOW - 860.0, cat="rate_limit_transient", ltype=None, state="waiting_backoff")
    store.update(id_rest, at=NOW - 850.0, state="retry_budget_exhausted", last_error="retry_budget_exhausted",
                 recovery_attempts=6, outcome_at=NOW - 850.0)
    assert store.restore_budget_detailed(id_rest, NOW - 840.0, actor="gui")[0]

    id_rescan1 = reg(16, 4, NOW - 830.0, reset=NOW + 600.0)
    assert store.rescan_apply(id_rescan1, store.get(id_rescan1), "retired", NOW - 820.0, actor="gui")
    id_rescan2 = reg(17, 4, NOW - 810.0, reset=NOW + 600.0)
    assert store.rescan_apply(id_rescan2, store.get(id_rescan2), "retired", NOW - 800.0,
                              reason="marker_in_transcript", actor="gui")
    id_cli = reg(18, 4, NOW - 500.0, reset=NOW + 1200.0, nra=NOW + 1200.0, hk=cli_key, pool="claude_gpt")
    id_off = reg(19, 4, NOW - 480.0, reset=NOW + 1200.0, nra=NOW + 1200.0)

    sent = reg(34, 4, NOW - 80, reset=NOW - 10, state="waiting_poll")
    expired = reg(35, 4, NOW - 90, reset=NOW - 60, state="waiting_poll")
    assert store.reserve(sent, NOW - 5, limits=limits)
    assert store.reserve(expired, NOW - 50, limits=limits)
    return {
        "relay_sent": sent, "relay_expired": expired,
        "waiting_reset": id_wait, "waiting_backoff": id_temp, "due": id_due,
        "submitting": id_sub, "submitting_model_switch": id_msw,
        "chain_parent": id_parent, "chain_child": id_child,
        "submission_unknown": id_unk, "outcome_unverified": id_unv,
        "cancelled": id_cancel, "held_ask": id_held, "held_changed": id_chg, "objection": id_obj,
        "exhausted_retry": id_exh1, "exhausted_no_progress": id_exh2, "failed": id_fail,
        "terminal_failure": id_term, "budget_restored": id_rest,
        "rescan_retired_user": id_rescan1, "rescan_retired_marker": id_rescan2,
        "second_home_cli": id_cli, "disabled_conversation": id_off,
    }

def _populate_advanced(paths, tag: str, rec_ids: dict, desktop_key: str) -> dict | None:
    if tag not in WITH_ADVANCED:
        return None
    from antigravity_auto_resume_advanced.state import AdvancedState
    from antigravity_auto_resume_advanced.vocabulary import OptionKey, WordingKey

    adv = AdvancedState(paths, clock=lambda: NOW)
    try:
        gen = adv.set_global_hourly(18, generation=0, actor="dashboard", at=NOW - 3000.0)
        for cap, rev in (("prompt_queue", 4), ("pool_switch", 1)):
            _, gen = adv.move(cap, "armed", actor="dashboard", revision=rev, warnings=(), generation=gen, at=NOW - 2900.0)
        gen = adv.set_option("pool_switch", OptionKey.POOL_MIN_PERCENT, 20, generation=gen, actor="dashboard", at=NOW - 2800.0)
        gen = adv.set_wording("pool_switch", WordingKey.POOL_SWITCH_TO_CLAUDE,
                              "Continue on Claude while Gemini resets.", generation=gen, actor="dashboard", at=NOW - 2700.0)
        adv.set_keep_on("prompt_queue", True, actor="dashboard", generation=gen, at=NOW - 2500.0)

        adv.add_prompt(_tid(40), "Run the integration checks once the current turn finishes.", "after_turn", now=NOW - 600.0)
        p2 = adv.add_prompt(_tid(41), "Summarize the diff and list any remaining TODO items.", "at_time", at=NOW - 60.0, now=NOW - 500.0)
        adv_rec_id = hashlib.sha256(b"advanced-queued-prompt-record-1").hexdigest()
        assert adv.add_record(adv_rec_id, "prompt_queue", _tid(41), at=NOW - 60.0)
        adv.change_prompt(p2, state="ready", record_id=adv_rec_id, due_at=NOW - 60.0)
        assert adv.record_pool_switch(rec_ids["submitting_model_switch"], _tid(33), home_key=desktop_key,
                                      from_model="gemini-2.5-pro", from_pool="gemini",
                                      to_model="claude-sonnet-4-5", to_pool="claude_gpt", at=NOW - 4.0)
        adv.close()
        adv = AdvancedState(paths, clock=lambda: NOW)
        assert [p["state"] for p in adv.prompts(pending=None)] == ["waiting", "ready"]
        facts = {
            "meta": {"fn": "AdvancedState.meta", "value": adv.meta()},
            "arming": {"fn": "AdvancedState.arming", "value": adv.arming()},
            "options": {"fn": "AdvancedState.options", "value": {"pool_switch": adv.options("pool_switch")}},
            "wordings": {"fn": "AdvancedState.wordings", "value": {"pool_switch": adv.wordings("pool_switch")}},
            "prompts": {"fn": "AdvancedState.prompts", "value": adv.prompts(pending=None)},
            "records": {"fn": "AdvancedState.records_on", "value": adv.records_on(_tid(41))},
            "pool_switch": {"fn": "AdvancedState.pool_switch_for",
                            "value": adv.pool_switch_for(rec_ids["submitting_model_switch"])},
        }
    finally:
        adv.close()
    facts["sqlite"] = _dump_sqlite(paths.advanced_dir / "advanced.sqlite", paths.advanced_dir / "advanced.sql")
    return facts

def _populate_relay_and_plugin(out_dir: Path, unpacked: Path, tag: str, relay, store, rec_ids) -> dict:
    spec = importlib.util.spec_from_file_location("run_relay", unpacked / "antigravity-plugin/sidecars/relay/run_relay.py")
    run_relay = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(run_relay)
    root = relay.relay_directory(relay.relay_root(out_dir), create=True)
    with mock.patch("time.time", lambda: RELAY_STARTED), mock.patch.object(run_relay, "desktop_liveness", lambda: lambda: True):
        worker = run_relay.Relay(relay, root, (EXAMPLE_DESKTOP + r"\bin\language_server.exe", "agentapi"),
                                 SimpleNamespace(is_set=lambda: False))
    with mock.patch("time.time", lambda: NOW - 1.0), mock.patch("os.getpid", lambda: PID):
        worker.beat(tag.lstrip("v"))

    from antigravity_auto_resume.antigravity import source

    def publish(key, age, **options):
        row = store.get(key)
        before = set(worker.requests.iterdir())
        # Stop the sender at its first poll, after the real atomic publication.
        with (mock.patch("time.time", return_value=NOW - age),
              mock.patch.object(relay, "read_json", side_effect=InterruptedError)):
            try:
                result = relay.request_send(row["thread_id"], "Continue.\n\n" + row["marker"],
                                            timeout=30, home=out_dir, target_home=Path(EXAMPLE_DESKTOP),
                                            app_identity=(PID, RELAY_STARTED), **options)
            except InterruptedError:
                path, = set(worker.requests.iterdir()) - before
                return path
            raise RuntimeError(result)

    pending_ids = [publish(rec_ids["submitting"], 2).stem]
    if tag in WITH_ADVANCED:
        pending_ids.append(publish(rec_ids["submitting_model_switch"], 2, model="claude-sonnet-4-5").stem)

    key = rec_ids["relay_sent"]
    sent = publish(key, 4)
    expired = publish(rec_ids["relay_expired"], 45)
    with (mock.patch("time.time", return_value=NOW - 1), mock.patch("os.getpid", return_value=PID),
          mock.patch.object(relay.paths, "default_home", return_value=Path(EXAMPLE_DESKTOP)),
          mock.patch.object(relay.paths, "resolve_home", return_value=Path(EXAMPLE_DESKTOP)),
          mock.patch.object(relay, "conversation_is_idle", return_value=True),
          mock.patch.object(source, "AntigravitySource") as fake_source,
          mock.patch.object(worker, "_plugin_enabled", return_value=True),
          mock.patch.object(run_relay.subprocess, "Popen") as child):
        fake_source.return_value.failure_matches.return_value = True
        child.return_value.wait.return_value = 0
        worker.handle(sent)
        worker.handle(expired)
        for path, expected in ((sent, "sent"), (expired, "expired")):
            assert relay.read_json(worker.results / path.name)["outcome"] == expected
        child.assert_called_once()
    attempt, = set(worker.claims.iterdir()) - {worker.claims / p.stem for p in (sent, expired)}
    row = store.get(key)
    assert store.correlate(key, _turn(134), NOW, status="inProgress", state="turn_started")
    assert store.release_claim(rec_ids["relay_expired"], "waiting_retry", "queue_process_not_started", NOW)

    templates = unpacked / "release/payload/app/antigravity-plugin"
    rendered = relay.render_plugin_commands(templates, Path(EXAMPLE_PLUGIN), home=Path(EXAMPLE_HOME))
    plugin_out = out_dir / "plugin" / "antigravity-auto-resume"
    plugin_out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(templates / "plugin.json", plugin_out / "plugin.json")
    for rel, doc in rendered.items():
        _write_json(plugin_out / rel, doc)
    r_state, r_ident = relay.relay_status(home=out_dir)
    takes = [w for w in ("record_claim", "model") if hasattr(relay, "relay_takes") and relay.relay_takes(w, home=out_dir)]
    return {
        "status": {"fn": "antigravity.relay.relay_status", "state": r_state,
                   "identity": list(r_ident) if r_ident else None},
        "takes": {"fn": "antigravity.relay.relay_takes" if tag in WITH_ADVANCED else None, "words": takes},
        "pending_request_ids": pending_ids, "handled_request_ids": {"sent": sent.stem, "expired": expired.stem},
        "attempt_marker": {"fn": "run_relay.Relay.handle", "interruption_id": row["interruption_id"],
                           "submitted_at": row["submitted_at"], "file": attempt.name},
        "plugin_edition": rendered["sidecars/relay/sidecar.json"]["env"]["ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION"],
        "plugin_bound_home": rendered["sidecars/relay/sidecar.json"]["env"]["ANTIGRAVITY_AUTO_RESUME_RELAY_HOME"],
    }

def _unpack(repo: Path, tag: str, src: Path) -> None:
    archive = src.with_suffix(".zip")
    subprocess.run(["git", "--no-optional-locks", "archive", "--format=zip", "-o", str(archive), tag, "src",
                    "advanced/src", "advanced/skills", "antigravity-plugin", "plugin", "skills", "scripts", "build"],
                   cwd=repo, check=True, creationflags=subprocess.CREATE_NO_WINDOW)
    with zipfile.ZipFile(archive) as zf:
        zf.extractall(src)

def _release_app(src: Path, edition: str) -> Path:
    """The program folder of the tag's archive, as far as the plugin is made from it. The release writes the edition
    into the plugin's manifest, so the tree alone does not hold the published one."""
    app = src / "release/payload/app"
    for name in ("src", "skills", "scripts", "plugin", "antigravity-plugin"):
        shutil.copytree(src / name, app / name)
    if edition == "advanced":
        shutil.copytree(src / "advanced/src" / ADVANCED, app / "src" / ADVANCED)
        shutil.copytree(src / "advanced/skills", app / "skills", dirs_exist_ok=True)
    shutil.copyfile(src / "build/plugin-mcp.json", app / ".mcp.json")
    sys.path.insert(0, str(src / "build"))
    try:
        spec = importlib.util.spec_from_file_location("make_release", src / "build/make_release.py")
        make_release = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(make_release)
        make_release.declare_mcp_server(src / "release", edition)
    finally:
        sys.path.pop(0)
    return app

def _run_plugin_worker(app: Path, edition: str) -> None:
    """Install the plugin with the tag's own setup, its commands rendered for the example home. Print its hashes."""
    sys.path.insert(0, str(app / "scripts"))
    import plugin_setup
    from antigravity_auto_resume.antigravity import relay

    assert plugin_setup.edition.name().value == edition
    templates, target = app / "antigravity-plugin", app.parents[2] / "store" / "antigravity-auto-resume"
    rendered = relay.render_plugin_commands(templates, Path(EXAMPLE_PLUGIN), home=Path(EXAMPLE_HOME))
    with contextlib.redirect_stdout(sys.stderr):
        plugin_setup.install_antigravity_plugin(templates, target, rendered, force=False)
    print(json.dumps({p.relative_to(target).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
                      for p in sorted(target.rglob("*")) if p.is_file()}))

def _environment(work: Path, src: Path) -> dict:
    env = {k: v for k, v in os.environ.items() if not k.startswith(("ANTIGRAVITY_", "CODEX_", "PYTHON"))}
    for key in FOLDERS:
        (work / key).mkdir()
        env[key] = str(work / key)
    env.update(PYTHONPATH=str(src), PYTHONUTF8="1", ANTIGRAVITY_HOME=str(work / "HOME/.gemini/antigravity"))
    return env

def _plugins(python: str, script: Path, repo: Path, scratch: Path, out: Path) -> None:
    """The SHA-256 of every file of every published plugin, in each edition it was published in."""
    rows = []
    for tag in PLUGIN_TAGS:
        for edition in ("standard", "advanced") if tag in WITH_ADVANCED else ("standard",):
            with tempfile.TemporaryDirectory(dir=scratch) as folder:
                work = Path(folder)
                _unpack(repo, tag, work / "src")
                app = _release_app(work / "src", edition)
                done = subprocess.run([python, "-B", "-S", str(script), "--_plugin", str(app), edition], cwd=work,
                                      env=_environment(work, app / "src"), check=True, stdout=subprocess.PIPE,
                                      creationflags=subprocess.CREATE_NO_WINDOW)
                rows.append({"tag": tag, "edition": edition, "files": json.loads(done.stdout)})
    with out.open("x", encoding="utf-8", newline="\n") as file:
        file.write(json.dumps({"home": EXAMPLE_HOME, "plugin": EXAMPLE_PLUGIN, "plugins": rows}, indent=1) + "\n")
    print(f"{len(rows)} plugins")

def _run_worker(spec_path: Path) -> None:
    spec = json.loads(spec_path.read_text(encoding="utf-8"))
    tag, out_dir, unpacked = spec["tag"], Path(spec["out"]), Path(spec["unpacked"])
    out_dir.mkdir(parents=True, exist_ok=True)
    serial, tokens = itertools.count(1), itertools.count(1)
    with (mock.patch("time.time", lambda: NOW),
          mock.patch("secrets.token_hex", lambda n=32: hashlib.sha256(str(next(tokens)).encode()).hexdigest()[:2*n]),
          mock.patch("uuid.uuid4", lambda: uuid.UUID(f"f0000000-0000-4000-8000-{next(serial):012x}"))):
        from antigravity_auto_resume import config, machine, oncewords, projects
        from antigravity_auto_resume.antigravity import paths as ag_paths, relay
        from antigravity_auto_resume.domain import ids
        from antigravity_auto_resume.store import Store

        paths = config.Paths(out_dir)
        paths.claim_home()
        paths.ensure()
        desktop_record_key = ag_paths.record_home_key(Path(EXAMPLE_DESKTOP))
        desktop_relay_key = relay._home_key(Path(EXAMPLE_DESKTOP))
        if tag in WITH_ADVANCED:
            from antigravity_auto_resume_advanced.engine import cli_sessions
            cli_home_key = cli_sessions.home_key(Path(EXAMPLE_CLI))
            cli_key_fn = "antigravity_auto_resume_advanced.engine.cli_sessions.home_key"
        else:
            cli_home_key = hashlib.sha256(b"antigravity-cli\0" + os.fsencode(os.path.normcase(EXAMPLE_CLI))).hexdigest()
            cli_key_fn = "sha256('antigravity-cli\\0' + normcase(path))"

        project_key = projects.key_for(None, EXAMPLE_WORKSPACE)
        custom_settings = {
            "max_recovery_attempts": 6, "max_no_progress": 4, "max_chain_continuations": 8,
            "detection_lookback_hours": 12.0,
            "theme": "dark", "panel_theme": "light", "design": "classic", "reduce_motion": True,
            "interface_language": "en", "continuation_language": "en", "continuation_style": "detailed",
            "recover_timeout": False, "notify_needs_you": True, "stall_after": "m15", "status_file": True,
            "quiet_hours_start": "23:00", "quiet_hours_end": "07:00", "quiet_hours_days": "weekdays",
            "objection_minutes": 10, "task_changed_guard": "hold", "retry_jitter": True,
            "project_keys_always": project_key,
        }
        if tag in WITH_ADVANCED:
            custom_settings.update({
                "continuation_style": "custom", "custom_message_mode": "per_reason", "custom_message": "Continue from the last verified step.",
                "custom_message_usage_limit": "Quota reset reached; continue where you left off.",
                "custom_message_by_thread": {_tid(1): "Focus on the failing unit test first."},
            })
        config.save_settings(paths, custom_settings)

        with Store(paths.state_dir, migrate=True, clock=lambda: NOW) as store:
            rec_ids = _populate_store(store, tag, ids, machine, desktop_record_key, cli_home_key)
            adv_facts = _populate_advanced(paths, tag, rec_ids, desktop_record_key)
            relay_facts = _populate_relay_and_plugin(
                out_dir, unpacked, tag, relay, store, rec_ids)

        with Store(paths.state_dir, check=True, clock=lambda: NOW) as store:
            all_rows = store.all_records()
            assert {r["state"] for r in all_rows} == machine.STATES - {"resumed"}
            assert store.get(rec_ids["chain_child"])["parent_interruption_id"] == rec_ids["chain_parent"]
            assert store.get(rec_ids["due"])["next_retry_at"] <= NOW
            assert store.get(rec_ids["submitting"])["submitted_at"] == NOW - 5
            assert store.get(rec_ids["chain_parent"])["recovery_turn_id"] == _turn(105)
            assert {r["blocked_pool"] for r in all_rows} == {"gemini", "claude_gpt", "unknown"}
            assert store.settings()["enabled"] and not store.thread_enabled(_tid(19))
            store_facts = {
                "schema_version": {"fn": "Store.schema_version", "value": store.schema_version()},
                "readable_from": {"fn": "Store.readable_from", "value": store.readable_from()},
                "consent": {"fn": "Store.settings", "value": store.settings()},
                "disabled_conversations": {"fn": "Store.disabled_threads", "value": sorted(store.disabled_threads())},
                "conversation_tiers": {"fn": "Store.thread_tiers", "value": dict(sorted(store.thread_tiers().items()))},
                "events": {"fn": "Store.events", "value": store.events()},
                "pending_ids": {"fn": "Store.pending", "value": [r["interruption_id"] for r in store.pending()]},
                "usage_checks_asked": {"fn": "Store.usage_checks_asked", "value": store.usage_checks_asked(NOW)},
                "named_records": rec_ids,
                "records": {"fn": "Store.all_records + machine.describe", "count": len(all_rows),
                            "items": [{**r, "described": machine.describe(r)} for r in all_rows]},
            }
        oncewords.OnceWords.of(paths).put(rec_ids["waiting_reset"], "Double-check the edge cases.", now=NOW - 120.0)
        relay.RelaySeen(paths.relay_seen_file, tag.lstrip("v")).look(True, True)
        store_facts["sqlite"] = _dump_sqlite(paths.state_dir / "state.sqlite", paths.state_dir / "state.sql")

        facts = {
            "tag": tag, "version": tag.lstrip("v"), "edition": "advanced" if tag in WITH_ADVANCED else "standard", "now": NOW,
            "example_paths": {"home": EXAMPLE_HOME, "desktop": EXAMPLE_DESKTOP, "cli": EXAMPLE_CLI,
                              "plugin": EXAMPLE_PLUGIN, "workspace": EXAMPLE_WORKSPACE},
            "home_keys": {
                "desktop_record": {"fn": "antigravity.paths.record_home_key", "value": desktop_record_key},
                "desktop_relay": {"fn": "antigravity.relay._home_key", "value": desktop_relay_key},
                "cli_record": {"fn": cli_key_fn, "value": cli_home_key},
                "project_key": {"fn": "projects.key_for", "value": project_key},
            },
            "store": store_facts,
            "settings": {"fn": "config.load_settings", "value": config.load_settings(paths)},
            "config_files": {
                "relay_seen": {"fn": "antigravity.relay.read_relay_seen", "value": relay.read_relay_seen(paths.relay_seen_file)},
                "once_words": {"fn": "oncewords.OnceWords.held", "value": oncewords.OnceWords.of(paths).held()},
                "owner_markers": {"fn": "config.Paths.owns_home + owns", "home": paths.owns_home(),
                                  "config": paths.owns(paths.state_dir), "logs": paths.owns(paths.logs_dir),
                                  "advanced": paths.owns(paths.advanced_dir) if tag in WITH_ADVANCED else False},
            },
            "relay": relay_facts,
            "advanced": adv_facts,
        }
        for key, value in custom_settings.items():
            assert facts["settings"]["value"][key] == value, key
        # Keep each event and interruption on one line, even with a nested gate vector.
        def encode(value, depth=0):
            if depth < 4 and isinstance(value, dict) and len(value) > 1:
                parts = [json.dumps(k) + ": " + encode(v, depth + 1) for k, v in sorted(value.items())]
                pad = "  " * depth
                return "{\n" + ",\n".join(pad + "  " + line for line in parts) + "\n" + pad + "}"
            if isinstance(value, list) and len(value) > 10:
                pad = "  " * depth
                return "[\n" + ",\n".join(pad + "  " + encode(v, 5) for v in value) + "\n" + pad + "]"
            return json.dumps(value, sort_keys=True, allow_nan=False)

        (out_dir / "facts.json").write_text(encode(facts) + "\n", encoding="utf8", newline="\n")

def _check_fixture(stage, forbidden):
    # Check raw, slash-normalized and JSON-escaped spellings, including SQLite pages.
    needles = [variant.encode(enc).lower() for path in forbidden if path
               for variant in (path, path.replace("\\", "/"), path.replace("\\", "\\\\"))
               for enc in ("utf8", "utf-16le", "utf-16be")]
    total = 0
    for file in stage.rglob("*"):
        if file.is_file():
            data = file.read_bytes().lower()
            total += len(data)
            if file.name.endswith(("-wal", "-shm", "-journal", ".tmp", ".part")) or any(x in data for x in needles):
                raise ValueError(f"Sidecar or host path in {file.relative_to(stage)}")
    if total >= 1_000_000:
        raise ValueError(f"Fixture too large: {total}")
    return total

def main():
    if sys.argv[1:2] == ["--_worker"]:
        _run_worker(Path(sys.argv[2]))
        return
    if sys.argv[1:2] == ["--_plugin"]:
        _run_plugin_worker(Path(sys.argv[2]), sys.argv[3])
        return
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--python", default=sys.executable)
    parser.add_argument("--tag", choices=TAGS)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--home", action="store_true", help="build a home from the kept fixture instead")
    parser.add_argument("--plugins", action="store_true", help="write the hashes of every published plugin instead")
    args = parser.parse_args()
    if not args.plugins and args.tag is None:
        parser.error("--tag is needed for a sample")
    if args.home:
        _home_from(Path(__file__).resolve().parent / args.tag, args.out)
        return
    script = Path(__file__).resolve()
    repo = script.parents[3]
    scratch = repo / "rust/target/scratch"
    scratch.mkdir(parents=True, exist_ok=True)
    if args.plugins:
        _plugins(args.python, script, repo, scratch, args.out)
        return
    with tempfile.TemporaryDirectory(dir=scratch) as folder:
        work = Path(folder)
        src, stage, spec = work / "src", work / "out", work / "spec.json"
        _unpack(repo, args.tag, src)
        _release_app(src, "advanced" if args.tag in WITH_ADVANCED else "standard")
        if args.tag in WITH_ADVANCED:
            shutil.copytree(src / "advanced/src" / ADVANCED, src / "src" / ADVANCED)
        _write_json(spec, dict(tag=args.tag, out=str(stage), unpacked=str(src)))
        env = _environment(work, src / "src")
        env["ANTIGRAVITY_AUTO_RESUME_HOME"] = str(stage)
        subprocess.run([args.python, "-B", "-S", str(script), "--_worker", str(spec)], cwd=work, env=env,
                       check=True, creationflags=subprocess.CREATE_NO_WINDOW)
        forbidden = [str(repo), str(work), *(os.getenv(k) for k in FOLDERS[:4]), os.getenv("USERNAME")]
        _check_fixture(stage, forbidden)
        _as_kept(stage, work)
        total = _check_fixture(stage, forbidden)
        shutil.copytree(stage, args.out)
        print(f"{args.tag}: {total} bytes")


if __name__ == "__main__":
    main()
