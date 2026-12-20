"""Tests for AntigravitySource activity, needs-you (terminal failures + stalled turns), and task-changed guard.

Fixtures follow Desktop 2.38.0 measured layouts (conversation_summaries.db with raw_summary protobuf fields
3/5/21/23/25/28/29/30, conversations/<uuid>.db with steps.metadata fields 1/8/32 and step_payload,
transcript_full.jsonl, and the relay drop folder). Never reads the real Antigravity home or runs Antigravity.
"""
from __future__ import annotations

from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

from antigravity_auto_resume import (  # noqa: E402
    config,
    control,
    failures,
    guards,
    managed,
    needsyou,
    poweraction,
    settings,
)
from antigravity_auto_resume.antigravity import AntigravitySource, history, paths, relay  # noqa: E402
from antigravity_auto_resume.domain import errors as domain_errors  # noqa: E402
from antigravity_auto_resume.engine import Engine  # noqa: E402
from antigravity_auto_resume.runtime import loop  # noqa: E402
from antigravity_auto_resume.runtime.afterwork import AfterWork  # noqa: E402
from antigravity_auto_resume.store import Store  # noqa: E402
from test_antigravity_errors import _field, _step, _stop  # noqa: E402
from test_power_action_watcher import FakePort, FakeWaking  # noqa: E402

NOW = 1800000000.0
BOOTED = NOW - 7200.0
APP_STARTED = NOW - 3600.0
USER_ISO = "2027-01-15T07:00:00Z"
USER_EPOCH = 1800000000.0 - 3600.0
UUID_A = "00000000-0000-4000-8000-000000000a01"
UUID_B = "00000000-0000-4000-8000-000000000a02"
UUID_SUB = "00000000-0000-4000-8000-000000000a03"


def _ts(epoch: float) -> bytes:
    secs = int(epoch)
    nanos = int(round((epoch - secs) * 1e9))
    blob = _field(1, secs)
    if nanos:
        blob += _field(2, nanos)
    return blob


def _raw_summary(
    *,
    modified: float | None = NOW - 600.0,
    status_enum: int | None = history.RUN_STATUS_IDLE,
    not_fully_idle: int | None = None,
    killed: int | None = None,
    interrupted: int | None = None,
    termination_reason: int | None = history.TERMINATION_NO_TOOL_CALL,
    background_tasks: int | None = None,
    running_subagents: int | None = None,
) -> bytes:
    blob = _field(1, "Sample conversation")
    if modified is not None:
        blob += _field(3, _ts(modified))
    if status_enum is not None:
        blob += _field(5, status_enum)
    if not_fully_idle is not None:
        blob += _field(21, not_fully_idle)
    if killed is not None:
        blob += _field(23, killed)
    if interrupted is not None:
        blob += _field(25, interrupted)
    if termination_reason is not None:
        blob += _field(28, termination_reason)
    if background_tasks is not None:
        blob += _field(29, background_tasks)
    if running_subagents is not None:
        blob += _field(30, running_subagents)
    return blob


def _step_metadata(
    *,
    created: float | None = None,
    started: float | None = None,
    completed: float | None = None,
) -> bytes:
    blob = b""
    if created is not None:
        blob += _field(1, _ts(created))
    if completed is not None:
        blob += _field(8, _ts(completed))
    if started is not None:
        blob += _field(32, _ts(started))
    return blob


def _proc(pid: int, started_at: float) -> dict:
    return {
        "pid": pid,
        "created": int(started_at * 1e7) + 116444736000000000,
        "path": r"C:\Program Files\Antigravity\Antigravity.exe",
    }


def _file_uri(folder: Path) -> str:
    return "file:///" + str(folder.resolve()).replace("\\", "/")


class MeasuredFixture:
    """Minimal Desktop 2.38.0 scratch home with summaries, steps DBs, transcripts, and relay."""

    def __init__(self, root: Path):
        self.root = root
        self.home = root / "desktop"
        self.product = root / "product"
        self.home.mkdir(parents=True, exist_ok=True)
        self.product.mkdir(parents=True, exist_ok=True)
        self.rows: dict[str, tuple] = {}
        self._init_summaries_db()

    def _init_summaries_db(self) -> None:
        db = paths.summaries_db(self.home)
        db.parent.mkdir(parents=True, exist_ok=True)
        with closing(sqlite3.connect(db)) as conn, conn:
            conn.execute(
                """
                CREATE TABLE IF NOT EXISTS conversation_summaries (
                    conversation_id TEXT PRIMARY KEY,
                    title TEXT,
                    step_count INTEGER,
                    last_modified_time TEXT,
                    workspace_uris TEXT,
                    status TEXT,
                    project_id TEXT,
                    parent_conversation_id TEXT,
                    nesting_depth INTEGER,
                    not_fully_idle INTEGER,
                    killed INTEGER,
                    last_user_input_step_index INTEGER,
                    raw_summary BLOB
                )
                """
            )

    def _write_summaries(self) -> None:
        db = paths.summaries_db(self.home)
        with closing(sqlite3.connect(db)) as conn, conn:
            conn.execute("DELETE FROM conversation_summaries")
            conn.executemany(
                "INSERT INTO conversation_summaries VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                list(self.rows.values()),
            )

    def set_conversation(
        self,
        cid: str,
        *,
        status: str = "CASCADE_RUN_STATUS_IDLE",
        raw_summary: bytes | None = None,
        not_fully_idle: int = 0,
        killed: int = 0,
        parent_id: str | None = None,
        nesting_depth: int = 0,
        workspace: Path | None = None,
        turns: list[dict] | None = None,
        steps: list[tuple] | None = None,
        step_count: int | None = None,
        last_user_idx: int | None = None,
        write_transcript: bool = True,
        transcript_mtime: float | None = None,
    ) -> Path | None:
        if turns is None:
            turns = [
                {"type": "USER_INPUT", "step_index": 1, "status": "DONE", "created_at": USER_ISO, "content": "hi"},
                {"type": "PLANNER_RESPONSE", "step_index": 2, "status": "DONE", "created_at": USER_ISO,
                 "model": "gemini-4-hydrogen-low"},
            ]
        user_indices = [t["step_index"] for t in turns if t.get("type") == "USER_INPUT"]
        if step_count is None:
            step_count = len(turns)
        if last_user_idx is None:
            last_user_idx = user_indices[-1] if user_indices else -1
        if raw_summary is None:
            raw_summary = _raw_summary()
        ws_json = json.dumps([_file_uri(workspace)]) if workspace is not None else "[]"
        self.rows[cid] = (
            cid,
            "Sample",
            step_count,
            None,
            ws_json,
            status,
            None,
            parent_id,
            nesting_depth,
            not_fully_idle,
            killed,
            last_user_idx,
            raw_summary,
        )
        self._write_summaries()

        tx_path = None
        if write_transcript:
            tx_path = paths.transcript_full_path(self.home, cid)
            tx_path.parent.mkdir(parents=True, exist_ok=True)
            tx_path.write_text("".join(json.dumps(row) + "\n" for row in turns), encoding="utf-8")
            if transcript_mtime is not None:
                os.utime(tx_path, (transcript_mtime, transcript_mtime))

        if steps is not None:
            self.set_steps(cid, steps)
        return tx_path

    def set_steps(self, cid: str, rows: list[tuple]) -> None:
        """Write `steps(idx, step_type, status, metadata, step_payload)` for `cid`."""
        db = paths.conversation_db(self.home, cid)
        db.parent.mkdir(parents=True, exist_ok=True)
        with closing(sqlite3.connect(db)) as conn, conn:
            conn.execute("DROP TABLE IF EXISTS steps")
            conn.execute(
                """
                CREATE TABLE steps (
                    idx INTEGER PRIMARY KEY,
                    step_type INTEGER,
                    status INTEGER,
                    has_subtrajectory INTEGER,
                    metadata BLOB,
                    error_details BLOB,
                    step_payload BLOB
                )
                """
            )
            conn.executemany(
                "INSERT INTO steps (idx, step_type, status, metadata, step_payload) VALUES (?, ?, ?, ?, ?)",
                rows,
            )

    def write_heartbeat(self, *, now: float = NOW, started_at: float = APP_STARTED, pid: int = 9999) -> None:
        hb = relay.relay_root(self.product) / "heartbeat.json"
        hb.parent.mkdir(parents=True, exist_ok=True)
        hb.write_text(
            json.dumps({
                "format": relay.BEAT_FORMAT,
                "pid": pid,
                "started_at": started_at,
                "last_beat_at": now,
            }),
            encoding="utf-8",
        )

    def write_relay_request(self, req_id: str, *, created_at: float = NOW - 30.0) -> Path:
        folder = relay.relay_root(self.product) / "requests"
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / f"{req_id}.json"
        path.write_text(
            json.dumps({
                "format": relay.REQUEST_FORMAT,
                "request_id": req_id,
                "conversation_id": UUID_A,
                "text": "continue",
                "created_at": created_at,
            }),
            encoding="utf-8",
        )
        os.utime(path, (created_at, created_at))
        return path

    def source(self, *, processes=()) -> AntigravitySource:
        if callable(processes):
            probe = processes
        else:
            items = [_proc(*item) if isinstance(item, tuple) else dict(item) for item in processes]
            probe = lambda: list(items)
        return AntigravitySource(self.home, product_home=self.product, desktop_processes=probe)


def _init_git_repo(folder: Path, head_text: str = "ref: refs/heads/main\n") -> Path:
    folder.mkdir(parents=True, exist_ok=True)
    git_dir = folder / ".git"
    git_dir.mkdir(exist_ok=True)
    head = git_dir / "HEAD"
    head.write_text(head_text, encoding="utf-8")
    return head


# ------------------------------------------------------------------------------ 1. activity() and power action
class ActivityTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.fx = MeasuredFixture(Path(tmp.name))

    def test_idle_caught_up_home_reports_ready(self):
        self.fx.set_conversation(UUID_A, raw_summary=_raw_summary(modified=NOW - 600.0))
        src = self.fx.source(processes=[(1234, APP_STARTED)])
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED), {"history": True, "running": 0, "queued": 0})

    def _beside_a_cli_conversation(self, *, opened_in_desktop=False, **summary):
        self.fx.set_conversation(UUID_A, raw_summary=_raw_summary(modified=NOW - 600.0))
        self.fx.set_conversation(UUID_B, raw_summary=_raw_summary(modified=NOW - 30.0, **summary),
                                 write_transcript=opened_in_desktop)
        with closing(sqlite3.connect(paths.summaries_db(self.fx.home))) as db:
            db.execute("ALTER TABLE conversation_summaries ADD COLUMN source TEXT")
            db.execute("UPDATE conversation_summaries SET source='CORTEX_TRAJECTORY_SOURCE_CLI' WHERE conversation_id=?",
                       (UUID_B,))
            db.commit()
        return self.fx.source(processes=[(1234, APP_STARTED)])

    def test_recent_cli_summary_holds_no_power_where_a_second_engine_answers_for_it(self):
        src = self._beside_a_cli_conversation()
        src.extra_home_excludes = (lambda thread: thread == UUID_B,)
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED), {"history": True, "running": 0, "queued": 0})

    def test_recent_cli_work_holds_power_where_nothing_else_answers_for_it(self):
        """The standard edition, as v0.1.1: an `agy` conversation it knows nothing of may still be at work."""
        src = self._beside_a_cli_conversation()
        self.assertIs(src.activity((UUID_A,), NOW, booted=BOOTED)["history"], False)

    def test_a_cli_conversation_opened_in_the_desktop_is_counted_there_too(self):
        src = self._beside_a_cli_conversation(opened_in_desktop=True, running_subagents=1)
        src.extra_home_excludes = (lambda thread: thread == UUID_B,)
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED), {"history": True, "running": 1, "queued": 0})

    def test_each_running_signal_counts_while_app_runs(self):
        cases = (
            ("status_running", {"status": "CASCADE_RUN_STATUS_RUNNING", "raw_summary": _raw_summary(status_enum=2)}),
            ("status_canceling", {"status": "CASCADE_RUN_STATUS_CANCELING", "raw_summary": _raw_summary(status_enum=3)}),
            ("status_busy", {"status": "CASCADE_RUN_STATUS_BUSY", "raw_summary": _raw_summary(status_enum=4)}),
            ("not_fully_idle_col", {"not_fully_idle": 1, "raw_summary": _raw_summary()}),
            ("not_fully_idle_blob", {"raw_summary": _raw_summary(not_fully_idle=1)}),
            ("background_tasks", {"raw_summary": _raw_summary(background_tasks=2)}),
            ("running_subagents", {"raw_summary": _raw_summary(running_subagents=1)}),
            ("startup_idle_no_reason", {"raw_summary": _raw_summary(modified=NOW - 30.0, termination_reason=None)}),
        )
        for name, kwargs in cases:
            with self.subTest(case=name):
                self.fx.rows.clear()
                self.fx.set_conversation(UUID_A, **kwargs)
                src = self.fx.source(processes=[(1234, APP_STARTED)])
                self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED),
                                 {"history": True, "running": 1, "queued": 0})

    def test_startup_idle_with_no_reason_expires_after_two_minutes(self):
        self.fx.set_conversation(UUID_A, raw_summary=_raw_summary(modified=NOW - 121.0, termination_reason=None))
        src = self.fx.source(processes=[(1234, APP_STARTED)])
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED)["running"], 0)

    def test_subagent_conversation_running_counts_too(self):
        self.fx.set_conversation(UUID_A, raw_summary=_raw_summary(modified=NOW - 600.0))
        self.fx.set_conversation(
            UUID_SUB,
            parent_id=UUID_A,
            nesting_depth=1,
            status="CASCADE_RUN_STATUS_RUNNING",
            raw_summary=_raw_summary(modified=NOW - 10.0, status_enum=2),
            write_transcript=False,
        )
        src = self.fx.source(processes=[(1234, APP_STARTED)])
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED), {"history": True, "running": 1, "queued": 0})

    def test_cut_turn_with_app_closed_reports_zero_running(self):
        """Decision E6 / Check 8: while Antigravity is closed, a cut turn stays RUNNING in the DB,
        but nothing can actually run so running is 0 and the power action does not wait forever."""
        self.fx.set_conversation(
            UUID_A,
            status="CASCADE_RUN_STATUS_RUNNING",
            not_fully_idle=1,
            raw_summary=_raw_summary(modified=NOW - 120.0, status_enum=2, not_fully_idle=1),
        )
        src = self.fx.source(processes=[])
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED), {"history": True, "running": 0, "queued": 0})

    def test_relay_heartbeat_alone_identifies_running_app(self):
        self.fx.set_conversation(
            UUID_A,
            status="CASCADE_RUN_STATUS_RUNNING",
            raw_summary=_raw_summary(modified=NOW - 30.0, status_enum=2),
        )
        self.fx.write_heartbeat(now=NOW, started_at=APP_STARTED)
        src = self.fx.source(processes=[])
        with patch.object(relay.time, "time", return_value=NOW):
            self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED)["running"], 1)

    def test_pre_boot_running_and_queued_are_ignored(self):
        before_boot = BOOTED - 600.0
        self.fx.set_conversation(
            UUID_A,
            status="CASCADE_RUN_STATUS_RUNNING",
            raw_summary=_raw_summary(modified=before_boot, status_enum=2),
            steps=[(3, 14, history.STEP_QUEUED, _step_metadata(created=before_boot), None)],
        )
        self.fx.write_relay_request("a" * 32, created_at=before_boot)
        src = self.fx.source(processes=[(1234, APP_STARTED)])
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED), {"history": True, "running": 0, "queued": 0})

    def test_queued_counts_relay_requests_claims_and_queued_steps(self):
        self.fx.set_conversation(
            UUID_A,
            raw_summary=_raw_summary(modified=NOW - 300.0),
            steps=[(3, 14, history.STEP_QUEUED, _step_metadata(created=NOW - 20.0), None)],
        )
        self.fx.write_relay_request("b" * 32, created_at=NOW - 15.0)
        claims = relay.relay_root(self.fx.product) / "claims"
        claims.mkdir(parents=True, exist_ok=True)
        part = claims / ("c" * 32 + ".part")
        part.write_text("{}", encoding="utf-8")
        os.utime(part, (NOW - 10.0, NOW - 10.0))

        src = self.fx.source(processes=[(1234, APP_STARTED)])
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED), {"history": True, "running": 0, "queued": 3})

    def test_history_checks_batch_threads_at_any_age_and_recent_others(self):
        old = NOW - 7200.0
        self.fx.set_conversation(
            UUID_A,
            raw_summary=_raw_summary(modified=old),
            step_count=1,  # behind the 2-turn transcript
            transcript_mtime=old,
        )
        self.fx.set_conversation(UUID_B, raw_summary=_raw_summary(modified=NOW - 300.0), transcript_mtime=NOW - 300.0)
        src = self.fx.source(processes=[])
        # Old non-batch thread behind is ignored when not in threads:
        self.assertEqual(src.activity((UUID_B,), NOW, booted=BOOTED), {"history": True, "running": 0, "queued": 0})
        # Batch thread behind at any age holds history=False:
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED), {"history": False, "running": None, "queued": None})

        # Recent non-batch thread behind holds history=False:
        self.fx.set_conversation(
            UUID_A,
            raw_summary=_raw_summary(modified=NOW - 10.0),
            step_count=1,
            transcript_mtime=NOW - 10.0,
        )
        self.assertEqual(src.activity((UUID_B,), NOW, booted=BOOTED), {"history": False, "running": None, "queued": None})

    def test_unindexed_recent_transcript_marks_history_behind(self):
        self.fx.set_conversation(UUID_A, raw_summary=_raw_summary(modified=NOW - 300.0))
        src = self.fx.source(processes=[])
        # Unindexed recent transcript in brain/:
        tx = paths.transcript_full_path(self.fx.home, UUID_B)
        tx.parent.mkdir(parents=True, exist_ok=True)
        tx.write_text(json.dumps({"type": "USER_INPUT", "step_index": 1, "status": "DONE"}) + "\n", encoding="utf-8")
        os.utime(tx, (NOW - 5.0, NOW - 5.0))
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED)["history"], False)
        tx.unlink()
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED)["history"], True)

    def test_a_turn_still_in_the_write_ahead_log_counts_and_the_log_itself_does_not(self):
        # The log holds data until about 30 s after the last turn (live check of 0.1.0): what it says is read, and that
        # it says something keeps no power action waiting.
        self.fx.set_conversation(UUID_A, raw_summary=_raw_summary(modified=NOW - 300.0))
        src = self.fx.source(processes=[(1234, APP_STARTED)])
        summaries = paths.summaries_db(self.fx.home)
        with closing(sqlite3.connect(summaries)) as db:
            db.execute("PRAGMA journal_mode=WAL")
            for status, kind, running in (("RUNNING", 2, 1), ("IDLE", 1, 0)):
                with self.subTest(status=status):
                    db.execute("UPDATE conversation_summaries SET status = ?, raw_summary = ?",
                               ("CASCADE_RUN_STATUS_" + status, _raw_summary(modified=NOW - 10.0, status_enum=kind)))
                    db.commit()
                    self.assertGreater(Path(str(summaries) + "-wal").stat().st_size, 0)
                    self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED),
                                     {"history": True, "running": running, "queued": 0})

    def test_unreadable_parts_return_none_and_power_action_waits(self):
        self.fx.set_conversation(UUID_A, raw_summary=_raw_summary(modified=NOW - 300.0))
        # Missing booted -> running & queued None:
        src = self.fx.source(processes=[])
        self.assertEqual(src.activity((UUID_A,), NOW, booted=None), {"history": True, "running": None, "queued": None})
        # Unreadable process list -> running None:
        def broken_procs():
            raise OSError("no snapshot")
        src_unreadable = self.fx.source(processes=broken_procs)
        self.assertEqual(src_unreadable.activity((UUID_A,), NOW, booted=BOOTED),
                         {"history": True, "running": None, "queued": 0})
        # Missing summaries DB -> all None:
        paths.summaries_db(self.fx.home).unlink()
        self.assertEqual(src.activity((UUID_A,), NOW, booted=BOOTED), {"history": None, "running": None, "queued": None})

    def test_afterwork_acts_after_batch_ends_and_waits_for_each_blocker(self):
        """End-to-end AfterWork + Engine + AntigravitySource: waits for running, queued, and unread,
        then counts down and acts once everything is idle and caught up."""
        base = time.time()
        booted = base - 7200.0
        app_started = base - 3600.0
        clock = [base]
        self.fx.set_conversation(
            UUID_A,
            status="CASCADE_RUN_STATUS_RUNNING",
            raw_summary=_raw_summary(modified=base - 30.0, status_enum=2),
            transcript_mtime=base - 30.0,
        )
        procs = [[_proc(1234, app_started)]]
        src = self.fx.source(processes=lambda: list(procs[0]))

        p = config.Paths(self.fx.product)
        p.ensure()
        ctrl = control.Control(p)
        events: list = []
        port = FakePort(events, p.power_action_file)
        work = AfterWork(control=ctrl, log=lambda _: None, notice=lambda *a, **k: True,
                         port=port, clock=lambda: clock[0])
        waking = FakeWaking(events)

        with Store(p.state_dir) as store:
            store.set_enabled(True, base - 86400.0)
            store.heartbeat(
                base - 10,
                pid=1,
                session_id="s1",
                started_at=base - 100,
                ok=True,
                engine_state="ready",
                code_version="0.1.0",
                booted_at=booted,
            )
            rec = {
                "interruption_id": "1" * 64,
                "thread_id": UUID_A,
                "turn_id": "00000000-0000-4000-8000-000000000b01",
                "ordinal": 1,
                "started_at": base - 700,
                "completed_at": base - 600,
                "category": "usage_limit",
                "limit_type": "usage_limit",
                "reset_at": base - 500,
                "uncertain": False,
            }
            store.register(rec, base - 600, state="waiting_reset")
            store.cancel_interruption(rec["interruption_id"], base - 300)
            p.power_action_file.write_text(json.dumps({
                "format": poweraction.FORMAT,
                "armed": {
                    "nonce": "fedcba9876543210",
                    "action": "sleep",
                    "after": "any_end",
                    "repeat": "once",
                    "grace_seconds": 120,
                    "armed_at": base - 3600,
                    "since": base - 3600,
                    "carried": [],
                    "stop_at": None,
                },
                "shown": None,
                "last": None,
            }), encoding="utf-8")
            eng = Engine(store, src, None, clock=lambda: clock[0])

            # 1. Running turn holds:
            work.look(store, eng, ok=True, waking=waking, settings=settings.defaults(), managed=managed.NONE)
            self.assertFalse(work.counting)
            self.assertEqual(json.loads(p.power_action_file.read_text(encoding="utf-8"))["shown"]["waiting_for"],
                             "turn_running")

            # 2. Idle, but relay request queued holds:
            self.fx.set_conversation(UUID_A, raw_summary=_raw_summary(modified=base - 300.0),
                                     transcript_mtime=base - 300.0)
            req = self.fx.write_relay_request("d" * 32, created_at=base - 5.0)
            clock[0] += 15.0
            work.look(store, eng, ok=True, waking=waking, settings=settings.defaults(), managed=managed.NONE)
            self.assertFalse(work.counting)
            self.assertEqual(json.loads(p.power_action_file.read_text(encoding="utf-8"))["shown"]["waiting_for"],
                             "queued_input")
            req.unlink()

            # 3. Unreadable app state holds:
            src_bad = self.fx.source(processes=lambda: (_ for _ in ()).throw(OSError("denied")))
            eng_bad = Engine(store, src_bad, None, clock=lambda: clock[0])
            clock[0] += 15.0
            work.look(store, eng_bad, ok=True, waking=waking, settings=settings.defaults(), managed=managed.NONE)
            self.assertFalse(work.counting)
            self.assertEqual(json.loads(p.power_action_file.read_text(encoding="utf-8"))["shown"]["waiting_for"],
                             "codex_unknown")

            # 4. All clear -> counts down and acts:
            procs[0] = []
            clock[0] += 15.0
            work.look(store, eng, ok=True, waking=waking, settings=settings.defaults(), managed=managed.NONE)
            self.assertTrue(work.counting)
            for _ in range(10):
                if not work.counting:
                    break
                clock[0] += 15.0
                port.idle += 15.0
                work.look(store, eng, ok=True, waking=waking, settings=settings.defaults(), managed=managed.NONE)
            self.assertIn("act", port.names())

    def test_watchloop_after_work_binds_product_home_and_passes_engine(self):
        seen = []
        src = AntigravitySource(self.fx.home)
        self.assertIsNone(src.product_home)
        eng = type("FakeEng", (), {"source": src})()

        class FakeAfter:
            def look(self, store, engine, **kwargs):
                seen.append((engine, engine.source.product_home))

            def halt(self, reason="failed"):
                raise AssertionError(reason)

        host = type("Host", (), {
            "paths": config.Paths(self.fx.product),
            "settings": settings.defaults(),
            "managed": managed.NONE,
            "_record_failure": lambda self, label: None,
        })()
        loop.WatchLoop._after_work(host, FakeAfter(), None, eng, True, None)
        # Paths resolves its folder (a long name where the temporary folder came as an 8.3 short one).
        self.assertEqual(seen, [(eng, host.paths.home)])
        self.assertEqual(Path(seen[0][1]).resolve(), Path(self.fx.product).resolve())


# ------------------------------------------------------------------------------ 2. Needs you: terminal + stalled
class NeedsYouTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.fx = MeasuredFixture(Path(tmp.name))

    def _seed_error(self, cid: str, payload: bytes, *, termination_reason: int = 1, raw_summary: bytes | None = None):
        turns = [{"type": "USER_INPUT", "step_index": 34, "status": "DONE", "created_at": USER_ISO, "content": "work"}]
        steps = [
            (34, 14, 3, _step_metadata(created=USER_EPOCH, completed=USER_EPOCH + 1), None),
            (35, 17, 3, _step_metadata(created=USER_EPOCH + 2, completed=USER_EPOCH + 3), payload),
        ]
        self.fx.set_conversation(
            cid,
            turns=turns,
            steps=steps,
            step_count=36,
            last_user_idx=34,
            raw_summary=_raw_summary(modified=USER_EPOCH + 3, termination_reason=termination_reason)
            if raw_summary is None else raw_summary,
        )

    def test_each_terminal_kind_is_returned_and_told_once_never_recovered(self):
        cases = (
            ("terminal_auth", _step(code=401, reason=None), "notify_needs_you_auth"),
            ("terminal_permission", _step(code=403, reason="VALIDATION_REQUIRED",
                                          metadata={"validation_url": "sample"}), "notify_needs_you_policy"),
            ("terminal_permission", _step(code=7, reason=None), "notify_needs_you_policy"),
            ("terminal_policy", _step(code=403, reason="PREPAID_BALANCE_EXHAUSTED"), "notify_needs_you_policy"),
            ("terminal_invalid", _step(code=400, reason="MODEL_NOT_FOUND"), "notify_needs_you_invalid"),
            ("terminal_invalid", _step(code=3, reason=None), "notify_needs_you_invalid"),
            ("terminal_failure", _step(code=429, reason="NON_RETRYABLE_QUOTA_EXCEEDED"), "notify_needs_you_failure"),
            ("terminal_failure", _step(code=15, reason=None), "notify_needs_you_failure"),
        )
        for kind, payload, setting_field in cases:
            with self.subTest(kind=kind, setting=setting_field):
                tmp = tempfile.TemporaryDirectory()
                self.addCleanup(tmp.cleanup)
                fx = MeasuredFixture(Path(tmp.name))
                turns = [{"type": "USER_INPUT", "step_index": 34, "status": "DONE", "created_at": USER_ISO}]
                steps = [
                    (34, 14, 3, _step_metadata(created=USER_EPOCH), None),
                    (35, 17, 3, _step_metadata(created=USER_EPOCH + 1, completed=USER_EPOCH + 2), payload),
                ]
                fx.set_conversation(
                    UUID_A, turns=turns, steps=steps, step_count=36, last_user_idx=34,
                    raw_summary=_raw_summary(modified=USER_EPOCH + 2, termination_reason=1),
                )
                src = fx.source(processes=[(1234, APP_STARTED)])
                rows = src.latest_failures(needs_you=(kind,), admissible=True, shapes=True)
                self.assertEqual(len(rows), 1)
                row = rows[0]
                self.assertEqual(row["category"], kind)
                if kind in failures.ADMISSIBLE:
                    self.assertTrue(row["admissible"])
                self.assertIsNone(domain_errors.detect(row), "never becomes a recovery")
                self.assertIn("shape", row)
                self.assertEqual(set(row["shape"]), {"code", "status", "form", "has_message",
                                                    "antigravity", "capacity_reason"})

                # End-to-end Engine raises the notice ONCE and registers zero recoveries:
                notices = []
                p = config.Paths(fx.product)
                p.ensure()
                with Store(p.state_dir) as store:
                    store.set_enabled(True, NOW - 86400.0)
                    opts = dict(settings.defaults(), notifications=True, notify_needs_you=True)
                    for field in needsyou.KIND_FIELDS.values():
                        opts[field] = (field == setting_field)
                    eng = Engine(store, src, None, clock=lambda: NOW,
                                 notify=lambda event, detail: notices.append((event, detail)))
                    eng.apply_policy(opts)
                    eng.tick()
                    eng.tick()
                    self.assertEqual(store.all_records(), [], "never becomes a recovery")
                needs = [d for ev, d in notices if ev == needsyou.EVENT]
                self.assertEqual(len(needs), 1)
                self.assertEqual(needs[0]["category"], kind)

    def test_unknown_and_user_cancelled_never_need_you(self):
        all_kinds = tuple(failures.TERMINAL) + (failures.UNKNOWN,)
        # Bare HTTP 403 -> unknown:
        self._seed_error(UUID_A, _step(code=403, reason=None))
        src = self.fx.source(processes=[(1234, APP_STARTED)])
        self.assertEqual(src.latest_failures(needs_you=all_kinds), [])

        # gRPC 1 CANCELED -> terminal_user:
        self._seed_error(UUID_A, _step(code=1, reason=None))
        self.assertEqual(src.latest_failures(needs_you=all_kinds), [])

        # Summary termination_reason 2 (USER_CANCELED) suppresses even a terminal error step:
        self._seed_error(UUID_A, _step(code=401, reason=None), termination_reason=history.TERMINATION_USER_CANCELED)
        self.assertEqual(src.latest_failures(needs_you=all_kinds), [])

    def test_stalled_turns_reports_after_wait_and_excludes_non_stalls(self):
        quiet = 900.0
        for status in history.STALLABLE_STEP_STATUSES:
            with self.subTest(step_status=status):
                self.fx.rows.clear()
                self.fx.set_conversation(
                    UUID_A,
                    status="CASCADE_RUN_STATUS_RUNNING",
                    raw_summary=_raw_summary(modified=NOW - 1200.0, status_enum=2),
                    steps=[
                        (1, 14, 3, _step_metadata(created=NOW - 1500.0, completed=NOW - 1499.0), None),
                        (2, 15, status, _step_metadata(created=NOW - 1300.0, started=NOW - 1200.0), None),
                    ],
                )
                src = self.fx.source(processes=[(1234, APP_STARTED)])
                found = src.stalled_turns(NOW - 3600.0, quiet, NOW)
                self.assertEqual(len(found), 1)
                self.assertEqual(found[0]["thread_id"], UUID_A)
                self.assertEqual(found[0]["moved_at"], NOW - 1200.0)
                self.assertEqual(set(found[0]), {"thread_id", "turn_id", "moved_at"})

                # Before quiet_seconds have passed: not reported.
                self.assertEqual(src.stalled_turns(NOW - 3600.0, quiet, NOW - 400.0), [])
                # App has been running for less than quiet_seconds: not reported.
                src_fresh_app = self.fx.source(processes=[(1234, NOW - 300.0)])
                self.assertEqual(src_fresh_app.stalled_turns(NOW - 3600.0, quiet, NOW), [])
                # App closed (cut turn, E6): never reported.
                src_closed = self.fx.source(processes=[])
                self.assertEqual(src_closed.stalled_turns(NOW - 3600.0, quiet, NOW), [])

    def test_stalled_turns_skips_subagent_background_cut_and_moved(self):
        quiet = 900.0
        base_steps = [
            (1, 14, 3, _step_metadata(created=NOW - 1500.0, completed=NOW - 1499.0), None),
            (2, 15, history.STEP_RUNNING, _step_metadata(created=NOW - 1300.0, started=NOW - 1200.0), None),
        ]
        # Subagent: skipped.
        self.fx.set_conversation(
            UUID_SUB, parent_id=UUID_A, nesting_depth=1,
            status="CASCADE_RUN_STATUS_RUNNING",
            raw_summary=_raw_summary(modified=NOW - 1200.0, status_enum=2),
            steps=base_steps,
        )
        # Background task running: skipped.
        self.fx.set_conversation(
            UUID_A,
            status="CASCADE_RUN_STATUS_RUNNING",
            raw_summary=_raw_summary(modified=NOW - 1200.0, status_enum=2, background_tasks=1),
            steps=base_steps,
        )
        # Cut turn from before app restarted (moved < app_started - 5): skipped.
        self.fx.set_conversation(
            UUID_B,
            status="CASCADE_RUN_STATUS_RUNNING",
            raw_summary=_raw_summary(modified=APP_STARTED - 300.0, status_enum=2),
            steps=[
                (1, 14, 3, _step_metadata(created=APP_STARTED - 400.0), None),
                (2, 15, history.STEP_RUNNING, _step_metadata(created=APP_STARTED - 350.0,
                                                             started=APP_STARTED - 300.0), None),
            ],
        )
        src = self.fx.source(processes=[(1234, APP_STARTED)])
        self.assertEqual(src.stalled_turns(NOW - 86400.0, quiet, NOW), [])

        # Summary last_modified_time moved recently: skipped.
        self.fx.rows.clear()
        self.fx.set_conversation(
            UUID_A,
            status="CASCADE_RUN_STATUS_RUNNING",
            raw_summary=_raw_summary(modified=NOW - 100.0, status_enum=2),
            steps=base_steps,
        )
        self.assertEqual(src.stalled_turns(NOW - 3600.0, quiet, NOW), [])

        # Step completed_at set: skipped.
        self.fx.rows.clear()
        self.fx.set_conversation(
            UUID_A,
            status="CASCADE_RUN_STATUS_RUNNING",
            raw_summary=_raw_summary(modified=NOW - 1200.0, status_enum=2),
            steps=[(2, 15, history.STEP_RUNNING,
                    _step_metadata(created=NOW - 1300.0, started=NOW - 1200.0, completed=NOW - 1100.0), None)],
        )
        self.assertEqual(src.stalled_turns(NOW - 3600.0, quiet, NOW), [])

    def test_engine_raises_stalled_notice_once(self):
        self.fx.set_conversation(
            UUID_A,
            status="CASCADE_RUN_STATUS_RUNNING",
            raw_summary=_raw_summary(modified=NOW - 1200.0, status_enum=2),
            steps=[
                (1, 14, 3, _step_metadata(created=NOW - 1500.0, completed=NOW - 1499.0), None),
                (2, 15, history.STEP_WAITING, _step_metadata(created=NOW - 1300.0, started=NOW - 1200.0), None),
            ],
        )
        src = self.fx.source(processes=[(1234, APP_STARTED)])
        p = config.Paths(self.fx.product)
        p.ensure()
        notices = []
        with Store(p.state_dir) as store:
            store.set_enabled(True, NOW - 86400.0)
            opts = dict(settings.defaults(), notifications=True, notify_needs_you=True, stall_after="m15")
            eng = Engine(store, src, None, clock=lambda: NOW,
                         notify=lambda event, detail: notices.append((event, detail)))
            eng.apply_policy(opts)
            eng.tick()
            eng.tick()
            self.assertEqual(store.all_records(), [])
        stalled = [d for ev, d in notices if ev == needsyou.EVENT and d["category"] == needsyou.STALLED]
        self.assertEqual(len(stalled), 1)
        self.assertEqual(stalled[0]["thread_id"], UUID_A)


# ------------------------------------------------------------------------------ 3. Task-changed guard
class TaskChangedGuardTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.fx = MeasuredFixture(self.root)
        self.repo = self.root / "repo"
        self.head = _init_git_repo(self.repo, "ref: refs/heads/main\n")

    def test_digest_changes_with_model_and_head_and_not_with_our_continuation(self):
        turns = [
            {"type": "USER_INPUT", "step_index": 1, "status": "DONE", "created_at": USER_ISO, "content": "start"},
            {"type": "PLANNER_RESPONSE", "step_index": 2, "status": "DONE", "created_at": USER_ISO,
             "model": "gemini-4-hydrogen-low"},
        ]
        self.fx.set_conversation(UUID_A, workspace=self.repo, turns=turns)
        src = self.fx.source(processes=[])

        with patch.object(subprocess, "run", side_effect=AssertionError("git must never run")):
            first = src.task_facts(UUID_A, fingerprint=True)["print"]
        self.assertIsNotNone(first)
        self.assertEqual(len(first), 64)
        self.assertNotIn("gemini-4-hydrogen-low", first)
        self.assertNotIn("main", first)

        # Our own continuation on the same model leaves the digest unchanged:
        turns_after = list(turns) + [
            {"type": "USER_INPUT", "step_index": 3, "status": "DONE", "created_at": USER_ISO,
             "content": "Continue.\n[antigravity-auto-resume:0123456789abcdef]"},
            {"type": "PLANNER_RESPONSE", "step_index": 4, "status": "DONE", "created_at": USER_ISO,
             "model": "gemini-4-hydrogen-low"},
        ]
        self.fx.set_conversation(UUID_A, workspace=self.repo, turns=turns_after)
        self.assertEqual(src.task_facts(UUID_A, fingerprint=True)["print"], first)

        # Model change changes the digest:
        turns_model = list(turns_after) + [
            {"type": "PLANNER_RESPONSE", "step_index": 5, "status": "DONE", "created_at": USER_ISO,
             "model": "claude-sonnet-4-6"},
        ]
        self.fx.set_conversation(UUID_A, workspace=self.repo, turns=turns_model)
        after_model = src.task_facts(UUID_A, fingerprint=True)["print"]
        self.assertNotEqual(after_model, first)

        # HEAD branch/commit change changes the digest:
        self.head.write_text("ref: refs/heads/feature\n", encoding="utf-8")
        after_branch = src.task_facts(UUID_A, fingerprint=True)["print"]
        self.assertNotEqual(after_branch, after_model)

        self.head.write_text("0123456789abcdef" * 2 + "01234567\n", encoding="utf-8")
        after_commit = src.task_facts(UUID_A, fingerprint=True)["print"]
        self.assertNotEqual(after_commit, after_branch)

        # Matches guards.fingerprint(model, None, head) directly:
        expected = guards.fingerprint("claude-sonnet-4-6", None, history.workspace_head_digest(str(self.repo)))
        self.assertEqual(after_commit, expected)

    def test_worktree_git_file_and_unreadable_cases(self):
        # Linked worktree (.git file pointing at gitdir):
        gitdir = self.root / "worktree-gitdir"
        gitdir.mkdir()
        (gitdir / "HEAD").write_text("ref: refs/heads/wt-branch\n", encoding="utf-8")
        wt = self.root / "wt"
        wt.mkdir()
        (wt / ".git").write_text(f"gitdir: {gitdir}\n", encoding="utf-8")

        self.fx.set_conversation(UUID_A, workspace=wt)
        src = self.fx.source(processes=[])
        d1 = src.task_facts(UUID_A, fingerprint=True)["print"]
        (gitdir / "HEAD").write_text("ref: refs/heads/wt-other\n", encoding="utf-8")
        d2 = src.task_facts(UUID_A, fingerprint=True)["print"]
        self.assertIsNotNone(d1)
        self.assertNotEqual(d1, d2)

        # Missing transcript -> None:
        paths.transcript_full_path(self.fx.home, UUID_A).unlink()
        self.assertIsNone(src.task_facts(UUID_A, fingerprint=True)["print"])

        # Neither model nor readable workspace -> None:
        self.fx.set_conversation(
            UUID_B,
            workspace=None,
            turns=[{"type": "USER_INPUT", "step_index": 1, "status": "DONE", "created_at": USER_ISO}],
        )
        self.assertIsNone(src.task_facts(UUID_B, fingerprint=True)["print"])

        # Deleted workspace folder changes digest from readable repo to HEAD_UNREADABLE:
        self.fx.set_conversation(UUID_A, workspace=self.repo)
        before_delete = src.task_facts(UUID_A, fingerprint=True)["print"]
        self.head.unlink()
        (self.repo / ".git").rmdir()
        self.repo.rmdir()
        after_delete = src.task_facts(UUID_A, fingerprint=True)["print"]
        self.assertNotEqual(before_delete, after_delete)

    def test_engine_holds_on_workspace_changed_and_tells_on_tell(self):
        turns = [
            {"type": "USER_INPUT", "step_index": 34, "status": "DONE", "created_at": USER_ISO, "content": "work"},
            {"type": "PLANNER_RESPONSE", "step_index": 35, "status": "DONE", "created_at": USER_ISO,
             "model": "gemini-4-hydrogen-low"},
        ]
        reset_at = NOW + 60.0
        err_payload = _stop(
            reset="2027-01-15T08:01:00Z",
            model="gemini-4-hydrogen-low",
            step=36,
        )
        steps = [
            (34, 14, 3, _step_metadata(created=USER_EPOCH), None),
            (35, 15, 3, _step_metadata(created=USER_EPOCH + 1), None),
            (36, 17, 3, _step_metadata(created=USER_EPOCH + 2, completed=USER_EPOCH + 3), err_payload),
        ]
        self.fx.set_conversation(
            UUID_A, workspace=self.repo, turns=turns, steps=steps, step_count=37, last_user_idx=34,
            raw_summary=_raw_summary(modified=USER_EPOCH + 3, termination_reason=1),
        )
        src = self.fx.source(processes=[(1234, APP_STARTED)])
        p = config.Paths(self.fx.product)
        p.ensure()
        clock = [NOW]
        sent = []
        notices = []

        class FakeBackend:
            def engine_checks(self):
                return {"ok": True, "reason": None}

            def usage(self):
                return {
                    "ai_credits_safe": True,
                    "pools": {"gemini": {"available": True, "reset_at": None}},
                }

            def send(self, thread_id, prompt, *, launch_guard=None, **kwargs):
                if launch_guard is not None:
                    with launch_guard as permitted:
                        if permitted is not True:
                            return {"outcome": "not_started", "error_code": "queue_consent_refused"}
                sent.append((thread_id, prompt))
                return {"outcome": "accepted"}

            def app_identity(self):
                return "desktop-sim"

            def loaded(self, thread_id, identity):
                return "loaded"

            def holder(self, thread_id):
                return "none"

        with Store(p.state_dir) as store:
            store.set_enabled(True, NOW - 86400.0)
            opts = dict(settings.defaults(), task_changed_guard="hold", notifications=True)
            eng = Engine(store, src, FakeBackend(), clock=lambda: clock[0],
                         notify=lambda ev, d: notices.append((ev, d)))
            eng.apply_policy(opts)
            # Detect while on main:
            eng.tick()
            recs = store.all_records()
            self.assertEqual(len(recs), 1)
            self.assertIsNotNone(recs[0]["task_print"])

            # Switch branch before due time -> Hold holds as workspace_changed and sends nothing:
            self.head.write_text("ref: refs/heads/other\n", encoding="utf-8")
            clock[0] = reset_at + 400.0
            eng.tick()
            self.assertEqual(sent, [])
            recs = store.all_records()
            self.assertEqual(recs[0]["hold"], "workspace_changed")

            # Now test Tell on a second branch change: release hold, switch to tell, change branch again -> sends & tells:
            eng.apply_policy(dict(opts, task_changed_guard="tell", notify_starting=True))
            store.release_hold(recs[0]["interruption_id"], UUID_A, clock[0])
            self.head.write_text("ref: refs/heads/third\n", encoding="utf-8")
            clock[0] += 60.0
            eng.tick()
            self.assertEqual(len(sent), 1)
            self.assertTrue(any(d.get("task_changed") for ev, d in notices if ev == "starting"))


if __name__ == "__main__":
    unittest.main()
