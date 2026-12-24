"""The capability registry, the standards a capability departs from, and its statement.

Run from the repository root:

    PYTHONPATH=src python -m unittest discover -s advanced/tests
"""
from __future__ import annotations

import importlib.util
import inspect
import json
from pathlib import Path
import re
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

import advancedcase as ac  # noqa: E402
import languages  # noqa: E402
from antigravity_auto_resume import l10n  # noqa: E402
from antigravity_auto_resume.domain.plug import Point  # noqa: E402
from antigravity_auto_resume_advanced import measured, standards, statement
from advanced.tests import legacyregistry as registry
from antigravity_auto_resume_advanced.registry import (CAPABILITY_POINTS, Ceilings, Registry,  # noqa: E402
                                                 RegistryError, problems)
from antigravity_auto_resume_advanced.vocabulary import ArmingWarning, CapabilityKind, Field, Measurement, OptionKey, Verdict  # noqa: E402

# The standards file, public in the repository: each rule a line `**A1** <sentence>`, under its
# family's heading `## A. <title>`, then the line that says how it is held and which tests hold it.
# Any capital letter, and whatever follows the bold id: a family added to the file (`## L.`, `**L1**`)
# or a rule written `**A31**: ...` is still found, and fails against FAMILIES until it follows.
STANDARDS_FILE = ac.ROOT / standards.BASIS
RULE_LINE = re.compile(r"(?m)^\*\*(0\.\d+|[A-Z]\d+)\*\*")
FAMILY_HEADING = re.compile(r"(?m)^## (0|[A-Z])\. ")
# The line under a rule: its strength in italics, then the tests that hold it, if any.
HELD_LINE = re.compile(r"^\*([^*\n]+)\*(?:: (.+))?$")
TEST_NAME = re.compile(r"`([^`]+\.py)`")
# B4: all the standard edition asks of the app server - initialize (with initialized),
# account/rateLimits/read and thread/queue/delete.
B4_METHODS = frozenset({"initialize", "initialized", "account/rateLimits/read", "thread/queue/delete"})
# The app-server methods this edition may call beyond those, each a read or a change of Codex's
# state; B3 lets Codex's state change only through `codex queue`, thread/queue/delete and the
# plugin command. A method in neither set is a decision this table has to make first.
READS = frozenset({"thread/loaded/list", "thread/queue/list", "thread/goal/get"})
CHANGES = frozenset({"thread/queue/add", "thread/goal/set",
                     # v0.6.14: a reset credit spent changes the account's state (engine/credits.py).
                     "account/rateLimitResetCredit/consume",
                     # v0.6.16-beta.4: a turn run here - a conversation loaded, a turn started and interrupted, and
                     # the conversation let go (codex/headless.py).
                     "thread/resume", "turn/start", "turn/interrupt", "thread/unsubscribe",
                     # and a conversation compacted (engine/compact.py), and a turn on Codex's default model, the
                     # conversation's own put back after it (engine/fallback.py).
                     "thread/compact/start", "thread/settings/update"})
# v0.6.16-beta.4: Codex's models listed (engine/fallback.py).
READS = READS | {"model/list"}
# v0.6.20: whether an account is signed in (window_anchor's look before it starts a window; MA's read) and which one
# (account_switch, codex/account.py) - read, never changed: a sign-in is Codex's own CLI.
READS = READS | {"account/read"}
# v0.6.16-beta.4: the capabilities that change Codex's state through the Codex app's IPC pipe (codex/ipc.py) - and,
# v0.6.20, through a `codex exec` of their own: window_anchor starts the account's 5-hour window, as a reset credit spent
# changes the account's state (engine/anchor.py); and the steer (thread-follower-steer-turn), which adds to a running turn.
IPC_CHANGES = frozenset({"usage_pause", "window_anchor", "steer_send",
                         # v0.6.22 final: Switch to this account on its card writes Codex's sign-in file (codex/swap.py).
                         "account_switch"})


def standards_text(rule) -> str:
    """The sentence of one rule in the standards file: the line that starts with its bold id."""
    for line in STANDARDS_FILE.read_text(encoding="utf-8").splitlines():
        if line.startswith(f"**{rule}** "):
            return line
    raise AssertionError(f"{rule} is not in the standards file")


# v0.6.19: the capabilities of registry.WAITING whose statement was written before their measurement passed
# (open_to_send, MOPEN): their names and statements are in every catalog, waiting or offered. MOPEN passed on
# codex-cli 0.165.0-alpha.1.2 (2026-10-29), so open_to_send is offered - and already in registry.DEFINITIONS + this.
# v0.6.20: and Continue inside the turn (stop_hook_continuation, MHK, M4 and M4B), still waiting.
# v0.6.22: Codex's own retry settings on MB2, still waiting (MB2 failed, 2026-11-06), and the automatic account switch on
# MPROFILE and MSWAP, offered since both passed (2026-11-06).
STATED_WAITING = (registry.OPEN_TO_SEND, registry.STOP_HOOK, registry.CODEX_RETRY_SETTINGS,
                  registry.ACCOUNT_AUTO_SWITCH) + registry.INSTALLED_ONLY    # v0.6.23: offered only on an installation

# And this port's own, which the original's list does not name.
PORTS_OWN = (registry.POOL_SWITCH,)


class ShippedTests(unittest.TestCase):
    SHIPPED = ("start_with_codex",
               # v0.6.19: the watcher started again after it stopped unexpectedly, beside what starts it.
               "crash_restart",
               "goal_continuation", "queue_for_open",
               # v0.6.16-beta.4: a full conversation compacted, then continued; a conversation nothing holds, run here
               # while Codex is closed.
               "compact_continue", "model_fallback", "headless_run", "other_sessions", "marker_free_continuation", "capacity_retry",
               "structured_rules", "unknown_failure_budget", "codex_gave_up", "sign_in_retry", "reset_credit",
               "reset_message", "early_reset", "once_more_when_unsure", "send_now", "parallel_dispatch",
               "prompt_queue", "empty_response", "subagent_parent", "keep_going",
               # v0.6.16-beta.3 (issue #29): the usage meter, and the wrap-up and the pause that require it.
               "usage_meter", "usage_wrap_up", "usage_pause",
               # and the widening to every conversation but Codex's own (P19).
               "every_conversation",
               # v0.6.16-beta.4: how a turn run here starts.
               "silent_continuation",
               # v0.6.19: chat with a conversation in the Dashboard.
               "codex_chat",
               # v0.6.18: the weekly update check; and Open Codex on a notice, an action, before the other two.
               "idle_update_check",
               # v0.6.20: the usage and token analytics; starting the 5-hour window early, before the wake timer, which
               # stays last at P8.
               "usage_analytics", "window_anchor",
               # v0.6.19: the wake timer, last at P8, so it reads the due times the others' errands just kept.
               # v0.6.20: the courier's two - push notices and the status feed - and switching the Codex account, before the
               # wake timer.
               "push_notices", "status_feed", "account_switch",
               # v0.6.20 (#50): steering the running turn, at P8 before the wake timer.
               "steer_send",
               # v0.6.22: this PC's status in a folder the person syncs, and the other PCs'.
               "fleet_view",
               # v0.6.20 (Discussion #57): the power action after tasks a person picked, the one answer at P21.
               "power_after_tasks",
               # v0.6.22: the resident courier, before the wake timer.
               "local_api", "telegram_remote",
               "wake_for_reset",
               # v0.6.22: what widens the loopback API: actions, before the other three.
               "local_api_actions", "local_api_lan", "telegram_continue",
               "open_codex_button",
               "long_reset_message", "compat_report")

    # v0.6.20: open_to_send passed its measurement (MOPEN, codex-cli 0.165.0-alpha.1.2, 2026-10-29) and is offered whole,
    # after the 41 of DEFINITIONS (registry.offered): 42 in the registry this edition runs. v0.6.20: power_after_tasks
    # joins DEFINITIONS - 42 of them, 43 in the registry. v0.6.22: the automatic account switch passed both its
    # measurements (MPROFILE and MSWAP, codex-cli 0.166.0-alpha.6, 2026-11-06) and is offered after it: 44.
    # v0.6.22 (beta.2): five remote capabilities and fleet_view join DEFINITIONS - 48 of them, 50 in the registry.
    OFFERED = ("open_to_send", "account_auto_switch")
    # This port's own, last in the registry the page tests draw (legacyregistry.REGISTRY).
    PORT = ("pool_switch",)

    def test_the_registry_this_edition_ships_is_its_capabilities_in_their_order(self):
        self.assertEqual([d.id for d in registry.DEFINITIONS], list(self.SHIPPED))
        self.assertEqual(len(registry.DEFINITIONS), 48)
        self.assertEqual(len(registry.REGISTRY), len(self.SHIPPED) + len(self.OFFERED) + len(self.PORT))
        self.assertEqual(len(registry.REGISTRY), 51)
        self.assertEqual(registry.REGISTRY.ids, self.SHIPPED + self.OFFERED + self.PORT)
        self.assertEqual([definition.id for definition in registry.offered(measured.MEASURED)], list(self.OFFERED))
        # The compatibility report is an action, last: it answers at no point, so it is in no list below.
        self.assertEqual([d.id for d in registry.DEFINITIONS if d.kind == CapabilityKind.ACTION],
                         ["local_api_actions", "local_api_lan", "telegram_continue", "open_codex_button", "long_reset_message", "compat_report"])
        # Start-with-Codex answers at P9 alone - it starts the watcher, it does not send; the goal
        # continuation at P16, P3 and P5 - the route, the hold while a goal carries a conversation on,
        # and the channel where M2b passed; the marker-free continuation at P5 and P15, the channel
        # and the way it carries the words. At P5 the goal continuation comes first, so where both
        # are on and the goal applies its channel carries the send. Those that take failures up (v0.6.14)
        # answer at P17 and again at P3, in the order that is precedence where two would answer.
        answering = {Point.START_ROUTE: ("start_with_codex",),
                     # v0.6.19: the launcher's two questions about the watcher.
                     Point.SUPERVISION: ("crash_restart",),
                     # v0.6.22: the automatic account switch, offered after the rest (MPROFILE and MSWAP passed), last.
                     Point.SCHEDULE: ("reset_credit", "early_reset", "once_more_when_unsure", "send_now",
                                      "account_auto_switch"),
                     Point.TICK: ("compact_continue", "model_fallback", "headless_run", "reset_credit", "reset_message", "empty_response", "subagent_parent",
                                  "keep_going", "usage_meter", "usage_wrap_up", "usage_pause", "idle_update_check",
                                  "usage_analytics", "window_anchor", "push_notices", "status_feed", "account_switch",
                                  # v0.6.20 (#50): the steer, before the wake timer.
                                  "steer_send",
                                  # v0.6.22: this PC's status in the folder a person syncs.
                                  "fleet_view",
                                  # v0.6.22: the resident courier, before the wake timer.
                                  "local_api", "telegram_remote",
                                  "wake_for_reset",
                                  # v0.6.20: offered after the rest, so it answers last (registry.offered).
                                  "open_to_send",
                                  # v0.6.22: offered after open_to_send (registry.WAITING's order).
                                  "account_auto_switch", "pool_switch"),
                     # The model a continuation goes on with.
                     Point.MODEL: ("pool_switch",),
                     # v0.6.20: a notice core raised, told to the courier's push notices.
                     Point.NOTICE: ("push_notices",),
                     # v0.6.20: how the tasks a person picked stand, for the power action.
                     Point.POWER: ("power_after_tasks",),
                     # v0.6.22: while paused, the residents that send nothing to Codex (the owner's word of 2026-11-06).
                     Point.RESIDENT: ("local_api", "telegram_remote"),
                     Point.RECORDS: ("reset_message", "prompt_queue", "empty_response", "subagent_parent",
                                     "keep_going", "usage_wrap_up", "codex_chat"),
                     # v0.6.15-beta: the lines a parent's continuation is given of its subagents' stops (5a).
                     Point.TEXT: ("subagent_parent",),
                     Point.UNLOADED: ("goal_continuation", "queue_for_open", "compact_continue", "model_fallback",
                                      "headless_run", "other_sessions"),
                     Point.SESSIONS: ("other_sessions",),
                     Point.GATES: ("goal_continuation", "compact_continue", "capacity_retry", "structured_rules",
                                   "unknown_failure_budget", "codex_gave_up", "sign_in_retry", "reset_message",
                                   "early_reset", "usage_pause"),
                     Point.ADMISSION: ("compact_continue", "capacity_retry", "structured_rules", "unknown_failure_budget",
                                       "codex_gave_up", "sign_in_retry"),
                     # v0.6.19: and the chat, for its own messages alone (engine/chat.py).
                     # v0.6.20 (#50 item 1): prompt_queue's own channel for a message with pictures, at P5 and P15.
                     Point.SENDER: ("goal_continuation", "marker_free_continuation", "prompt_queue", "codex_chat"),
                     Point.DELIVERY: ("marker_free_continuation", "prompt_queue", "silent_continuation", "codex_chat"),
                     # v0.6.15-beta: several sends waiting for their receipts at once.
                     Point.CONCURRENCY: ("parallel_dispatch",),
                     # v0.6.16-beta.3: which conversations core takes up.
                     Point.ELIGIBILITY: ("every_conversation",)}
        for point in Point:
            self.assertEqual(tuple(d.id for d in registry.REGISTRY.at(point)), answering.get(point, ()))

    # The order a person reads them in (the owner's, 2026-10-10, approved again in full on 2026-10-31): the compatibility
    # report first, then 1) what gets work going again after a usage limit with no hands, 2) what saves the person work,
    # 3) the other common failures, 4) rare cases and expert settings.
    SHOWN = ("compat_report",
             # 1)
             "start_with_codex", "crash_restart", "wake_for_reset", "every_conversation", "queue_for_open", "headless_run",
             "other_sessions", "marker_free_continuation", "reset_credit", "early_reset", "pool_switch", "account_auto_switch", "window_anchor",
             "parallel_dispatch",
             # 2) (open_to_send is hidden until MOPEN passes)
             "reset_message", "long_reset_message", "keep_going", "prompt_queue", "usage_meter", "usage_wrap_up", "usage_pause",
             "push_notices", "telegram_remote", "telegram_continue", "send_now", "open_to_send", "open_codex_button", "codex_chat", "steer_send", "usage_analytics",
             "power_after_tasks",
             # 3)
             "empty_response", "once_more_when_unsure", "capacity_retry", "model_fallback", "compact_continue", "codex_gave_up",
             "goal_continuation", "subagent_parent", "sign_in_retry", "unknown_failure_budget",
             # 4) (stop_hook_continuation is hidden until MHK, M4 and M4B pass)
             "silent_continuation", "stop_hook_continuation", "status_feed", "account_switch", "idle_update_check",
             "fleet_view", "structured_rules",
             # 2026-11-05 (v0.6.22): what a person's own scripts and browser may read and do.
             "local_api", "local_api_actions", "local_api_lan")

    def test_the_shown_order_names_every_capability_of_the_registry_exactly_once(self):
        order, ids = registry.SHOWN_ORDER, registry.REGISTRY.ids
        twice = sorted({capability for capability in order if order.count(capability) > 1})
        self.assertEqual(twice, [], "named more than once in SHOWN_ORDER: %s" % twice)
        missing = sorted(set(ids) - set(order))
        self.assertEqual(missing, [], "in the registry but not in SHOWN_ORDER: %s" % missing)
        # v0.6.19: one waiting in WAITING (hidden until its measurement passes) may hold the place it takes once offered.
        waiting = {definition.id for definition, _measurement in registry.WAITING}
        unknown = sorted(set(order) - set(ids) - waiting)
        self.assertEqual(unknown, [], "in SHOWN_ORDER but not in the registry: %s" % unknown)

    def test_the_capabilities_are_shown_in_the_owner_s_order_and_answer_in_the_registry_s(self):
        self.assertEqual(registry.SHOWN_ORDER, self.SHOWN)
        self.assertEqual(tuple(d.id for d in registry.shown(registry.REGISTRY)),
                         tuple(capability for capability in self.SHOWN if capability in registry.REGISTRY.ids))
        # Presentation only: the registry itself, which decides who answers first, keeps its own order.
        self.assertEqual(registry.REGISTRY.ids, self.SHIPPED + self.OFFERED + self.PORT)
        # A registry of some of them (one a test makes) shows those in the owner's order too.
        made = [registry.REGISTRY.get(capability) for capability in ("structured_rules", "compat_report")]
        self.assertEqual([d.id for d in registry.shown(made)], ["compat_report", "structured_rules"])

    def test_every_shipped_capability_keeps_every_rule_and_has_a_complete_statement(self):
        """The shipped definitions - not a test's own - each pass the registry's rules and have a
        statement in every language (owner rule: ar/he ship held, so the key is present too)."""
        for definition in registry.DEFINITIONS:
            with self.subTest(definition.id):
                self.assertEqual(problems(definition), [])
                self.assertEqual(statement.CATALOGS.missing(definition), [])
                self.assertTrue(set(definition.departs_from) <= set(standards.DECLARABLE))

    def test_a_capability_whose_session_asks_the_app_server_more_departs_from_b4_and_b3(self):
        """What a capability's own session may call (codex/protocol.CAPABILITY_METHODS) is part of
        what it departs from: a method beyond B4's is B4, and one that changes Codex's state is B3
        as well. The marker-free continuation's thread/queue/add is both, as the goal
        continuation's is - its statement named A2 and A4 alone at revision 1."""
        from antigravity_auto_resume_advanced.codex import protocol
        for definition in registry.DEFINITIONS:
            with self.subTest(definition.id):
                beyond = protocol.methods_for_capability(definition.id) - B4_METHODS
                self.assertLessEqual(beyond, READS | CHANGES, "a method this table has not placed")
                self.assertEqual("B4" in definition.departs_from, bool(beyond))
                # v0.6.16-beta.4: the forced stop changes Codex's state through the app's own IPC channel (codex/ipc.py),
                # not a session of its own - B3 all the same.
                self.assertEqual("B3" in definition.departs_from, bool(beyond & CHANGES) or definition.id in IPC_CHANGES)

    def test_every_statement_names_every_standard_it_departs_from_in_every_language(self):
        for definition in registry.DEFINITIONS:
            for locale in l10n.LOCALES:
                with self.subTest(definition.id, locale=locale):
                    text = statement.CATALOGS.own(locale)[statement.key(definition.id, Field.DEPARTS)]
                    # Where the product offers its own definition of it, the statement is that one's.
                    for standard in (registry.offered_registry().get(definition.id) or definition).departs_from:
                        self.assertRegex(text, r"(?<![\w.])%s(?![\w.])" % re.escape(standard))

    def test_the_reset_credit_departs_and_rests_on_what_the_design_says(self):
        """v0.6.14 (the owner, 2026-10-05): A12, B3 and B4 (account/rateLimitResetCredit/consume changes the
        account), B10 (the count and the soonest expiry kept), C4 and C9; usage_probe, and MU, MN and MR; at P8 and
        P7, before early_reset; three a conversation and a dozen a day of the early looks it causes; and its session
        reads usage as core does and spends - nothing else."""
        from antigravity_auto_resume_advanced.codex import protocol
        credit = registry.REGISTRY.get("reset_credit")
        self.assertEqual(credit.departs_from, ("A12", "B3", "B4", "B10", "C4", "C9"))
        self.assertEqual((credit.compat, credit.revision, credit.kind), ("usage_probe", 1, CapabilityKind.ROUTE))
        # v0.6.20: MR only decides asking first, so it narrows and never trips (test_advanced_narrowing_parts).
        self.assertEqual((credit.measurements, credit.narrowed_by), ((Measurement.MU, Measurement.MN), (Measurement.MR,)))
        self.assertEqual(credit.points, frozenset({Point.TICK, Point.SCHEDULE}))
        self.assertEqual((credit.ceilings.per_day, credit.ceilings.per_conversation), (24, 5))
        self.assertEqual(credit.codes, ("hit", "spent", "nothing", "no_credit", "asked", "lapsed", "unknown", "gap",
                                        "gone"))
        ids = registry.REGISTRY.ids
        self.assertLess(ids.index("reset_credit"), ids.index("early_reset"))
        self.assertEqual(protocol.methods_for_capability("reset_credit"),
                         frozenset({"initialize", "initialized", "account/rateLimits/read",
                                    "account/rateLimitResetCredit/consume"}))

    def test_the_reset_message_departs_and_rests_on_what_the_owner_and_the_review_say(self):
        """v0.6.14 (the owner, 2026-10-06 and 2026-10-08): A26, C4, C9 and D2 as the design named them, and A8, A17,
        H4 and H6, which the review found it departs from as well; A27 kept - 2,000 characters - and departed from
        only by Longer reset messages, a separate action naming it; H5 kept: a conversation switched off cancels it.
        Its session reads usage as core does, so it names no B4."""
        from antigravity_auto_resume_advanced.codex import protocol
        message = registry.REGISTRY.get("reset_message")
        self.assertEqual(message.departs_from, ("A8", "A17", "A26", "C4", "C9", "D2", "H4", "H6"))
        self.assertNotIn("A27", message.departs_from)
        self.assertNotIn("H5", message.departs_from)
        self.assertEqual((message.compat, message.measurements), ("exact_thread_recovery", (Measurement.MU,)))
        self.assertEqual(message.points, frozenset({Point.TICK, Point.RECORDS, Point.GATES}))
        self.assertEqual((message.ceilings.per_day, message.ceilings.per_conversation), (20, 4))
        self.assertEqual(protocol.methods_for_capability("reset_message") - {"initialize", "initialized"},
                         {"account/rateLimits/read"})
        longer = registry.REGISTRY.get("long_reset_message")
        self.assertEqual((longer.kind, longer.departs_from, longer.points, longer.ceilings),
                         (CapabilityKind.ACTION, ("A27",), frozenset(), None))

    def test_the_marker_free_continuation_departs_and_rests_on_what_the_owner_asked(self):
        """A2 and A4 as the owner named them, and B3 and B4 for the thread/queue/add its session
        makes; revision 2, since revision 1's statement named the first two alone."""
        mfc = registry.REGISTRY.get("marker_free_continuation")
        self.assertEqual(mfc.departs_from, ("A2", "A4", "B3", "B4"))
        self.assertEqual(mfc.revision, 2)
        self.assertEqual(mfc.compat, "recovery_turn_tracking")
        self.assertEqual(mfc.measurements, (Measurement.M7,))
        self.assertEqual(mfc.points, frozenset({Point.SENDER, Point.DELIVERY}))
        self.assertEqual(mfc.ceilings.per_conversation, registry.CORE_DAILY_CAP)

    def test_the_goal_continuation_departs_and_rests_on_what_the_owner_asked(self):
        """0.5 (goal-state manipulation), A2 (one channel), A11 (nothing for a conversation the app
        does not hold), B3 (Codex's state changes only through the queue) and B4 (the app server's
        three methods) - and (v0.6.22, issue #59) A20 and H2: a continuation at a reset the watcher
        verified is not held to core's five a conversation; it stands on loaded_state_detection, which has local checks and decides its
        route - core's own goal_continuation entry has none and stays unsupported (G12) - and its
        route on M2."""
        goal = registry.REGISTRY.get("goal_continuation")
        self.assertEqual(goal.departs_from, ("0.5", "A2", "A11", "A20", "B3", "B4", "H2"))
        self.assertEqual(goal.compat, "loaded_state_detection")
        from antigravity_auto_resume_advanced.codex.legacy.compat.model import CAPABILITIES
        self.assertTrue(CAPABILITIES[goal.compat][0], "a compatibility capability with local checks")
        self.assertEqual(CAPABILITIES["goal_continuation"], ((), "unsupported"),
                         "core's own entry is the standard edition's, untouched")
        self.assertEqual(goal.measurements, (Measurement.M2,))
        self.assertEqual(goal.points, frozenset({Point.UNLOADED, Point.GATES, Point.SENDER}))
        self.assertLessEqual(goal.ceilings.per_conversation, registry.CORE_DAILY_CAP)

    def test_the_capacity_retries_depart_and_rest_on_what_the_design_says(self):
        """A20 (five a conversation a day, fifteen minutes apart), A21 (the budgets), A22 (waits only
        from the retry timing), B9 (it reads Codex's code) and H2 (nothing can move an engine constant -
        revision 2 names it); 96 a day in one conversation - core's capacity day, which only the A20
        departure allows - and one to 24 hours, two by default."""
        from antigravity_auto_resume_advanced.vocabulary import OptionKey
        cap = registry.REGISTRY.get("capacity_retry")
        self.assertEqual(cap.departs_from, ("A20", "A21", "A22", "B9", "H2"))
        self.assertEqual((cap.compat, cap.measurements, cap.revision), ("transient_classification", (), 2))
        self.assertEqual(cap.points, frozenset({Point.ADMISSION, Point.GATES}))
        self.assertEqual((cap.ceilings.per_day, cap.ceilings.per_conversation), (96, 96))
        from antigravity_auto_resume import ladder
        self.assertEqual(cap.ceilings.per_conversation, ladder.CAPACITY_PER_DAY)
        option = cap.option(OptionKey.CEILING_HOURS)
        self.assertEqual((option.choices, option.default), ((1, 2, 3, 4, 6, 8, 12, 24), 2))
        self.assertEqual(max(option.choices) * 3600, ladder.CAPACITY_MAX_SECONDS)
        self.assertEqual((cap.rules_editor, cap.samples, cap.codes), (False, False, ()))

    def test_the_rules_depart_and_rest_on_what_the_design_says(self):
        """0.5, A13, A14 (an unknown failure is never retried), A26 (continuation text only for a
        recovered kind), B9 (it reads Codex's code) and H2 (no setting retries an unknown failure, and
        a rule is a person's setting - revision 2 names it); five a conversation, 48 a day; the
        one capability whose rules the Dashboard edits, counting its hits as `matched`."""
        rules = registry.REGISTRY.get("structured_rules")
        self.assertEqual(rules.departs_from, ("0.5", "A13", "A14", "A26", "B9", "H2"))
        self.assertEqual((rules.compat, rules.measurements, rules.revision), ("transient_classification", (), 2))
        self.assertEqual(rules.points, frozenset({Point.ADMISSION, Point.GATES}))
        self.assertEqual((rules.ceilings.per_day, rules.ceilings.per_conversation), (48, 5))
        self.assertEqual((rules.rules_editor, rules.samples, rules.codes, rules.options), (True, False, ("matched",), ()))
        self.assertEqual([definition.id for definition in registry.DEFINITIONS if definition.rules_editor],
                         ["structured_rules"])

    def test_the_unknown_failure_budget_departs_and_rests_on_what_the_design_says(self):
        """As the rules, H2 among them, and D2 too - a sample keeps a code Codex chose; five a
        conversation, 24 a day; one to five tries a task, one by default; the one capability that
        samples. Revision 2 names H2."""
        from antigravity_auto_resume_advanced.vocabulary import OptionKey
        unknown = registry.REGISTRY.get("unknown_failure_budget")
        self.assertEqual(unknown.departs_from, ("0.5", "A13", "A14", "A26", "B9", "D2", "H2"))
        self.assertEqual((unknown.compat, unknown.measurements, unknown.revision), ("transient_classification", (), 2))
        self.assertEqual(unknown.points, frozenset({Point.ADMISSION, Point.GATES}))
        self.assertEqual((unknown.ceilings.per_day, unknown.ceilings.per_conversation), (24, 5))
        option = unknown.option(OptionKey.ATTEMPTS)
        self.assertEqual((option.choices, option.default), ((1, 2, 3, 4, 5), 1))
        self.assertEqual((unknown.rules_editor, unknown.samples, unknown.codes), (False, True, ("sampled",)))
        self.assertEqual([definition.id for definition in registry.DEFINITIONS if definition.samples],
                         ["unknown_failure_budget"])
        ids = registry.REGISTRY.ids
        self.assertLess(ids.index("structured_rules"), ids.index("unknown_failure_budget"), "rules come first")

    def test_the_retries_when_codex_gave_up_depart_and_rest_on_what_the_design_says(self):
        """A14 (Codex giving up without a 429 is never retried), A26 and B9; four a conversation, 24 a
        day; no choice, no rules, no samples."""
        gave_up = registry.REGISTRY.get("codex_gave_up")
        self.assertEqual(gave_up.departs_from, ("A14", "A26", "B9"))
        self.assertEqual((gave_up.compat, gave_up.measurements, gave_up.revision), ("transient_classification", (), 1))
        self.assertEqual(gave_up.points, frozenset({Point.ADMISSION, Point.GATES}))
        self.assertEqual((gave_up.ceilings.per_day, gave_up.ceilings.per_conversation), (24, 4))
        self.assertEqual((gave_up.options, gave_up.rules_editor, gave_up.samples, gave_up.codes), ((), False, False, ()))

    def test_the_sign_in_retry_departs_and_rests_on_what_the_design_says(self):
        """0.5 (sign-in failures are never retried), A14 (401 and 403) and A26; the usage read is its
        proof, so it stands on usage_probe; two a conversation and four a day; no choice, no rules, no
        samples, and no app-server method of its own."""
        sign_in = registry.REGISTRY.get("sign_in_retry")
        self.assertEqual(sign_in.departs_from, ("0.5", "A14", "A26"))
        self.assertEqual((sign_in.compat, sign_in.measurements, sign_in.revision), ("usage_probe", (), 1))
        self.assertEqual(sign_in.points, frozenset({Point.ADMISSION, Point.GATES}))
        self.assertEqual((sign_in.ceilings.per_day, sign_in.ceilings.per_conversation), (4, 2))
        self.assertEqual((sign_in.options, sign_in.rules_editor, sign_in.samples, sign_in.codes), ((), False, False, ()))

    def test_the_early_reset_departs_and_rests_on_what_the_design_says(self):
        """A12 (never before the real reset time) and C9 (usage read only when a recovery is due); the
        usage read is what it asks, so it stands on usage_probe; five a conversation, 24 a day; its
        two words; no choice, no rules, no samples, and no app-server method of its own."""
        early = registry.REGISTRY.get("early_reset")
        self.assertEqual(early.departs_from, ("A12", "C9"))
        self.assertEqual((early.compat, early.measurements, early.revision), ("usage_probe", (), 1))
        self.assertEqual(early.points, frozenset({Point.SCHEDULE, Point.GATES}))
        self.assertEqual((early.ceilings.per_day, early.ceilings.per_conversation), (24, 5))
        self.assertEqual((early.options, early.rules_editor, early.samples, early.codes),
                         ((), False, False, ("probed", "lifted")))

    def test_a_capability_that_moves_an_engine_constant_departs_from_h2(self):
        """H2: no setting moves an engine constant, and A20's caps are engine constants (the standards
        file says so). A capability that departs from A20 lets a person's choice move them, so it names
        H2 as well: the capacity retries, Send now, (v0.6.19) the chat and (v0.6.20) the steer, paced on their own,
        and (v0.6.22, issue #59) the goal continuation at a verified reset, which turning it on lets past the five."""
        self.assertIn("engine constants", standards_text("A20"))
        self.assertIn("move an engine constant", standards_text("H2"))
        moving = [definition.id for definition in registry.DEFINITIONS if "A20" in definition.departs_from]
        self.assertEqual(moving, ["goal_continuation", "capacity_retry", "send_now", "codex_chat", "steer_send"])
        for definition in registry.DEFINITIONS:
            if "A20" in definition.departs_from:
                with self.subTest(definition.id):
                    self.assertIn("H2", definition.departs_from)

    def test_a_capability_that_retries_an_unknown_failure_departs_from_h2(self):
        """H2: no setting retries an unknown failure. Every capability that answers at P17 is asked about
        a failure nothing classified (failures.UNKNOWN), with a rule written for its code: one that takes
        it up - the rules and the unknown-failure budget - names H2. Codex giving up and a sign-in failure
        are kinds core names (terminal_failure, terminal_auth), not unknown ones, and are not asked."""
        from antigravity_auto_resume import failures
        from antigravity_auto_resume.domain.plug import DEFER

        class Scoped:
            def rules(self):
                return [{"rule_id": 1, "tag": "unheardOf", "status_from": None, "status_to": None,
                         "category": "timeout", "known": False}]

            def options(self):
                return {}

        failure = {"category": failures.UNKNOWN, "code": "unheardOf", "status": 500, "chain": None}
        taking = []
        for definition in registry.DEFINITIONS:
            if Point.ADMISSION not in definition.points:
                continue
            code = definition.make(None)
            code.bind(Scoped())
            if code.admission(dict(failure)) != DEFER:
                taking.append(definition.id)
        self.assertEqual(taking, ["structured_rules", "unknown_failure_budget"])
        for capability in taking:
            with self.subTest(capability):
                self.assertIn("H2", registry.REGISTRY.get(capability).departs_from)

    def test_the_goal_continuations_risks_say_it_acts_where_the_app_holds_the_conversation_once_m2b_passed(self):
        """While M2b's recorded verdict is a pass (measured.py), engine/goal.py's P5 acts on a conversation the app
        holds, so no language may still say it acts only on one the app does not have open: every one names M2b in
        its risks, at revision 2. v0.6.22 (issue #59) names A20 and H2 beside them at revision 2 still - the owner's
        word of 2026-11-07: one who turned it on keeps it on and reads the changed statement on its card, as for the
        raised ceilings."""
        from antigravity_auto_resume_advanced import measured
        self.assertEqual(measured.MEASURED[Measurement.M2B][0], Verdict.PASS)
        goal = registry.REGISTRY.get("goal_continuation")
        self.assertEqual(goal.revision, 2)
        for locale in l10n.LOCALES:
            with self.subTest(locale):
                risks = statement.CATALOGS.own(locale)[statement.key(goal.id, Field.RISKS)]
                self.assertIn("M2b", risks)
                self.assertNotIn("that is why it acts only on a conversation the app does not have open.", risks)

    def test_once_more_when_unsure_departs_and_rests_on_what_the_design_says(self):
        """0.2 (never again when the first may have been delivered), A6 (an uncertain delivery is never
        resent), E2 (better to miss a resume than resume twice) and H2 (nothing can resend an uncertain
        submission); it stands on recovery_turn_tracking, the tables its proof reads; four a conversation,
        twelve a day; the one capability that resends, at P7 alone, with no choice, rules or samples."""
        once = registry.REGISTRY.get("once_more_when_unsure")
        self.assertEqual(once.departs_from, ("0.2", "A6", "E2", "H2"))
        self.assertEqual((once.compat, once.measurements, once.revision), ("recovery_turn_tracking", (), 1))
        self.assertEqual(once.points, frozenset({Point.SCHEDULE}))
        self.assertEqual((once.ceilings.per_day, once.ceilings.per_conversation), (12, 4))
        self.assertEqual((once.options, once.rules_editor, once.samples, once.codes), ((), False, False, ()))
        self.assertEqual([definition.id for definition in registry.DEFINITIONS if definition.resends],
                         ["once_more_when_unsure"])
        self.assertIs(registry.ONCE_MORE, once)

    def test_queue_for_open_departs_and_rests_on_what_the_design_says(self):
        """A11 (nothing is queued on the off chance); it stands on loaded_state_detection, what decides that a
        conversation is not held, and rests on M1; 24 a day, five a conversation; at P16 alone, its one choice
        the Days, 3 to 7, then 14 and 30."""
        found = registry.REGISTRY.get("queue_for_open")
        self.assertEqual(found.departs_from, ("A11",))
        self.assertEqual((found.compat, found.measurements, found.revision, found.journal_prefix),
                         ("loaded_state_detection", (Measurement.M1,), 1, "qfo"))
        self.assertEqual(found.points, frozenset({Point.UNLOADED}))
        self.assertEqual((found.ceilings.per_day, found.ceilings.per_conversation), (24, 5))
        self.assertEqual([(option.key, option.choices, option.default) for option in found.options],
                         [(OptionKey.DAYS, (3, 4, 5, 6, 7, 14, 30), 3)])
        self.assertIs(registry.QUEUE_FOR_OPEN, found)

    def test_the_prompt_queue_departs_and_rests_on_what_the_design_says(self):
        """A8, A17, A26, A27, C4, D2, H4 and H6 - A20 kept (the owner's answer); exact_thread_recovery and MT; core's
        five a conversation, thirty a day; at P2. And Longer messages is revision 2, naming queued prompts. v0.6.20 (#50
        item 1): a message with pictures goes by its own channel through thread/queue/add with no marker, so it names
        A2, A4, B3 and B4 too and answers at P5 and P15 as well (revision 3)."""
        found = registry.REGISTRY.get("prompt_queue")
        self.assertEqual(found.departs_from, ("A2", "A4", "A8", "A17", "A26", "A27", "B3", "B4", "C4", "D2", "H4",
                                              "H6"))
        self.assertNotIn("A20", found.departs_from)
        # v0.6.20: only the after_turn route rests on MT, so it narrows and never trips (test_advanced_narrowing_parts).
        self.assertEqual((found.compat, found.measurements, found.narrowed_by, found.journal_prefix),
                         ("exact_thread_recovery", (), (Measurement.MT,), "queue"))
        self.assertEqual(found.points, frozenset({Point.RECORDS, Point.SENDER, Point.DELIVERY}))
        self.assertEqual((found.ceilings.per_day, found.ceilings.per_conversation), (60, registry.CORE_DAILY_CAP))
        self.assertEqual(registry.LONG_RESET_MESSAGE.revision, 2)

    def test_keep_going_departs_and_rests_on_what_the_design_says(self):
        """A13, A26 and B9; it stands on outcome_observation and is narrowed by MK; core's five a conversation, 48 a
        day; at P8 and P2."""
        found = registry.REGISTRY.get("keep_going")
        self.assertEqual(found.departs_from, ("A13", "A26", "B9"))
        # v0.6.20: MK only narrows it - read where its part is decided, never a tripwire.
        self.assertEqual((found.compat, found.measurements, found.narrowed_by, found.journal_prefix),
                         ("outcome_observation", (), (Measurement.MK,), "keep"))
        self.assertEqual(found.points, frozenset({Point.TICK, Point.RECORDS}))
        self.assertEqual((found.ceilings.per_day, found.ceilings.per_conversation), (48, registry.CORE_DAILY_CAP))

    def test_the_subagent_recovery_departs_and_rests_on_what_the_design_says(self):
        """0.5, A15 and A26; it stands on thread_eligibility and is narrowed by MS; five a conversation, 24 a day;
        at P4 (5a), P8 and P2 (5b)."""
        found = registry.REGISTRY.get("subagent_parent")
        self.assertEqual(found.departs_from, ("0.5", "A15", "A26"))
        # v0.6.20: MS only narrows it - read where its part is decided, never a tripwire.
        self.assertEqual((found.compat, found.measurements, found.narrowed_by, found.journal_prefix),
                         ("thread_eligibility", (), (Measurement.MS,), "sub"))
        self.assertEqual(found.points, frozenset({Point.TEXT, Point.TICK, Point.RECORDS}))
        self.assertEqual((found.ceilings.per_day, found.ceilings.per_conversation), (24, 5))

    def test_the_empty_response_recovery_departs_and_rests_on_what_the_design_says(self):
        """0.5 (a completed turn is no failure), A13 and A26; it stands on outcome_observation and rests on ME; four a
        conversation, 24 a day; at P8 and P2."""
        found = registry.REGISTRY.get("empty_response")
        self.assertEqual(found.departs_from, ("0.5", "A13", "A26"))
        self.assertEqual((found.compat, found.measurements, found.journal_prefix),
                         ("outcome_observation", (Measurement.ME,), "empty"))
        self.assertEqual(found.points, frozenset({Point.TICK, Point.RECORDS}))
        self.assertEqual((found.ceilings.per_day, found.ceilings.per_conversation), (24, 4))
        self.assertIs(registry.EMPTY_RESPONSE, found)

    def test_send_now_departs_and_rests_on_what_the_design_says(self):
        """A8 (the claim's re-check passes nothing), A20 (fifteen minutes between two continuations), A21 (the attempt
        budget stops a recovery) and H2 (nothing can force a send); it stands on exact_thread_recovery, what every
        send rests on; core's five a conversation, 48 a day; at P7 alone, its one word a person's request."""
        now = registry.REGISTRY.get("send_now")
        self.assertEqual(now.departs_from, ("A8", "A20", "A21", "H2"))
        self.assertEqual((now.compat, now.measurements, now.revision), ("exact_thread_recovery", (), 1))
        self.assertEqual(now.points, frozenset({Point.SCHEDULE}))
        self.assertEqual((now.ceilings.per_day, now.ceilings.per_conversation), (48, registry.CORE_DAILY_CAP))
        self.assertEqual((now.options, now.rules_editor, now.samples, now.codes, now.resends),
                         ((), False, False, ("requested",), False))
        self.assertIs(registry.SEND_NOW, now)

    def test_the_compatibility_report_departs_and_rests_on_what_the_design_says(self):
        """B11 (gh reads the person's GitHub sign-in), C1 and C2 (network work, by delegation, from a second
        shipped file), C3 (GitHub addresses beyond the two lists of releases), C8 (the person's GitHub
        identity), D1 (counts go to the project), E8 (a hung gh is ended), F3 (a file saved where the person
        chooses) and F6 (gh is not a listed process): an action, standing on nothing of Codex's, spending
        nothing, with its statement's every departure named in every language."""
        report = registry.REGISTRY.get("compat_report")
        self.assertEqual(report.departs_from, ("B11", "C1", "C2", "C3", "C8", "D1", "E8", "F3", "F6"))
        self.assertEqual((report.kind, report.points, report.compat, report.ceilings, report.measurements),
                         (CapabilityKind.ACTION, frozenset(), None, None, ()))
        self.assertEqual(report.revision, 1)
        self.assertEqual(report.codes, ("built", "saved", "checked", "sent", "partial", "refused", "lost"))
        english = statement.CATALOGS.own("en")
        self.assertIn("type send", english[statement.key("compat_report", Field.DOES)])
        self.assertIn("K5", english[statement.key("compat_report", Field.DEPARTS)])

    def test_start_with_codex_departs_and_rests_on_what_the_plan_says(self):
        swc = registry.REGISTRY.get("start_with_codex")
        self.assertEqual(swc.departs_from, ("C4",))
        self.assertEqual(swc.compat, "engine_present")
        self.assertEqual(swc.measurements, (Measurement.MW,))
        self.assertEqual(swc.points, frozenset({Point.START_ROUTE}))

    def test_the_global_ceiling_is_24_an_hour_and_core_caps_are_cores(self):
        from antigravity_auto_resume.engine import Engine
        self.assertEqual(registry.GLOBAL_HOURLY, 24)
        options = Engine(None, None, None).options
        self.assertEqual((registry.CORE_DAILY_CAP, registry.CORE_COOLDOWN_SECONDS),
                         (options["max_submissions_per_thread_per_day"],
                          options["thread_cooldown_seconds"]))


class DefinitionTests(unittest.TestCase):
    def test_the_tests_capability_keeps_every_rule(self):
        self.assertEqual(problems(ac.definition()), [])
        made = Registry((ac.definition(),))
        self.assertEqual(made.ids, ("test_wake",))
        self.assertEqual([d.id for d in made.at(Point.TEXT)], ["test_wake"])
        self.assertEqual(made.at(Point.RECORDS), ())
        self.assertIsNone(made.get("elsewhere"))
        self.assertIsNone(made.get(["test_wake"]))

    def test_a_capability_that_departs_from_nothing_belongs_in_the_standard_edition(self):
        """The membership rule, mechanical: an empty departs_from is refused."""
        found = problems(ac.definition(departs_from=()))
        self.assertTrue(any("keeps every standard" in problem for problem in found))
        with self.assertRaises(RegistryError):
            Registry((ac.definition(departs_from=()),))

    def test_every_standard_it_departs_from_is_one_the_standards_file_holds(self):
        for departs in (("A99",), ("L1",), ("A6", "A6"), ("a6",), (6,), ["A6"]):
            with self.subTest(departs=departs):
                self.assertNotEqual(problems(ac.definition(departs_from=departs)), [])
        self.assertEqual(problems(ac.definition(departs_from=("0.5", "A11", "B4", "J14"))), [])

    def test_the_advanced_editions_own_rules_are_never_departed_from(self):
        """Family K binds every capability - arming only in the Dashboard, pause and consent
        first, the tripwires - so naming one is a mistake the registry refuses, like an id the
        file does not hold."""
        for standard in ("K1", "K5", "K7"):
            with self.subTest(standard):
                self.assertIn(standard, standards.STANDARDS)
                self.assertNotIn(standard, standards.DEPARTABLE)
                self.assertNotEqual(problems(ac.definition(departs_from=(standard,))), [])
                self.assertNotEqual(problems(ac.definition(departs_from=("A11", standard))), [])

    def test_answering_while_paused_departs_from_nothing_since_the_owner_amended_k5(self):
        """2026-11-10: K5 says a pause stops every send, and answering what a person asks is not one. So the residents P22
        keeps running while recovery is paused name no rule of family K, in the registry or in any language's statement."""
        self.assertEqual(standards.DECLARABLE, standards.DEPARTABLE)
        for resident in (registry.LOCAL_API, registry.TELEGRAM_REMOTE):
            self.assertIn(Point.RESIDENT, resident.points)
            self.assertNotIn("K5", resident.departs_from)
            for locale in l10n.LOCALES:
                self.assertNotIn("K5", statement.CATALOGS.own(locale)[statement.key(resident.id, Field.DEPARTS)], locale)

    def test_each_field_is_checked(self):
        cases = {
            "id": dict(id="Wake"),
            "points": dict(points=frozenset()),
            "points the plug keeps for itself": dict(points=frozenset({Point.CLAIM_LEDGER})),
            "revision": dict(revision=0),
            "compat": dict(compat="Not Loaded"),
            "ceilings": dict(ceilings=Ceilings(per_day=2, per_conversation=3)),
            "journal_prefix": dict(journal_prefix="t.w"),
            "codes": dict(codes=("woke", "woke")),
            "make": dict(make=None),
            "measurements": dict(measurements=("m1",)),
        }
        for rule, change in cases.items():
            with self.subTest(rule):
                self.assertIn(rule, problems(ac.definition(**change)))
        self.assertIn("revision", problems(ac.definition(revision=True)))
        self.assertIn("ceilings", problems(ac.definition(ceilings=Ceilings(per_day=600, per_conversation=1))))
        self.assertIn("ceilings", problems(ac.definition(ceilings=Ceilings(per_day=6, per_conversation=6))))
        self.assertEqual(problems("not a definition"), ["not a definition"])
        self.assertIn("measurements", problems(ac.definition(measurements=[Measurement.M1])))
        self.assertIn("measurements", problems(ac.definition(measurements=(Measurement.M1,) * 2)))
        self.assertEqual(problems(ac.definition(measurements=(Measurement.M1, Measurement.MW))), [])

    def test_one_conversations_ceiling_passes_cores_five_only_for_one_that_departs_from_a20(self):
        """A20 is the standard edition's five a conversation a day, fifteen minutes apart: a ceiling
        above it is a departure the statement has to name (v0.6.14, the capacity retries)."""
        over = Ceilings(per_day=96, per_conversation=96)
        self.assertIn("ceilings", problems(ac.definition(ceilings=over)))
        self.assertIn("ceilings", problems(ac.definition(ceilings=over, departs_from=("A21", "A22"))))
        self.assertEqual(problems(ac.definition(ceilings=over, departs_from=("A20",))), [])
        self.assertIn("ceilings", problems(ac.definition(ceilings=Ceilings(per_day=6, per_conversation=7),
                                                         departs_from=("A20",))))

    def test_a_choice_it_offers_has_a_key_whole_numbers_smallest_first_and_one_of_them_by_default(self):
        from antigravity_auto_resume_advanced.registry import Option
        from antigravity_auto_resume_advanced.vocabulary import OptionKey
        good = Option(OptionKey.ATTEMPTS, (1, 2, 3), 1)
        made = ac.definition(options=(good, Option(OptionKey.CEILING_HOURS, (1, 2, 12), 2)))
        self.assertEqual(problems(made), [])
        self.assertIs(made.option(OptionKey.ATTEMPTS), good)
        self.assertIsNone(ac.definition().option(OptionKey.ATTEMPTS))
        for options in ((Option("tries", (1, 2), 1),), (Option(OptionKey.ATTEMPTS, (), 1),),
                        (Option(OptionKey.ATTEMPTS, (2, 1), 1),), (Option(OptionKey.ATTEMPTS, (1, 1), 1),),
                        (Option(OptionKey.ATTEMPTS, (0, 1), 1),), (Option(OptionKey.ATTEMPTS, (1, 2), 3),),
                        (Option(OptionKey.ATTEMPTS, [1, 2], 1),), (Option(OptionKey.ATTEMPTS, (1, True), 1),),
                        (good, good), [good], ("attempts",)):
            with self.subTest(options=options):
                self.assertIn("options", problems(ac.definition(options=options)))
        self.assertIn("rules_editor or samples", problems(ac.definition(samples=1)))

    def test_one_that_resends_answers_at_p7_and_says_so_with_a_boolean(self):
        """A capability that sends an uncertain continuation once more (v0.6.14) does it at P7."""
        self.assertEqual(problems(ac.definition(resends=True)), [])
        self.assertIn("resends", problems(ac.definition(resends=True, points=frozenset({Point.TEXT}))))
        self.assertIn("resends", problems(ac.definition(resends=1)))
        self.assertFalse(ac.definition().resends)

    def test_a_capability_never_holds_the_claim_ledger_or_a_surface(self):
        """Nor the moves core tells of, which the tripwires read (P14)."""
        self.assertEqual(CAPABILITY_POINTS,
                         frozenset(Point) - {Point.CLAIM_LEDGER, Point.SURFACES, Point.MOVED})

    def test_two_capabilities_never_share_an_id_or_a_prefix(self):
        with self.assertRaises(RegistryError):
            Registry((ac.definition(), ac.definition(journal_prefix="xx")))
        with self.assertRaises(RegistryError):
            Registry((ac.definition(), ac.definition(id="test_sleep")))
        self.assertEqual(len(Registry((ac.definition(), ac.definition(id="test_sleep", journal_prefix="ts")))), 2)

    def test_its_own_codes_are_written_after_its_prefix(self):
        made = ac.definition()
        self.assertEqual(made.code("woke"), "tw.woke")
        self.assertIsNone(made.code("dreamt"))


def action(**changes):
    """A capability of the tests' own that is an action: it answers at no point, so core never asks
    it; its code, made only by what a person starts in the Dashboard, fails the test if core makes it."""
    def make(_paths):
        raise AssertionError("core asked an action")
    fields = dict(id="test_report", kind=CapabilityKind.ACTION, points=frozenset(), compat=None, ceilings=None,
                  measurements=(), journal_prefix="tr", make=make, codes=("built",))
    fields.update(changes)
    return ac.definition(**fields)


class ActionTests(ac.AdvancedCase):
    """A capability that is an action (registry.py `kind`): no point, no compatibility capability,
    no measurement and no ceilings. Core never asks it and nothing is spent for it; it is turned on
    and off as every capability is."""

    def setUp(self):
        super().setUp()
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.catalogs = ac.catalogs(folder.name, ac.definition(), action())

    def test_an_action_answers_at_no_point_and_keeps_every_other_rule(self):
        self.assertEqual(problems(action()), [])
        self.assertEqual(ac.definition().kind, CapabilityKind.ROUTE, "a route unless it says otherwise")
        made = Registry((ac.definition(), action()))
        self.assertEqual(made.ids, ("test_wake", "test_report"))
        for point in Point:
            with self.subTest(point):
                self.assertNotIn("test_report", [definition.id for definition in made.at(point)])

    def test_an_action_with_a_point_a_compat_ceilings_or_a_measurement_is_refused(self):
        cases = {"an action answers at no point": dict(points=frozenset({Point.TEXT})),
                 "an action stands on no compatibility capability": dict(compat=ac.COMPAT),
                 "an action has no ceilings: it spends nothing": dict(ceilings=Ceilings(per_day=1, per_conversation=1)),
                 "an action rests on no measurement": dict(measurements=(Measurement.M1,))}
        for rule, change in cases.items():
            with self.subTest(rule):
                self.assertEqual(problems(action(**change)), [rule])
                with self.assertRaises(RegistryError):
                    Registry((action(**change),))
        self.assertIn("kind", problems(action(kind="action")), "the word itself, not its spelling")

    def test_a_route_still_needs_points_a_compat_and_ceilings(self):
        self.assertIn("points", problems(ac.definition(points=frozenset())))
        self.assertIn("compat", problems(ac.definition(compat=None)))
        self.assertIn("ceilings", problems(ac.definition(ceilings=None)))

    def test_core_never_asks_an_action_and_nothing_is_spent_for_it(self):
        runtime = self.runtime(action())
        self.assertTrue(self.arm(runtime, "test_report")["done"])
        self.assertEqual(runtime.states(fresh=True)["test_report"], "armed")
        from antigravity_auto_resume.domain import plug as core
        for point in core.Point:
            hook = getattr(core.Plug, core.HOOKS[point])
            arguments = [object() for _ in list(inspect.signature(hook).parameters)[1:]]
            with self.subTest(point):
                self.assertIs(runtime.ask(point, *arguments), getattr(core.NULL, core.HOOKS[point])(*arguments))
        self.assertEqual(runtime._code, {}, "its code was never made")
        self.assertEqual(runtime.state.spent("test_report", ac.THREAD),
                         {"capability_day": 0, "conversation_day": 0, "global_hour": 0})

    def test_a_surface_shows_an_action_with_no_ceilings_no_compat_and_nothing_sent(self):
        runtime = self.runtime(ac.definition(), action())
        route, report = runtime.arming.listing()["capabilities"]
        self.assertEqual((route["kind"], report["kind"]), ("route", "action"))
        self.assertEqual((report["ceilings"], report["compat"], report["points"], report["sends"]),
                         (None, None, [], False))
        self.assertEqual(route["ceilings"], {"per_day": 3, "per_conversation": 2})

    def test_an_action_has_no_compatibility_warning_whatever_codex_says(self):
        from antigravity_auto_resume_advanced import arming
        for view in (ac.view("FAILED_HERE"), ac.view("INCOMPATIBLE"), {}, None):
            with self.subTest(view=view):
                self.assertIsNone(arming.compat_warning(view, action()))
        self.assertEqual(arming.warnings_for(action(), ac.view()), ())
        self.assertEqual(arming.warnings_for(action(), {}), (ArmingWarning.ENGINE_UNKNOWN,))


class StandardsTests(unittest.TestCase):
    def test_the_ids_are_the_families_numbered_without_gaps(self):
        # A31 added by the owner on 2026-12-12; A32 (AI credits) and A33 (the two pools) on 2026-12-13.
        self.assertEqual(len(standards.STANDARDS), 178)
        self.assertEqual(len(set(standards.STANDARDS)), 178)
        self.assertEqual(standards.STANDARDS[:2], ("0.1", "0.2"))
        self.assertEqual(standards.STANDARDS[-1], "K8")
        self.assertIn("A33", standards.STANDARDS)
        self.assertNotIn("A34", standards.STANDARDS)
        self.assertEqual(len(standards.DEPARTABLE), 170)
        self.assertEqual(standards.DEPARTABLE[-1], "J14")

    def test_they_are_exactly_the_ids_the_standards_file_numbers(self):
        """docs/STANDARDS.md, in the repository since the standards were published (v0.6.11)."""
        found = RULE_LINE.findall(STANDARDS_FILE.read_text(encoding="utf-8"))
        self.assertEqual(tuple(found), standards.STANDARDS)

    def test_a_rule_added_or_removed_moves_the_count_of_its_family(self):
        """Each family's heading holds as many rules as FAMILIES counts for it, each of its own
        family: a rule written into the file without FAMILIES following - or FAMILIES changed
        without the file - names this family and both counts."""
        text = STANDARDS_FILE.read_text(encoding="utf-8")
        headings = list(FAMILY_HEADING.finditer(text))
        counted = {prefix.rstrip("."): count for prefix, count in standards.FAMILIES}
        self.assertEqual([heading.group(1) for heading in headings], list(counted))
        for index, heading in enumerate(headings):
            family = heading.group(1)
            end = headings[index + 1].start() if index + 1 < len(headings) else len(text)
            rules = RULE_LINE.findall(text, heading.end(), end)
            with self.subTest(family=family):
                self.assertEqual(len(rules), counted[family],
                                 "the file and standards.FAMILIES disagree on family %s" % family)
                prefix = family + "." if family == "0" else family
                self.assertTrue(all(rule.startswith(prefix) for rule in rules), rules)

    def test_every_rule_says_how_it_is_held_and_every_test_it_names_is_here(self):
        """A rule held by tests names them, and each is a file in this repository: a bare name in
        tests/ or advanced/tests/, a path from the root otherwise. A test renamed or deleted
        without the file following leaves a rule citing nothing."""
        lines = STANDARDS_FILE.read_text(encoding="utf-8").splitlines()
        places = (ac.ROOT / "tests", ac.ROOT / "advanced" / "tests")
        named = 0
        for index, line in enumerate(lines):
            rule = RULE_LINE.match(line)
            if rule is None:
                continue
            with self.subTest(rule.group(1)):
                held = HELD_LINE.match(lines[index + 1]) if index + 1 < len(lines) else None
                self.assertIsNotNone(held, "no line under it says how it is held")
                strength, tests = held.group(1), TEST_NAME.findall(held.group(2) or "")
                if strength.startswith("tested"):
                    self.assertTrue(tests, "held by tests, and names none")
                for name in tests:
                    named += 1
                    found = ((ac.ROOT / name).is_file() if "/" in name
                             else any((place / name).is_file() for place in places))
                    self.assertTrue(found, "%s is not in the repository" % name)
        self.assertGreater(named, len(standards.STANDARDS))

    def test_the_korean_twin_holds_the_same_rules_and_names_the_same_tests(self):
        """docs/STANDARDS.ko.md, rule by rule: the same ids in the same order, each naming the
        tests the English names. On dev, where the Korean sources are; main is English only."""
        if not languages.both_languages():
            self.skipTest(languages.ON_DEV)

        def rules(path):
            lines = path.read_text(encoding="utf-8").splitlines()
            return [(match.group(1), TEST_NAME.findall(lines[index + 1]))
                    for index, line in enumerate(lines) for match in [RULE_LINE.match(line)] if match]

        english = rules(STANDARDS_FILE)
        self.assertEqual(rules(STANDARDS_FILE.with_name("STANDARDS.ko.md")), english)
        self.assertEqual(len(english), len(standards.STANDARDS))


class StatementTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.where = Path(temporary.name)

    def test_the_tests_capability_has_all_five_fields_in_every_language(self):
        # Every catalog core has, the held ones too (v0.6.11: eighteen, l10n.HELD not yet offered).
        catalogs = ac.catalogs(self.where, ac.definition())
        self.assertEqual(catalogs.missing(ac.definition()), [])
        self.assertEqual(len(l10n.LOCALES), 22)
        self.assertEqual([str(field) for field in statement.FIELDS],
                         ["does", "instead", "departs", "risks", "stop"])

    def test_a_field_missing_or_empty_in_any_language_is_found(self):
        catalogs = ac.catalogs(self.where, ac.definition(), leave_out={("ja", "risks")})
        path = self.where / "locales" / "de.json"
        table = json.loads(path.read_text(encoding="utf-8"))
        table[statement.key("test_wake", Field.STOP)] = "   "
        path.write_text(json.dumps(table), encoding="utf-8")
        self.assertEqual(sorted(catalogs.missing(ac.definition())), [("de", "stop"), ("ja", "risks")])
        self.assertTrue(catalogs.complete_in(ac.definition(), "en"))
        self.assertFalse(catalogs.complete_in(ac.definition(), "ja"))

    def test_the_statement_a_person_reads_names_its_revision_and_its_departures(self):
        catalogs = ac.catalogs(self.where, ac.definition())
        shown = catalogs.statement(ac.definition(revision=4), "ko")
        self.assertEqual((shown["revision"], shown["departs_from"], shown["locale"]), (4, ["A11"], "ko"))
        self.assertEqual([item["field"] for item in shown["fields"]], [str(f) for f in statement.FIELDS])
        self.assertEqual(shown["fields"][0]["text"], "test_wake does (ko)")
        self.assertEqual(shown["fields"][0]["title"], "하는 일")
        self.assertEqual(catalogs.statement(ac.definition(), "xx")["locale"], "en")

    def test_the_statement_shows_the_warnings_it_is_given_above_its_fields_in_their_words(self):
        """The warnings' words ship in every language, title and note too: a warning is read,
        and confirmed, in the person's own language."""
        catalogs = ac.catalogs(self.where, ac.definition())
        shown = catalogs.statement(ac.definition(), "ko", warnings=(ArmingWarning.FAILED_HERE,
                                                                    ArmingWarning.UNMEASURED))
        self.assertEqual([item["warning"] for item in shown["warnings"]["items"]],
                         ["failed_here", "unmeasured"])
        self.assertEqual(shown["warnings"]["title"], "경고")
        self.assertIn("켤 수 있습니다", shown["warnings"]["note"])
        self.assertIn("컴퓨터", shown["warnings"]["items"][0]["text"])
        self.assertEqual(catalogs.statement(ac.definition(), "en")["warnings"]["items"], [])
        for locale in l10n.LOCALES:
            with self.subTest(locale):
                table = catalogs.own(locale)
                for name in statement.WARNING_KEYS:
                    self.assertTrue(table.get(name, "").strip(), name)
                    if locale != "en":
                        self.assertNotEqual(table[name], catalogs.own("en")[name], name)

    def test_a_language_whose_catalog_breaks_is_english_underneath(self):
        catalogs = ac.catalogs(self.where, ac.definition())
        (self.where / "locales" / "fr.json").write_text("{", encoding="utf-8")
        self.assertEqual(catalogs.text(statement.title_key(Field.DOES), "fr"), "What it does")


# Page words the window asks for that statement.PAGE_KEYS does not list, taken from Codex Auto Resume's v0.6.27 line: the
# arming question's sentence for Keep it on unticked (advanced/tests/test_advanced_arming_keep_choice_follows.py). They are
# served as every page.* word is (statement.Catalogs.words) and join the sets the two tests below compare.
ADDED_PAGE_KEYS = {"page.confirm.keep_choice_off"}


class ShippedCatalogTests(unittest.TestCase):
    """The words this edition ships now: held to core's catalog rules by core's reader."""

    def tables(self) -> dict:
        return {locale: l10n.read_catalog(statement.DIRECTORY / ("%s.json" % locale))
                for locale in l10n.LOCALES}

    def test_every_language_has_exactly_the_english_keys_and_none_is_empty(self):
        tables = self.tables()
        english = set(tables["en"])
        # The fixed words, plus the five statement fields of every capability the edition ships.
        shipped_statements = {statement.key(definition.id, field)
                              for definition in registry.DEFINITIONS + STATED_WAITING + PORTS_OWN for field in statement.FIELDS}
        # pool_switch's two notices, worded by this edition (engine/models.py).
        notices = {"notice.%s.%s" % (name, part) for name in ("pool_switched", "pool_mismatch") for part in ("title", "body")}
        self.assertEqual(english, {statement.SENTINEL_KEY, statement.ALL_OFF_KEY} | notices
                         | set(statement.EDITION_KEYS)
                         | {statement.title_key(field) for field in statement.FIELDS}
                         | {"state.off", "state.shadow", "state.armed"}
                         | set(statement.WARNING_KEYS)
                         | set(statement.PAGE_KEYS) | ADDED_PAGE_KEYS
                         | set(statement.CONTINUATION_KEYS)
                         | {statement.name_key(definition.id) for definition in registry.DEFINITIONS + STATED_WAITING + PORTS_OWN}
                         | shipped_statements)
        self.assertEqual(len(statement.WARNING_KEYS), 2 + len(ArmingWarning))
        for locale, table in tables.items():
            with self.subTest(locale):
                self.assertEqual(set(table), english)
                self.assertTrue(all(value.strip() for value in table.values()))
                self.assertEqual(table[statement.SENTINEL_KEY], tables["en"][statement.SENTINEL_KEY])
                if locale != "en":
                    self.assertNotEqual(table[statement.ALL_OFF_KEY], tables["en"][statement.ALL_OFF_KEY])

    def test_the_page_s_words_are_every_page_key_every_name_and_the_three_states(self):
        """What advanced-words hands the Dashboard's Advanced features page: its own words, a name for every
        capability the edition ships and the three states' words - in the person's language, each language's own - and
        (v0.6.20) the edition's own continuations, which See an example shows as what is sent."""
        english = statement.CATALOGS.words("en")
        wanted = (set(statement.PAGE_KEYS) | ADDED_PAGE_KEYS | {"state.off", "state.shadow", "state.armed"}
                  | {statement.name_key(definition.id) for definition in registry.DEFINITIONS + STATED_WAITING + PORTS_OWN}
                  | set(statement.CONTINUATION_KEYS))
        self.assertEqual(set(english), wanted)
        for locale in l10n.LOCALES:
            with self.subTest(locale):
                words = statement.CATALOGS.words(locale)
                self.assertEqual(set(words), wanted)
                self.assertEqual(words, {key: statement.CATALOGS.own(locale)[key] for key in wanted})
                for key in wanted:
                    self.assertEqual(l10n.placeholders(words[key]), l10n.placeholders(english[key]), key)
                if locale != "en":
                    # A page in the person's language: its tab, its buttons and the capabilities' names are theirs.
                    for key in ("page.nav", "page.turn_on", "page.watch", "page.all_off"):
                        self.assertNotEqual(words[key], english[key], key)

    def test_the_report_card_can_say_every_word_its_flow_answers_with(self):
        """Every refusal of the compatibility report, every write it names and every reason it sends on the web has
        its sentence on the page, in every language, and the word that sends is `send` in each - inside a sentence
        of the person's own language, never translated itself (design H.4)."""
        from antigravity_auto_resume_advanced.vocabulary import ReportRefusal, ReportWrite, WebReason
        words = statement.CATALOGS.words("en")
        for code in ReportRefusal:
            self.assertIn("page.report.refused." + str(code), words)
        for write in ReportWrite:
            self.assertIn("page.report.w." + str(write), words)
        for reason in WebReason:
            self.assertIn("page.report.web." + str(reason), words)
        for locale in l10n.LOCALES:
            with self.subTest(locale):
                own = statement.CATALOGS.own(locale)
                for key in ("page.report.type", "page.report.refused.word", "page.action_limits",
                            statement.key("compat_report", Field.DOES)):
                    self.assertRegex(own[key], r"(?<![A-Za-z])send(?![A-Za-z])", key)
                if locale != "en":
                    self.assertNotEqual(own["page.report.write"], words["page.report.write"])

    def test_every_translation_is_current_by_the_bookkeeping(self):
        """build/l10n.py --advanced: each language's words are a translation of the English as it is now - its basis
        in build/l10n/advanced/ records the English each was made from - with no key missing, stale, extra or with a
        placeholder lost, as core's catalogs are held (tests/test_l10n.py)."""
        spec = importlib.util.spec_from_file_location("l10n_tool", ac.ROOT / "build" / "l10n.py")
        tool = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(tool)
        self.assertEqual(tool.ADVANCED_CATALOGS.resolve(), statement.DIRECTORY.resolve())
        tool.CATALOGS, tool.BASIS = tool.ADVANCED_CATALOGS, tool.ADVANCED_BASIS
        for locale in tool.translations():
            with self.subTest(locale):
                found = tool.report(locale)
                for kind in ("missing", "stale", "extra", "placeholders", "empty"):
                    self.assertEqual(found[kind], [], "%s %s" % (locale, kind))

    def test_each_language_reads_as_one_voice(self):
        """The Advanced features page shows the statements beside its own words and joins both in one question
        (ArmQuestion), so a language says them in one voice: German in Sie throughout, as core's catalog and the page
        are, with the feature as "sie" (die Funktion) in its titles and its text alike; Korean and Japanese with one
        word for the standard edition, in the field's title and under it; and Korean's Watch first saying that the
        feature is consulted, not that the person will be asked."""
        tables = self.tables()
        for key, value in tables["de"].items():
            with self.subTest(locale="de", key=key):
                self.assertIsNone(re.search(r"\b(du|dich|dir|dein\w*|Schalte|pausiere)\b", value, re.I), value)
                self.assertIsNone(re.search(r"\b(setzt|handelt|beruht|registriert) es\b"
                                            r"|\bEs (setzt|startet|registriert|beruht|handelt)\b|\bSein einziger\b",
                                            value), value)
                self.assertNotIn("Standardedition", value)
        for definition in registry.DEFINITIONS:
            self.assertIn("Schalten Sie", tables["de"][statement.key(definition.id, Field.STOP)])
        for locale, edition, other in (("ko", "표준판", "표준 에디션"), ("ja", "スタンダード版", "標準版")):
            with self.subTest(locale=locale):
                self.assertIn(edition, tables[locale][statement.title_key(Field.INSTEAD)])
                self.assertFalse([key for key, value in tables[locale].items() if other in value])
        self.assertNotIn("물어보고", tables["ko"]["page.confirm.watch"])

    def test_the_sentinel_is_the_first_key_so_the_audit_finds_it_at_the_top(self):
        for locale in l10n.LOCALES:
            with self.subTest(locale):
                lines = (statement.DIRECTORY / ("%s.json" % locale)).read_text(encoding="utf-8").splitlines()
                self.assertIn("ADVANCED-EDITION-CODE", lines[1])

    def test_a_duplicated_key_is_refused_as_core_refuses_one(self):
        with tempfile.TemporaryDirectory() as where:
            path = Path(where) / "en.json"
            path.write_text('{"all_off": "a", "all_off": "b"}', encoding="utf-8")
            with self.assertRaises(l10n.CatalogError):
                statement.Catalogs(where).own("en")

    def test_the_badge_reads_the_count_in_each_locale_and_the_not_loaded_word(self):
        """The badge (decision C12) is this package's own words, in every locale: the summary
        takes the count of what is armed, and the not-loaded word is separate."""
        catalogs = statement.CATALOGS
        english = catalogs.badge(0, "en")
        self.assertIn("0", english)
        self.assertNotEqual(catalogs.badge(0, "ko"), english)      # each locale its own words
        self.assertIn("2", catalogs.badge(2, "en"))
        self.assertEqual(catalogs.badge(0, "en", loaded=False), "Advanced - not loaded")


if __name__ == "__main__":
    unittest.main()
