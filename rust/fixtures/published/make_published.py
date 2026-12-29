"""Generate published 0.1.0, 0.1.1 and 0.1.2 store and settings fixtures using each tag's own code."""
from __future__ import annotations

import argparse
import contextlib
import hashlib
import importlib.util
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

TAGS = ("v0.1.0", "v0.1.1", "v0.1.2")
NOW = 1767000000.0  # 2025-12-29T09:20:00Z, fixed for reproducible fixtures.
PID = 4242
RELAY_STARTED = NOW - 100.0
MAX_FIXTURE_BYTES = 1024 * 1024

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
    with sqlite3.connect(db_path) as conn:
        uv = conn.execute("PRAGMA user_version").fetchone()[0]
        aid = conn.execute("PRAGMA application_id").fetchone()[0]
        lines = [f"-- PRAGMA user_version = {uv};", f"-- PRAGMA application_id = {aid};", *conn.iterdump()]
    sql_path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    return {"user_version": uv, "application_id": aid}


def _write_json(path: Path, value: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(value, indent=2, sort_keys=True, allow_nan=False, ensure_ascii=False) + "\n"
    path.write_text(text, encoding="utf-8", newline="\n")


def _load_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _install_journal() -> dict:
    """Shape written by build/install/install.ps1 Write-CopyJournal before moving app/ and runtime/ aside."""
    stamp = "20251229092000"
    return {
        "version": 1, "written": "2025-12-29T09:20:00+00:00", "home": EXAMPLE_HOME, "copied": False,
        "moved": [
            {"name": "app", "target": EXAMPLE_HOME + r"\app", "movedAside": EXAMPLE_HOME + f"\\app.old-{stamp}"},
            {"name": "runtime", "target": EXAMPLE_HOME + r"\runtime", "movedAside": EXAMPLE_HOME + f"\\runtime.old-{stamp}"},
        ],
    }


def _populate_store(store, tag: str, ids, machine, desktop_key: str, cli_key: str) -> dict:
    """Populate state.sqlite through Store's public methods across every writable state and pool."""
    store.set_enabled(True, NOW - 7200.0)
    store.set_thread_enabled(_tid(19), False, actor="gui", at=NOW - 3600.0)
    store.set_thread_tier(_tid(9), "ask_first", NOW - 3500.0, actor="gui")
    store.enrol_conversation(_tid(31), "objection", NOW - 3300.0)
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

    # Hidden terminal failure first, so history contains both hidden and visible rows.
    id_term = reg(14, 2, NOW - 4000.0, cat="timeout", ltype=None, state="waiting_backoff", pool="claude_gpt")
    store.update(id_term, at=NOW - 3900.0, state="terminal_failure", last_error="unsupported_failure", outcome_at=NOW - 3900.0)
    store.hide_history(NOW - 3800.0, actor="gui")

    # Waiting for reset (postponed, task_print, context_tokens, retry_now, usage check), temp fault, due.
    tp = hashlib.sha256(b"model=gemini-2.5-pro\napproval=-\nhead=none").hexdigest()
    id_wait = reg(1, 4, NOW - 1200.0, reset=NOW + 3600.0, nra=NOW + 3600.0, task_print=tp, context_tokens=48200)
    store.postpone(id_wait, _tid(1), NOW + 7200.0, NOW - 600.0, actor="gui")
    store.request_retry_now(id_wait, NOW - 300.0, actor="gui")
    store.ask_usage_check(id_wait, NOW - 10.0)

    id_temp = reg(2, 6, NOW - 900.0, cat="server_5xx", ltype=None, state="waiting_backoff", nra=NOW + 180.0, pool="claude_gpt")
    id_due = reg(3, 8, NOW - 1500.0, reset=NOW - 60.0, state="waiting_poll", nra=NOW - 30.0)
    gates_due = {g: machine.gate(machine.PASS) for g in
                 ("consent", "submission_safe", "schedule", "chain_budget", "attempt_budget", "no_progress_budget")}
    gates_due["usage"] = machine.gate(machine.WAIT, "usage_unknown")
    store.record_gates(id_due, gates_due, NOW - 20.0)
    store.rescan_apply(id_due, store.get(id_due), "rechecked", NOW - 15.0, actor="gui")

    # Remaining waiting states (including unknown pool and released claim -> waiting_retry).
    for n, st, err, pool in ((20, "waiting_for_app", "app_not_running", "gemini"),
                             (21, "waiting_for_loaded_thread", "notLoaded", "claude_gpt"),
                             (22, "waiting_for_usage", "usage_unknown", "unknown")):
        k = reg(n, 2, NOW - 800.0 + n, reset=NOW - 10.0, state="waiting_poll", pool=pool)
        store.update(k, at=NOW - 750.0 + n, state=st, last_error=err)
    id_retry = reg(23, 2, NOW - 740.0, cat="network_transient", ltype=None, state="waiting_backoff")
    assert store.reserve_detailed(id_retry, NOW - 730.0, limits=limits)[0]
    assert store.release_claim(id_retry, "waiting_retry", "queue_process_not_started", NOW - 725.0, next_retry_at=NOW + 120.0)

    # Durable claim (`submitting`), plus a second submitting record in v0.1.2 for pool_switch.
    id_sub = reg(4, 10, NOW - 600.0, reset=NOW - 60.0, state="waiting_poll")
    assert store.reserve_detailed(id_sub, NOW - 5.0, limits=limits)[0]
    id_msw = None
    if tag == "v0.1.2":
        id_msw = reg(33, 4, NOW - 550.0, reset=NOW - 30.0, state="waiting_poll")
        assert store.reserve_detailed(id_msw, NOW - 4.0, limits=limits)[0]

    # In-flight (`queued`, `withdrawn_unconfirmed`) and observing (`turn_started`, `turn_completed`).
    id_q = reg(24, 4, NOW - 700.0, reset=NOW - 50.0, state="waiting_poll", pool="claude_gpt")
    assert store.reserve_detailed(id_q, NOW - 650.0, limits=limits)[0]
    store.update(id_q, at=NOW - 645.0, state="queued", queue_id=_qid(1), first_queued_at=NOW - 645.0)
    id_wd = reg(25, 4, NOW - 680.0, reset=NOW - 40.0, state="waiting_poll")
    assert store.reserve_detailed(id_wd, NOW - 640.0, limits=limits)[0]
    store.update(id_wd, at=NOW - 630.0, state="withdrawn_unconfirmed", withdraw_reason="paused",
                 withdrawn_at=NOW - 630.0, withdraw_deleted=True)
    id_ts = reg(26, 4, NOW - 660.0, reset=NOW - 30.0, state="waiting_poll")
    assert store.reserve_detailed(id_ts, NOW - 620.0, limits=limits)[0]
    assert store.correlate(id_ts, _turn(126), NOW - 610.0, status="inProgress", state="turn_started")
    id_tc = reg(27, 4, NOW - 650.0, reset=NOW - 30.0, state="waiting_poll", pool="claude_gpt")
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

    store.raise_notice(ids.stalled_id(_tid(1), _turn(1), desktop_key), _tid(1), "stalled", NOW - 200.0)
    usage_windows = [
        {"bucket": "gemini", "window": "primary", "used_percent": 100.0, "window_minutes": 300, "reset_at": int(NOW + 3600)},
        {"bucket": "claude_gpt", "window": "primary", "used_percent": 35.0, "window_minutes": 300, "reset_at": int(NOW + 7200)},
    ]
    store.heartbeat(
        NOW - 5.0, pid=PID, session_id="session-example-0001", started_at=NOW - 3600.0, ok=True,
        engine_state="verified", code_version=tag.lstrip("v"), usage=(NOW - 30.0, usage_windows),
        memory_peak=42 * 1024 * 1024, sign_in="0123456789abcdef", booted_at=NOW - 86400.0,
        homes=[{"key": "", "state": "ok"}, {"key": cli_key, "state": "ok"}],
    )
    return {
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
    if tag != "v0.1.2":
        return None
    from antigravity_auto_resume_advanced.state import AdvancedState
    from antigravity_auto_resume_advanced.vocabulary import OptionKey, OverrideKind, WordingKey

    adv = AdvancedState(paths, clock=lambda: NOW)
    try:
        gen = adv.set_global_hourly(18, generation=0, actor="dashboard", at=NOW - 3000.0)
        for cap, rev in (("prompt_queue", 4), ("pool_switch", 1), ("other_sessions", 2), ("usage_meter", 3)):
            _, gen = adv.move(cap, "armed", actor="dashboard", revision=rev, warnings=(), generation=gen, at=NOW - 2900.0)
        gen = adv.set_option("pool_switch", OptionKey.POOL_MIN_PERCENT, 20, generation=gen, actor="dashboard", at=NOW - 2800.0)
        gen = adv.set_wording("pool_switch", WordingKey.POOL_SWITCH_TO_CLAUDE,
                              "Continue on Claude while Gemini resets.", generation=gen, actor="dashboard", at=NOW - 2700.0)
        gen = adv.set_wording("pool_switch", WordingKey.POOL_SWITCH_TO_GEMINI,
                              "Continue on Gemini while Claude resets.", generation=gen, actor="dashboard", at=NOW - 2600.0)
        gen = adv.set_keep_on("prompt_queue", True, actor="dashboard", generation=gen, at=NOW - 2500.0)

        p1 = adv.add_prompt(_tid(40), "Run the integration checks once the current turn finishes.", "after_turn", now=NOW - 600.0)
        p2 = adv.add_prompt(_tid(41), "Summarize the diff and list any remaining TODO items.", "at_time", at=NOW - 60.0, now=NOW - 500.0)
        adv_rec_id = hashlib.sha256(b"advanced-queued-prompt-record-1").hexdigest()
        assert adv.add_record(adv_rec_id, "prompt_queue", _tid(41), at=NOW - 60.0)
        adv.change_prompt(p2, state="ready", record_id=adv_rec_id, due_at=NOW - 60.0)
        p3 = adv.add_prompt(_tid(42), "Daily check: review open build warnings.", "recurring",
                            at=NOW + 3600.0, every="day", occurrences=5, while_running="wait", now=NOW - 400.0)

        assert adv.record_pool_switch(rec_ids["submitting_model_switch"], _tid(33), home_key=desktop_key,
                                      from_model="gemini-2.5-pro", from_pool="gemini",
                                      to_model="claude-sonnet-4-5", to_pool="claude_gpt", at=NOW - 4.0)
        assert adv.record_pool_switch(rec_ids["chain_parent"], _tid(5), home_key=desktop_key,
                                      from_model="gemini-2.5-pro", from_pool="gemini",
                                      to_model="claude-sonnet-4-5", to_pool="claude_gpt", at=NOW - 1900.0)
        assert adv.update_pool_switch(rec_ids["chain_parent"], state="verified",
                                      answer_model="claude-sonnet-4-5", verified_at=NOW - 1850.0)
        adv.save_meter([
            {"bucket": "gemini", "window_minutes": 300, "used_percent": 92.0, "reset_at": int(NOW + 3600)},
            {"bucket": "claude_gpt", "window_minutes": 300, "used_percent": 35.0, "reset_at": int(NOW + 7200)},
        ], at=NOW - 30.0)
        adv.mark_meter("gemini", 300, warned_reset_at=int(NOW + 3600), at=NOW - 25.0)
        adv.add_override(rec_ids["waiting_reset"], "send_now", OverrideKind.FORCE_ONCE, at=NOW - 20.0)

        facts = {
            "meta": {"fn": "AdvancedState.meta", "value": adv.meta()},
            "arming": {"fn": "AdvancedState.arming", "value": {
                k: {**v, "state": str(v["state"]), "actor": str(v["actor"]) if v["actor"] else None,
                    "reason": str(v["reason"]) if v["reason"] else None, "warnings": [str(w) for w in v["warnings"]]}
                for k, v in sorted(adv.arming().items())}},
            "options": {"fn": "AdvancedState.options", "value": {
                c: {str(k): val for k, val in sorted(adv.options(c).items(), key=lambda x: str(x[0]))}
                for c in ("pool_switch", "usage_meter", "other_sessions")}},
            "wordings": {"fn": "AdvancedState.wordings", "value": {
                "pool_switch": {str(k): val for k, val in sorted(adv.wordings("pool_switch").items())}}},
            "prompts": {"fn": "AdvancedState.prompts", "value": adv.prompts(pending=None)},
            "records": {"fn": "AdvancedState.records_on", "value": adv.records_on(_tid(41))},
            "pool_switches": {"fn": "AdvancedState.pool_switch_for", "value": {
                "submitting": adv.pool_switch_for(rec_ids["submitting_model_switch"]),
                "verified": adv.pool_switch_for(rec_ids["chain_parent"])}},
            "meter": {"fn": "AdvancedState.meter", "value": {f"{b}:{m}": row for (b, m), row in sorted(adv.meter().items())}},
            "overrides": {"fn": "AdvancedState.overrides_for", "value": adv.overrides_for(rec_ids["waiting_reset"])},
            "ready_record_id": adv_rec_id, "ready_thread_id": _tid(41), "prompt_ids": [p1, p2, p3],
        }
    finally:
        adv.close()
    facts["sqlite"] = _dump_sqlite(paths.advanced_dir / "advanced.sqlite", paths.advanced_dir / "advanced.sql")
    return facts


def _populate_relay_and_plugin(out_dir: Path, unpacked: Path, tag: str, relay, ids, store,
                               rec_ids: dict, adv_facts: dict | None, desktop_relay_key: str) -> dict:
    run_relay = _load_module("run_relay", unpacked / "antigravity-plugin" / "sidecars" / "relay" / "run_relay.py")
    root = relay.relay_directory(relay.relay_root(out_dir), create=True)
    with mock.patch("time.time", lambda: RELAY_STARTED), mock.patch.object(run_relay, "desktop_liveness", lambda: (lambda: True)):
        worker = run_relay.Relay(relay, root, (EXAMPLE_DESKTOP + r"\bin\language_server.exe", "agentapi"),
                                 SimpleNamespace(is_set=lambda: False))
    with mock.patch("time.time", lambda: NOW - 1.0), mock.patch("os.getpid", lambda: PID):
        worker.beat(tag.lstrip("v"))

    def make_req(req_id, thread, text, created, expires, model=None, record_claim=None):
        row = {"format": relay.REQUEST_FORMAT, "request_id": req_id, "conversation_id": thread, "text": text,
               "relay_identity": [PID, RELAY_STARTED], "target_home_key": desktop_relay_key,
               "created_at": created, "expires_at": expires}
        if model is not None:
            row["model"] = model
        if record_claim is not None:
            row["record_claim"] = record_claim
        return row

    req_pending = "a0000000000000000000000000000001"
    sub_row = store.get(rec_ids["submitting"])
    relay.atomic_json(worker.requests / f"{req_pending}.json", make_req(
        req_pending, sub_row["thread_id"], "Continue where you left off.\n\n" + sub_row["marker"], NOW - 2.0, NOW + 28.0))
    pending_ids = [req_pending]
    if tag == "v0.1.2":
        req_model, req_record = "a0000000000000000000000000000002", "a0000000000000000000000000000003"
        msw_row, adv_id = store.get(rec_ids["submitting_model_switch"]), adv_facts["ready_record_id"]
        relay.atomic_json(worker.requests / f"{req_model}.json", make_req(
            req_model, msw_row["thread_id"], "Continue on Claude while Gemini resets.\n\n" + msw_row["marker"],
            NOW - 2.0, NOW + 28.0, model="claude-sonnet-4-5"))
        relay.atomic_json(worker.requests / f"{req_record}.json", make_req(
            req_record, adv_facts["ready_thread_id"],
            "Summarize the diff and list any remaining TODO items.\n\n" + ids.short_marker(adv_id),
            NOW - 2.0, NOW + 28.0, record_claim={"record_id": adv_id, "claimed_at": NOW - 5.0}))
        pending_ids.extend([req_model, req_record])

    # Run Relay.handle on one valid request (mocked child exit 0) and one expired request.
    req_sent, req_exp = "b0000000000000000000000000000001", "b0000000000000000000000000000002"
    parent_row = store.get(rec_ids["chain_parent"])
    sent_path, exp_path = worker.requests / f"{req_sent}.json", worker.requests / f"{req_exp}.json"
    relay.atomic_json(sent_path, make_req(
        req_sent, parent_row["thread_id"], "Continue the previous step.\n\n" + parent_row["marker"], NOW - 4.0, NOW + 26.0))
    attempt_name = worker._attempt_path(parent_row["interruption_id"], parent_row["submitted_at"]).name

    @contextlib.contextmanager
    def _permit_once(_req):
        with worker._attempt(parent_row["interruption_id"], parent_row["submitted_at"]) as problem:
            yield problem

    fake_child = SimpleNamespace(wait=lambda timeout=None: 0)
    with (mock.patch("time.time", lambda: NOW - 1.0), mock.patch("os.getpid", lambda: PID),
          mock.patch.object(relay.paths, "default_home", lambda: Path(EXAMPLE_DESKTOP)),
          mock.patch.object(relay, "conversation_is_idle", lambda _h, _c: True),
          mock.patch.object(worker, "_permit", _permit_once), mock.patch.object(worker, "_plugin_enabled", lambda: True),
          mock.patch.object(run_relay.subprocess, "Popen", lambda *_a, **_k: fake_child)):
        worker.handle(sent_path)

    relay.atomic_json(exp_path, make_req(
        req_exp, sub_row["thread_id"], "Continue where you left off.\n\n" + sub_row["marker"], NOW - 40.0, NOW - 10.0))
    with mock.patch("time.time", lambda: NOW - 1.0), mock.patch("os.getpid", lambda: PID):
        worker.handle(exp_path)
    with mock.patch("time.time", lambda: NOW - 0.5):
        relay.record_stop(out_dir)

    templates = unpacked / "antigravity-plugin"
    rendered = relay.render_plugin_commands(templates, Path(EXAMPLE_PLUGIN), home=Path(EXAMPLE_HOME))
    plugin_out = out_dir / "plugin" / "antigravity-auto-resume"
    plugin_out.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(templates / "plugin.json", plugin_out / "plugin.json")
    for rel, doc in rendered.items():
        _write_json(plugin_out / rel, doc)
    _write_json(out_dir / "plugin" / "config.json", {"plugins": {"antigravity-auto-resume": {"enabled": True}}})

    with mock.patch("time.time", lambda: NOW):
        r_state, r_ident = relay.relay_status(home=out_dir)
        takes = [w for w in ("record_claim", "model") if hasattr(relay, "relay_takes") and relay.relay_takes(w, home=out_dir)]
    return {
        "status": {"fn": "antigravity.relay.relay_status", "state": r_state,
                   "identity": list(r_ident) if r_ident else None},
        "takes": {"fn": "antigravity.relay.relay_takes" if tag == "v0.1.2" else None, "words": takes},
        "pending_request_ids": pending_ids, "handled_request_ids": {"sent": req_sent, "expired": req_exp},
        "attempt_marker": {"fn": "run_relay.Relay._attempt_path", "interruption_id": parent_row["interruption_id"],
                           "submitted_at": parent_row["submitted_at"], "file": attempt_name},
        "plugin_edition": rendered["sidecars/relay/sidecar.json"]["env"]["ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION"],
        "plugin_bound_home": rendered["sidecars/relay/sidecar.json"]["env"]["ANTIGRAVITY_AUTO_RESUME_RELAY_HOME"],
    }


def _run_worker(spec_path: Path) -> None:
    spec = json.loads(spec_path.read_text(encoding="utf-8"))
    tag, out_dir, unpacked = spec["tag"], Path(spec["out"]), Path(spec["unpacked"])
    out_dir.mkdir(parents=True, exist_ok=True)
    seq = {"u": 0, "s": 0}

    def _uuid4():
        seq["u"] += 1
        return uuid.UUID(f"f0000000-0000-4000-8000-{seq['u']:012x}")

    def _token_hex(nbytes: int | None = None):
        seq["s"] += 1
        size = 32 if nbytes is None else nbytes
        return hashlib.sha256(f"published-secret-{tag}-{seq['s']}".encode("ascii")).hexdigest()[: size * 2]

    with (mock.patch("time.time", lambda: NOW), mock.patch("uuid.uuid4", _uuid4),
          mock.patch("secrets.token_hex", _token_hex)):
        from antigravity_auto_resume import (config, control, jsonfile, machine, oncewords,
                                             poweraction, projects, statusfile)
        from antigravity_auto_resume.antigravity import paths as ag_paths, relay
        from antigravity_auto_resume.compat import desktopdata
        from antigravity_auto_resume.domain import ids, public
        from antigravity_auto_resume.store import Store

        paths = config.Paths(out_dir)
        paths.claim_home()
        paths.ensure()
        desktop_record_key = ag_paths.record_home_key(Path(EXAMPLE_DESKTOP))
        desktop_relay_key = relay._home_key(Path(EXAMPLE_DESKTOP))
        if tag == "v0.1.2":
            from antigravity_auto_resume_advanced.engine import cli_sessions
            cli_home_key = cli_sessions.home_key(Path(EXAMPLE_CLI))
            cli_key_fn = "antigravity_auto_resume_advanced.engine.cli_sessions.home_key"
        else:
            cli_home_key = hashlib.sha256(b"antigravity-cli\0" + os.fsencode(os.path.normcase(EXAMPLE_CLI))).hexdigest()
            cli_key_fn = "sha256('antigravity-cli\\0' + normcase(path))"

        project_key = projects.key_for(None, EXAMPLE_WORKSPACE)
        custom_settings = {
            "max_recovery_attempts": 6, "max_no_progress": 4, "max_chain_continuations": 8,
            "retry_timing": "patient", "detection_lookback_hours": 12.0,
            "theme": "dark", "panel_theme": "light", "design": "classic", "reduce_motion": True,
            "interface_language": "en", "continuation_language": "en", "continuation_style": "detailed",
            "recover_timeout": False, "notify_needs_you": True, "stall_after": "m15", "status_file": True,
            "quiet_hours_start": "23:00", "quiet_hours_end": "07:00", "quiet_hours_days": "weekdays",
            "objection_minutes": 10, "task_changed_guard": "hold", "context_guard": "k200", "retry_jitter": True,
            "always_projects": project_key,
        }
        if tag == "v0.1.2":
            custom_settings.update({
                "custom_message_mode": "custom", "custom_message": "Continue from the last verified step.",
                "custom_message_usage_limit": "Quota reset reached; continue where you left off.",
                "conversation_messages": {_tid(1): "Focus on the failing unit test first."},
            })
        config.save_settings(paths, custom_settings)

        with Store(paths.state_dir, migrate=True, clock=lambda: NOW) as store:
            rec_ids = _populate_store(store, tag, ids, machine, desktop_record_key, cli_home_key)
            all_rows = store.all_records()
            store_facts = {
                "schema_version": {"fn": "Store.schema_version", "value": store.schema_version()},
                "readable_from": {"fn": "Store.readable_from", "value": store.readable_from()},
                "consent": {"fn": "Store.settings", "value": store.settings()},
                "disabled_conversations": {"fn": "Store.disabled_threads", "value": sorted(store.disabled_threads())},
                "conversation_tiers": {"fn": "Store.thread_tiers", "value": dict(sorted(store.thread_tiers().items()))},
                "watcher": {"fn": "Store.watcher_status", "value": store.watcher_status()},
                "failure_marks": {"fn": "Store.failure_marks", "value": store.failure_marks()},
                "pending_ids": {"fn": "Store.pending", "value": [r["interruption_id"] for r in store.pending()]},
                "usage_checks_asked": {"fn": "Store.usage_checks_asked", "value": store.usage_checks_asked(NOW)},
                "named_records": rec_ids,
                "records": {"fn": "Store.all_records + machine.describe", "count": len(all_rows),
                            "items": [{**r, "described": machine.describe(r)} for r in all_rows]},
            }
            adv_facts = _populate_advanced(paths, tag, rec_ids, desktop_record_key)
            relay_facts = _populate_relay_and_plugin(
                out_dir, unpacked, tag, relay, ids, store, rec_ids, adv_facts, desktop_relay_key)

        oncewords.OnceWords.of(paths).put(rec_ids["waiting_reset"], "Double-check the edge cases.", now=NOW - 120.0)
        relay.RelaySeen(paths.relay_seen_file, tag.lstrip("v")).look(True, True)
        ctrl = control.Control(paths)
        ctrl.acknowledge_failure(now=NOW - 60.0)
        with (mock.patch.object(ctrl, "managed", lambda: SimpleNamespace(disable_power_action=False)),
              mock.patch.object(ctrl, "power_port", SimpleNamespace(available=lambda _a: (True, None)))):
            ctrl.arm_power_action({"action": "sleep", "after": "all_recovered", "repeat": "once", "grace_minutes": 5},
                                  actor="dashboard")
        _, pa_doc = ctrl.read_power_action(NOW)
        ctrl.power_show(pa_doc["armed"]["nonce"], {"phase": "waiting", "waiting_for": "recovery_open", "grace_until": None}, now=NOW)
        with Store(paths.state_dir, check=True, clock=lambda: NOW) as store:
            status_doc = statusfile.content(
                now=NOW, version=tag.lstrip("v"), running=True, enabled=True, observe_only=False,
                engine="verified", rows=store.pending(), reading=store.watcher_status()["usage"])
        statusfile.write(paths.status_file, status_doc)
        jsonfile.write_json_atomic(paths.self_check_file, public.self_check_note(NOW - 3600.0, None), "selfcheck.")
        tmp_compat = Path(spec["scratch"]) / "compat-import.json"
        _write_json(tmp_compat, {"format": desktopdata.DESKTOP_DATA_FORMAT, "sequence": 2, "published": "2025-12-20",
                                 "default": "COMPATIBLE", "versions": {"2.38.0": "VERIFIED"}})
        assert desktopdata.import_desktop_data(paths, tmp_compat)["imported"] is True
        _write_json(out_dir / ".antigravity-auto-resume-install-journal.json", _install_journal())
        store_facts["sqlite"] = _dump_sqlite(paths.state_dir / "state.sqlite", paths.state_dir / "state.sql")

        facts = {
            "tag": tag, "version": tag.lstrip("v"), "edition": "advanced" if tag == "v0.1.2" else "standard", "now": NOW,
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
                "failure_seen_at": {"fn": "control.Control.failure_seen_at", "value": ctrl.failure_seen_at()},
                "power_action": {"fn": "control.poweraction.read_file + poweraction.view",
                                 "value": poweraction.view(ctrl.read_power_action(NOW)[1])},
                "desktop_compat": {"fn": "compat.desktopdata.desktop_data", "value": desktopdata.desktop_data(paths)},
                "status_file": {"fn": "statusfile.clean", "value": statusfile.clean(json.loads(paths.status_file.read_text("utf-8")))},
                "self_check": {"fn": "domain.public.self_check",
                               "value": public.self_check(json.loads(paths.self_check_file.read_text("utf-8")), NOW - 3600.0)},
                "owner_markers": {"fn": "config.Paths.owns_home + owns", "home": paths.owns_home(),
                                  "config": paths.owns(paths.state_dir), "logs": paths.owns(paths.logs_dir),
                                  "advanced": paths.owns(paths.advanced_dir) if tag == "v0.1.2" else False},
            },
            "relay": relay_facts,
            "install_journal": {"fn": "build/install/install.ps1 Write-CopyJournal",
                                "value": json.loads((out_dir / ".antigravity-auto-resume-install-journal.json").read_text("utf-8"))},
            "advanced": adv_facts,
        }
        _write_json(out_dir / "facts.json", facts)


def _check_fixture(out_dir: Path, forbidden: list[str]) -> int:
    total, needles = 0, []
    for raw in forbidden:
        if not raw or len(raw) < 3:
            continue
        for text in {raw, raw.lower(), raw.replace("\\", "/"), raw.replace("\\", "/").lower()}:
            for enc in ("utf-8", "utf-16-le", "utf-16-be"):
                needles.append((f"{enc}:{text}", text.encode(enc)))
    for path in sorted(out_dir.rglob("*")):
        if not path.is_file():
            continue
        if path.name.endswith(("-wal", "-shm", "-journal", ".tmp", ".part")):
            raise RuntimeError(f"forbidden SQLite/temp file left behind: {path}")
        data = path.read_bytes()
        total += len(data)
        lower_utf8 = data.lower()
        for label, needle in needles:
            if needle in data or (label.startswith("utf-8:") and needle in lower_utf8):
                raise RuntimeError(f"leaked host path ({label}) in {path}")
    if total >= MAX_FIXTURE_BYTES:
        raise RuntimeError(f"fixture size {total} bytes exceeds {MAX_FIXTURE_BYTES} byte limit")
    return total


def _run_parent(args: argparse.Namespace) -> None:
    repo_root = Path(__file__).resolve().parents[3]
    scratch_root = repo_root / "rust" / "target" / "scratch"
    scratch_root.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix=f"pub-{args.tag}-", dir=scratch_root))
    try:
        unpacked = work / "src"
        zip_path = Path(args.archive) if args.archive else work / f"{args.tag}.zip"
        if not args.archive:
            subprocess.run(["git", "--no-optional-locks", "archive", "--format=zip", "-o", str(zip_path), args.tag],
                           cwd=str(repo_root), check=True, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        with zipfile.ZipFile(zip_path) as zf:
            zf.extractall(unpacked)
        if args.tag == "v0.1.2":
            shutil.copytree(unpacked / "advanced" / "src" / "antigravity_auto_resume_advanced",
                            unpacked / "src" / "antigravity_auto_resume_advanced")
        folders = {k: work / "env" / k for k in ("userprofile", "home", "appdata", "localappdata", "temp")}
        for folder in folders.values():
            folder.mkdir(parents=True, exist_ok=True)
        stage, spec = work / "out", work / "spec.json"
        _write_json(spec, {"tag": args.tag, "out": str(stage), "unpacked": str(unpacked), "scratch": str(work)})
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith(("ANTIGRAVITY_", "CODEX_"))}
        env.update({
            "PYTHONPATH": str(unpacked / "src"), "PYTHONUTF8": "1", "PYTHONDONTWRITEBYTECODE": "1",
            "USERPROFILE": str(folders["userprofile"]), "HOME": str(folders["home"]),
            "APPDATA": str(folders["appdata"]), "LOCALAPPDATA": str(folders["localappdata"]),
            "TEMP": str(folders["temp"]), "TMP": str(folders["temp"]),
            "ANTIGRAVITY_HOME": str(folders["userprofile"] / ".gemini" / "antigravity"),
            "ANTIGRAVITY_AUTO_RESUME_HOME": str(stage),
        })
        done = subprocess.run(
            [args.python, "-B", str(Path(__file__).resolve()), "--_worker", str(spec)],
            cwd=str(work), env=env, capture_output=True, text=True, encoding="utf-8", errors="replace",
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        if done.returncode != 0:
            raise RuntimeError(f"worker failed ({done.returncode}):\n{done.stdout}\n{done.stderr}")
        forbidden = [
            str(repo_root), str(repo_root.name), str(work),
            os.environ.get("USERPROFILE", ""), os.environ.get("USERNAME", ""),
            os.environ.get("HOME", ""), os.environ.get("LOCALAPPDATA", ""), os.environ.get("APPDATA", ""),
        ]
        total = _check_fixture(stage, forbidden)
        out_dir = Path(args.out).resolve()
        if out_dir.exists():
            shutil.rmtree(out_dir)
        shutil.copytree(stage, out_dir)
        print(f"{args.tag}: wrote {out_dir} ({total} bytes)")
    finally:
        shutil.rmtree(work, ignore_errors=True)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Generate published Antigravity Auto Resume store fixtures.")
    parser.add_argument("--python", default=sys.executable)
    parser.add_argument("--tag", choices=TAGS)
    parser.add_argument("--out")
    parser.add_argument("--archive")
    parser.add_argument("--_worker", help=argparse.SUPPRESS)
    args = parser.parse_args(argv)
    if args._worker:
        _run_worker(Path(args._worker))
        return 0
    if not args.tag or not args.out:
        parser.error("--tag and --out are required")
    _run_parent(args)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
