"""Export the 0.1.4 Python MCP server's answers over a made-up home with fixed times.

Runs entirely inside a scratch folder under `rust/target/scratch`, patches time, locale,
registry and process launch so nothing touches this PC, and writes `golden/mcp_014.json`
(under 200 KB) for `tests/mcp_words.rs` to hold the Rust core's MCP server against.
"""
from __future__ import annotations

from contextlib import ExitStack, closing
import json
import os
from pathlib import Path
import shutil
import sqlite3
import sys
import time
from unittest import mock

HERE = Path(__file__).resolve().parent
RUST_ROOT = HERE.parents[2]
REPO_ROOT = RUST_ROOT.parent
OUT_FILE = HERE / "mcp_014.json"
MAX_BYTES = 200_000

# Fixed wall clock (2025-12-29 09:26:40 UTC): not a special holiday, deterministic everywhere.
NOW = 1767000400.0
UNKNOWN_ID = "f" * 64


def _ensure_imports() -> None:
    src = str(REPO_ROOT / "src")
    if src not in sys.path:
        sys.path.insert(0, src)


def _seed_home(home: Path) -> tuple[dict[str, str], list[str]]:
    from antigravity_auto_resume import config, settings
    from antigravity_auto_resume.domain import errors
    from antigravity_auto_resume.store import Store

    paths = config.Paths(home)
    paths.state_dir.mkdir(parents=True, exist_ok=True)
    paths.logs_dir.mkdir(parents=True, exist_ok=True)
    settings.save(paths.settings_file, settings.defaults())

    ids: dict[str, str] = {}
    with closing(Store(paths.state_dir, migrate=True, check=True, clock=lambda: NOW)) as store:
        store.set_enabled(True, NOW - 1000.0)

        def make(label: str, n: int, *, reset_offset: float | None = 3600.0,
                 category: str = "usage_limit") -> tuple[str, str]:
            thread_id = f"11111111-1111-4111-8111-{n:012x}"
            turn_id = f"22222222-2222-4222-8222-{n:012x}"
            row = {
                "thread_id": thread_id,
                "turn_id": turn_id,
                "ordinal": 2,
                "category": category,
                "started_at": NOW - 600.0,
                "completed_at": NOW - 590.0,
                "reset_at": None if reset_offset is None else NOW + reset_offset,
                "limit_type": "five_hour" if category == "usage_limit" else None,
                "uncertain": False,
            }
            key = errors.identify(row)
            row["interruption_id"] = key
            assert store.register(row, NOW - 580.0, conversation_pool="gemini", blocked_pool="gemini")
            ids[label] = key
            ids[label + "_thread"] = thread_id
            return key, thread_id

        # 1. Waiting recovery (usage limit): active waiting row for status/list/timeline/retry/postpone/cancel.
        make("waiting", 1, reset_offset=3600.0)

        # 2. Held waiting recovery: waits for a person so release_hold can accept it.
        held_key, _ = make("held", 2, reset_offset=7200.0)

        # 3. Exhausted recovery: out of attempts so reset_recovery_budget can restore it.
        exh_key, _ = make("exhausted", 3, reset_offset=-60.0)

        # 4. Recovered finished row: for include_finished, statistics, and clear_recovery_history.
        rec_key, _ = make("recovered", 4, reset_offset=-3600.0)
        assert store.reserve(rec_key, NOW - 500.0)
        assert store.correlate(rec_key, "33333333-3333-4333-8333-000000000004", NOW - 490.0, status="inProgress")
        store.update(rec_key, at=NOW - 450.0, state="turn_completed", recovery_turn_status="completed")
        store.update(rec_key, at=NOW - 400.0, state="recovered", outcome_at=NOW - 400.0)

        # 5. Exhausted row already at MAX_BUDGET_RESETS (3): triggers reset_limit refusal.
        lim_key, _ = make("reset_limit", 5, reset_offset=-60.0)

        # 6. Observing recovery (turn_started): triggers observing refusal on retry_now and cancel_requested on cancel.
        obs_key, _ = make("observing", 6, reset_offset=-120.0)
        assert store.reserve(obs_key, NOW - 100.0)
        assert store.correlate(obs_key, "33333333-3333-4333-8333-000000000006", NOW - 90.0, status="inProgress")

    # Apply the hold and exhausted columns cleanly without touching other invariants.
    with closing(sqlite3.connect(paths.state_dir / "state.sqlite")) as db:
        db.execute("UPDATE interruptions SET hold='ask' WHERE interruption_id=?", (held_key,))
        db.execute("UPDATE interruptions SET state='retry_budget_exhausted', recovery_attempts=3 "
                   "WHERE interruption_id=?", (exh_key,))
        db.execute("UPDATE interruptions SET state='retry_budget_exhausted', recovery_attempts=3, "
                   "budget_resets=3 WHERE interruption_id=?", (lim_key,))
        db.commit()
        app_id = db.execute("PRAGMA application_id").fetchone()[0]
        user_ver = db.execute("PRAGMA user_version").fetchone()[0]
        seed_sql = [f"PRAGMA application_id = {app_id};", f"PRAGMA user_version = {user_ver};"] + list(db.iterdump())

    # Sanity-check the seeded DB opens cleanly under 0.1.4 validation.
    with closing(Store(paths.state_dir, migrate=False, check=True, clock=lambda: NOW)) as store:
        assert len(store.all_records()) == 6

    return ids, seed_sql


def _summarize_response(method: str, response: dict) -> dict:
    """Keep full responses except `resources/read` HTML text, which keeps only uri, mimeType and length."""
    if method == "resources/read" and "result" in response:
        result = response["result"]
        contents = []
        for entry in result.get("contents", []):
            item = {k: v for k, v in entry.items() if k != "text"}
            if "text" in entry:
                item["text_len"] = len(entry["text"])
            contents.append(item)
        return {**response, "result": {**result, "contents": contents}}
    return response


def _build_cases(ids: dict[str, str]) -> list[dict]:
    def req(method: str, params: dict, req_id: int = 1) -> dict:
        return {"jsonrpc": "2.0", "id": req_id, "method": method, "params": params}

    def tool(name: str, arguments: dict | None = None) -> dict:
        params: dict = {"name": name}
        if arguments is not None:
            params["arguments"] = arguments
        return req("tools/call", params)

    waiting = ids["waiting"]
    waiting_thread = ids["waiting_thread"]
    held = ids["held"]
    held_thread = ids["held_thread"]
    exhausted = ids["exhausted"]
    reset_limit = ids["reset_limit"]
    observing = ids["observing"]

    return [
        # Protocol handshake and discovery
        {"case": "initialize", "request": req("initialize", {"protocolVersion": "2025-06-18"})},
        {"case": "tools_list", "request": req("tools/list", {})},
        {"case": "resources_list", "request": req("resources/list", {})},
        {"case": "resources_read", "request": req("resources/read", {"uri": "ui://antigravity-auto-resume/settings"})},
        {"case": "resources_read_unknown", "request": req("resources/read", {"uri": "ui://antigravity-auto-resume/unknown"})},
        {"case": "tool_unknown", "request": tool("no_such_tool", {})},

        # Read-only tools (watcher off, active waiting recoveries)
        {"case": "get_status_initial", "request": tool("get_status", {})},
        {"case": "open_settings", "request": tool("open_settings", {})},
        {"case": "list_pending_waiting", "request": tool("list_pending", {})},
        {"case": "list_pending_finished", "request": tool("list_pending", {"include_finished": True})},
        {"case": "list_pending_bad_arg", "request": tool("list_pending", {"include_finished": "yes"})},
        {"case": "get_recovery_statistics_all", "request": tool("get_recovery_statistics", {})},
        {"case": "get_recovery_statistics_days", "request": tool("get_recovery_statistics", {"days": 7})},
        {"case": "get_recovery_statistics_bad_arg", "request": tool("get_recovery_statistics", {"days": 9999})},
        {"case": "get_recovery_timeline_ok", "request": tool("get_recovery_timeline", {"interruption_id": waiting})},
        {"case": "get_recovery_timeline_unknown_id", "request": tool("get_recovery_timeline", {"interruption_id": UNKNOWN_ID})},
        {"case": "preview_recovery_message_ok", "request": tool("preview_recovery_message", {"category": "usage_limit"})},
        {"case": "preview_recovery_message_changes", "request": tool("preview_recovery_message", {
            "category": "usage_limit", "changes": {"continuation_style": "brief"}})},
        {"case": "preview_recovery_message_dashboard_arg", "request": tool("preview_recovery_message", {
            "category": "usage_limit", "changes": {"custom_message": "hello"}})},

        # Settings tools: valid change, empty, out-of-range, Dashboard-only, restore defaults
        {"case": "update_settings_ok", "request": tool("update_settings", {"max_recovery_attempts": 4})},
        {"case": "update_settings_empty", "request": tool("update_settings", {})},
        {"case": "update_settings_bad_range", "request": tool("update_settings", {"max_recovery_attempts": 999})},
        {"case": "update_settings_dashboard_custom_msg", "request": tool("update_settings", {"custom_message": "hello"})},
        {"case": "update_settings_dashboard_exe", "request": tool("update_settings", {"codex_exe": r"C:\Users\Example User\agy.exe"})},
        {"case": "restore_default_settings", "request": tool("restore_default_settings", {})},

        # Global pause / paused status / resume / power action
        {"case": "pause_auto_recovery", "request": tool("pause_auto_recovery", {})},
        {"case": "get_status_paused", "request": tool("get_status", {})},
        {"case": "resume_auto_recovery", "request": tool("resume_auto_recovery", {})},
        {"case": "turn_off_power_action", "request": tool("turn_off_power_action", {})},

        # Per-recovery and per-conversation tools (ok, unknown id, bad args, state refusals)
        {"case": "retry_now_ok", "request": tool("retry_now", {"interruption_id": waiting})},
        {"case": "retry_now_unknown_id", "request": tool("retry_now", {"interruption_id": UNKNOWN_ID})},
        {"case": "retry_now_observing", "request": tool("retry_now", {"interruption_id": observing})},
        {"case": "postpone_recovery_ok", "request": tool("postpone_recovery", {
            "interruption_id": waiting, "thread_id": waiting_thread, "preset": "1_hour"})},
        {"case": "postpone_recovery_bad_arg", "request": tool("postpone_recovery", {
            "interruption_id": waiting, "thread_id": waiting_thread, "preset": "1_hour", "minutes": 30})},
        {"case": "release_hold_ok", "request": tool("release_hold", {
            "interruption_id": held, "thread_id": held_thread})},
        {"case": "release_hold_unknown_id", "request": tool("release_hold", {
            "interruption_id": UNKNOWN_ID, "thread_id": held_thread})},
        {"case": "cancel_recovery_ok", "request": tool("cancel_recovery", {"interruption_id": waiting})},
        {"case": "cancel_recovery_observing", "request": tool("cancel_recovery", {"interruption_id": observing})},
        {"case": "cancel_recovery_unknown_id", "request": tool("cancel_recovery", {"interruption_id": UNKNOWN_ID})},
        {"case": "reset_recovery_budget_ok", "request": tool("reset_recovery_budget", {"interruption_id": exhausted})},
        {"case": "reset_recovery_budget_limit", "request": tool("reset_recovery_budget", {"interruption_id": reset_limit})},
        {"case": "reset_recovery_budget_unknown_id", "request": tool("reset_recovery_budget", {"interruption_id": UNKNOWN_ID})},
        {"case": "disable_conversation_recovery", "request": tool("disable_conversation_recovery", {"thread_id": waiting_thread})},
        {"case": "enable_conversation_recovery", "request": tool("enable_conversation_recovery", {"thread_id": waiting_thread})},
        {"case": "clear_recovery_history", "request": tool("clear_recovery_history", {})},

        # start_watcher across job/state scenarios (synthetic launch; no real watcher is ever started)
        {"case": "start_watcher_running_safe", "scenario": "start_running_false", "request": tool("start_watcher", {})},
        {"case": "start_watcher_running_ends", "scenario": "start_running_true", "request": tool("start_watcher", {})},
        {"case": "start_watcher_running_unknown_job", "scenario": "start_running_none", "request": tool("start_watcher", {})},
        {"case": "start_watcher_already_running", "scenario": "start_already_running", "request": tool("start_watcher", {})},
        {"case": "start_watcher_exited", "scenario": "start_exited_false", "request": tool("start_watcher", {})},
    ]


def export(out_path: Path = OUT_FILE) -> Path:
    _ensure_imports()
    from antigravity_auto_resume import config, control, interface, l10n, managed, windows
    from antigravity_auto_resume.control import actions as control_actions, watcher as control_watcher
    from antigravity_auto_resume.mcp import panel as mcp_panel, server as mcp_server
    from antigravity_auto_resume.win import textsize, typeface

    scratch = RUST_ROOT / "target" / "scratch" / f"export-mcp-{os.getpid()}"
    if scratch.exists():
        shutil.rmtree(scratch, ignore_errors=True)
    home = scratch / "home"
    desktop = scratch / "desktop"
    desktop.mkdir(parents=True, exist_ok=True)
    home.mkdir(parents=True, exist_ok=True)

    # Pin every environment variable to our scratch folder so no real user path is ever read.
    saved_env = dict(os.environ)
    for var in ("USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP",
                "CODEX_HOME", "GEMINI_HOME", "ANTIGRAVITY_AUTO_RESUME_HOME"):
        os.environ[var] = str(scratch)
    os.environ["ANTIGRAVITY_HOME"] = str(desktop)
    os.environ["ANTIGRAVITY_AUTO_RESUME_LANG"] = "en"

    try:
        ids, seed_sql = _seed_home(home)
        state = {"watcher_running": False, "after_launch_running": False, "ends_with_job": False,
                 "launch_exits": False, "launched": False}

        def fake_watcher_running(_self):
            if state["launched"]:
                return state["after_launch_running"]
            return state["watcher_running"]

        def fake_launch(_self, extra_flags=0, *, launcher_only=False, on_its_own=False):
            state["launched"] = True
            exits = state["launch_exits"]
            return type("StubProc", (), {"pid": 4242, "poll": lambda _s: 0 if exits else None})()

        def fake_ends(_self):
            return state["ends_with_job"]

        def utc_localtime(secs=None):
            return time.gmtime(NOW if secs is None else secs)

        def utc_mktime(t):
            import calendar
            return float(calendar.timegm(t))

        with ExitStack() as stack:
            stack.enter_context(mock.patch.object(time, "time", return_value=NOW))
            stack.enter_context(mock.patch.object(time, "localtime", side_effect=utc_localtime))
            stack.enter_context(mock.patch.object(time, "mktime", side_effect=utc_mktime))
            stack.enter_context(mock.patch.object(control_watcher, "start_timeout", return_value=0.0))
            stack.enter_context(mock.patch.object(control.Control, "watcher_running", fake_watcher_running))
            stack.enter_context(mock.patch.object(control.Control, "_launch_watcher", fake_launch))
            stack.enter_context(mock.patch.object(control.Control, "launch_ends_with_job", fake_ends))
            stack.enter_context(mock.patch.object(control.Control, "startup_enabled", return_value=False))
            stack.enter_context(mock.patch.object(control.Control, "managed", return_value=managed.NONE))
            stack.enter_context(mock.patch.object(windows, "install_in_progress", return_value=False))
            stack.enter_context(mock.patch.object(control_actions.WakeEvent, "signal", return_value=False))
            stack.enter_context(mock.patch.object(l10n, "from_system", return_value="en"))
            stack.enter_context(mock.patch.object(interface, "language", return_value="en"))
            stack.enter_context(mock.patch.object(textsize, "read", return_value=1.0))
            stack.enter_context(mock.patch.object(typeface, "ui_face", return_value=None))
            # Never look at any real Antigravity installation or running process on this PC.
            from antigravity_auto_resume.antigravity import quota as ag_quota
            from antigravity_auto_resume.compat import probes as compat_probes, views as compat_views
            stack.enter_context(mock.patch.object(
                compat_views, "_desktop_now", return_value=(compat_probes.DesktopFound(None, None), None)))
            stack.enter_context(mock.patch.object(ag_quota, "agy_path", return_value=None))

            ctrl = control.Control(config.Paths(home))
            server = mcp_server.Server(ctrl)
            cases = _build_cases(ids)
            results = []
            for entry in cases:
                scenario = entry.get("scenario")
                state.update(watcher_running=False, after_launch_running=False, ends_with_job=False,
                             launch_exits=False, launched=False)
                if scenario == "start_running_false":
                    state.update(after_launch_running=True, ends_with_job=False)
                elif scenario == "start_running_true":
                    state.update(after_launch_running=True, ends_with_job=True)
                elif scenario == "start_running_none":
                    state.update(after_launch_running=True, ends_with_job=None)
                elif scenario == "start_already_running":
                    state.update(watcher_running=True)
                elif scenario == "start_exited_false":
                    state.update(after_launch_running=False, launch_exits=True, ends_with_job=False)

                raw = server.handle(entry["request"])
                assert raw is not None, entry["case"]
                summarized = _summarize_response(entry["request"]["method"], raw)
                results.append({
                    "case": entry["case"],
                    "scenario": scenario,
                    "request": entry["request"],
                    "response": summarized,
                })

        # Verify all 20 declared tools were exercised.
        listed = next(r["response"]["result"]["tools"] for r in results if r["case"] == "tools_list")
        listed_names = {t["name"] for t in listed}
        called_names = {r["request"]["params"]["name"] for r in results if r["request"]["method"] == "tools/call"}
        missing = listed_names - called_names
        assert not missing, f"tools not exercised: {sorted(missing)}"
        assert len(listed_names) == 20, f"expected 20 tools, got {len(listed_names)}"

        payload = {
            "meta": {
                "now": NOW,
                "version": config.version(),
                "unknown_id": UNKNOWN_ID,
                "ids": ids,
            },
            "seed_sql": seed_sql,
            "calls": results,
        }
        encoded = json.dumps(payload, ensure_ascii=False, allow_nan=False, indent=2) + "\n"
        size = len(encoded.encode("utf-8"))
        if size >= MAX_BYTES:
            # Compact JSON if pretty-printed exceeds 200 KB.
            encoded = json.dumps(payload, ensure_ascii=False, allow_nan=False, separators=(",", ":")) + "\n"
            size = len(encoded.encode("utf-8"))
        assert size < MAX_BYTES, f"golden JSON too large: {size} bytes >= {MAX_BYTES}"
        out_path.write_text(encoded, encoding="utf-8", newline="\n")
        print(f"wrote {out_path} ({size} bytes, {len(results)} calls, {len(listed_names)} tools)")
        return out_path
    finally:
        os.environ.clear()
        os.environ.update(saved_env)
        shutil.rmtree(scratch, ignore_errors=True)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("export_mcp.py requires Python assertions")
    target = Path(sys.argv[1]) if len(sys.argv) > 1 else OUT_FILE
    export(target)
