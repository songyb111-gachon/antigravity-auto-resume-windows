# ADVANCED-EDITION-CODE: in the advanced edition's tree, never the standard one's.
"""early_reset in the offered desktop runtime (v0.1.2), alone and with the capabilities it shares a moment with.

Held against the real engine, store, usage projection and quota reader, with a fake `agy usage --json`: off, nothing is
read while a stop's reset is ahead; on, a conversation goes before its reset only after two readings of its own, at
least five minutes apart, of its own pool and with both windows read; a reading taken in the background is waited for;
and what a limit's early end opened stays open for the other recoveries of that pool."""
from __future__ import annotations

import json
import sqlite3
from contextlib import closing
from unittest import TestCase
from unittest.mock import patch

from antigravity_auto_resume import config
from antigravity_auto_resume.antigravity import paths, quota, usage
from antigravity_auto_resume.domain.plug import Surface, guard
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.store import Store
from antigravity_auto_resume_advanced import runtime
from antigravity_auto_resume_advanced.control import sendnow
from antigravity_auto_resume_advanced.engine.earlyreset import SPACING
from antigravity_auto_resume_advanced.plug import AdvancedPlug
from antigravity_auto_resume_advanced.registry import offered_registry
from tests import test_antigravity_engine as sim

WEEK = 7 * 86400
CAP = "early_reset"
CLAUDE = "22222222-2222-4222-8222-222222222222"


class ClockedBackend(sim.LiveUsageBackend):
    """Its usage reading told by the simulated clock: the stops here are days before or after the real date."""

    def usage(self):
        return usage.probe_usage(self.home, now=self.clock(), live=self.quota.read, age=self.quota.age)


class EarlyCase(TestCase):
    def setUp(self):
        self.build()

    def build(self, *on, **left):
        """A Gemini conversation stopped at its limit just now, its reset a week away, `on` turned on, and `left` of
        each pool by what `agy` says from then on."""
        fixture = sim.AntigravityEngineIntegrationTests()
        self.addCleanup(fixture.doCleanups)
        self.sim, _, source, self.backend, engine, self.now, _ = fixture._make_harness(
            sim_backend=ClockedBackend)
        self.errors, self.summaries = {}, {}
        self.keep_errors()
        product = config.Paths(self.sim.home.parent / "product")
        product.ensure()
        self.store = Store(product.state_dir, migrate=False)
        self.addCleanup(self.store.close)
        self.store.set_enabled(True, self.now[0])
        self.engine = Engine(self.store, source, self.backend, clock=lambda: self.now[0], options=engine.options)
        with patch.object(runtime, "REGISTRY", offered_registry(product.home)):
            self.plug = AdvancedPlug(product, desktop=True, clock=lambda: self.now[0])
            self.rt = self.plug.runtime
        self.addCleanup(self.rt.state.close)
        self.engine.plug = guard(self.plug)
        for capability in on:
            self.arm(capability)
        self.now[0] += 2
        self.says(**left)
        self.stop(sim.CONV_GEMINI, "gemini-example")

    def arm(self, capability):
        definition = self.rt.registry.get(capability)
        result = self.rt.arming.arm(capability, state="armed", revision=definition.revision,
                                    generation=self.rt.state.meta()["generation"], acknowledged_version=None,
                                    actor="dashboard")
        self.assertTrue(result["done"], result)

    def stop(self, conversation, model, capacity=False):
        """`conversation` stops now: at its quota with a week to go, or where the model is at capacity."""
        at = self.now[0]
        self.errors[conversation] = (at, sim._step(step=2, reason="MODEL_CAPACITY_EXHAUSTED", retry=(30, 0))
                                     if capacity else sim._stop(step=2, model=model, reset=sim._iso(at + WEEK), delay=None))
        self.sim.add_conversation(conversation, steps=[
            {"type": "USER_INPUT", "step_index": 1, "created_at": sim._iso(at - 1), "model": model, "status": "DONE"},
            {"type": "ERROR_MESSAGE", "step_index": 2, "created_at": sim._iso(at), "error": "stopped", "status": "ERROR"}])
        self.engine.tick()
        return next((row for row in self.store.all_records() if row["thread_id"] == conversation), None)

    def keep_errors(self):
        """Keep each conversation's error step as Antigravity records it, whatever the simulated home writes after it."""
        flush, project = self.sim._flush_conversation, self.sim._project_steps

        def record():
            for conversation, (at, payload, *step) in self.errors.items():
                database = paths.conversation_db(self.sim.home, conversation)
                if not database.exists():
                    continue
                with closing(sqlite3.connect(database)) as conn:
                    held = {row[1] for row in conn.execute("PRAGMA table_info(steps)")}
                    for column in {"metadata", "step_payload"} - held:
                        conn.execute(f"ALTER TABLE steps ADD COLUMN {column} BLOB")
                    conn.execute("UPDATE steps SET metadata=?, step_payload=? WHERE idx=?",
                                 (sim._step_metadata(created=at), payload, step[0] if step else 2))
                    conn.commit()
            with closing(sqlite3.connect(paths.summaries_db(self.sim.home))) as conn:
                if "raw_summary" not in {row[1] for row in conn.execute("PRAGMA table_info(conversation_summaries)")}:
                    conn.execute("ALTER TABLE conversation_summaries ADD COLUMN raw_summary BLOB")
                for conversation, (at, *_) in self.errors.items():
                    says = self.summaries.get(conversation) or sim._raw_summary(modified=at, termination_reason=1)
                    conn.execute("UPDATE conversation_summaries SET raw_summary=? WHERE conversation_id=?",
                                 (says, conversation))
                conn.commit()
        self.sim._flush_conversation = lambda conversation: (flush(conversation), record())
        self.sim._project_steps = lambda conversation: (project(conversation), record())

    def says(self, gemini=0.0, claude=0.0, windows=("5h", "weekly")):
        """What `agy` says is left of each pool from now on."""
        buckets = [dict(id=prefix + "-" + window, window=window, remaining_fraction=left,
                        reset_time=sim._iso(self.now[0] + WEEK))
                   for prefix, left in (("gemini", gemini), ("3p", claude)) for window in windows]
        self.backend.answer = json.dumps({"command": {"data": {"groups": [{"buckets": buckets}]}}}).encode()

    def pass_time(self, seconds, every=30):
        """The watcher's looks over `seconds`, one every `every` seconds, as it runs."""
        until = self.now[0] + seconds
        while self.now[0] < until:
            self.now[0] = min(until, self.now[0] + every)
            self.engine.tick()

    def row(self, conversation=sim.CONV_GEMINI):
        return next(row for row in self.store.all_records() if row["thread_id"] == conversation)

    def threads(self):
        return [sent[0] for sent in self.backend.sent]


class EarlyAloneTests(EarlyCase):
    def test_off_nothing_is_read_and_it_waits_for_its_reset(self):
        self.build(gemini=1.0, claude=1.0)
        self.stop(CLAUDE, "claude-example")            # the other pool too: no recovery is due before a reset
        self.assertEqual({row["state"] for row in self.store.all_records()}, {"waiting_reset"})
        runs = len(self.backend.runs)
        self.pass_time(3600)
        self.assertEqual((len(self.backend.runs), self.backend.sent), (runs, []))

    def test_two_readings_of_its_own_five_minutes_apart_continue_it(self):
        self.build(CAP, gemini=1.0)
        self.pass_time(240)
        self.assertEqual(self.backend.sent, [], "one answer never sends")
        self.assertEqual(self.rt.state.samples(CAP), {"probed": 1})
        self.pass_time(240)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI])
        self.assertLess(self.now[0], self.row()["reset_at"])
        read = self.backend.runs
        self.assertGreaterEqual(read[-1] - read[0], SPACING)
        self.assertLessEqual(len(read), 3)
        self.assertEqual(self.rt.state.samples(CAP), {"probed": 1, "lifted": 1})
        shown = self.plug.surface(Surface.STATUS, {})["early_check"]
        self.assertTrue(shown["lifted"])
        self.assertEqual(shown["read"], "available")

    def test_a_reading_that_comes_later_is_waited_for(self):
        self.build(CAP, gemini=1.0)
        self.backend.quota._cached = None
        jobs = []
        self.backend.quota._spawn = jobs.append           # agy takes its time: the reading ends when the job is run
        self.pass_time(60)
        self.assertEqual(len(jobs), 1, "one question, and no other while it is out")
        self.assertEqual(self.rt.state.samples(CAP), {})
        self.assertEqual(self.row()["state"], "waiting_reset")
        jobs.pop()()
        self.pass_time(30)
        self.assertEqual(self.rt.state.samples(CAP), {"probed": 1})
        self.backend.quota._spawn = lambda job: job()
        self.pass_time(SPACING - 60)
        self.assertEqual(self.backend.sent, [])
        self.pass_time(120)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI])

    def test_an_answer_of_no_quota_starts_the_count_again(self):
        self.build(CAP, gemini=1.0)
        self.pass_time(120)
        self.says(gemini=0.0)
        self.pass_time(SPACING)
        self.says(gemini=1.0)
        self.pass_time(SPACING)
        self.assertEqual(self.backend.sent, [])
        self.assertEqual(self.rt.state.samples(CAP), {"probed": 2})
        self.pass_time(SPACING + 120)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI])

    def test_one_window_missing_or_no_agy_is_no_answer(self):
        for name in ("one window", "no agy", "credits only"):
            with self.subTest(name):
                self.build(CAP)
                if name == "one window":
                    self.says(gemini=1.0, windows=("weekly",))
                elif name == "no agy":
                    self.backend.answer = quota.QuotaUnavailable(quota.AGY_FAILED)
                else:
                    self.says(gemini=0.0)
                self.pass_time(4 * SPACING)
                self.assertEqual(self.backend.sent, [])
                self.assertEqual(self.row()["state"], "waiting_reset")
                self.assertEqual(self.rt.state.samples(CAP), {})

    def test_each_pool_counts_its_own_answers(self):
        self.build(CAP, gemini=1.0, claude=0.0)
        self.stop(CLAUDE, "claude-example")
        self.pass_time(120)                               # Gemini's first yes
        self.says(gemini=1.0, claude=1.0)
        self.pass_time(SPACING)                           # Gemini's second is Claude's first
        self.assertEqual(self.threads(), [sim.CONV_GEMINI])
        self.pass_time(SPACING + 60)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI, CLAUDE])

    def test_stopped_again_it_waits_for_two_new_answers(self):
        self.build(CAP, gemini=1.0)
        self.pass_time(480)
        self.assertEqual(len(self.backend.sent), 1)
        other = "33333333-3333-4333-8333-333333333333"
        self.pass_time(3600)
        self.stop(other, "gemini-example")
        self.pass_time(240)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI], "an answer from before the stop says nothing of it")
        self.pass_time(240)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI, other])

    def test_turned_off_the_standard_wait_is_back(self):
        self.build(CAP, gemini=1.0)
        self.pass_time(120)
        self.assertTrue(self.rt.arming.disarm(CAP, actor="dashboard")["done"])
        self.pass_time(4 * SPACING)
        self.assertEqual(self.backend.sent, [])
        self.assertNotIn("early_check", self.plug.surface(Surface.STATUS, {}))


class EarlyWithSendingTests(EarlyCase):
    """With the meter, Send now and the capacity retries on as well."""

    def test_the_meter_and_the_early_looks_read_once_for_both(self):
        self.build(CAP, "usage_meter", gemini=1.0, claude=0.1)
        runs = len(self.backend.runs)
        self.pass_time(480)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI])
        self.assertLessEqual(len(self.backend.runs) - runs, 3)
        meter = self.plug.surface(Surface.TRAY, {})["meter"]
        self.assertEqual({window["bucket"] for window in meter["windows"]}, {"gemini", "claude_gpt"})
        self.assertEqual({notice["bucket"] for notice in meter["notices"]}, {"claude_gpt"})

    def capacity(self, others):
        """A limit lifted early, its conversation continued, then another conversation of the pool stopped at capacity
        days before the old reset."""
        self.build(CAP, *others, gemini=1.0)
        self.pass_time(480)
        self.assertEqual(len(self.backend.sent), 1)
        other = "33333333-3333-4333-8333-333333333333"
        return other, self.stop(other, "gemini-example", capacity=True)

    def test_a_capacity_retry_after_an_early_lift_does_not_wait_for_the_old_reset(self):
        other, row = self.capacity(("capacity_retry",))
        self.assertIsNotNone(row)
        self.pass_time(300)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI, other])

    def test_send_now_after_an_early_lift_goes_and_pays_one_claim(self):
        other, row = self.capacity(("capacity_retry", "send_now"))
        with patch.object(sendnow, "wake", return_value=True):
            answer = self.plug.surface(Surface.BRIDGE, {"command": "advanced-send-now",
                                                         "argument": {"interruption_id": row["interruption_id"]}})
        self.assertTrue(answer["done"], answer)
        self.pass_time(20, every=5)                        # the reading held is from before the failure: one is taken
        self.assertEqual(self.threads(), [sim.CONV_GEMINI, other])
        self.pass_time(600)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI, other])

    def test_a_new_stop_of_the_pool_holds_the_retries_again(self):
        other, row = self.capacity(("capacity_retry",))
        self.stop("44444444-4444-4444-8444-444444444444", "gemini-example")
        self.says(gemini=0.0)                              # the reading held still says there is some
        self.pass_time(200)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI])


if __name__ == "__main__":
    import unittest
    unittest.main()
