"""A person's queued messages in Antigravity conversations, through the real engine: what holds one, and what it goes with.

The harness is EarlyCase's: a simulated Antigravity home and app, the product's own engine, its stores and the offered
registry. No window, no network, no real home."""
from __future__ import annotations

from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_advanced_desktop_early import CLAUDE, WEEK  # noqa: E402
from test_advanced_desktop_pause import PauseCase  # noqa: E402
from antigravity_auto_resume.antigravity import history  # noqa: E402
from antigravity_auto_resume.domain.plug import Surface  # noqa: E402
from antigravity_auto_resume_advanced.control import follow  # noqa: E402
from antigravity_auto_resume_advanced.engine import powertasks  # noqa: E402
from antigravity_auto_resume_advanced.vocabulary import Refusal  # noqa: E402
from tests import test_antigravity_engine as sim  # noqa: E402

CAP, HOUR, DAY = "prompt_queue", 3600, 86400
GEMINI = sim.CONV_GEMINI
OTHER = "cccccccc-3333-4333-8333-cccccccccccc"
READER = follow.desktop_turns


class MessageCase(PauseCase):
    """PauseCase's harness with prompt_queue's reader pointed at the simulated home and the relay taking messages."""

    def arm(self, capability):
        super().arm(capability)
        if capability == CAP:
            code = self.rt._code_of(self.rt.registry.get(CAP))
            code._turns = powertasks.Turns(self.rt.paths, source=self.engine.source)
            self.backend.takes_records = lambda: True

    def idle(self, conversation=OTHER, model="claude-example"):
        """A conversation whose last turn ended by itself."""
        at = self.now[0]
        self.summaries[conversation] = self.ended(at)
        self.errors[conversation] = (at, b"")
        self.sim.add_conversation(conversation, steps=[
            {"type": "USER_INPUT", "step_index": 1, "created_at": sim._iso(at - 9), "model": model, "status": "DONE"},
            {"type": "PLANNER_RESPONSE", "step_index": 2, "created_at": sim._iso(at - 5), "status": "DONE",
             "model": model}])

    def cut(self, conversation, capacity=False):
        """The turn running there meets a usage limit now, or its model's `capacity`: the error step the app writes, and
        core's record of it."""
        at = self.now[0]
        self.sim._conversations[conversation].update(status="IDLE", not_fully_idle=0)
        self.summaries.pop(conversation, None)           # the harness's own: it ended in an error
        step = max(row["step_index"] for row in self.sim._steps[conversation]) + 1
        self.errors[conversation] = (at, sim._step(step=step, reason="MODEL_CAPACITY_EXHAUSTED", retry=(30, 0)) if capacity
                                     else sim._stop(step=step, model="claude-example", reset=sim._iso(at + 2 * HOUR),
                                                    delay=None), step)
        self.sim.append_step(conversation, {"type": "ERROR_MESSAGE", "created_at": sim._iso(at), "error": "stopped",
                                            "status": "ERROR"})
        self.pass_time(60)
        return self.row(conversation)

    @staticmethod
    def ended(at):
        return sim._raw_summary(modified=at, status_enum=history.RUN_STATUS_IDLE,
                                termination_reason=history.TERMINATION_NO_TOOL_CALL)

    def runs(self, conversation):
        """The person starts a turn there now, and it works."""
        self.summaries[conversation] = sim._raw_summary(modified=self.now[0], status_enum=history.RUN_STATUS_RUNNING)
        self.sim._conversations[conversation].update(status="RUNNING", not_fully_idle=1)
        self.sim.append_step(conversation, {"type": "USER_INPUT", "created_at": sim._iso(self.now[0]),
                                            "source": "USER_EXPLICIT", "status": "RUNNING", "content": "more"})

    def ends(self, conversation):
        self.sim._conversations[conversation].update(status="IDLE", not_fully_idle=0)
        self.finish(conversation)

    def ask(self, command, **argument):
        return self.plug.surface(Surface.BRIDGE, {"command": command, "argument": dict(
            argument, generation=self.rt.state.meta()["generation"])})

    def queue(self, words, conversation=OTHER, trigger="after_turn", **more):
        answer = self.ask("advanced-prompt-add", thread_id=conversation, words=words, trigger=trigger, **more)
        self.assertTrue(answer["done"], answer)
        return answer["prompt"]

    def listed(self):
        return self.plug.surface(Surface.BRIDGE, {"command": "advanced-prompts", "argument": {}})

    def prompt(self, prompt):
        return self.rt.state.prompt(prompt)

    def words_sent(self, conversation=None):
        return [text.split("\n\n")[0] for thread, text in self.backend.sent
                if conversation is None or thread == conversation]


class QueueAloneTests(MessageCase):
    def test_off_nothing_can_be_queued_and_nothing_is_sent(self):
        self.build(gemini=1.0, claude=1.0)
        self.idle()
        answer = self.ask("advanced-prompt-add", thread_id=OTHER, words="Next step", trigger="after_turn")
        self.assertEqual((answer["done"], answer["refusal"]), (False, Refusal.NOT_ON))
        self.pass_time(HOUR)
        self.assertNotIn(OTHER, self.threads())

    def test_a_message_goes_once_exactly_as_written_and_is_shown_delivered(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        prompt = self.queue("Run the tests again")
        self.pass_time(120)
        self.ends(OTHER)
        self.pass_time(2 * DAY, every=600)
        self.assertEqual(self.words_sent(OTHER), ["Run the tests again"])
        self.assertEqual((self.prompt(prompt)["state"], self.prompt(prompt)["reason"]), ("done", "delivered"))
        self.assertIsNone(self.prompt(prompt)["words"], "the words go with it")

    def test_one_that_begins_with_a_dash_is_one_the_relay_takes(self):
        from antigravity_auto_resume.antigravity import relay
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        self.queue("- Run the tests\n- Fix what fails")
        self.pass_time(120)
        (thread, text), = self.backend.sent
        self.assertIsNone(relay._payload_problem(thread, text))
        self.assertTrue(text.startswith(" - Run the tests\n- Fix what fails\n\n["), "a space, and nothing else")

    def test_after_this_turn_waits_for_the_turns_end_and_then_goes(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        self.runs(OTHER)
        prompt = self.queue("And then this")
        self.pass_time(3 * HOUR, every=60)
        self.assertNotIn(OTHER, self.threads(), "never into a running turn")
        self.assertEqual((self.prompt(prompt)["state"], self.prompt(prompt)["reason"]), ("waiting", "turn_running"))
        self.ends(OTHER)
        self.assertEqual(self.words_sent(OTHER), ["And then this"])

    def test_the_old_choice_to_hand_it_over_at_once_waits_for_the_turn_too(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        self.runs(OTHER)
        self.queue("Now please", trigger="at_time", at=self.now[0] + 60, while_running="queue")
        self.pass_time(HOUR)
        self.assertNotIn(OTHER, self.threads())
        self.ends(OTHER)
        self.assertEqual(self.words_sent(OTHER), ["Now please"])

    def test_a_turn_that_cannot_be_read_sends_nothing(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        self.queue("Carefully")
        with patch.object(powertasks.Turns, "latest", side_effect=OSError):
            self.pass_time(HOUR)
        self.assertNotIn(OTHER, self.threads())
        self.pass_time(120)
        self.assertEqual(self.words_sent(OTHER), ["Carefully"])

    def test_two_go_in_their_order_one_turn_each_and_the_second_after_the_first_ones_turn(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        self.queue("First")
        self.queue("Second", depends=True)
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(OTHER), ["First"], "its turn runs")
        self.ends(OTHER)
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(OTHER), ["First", "Second"])

    def test_a_turn_longer_than_a_day_takes_nothing_of_the_messages_day(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        self.runs(OTHER)
        self.queue("At last")
        self.pass_time(2 * DAY, every=1800)
        self.assertNotIn(OTHER, self.threads())
        self.ends(OTHER)
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(OTHER), ["At last"])

    def test_one_handed_over_is_being_sent_and_cannot_be_cancelled(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        prompt = self.queue("Gone already")
        with patch.object(type(self.engine), "_watch_record", lambda engine, record: None):
            self.pass_time(120)
            self.assertEqual(self.words_sent(OTHER), ["Gone already"])
            shown = self.listed()["prompts"][0]
            self.assertEqual((shown["being_sent"], shown["in_codex"]), (True, False))
            answer = self.ask("advanced-prompt-cancel", prompt=prompt)
        self.assertEqual((answer["done"], answer["refusal"]), (False, Refusal.BEING_SENT))
        self.pass_time(60)
        self.assertEqual(self.prompt(prompt)["reason"], "delivered")

    def test_a_picture_is_refused_and_no_message_is_kept(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        answer = self.ask("advanced-prompt-add", thread_id=OTHER, words="Look", trigger="after_turn",
                          images=[{"path": "C:/Example/picture.png"}])
        self.assertEqual((answer["done"], answer["refusal"]), (False, Refusal.IMAGES_UNAVAILABLE))
        shown = self.listed()
        self.assertEqual((shown["prompts"], shown["pictures"], shown["joins_turn"]), ([], False, False))
        self.assertFalse(shown["after_turn_unproven"], "nothing of it rests on a measurement of Codex's queue")

    def test_turned_off_what_waits_is_cancelled_with_its_words(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        self.runs(OTHER)
        prompt = self.queue("Never mind")
        self.pass_time(60)
        self.assertTrue(self.rt.arming.disarm(CAP, actor="dashboard")["done"])
        self.ends(OTHER)
        self.pass_time(HOUR)
        self.assertNotIn(OTHER, self.threads())
        self.assertEqual((self.prompt(prompt)["state"], self.prompt(prompt)["words"]), ("cancelled", None))


class QueueWithRecoveriesTests(MessageCase):
    def test_the_recovery_goes_first_and_the_message_after_its_turn(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.reads(claude=1.0)
        self.assertIsNotNone(self.stop(CLAUDE, "claude-example", capacity=True))
        self.queue("And then this", CLAUDE)
        self.pass_time(HOUR)
        self.assertEqual(len(self.words_sent(CLAUDE)), 1)
        self.assertNotIn("And then this", self.words_sent(CLAUDE))
        self.finish(CLAUDE)
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(CLAUDE)[1:], ["And then this"])

    def test_a_week_behind_a_limit_takes_nothing_of_its_day(self):
        """The conversation of the harness waits for its own weekly limit; the message waits behind it for seven days."""
        self.build(CAP, gemini=0.0, claude=1.0)
        prompt = self.queue("After the limit", GEMINI)
        self.pass_time(WEEK - HOUR, every=1800)
        self.assertEqual((self.backend.sent, self.prompt(prompt)["state"]), ([], "waiting"))
        self.says(gemini=1.0, claude=1.0)
        self.pass_time(3 * HOUR, every=60)
        self.assertEqual(len(self.words_sent(GEMINI)), 1, "the recovery alone")
        self.finish(GEMINI)
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(GEMINI)[1:], ["After the limit"])

    def test_a_recovery_cancelled_lets_the_message_go_at_the_reset_only(self):
        self.build(CAP, gemini=0.0, claude=1.0)
        prompt = self.queue("Instead", GEMINI)
        self.assertIsNotNone(self.store.cancel_interruption(self.row()["interruption_id"], self.now[0]))
        self.pass_time(HOUR)
        self.assertEqual(self.backend.sent, [], "its quota is still used up")
        self.assertIn(self.prompt(prompt)["state"], ("waiting", "ready"))


class FollowTests(MessageCase):
    def follow(self, prompt):
        with patch.object(follow, "desktop_turns", lambda paths: READER(paths, self.engine.source)):
            answer = self.plug.surface(Surface.BRIDGE, {"command": "advanced-prompt-follow",
                                                        "argument": {"prompt": prompt}})
        self.assertTrue(answer["done"], answer)
        return answer

    def test_a_delivered_message_is_followed_through_the_limit_that_cut_it_off(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        prompt = self.queue("Run the tests again")
        self.pass_time(180)
        self.assertEqual(self.prompt(prompt)["state"], "done")
        found = self.follow(prompt)
        self.assertEqual((found["link"], found["steps"], found["end"]), ("exact", [], "still_running"))
        self.ends(OTHER)
        self.assertEqual(self.follow(prompt)["end"], "finished")

    def test_one_a_usage_limit_cut_off_is_followed_to_its_recovery(self):
        self.build(CAP, gemini=1.0, claude=1.0)
        self.idle()
        prompt = self.queue("A long one")
        self.pass_time(180)
        row = self.cut(OTHER)
        self.assertIsNotNone(row)
        found = self.follow(prompt)
        self.assertEqual((found["link"], len(found["steps"]), found["end"]), ("exact", 1, "waiting"))


class QueueWithTheOthersTests(MessageCase):
    def test_a_person_wrote_it_so_the_pause_near_a_limit_does_not_hold_it(self):
        self.near("usage_meter", "usage_pause", CAP)
        self.idle()
        self.queue("I know it is near")
        self.pass_time(HOUR)
        self.assertEqual(self.threads(), [OTHER], "the product's own recovery waits, the person's message goes")

    def test_one_early_reset_sends_the_recovery_and_then_the_message(self):
        self.build("early_reset", CAP, gemini=0.0, claude=1.0)
        self.queue("After it", GEMINI)
        self.pass_time(600)
        self.says(gemini=1.0, claude=1.0)
        self.pass_time(1200)
        self.assertEqual(len(self.words_sent(GEMINI)), 1)
        self.finish(GEMINI)
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(GEMINI)[1:], ["After it"])

    def test_send_now_brings_the_recovery_forward_and_the_message_still_follows_it(self):
        self.build("send_now", "usage_meter", CAP, gemini=0.0, claude=1.0)
        self.reads(claude=1.0, gemini=0.0)
        self.stop(CLAUDE, "claude-example", capacity=True)
        self.queue("And then this", CLAUDE)
        self.send_now(CLAUDE)
        self.pass_time(30, every=5)
        self.assertEqual(len(self.words_sent(CLAUDE)), 1, "the recovery, at once")
        self.assertNotIn("And then this", self.words_sent(CLAUDE))
        self.finish(CLAUDE)
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(CLAUDE)[1:], ["And then this"])

    def test_a_retry_at_capacity_goes_before_the_message(self):
        self.build("capacity_retry", CAP, gemini=0.0, claude=1.0)
        self.stop(CLAUDE, "claude-example", capacity=True)
        self.queue("And then this", CLAUDE)
        self.pass_time(300)
        self.assertEqual(len(self.words_sent(CLAUDE)), 1)
        self.assertNotIn("And then this", self.words_sent(CLAUDE))
        self.finish(CLAUDE)
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(CLAUDE)[1:], ["And then this"])

    def test_the_wake_for_a_reset_stays_set_while_a_message_waits_behind_it(self):
        self.build("wake_for_reset", CAP, gemini=0.0, claude=1.0)
        due = self.timer.due
        self.assertIsNotNone(due)
        self.queue("After the limit", GEMINI)
        self.idle()
        self.queue("Elsewhere")
        self.pass_time(300)
        self.assertEqual((self.words_sent(), self.timer.due, self.set_for()), (["Elsewhere"], due, [due]))

    def test_a_chosen_task_with_a_message_still_to_go_is_waited_for(self):
        self.build("power_after_tasks", CAP, gemini=0.0, claude=1.0)
        self.stop(CLAUDE, "claude-example", capacity=True)
        self.choose_tasks(CLAUDE)
        self.queue("And then this", CLAUDE)
        self.pass_time(HOUR)
        self.finish(CLAUDE)
        self.assertEqual(self.words_sent(CLAUDE)[1:], [], "its pace holds it a little longer")
        self.assertEqual(self.stand(), "running", "the message is still to go")
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(CLAUDE)[1:], ["And then this"])

    def test_a_message_still_to_go_in_another_conversation_is_waited_for(self):
        """The power action says that nothing else waits: the person's own message elsewhere does."""
        self.build("power_after_tasks", CAP, gemini=0.0, claude=1.0)
        self.stop(CLAUDE, "claude-example", capacity=True)
        self.choose_tasks(CLAUDE)
        self.pass_time(HOUR)
        self.finish(CLAUDE)
        self.assertEqual(self.stand(), "met")
        self.idle()
        self.queue("One")
        self.queue("Two")
        self.assertEqual(self.stand(), "running", "the first is still to go")
        self.pass_time(120)
        self.assertEqual(self.words_sent(OTHER), ["One"])
        self.finish(OTHER)
        self.assertEqual(self.stand(), "running", "the second waits for its pace")
        self.pass_time(HOUR)
        self.assertEqual(self.words_sent(OTHER), ["One", "Two"])
        self.finish(OTHER)
        self.assertEqual(self.stand(), "met")

    def test_send_now_does_not_wait_for_the_pace_a_message_set(self):
        self.build("send_now", "usage_meter", CAP, gemini=0.0, claude=1.0)
        self.idle()
        self.queue("Mine")
        self.pass_time(120)
        self.assertEqual(self.words_sent(OTHER), ["Mine"])
        self.reads(claude=1.0, gemini=0.0)
        self.cut(OTHER, capacity=True)
        self.assertEqual(len(self.words_sent(OTHER)), 1)
        self.send_now(OTHER)
        self.pass_time(60, every=5)
        self.assertEqual(len(self.words_sent(OTHER)), 2, "minutes after the message, as asked")

    def test_a_message_for_a_later_day_holds_no_power_action(self):
        self.build("power_after_tasks", CAP, gemini=0.0, claude=1.0)
        self.stop(CLAUDE, "claude-example", capacity=True)
        self.choose_tasks(CLAUDE)
        self.queue("Tomorrow", CLAUDE, trigger="at_time", at=self.now[0] + DAY)
        self.pass_time(HOUR)
        self.finish(CLAUDE)
        self.assertEqual(self.stand(), "met")


if __name__ == "__main__":
    unittest.main()
