"""The watcher backend against a scratch conversation store and a file-only relay."""
from __future__ import annotations

from contextlib import closing, contextmanager, nullcontext
import json
from pathlib import Path
import os
import sqlite3
import subprocess
import tempfile
import threading
import time
import unittest
from uuid import uuid4
from unittest.mock import patch

from antigravity_auto_resume import machine
from antigravity_auto_resume.antigravity import AntigravitySource, paths, relay, transport
from antigravity_auto_resume.domain.errors import AdapterError
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.store import Store
from test_antigravity_engine import BASE_TIME, CONV_GEMINI, SyntheticDesktopHome, _iso, _sim_classifier

MARKER = "[antigravity-auto-resume:0123456789abcdef]"
PROMPT = "Continue the test.\n\n" + MARKER


class BackendTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.desktop = SyntheticDesktopHome(root / "desktop")
        self.product = root / "product"
        self.product.mkdir()
        self.root = relay.relay_root(self.product)
        self.root.mkdir()
        self.backend = transport.AntigravityBackend(self.desktop.home, product_home=self.product)
        self.desktop.add_conversation(CONV_GEMINI)
        self.requests = []
        self.enterContext(patch.dict(os.environ, {relay.config.ENV_HOME: str(self.product),
                                                 paths.ENV_ANTIGRAVITY_HOME: str(self.desktop.home)}))
        self.spawn = self.enterContext(patch.object(subprocess, "Popen", side_effect=AssertionError("unexpected process")))

    def beat(self, *, pid=None, started=None, last_beat=None):
        now = time.time()
        if started is None:
            started = now - 1
        relay.atomic_json(self.root / "heartbeat.json", {
            "format": relay.BEAT_FORMAT, "pid": pid if pid is not None else os.getpid(),
            "started_at": started, "last_beat_at": last_beat if last_beat is not None else now,
        })
        return (pid if pid is not None else os.getpid(), started)

    def status(self, status, not_fully_idle=0):
        with closing(sqlite3.connect(paths.summaries_db(self.desktop.home))) as db, db:
            db.execute("UPDATE conversation_summaries SET status=?, not_fully_idle=? WHERE conversation_id=?",
                       (status, not_fully_idle, CONV_GEMINI))

    def answer(self, outcome, *, before_claim=None, after_claim=None, receipt_fields=None):
        """Take exactly one file the same way the sidecar does, and publish a synthetic receipt."""
        stop = threading.Event()
        errors = []

        def finish():
            stop.set()
            worker.join(5)
            self.assertFalse(worker.is_alive())
            if errors:
                raise errors[0]

        def free(action):
            """As the sidecar waits for a file that something on this PC holds for a moment (run_relay.Relay._out_of_drop)."""
            for _look in range(100):
                try:
                    return action()
                except PermissionError:
                    time.sleep(0.02)
            return action()

        def work():
            try:
                while not stop.is_set():
                    pending = next((self.root / "requests").glob("*.json"), None)
                    if pending is None:
                        stop.wait(0.01)
                        continue
                    if before_claim:
                        before_claim()
                    claimed = self.root / pending.name
                    free(lambda: pending.rename(claimed))
                    request = json.loads(free(claimed.read_bytes))
                    self.requests.append(request)
                    result = relay.request_problem(request, pending.stem, time.time()) or outcome
                    if after_claim:
                        after_claim()
                    if outcome != "unanswered" or result != outcome:
                        receipts = self.root / "results"
                        receipts.mkdir(exist_ok=True)
                        relay.atomic_json(receipts / pending.name, {
                            "format": relay.RESULT_FORMAT, "request_id": pending.stem,
                            "finished_at": time.time(), "outcome": result,
                            "relay_identity": request["relay_identity"], "target_home_key": request["target_home_key"],
                            **(receipt_fields or {}),
                        })
                    return
            except Exception as error:
                errors.append(error)

        worker = threading.Thread(target=work, daemon=True)
        worker.start()
        return finish

    def test_off_and_stale_wait_without_request_or_process(self):
        for state, loaded in (("off", "notLoaded"), ("stale", "unknown")):
            with self.subTest(state=state):
                if state == "stale":
                    old = time.time() - relay.STALE_AFTER - 1
                    self.beat(started=old - 1, last_beat=old)
                checks = self.backend.check_interface()
                self.assertIs(checks["available"], False)
                self.assertEqual(checks["reason"], "relay_" + state)
                self.assertFalse(self.backend.engine_checks()["ok"])
                self.assertIsNone(self.backend.app_identity())
                self.assertEqual(self.backend.loaded(CONV_GEMINI, None), loaded)
                with self.assertRaisesRegex(AdapterError, "^relay_" + state + "$"):
                    self.backend._compatible()
                with patch.object(relay, "request_send") as send:
                    self.assertEqual(self.backend.send(CONV_GEMINI, PROMPT)["outcome"], "not_started")
                send.assert_not_called()
        self.spawn.assert_not_called()
        self.assertFalse((self.root / "requests").exists())

    def test_identity_uses_pid_and_start_not_the_latest_beat(self):
        identity = self.beat()
        self.assertTrue(self.backend.engine_checks()["ok"])
        self.assertEqual(self.backend.app_identity(), identity)
        self.beat(started=identity[1])
        self.assertEqual(self.backend.app_identity(), identity)
        self.assertEqual(self.backend.loaded(CONV_GEMINI, identity), "loaded")
        self.backend._compatible()
        for field in ("pid", "started_at"):
            with self.subTest(field=field):
                if field == "pid":
                    self.beat(pid=os.getpid() + 1, started=identity[1])
                else:
                    self.beat(started=identity[1] - 1)
                self.assertEqual(self.backend.loaded(CONV_GEMINI, identity), "unknown")
                with patch.object(relay, "request_send") as send:
                    self.assertEqual(self.backend.send(CONV_GEMINI, PROMPT, app_identity=identity)["outcome"],
                                     "not_started")
                send.assert_not_called()

    def test_running_unknown_and_unreadable_states_never_drop_a_request(self):
        identity = self.beat()
        with patch.object(relay, "request_send") as send:
            for status, idle in (("RUNNING", 1), ("IDLE", 1), ("OTHER", 0), (None, 0)):
                with self.subTest(status=status, not_fully_idle=idle):
                    self.status(status, idle)
                    self.assertEqual(self.backend.loaded(CONV_GEMINI, identity), "unknown")
                    self.assertEqual(self.backend.send(CONV_GEMINI, PROMPT)["outcome"], "not_started")
            paths.summaries_db(self.desktop.home).write_bytes(b"unreadable")
            self.assertEqual(self.backend.loaded(CONV_GEMINI, identity), "unknown")
            self.assertEqual(self.backend.send(CONV_GEMINI, PROMPT)["outcome"], "not_started")
        send.assert_not_called()

    def test_the_write_ahead_log_neither_hides_a_running_turn_nor_holds_an_idle_conversation(self):
        # Antigravity keeps committed rows in the log from the start of any turn until about 30 s after the last one
        # (live check of 0.1.0, 2026-12-18): what counts is this conversation's newest row, not an empty log.
        identity = self.beat()
        summaries = paths.summaries_db(self.desktop.home)
        with closing(sqlite3.connect(summaries)) as db:
            db.execute("PRAGMA journal_mode=WAL")
            for status, loaded in (("RUNNING", "unknown"), ("IDLE", "loaded"), ("RUNNING", "unknown")):
                with self.subTest(status=status):
                    db.execute("UPDATE conversation_summaries SET status = ?", (status,))
                    db.commit()
                    self.assertGreater(summaries.with_name(summaries.name + "-wal").stat().st_size, 0)
                    self.assertEqual(self.backend.loaded(CONV_GEMINI, identity), loaded)
                    # What the app has not committed is not true yet, and the app is never held up by the look.
                    db.execute("UPDATE conversation_summaries SET status = 'CASCADE_RUN_STATUS_BUSY'")
                    self.assertEqual(self.backend.loaded(CONV_GEMINI, identity), loaded)
                    db.rollback()

    def test_missing_exact_id_and_marker_are_refused(self):
        self.beat()
        with patch.object(relay, "request_send") as send:
            for thread, text in (("not-a-uuid", PROMPT), ("00000000-0000-4000-8000-000000000000", PROMPT),
                                 (CONV_GEMINI, "ordinary text"), (CONV_GEMINI, MARKER.replace("f]", "ff]"))):
                with self.subTest(thread=thread, text=text):
                    self.assertEqual(self.backend.send(thread, text)["outcome"], "not_started")
        send.assert_not_called()

    def test_consent_and_readiness_are_checked_at_publication(self):
        identity = self.beat()

        @contextmanager
        def running():
            self.status("RUNNING", 1)
            yield True

        for guard in (nullcontext(False), running()):
            response = self.backend.send(CONV_GEMINI, PROMPT, launch_guard=guard, app_identity=identity)
            self.assertEqual(response, {"outcome": "not_started", "error_code": "queue_consent_refused"})
            self.assertEqual(list((self.root / "requests").glob("*.json")), [])

    def test_publication_releases_consent_before_waiting_for_a_receipt(self):
        self.beat()
        released = threading.Event()

        @contextmanager
        def guard():
            yield True
            released.set()

        finish = self.answer("sent", after_claim=lambda: self.assertTrue(released.wait(2)))
        try:
            with patch.object(relay, "MAX_REQUEST_AGE", 3), patch.object(relay, "SEND_TIMEOUT", 0):
                self.assertEqual(self.backend.send(CONV_GEMINI, PROMPT, launch_guard=guard()), {"outcome": "accepted"})
        finally:
            finish()

    def test_every_outcome_and_exact_payload(self):
        self.beat()
        cases = {"sent": "accepted", "withdrawn": "not_started", "expired": "not_started",
                 "refused:launch": "not_started", "timeout": "unknown", "unanswered": "unknown",
                 "failed:7": "unknown", "failed:-1": "unknown"}
        before = {p: p.read_bytes() for p in self.desktop.home.rglob("*") if p.is_file()}
        for outcome, expected in cases.items():
            with self.subTest(outcome=outcome):
                self.beat()
                if outcome == "withdrawn":
                    # No relay takes the file before the client's bounded wait.
                    with patch.object(relay, "MAX_REQUEST_AGE", 0), patch.object(relay, "SEND_TIMEOUT", 0):
                        response = self.backend.send(CONV_GEMINI, PROMPT)
                else:
                    finish = self.answer(outcome)
                    try:
                        if outcome == "unanswered":
                            with patch.object(relay, "MAX_REQUEST_AGE", 1), patch.object(relay, "SEND_TIMEOUT", 0):
                                response = self.backend.send(CONV_GEMINI, PROMPT)
                        else:
                            with patch.object(relay, "request_send", wraps=relay.request_send) as request:
                                response = self.backend.send(CONV_GEMINI, PROMPT)
                            request.assert_called_once()
                            self.assertEqual(request.call_args.kwargs["timeout"],
                                             relay.MAX_REQUEST_AGE + relay.SEND_TIMEOUT)
                        self.assertEqual(self.requests[-1]["conversation_id"], CONV_GEMINI)
                        self.assertEqual(self.requests[-1]["text"], PROMPT)
                        self.assertNotIn("model", self.requests[-1])
                    finally:
                        finish()
                self.assertEqual(response["outcome"], expected)
                self.assertNotIn("queue_id", response)
        self.assertEqual(len(self.requests), len(cases) - 1)
        self.assertEqual({p: p.read_bytes() for p in self.desktop.home.rglob("*") if p.is_file()}, before)
        self.spawn.assert_not_called()

    def test_a_relay_restart_or_running_turn_before_claim_refuses_to_launch(self):
        self.beat()
        for change in (lambda: self.beat(started=time.time() - 2), lambda: self.status("RUNNING", 1)):
            finish = self.answer("sent", before_claim=change)
            try:
                self.assertEqual(self.backend.send(CONV_GEMINI, PROMPT)["outcome"], "not_started")
            finally:
                finish()
        self.assertEqual(len(self.requests), 2)

    def test_durable_claim_precedes_consent_publish_and_the_relay_claim(self):
        engine, store, _ = self.engine_ready_to_send()
        events = []
        guard = store.submission_guard
        write = relay.atomic_json

        @contextmanager
        def consent(key):
            row = store.get(key)
            self.assertEqual(row["state"], "submitting")
            self.assertIsNotNone(row["submitted_at"])
            events.append("reserved")
            with guard(key) as permitted:
                self.assertIs(permitted, True)
                events.append("consent")
                yield permitted

        def publish(path, record):
            if path.parent.name == "requests":
                events.append("published")
            return write(path, record)

        finish = self.answer("sent", after_claim=lambda: events.append("claimed"))
        try:
            with patch.object(store, "submission_guard", consent), patch.object(relay, "atomic_json", publish):
                engine.tick()
        finally:
            finish()
        self.assertEqual(events, ["reserved", "consent", "published", "claimed"])
        row, = store.all_records()
        self.assertEqual(row["state"], "queued")
        self.assertIn(row["marker"], self.requests[0]["text"])

    def test_engine_never_resends_uncertain_delivery_and_follows_the_marker(self):
        engine, store, now = self.engine_ready_to_send()
        finish = self.answer("timeout")
        try:
            engine.tick()
        finally:
            finish()
        row, = store.all_records()
        self.assertEqual(row["state"], "submission_unknown")
        self.assertEqual(len(self.requests), 1)
        self.assertIn(row["marker"], self.requests[0]["text"])
        resend_at = now[0] + engine.resend_window()[0]
        self.assertTrue(machine.resend_candidate(row, resend_at, engine.resend_window()))
        self.assertFalse(engine._resendable(row, resend_at))
        for delay in (2, 900, 900):
            now[0] += delay
            engine.tick()
            self.assertEqual(store.get(row["interruption_id"])["state"], "submission_unknown")
        self.assertEqual(list((self.root / "requests").glob("*.json")), [])
        self.desktop.append_step(CONV_GEMINI, {
            "type": "USER_INPUT", "created_at": _iso(now[0]), "source": "USER_EXPLICIT", "status": "DONE",
            "content": self.requests[0]["text"],
        })
        now[0] += 901
        engine.tick()
        self.assertEqual(store.get(row["interruption_id"])["state"], "turn_started")

    def test_a_marker_waits_for_an_earlier_user_row_and_never_claims_the_latest_turn(self):
        engine, store, now = self.engine_ready_to_send()
        finish = self.answer("timeout")
        try:
            engine.tick()
        finally:
            finish()
        row, = store.all_records()
        user = {"type": "USER_INPUT", "source": "USER_EXPLICIT", "status": "DONE", "content": "user's work"}
        self.desktop.append_step(CONV_GEMINI, user)
        ours = self.desktop.append_step(CONV_GEMINI, dict(user, content=self.requests[0]["text"]))
        self.desktop.append_step(CONV_GEMINI, user)
        path = paths.transcript_full_path(self.desktop.home, CONV_GEMINI)
        complete = path.read_bytes()
        lines = complete.splitlines(keepends=True)
        path.write_bytes(b"".join(lines[:2] + lines[3:]))  # The earlier user row has not been projected yet.
        now[0] += 901
        engine.tick()
        self.assertEqual(store.get(row["interruption_id"])["state"], "submission_unknown")
        path.write_bytes(complete)
        now[0] += 901
        engine.tick()
        from antigravity_auto_resume.antigravity.source import step_turn_id
        settled = store.get(row["interruption_id"])
        self.assertEqual(settled["recovery_turn_id"], step_turn_id(CONV_GEMINI, ours))
        self.assertTrue(settled["after_user_work"])
        self.assertEqual(len(self.requests), 1)

    def test_a_claimed_request_cannot_be_withdrawn_by_a_receipt_or_released_by_another_generation(self):
        self.beat()
        for outcome, fields in (("withdrawn", {}), ("refused:unknown_kind", {}),
                                ("refused:launch", {"relay_identity": [os.getpid(), 1]}),
                                ("refused:launch", {"target_home_key": "0" * 64})):
            with self.subTest(outcome=outcome, fields=fields):
                finish = self.answer(outcome, receipt_fields=fields)
                try:
                    with patch.object(relay, "MAX_REQUEST_AGE", 1.5), patch.object(relay, "SEND_TIMEOUT", 0):
                        result = self.backend.send(CONV_GEMINI, PROMPT)
                finally:
                    finish()
                self.assertEqual(result["outcome"], "unknown")
        self.assertEqual(len(self.requests), 4)

    def test_a_failed_child_or_missing_receipt_never_rearms_on_restart(self):
        for outcome in ("failed:7", "unanswered"):
            with self.subTest(outcome=outcome), tempfile.TemporaryDirectory() as temporary:
                # Use a separate store for each failed submission and a fresh watcher after the result.
                root = Path(temporary)
                source = self.measured_failure()
                clock = [BASE_TIME + 10]
                home_key = paths.record_home_key(source.home)
                options = {"conservative_poll_seconds": 5}
                with Store(root) as store:
                    store.set_enabled(True, clock[0])
                    engine = Engine(store, source, self.backend, home_key=home_key, options=options,
                                    clock=lambda: clock[0])
                    engine.tick()
                    clock[0] = BASE_TIME + 400
                    finish = self.answer(outcome)
                    try:
                        with patch.object(relay, "MAX_REQUEST_AGE", 1), patch.object(relay, "SEND_TIMEOUT", 0):
                            engine.tick()
                    finally:
                        finish()
                    row, = store.all_records()
                    self.assertEqual(row["state"], "submission_unknown")
                clock[0] += 900
                with Store(root) as store:
                    restarted = Engine(store, source, self.backend, home_key=home_key, options=options,
                                       clock=lambda: clock[0])
                    with patch.object(relay, "request_send", side_effect=AssertionError) as resend:
                        restarted.tick()
                        self.assertEqual(store.get(row["interruption_id"])["state"], "submission_unknown")
                    resend.assert_not_called()
        self.assertEqual(len(self.requests), 2)

    def test_legacy_submitting_queued_and_unknown_records_are_outside_the_desktop_home(self):
        with Store(self.product / "state") as store:
            source = self.measured_failure()
            now = BASE_TIME + 400
            store.set_enabled(True, now)
            from antigravity_auto_resume.domain import ids
            for ordinal, state in enumerate(("submitting", "queued", "submission_unknown"), start=10):
                thread = str(uuid4())
                turn = str(uuid4())
                key = ids.interruption_id(thread, turn, now, ordinal)
                row = {"interruption_id": key, "thread_id": thread, "turn_id": turn, "ordinal": ordinal,
                       "category": "usage_limit", "limit_type": "weekly", "started_at": now,
                       "completed_at": now, "reset_at": now, "uncertain": False}
                self.assertTrue(store.register(row, now, next_retry_at=now))
                self.assertTrue(store.reserve(key, now))
                if state != "submitting":
                    store.update(key, state=state, at=now,
                                 **({"queue_id": str(uuid4())} if state == "queued" else {}))
            before = store.all_records()
            engine = Engine(store, source, self.backend, home_key=paths.record_home_key(source.home),
                            clock=lambda: now + 300)
            with (patch.object(source, "latest_failures", return_value=[]),
                  patch.object(source, "marker_rows", side_effect=AssertionError) as reconcile,
                  patch.object(relay, "request_send", side_effect=AssertionError) as send):
                engine.tick()
                reconcile.assert_not_called()
                send.assert_not_called()
            self.assertEqual(store.all_records(), before)

    def test_a_due_recovery_goes_on_while_another_conversation_writes(self):
        engine, store, _ = self.engine_ready_to_send()
        db_path = paths.summaries_db(self.desktop.home)
        journal = db_path.with_name(db_path.name + "-wal")
        with closing(sqlite3.connect(db_path)) as db:
            db.execute("PRAGMA journal_mode=WAL")
            db.execute("UPDATE conversation_summaries SET title = 'Changed title'")
            db.commit()
            before = journal.read_bytes()
            self.assertTrue(before)
            with patch.object(relay, "request_send", return_value="sent") as send:
                engine.tick()
            send.assert_called_once()
            self.assertEqual(send.call_args.args[0], CONV_GEMINI)
            self.assertEqual(journal.read_bytes(), before)

    def test_engine_carries_the_rechecked_identity_through_the_claim(self):
        engine, store, _ = self.engine_ready_to_send()
        real_presend = engine.presend_problem

        def restart_after_recheck(claim):
            problem = real_presend(claim)
            self.beat(started=time.time() - 2)
            return problem

        with (patch.object(engine, "presend_problem", side_effect=restart_after_recheck) as preflight,
              patch.object(relay, "request_send") as send):
            engine.tick()
        preflight.assert_called_once()
        send.assert_not_called()
        row, = store.all_records()
        self.assertIsNone(row["submitted_at"])

    def measured_failure(self):
        self.beat()
        self.desktop.add_conversation(CONV_GEMINI, steps=[
            {"type": "USER_INPUT", "step_index": 1, "created_at": _iso(BASE_TIME - 5),
             "status": "DONE", "model": "gemini-2.5-pro", "content": "work"},
            {"type": "ERROR_MESSAGE", "step_index": 2, "created_at": _iso(BASE_TIME),
             "status": "ERROR", "error": "quota"},
        ])
        usage = {"ai_credits_safe": True, "pools": {"gemini": {"available": True, "reset_at": None}}}
        self.enterContext(patch.object(self.backend, "usage", return_value=usage))
        return AntigravitySource(self.desktop.home, classifier=_sim_classifier)

    def engine_ready_to_send(self):
        source = self.measured_failure()
        store = Store(self.product / "state", migrate=False)
        self.addCleanup(store.close)
        now = [BASE_TIME + 10]
        store.set_enabled(True, now[0])
        engine = Engine(store, source, self.backend, clock=lambda: now[0])
        engine.tick()
        self.assertEqual(self.requests, [])
        self.assertEqual(len(store.all_records()), 1)
        now[0] = BASE_TIME + 400
        # The relay beats every two seconds: on a slow machine the one beat of the set-up is stale by now, and the
        # engine rightly sends nothing.
        beat = json.loads((self.root / "heartbeat.json").read_bytes())
        self.beat(pid=beat["pid"], started=beat["started_at"])
        return engine, store, now
