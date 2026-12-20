"""PC capabilities together through the real engine and synthetic desktop history."""
from __future__ import annotations

from contextlib import closing
from pathlib import Path
import sqlite3
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

import advancedcase as ac
from test_advanced_wake import Timer
from test_advanced_power_tasks import NONCE
from test_antigravity_engine import (BASE_TIME, CONV_GEMINI, SyntheticDesktopHome,
                                     SimAntigravityBackend, _iso, _sim_classifier)
from test_antigravity_source import _raw_summary
from antigravity_auto_resume.antigravity import AntigravitySource, history, paths, step_turn_id, POOL_GEMINI
from antigravity_auto_resume.control import Control
from antigravity_auto_resume.domain.plug import Alternative, DEFER, guard
from antigravity_auto_resume.domain.public import eligible_at
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.store import Store
from antigravity_auto_resume_advanced import registry, runtime
from antigravity_auto_resume_advanced.engine import powertasks, updatecheck
from antigravity_auto_resume_advanced.plug import AdvancedPlug


class FakeStop:
    def hold(self): pass
    def signalled(self): return False
    def wait(self, seconds): return False


class PcPairsTests(ac.AdvancedCase):
    def setUp(self):
        super().setUp()
        self.now = BASE_TIME + 10
        self.paths.ensure()
        (self.paths.home / "runtime").mkdir()
        (self.paths.home / "runtime" / "python.exe").touch()
        offered = registry.offered_registry(self.paths.home)
        with patch.object(runtime, "REGISTRY", offered):
            self.rt = runtime.create_runtime(self.paths, clock=lambda: self.now, policy=lambda: self.policy)
        self.addCleanup(self.rt.state.close)
        self.plugged = AdvancedPlug(self.paths)
        self.plugged._runtime = self.rt
        for definition in offered:
            result = self.rt.arming.arm(definition.id, state="armed", revision=definition.revision,
                                        generation=self.rt.state.meta()["generation"],
                                        acknowledged_version=None, actor="dashboard",
                                        warnings=[str(word) for word in self.rt.arming.warnings(definition)])
            self.assertTrue(result["done"], result)
        self.rt.states(fresh=True)
        self.store = Store(self.paths.state_dir)
        self.addCleanup(self.store.close)
        self.store.set_enabled(True, self.now)
        self.sim = SyntheticDesktopHome(self.home / "desktop")
        self.source = AntigravitySource(self.sim.home, classifier=_sim_classifier,
                                        product_home=self.paths.home, desktop_processes=lambda: [])
        self.backend = SimAntigravityBackend(self.sim, clock=lambda: self.now)
        self.engine = Engine(self.store, self.source, self.backend, plug=self.plugged,
                             clock=lambda: self.now, options={"reset_grace_seconds": 60, "settle_seconds": 30})
        self.timer = Timer()
        wake = self.code("wake_for_reset")
        wake._timer, wake._start = self.timer, lambda target: None
        crash = self.code("crash_restart")
        crash._stop = FakeStop()
        push = self.code("push_notices")
        push._paused = lambda paths: False
        self.pushed = []
        self.residents = []
        for name in ("local_api", "telegram_remote"):
            if offered.get(name) is not None:
                code = self.code(name)
                code._running = lambda paths: False
                code._launch = lambda paths: self.residents.append(paths) or True
        push._launch = lambda paths, now: self.pushed.append(now)
        self.checks = []
        update = self.code("idle_update_check")
        update._managed = lambda: False
        update._start = lambda target: target()
        update._installed = lambda: "0.1.1"
        update._run = lambda script, home: (self.checks.append(home) or 10, "update: available 0.1.1 0.1.2")
        script = updatecheck.script_of(self.paths)
        script.parent.mkdir(parents=True, exist_ok=True)
        script.write_text("# fixture", encoding="utf-8")
        self.rt.arming.set_option("push_notices", "ntfy", 1, generation=self.rt.state.meta()["generation"],
                                  actor="dashboard")
        self.code("power_after_tasks")._turns = powertasks.Turns(self.paths, source=self.source)
        self.enterContext(patch("antigravity_auto_resume.win.powerdown.act", side_effect=AssertionError("real power action")))

    def code(self, name):
        return self.rt._code_of(self.rt.registry.get(name))

    def test_what_is_asked_from_outside_acts_on_the_recovery_the_others_wait_with(self):
        """Every offered capability on: the paired chat's /continue lets the held recovery go on without moving its reset,
        and the status server's cancel takes it away for all of them. Nothing is sent by either."""
        from antigravity_auto_resume_advanced.control import remote
        from antigravity_auto_resume_advanced.courier import api, telegram
        from test_advanced_telegram import BOT_INK, CHAT, Bot, Secrets
        self.sim.add_conversation(CONV_GEMINI, steps=[
            {"type": "USER_INPUT", "step_index": 0, "status": "RUNNING",
             "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro", "content": "work"}])
        self.summary(history.RUN_STATUS_RUNNING, None)
        self.sim.append_step(CONV_GEMINI, {"type": "ERROR_MESSAGE", "status": "ERROR", "error": "quota",
                                           "created_at": _iso(BASE_TIME)})
        self.summary(history.RUN_STATUS_IDLE, history.TERMINATION_ERROR)
        self.engine.tick()
        self.assertIsNotNone(self.timer.due, "the PC wakes for this reset")
        layer = Control(self.paths, plug=self.plugged)
        listed = remote.pending(layer)
        self.assertEqual([row["task"] for row in listed["pending"]], ["task 1"])
        self.assertEqual(len(self.residents), 1, "one process for the server and the bot")
        row, = self.store.pending()
        with self.store._transaction() as db:
            db.execute("UPDATE interruptions SET hold='ask' WHERE interruption_id=?", (row["interruption_id"],))
        bot = Bot([{"update_id": 1, "message": {"chat": {"id": CHAT}, "date": int(self.now), "text": "/continue task 1"}}])
        poller = telegram.Poller(self.rt, layer=layer, opener=bot, locale="en", clock=lambda: self.now,
                                 secrets=Secrets(telegram_token=BOT_INK, telegram_chat=str(CHAT)))
        poller.identity, poller.listed = ((BOT_INK, CHAT), None), listed["snapshot"]
        poller.once()
        self.assertIn("goes on", bot.answers[0]["text"])
        kept = self.store.get(row["interruption_id"])
        self.assertIsNone(kept["hold"])
        self.assertEqual((kept["state"], kept["reset_at"]), (row["state"], row["reset_at"]))
        self.engine.tick()
        self.assertEqual(self.backend.sent, [])
        service = api.Service(self.rt, 0, False, layer=layer, clock=lambda: self.now)
        service.cancel("task 1", remote.pending(layer)["snapshot"])
        self.engine.tick()
        self.assertEqual(self.store.pending(), [])
        self.assertIsNone(self.timer.due, "no wake is left for a recovery cancelled from outside")
        self.assertEqual(self.backend.sent, [])

    def summary(self, status, termination):
        db = paths.summaries_db(self.sim.home)
        with closing(sqlite3.connect(db)) as connection:
            cols = {row[1] for row in connection.execute("PRAGMA table_info(conversation_summaries)")}
            if "raw_summary" not in cols:
                connection.execute("ALTER TABLE conversation_summaries ADD COLUMN raw_summary BLOB")
            connection.execute("UPDATE conversation_summaries SET status=?, raw_summary=?",
                               ("IDLE" if status == 1 else "RUNNING",
                                _raw_summary(status_enum=status, termination_reason=termination)))
            connection.commit()

    def test_wake_and_power_follow_one_recovery_with_the_other_four_capabilities_on(self):
        self.sim.add_conversation(CONV_GEMINI, steps=[
            {"type": "USER_INPUT", "step_index": 0, "status": "RUNNING",
             "created_at": _iso(BASE_TIME - 5), "model": "gemini-2.5-pro", "content": "work"}])
        self.summary(history.RUN_STATUS_RUNNING, None)
        turn = step_turn_id(CONV_GEMINI, 0)
        code = self.code("power_after_tasks")
        self.assertEqual(code.turns().latest(CONV_GEMINI).turn_id, turn)
        self.assertEqual(code.turns().latest(CONV_GEMINI).status, "inProgress")
        doc = {"format": powertasks.FORMAT, "nonce": NONCE, "armed_at": self.now,
               "failed": True, "interrupted": True, "tasks": [{"thread_id": CONV_GEMINI, "turn_id": turn}]}
        self.assertTrue(powertasks.write(self.paths, doc))
        ask = lambda: guard(self.plugged).power({"nonce": NONCE})["tasks"]
        self.assertEqual(ask(), "running")
        self.sim.append_step(CONV_GEMINI, {"type": "SYSTEM_MESSAGE", "created_at": _iso(BASE_TIME)})
        self.sim.append_step(CONV_GEMINI, {"type": "ERROR_MESSAGE", "status": "ERROR", "error": "quota",
                                           "created_at": _iso(BASE_TIME)})
        self.summary(history.RUN_STATUS_IDLE, history.TERMINATION_ERROR)
        self.engine.tick()
        row, = self.store.all_records()
        self.assertEqual(self.timer.due, eligible_at(row) - 120)
        self.assertEqual(ask(), "running")
        self.assertEqual(self.backend.sent, [])
        self.assertEqual(self.plugged.supervise({"phase": "start"}), Alternative.SUPERVISE)
        self.assertEqual(self.plugged.supervise({"phase": "ended", "exit_code": 1, "clean": False}), Alternative.RESTART)
        self.assertEqual(self.plugged.supervise({"phase": "ended", "exit_code": 0, "clean": True}), DEFER)
        self.assertIsNot(self.plugged.start_route({"in_job": False}), DEFER)
        self.assertEqual(self.rt.action(self.rt.registry.get("python_choice")).paths, self.paths)
        self.plugged.notice({"kind": "resumed"})
        self.now = BASE_TIME + 400
        self.backend.usage_snapshot = {"ai_credits_safe": True, "pools": {POOL_GEMINI: {"available": True}}}
        self.engine.tick()
        self.assertEqual(len(self.backend.sent), 1)
        self.assertIsNone(self.timer.due)
        self.assertTrue(self.pushed)
        self.summary(history.RUN_STATUS_RUNNING, None)
        self.now += 2
        self.engine.tick()
        self.assertEqual(ask(), "running")
        self.sim.append_step(CONV_GEMINI, {"type": "PLANNER_RESPONSE", "status": "DONE",
                                           "created_at": _iso(self.now), "output_tokens": 120})
        self.summary(history.RUN_STATUS_IDLE, history.TERMINATION_NO_TOOL_CALL)
        self.engine.tick()
        self.now += 40
        self.engine.tick()
        self.assertEqual(self.store.all_records()[0]["state"], "recovered")
        self.assertEqual(ask(), "met")
        self.assertEqual(len(self.backend.sent), 1)
        self.now += updatecheck.LOOK_EVERY
        self.engine.tick()
        self.assertEqual(len(self.checks), 1, "the weekly check also ran")

    def test_unreadable_summary_never_counts_as_finished(self):
        self.sim.add_conversation(CONV_GEMINI, steps=[
            {"type": "USER_INPUT", "step_index": 0, "content": "work"},
            {"type": "PLANNER_RESPONSE", "step_index": 1, "status": "DONE"}])
        turn = step_turn_id(CONV_GEMINI, 0)
        self.summary(history.RUN_STATUS_IDLE, None)
        self.assertIsNone(self.code("power_after_tasks").turns().status(CONV_GEMINI, turn))
        self.summary(history.RUN_STATUS_IDLE, history.TERMINATION_USER_CANCELED)
        self.assertEqual(self.code("power_after_tasks").turns().status(CONV_GEMINI, turn), "interrupted")
        self.summary(history.RUN_STATUS_IDLE, history.TERMINATION_NO_TOOL_CALL)
        self.assertEqual(self.code("power_after_tasks").turns().status(CONV_GEMINI, turn), "completed")

    def test_a_task_the_person_simply_went_on_with_ends_with_the_conversation(self):
        """No limit was reached, so nothing is recorded: the first turn's own end is not said once a second follows."""
        self.sim.add_conversation(CONV_GEMINI, steps=[
            {"type": "USER_INPUT", "step_index": 0, "content": "work"},
            {"type": "PLANNER_RESPONSE", "step_index": 1, "status": "DONE"},
            {"type": "USER_INPUT", "step_index": 2, "content": "and this"}])
        task = {"tasks": [{"thread_id": CONV_GEMINI, "turn_id": step_turn_id(CONV_GEMINI, 0)}]}
        code = self.code("power_after_tasks")
        self.summary(history.RUN_STATUS_RUNNING, None)
        self.assertIsNone(code.turns().status(CONV_GEMINI, step_turn_id(CONV_GEMINI, 0)))
        self.assertEqual(code.stand(task)[0][1], "running")
        self.sim.append_step(CONV_GEMINI, {"type": "PLANNER_RESPONSE", "status": "DONE", "created_at": _iso(self.now)})
        self.summary(history.RUN_STATUS_IDLE, history.TERMINATION_NO_TOOL_CALL)
        self.assertEqual(code.stand(task)[0][1], "completed")


if __name__ == "__main__":
    unittest.main()
