# ADVANCED-EDITION-CODE: in the advanced edition's tree, never the standard one's.
"""reset_message in Antigravity conversations (v0.1.2), through the real engine: when it counts a window as reset, what
goes in whose place, and what it keeps beside the capabilities it shares a moment with.

The harness is test_advanced_desktop_messages': a simulated Antigravity home and app and a fake `agy usage --json`."""
from __future__ import annotations

import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

import test_advanced_desktop_early as early  # noqa: E402
from test_advanced_desktop_early import CLAUDE, WEEK  # noqa: E402
from test_advanced_desktop_messages import GEMINI, HOUR, OTHER, MessageCase  # noqa: E402
from test_advanced_pc_sending import LEAD  # noqa: E402
from antigravity_auto_resume.domain.plug import Surface  # noqa: E402
from antigravity_auto_resume_advanced.vocabulary import Refusal  # noqa: E402
from tests import test_antigravity_engine as sim  # noqa: E402

CAP, DAY = "reset_message", 86400
FIVE = 5 * HOUR
NEXT = "Then run the long test"


class ResetCase(MessageCase):
    """`agy` says what `windows` holds: each pool's two windows, as what is left and the time they reset, or None for
    one that is not in force."""

    def arm(self, capability):
        super().arm(capability)
        if capability == CAP:
            self.backend.takes_records = lambda: True

    def agy(self, **windows):
        """claude_5h=(0.4, 7200) and so on: the rest of the windows stay as they were said last."""
        if not hasattr(self, "windows") or self.windows[0] is not self.backend:
            self.windows = (self.backend, {("gemini", "5h"): None, ("gemini", "weekly"): (0.0, self.row()["reset_at"]),
                                           ("3p", "5h"): (1.0, self.now[0] + FIVE),
                                           ("3p", "weekly"): (0.6, self.now[0] + WEEK)})
        for name, value in windows.items():
            pool, window = name.split("_")
            self.windows[1][("3p" if pool == "claude" else pool, "5h" if window == "5h" else "weekly")] = (
                None if value is None else (value[0], self.now[0] + value[1]))
        buckets = [dict(id="%s-%s" % key, window=key[1], **(
            {"disabled": True} if value is None else {"remaining_fraction": value[0], "reset_time": sim._iso(value[1])}))
            for key, value in self.windows[1].items()]
        self.backend.answer = json.dumps({"command": {"data": {"groups": [{"buckets": buckets}]}}}).encode()

    def ready(self, *on, **windows):
        self.build(CAP, *on, gemini=0.0, claude=1.0)
        self.agy(**(windows or {"claude_5h": (0.4, 2 * HOUR)}))
        self.fresh()

    def limited(self, conversation=CLAUDE, reset=2 * HOUR, model="claude-example"):
        """`conversation` stops at a usage limit that resets in `reset` seconds."""
        with patch.object(early, "WEEK", reset):
            row = self.stop(conversation, model)
        self.assertEqual(row["state"], "waiting_reset")
        return row

    def write(self, words=NEXT, conversation=OTHER, bucket="claude_gpt", minutes=300, ordinal=1):
        answer = self.ask("advanced-reset-add", kind="message", thread_id=conversation, words=words, bucket=bucket,
                          minutes=minutes, ordinal=ordinal)
        self.assertTrue(answer["done"], answer)
        return answer["rule"]

    def rule(self, rule):
        return self.rt.state.reset_rule(rule)

    def stands(self, rule):
        found = self.rule(rule)
        return found["state"], found["reason"]


class ResetAloneTests(ResetCase):
    def test_off_nothing_can_be_written_and_usage_is_not_read_for_it(self):
        self.build(gemini=0.0, claude=1.0)
        self.idle()
        answer = self.ask("advanced-reset-add", kind="message", thread_id=OTHER, words=NEXT, bucket="claude_gpt",
                          minutes=300, ordinal=1)
        self.assertEqual((answer["done"], answer["refusal"]), (False, Refusal.NOT_ON))
        runs = len(self.backend.runs)
        self.pass_time(HOUR)
        self.assertEqual(len(self.backend.runs), runs)

    def test_the_windows_on_offer_are_the_two_pools_and_no_other(self):
        self.ready()
        shown = self.plug.surface(Surface.BRIDGE, {"command": "advanced-resets", "argument": {}})
        self.assertEqual([(row["bucket"], row["minutes"]) for row in shown["families"]],
                         [("gemini", 300), ("gemini", 10080), ("claude_gpt", 300), ("claude_gpt", 10080)])
        self.assertEqual((shown["count_unproven"], shown["count_failed"], "use_now_minutes" in shown["limits"]),
                         (False, False, False))
        for bucket, minutes, ordinal in (("codex", 300, 1), ("gemini", 60, 1), ("gemini", 10080, 2), ("gemini", 300, 10)):
            answer = self.ask("advanced-reset-add", kind="message", thread_id=OTHER, words=NEXT, bucket=bucket,
                              minutes=minutes, ordinal=ordinal)
            self.assertEqual(answer["refusal"], Refusal.OCCASION_INVALID, (bucket, minutes, ordinal))

    def test_it_goes_once_when_the_window_resets_exactly_as_written(self):
        self.ready()
        self.idle()
        rule = self.write()
        self.pass_time(2 * HOUR - 60)
        self.assertNotIn(OTHER, self.threads())
        self.assertEqual(self.rule(rule)["state"], "counting")
        self.pass_time(180)
        self.assertEqual(self.words_sent(OTHER), [NEXT])
        self.agy(claude_5h=(0.9, FIVE))
        self.ends(OTHER)
        self.pass_time(DAY, every=600)
        self.assertEqual(self.words_sent(OTHER), [NEXT])
        self.assertEqual((self.stands(rule), self.rule(rule)["words"]), (("done", "delivered"), None))

    def test_the_third_reset_from_now_is_the_third(self):
        self.ready()
        self.idle()
        self.write(ordinal=3)
        for _ in range(2):
            self.pass_time(2 * HOUR + 300, every=60)
            self.assertNotIn(OTHER, self.threads())
            self.agy(claude_5h=(0.5, 2 * HOUR))
            self.fresh()
        self.pass_time(2 * HOUR + 300, every=60)
        self.assertEqual(self.words_sent(OTHER), [NEXT])

    def test_a_window_nothing_used_is_not_open_and_resets_only_once_it_was(self):
        self.ready(claude_5h=(1.0, FIVE))
        self.idle()
        self.write()
        for _ in range(6):                              # each reading names five hours from itself
            self.pass_time(2 * HOUR, every=300)
            self.agy(claude_5h=(1.0, FIVE))
        self.assertNotIn(OTHER, self.threads())
        self.agy(claude_5h=(0.7, HOUR))
        self.pass_time(HOUR + 900, every=60)
        self.assertEqual(self.words_sent(OTHER), [NEXT])

    def test_where_usage_cannot_be_read_it_waits_and_its_recovery_goes_on(self):
        self.ready()
        self.limited()
        self.backend.answer = b"not usage"
        self.fresh()
        rule = self.write(conversation=CLAUDE)
        self.pass_time(2 * HOUR + 600)
        self.assertEqual(self.rule(rule)["adopted_at"], None)
        self.assertEqual(len(self.words_sent(CLAUDE)), 1)
        self.assertNotIn(NEXT, self.words_sent(CLAUDE))

    def test_resets_missed_while_the_pc_was_off_are_said_and_counted_on_only_at_the_persons_word(self):
        self.ready()
        self.idle()
        rule = self.write(ordinal=3)
        self.pass_time(HOUR)
        self.now[0] += 12 * HOUR
        self.agy(claude_5h=(0.5, 2 * HOUR))
        self.pass_time(600)
        self.assertEqual((self.stands(rule), self.rule(rule)["ordinal"]), (("held", "count_gap"), 2))
        self.pass_time(DAY, every=600)
        self.assertNotIn(OTHER, self.threads())
        self.agy(claude_5h=(0.5, 2 * HOUR))
        self.fresh()
        self.assertTrue(self.ask("advanced-reset-go-on", rule=rule)["done"])
        self.pass_time(2 * HOUR + 600, every=60)
        self.agy(claude_5h=(0.5, 2 * HOUR))
        self.fresh()
        self.assertNotIn(OTHER, self.threads())
        self.pass_time(2 * HOUR + 600, every=60)
        self.assertEqual(self.words_sent(OTHER), [NEXT])

    def test_never_into_a_running_turn(self):
        self.ready()
        self.idle()
        self.write()
        self.pass_time(HOUR)
        self.runs(OTHER)
        self.pass_time(4 * HOUR, every=60)
        self.assertNotIn(OTHER, self.threads())
        self.ends(OTHER)
        self.pass_time(120)
        self.assertEqual(self.words_sent(OTHER), [NEXT])

    def test_cancelled_switched_off_or_turned_off_it_never_goes_and_keeps_no_words(self):
        ends = {"by_person": lambda rule: self.assertTrue(self.ask("advanced-reset-cancel", rule=rule)["done"]),
                "conversation_off": lambda rule: self.store.set_thread_enabled(OTHER, False),
                "turned_off": lambda rule: self.assertTrue(self.rt.arming.disarm(CAP, actor="dashboard")["done"])}
        for reason, end in ends.items():
            with self.subTest(reason=reason):
                self.ready()
                self.idle()
                rule = self.write()
                self.pass_time(HOUR)
                end(rule)
                self.pass_time(2 * HOUR)
                self.assertEqual((self.stands(rule), self.rule(rule)["words"]), (("cancelled", reason), None))
                self.assertNotIn(OTHER, self.threads())


class ResetWithTheRecoveryTests(ResetCase):
    def test_the_message_goes_in_the_place_of_the_recovery_that_waits_for_the_same_reset(self):
        self.ready(claude_5h=(0.0, 2 * HOUR))
        self.limited()
        rule = self.write(conversation=CLAUDE)
        self.pass_time(2 * HOUR - 60)
        self.assertEqual(self.backend.sent, [])
        self.agy(claude_5h=(1.0, FIVE))
        self.pass_time(600)
        self.assertEqual(self.words_sent(CLAUDE), [NEXT])
        self.assertEqual(self.stands(rule), ("done", "delivered"))
        self.ends(CLAUDE)
        self.pass_time(3 * HOUR, every=60)
        self.assertEqual(self.words_sent(CLAUDE), [NEXT], "the recovery gave way to it")
        self.assertIn(self.row(CLAUDE)["state"], ("superseded_by_user", "superseded"))

    def test_after_a_pc_that_was_off_over_the_reset_still_only_the_message_goes(self):
        for away in (3 * HOUR, 2 * DAY):
            with self.subTest(away=away):
                self.ready(claude_5h=(0.0, 2 * HOUR))
                self.limited()
                self.write(conversation=CLAUDE)
                self.pass_time(HOUR)
                self.now[0] += away
                self.agy(claude_5h=(1.0, FIVE))
                self.fresh()
                self.pass_time(HOUR)
                self.assertEqual(self.words_sent(CLAUDE), [NEXT])

    def test_one_written_for_another_window_lets_the_recovery_go(self):
        self.ready(claude_5h=(0.0, 2 * HOUR))
        self.limited()
        self.write(conversation=CLAUDE, minutes=10080)
        self.agy(claude_5h=(0.0, 2 * HOUR))
        self.pass_time(2 * HOUR)
        self.agy(claude_5h=(1.0, FIVE))
        self.pass_time(600)
        self.assertEqual(len(self.words_sent(CLAUDE)), 1)
        self.assertNotIn(NEXT, self.words_sent(CLAUDE))

    def test_a_five_hour_reset_inside_a_week_that_is_used_up_waits_for_the_week_and_loses_none_of_its_day(self):
        self.ready(claude_5h=(0.2, 2 * HOUR), claude_weekly=(0.0, 3 * DAY))
        self.limited(reset=3 * DAY)
        rule = self.write(conversation=CLAUDE)
        self.pass_time(600)
        self.agy(claude_5h=None)                        # what `agy` says of it once the week's limit stands
        self.pass_time(3 * DAY - HOUR, every=600)
        self.assertEqual((self.backend.sent, self.rule(rule)["state"]), ([], "ready"))
        self.agy(claude_weekly=(1.0, WEEK), claude_5h=(1.0, FIVE))
        self.pass_time(2 * HOUR)
        self.assertEqual(self.words_sent(CLAUDE), [NEXT])

    def test_one_that_cannot_go_holds_the_recovery_half_an_hour_and_no_longer(self):
        self.ready(claude_5h=(0.0, 2 * HOUR))
        self.limited()
        self.write(conversation=CLAUDE)
        self.backend.takes_records = lambda: False      # the relay of an older version still runs
        self.pass_time(2 * HOUR)
        self.agy(claude_5h=(1.0, FIVE))
        self.pass_time(1500)
        self.assertEqual(self.backend.sent, [])
        self.pass_time(HOUR)
        self.assertEqual(len(self.words_sent(CLAUDE)), 1)
        self.assertNotIn(NEXT, self.words_sent(CLAUDE))

    def test_a_window_given_back_before_its_time_sends_nothing_before_the_stops_own_reset(self):
        """The standard rule: only early_reset looks past the reset a stop gave."""
        self.ready(claude_5h=(0.0, 4 * HOUR))
        self.limited(reset=4 * HOUR)
        self.write(conversation=CLAUDE)
        self.pass_time(600)
        self.agy(claude_5h=(1.0, FIVE))
        self.pass_time(3 * HOUR)
        self.assertEqual(self.backend.sent, [])
        self.pass_time(2 * HOUR)
        self.assertEqual(self.words_sent(CLAUDE), [NEXT])


class ResetWithTheOthersTests(ResetCase):
    def test_a_limit_that_lifts_early_is_the_reset_for_the_message_too(self):
        self.ready("early_reset", claude_5h=(0.0, 4 * HOUR))
        self.limited(reset=4 * HOUR)
        self.stop(OTHER, "claude-example")              # another recovery of the pool, its reset a week away
        self.write(conversation=CLAUDE)
        self.pass_time(900)
        self.agy(claude_5h=(1.0, FIVE))
        self.pass_time(1500)
        self.assertEqual(self.words_sent(CLAUDE), [NEXT])
        self.assertIn(OTHER, self.threads(), "and the pool is open to the others")
        self.ends(CLAUDE)
        self.pass_time(5 * HOUR, every=60)
        self.assertEqual(self.words_sent(CLAUDE), [NEXT])

    def test_a_limit_met_again_after_the_lift_holds_the_message_again(self):
        self.ready("early_reset", claude_5h=(0.0, 4 * HOUR))
        self.limited(reset=4 * HOUR)
        self.write(conversation=CLAUDE)
        self.backend.takes_records = lambda: False
        self.agy(claude_5h=(1.0, FIVE))
        self.pass_time(900)
        self.assertEqual(self.backend.sent, [])
        self.limited(OTHER, reset=DAY)                  # the pool is used up again
        self.agy(claude_5h=(0.0, DAY))
        self.fresh()
        self.backend.takes_records = lambda: True
        self.pass_time(2 * HOUR)
        self.assertNotIn(CLAUDE, self.threads())

    def test_send_now_sends_the_recovery_and_the_message_still_goes_after_its_turn(self):
        self.ready("send_now", "usage_meter", claude_5h=(0.5, 2 * HOUR))
        self.stop(CLAUDE, "claude-example", capacity=True)
        self.write(conversation=CLAUDE)
        self.send_now(CLAUDE)
        self.pass_time(30, every=5)
        self.assertEqual(len(self.words_sent(CLAUDE)), 1)
        self.assertNotIn(NEXT, self.words_sent(CLAUDE))
        self.finish(CLAUDE)
        self.pass_time(2 * HOUR)
        self.assertEqual(self.words_sent(CLAUDE)[1:], [NEXT])

    def test_a_retry_at_capacity_gives_way_to_a_message_that_is_due(self):
        self.ready("capacity_retry")
        self.idle(CLAUDE)
        self.write(conversation=CLAUDE)
        self.pass_time(2 * HOUR - 30)
        self.backend.takes_records = lambda: False
        self.pass_time(120)
        self.summaries.pop(CLAUDE)
        self.assertIsNotNone(self.stop(CLAUDE, "claude-example", capacity=True))
        self.pass_time(300)
        self.assertEqual(self.backend.sent, [])
        self.backend.takes_records = lambda: True
        self.pass_time(300)
        self.assertEqual(self.words_sent(CLAUDE), [NEXT])

    def test_the_pause_near_a_limit_holds_no_message_of_the_persons(self):
        self.ready("usage_meter", "usage_pause", claude_5h=(0.5, 2 * HOUR), claude_weekly=(0.01, WEEK))
        self.idle()
        self.write()
        self.pass_time(2 * HOUR + 300)
        self.assertEqual(self.words_sent(OTHER), [NEXT])

    def test_the_queued_message_follows_the_turn_the_reset_message_starts(self):
        self.ready("prompt_queue", claude_5h=(0.0, 2 * HOUR))
        self.limited()
        self.write(conversation=CLAUDE)
        self.queue("And then this", CLAUDE)
        self.pass_time(2 * HOUR - 60)
        self.agy(claude_5h=(1.0, FIVE))
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(CLAUDE), [NEXT], "its turn runs")
        self.ends(CLAUDE)
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(CLAUDE), [NEXT, "And then this"])

    def test_the_pc_is_woken_for_the_reset_a_message_counts_for(self):
        self.ready("wake_for_reset")
        week = self.timer.due
        self.idle()
        self.write()
        self.pass_time(60)
        reset = self.windows[1][("3p", "5h")][1]
        self.assertEqual(self.timer.due, int(reset) + 60 - LEAD)
        self.pass_time(2 * HOUR + 300)
        self.assertEqual((self.words_sent(OTHER), self.timer.due), ([NEXT], week))

    def test_a_chosen_task_waits_for_a_message_that_is_due_and_not_for_a_later_one(self):
        self.ready("power_after_tasks")
        self.idle(CLAUDE)
        self.choose_tasks(CLAUDE)
        self.write(conversation=CLAUDE)
        self.pass_time(HOUR)
        self.assertEqual(self.stand(), "met", "its reset is an hour away")
        self.backend.takes_records = lambda: False
        self.pass_time(HOUR + 120)
        self.assertEqual(self.stand(), "running", "it is due and has not gone")
        self.backend.takes_records = lambda: True
        self.pass_time(120)
        self.assertEqual(self.words_sent(CLAUDE), [NEXT])
        self.assertNotEqual(self.stand(), "met", "its turn has not ended")
        self.ends(CLAUDE)
        self.assertEqual(self.stand(), "met")

    def test_the_meter_and_the_count_share_one_reading(self):
        self.ready("usage_meter")
        self.idle()
        self.write()
        runs = len(self.backend.runs)
        self.pass_time(HOUR)
        self.assertLessEqual(len(self.backend.runs) - runs, 5)


if __name__ == "__main__":
    unittest.main()
