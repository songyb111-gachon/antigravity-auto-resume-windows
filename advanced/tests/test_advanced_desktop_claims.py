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
from antigravity_auto_resume.antigravity import AntigravitySource, paths, relay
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
        prompt = self.state.add_prompt(CONVERSATION, self.words, "after_turn", now=self.now)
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

    def test_pause_after_publication_refuses(self):
        self.claim()
        self.store.set_enabled(False, self.now + 1)
        self.assertEqual(self.send(), "refused:consent")
        self.assertEqual(self.fixture.calls(), [])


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
