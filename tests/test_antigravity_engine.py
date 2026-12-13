"""End-to-end Engine + Store (Schema 6) + AntigravitySource integration tests."""
from __future__ import annotations

from contextlib import closing, nullcontext
from datetime import datetime, timezone
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest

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
)
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.store import Store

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
        kinds = {"USER_INPUT": 14, "PLANNER_RESPONSE": 15, "ERROR_MESSAGE": 17}
        rows = [(row["step_index"], kinds[row["type"]], 3, 0, None)
                for row in self._steps[conversation_id] if row["type"] in kinds]
        self._write_conversation_db(conversation_id, rows)

    def _flush_conversation(self, conversation_id: str) -> None:
        rows = self._steps[conversation_id]
        meta = self._conversations[conversation_id]
        user_steps = [r["step_index"] for r in rows if r.get("type") == "USER_INPUT"]
        meta["step_count"] = len([r for r in rows if r.get("type") in ("USER_INPUT", "PLANNER_RESPONSE")])
        meta["last_user_input_step_index"] = max(user_steps) if user_steps else 0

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
                history.read_conversation_steps(sim.home / "oauth_cache", CONV_GEMINI)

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
