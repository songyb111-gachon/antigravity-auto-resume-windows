# ADVANCED-EDITION-CODE: in the advanced edition's tree, never the standard one's.
"""The PC's capabilities beside the ones that send (v0.1.2): both keep their promise, whichever of them acts first.

Against the real engine, store, usage projection and quota reader of test_advanced_desktop_early, with a fake `agy`, a
timer that sets nothing in Windows and no power action."""
from __future__ import annotations

from pathlib import Path
import sys
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_advanced_desktop_early import CLAUDE, EarlyCase
from test_advanced_power_tasks import NONCE
from test_advanced_wake import Timer
from antigravity_auto_resume.antigravity import history, step_turn_id
from antigravity_auto_resume.domain.plug import Surface
from antigravity_auto_resume.domain.public import eligible_at
from antigravity_auto_resume_advanced.control import sendnow
from antigravity_auto_resume_advanced.engine import powertasks
from antigravity_auto_resume_advanced.engine.wake import DEFAULT_LEAD
from tests import test_antigravity_engine as sim

SENDERS = ("usage_meter", "early_reset", "send_now", "capacity_retry")
LEAD = 60 * DEFAULT_LEAD


class PcCase(EarlyCase):
    """EarlyCase with the seams of the two PC capabilities filled."""

    def arm(self, capability):
        super().arm(capability)
        code = self.rt._code_of(self.rt.registry.get(capability))
        if capability == "wake_for_reset":
            self.timer = Timer()
            code._timer, code._start = self.timer, lambda target: None
        elif capability == "power_after_tasks":
            code._turns = powertasks.Turns(self.rt.paths, source=self.engine.source)

    def set_for(self):
        """Every time the wake timer was set for, in order."""
        return [call[1] for call in self.timer.calls if call[0] == "set"]

    def send_now(self, conversation):
        with patch.object(sendnow, "wake", return_value=True):
            answer = self.plug.surface(Surface.BRIDGE, {
                "command": "advanced-send-now",
                "argument": {"interruption_id": self.row(conversation)["interruption_id"]}})
        self.assertTrue(answer["done"], answer)

    def choose_tasks(self, *conversations):
        self.assertTrue(powertasks.write(self.rt.paths, {
            "format": powertasks.FORMAT, "nonce": NONCE, "armed_at": self.now[0], "failed": True, "interrupted": True,
            "tasks": [{"thread_id": conversation, "turn_id": step_turn_id(conversation, 1)}
                      for conversation in conversations]}))

    def stand(self):
        return self.engine.plug.power({"nonce": NONCE})["tasks"]

    def finish(self, conversation):
        self.summaries[conversation] = sim._raw_summary(
            modified=self.now[0], status_enum=history.RUN_STATUS_IDLE,
            termination_reason=history.TERMINATION_NO_TOOL_CALL)
        self.sim.append_step(conversation, {"type": "PLANNER_RESPONSE", "status": "DONE",
                                            "created_at": sim._iso(self.now[0]), "output_tokens": 120})
        self.pass_time(90)


class WakeWithSendingTests(PcCase):
    def test_an_early_look_never_wakes_the_pc_and_an_early_continuation_takes_the_wake_back(self):
        self.build("wake_for_reset", *SENDERS, gemini=1.0, claude=0.0)
        due = eligible_at(self.row()) - LEAD
        self.assertEqual(self.timer.due, due)
        self.pass_time(240)
        self.assertEqual((self.timer.due, self.set_for()), (due, [due]), "the looks before the reset wake nothing")
        self.pass_time(240)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI])
        self.assertIsNone(self.timer.due, "nothing is left to wake for")

    def test_the_other_pool_keeps_its_wake_when_one_limit_lifts_early(self):
        self.build("wake_for_reset", *SENDERS, gemini=1.0, claude=0.0)
        self.stop(CLAUDE, "claude-example")
        self.pass_time(600)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI])
        self.assertEqual(self.timer.due, eligible_at(self.row(CLAUDE)) - LEAD)

    def test_a_short_retry_neither_moves_nor_takes_the_wake_of_a_reset(self):
        self.build("wake_for_reset", *SENDERS, gemini=0.0, claude=1.0)
        due = eligible_at(self.row()) - LEAD
        self.stop(CLAUDE, "claude-example", capacity=True)
        self.pass_time(300)
        self.assertEqual(self.threads(), [CLAUDE])
        self.assertEqual((self.timer.due, self.set_for()), (due, [due]))

    def test_send_now_on_a_postponed_recovery_takes_its_wake_back(self):
        self.build("wake_for_reset", "usage_meter", "send_now", gemini=0.0, claude=0.0)
        row = self.row()
        self.now[0] = row["reset_at"] + 5
        until = self.now[0] + 3 * 3600
        self.assertTrue(self.store.postpone(row["interruption_id"], row["thread_id"], until, self.now[0]))
        self.says(gemini=1.0)
        self.pass_time(60)
        self.assertEqual((self.timer.due, self.backend.sent), (until - LEAD, []), "the person's own time is kept")
        self.send_now(sim.CONV_GEMINI)
        self.pass_time(60)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI])
        self.assertIsNone(self.timer.due)


class PowerWithSendingTests(PcCase):
    """A chosen task whose conversation stops is running until the continuation these send has ended."""

    def test_a_limit_that_lifts_early_is_followed_to_the_end_of_its_continuation(self):
        self.build("power_after_tasks", *SENDERS, gemini=1.0, claude=0.0)
        self.choose_tasks(sim.CONV_GEMINI)
        self.assertEqual(self.stand(), "running", "it waits for its reset")
        self.pass_time(480)
        self.assertEqual(self.threads(), [sim.CONV_GEMINI])
        self.assertEqual(self.stand(), "running", "sent is not finished")
        self.finish(sim.CONV_GEMINI)
        self.assertEqual(self.stand(), "met")

    def test_every_chosen_task_is_waited_for_while_one_of_them_retries(self):
        self.build("power_after_tasks", *SENDERS, gemini=1.0, claude=1.0)
        self.stop(CLAUDE, "claude-example", capacity=True)
        self.choose_tasks(sim.CONV_GEMINI, CLAUDE)
        self.assertEqual(self.stand(), "running")
        self.pass_time(600)
        self.assertEqual(sorted(self.threads()), sorted([sim.CONV_GEMINI, CLAUDE]))
        self.finish(sim.CONV_GEMINI)
        self.assertEqual(self.stand(), "running", "the other one is still at work")
        self.finish(CLAUDE)
        self.assertEqual(self.stand(), "met")

    def test_send_now_moves_the_task_on_and_it_is_still_waited_for(self):
        self.build("power_after_tasks", "send_now", "usage_meter", gemini=0.0, claude=1.0)
        self.stop(CLAUDE, "claude-example", capacity=True)
        self.choose_tasks(CLAUDE)
        self.send_now(CLAUDE)
        self.pass_time(10, every=5)
        self.assertEqual(self.threads(), [CLAUDE])
        self.assertEqual(self.stand(), "running")
        self.finish(CLAUDE)
        self.assertEqual(self.stand(), "met")


if __name__ == "__main__":
    import unittest
    unittest.main()
