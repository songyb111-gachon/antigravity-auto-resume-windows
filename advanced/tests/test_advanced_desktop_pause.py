# ADVANCED-EDITION-CODE: in the advanced edition's tree, never the standard one's.
"""usage_pause in the offered desktop runtime (v0.1.2), alone and beside the capabilities it shares a moment with.

Held against the real engine, store and quota reader of test_advanced_desktop_early, with a fake `agy usage --json`: off,
a recovery goes however near its limit its pool is; on, nothing of this product's own goes into that pool until the
window resets, the other pool goes on, and what a person asks for goes."""
from __future__ import annotations

import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_advanced_desktop_early import CLAUDE, WEEK
from test_advanced_pc_sending import LEAD, PcCase
from antigravity_auto_resume.domain.plug import Surface
from antigravity_auto_resume_advanced.vocabulary import OptionKey
from tests import test_antigravity_engine as sim

CAP = "usage_pause"
METER = "usage_meter"
OTHER = "33333333-3333-4333-8333-333333333333"
HOUR = 3600


class PauseCase(PcCase):
    """The Claude pool near its limit, with a conversation of it stopped where the model was at capacity. (The Gemini
    conversation of EarlyCase waits for its own limit a week ahead.)"""

    def near(self, *on, left=0.02, gemini=1.0, reset=2 * HOUR):
        self.build(*on, gemini=gemini, claude=left)
        self.reads(claude=left, gemini=gemini, reset=reset)
        self.fresh()
        self.pass_time(60)
        self.assertIsNotNone(self.stop(CLAUDE, "claude-example", capacity=True))

    def reads(self, claude, gemini=1.0, reset=2 * HOUR):
        """`agy` says this is left from now on: the five-hour window of `claude`, every other window as `gemini`."""
        left = {("3p", "5h"): (claude, reset), ("3p", "weekly"): (1.0, WEEK),
                ("gemini", "5h"): (gemini, WEEK), ("gemini", "weekly"): (gemini, WEEK)}
        self.backend.answer = json.dumps({"command": {"data": {"groups": [{"buckets": [
            dict(id="%s-%s" % key, window=key[1], remaining_fraction=part, reset_time=sim._iso(self.now[0] + at))
            for key, (part, at) in left.items()]}]}}}).encode()

    def fresh(self):
        """The reading held is let go, so that the next look reads again."""
        self.backend.quota._cached = None

    def choose(self, key, value):
        result = self.rt.arming.set_option(CAP, key, value, generation=self.rt.state.meta()["generation"],
                                           actor="dashboard")
        self.assertTrue(result["done"], result)

    def held(self):
        return {key for key, row in self.rt.state.meter().items() if row["paused_reset_at"] is not None}


class PauseAloneTests(PauseCase):
    def test_off_a_recovery_goes_however_near_the_limit_is(self):
        self.near(METER)
        self.pass_time(HOUR)
        self.assertEqual(self.threads(), [CLAUDE])

    def test_on_it_waits_for_the_window_to_reset_and_then_goes_once(self):
        self.near(METER, CAP)
        self.pass_time(HOUR)
        self.assertEqual((self.backend.sent, self.held()), ([], {("claude_gpt", 300)}))
        self.assertEqual(self.row(CLAUDE)["attempt_count"], 0, "waiting spends no try")
        self.pass_time(HOUR + 120)
        self.reads(claude=1.0, reset=5 * HOUR)
        self.pass_time(HOUR)
        self.assertEqual((self.threads(), self.held()), ([CLAUDE], set()))

    def test_under_the_percentage_nothing_is_held(self):
        self.near(METER, CAP, left=0.04)
        self.pass_time(HOUR)
        self.assertEqual((self.threads(), self.held()), ([CLAUDE], set()))

    def test_the_other_pool_goes_on(self):
        self.near(METER, CAP, left=0.5, gemini=0.01)
        self.pass_time(HOUR)
        self.assertEqual(self.threads(), [CLAUDE])
        self.assertEqual(self.held(), {("gemini", 300), ("gemini", 10080)})

    def test_a_higher_percentage_or_the_window_switched_off_lets_go_at_once(self):
        for key, value in ((OptionKey.PAUSE_FIVE_HOUR, 99), (OptionKey.WINDOW_FIVE_HOUR, 2)):
            with self.subTest(key=key):
                self.near(METER, CAP)
                self.pass_time(HOUR)
                self.assertEqual(self.backend.sent, [])
                self.choose(key, value)
                self.pass_time(600)
                self.assertEqual((self.threads(), self.held()), ([CLAUDE], set()))

    def test_turned_off_what_it_held_goes_on(self):
        self.near(METER, CAP)
        self.pass_time(HOUR)
        self.assertTrue(self.rt.arming.disarm(CAP, actor="dashboard")["done"])
        self.pass_time(600)
        self.assertEqual(self.threads(), [CLAUDE])

    def test_a_window_read_before_the_account_changed_holds_nothing(self):
        """The old account's: what it was near is not the account's in use now. The next reading says that again."""
        self.near(METER, CAP)
        self.pass_time(120)
        self.assertEqual(self.held(), {("claude_gpt", 300)})
        self.backend.answer = b""
        self.assertTrue(self.rt.state.stamp("account_switch", OptionKey.ACCOUNT_CHANGED_AT, int(self.now[0]) + 1))
        self.pass_time(60)
        self.assertEqual(self.held(), set())
        self.reads(claude=0.01)
        self.pass_time(HOUR)
        self.assertEqual(self.held(), {("claude_gpt", 300)})

    def test_the_meter_shows_the_window_held_and_no_notice_speaks_of_a_turn(self):
        self.near(METER, CAP)
        self.pass_time(120)
        meter = self.plug.surface(Surface.TRAY, {})["meter"]
        bands = {(window["bucket"], window["window_minutes"]): window["band"] for window in meter["windows"]}
        self.assertEqual(bands[("claude_gpt", 300)], "pause")
        self.assertEqual(bands[("claude_gpt", 10080)], "none")
        self.assertEqual({notice["kind"] for notice in meter["notices"]}, {"warn"})


class PauseWithSendingTests(PauseCase):
    def test_a_persons_send_now_goes_and_the_next_recovery_waits(self):
        self.near(METER, CAP, "send_now")
        self.pass_time(120)
        self.assertEqual(self.backend.sent, [])
        self.send_now(CLAUDE)
        self.pass_time(60)
        self.assertEqual(self.threads(), [CLAUDE])
        self.assertIsNotNone(self.stop(OTHER, "claude-example", capacity=True))
        self.pass_time(HOUR)
        self.assertEqual(self.threads(), [CLAUDE], "one order is for one recovery")

    def test_the_short_retries_wait_too_and_go_on_after_the_reset(self):
        self.near(METER, CAP, "capacity_retry", reset=HOUR // 2)
        self.pass_time(HOUR // 2 - 60)                     # `near` has used a minute of it: to the reset itself
        self.assertEqual((self.backend.sent, self.row(CLAUDE)["attempt_count"]), ([], 0))
        self.reads(claude=1.0, reset=5 * HOUR)
        self.pass_time(600)
        self.assertEqual(self.threads(), [CLAUDE])

    def test_a_limit_lifted_early_is_not_held_until_the_meters_next_look(self):
        seen = []
        for on in ((METER, "early_reset"), (METER, "early_reset", CAP)):
            self.build(*on, gemini=0.0, claude=1.0)
            self.pass_time(60)
            self.says(gemini=1.0, claude=1.0)
            started = self.now[0]
            while not self.backend.sent and self.now[0] < started + 2 * HOUR:
                self.pass_time(30)
            self.assertEqual(self.threads(), [sim.CONV_GEMINI])
            seen.append(self.now[0] - started)
        self.assertLessEqual(seen[1], seen[0] + 30)


class PauseWithThePcTests(PauseCase):
    def test_the_pc_wakes_for_the_window_held(self):
        self.near(METER, CAP, "wake_for_reset")
        reset = self.rt.state.meter()[("claude_gpt", 300)]["reset_at"]
        self.pass_time(120)
        self.assertEqual(self.timer.due, reset - LEAD)
        self.choose(OptionKey.PAUSE_FIVE_HOUR, 99)
        self.pass_time(60)
        self.assertNotEqual(self.timer.due, reset - LEAD)

    def test_a_chosen_task_it_holds_is_still_waited_for(self):
        self.near(METER, CAP, "power_after_tasks")
        self.choose_tasks(CLAUDE)
        self.pass_time(HOUR)
        self.assertEqual((self.backend.sent, self.stand()), ([], "running"), "held is not finished")
        self.pass_time(HOUR + 120)
        self.reads(claude=1.0, reset=5 * HOUR)
        self.pass_time(HOUR)
        self.assertEqual((self.threads(), self.stand()), ([CLAUDE], "running"))
        self.finish(CLAUDE)
        self.assertEqual(self.stand(), "met")


if __name__ == "__main__":
    import unittest
    unittest.main()
