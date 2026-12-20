"""The desktop's ordinary messages must carry a paid, exact, once-only relay claim."""
from __future__ import annotations

from contextlib import closing
import json
import sqlite3
import time
import unittest
from types import SimpleNamespace
from unittest.mock import patch

from antigravity_auto_resume import config, edition
from antigravity_auto_resume.antigravity import AntigravitySource, paths, relay, transport
from antigravity_auto_resume.domain import ids
from antigravity_auto_resume.domain.plug import Point, guard
from antigravity_auto_resume.store import Store
from antigravity_auto_resume_advanced import runtime
from antigravity_auto_resume_advanced.plug import AdvancedPlug
from antigravity_auto_resume_advanced.registry import CapabilityDef, Ceilings, Registry
import test_antigravity_quota as quota_tests
import test_antigravity_relay as relay_tests
from test_antigravity_relay import CONVERSATION
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.domain.plug import NULL
import test_antigravity_engine as engine_tests


class DesktopClaimTests(unittest.TestCase):
    def setUp(self):
        fixture = relay_tests.RelayTests()
        fixture.setUp()
        self.addCleanup(fixture.doCleanups)
        self.fixture = fixture
        self.now = time.time()
        fake = SimpleNamespace(home=fixture.desktop, summaries=[])
        self.db = quota_tests.QuotaHistoryTests._seed(fake, CONVERSATION, extra_transcript=[
            {"type": "PLANNER_RESPONSE", "step_index": 35, "status": "DONE", "created_at": quota_tests.USER_TIME,
             "model": "gemini-example"}])
        self.paths = config.Paths(fixture.home)
        self.paths.ensure()
        self.store = Store(self.paths.state_dir)
        self.addCleanup(self.store.close)
        self.store.set_enabled(True, self.now)
        definition = CapabilityDef("prompt_queue", frozenset({Point.RECORDS}), 1, ("A26",), None,
                                   Ceilings(60, 5), "queue", lambda _paths: None, target_bound=False)
        self.enterContext(patch.object(runtime, "REGISTRY", Registry((definition,))))
        plug = AdvancedPlug(self.paths, desktop=True, clock=lambda: self.now)
        self.plug = guard(plug)
        self.state = plug.runtime.state
        self.addCleanup(self.state.close)
        self.state.move("prompt_queue", "armed", actor="dashboard", revision=1, at=self.now - 1)
        self.key = "3" * 64
        self.marker = ids.short_marker(self.key)
        self.words = "Please review the sample."
        self.text = self.words + "\n\n" + self.marker
        self.prompt = prompt = self.state.add_prompt(CONVERSATION, self.words, "after_turn", now=self.now)
        self.state.add_record(self.key, "prompt_queue", CONVERSATION, at=self.now)
        self.state.change_prompt(prompt, state="ready", record_id=self.key)
        self.source = AntigravitySource(fixture.desktop)
        self.home_key = paths.record_home_key(fixture.desktop)
        self.record = {"record_id": self.key, "thread_id": CONVERSATION, "marker": self.marker,
                       "claim_at": self.now, "words": self.words}
        binding = self.source.message_claim_binding(CONVERSATION, self.marker, self.text, self.home_key, self.now)
        self.assertIsNotNone(binding)
        self.record.update(binding)
        self.sidecar = fixture.make_worker(use_store=True)
        settings = paths.plugins_root().parent / "config.json"
        settings.parent.mkdir(parents=True, exist_ok=True)
        relay.atomic_json(settings, {"plugins": {}})
        self.enterContext(patch.object(edition, "load", return_value=plug))

    def claim(self, *, launch=True):
        self.assertEqual(self.store.reserve_record(self.record, self.now, ledger=self.plug), (True, None, None))
        if launch:
            with self.store.record_guard(self.record, self.plug, self.now) as permitted:
                self.assertTrue(permitted)

    def send(self, text=None):
        self.sidecar.beat(config.version())
        pending, _ = self.fixture.request(text=self.text if text is None else text,
                                          record_claim={"record_id": self.key, "claimed_at": self.now})
        self.sidecar.handle(pending)
        return self.fixture.result(pending)["outcome"]

    def test_one_paid_claim_authorizes_only_one_relay_child(self):
        self.claim()
        self.assertEqual(self.send(), "sent")
        self.assertEqual(self.send(), "unanswered")
        self.assertEqual(self.fixture.calls(), [["send-message", "--as-user", CONVERSATION, self.text]])

    def core_row(self):
        turn = self.source.latest(CONVERSATION)["turn_id"]
        key = ids.interruption_id(CONVERSATION, turn, self.now - 10, 35, home_key=self.home_key)
        self.assertTrue(self.store.register({"interruption_id": key, "thread_id": CONVERSATION,
                                             "turn_id": turn, "started_at": self.now - 20,
                                             "completed_at": self.now - 10, "ordinal": 35,
                                             "category": "server_5xx", "limit_type": "server_5xx",
                                             "uncertain": False, "reset_at": None}, self.now, state="waiting_backoff",
                                            next_retry_at=self.now,
                                            home_key=self.home_key))
        return key

    def test_the_core_reservation_excludes_the_own_record(self):
        key = self.core_row()
        self.assertTrue(self.store.reserve(key, self.now, ledger=self.plug))
        self.assertFalse(self.store.reserve_record(self.record, self.now, ledger=self.plug)[0])

    def test_the_own_reservation_excludes_the_core_record(self):
        key = self.core_row()
        self.claim()
        self.assertFalse(self.store.reserve(key, self.now, ledger=self.plug))

    def test_disarming_after_publication_refuses(self):
        self.claim()
        self.state.move("prompt_queue", "off", actor="dashboard", at=self.now + 1)
        self.assertEqual(self.send(), "refused:consent")
        self.assertEqual(self.fixture.calls(), [])

    def test_unlaunched_claim_cannot_authorize_the_relay(self):
        self.claim(launch=False)
        self.assertEqual(self.send(), "refused:consent")
        self.assertEqual(self.fixture.calls(), [])

    def test_claim_binds_the_message(self):
        self.claim()
        self.assertEqual(self.send("Changed words\n\n" + self.marker), "refused:consent")
        self.assertEqual(self.send(), "sent")
        self.assertEqual(len(self.fixture.calls()), 1)

    def test_new_database_user_step_refuses_even_if_summary_and_transcript_are_behind(self):
        self.claim()
        with closing(sqlite3.connect(self.db)) as connection, connection:
            connection.execute("INSERT INTO steps (idx,step_type,status) VALUES (36,101,3)")
            connection.execute("INSERT INTO steps (idx,step_type,status) VALUES (37,14,3)")
        self.assertEqual(self.send(), "refused:conversation_unavailable")
        self.assertEqual(self.fixture.calls(), [])

    def test_only_the_conversations_live_pool_opens_the_usage_gate(self):
        backend = SimpleNamespace(app_identity=lambda: "app", loaded=lambda *_: "loaded", usage=lambda: snapshot)
        engine = Engine(self.store, self.source, backend, clock=lambda: self.now, home_key=self.home_key)
        record = dict(self.record, purpose="message", ordinal=None, state="waiting", sent_at=None)
        snapshot = {"available": True, "ai_credits_safe": True,
                    "pools": {"gemini": {"available": False}, "claude_gpt": {"available": True}}}
        with patch.object(engine, "dispatch") as dispatch:
            engine._try_record(record)
            dispatch.assert_not_called()
            snapshot["pools"]["gemini"] = {"available": True, "reason": "quota_stop_reset"}
            engine._try_record(record)
            dispatch.assert_not_called()
            snapshot["pools"]["gemini"] = {"available": True, "reason": "live_reading"}
            engine._try_record(record)
            dispatch.assert_called_once()

    def test_delivery_needs_one_marker_and_the_database_user_step(self):
        from antigravity_auto_resume.domain.plug import RecordMove
        self.claim()
        self.assertEqual(self.send(), "sent")
        log = paths.transcript_full_path(self.fixture.desktop, CONVERSATION)
        record = dict(self.record, purpose="message", state="in_flight", words=None, sent_at=self.now,
                      queue_id=None, withdraw=False)
        engine = Engine(self.store, self.source, SimpleNamespace(), clock=lambda: self.now, home_key=self.home_key)
        with log.open("a", encoding="utf-8") as stream:
            stream.write(json.dumps({"type": "SYSTEM_MESSAGE", "step_index": 36, "status": "DONE"}) + "\n")
            stream.write(json.dumps({"type": "USER_INPUT", "step_index": 37, "status": "DONE",
                                     "source": "USER_EXPLICIT", "content": self.text}) + "\n")
        with patch.object(engine, "_record_told") as told:
            engine._watch_record(record)
            told.assert_not_called()
            with closing(sqlite3.connect(self.db)) as connection, connection:
                connection.execute("INSERT INTO steps (idx,step_type,status) VALUES (36,101,3)")
                connection.execute("INSERT INTO steps (idx,step_type,status) VALUES (37,14,3)")
            engine._watch_record(record)
            told.assert_called_once_with(record, RecordMove.DELIVERED)
            told.reset_mock()
            with log.open("a", encoding="utf-8") as stream:
                stream.write(json.dumps({"type": "USER_INPUT", "step_index": 38, "status": "DONE",
                                         "source": "USER_EXPLICIT", "content": self.text}) + "\n")
            with closing(sqlite3.connect(self.db)) as connection, connection:
                connection.execute("INSERT INTO steps (idx,step_type,status) VALUES (38,14,3)")
            engine._watch_record(record)
            told.assert_not_called()

    def test_a_message_cancelled_after_publication_never_goes(self):
        self.claim()
        self.state.change_prompt(self.prompt, sent_at=self.now)
        self.assertEqual(self.state.cancel_prompt(self.prompt, at=self.now), "withdrawing")
        self.assertEqual(self.send(), "refused:consent")
        self.assertEqual(self.fixture.calls(), [])

    def test_a_damaged_file_of_the_edition_never_holds_a_standard_recovery(self):
        key = self.core_row()
        self.state.close()
        path = self.state.path
        for beside in path.parent.glob(path.name + "-*"):
            beside.unlink()
        path.write_bytes(b"not a database" * 100)
        self.assertTrue(self.store.reserve(key, self.now, ledger=self.plug))

    def test_a_locked_file_of_the_edition_never_keeps_the_store_from_being_written(self):
        self.claim()                                         # the claim attached the edition's file, and it stays
        store = self.store._connection
        store.execute("PRAGMA busy_timeout=20")
        self.assertIn("advanced", [row[1] for row in store.execute("PRAGMA database_list")])
        with closing(sqlite3.connect(self.state.path, isolation_level=None)) as other:
            other.execute("BEGIN IMMEDIATE")
            self.store.set_enabled(False, self.now + 1)
            self.store.set_enabled(True, self.now + 2)
            other.execute("ROLLBACK")
        self.assertTrue(self.store.settings()["enabled"])

    def try_record(self):
        """The engine's look at the waiting record with the real relay protocol, its one dispatch watched."""
        backend = transport.AntigravityBackend(self.fixture.desktop, product_home=self.paths.home)
        engine = Engine(self.store, self.source, backend, clock=lambda: self.now, home_key=self.home_key)
        snapshot = {"available": True, "ai_credits_safe": True,
                    "pools": {"gemini": {"available": True, "reason": "live_reading"}}}
        record = dict(self.record, purpose="message", ordinal=None, state="waiting", sent_at=None)
        with (patch.object(backend, "app_identity", return_value="app"),
              patch.object(backend, "loaded", return_value="loaded"),
              patch.object(backend, "usage", return_value=snapshot),
              patch.object(engine, "dispatch") as dispatch, patch.object(engine, "_record_waits") as waits):
            engine._try_record(record)
        return dispatch.call_count, [call.args[1:] for call in waits.call_args_list]

    def test_a_relay_from_before_an_update_is_never_asked_to_send_an_own_message(self):
        beat = relay.relay_directory(relay.relay_root(self.paths.home)) / "heartbeat.json"
        self.sidecar.beat(config.version())
        self.assertEqual(self.try_record(), (1, []))
        old = relay.read_json(beat)
        old.pop("takes")
        relay.atomic_json(beat, old)                         # what 0.1.0 and 0.1.1 write, and go on writing
        self.assertEqual(relay.relay_state(home=self.paths.home), "on")
        self.assertEqual(self.try_record(), (0, [("thread_available", "app_server_unmatched")]))
        self.assertEqual(self.state.records_on(CONVERSATION)[0]["state"], "waiting")

    def test_pause_after_publication_refuses(self):
        self.claim()
        self.store.set_enabled(False, self.now + 1)
        self.assertEqual(self.send(), "refused:consent")
        self.assertEqual(self.fixture.calls(), [])


class LastErrorTests(unittest.TestCase):
    """What an idle conversation stopped at decides whether a person's message may go there."""

    def binding(self, stop, now=None, **more):
        fixture = relay_tests.RelayTests()
        fixture.setUp()
        self.addCleanup(fixture.doCleanups)
        fake = SimpleNamespace(home=fixture.desktop, summaries=[])
        quota_tests.QuotaHistoryTests._seed(fake, CONVERSATION, stop=stop)
        log = paths.transcript_full_path(fixture.desktop, CONVERSATION)
        earlier = {"type": "PLANNER_RESPONSE", "step_index": 33, "status": "DONE", "created_at": quota_tests.USER_TIME,
                   "model": "gemini-example"}
        log.write_text(json.dumps(earlier) + "\n" + log.read_text(encoding="utf-8"), encoding="utf-8")
        return AntigravitySource(fixture.desktop).message_claim_binding(
            CONVERSATION, "marker", "words", paths.record_home_key(fixture.desktop),
            quota_tests.RESET_EPOCH - 60 if now is None else now, **more)

    def test_no_message_passes_an_error_that_cannot_be_told(self):
        told = {"read as no error": None, "at capacity": engine_tests._step(reason="MODEL_CAPACITY_EXHAUSTED"),
                "a model that is not there": engine_tests._step(reason="MODEL_NOT_FOUND", code=404)}
        for name, stop in told.items():
            with self.subTest(name):
                self.assertIsNotNone(self.binding(stop))
        for name, stop in {"unreadable": b"\xff\xff\xff", "empty": b"",
                           "a reason nobody has seen": engine_tests._step(reason="SOMETHING_NEW", code=418)}.items():
            with self.subTest(name):
                self.assertIsNone(self.binding(stop))

    def test_a_usage_limit_holds_until_its_reset(self):
        stop = engine_tests._stop()
        self.assertIsNone(self.binding(stop))
        self.assertIsNotNone(self.binding(stop, now=quota_tests.RESET_EPOCH + 1))

    def test_a_usage_limit_seen_to_lift_since_the_stop_holds_no_longer(self):
        stop = engine_tests._stop()
        self.assertIsNotNone(self.binding(stop, lifted=quota_tests.RESET_EPOCH - 61))
        self.assertIsNone(self.binding(stop, lifted=1), "what lifted before this stop says nothing of it")


class NoOwnRecordsTests(unittest.TestCase):
    def test_scripted_hour_with_no_offered_record_capability_is_the_standard_hour(self):
        from antigravity_auto_resume_advanced.registry import offered_registry
        outcomes = []
        for advanced in (False, True):
            with self.subTest(advanced=advanced):
                fixture = engine_tests.AntigravityEngineIntegrationTests()
                self.addCleanup(fixture.doCleanups)
                sim, store, source, backend, engine, now, logs = fixture._make_harness(
                    classifier=engine_tests._server_classifier, sim_backend=True)
                if advanced:
                    root = sim.home.parent / "product"
                    with patch.object(runtime, "REGISTRY", offered_registry(root)):
                        plug = AdvancedPlug(config.Paths(root), desktop=True, clock=lambda: now[0])
                        engine.plug = guard(plug)
                        self.addCleanup(plug.runtime.state.close)
                else:
                    engine.plug = guard(NULL)
                sim.add_conversation(engine_tests.CONV_GEMINI, steps=[
                    {"type": "USER_INPUT", "step_index": 1, "created_at": engine_tests._iso(now[0] - 30),
                     "model": "gemini-example", "status": "DONE"},
                    {"type": "ERROR_MESSAGE", "step_index": 2, "created_at": engine_tests._iso(now[0] - 1),
                     "error": "example", "status": "ERROR"},
                ])
                for minute in range(60):
                    now[0] += 60
                    if minute == 20:
                        backend.usage_snapshot = {"ai_credits_safe": True,
                                                  "pools": {"gemini": {"available": True}}}
                    engine.tick()
                outcomes.append((backend.sent, store.all_records(), logs))
        self.assertTrue(outcomes[0][0])
        self.assertEqual(outcomes[0], outcomes[1])
