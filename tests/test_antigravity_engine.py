"""End-to-end Engine + Store (Schema 6) + AntigravitySource integration tests."""
from __future__ import annotations

from contextlib import closing, nullcontext
from datetime import datetime, timezone
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest import mock

from antigravity_auto_resume.antigravity import (
    AntigravitySource,
    POOL_CLAUDE_GPT,
    POOL_GEMINI,
    history,
    paths,
    pools,
    quota,
    step_turn_id,
    transport,
    usage,
)
from antigravity_auto_resume.engine import Engine, modelchoice
from antigravity_auto_resume.domain import ids
from antigravity_auto_resume.domain.plug import Alternative
from antigravity_auto_resume.store import Store
from test_antigravity_errors import _step, _stop
from test_antigravity_source import _raw_summary, _step_metadata
from test_plug_points import Asked

BASE_TIME = 1796724000.0  # 2026-12-08T10:00:00Z
CONV_GEMINI = "11111111-1111-4111-8111-111111111101"
CONV_CLAUDE = "22222222-2222-4222-8222-222222222202"
CONV_SUBAGENT = "33333333-3333-4333-8333-333333333303"


def _iso(ts: float) -> str:
    return datetime.fromtimestamp(ts, tz=timezone.utc).isoformat().replace("+00:00", "Z")


class SyntheticDesktopHome:
    """In-temp Antigravity desktop home (A-M1 layout: summaries DB, conversation DB, transcript_full)."""

    def __init__(self, root: Path):
        self.home = Path(root)
        self._conversations: dict[str, dict] = {}
        self._steps: dict[str, list[dict]] = {}
        self._generated_db: set[str] = set()

    def add_conversation(
        self,
        conversation_id: str,
        *,
        parent_id: str | None = None,
        nesting_depth: int = 0,
        title: str = "Sample Task",
        workspace_uris: str = '["file:///C:/Users/ExampleUser/project"]',
        project_id: str | None = None,
        steps: list[dict] | None = None,
        db_steps: list[tuple] | None = None,
        presence_lock: bool = False,
    ) -> None:
        self._conversations[conversation_id] = {
            "conversation_id": conversation_id,
            "parent_conversation_id": parent_id,
            "nesting_depth": nesting_depth,
            "status": "IDLE",
            "title": title,
            "workspace_uris": workspace_uris,
            "project_id": project_id,
            "not_fully_idle": 0,
            "killed": 0,
        }
        self._steps[conversation_id] = list(steps or [])
        self._flush_conversation(conversation_id)
        if db_steps is not None:
            self._generated_db.discard(conversation_id)
            self._write_conversation_db(conversation_id, db_steps)
        else:
            self._generated_db.add(conversation_id)
            self._project_steps(conversation_id)
        if presence_lock:
            lock_path = paths.presence_lock(self.home, conversation_id)
            lock_path.parent.mkdir(parents=True, exist_ok=True)
            lock_path.write_bytes(b"")

    def append_step(self, conversation_id: str, step: dict) -> int:
        rows = self._steps[conversation_id]
        next_idx = max((r.get("step_index", 0) for r in rows), default=0) + 1
        entry = {"step_index": next_idx, **step}
        rows.append(entry)
        self._flush_conversation(conversation_id)
        if conversation_id in self._generated_db:
            self._project_steps(conversation_id)
        return next_idx

    def _project_steps(self, conversation_id: str) -> None:
        kinds = {"USER_INPUT": 14, "PLANNER_RESPONSE": 15, "ERROR_MESSAGE": 17, "SYSTEM_MESSAGE": 101}
        rows = [(row["step_index"], kinds[row["type"]], 3, 0, None)
                for row in self._steps[conversation_id] if row["type"] in kinds]
        self._write_conversation_db(conversation_id, rows)

    def _flush_conversation(self, conversation_id: str) -> None:
        rows = self._steps[conversation_id]
        meta = self._conversations[conversation_id]
        user_steps = [r["step_index"] for r in rows if r.get("type") == "USER_INPUT"]
        meta["step_count"] = len([r for r in rows if r.get("type") in ("USER_INPUT", "PLANNER_RESPONSE")])
        # As the app writes it: -1 until a user step after step 0 exists (measured 2026-12-19, desktop and `agy`).
        meta["last_user_input_step_index"] = max(user_steps, default=0) or -1

        log_path = paths.transcript_full_path(self.home, conversation_id)
        log_path.parent.mkdir(parents=True, exist_ok=True)
        with log_path.open("w", encoding="utf-8") as handle:
            for item in rows:
                handle.write(json.dumps(item) + "\n")

        db_path = paths.summaries_db(self.home)
        db_path.parent.mkdir(parents=True, exist_ok=True)
        with closing(sqlite3.connect(db_path)) as conn:
            conn.execute(
                """
                CREATE TABLE IF NOT EXISTS conversation_summaries (
                    conversation_id TEXT PRIMARY KEY,
                    parent_conversation_id TEXT,
                    nesting_depth INTEGER,
                    status TEXT,
                    step_count INTEGER,
                    last_user_input_step_index INTEGER,
                    not_fully_idle INTEGER,
                    killed INTEGER,
                    title TEXT,
                    workspace_uris TEXT,
                    project_id TEXT,
                    last_modified_time INTEGER,
                    last_user_input_time INTEGER
                )
                """
            )
            conn.execute("DELETE FROM conversation_summaries")
            for conv in self._conversations.values():
                conn.execute(
                    """
                    INSERT OR REPLACE INTO conversation_summaries (
                        conversation_id, parent_conversation_id, nesting_depth, status,
                        step_count, last_user_input_step_index, not_fully_idle, killed,
                        title, workspace_uris, project_id, last_modified_time, last_user_input_time
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                    """,
                    (
                        conv["conversation_id"],
                        conv["parent_conversation_id"],
                        conv["nesting_depth"],
                        conv["status"],
                        conv["step_count"],
                        conv["last_user_input_step_index"],
                        conv["not_fully_idle"],
                        conv["killed"],
                        conv["title"],
                        conv["workspace_uris"],
                        conv["project_id"],
                        int(BASE_TIME),
                        int(BASE_TIME),
                    ),
                )
            conn.commit()

    def _write_conversation_db(self, conversation_id: str, db_steps: list[tuple]) -> None:
        db_path = paths.conversation_db(self.home, conversation_id)
        db_path.parent.mkdir(parents=True, exist_ok=True)
        with closing(sqlite3.connect(db_path)) as conn:
            conn.execute(
                """
                CREATE TABLE IF NOT EXISTS steps (
                    idx INTEGER PRIMARY KEY,
                    step_type INTEGER,
                    status INTEGER,
                    has_subtrajectory INTEGER,
                    error_details BLOB
                )
                """
            )
            conn.execute("DELETE FROM steps")
            conn.executemany(
                "INSERT INTO steps (idx, step_type, status, has_subtrajectory, error_details) "
                "VALUES (?, ?, ?, ?, ?)",
                db_steps,
            )
            conn.commit()


def _sim_classifier(err: dict, *, conversation_model: str | None = None) -> dict:
    pool = pools.pool_for_model(conversation_model)
    return {
        "recoverable": True,
        "category": "usage_limit",
        "limit_type": pool,
        "conversation_model": conversation_model,
        "conversation_pool": pool,
        "blocked_pool": pool,
        "reset_at": BASE_TIME + 300.0,
        "uncertain": False,
    }


class SimAntigravityBackend(transport.AntigravityBackend):
    """Test-only simulated Antigravity send & two-pool usage backend (never touches real host)."""

    def __init__(self, sim: SyntheticDesktopHome, *, clock):
        super().__init__(sim.home)
        self.sim = sim
        self.clock = clock
        self.sent: list[tuple[str, str]] = []
        self.usage_snapshot: dict = {
            "ai_credits_safe": False,
            "pools": {
                POOL_GEMINI: {"available": False, "reset_at": BASE_TIME + 300.0},
                POOL_CLAUDE_GPT: {"available": False, "reset_at": BASE_TIME + 3600.0},
            },
        }

    def usage(self) -> dict:
        return self.usage_snapshot

    def live_quota(self, longest=None, refresh=True):
        """The snapshot above is read in the look itself: no reading is taken beside it."""
        return None

    def app_identity(self):
        return "desktop-sim"

    def loaded(self, thread_id: str, app_identity) -> str:
        _ = (thread_id, app_identity)
        return "loaded"

    def send(self, thread_id: str, prompt: str, *, launch_guard=None, **_kwargs) -> dict:
        with launch_guard if launch_guard is not None else nullcontext(True) as permitted:
            if permitted is not True:
                return {"outcome": "not_started", "error_code": "queue_consent_refused"}
            self.sent.append((thread_id, prompt))
            self.sim.append_step(
                thread_id,
                {
                    "type": "USER_INPUT",
                    "created_at": _iso(self.clock()),
                    "source": "USER_EXPLICIT",
                    "status": "RUNNING",
                    "content": prompt,
                },
            )
        return {"outcome": "accepted"}


def _server_classifier(err: dict, *, conversation_model: str | None = None) -> dict:
    pool = pools.pool_for_model(conversation_model)
    return {
        "recoverable": True,
        "category": "server_5xx",
        "reason": "server_error",
        "conversation_model": conversation_model,
        "conversation_pool": pool,
        "blocked_pool": pool,
        "retry_after": 60,
        "uncertain": False,
    }


def _usage_json(gemini_remaining: float, reset: float) -> bytes:
    """`agy usage --json` (Check 9) with the Gemini weekly bucket at `gemini_remaining`."""
    buckets = [{"id": "gemini-weekly", "window": "weekly", "remaining_fraction": gemini_remaining,
                "reset_time": _iso(reset)},
               {"id": "gemini-5h", "window": "5h", "remaining_fraction": 1.0, "reset_time": _iso(reset)}]
    return json.dumps({"status": "SUCCESS", "command": {"name": "usage", "data": {"groups": [
        {"name": "Gemini Models", "buckets": buckets}]}}}).encode("utf-8")


class LiveUsageBackend(SimAntigravityBackend):
    """The simulated send, with the real usage: recorded stops combined with a fake `agy usage --json`."""

    def __init__(self, sim: SyntheticDesktopHome, *, clock):
        super().__init__(sim, clock=clock)
        self.answer: bytes | Exception = quota.QuotaUnavailable(quota.AGY_FAILED)
        self.runs: list[float] = []
        # The refresh runs at once, in the read that starts it, so the test does not depend on a thread's timing.
        self.quota = quota.QuotaReader(runner=self._run, locate=lambda: Path(r"C:\Example\agy.exe"), clock=clock,
                                       spawn=lambda job: job())

    def _run(self, path, cwd):
        self.runs.append(self.clock())
        if isinstance(self.answer, Exception):
            raise self.answer
        return self.answer

    usage = transport.AntigravityBackend.usage
    live_quota = transport.AntigravityBackend.live_quota


class AntigravityEngineIntegrationTests(unittest.TestCase):
    """Real Engine + Store Schema 6 + AntigravitySource integration scenarios."""

    def _make_harness(self, *, classifier=None, sim_backend: bool = False):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        sim = SyntheticDesktopHome(root / "desktop")
        store = Store(root / "state", migrate=False)
        self.addCleanup(store.close)
        now = [BASE_TIME + 10.0]
        store.set_enabled(True, now[0])
        source = AntigravitySource(sim.home, classifier=classifier)
        backend = (
            (sim_backend if isinstance(sim_backend, type) else SimAntigravityBackend)(sim, clock=lambda: now[0])
            if sim_backend
            else transport.AntigravityBackend(sim.home)
        )
        logs: list[tuple] = []
        engine = Engine(
            store,
            source,
            backend,
            clock=lambda: now[0],
            log=lambda *args: logs.append(args),
            options={
                "reset_grace_seconds": 60,
                "state_poll_seconds": 60,
                "conservative_poll_seconds": 900,
                "delivery_timeout_seconds": 180,
                "settle_seconds": 30,
            },
        )
        return sim, store, source, backend, engine, now, logs

    def test_default_antigravity_source_and_backend_fail_closed_in_real_engine(self):
        sim, store, _src, _backend, engine, _now, _logs = self._make_harness()
        sim.add_conversation(
            CONV_GEMINI,
            steps=[
                {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro", "content": "work"},
                {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "created_at": _iso(BASE_TIME), "error": "quota"},
            ],
        )
        engine.tick()
        self.assertEqual(store.all_records(), [])

    def test_two_pool_end_to_end_isolation_and_marker_delivery_recovery(self):
        sim, store, _src, backend, engine, now, logs = self._make_harness(
            classifier=_sim_classifier, sim_backend=True
        )
        sim.add_conversation(
            CONV_GEMINI,
            steps=[
                {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro", "content": "work"},
                {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "created_at": _iso(BASE_TIME), "error": "quota"},
            ],
        )
        sim.add_conversation(
            CONV_CLAUDE,
            steps=[
                {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "model": "claude-4-sonnet", "content": "work"},
                {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "created_at": _iso(BASE_TIME), "error": "quota"},
            ],
        )
        engine.tick()
        by_thread = {row["thread_id"]: row for row in store.all_records()}
        self.assertEqual(set(by_thread), {CONV_GEMINI, CONV_CLAUDE})
        self.assertEqual(by_thread[CONV_GEMINI]["conversation_pool"], POOL_GEMINI)
        self.assertEqual(by_thread[CONV_GEMINI]["blocked_pool"], POOL_GEMINI)
        self.assertEqual(by_thread[CONV_CLAUDE]["conversation_pool"], POOL_CLAUDE_GPT)
        self.assertEqual(by_thread[CONV_CLAUDE]["blocked_pool"], POOL_CLAUDE_GPT)
        self.assertEqual(backend.sent, [])

        # Advance past reset_at + grace; only gemini resets and AI credits are proven safe.
        now[0] = BASE_TIME + 400.0
        backend.usage_snapshot = {
            "ai_credits_safe": True,
            "pools": {
                POOL_GEMINI: {"available": True, "reset_at": None},
                POOL_CLAUDE_GPT: {"available": False, "reset_at": BASE_TIME + 3600.0},
            },
        }
        engine.tick()
        self.assertEqual(len(backend.sent), 1)
        self.assertEqual(backend.sent[0][0], CONV_GEMINI)
        self.assertIn(by_thread[CONV_GEMINI]["marker"], backend.sent[0][1])

        # Next tick correlates the marker USER_INPUT step -> turn_started.
        now[0] += 2.0
        engine.tick()
        by_thread = {row["thread_id"]: row for row in store.all_records()}
        self.assertEqual(by_thread[CONV_GEMINI]["state"], "turn_started")
        self.assertEqual(by_thread[CONV_CLAUDE]["state"], "waiting_for_usage")

        # Add completed PLANNER_RESPONSE -> turn_completed, then settle -> recovered.
        now[0] += 5.0
        sim.append_step(
            CONV_GEMINI,
            {
                "type": "PLANNER_RESPONSE",
                "created_at": _iso(now[0]),
                "model": "gemini-2.5-pro",
                "status": "DONE",
                "output_tokens": 120,
            },
        )
        engine.tick()
        by_thread = {row["thread_id"]: row for row in store.all_records()}
        self.assertEqual(by_thread[CONV_GEMINI]["state"], "turn_completed")

        now[0] += 40.0
        engine.tick()
        by_thread = {row["thread_id"]: row for row in store.all_records()}
        self.assertEqual(by_thread[CONV_GEMINI]["state"], "recovered")
        self.assertEqual(by_thread[CONV_CLAUDE]["state"], "waiting_for_usage")
        self.assertEqual(len(backend.sent), 1)

    def test_ai_credits_unsafe_refuses_send_even_when_pool_available(self):
        sim, store, _src, backend, engine, now, _logs = self._make_harness(
            classifier=_sim_classifier, sim_backend=True
        )
        sim.add_conversation(
            CONV_GEMINI,
            steps=[
                {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro", "content": "work"},
                {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "created_at": _iso(BASE_TIME), "error": "quota"},
            ],
        )
        engine.tick()
        now[0] = BASE_TIME + 400.0
        backend.usage_snapshot = {
            "ai_credits_safe": False,
            "pools": {
                POOL_GEMINI: {"available": True, "reset_at": None},
                POOL_CLAUDE_GPT: {"available": True, "reset_at": None},
            },
        }
        engine.tick()
        self.assertEqual(backend.sent, [])
        row = store.all_records()[0]
        self.assertIn(row["state"], ("waiting_reset", "waiting_for_usage", "waiting_poll"))

    def test_a_temporary_stop_is_sent_only_once_the_live_reading_shows_quota_left(self):
        # Owner's decision 2026-12-13 ("코덱스 쪽과 같은 방법"): as Codex Auto Resume sent only on a live usage
        # reading with quota left, a server error waits for `agy usage --json` to show its pool has some.
        sim, store, _src, backend, engine, now, _logs = self._make_harness(
            classifier=_server_classifier, sim_backend=LiveUsageBackend
        )
        sim.add_conversation(
            CONV_GEMINI,
            steps=[
                {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro", "content": "work"},
                {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "created_at": _iso(BASE_TIME), "error": "busy"},
            ],
        )
        engine.tick()
        record, = store.all_records()
        self.assertEqual((record["category"], record["blocked_pool"]), ("server_5xx", POOL_GEMINI))
        self.assertEqual(backend.sent, [])

        def ticks(until):
            while now[0] < until:
                now[0] += 30.0
                engine.tick()
            return store.all_records()[0]

        # The reading cannot be taken: held, unknown.
        record = ticks(BASE_TIME + 900.0)
        self.assertEqual(backend.sent, [])
        self.assertEqual((record["state"], record["last_error"]), ("waiting_for_usage", "usage_unknown"))
        self.assertTrue(backend.runs)
        # `agy` ran at most once per cached reading, not on every tick.
        self.assertLessEqual(len(backend.runs), 900 // quota.CACHE_SECONDS + 1)

        # The pool reads 0: held, until its reset. The read that starts the refresh still answers unknown (it never
        # waits for agy); the engine's next look gets the reading.
        backend.answer = _usage_json(0.0, BASE_TIME + 2400.0)
        backend.quota.forget()
        record = ticks(BASE_TIME + 2100.0)
        self.assertEqual(backend.sent, [])
        self.assertEqual((record["state"], record["last_error"]), ("waiting_for_usage", "usage_unavailable"))

        # Quota left: sent, once.
        backend.answer = _usage_json(0.4, BASE_TIME + 9000.0)
        record = ticks(BASE_TIME + 4000.0)
        self.assertEqual(len(backend.sent), 1)
        self.assertEqual(backend.sent[0][0], CONV_GEMINI)
        self.assertIn(record["marker"], backend.sent[0][1])

    def test_a_temporary_stop_waits_for_the_reading_it_asked_for_and_never_a_quarter_of_an_hour(self):
        """v0.6.26 read usage in the look itself. Here the look starts the reading, and the next one has it."""
        sim, store, _src, backend, engine, now, _logs = self._make_harness(
            classifier=_server_classifier, sim_backend=LiveUsageBackend
        )
        sim.add_conversation(
            CONV_GEMINI,
            steps=[
                {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro", "content": "work"},
                {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "created_at": _iso(BASE_TIME), "error": "busy"},
            ],
        )
        backend.answer = _usage_json(0.4, BASE_TIME + 9000.0)
        engine.tick()
        asked = None
        while not backend.sent and now[0] < BASE_TIME + 900.0:
            now[0] += 5.0
            engine.tick()
            asked = asked or (now[0] if backend.runs else None)
        self.assertEqual(len(backend.sent), 1)
        self.assertLessEqual(now[0] - asked, 20.0, "the next look after the reading came")
        self.assertEqual(len(backend.runs), 1)

    def _temporary_stop(self):
        harness = self._make_harness(classifier=_server_classifier, sim_backend=LiveUsageBackend)
        harness[0].add_conversation(
            CONV_GEMINI,
            steps=[
                {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro", "content": "work"},
                {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "created_at": _iso(BASE_TIME), "error": "busy"},
            ],
        )
        return harness

    def test_a_temporary_stop_is_never_retried_on_a_reading_from_before_it(self):
        """The quota may have run out since, or the account have changed: v0.6.26 read usage in the look itself."""
        for age in (0.0, quota.CACHE_SECONDS + 60.0):        # one still kept, and one used while its successor is taken
            with self.subTest(age=age):
                _sim, store, _src, backend, engine, now, _logs = self._temporary_stop()
                backend.answer = _usage_json(0.4, BASE_TIME + 9000.0)
                now[0] -= age
                backend.quota.read()
                now[0] += age
                backend.answer = _usage_json(0.0, BASE_TIME + 9000.0)
                while now[0] < BASE_TIME + 900.0:
                    now[0] += 5.0
                    engine.tick()
                self.assertEqual(backend.sent, [])
                self.assertEqual(store.all_records()[0]["last_error"], "usage_unavailable")

    def test_a_temporary_stop_after_a_limit_that_was_lifted_goes_on_the_live_reading(self):
        """A person may use a banked reset, or the limit be lifted for everyone: v0.6.26 asked the live usage alone."""
        ahead = BASE_TIME + 3650 * 86400.0          # the backend's own usage is told by the real clock
        left, none = _usage_json(0.4, ahead), _usage_json(0.0, ahead)
        one_window = json.dumps({"command": {"data": {"groups": [{"buckets": [
            {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.4, "reset_time": _iso(ahead)}]}]}}}).encode()
        for name, stopped, answer, sent in (("lifted since", -600.0, left, 1), ("not lifted", -600.0, none, 0),
                                            ("one window unread", -600.0, one_window, 0),
                                            ("no reading", -600.0, quota.QuotaUnavailable(quota.AGY_FAILED), 0),
                                            ("the limit came after the error", 5.0, left, 0)):
            with self.subTest(name):
                _sim, _store, _src, backend, engine, now, _logs = self._temporary_stop()
                backend.answer = answer
                at = BASE_TIME + stopped
                with mock.patch.object(usage, "_conversation_stops", lambda *_: {POOL_GEMINI: (at, ahead, at)}):
                    while now[0] < BASE_TIME + 1200.0:
                        now[0] += 15.0
                        engine.tick()
                self.assertEqual(len(backend.sent), sent)

    def test_a_first_turns_temporary_stop_after_a_lifted_limit_goes_on_the_live_reading(self):
        """The person's message names no model, and nothing answered yet: the error's own model says which quota it is."""
        sim, store, _src, backend, engine, now, _logs = self._make_harness(sim_backend=LiveUsageBackend)
        sim.add_conversation(CONV_GEMINI, steps=[
            {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "content": "work"},
            {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "created_at": _iso(BASE_TIME), "error": "busy"}])
        self._real_stop(sim, 2, BASE_TIME, _step(step=2, reason="MODEL_CAPACITY_EXHAUSTED",
                                               metadata={"model": "gemini-4-carbon-high"}))
        ahead, at = BASE_TIME + 3650 * 86400.0, BASE_TIME - 600.0
        backend.answer = _usage_json(0.4, ahead)
        with mock.patch.object(usage, "_conversation_stops", lambda *_: {POOL_GEMINI: (at, ahead, at)}):
            while now[0] < BASE_TIME + 1200.0:
                now[0] += 15.0
                engine.tick()
        row = store.all_records()[0]
        self.assertEqual(len(backend.sent), 1)
        self.assertEqual((row["conversation_pool"], row["blocked_pool"]), (POOL_GEMINI, POOL_GEMINI))

    def test_a_reading_that_failed_before_the_stop_costs_its_retry_no_quarter_of_an_hour(self):
        _sim, _store, _src, backend, engine, now, _logs = self._temporary_stop()
        now[0] -= quota.CACHE_SECONDS
        backend.quota.read()
        now[0] += quota.CACHE_SECONDS
        backend.answer = _usage_json(0.4, BASE_TIME + 9000.0)
        while not backend.sent and now[0] < BASE_TIME + 900.0:
            now[0] += 5.0
            engine.tick()
        self.assertEqual(len(backend.sent), 1)
        self.assertLess(now[0], BASE_TIME + 120.0)

    def test_a_conversation_that_cannot_be_read_at_its_look_keeps_its_recovery(self):
        """Nothing says it went on: the recovery waits, and goes once it can be read again."""
        for readable in (0, 1, 2):                           # the look's own check, the one before the claim, the last one
            with self.subTest(readable=readable):
                _sim, store, source, backend, engine, now, _logs = self._temporary_stop()
                backend.answer = _usage_json(0.4, BASE_TIME + 9000.0)
                engine.tick()
                latest, looks = source.latest, []

                def unreadable(thread):
                    looks.append(thread)
                    if len(looks) > readable:
                        raise sqlite3.OperationalError("database is locked")
                    return latest(thread)

                with mock.patch.object(source, "latest", unreadable):
                    while now[0] < BASE_TIME + 300.0:
                        now[0] += 15.0
                        looks.clear()
                        engine.tick()
                self.assertEqual(backend.sent, [])
                self.assertTrue(store.all_records()[0]["state"].startswith("waiting_"))
                while not backend.sent and now[0] < BASE_TIME + 1300.0:
                    now[0] += 15.0
                    engine.tick()
                self.assertEqual(len(backend.sent), 1)

    def _stops_again_after_each_continuation(self, *, works_first):
        """A conversation whose every continuation ends in the same server error; returns what was recorded and sent."""
        sim, store, _src, backend, engine, now, _logs = self._make_harness(
            classifier=_server_classifier, sim_backend=True
        )
        # Isolate the chain limit from the separate transient-attempt limit.
        engine.options["max_recovery_attempts"] = 10
        backend.usage_snapshot = {
            "ai_credits_safe": True,
            "pools": {pool: {"available": True, "reset_at": None} for pool in (POOL_GEMINI, POOL_CLAUDE_GPT)},
        }
        sim.add_conversation(
            CONV_GEMINI,
            steps=[
                {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro", "content": "work"},
                {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "created_at": _iso(BASE_TIME), "error": "busy"},
            ],
        )
        answered = 0
        for _ in range(2000):
            now[0] += 60.0
            engine.tick()
            if store.all_records()[-1]["last_error"] in ("chain_cap", "no_progress_budget"):
                break
            if len(backend.sent) == answered:
                continue
            answered = len(backend.sent)
            now[0] += 5.0
            engine.tick()
            if works_first:
                sim.append_step(CONV_GEMINI, {"type": "PLANNER_RESPONSE", "created_at": _iso(now[0]),
                                              "model": "gemini-2.5-pro", "status": "DONE", "output_tokens": 9})
            sim.append_step(CONV_GEMINI, {"type": "ERROR_MESSAGE", "status": "ERROR", "created_at": _iso(now[0] + 1.0),
                                          "error": "busy"})
        return store.all_records(), backend.sent, engine

    def test_a_task_that_stops_again_after_every_continuation_ends_at_the_chain_limit(self):
        records, sent, engine = self._stops_again_after_each_continuation(works_first=True)
        self.assertEqual(len(sent), engine.options["max_chain_continuations"])
        self.assertEqual({row["chain_origin_id"] for row in records}, {records[0]["interruption_id"]})

    def test_a_task_whose_continuations_do_nothing_ends_at_the_no_progress_limit(self):
        records, sent, engine = self._stops_again_after_each_continuation(works_first=False)
        self.assertEqual(len(sent), engine.options["max_no_progress"])
        self.assertEqual({row["chain_origin_id"] for row in records}, {records[0]["interruption_id"]})

    def _real_stop(self, sim, index, when, payload):
        # A real failure record comes from the type-17 step, independently of transcript ERROR_MESSAGE rows.
        transcript_path = paths.transcript_full_path(sim.home, CONV_GEMINI)
        rows = [row for row in sim._steps[CONV_GEMINI] if row["type"] != "ERROR_MESSAGE"]
        transcript_path.write_text("".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
        with closing(sqlite3.connect(paths.conversation_db(sim.home, CONV_GEMINI))) as conn:
            cols = {row[1] for row in conn.execute("PRAGMA table_info(steps)")}
            for col in ("metadata", "step_payload"):
                if col not in cols:
                    conn.execute(f"ALTER TABLE steps ADD COLUMN {col} BLOB")
            conn.execute("UPDATE steps SET metadata=?, step_payload=? WHERE idx=?",
                         (_step_metadata(created=when), payload, index))
            conn.commit()
        with closing(sqlite3.connect(paths.summaries_db(sim.home))) as conn:
            cols = {row[1] for row in conn.execute("PRAGMA table_info(conversation_summaries)")}
            if "raw_summary" not in cols:
                conn.execute("ALTER TABLE conversation_summaries ADD COLUMN raw_summary BLOB")
            conn.execute("UPDATE conversation_summaries SET raw_summary=?",
                         (_raw_summary(modified=when, termination_reason=1),))
            conn.commit()

    def _first_continuation(self, *, classifier=_server_classifier, plug=None, custom=False, quota_stop=False, first=1):
        sim, store, source, backend, engine, now, _ = self._make_harness(classifier=classifier, sim_backend=True)
        if plug is not None:
            engine = Engine(store, source, backend, clock=lambda: now[0], options=engine.options, plug=plug)
        if custom:
            engine.policy_values.update(retry_timing="custom", retry_wait_1="m1", retry_wait_2="m30")
        backend.usage_snapshot = {"ai_credits_safe": True, "pools": {
            pool: {"available": True, "reset_at": None} for pool in (POOL_GEMINI, POOL_CLAUDE_GPT)}}
        sim.add_conversation(CONV_GEMINI, steps=[
            {"type": "USER_INPUT", "step_index": first, "created_at": _iso(BASE_TIME - 5),
             "model": "gemini-2.5-pro", "content": "work"},
            {"type": "ERROR_MESSAGE", "step_index": first + 1, "created_at": _iso(BASE_TIME), "error": "busy"},
        ])
        if classifier is None:
            payload = (_stop(step=first + 1, reset=_iso(BASE_TIME + 60), delay=None) if quota_stop
                       else _step(step=first + 1))
            self._real_stop(sim, first + 1, BASE_TIME, payload)
        engine.tick()
        parent, = store.all_records()
        now[0] = max(parent["next_retry_at"], BASE_TIME + 400)
        engine.tick()
        self.assertEqual(len(backend.sent), 1)
        return sim, store, source, engine, now, parent

    def test_a_custom_message_that_begins_with_a_dash_is_one_the_relay_takes(self):
        """A list's first line. The relay refuses text an argument's reader could take for an option: the recovery never went."""
        from antigravity_auto_resume.antigravity import relay
        sim, store, _src, backend, engine, now, _ = self._make_harness(classifier=_server_classifier, sim_backend=True)
        engine.policy_values.update(continuation_style="custom", custom_message="- Run the tests\n- Fix what fails")
        backend.usage_snapshot = {"ai_credits_safe": True, "pools": {
            pool: {"available": True, "reset_at": None} for pool in (POOL_GEMINI, POOL_CLAUDE_GPT)}}
        sim.add_conversation(CONV_GEMINI, steps=[
            {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro",
             "content": "work"},
            {"type": "ERROR_MESSAGE", "step_index": 2, "created_at": _iso(BASE_TIME), "error": "busy"}])
        engine.tick()
        now[0] = max(store.all_records()[0]["next_retry_at"], BASE_TIME + 400)
        engine.tick()
        (thread, text), = backend.sent
        self.assertIsNone(relay._payload_problem(thread, text))
        self.assertEqual(text, " - Run the tests\n- Fix what fails\n\n" + store.all_records()[0]["marker"])
        self.assertEqual(relay._payload_problem(thread, text[1:]), "refused:text", "what it was before")

    def _fail_continuation(self, sim, now, *, progress=True, foreign=False):
        if foreign:
            sim.append_step(CONV_GEMINI, {"type": "USER_INPUT", "created_at": _iso(now[0]),
                                          "content": "my next task", "source": "USER_EXPLICIT", "status": "DONE"})
        if progress:
            sim.append_step(CONV_GEMINI, {"type": "PLANNER_RESPONSE", "created_at": _iso(now[0]),
                                          "status": "DONE", "output_tokens": 9})
        return sim.append_step(CONV_GEMINI, {"type": "ERROR_MESSAGE", "created_at": _iso(now[0]),
                                              "status": "ERROR", "error": "busy"})

    def test_a_stop_on_the_very_first_message_is_continued_once(self):
        """One prompt and nothing after it: its user step is step 0 and the app's own list says -1. The stop was passed
        over as `projection_stale` (found in the published 0.1.0, 2026-12-19). Fails with -1 read as a list behind."""
        sim, store, source, engine, now, parent = self._first_continuation(classifier=None, quota_stop=True, first=0)
        self.assertEqual((parent["category"], parent["turn_id"]), ("usage_limit", step_turn_id(CONV_GEMINI, 1)))
        self.assertGreaterEqual(parent["next_retry_at"], BASE_TIME + 60)
        self.assertIn(parent["marker"], engine.backend.sent[0][1])
        now[0] += 5
        engine.watch()
        self.assertEqual(store.get(parent["interruption_id"])["recovery_turn_id"], step_turn_id(CONV_GEMINI, 2))
        sim.append_step(CONV_GEMINI, {"type": "PLANNER_RESPONSE", "created_at": _iso(now[0]), "status": "DONE",
                                      "output_tokens": 9})
        for _ in range(3):
            now[0] += 60
            engine.tick()
        self.assertEqual(store.get(parent["interruption_id"])["state"], "recovered")
        self.assertEqual(len(engine.backend.sent), 1)

    def test_antigravity_s_own_notice_between_a_message_and_its_stop_hides_neither(self):
        """A conversation taken up again got a SYSTEM_MESSAGE step (101, "stopped due to server restart") right after the
        user's, and the stop only after that (measured 2026-12-19, both sends). The continuation is still correlated by its
        marker, and its stop is still that message's. Fails where the step after a user's is taken for its outcome."""
        sim, store, source, engine, now, parent = self._first_continuation(classifier=None, quota_stop=True, first=0)
        now[0] += 5
        sim.append_step(CONV_GEMINI, {"type": "SYSTEM_MESSAGE", "created_at": _iso(now[0]), "source": "SYSTEM",
                                      "status": "DONE", "content": "stopped due to server restart"})
        index = sim.append_step(CONV_GEMINI, {"type": "ERROR_MESSAGE", "created_at": _iso(now[0]), "status": "ERROR",
                                              "error": "busy"})
        self.assertEqual(index, 4)                                    # the marker's message is step 2, the notice step 3
        self._real_stop(sim, index, now[0], _stop(step=index, reset=_iso(now[0] + 600), delay=None))
        engine.collect()
        child = store.all_records()[-1]
        self.assertEqual((child["parent_interruption_id"], child["turn_id"], child["category"]),
                         (parent["interruption_id"], step_turn_id(CONV_GEMINI, index), "usage_limit"))
        self.assertEqual(store.get(parent["interruption_id"])["recovery_turn_id"], step_turn_id(CONV_GEMINI, 2))
        self.assertTrue(source.failure_matches(child))
        engine.tick()
        self.assertEqual(len(engine.backend.sent), 1)                 # nothing before the new stop's own reset

    def test_the_sidecar_s_last_look_and_the_power_check_read_a_first_message_s_list_as_current(self):
        sim, store, source, _backend, engine, now, _logs = self._make_harness(classifier=_server_classifier)
        sim.add_conversation(CONV_GEMINI, steps=[
            {"type": "USER_INPUT", "step_index": 0, "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro",
             "content": "work"},
            {"type": "ERROR_MESSAGE", "step_index": 1, "created_at": _iso(BASE_TIME), "error": "busy"}])
        engine.collect()
        row, = store.all_records()
        self.assertTrue(source.failure_matches(row))
        self.assertEqual(source.projection(CONV_GEMINI), {"table": True, "fresh": True})

    def test_a_quota_stop_after_a_user_turn_rewind_is_detected_and_recovered_once(self):
        sim, store, source, backend, engine, now, _logs = self._make_harness(classifier=None, sim_backend=True)
        backend.usage_snapshot = {"ai_credits_safe": True, "pools": {
            pool: {"available": True, "reset_at": None} for pool in (POOL_GEMINI, POOL_CLAUDE_GPT)}}
        # User edited step 2 in place before hitting a real type-17 QUOTA_EXHAUSTED stop at step 4.
        sim.add_conversation(
            CONV_GEMINI,
            steps=[
                {"type": "USER_INPUT", "step_index": 0, "created_at": _iso(BASE_TIME - 30),
                 "source": "USER_EXPLICIT", "model": "gemini-2.5-pro", "content": "start"},
                {"type": "PLANNER_RESPONSE", "step_index": 1, "created_at": _iso(BASE_TIME - 25),
                 "model": "gemini-2.5-pro", "status": "DONE", "output_tokens": 20},
                {"type": "USER_INPUT", "step_index": 2, "created_at": _iso(BASE_TIME - 20),
                 "source": "USER_EXPLICIT", "model": "claude-4-sonnet", "content": "abandoned"},
                {"type": "PLANNER_RESPONSE", "step_index": 3, "created_at": _iso(BASE_TIME - 15),
                 "model": "claude-4-sonnet", "status": "DONE", "output_tokens": 90},
                {"type": "USER_INPUT", "step_index": 2, "created_at": _iso(BASE_TIME - 10),
                 "source": "USER_EXPLICIT", "model": "gemini-2.5-pro", "content": "edited"},
                {"type": "PLANNER_RESPONSE", "step_index": 3, "created_at": _iso(BASE_TIME - 5),
                 "model": "gemini-2.5-pro", "status": "DONE", "output_tokens": 30},
                {"type": "ERROR_MESSAGE", "step_index": 4, "created_at": _iso(BASE_TIME), "error": "quota"},
            ],
            db_steps=[
                (0, 14, 3, 0, None),
                (1, 15, 3, 0, None),
                (2, 14, 3, 0, None),
                (3, 15, 3, 0, None),
                (4, 17, 3, 0, None),
            ],
        )
        # Keep summary step_count aligned with active turns (4), not raw appended rows (6).
        with closing(sqlite3.connect(paths.summaries_db(sim.home))) as conn, conn:
            conn.execute("UPDATE conversation_summaries SET step_count = 4, last_user_input_step_index = 2")
        self._real_stop(sim, 4, BASE_TIME, _stop(step=4, reset=_iso(BASE_TIME + 60), delay=None))
        self.assertEqual(source.projection(CONV_GEMINI), {"table": True, "fresh": True})

        engine.collect()
        parent, = store.all_records()
        self.assertEqual((parent["category"], parent["blocked_pool"], parent["turn_id"]),
                         ("usage_limit", POOL_GEMINI, step_turn_id(CONV_GEMINI, 4)))

        now[0] = max(parent["next_retry_at"], BASE_TIME + 400)
        engine.tick()
        self.assertEqual(len(backend.sent), 1)
        self.assertIn(parent["marker"], backend.sent[0][1])
        with closing(sqlite3.connect(paths.conversation_db(sim.home, CONV_GEMINI))) as conn, conn:
            conn.execute("INSERT INTO steps (idx, step_type, status, has_subtrajectory, error_details) "
                         "VALUES (5, 14, 3, 0, NULL)")

        now[0] += 5
        engine.watch()
        self.assertEqual(store.get(parent["interruption_id"])["recovery_turn_id"], step_turn_id(CONV_GEMINI, 5))

        sim.append_step(CONV_GEMINI, {"type": "PLANNER_RESPONSE", "created_at": _iso(now[0]),
                                      "model": "gemini-2.5-pro", "status": "DONE", "output_tokens": 15})
        for _ in range(3):
            now[0] += 60
            engine.tick()
        self.assertEqual(store.get(parent["interruption_id"])["state"], "recovered")
        self.assertEqual(len(backend.sent), 1)

    def test_uncorrelated_continuation_links_by_marker_and_keeps_both_ids(self):
        sim, store, source, engine, now, parent = self._first_continuation()
        self.assertIsNone(store.get(parent["interruption_id"])["recovery_turn_id"])
        now[0] += 5
        index = self._fail_continuation(sim, now)
        engine.collect()  # Before the watch can correlate the delivery.
        child = store.all_records()[-1]
        self.assertEqual(child["parent_interruption_id"], parent["interruption_id"])
        self.assertEqual(child["turn_id"], step_turn_id(CONV_GEMINI, index))
        self.assertEqual(child["interruption_id"], ids.interruption_id(
            CONV_GEMINI, step_turn_id(CONV_GEMINI, index), now[0], index))
        self.assertEqual(store.get(parent["interruption_id"])["recovery_turn_id"], step_turn_id(CONV_GEMINI, 3))
        self.assertIs(source.turn_progress(CONV_GEMINI, child["turn_id"]), True)
        self.assertTrue(source.failure_matches(child))

    def test_real_type_17_failure_of_correlated_continuation_uses_custom_ladder(self):
        sim, store, source, engine, now, parent = self._first_continuation(classifier=None, custom=True)
        now[0] += 5
        engine.watch()
        self.assertEqual(store.get(parent["interruption_id"])["recovery_turn_id"], step_turn_id(CONV_GEMINI, 3))
        index = self._fail_continuation(sim, now)
        self._real_stop(sim, index, now[0], _step(step=index, reason="MODEL_CAPACITY_EXHAUSTED"))
        engine.collect()
        child = store.all_records()[-1]
        self.assertEqual(child["interruption_id"], ids.interruption_id(
            CONV_GEMINI, step_turn_id(CONV_GEMINI, index), now[0] - 5, index))
        with self.subTest(check="progress"):
            self.assertIs(source.turn_progress(CONV_GEMINI, step_turn_id(CONV_GEMINI, index)), True)
        with self.subTest(check="parent"):
            self.assertEqual(child["parent_interruption_id"], parent["interruption_id"])
        with self.subTest(check="ladder"):
            self.assertEqual(child["next_retry_at"] - child["detected_at"], 1800)

    def test_unmeasured_failure_is_not_admitted_even_if_a_plug_wants_it(self):
        # An undocumented code without a confirmed reason or pool is no authority to send.
        for answer in (Alternative.ADMIT, Alternative.AS_TIMEOUT):
            with self.subTest(answer=answer):
                plug = Asked(wants=True, admission=answer)
                sim, store, source, engine, now, parent = self._first_continuation(
                    classifier=None, plug=plug, custom=True)
                now[0] += 5
                engine.watch()
                index = self._fail_continuation(sim, now)
                self._real_stop(sim, index, now[0], _step(step=index, code=999))
                engine.collect()
                self.assertEqual(len(store.all_records()), 1)
                self.assertFalse([args for hook, args in plug.asked if hook == "admission"])
                self.assertEqual(len(engine.backend.sent), 1)

    def test_confirmed_capacity_failure_keeps_the_parent_and_server_retry_info(self):
        plug = Asked(wants=True, admission=Alternative.CAPACITY)
        sim, store, source, engine, now, parent = self._first_continuation(
            classifier=None, plug=plug, custom=True)
        now[0] += 5
        engine.watch()
        index = self._fail_continuation(sim, now)
        self._real_stop(sim, index, now[0], _step(step=index, reason="MODEL_CAPACITY_EXHAUSTED", retry=(1800, 0)))
        engine.collect()
        child = store.all_records()[-1]
        facts = [args[0] for hook, args in plug.asked if hook == "admission"][-1]
        self.assertEqual(facts["chain"]["interruption_id"], parent["interruption_id"])
        self.assertEqual(child["next_retry_at"] - child["detected_at"], 1800)
        self.assertEqual(facts["turn_id"], child["turn_id"])
        self.assertEqual(facts["blocked_pool"], POOL_GEMINI)
        self.assertEqual(child["parent_interruption_id"], parent["interruption_id"])
        self.assertTrue(source.failure_matches(child))

    def test_second_real_quota_stop_in_continuation_inherits_chain_and_ignores_transient_attempt_limit(self):
        sim, store, source, engine, now, parent = self._first_continuation(classifier=None, quota_stop=True)
        now[0] += 5
        engine.watch()
        engine.options["max_recovery_attempts"] = 0
        index = self._fail_continuation(sim, now)
        self._real_stop(sim, index, now[0], _stop(step=index, reset=_iso(now[0] + 300), delay=None))
        engine.collect()
        child = store.all_records()[-1]
        self.assertEqual(child["category"], "usage_limit")
        self.assertEqual(child["parent_interruption_id"], parent["interruption_id"])
        self.assertEqual(child["chain_continuations"], 1)
        self.assertEqual(child["no_progress_count"], 0)
        self.assertEqual(child["state"], "waiting_reset")
        self.assertTrue(source.failure_matches(child))

    def _quota_stops_after_each_continuation(self, *, progress, rounds):
        """A conversation that meets the usage limit again in every continuation, five hours apart; its records and sends."""
        sim, store, source, engine, now, parent = self._first_continuation(classifier=None, quota_stop=True)
        for _ in range(rounds):
            sent = len(engine.backend.sent)
            now[0] += 5
            engine.watch()
            reset = now[0] + 5 * 3600
            index = self._fail_continuation(sim, now, progress=progress)
            self._real_stop(sim, index, now[0], _stop(step=index, reset=_iso(reset), delay=None))
            engine.tick()
            now[0] = reset + 400
            engine.tick()
            if len(engine.backend.sent) == sent:
                break
        return store.all_records(), engine

    def test_a_task_that_works_until_each_next_usage_limit_is_never_stopped_by_the_chain_limit(self):
        # Codex Auto Resume issue 73, taken on 2026-12-11 (STANDARDS A21): a usage limit after progress spends no link.
        records, engine = self._quota_stops_after_each_continuation(progress=True, rounds=12)
        self.assertGreater(12, engine.options["max_chain_continuations"])
        self.assertEqual(len(engine.backend.sent), 13)
        self.assertEqual({row["chain_origin_id"] for row in records}, {records[0]["interruption_id"]})
        for before, after in zip(records, records[1:]):
            self.assertEqual(after["parent_interruption_id"], before["interruption_id"])
        self.assertEqual({row["chain_continuations"] for row in records}, {1})
        self.assertEqual({row["no_progress_count"] for row in records}, {0})

    def test_usage_limits_met_again_with_nothing_done_end_at_the_no_progress_limit(self):
        records, engine = self._quota_stops_after_each_continuation(progress=False, rounds=12)
        self.assertEqual(len(engine.backend.sent), engine.options["max_no_progress"])
        self.assertEqual((records[-1]["state"], records[-1]["last_error"]), ("no_progress_exhausted", "no_progress_budget"))

    def test_a_persons_later_failed_message_starts_its_own_chain(self):
        sim, store, source, engine, now, parent = self._first_continuation()
        now[0] += 5
        engine.watch()
        sim.append_step(CONV_GEMINI, {"type": "PLANNER_RESPONSE", "created_at": _iso(now[0]),
                                      "status": "DONE", "output_tokens": 9})
        index = self._fail_continuation(sim, now, foreign=True, progress=False)
        engine.collect()
        child = store.all_records()[-1]
        self.assertEqual(child["turn_id"], step_turn_id(CONV_GEMINI, index))
        self.assertEqual(child["chain_origin_id"], child["interruption_id"])
        self.assertIsNone(child["parent_interruption_id"])
        self.assertIs(source.turn_progress(CONV_GEMINI, child["turn_id"]), False)

    def test_subagent_excluded_and_user_turn_supersedes_waiting_interruption(self):
        sim, store, _src, backend, engine, now, _logs = self._make_harness(
            classifier=_sim_classifier, sim_backend=True
        )
        sim.add_conversation(
            CONV_GEMINI,
            steps=[
                {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro", "content": "work"},
                {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "created_at": _iso(BASE_TIME), "error": "quota"},
            ],
        )
        sim.add_conversation(
            CONV_SUBAGENT,
            parent_id=CONV_GEMINI,
            nesting_depth=1,
            steps=[
                {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro", "content": "sub"},
                {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "created_at": _iso(BASE_TIME), "error": "quota"},
            ],
        )
        engine.tick()
        self.assertEqual([r["thread_id"] for r in store.all_records()], [CONV_GEMINI])

        # User continues the conversation manually; recovery must supersede without sending.
        now[0] = BASE_TIME + 400.0
        backend.usage_snapshot = {
            "ai_credits_safe": True,
            "pools": {POOL_GEMINI: {"available": True, "reset_at": None}},
        }
        sim.append_step(
            CONV_GEMINI,
            {
                "type": "USER_INPUT",
                "created_at": _iso(now[0] - 10.0),
                "source": "USER_EXPLICIT",
                "status": "DONE",
                "content": "I continued myself",
            },
        )
        engine.tick()
        self.assertEqual(backend.sent, [])
        self.assertEqual(store.all_records()[0]["state"], "superseded_by_user")

    def test_measured_conversation_db_readonly_identity_project_key_and_tokens(self):
        with tempfile.TemporaryDirectory() as tmp:
            sim = SyntheticDesktopHome(Path(tmp) / "desktop")
            sim.add_conversation(
                CONV_GEMINI,
                title="  Port Antigravity   Engine  ",
                workspace_uris='["file:///C:/Users/ExampleUser/antigravity-repo"]',
                steps=[
                    {
                        "type": "USER_INPUT",
                        "step_index": 1,
                        "created_at": _iso(BASE_TIME),
                        "model": "gemini-2.5-pro",
                        "input_tokens": 100,
                        "output_tokens": 50,
                        "cache_read_tokens": 25,
                        "content": "check",
                    },
                ],
                db_steps=[
                    (1, 4, 3, 0, b""),
                    (2, 19, 4, 0, b"quota-blob"),
                ],
            )
            src = AntigravitySource(sim.home)
            self.assertEqual(
                src.identity(CONV_GEMINI),
                {"name": "Port Antigravity Engine", "project": "antigravity-repo"},
            )
            self.assertEqual(len(src.project_key(CONV_GEMINI)), 64)
            self.assertEqual(src.task_facts(CONV_GEMINI, tokens=True), {"print": None, "tokens": 175})
            steps = src.conversation_steps(CONV_GEMINI)
            self.assertEqual(len(steps), 2)
            self.assertEqual(steps[1]["error_details_bytes"], 10)
            db_file = paths.conversation_db(sim.home, CONV_GEMINI)
            self.assertFalse(Path(str(db_file) + "-wal").exists())
            self.assertFalse(Path(str(db_file) + "-shm").exists())
            self.assertEqual(src.rescan_evidence(CONV_GEMINI, step_turn_id(CONV_GEMINI, 1)), "still_latest")
            with self.assertRaises(PermissionError):
                history.read_conversation_steps(Path(tmp) / ".gemini" / "oauth_cache", CONV_GEMINI)

    def test_a_conversation_without_a_folder_has_no_project(self):
        """Antigravity writes its folders as a list: an empty one was taken for a folder named "[]"."""
        from antigravity_auto_resume.antigravity.source import _first_workspace_path
        for empty in ("[]", " [ ] ", "", None, [], '[""]'):
            with self.subTest(empty=empty):
                self.assertFalse(_first_workspace_path(empty))
        self.assertEqual(_first_workspace_path('[7, "file:///C:/work/one", "file:///C:/work/two"]'), str(Path("C:/work/one")))
        self.assertEqual(_first_workspace_path("file:///C:/work/one,file:///C:/work/two"), str(Path("C:/work/one")))
        home = SyntheticDesktopHome(Path(self.enterContext(tempfile.TemporaryDirectory())))
        home.add_conversation(CONV_GEMINI, title="No folder", workspace_uris="[]")
        source = AntigravitySource(home.home)
        self.assertEqual(source.identity(CONV_GEMINI), {"name": "No folder", "project": None})
        self.assertIsNone(source.project_key(CONV_GEMINI))

    def test_the_model_a_turn_stopped_on_is_the_stops_own(self):
        """What the conversation answered with last is asked only where the stop is no longer its latest, or says none."""
        class Told:
            def __init__(self, stop):
                self.stop = stop

            def latest(self, thread_id):
                if isinstance(self.stop, Exception):
                    raise self.stop
                return self.stop

            def read_conversation(self, thread_id):
                return {"conversation_model": "gemini-4-hydrogen-low"}

        row = {"thread_id": CONV_CLAUDE, "turn_id": "turn-1", "conversation_model": "claude-opus-5-5-high"}
        for stop, model in (({"turn_id": "turn-1", "conversation_model": "claude-opus-5-5-high"}, "claude-opus-5-5-high"),
                            ({"turn_id": "turn-2", "conversation_model": "claude-opus-5-5-high"}, "gemini-4-hydrogen-low"),
                            ({"turn_id": "turn-1", "conversation_model": None}, "gemini-4-hydrogen-low"),
                            (None, "gemini-4-hydrogen-low"), (OSError("busy"), "gemini-4-hydrogen-low")):
            with self.subTest(stop=stop):
                self.assertEqual(modelchoice._stopped_model(Told(stop), row), model)

    def test_labels_are_one_line_of_at_most_72_characters(self):
        """B8 and D6: Antigravity's own title and the workspace folder's name, cut to 72 with the ellipsis counted."""
        with tempfile.TemporaryDirectory() as tmp:
            sim = SyntheticDesktopHome(Path(tmp) / "desktop")
            long_title = "Port the watcher\nto Antigravity " + "and keep every rule " * 6
            folder = "f" * 90
            sim.add_conversation(CONV_GEMINI, title=long_title,
                                 workspace_uris='["file:///C:/Users/ExampleUser/%s"]' % folder,
                                 steps=[{"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME),
                                         "model": "gemini-2.5-pro", "content": "check"}])
            exact = "x" * 72
            sim.add_conversation(CONV_CLAUDE, title=exact,
                                 steps=[{"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME),
                                         "model": "claude-4-sonnet", "content": "check"}])
            src = AntigravitySource(sim.home)
            labels = src.identity(CONV_GEMINI)
            for label in labels.values():
                self.assertEqual(len(label), 72)
                self.assertTrue(label.endswith("\u2026"))
                self.assertNotIn("\n", label)
            self.assertTrue(labels["name"].startswith("Port the watcher to Antigravity and keep"))
            self.assertEqual(src.identity(CONV_CLAUDE)["name"], exact)


if __name__ == "__main__":
    unittest.main()
