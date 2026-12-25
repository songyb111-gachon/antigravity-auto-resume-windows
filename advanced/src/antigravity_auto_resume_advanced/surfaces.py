# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""P10: what this edition adds to the status, the bridge and MCP.

The edition badge is the first of them, and the only one this version shows: the word the
version-bearing surfaces already carry gains one that says which edition this is
(decision C12). Core asks the plug at the status, the tray snapshot and the diagnostics
bundle, and the standard edition's NULL plug adds nothing there, so those surfaces are
byte-identical to today; this edition adds `edition` and how many capabilities are armed
(`on`, 0 while the registry is empty), in codes only - no version string, no path, no free
text, because the status is part of what Codex sends on. The display word for each locale
lives in this package's own catalogs (`edition.*`); core surfaces keep their own words. Since the
v0.6.11 final, core itself names the edition beside the version (the status's `edition`,
edition.shown) - since v0.6.14 only this edition, the standard edition's word is shown nowhere - so
what this badge adds there is the count.

The bridge is the Dashboard's (controlcli.serve, the long-lived form; the one-shot form never
reaches a plug). It is where the Dashboard's Advanced features page takes its words from (the
window's catalog is core's, and holds none of this edition's), and where a person reads a
capability's statement and turns it on, watches
it, turns it off, turns everything off, lowers the global ceiling, or runs a measurement by
hand (`measure <id>`, measure.py), or writes, saves, checks and sends a compatibility report
(report/flow.py, which starts gh, the GitHub CLI, as `measure` starts a session), or reads what a
watched capability would have done (`advanced-watch-log`, watchlog.py), or sets, lists and cancels the reset
actions' rules - a reset credit at the limit a person picked, their own message at the reset they picked - and uses a
reset credit now (control/resets.py) - every request made as the Dashboard. The statement carries
the warnings that hold now and the Codex version an "on" acknowledges; the request to turn it on
sends both back as the person's confirmation, and a warning is never what refuses it
(arming.py).

MCP is a model's. It can list the capabilities, turn one off and turn all of them off, and that
is all: turning something off only ever does less, as a Pause does. There is no tool that turns
anything on, and nothing a client sends reaches `Arming.arm` from here - not an unknown tool, not
an argument the schema does not name (advanced/tests/test_advanced_surfaces.py). Turning a
capability on follows the Custom message's precedent: written only in the Dashboard, by the
person it will act for.

What MCP is told is codes and ids, like core's own status there: no version string, no path, no
free text, since a reply is part of what Codex sends on.
"""
from __future__ import annotations

from antigravity_auto_resume import l10n
from antigravity_auto_resume.domain.plug import DEFER, Edition, Surface

from .vocabulary import (Actor, ArmingState, BridgeCommand, McpTool, Measurement, NoteCode,
                         OffReason, Refusal, Verdict)

# The surfaces that show the version, where the edition badge sits beside it (decision C12).
# Core adds nothing there in the standard edition, so each stays as it was; this edition puts
# its badge under core's one "advanced" key, never in place of anything core shows.
BADGE_SURFACES = frozenset({Surface.STATUS, Surface.TRAY, Surface.DIAGNOSTICS})

# The arguments each bridge command takes. Anything else in a request refuses it.
ARGUMENTS = {
    BridgeCommand.ADVANCED_LIST: frozenset(),
    BridgeCommand.ADVANCED_WORDS: frozenset({"locale"}),
    BridgeCommand.ADVANCED_STATEMENT: frozenset({"capability", "locale"}),
    BridgeCommand.ADVANCED_ARM: frozenset({"capability", "state", "revision", "generation",
                                           "engine_version", "warnings", "also", "keep_on"}),
    BridgeCommand.ADVANCED_DISARM: frozenset({"capability"}),
    BridgeCommand.ADVANCED_WORDINGS: frozenset({"capability"}),
    BridgeCommand.ADVANCED_WORDING: frozenset({"capability", "key", "words", "generation"}),
    BridgeCommand.ADVANCED_DISARM_ALL: frozenset(),
    BridgeCommand.ADVANCED_CEILING: frozenset({"global_hourly", "generation"}),
    BridgeCommand.MEASURE: frozenset({"measurement", "thread", "may_spend"}),
    BridgeCommand.MEASURE_VERDICT: frozenset({"measurement", "verdict", "note"}),
    BridgeCommand.ADVANCED_OPTION: frozenset({"capability", "key", "value", "generation"}),
    BridgeCommand.ADVANCED_RULES: frozenset(),
    BridgeCommand.ADVANCED_RULE_ADD: frozenset({"tag", "status_from", "status_to", "category", "generation"}),
    BridgeCommand.ADVANCED_RULE_REMOVE: frozenset({"rule", "generation"}),
    BridgeCommand.ADVANCED_SAMPLES: frozenset(),
    BridgeCommand.ADVANCED_KEEP_ON: frozenset({"capability", "keep_on", "send_again", "generation", "confirmed"}),
    BridgeCommand.ADVANCED_SEND_NOW: frozenset({"interruption_id"}),
    BridgeCommand.ADVANCED_WATCH_LOG: frozenset({"capability"}),
    BridgeCommand.ADVANCED_RESETS: frozenset(),
    BridgeCommand.ADVANCED_RESET_ADD: frozenset({"kind", "bucket", "minutes", "ordinal", "repeat", "ask_first",
                                                 "thread_id", "words", "generation"}),
    BridgeCommand.ADVANCED_RESET_CANCEL: frozenset({"rule", "generation"}),
    BridgeCommand.ADVANCED_RESET_GO_ON: frozenset({"rule", "generation"}),
    BridgeCommand.ADVANCED_CREDIT_NOW: frozenset({"rule", "bucket", "minutes", "generation"}),
    BridgeCommand.ADVANCED_KEEP_GOING: frozenset(),
    BridgeCommand.ADVANCED_KEEP_GOING_SET: frozenset({"thread_id", "count", "generation"}),
    BridgeCommand.ADVANCED_KEEP_GOING_STOP: frozenset({"thread_id", "generation"}),
    BridgeCommand.ADVANCED_PROMPTS: frozenset(),
    BridgeCommand.ADVANCED_PROMPT_ADD: frozenset({"thread_id", "words", "trigger", "at", "every", "occurrences",
                                                  "depends", "generation", "while_running"}),
    BridgeCommand.ADVANCED_PROMPT_CANCEL: frozenset({"prompt", "generation"}),
    BridgeCommand.ADVANCED_PROMPT_GO_ON: frozenset({"prompt", "generation"}),
    BridgeCommand.ADVANCED_REPORT_BUILD: frozenset({"login"}),
    BridgeCommand.ADVANCED_REPORT_SAVE: frozenset({"sha256", "path"}),
    BridgeCommand.ADVANCED_REPORT_CHECK: frozenset({"sha256"}),
    BridgeCommand.ADVANCED_REPORT_SEND: frozenset({"sha256", "writes", "word"}),
    BridgeCommand.ADVANCED_REPORT_JOB: frozenset({"job"}),
    BridgeCommand.ADVANCED_HEADLESS_STOP: frozenset({"interruption_id"}),
    BridgeCommand.ADVANCED_CHAT_READ: frozenset({"thread_id"}),
    BridgeCommand.ADVANCED_CHAT_SEND: frozenset({"thread_id", "words", "generation"}),
    BridgeCommand.ADVANCED_CHAT_CANCEL: frozenset({"thread_id", "generation"}),
    # v0.6.19 (issue #50): early_reset's probe a person's Retry now or Rescan asks for, which names no row.
    BridgeCommand.ADVANCED_EARLY_CHECK: frozenset(),
    # v0.6.20 (issue #50): the person's own conversations and their names, for Find a conversation; names no row.
    BridgeCommand.ADVANCED_CONVERSATIONS: frozenset(),
    # v0.6.20 (issue #50, steer_send): one line asked to be added to the turn running in a conversation - the watcher
    # alone sends it (control/steer.py).
    BridgeCommand.ADVANCED_STEER: frozenset({"thread_id", "words", "generation"}),
    # v0.6.20 (issue #50): a delivered message followed to the end of its work (control/follow.py) - read-only.
    BridgeCommand.ADVANCED_PROMPT_FOLLOW: frozenset({"prompt"}),
}
# v0.6.19 (the groundwork): the stage's commands, in the vocabulary before any capability that answers one is built.
# Each is passed over - DEFER, so core says "unknown command" exactly as for a command this edition does not have -
# until the writer of its capability builds it: that writer gives it its arguments here, takes it out of this set, and
# answers it in `bridge`.
UNANSWERED = frozenset()
# v0.6.22 (local_api): the card's read - with `copy`, the address carrying the token (on `host`, one of this PC's own
# addresses), with `copy_token` the token alone - and a new token (control/remote.py).
ARGUMENTS[BridgeCommand.ADVANCED_API] = frozenset({"copy", "host", "copy_token"})
ARGUMENTS[BridgeCommand.ADVANCED_API_TOKEN_NEW] = frozenset()
# and (telegram_remote) Telegram's pairing begun from its card, and how it stands.
ARGUMENTS[BridgeCommand.ADVANCED_REMOTE_PAIR_START] = frozenset()
ARGUMENTS[BridgeCommand.ADVANCED_REMOTE_PAIR_STATE] = frozenset()
# v0.6.20 (account_switch): the account card's read and its Codex sign-out and sign-in, answered (control/account.py).
ARGUMENTS[BridgeCommand.ADVANCED_ACCOUNT] = frozenset()
ARGUMENTS[BridgeCommand.ADVANCED_ACCOUNT_SWITCH] = frozenset()
# v0.6.20 final: Restart or Not now, after a sign-in (control/account.restart).
ARGUMENTS[BridgeCommand.ADVANCED_ACCOUNT_RESTART] = frozenset({"now"})
# v0.6.22 (account_auto_switch): the saved accounts (control/autoswitch.py) - and, in the final, Read usage.
ARGUMENTS.update({BridgeCommand.ADVANCED_ACCOUNTS: frozenset(), BridgeCommand.ADVANCED_ACCOUNTS_ADD: frozenset(),
                  BridgeCommand.ADVANCED_ACCOUNTS_SAVE: frozenset(),
                  BridgeCommand.ADVANCED_ACCOUNTS_DELETE: frozenset({"id", "all"}),
                  BridgeCommand.ADVANCED_ACCOUNTS_READ: frozenset(),
                  # and Switch to this account: the saved account's row (control/autoswitch.switch).
                  BridgeCommand.ADVANCED_ACCOUNTS_SWITCH: frozenset({"id"})})
# v0.6.23 (python_choice, control/pythons.py): the card's read, python.org asked, one version put in use, and back.
ARGUMENTS.update({BridgeCommand.ADVANCED_PYTHON: frozenset(), BridgeCommand.ADVANCED_PYTHON_CHECK: frozenset(),
                  BridgeCommand.ADVANCED_PYTHON_USE: frozenset({"version"}), BridgeCommand.ADVANCED_PYTHON_BACK: frozenset()})
# v0.6.20 (power_after_tasks, control/powertasks.py): the card's read, and core's power action armed for picked tasks.
ARGUMENTS[BridgeCommand.ADVANCED_POWER_TASKS] = frozenset()
ARGUMENTS[BridgeCommand.ADVANCED_POWER_TASKS_ARM] = frozenset({"threads", "action", "grace_minutes", "failed",
                                                               "interrupted", "generation"})
ARGUMENTS.update({command: frozenset() for command in UNANSWERED})
# v0.6.22 (fleet_view, control/fleet.py): the other PCs read, and this PC's alias and folder saved.
ARGUMENTS[BridgeCommand.ADVANCED_FLEET] = frozenset()
ARGUMENTS[BridgeCommand.ADVANCED_FLEET_SAVE] = frozenset({"alias", "folder", "generation"})
# usage_analytics (v0.6.20, control/analytics.py): its card read, and its CSV saved where the person chose.
ARGUMENTS.update({BridgeCommand.ADVANCED_ANALYTICS: frozenset({"days"}),
                  BridgeCommand.ADVANCED_ANALYTICS_CSV: frozenset({"days", "path", "replace"})})
ARGUMENTS.update({BridgeCommand.ADVANCED_MODELS: frozenset({"list"}),
                  BridgeCommand.ADVANCED_MODEL_PICK: frozenset({"pool", "model", "generation"})})
# #50 (v0.6.19): the completed prompts the Dashboard showed, deleted from the list (control/prompts.clear_done).
ARGUMENTS[BridgeCommand.ADVANCED_PROMPTS_CLEAR_DONE] = frozenset({"prompts", "generation"})
# and one waiting edited (control/prompts.edit): its id, and what advanced-prompt-add takes but the conversation.
ARGUMENTS[BridgeCommand.ADVANCED_PROMPT_EDIT] = frozenset({"prompt", "words", "trigger", "at", "every", "occurrences",
                                                          "depends", "while_running", "generation"})
# v0.6.20 (push_notices, status_feed - the courier, control/courier.py): the card's read, one channel saved - its address
# and secret, or Telegram's pairing begun - or forgotten, a test notice, and the status feed read now.
ARGUMENTS.update({
    BridgeCommand.ADVANCED_COURIER: frozenset(),
    BridgeCommand.ADVANCED_COURIER_SAVE: frozenset({"channel", "url", "token", "host", "port", "user", "password",
                                                    "from", "to", "pair"}),
    BridgeCommand.ADVANCED_COURIER_FORGET: frozenset({"channel"}),
    BridgeCommand.ADVANCED_COURIER_TEST: frozenset({"channel"}),
    BridgeCommand.ADVANCED_FEED_REFRESH: frozenset(),
})
COURIER_COMMANDS = frozenset({BridgeCommand.ADVANCED_COURIER, BridgeCommand.ADVANCED_COURIER_SAVE,
                              BridgeCommand.ADVANCED_COURIER_FORGET, BridgeCommand.ADVANCED_COURIER_TEST,
                              BridgeCommand.ADVANCED_FEED_REFRESH})
# v0.6.20 (#50 item 1): a scheduled message's pictures, on an add and an edit (control/prompts.py).
ARGUMENTS[BridgeCommand.ADVANCED_PROMPT_ADD] = ARGUMENTS[BridgeCommand.ADVANCED_PROMPT_ADD] | {"images"}
ARGUMENTS[BridgeCommand.ADVANCED_PROMPT_EDIT] = ARGUMENTS[BridgeCommand.ADVANCED_PROMPT_EDIT] | {"images"}
# The compatibility report's commands (report/flow.py), answered by the action itself.
REPORT_COMMANDS = frozenset({BridgeCommand.ADVANCED_REPORT_BUILD, BridgeCommand.ADVANCED_REPORT_SAVE,
                             BridgeCommand.ADVANCED_REPORT_CHECK, BridgeCommand.ADVANCED_REPORT_SEND,
                             BridgeCommand.ADVANCED_REPORT_JOB})
REPORT = "compat_report"
# The reset actions' commands (control/resets.py).
RESET_COMMANDS = frozenset({BridgeCommand.ADVANCED_RESETS, BridgeCommand.ADVANCED_RESET_ADD,
                            BridgeCommand.ADVANCED_RESET_CANCEL, BridgeCommand.ADVANCED_RESET_GO_ON,
                            BridgeCommand.ADVANCED_CREDIT_NOW})

# Keep going's commands (control/keepgoing.py, v0.6.15-beta), the Dashboard's alone.
KEEP_GOING_COMMANDS = frozenset({BridgeCommand.ADVANCED_KEEP_GOING, BridgeCommand.ADVANCED_KEEP_GOING_SET,
                                 BridgeCommand.ADVANCED_KEEP_GOING_STOP})

# The prompt queue's commands (control/prompts.py, v0.6.15-beta), the Dashboard's alone.
PROMPT_COMMANDS = frozenset({BridgeCommand.ADVANCED_PROMPTS, BridgeCommand.ADVANCED_PROMPT_ADD,
                             BridgeCommand.ADVANCED_PROMPT_CANCEL, BridgeCommand.ADVANCED_PROMPT_GO_ON,
                             # v0.6.19 (#50): Delete completed, and an edit.
                             BridgeCommand.ADVANCED_PROMPTS_CLEAR_DONE, BridgeCommand.ADVANCED_PROMPT_EDIT,
                             # v0.6.20 (#50): a delivered one followed to the end of its work, read-only.
                             BridgeCommand.ADVANCED_PROMPT_FOLLOW})

_NO_ARGUMENTS = {"type": "object", "properties": {}, "additionalProperties": False}
_OFF_ONLY = ("Turning a capability on is not something any tool does: the user does it in the "
             "Antigravity Auto Resume Dashboard, after reading what it does.")

TOOLS = [
    {"name": McpTool.LIST_ADVANCED_CAPABILITIES, "title": "List advanced capabilities",
     "description": "The advanced edition's capabilities, each with its id, whether it is on, "
                    "watched or off, since when and why, the standards it departs from, the "
                    "choices set for it and whether it is kept on, and sends again when unsure. "
                    "Read-only. " + _OFF_ONLY,
     "inputSchema": _NO_ARGUMENTS,
     "annotations": {"readOnlyHint": True, "destructiveHint": False, "idempotentHint": True,
                     "openWorldHint": False}},
    {"name": McpTool.DISARM_ADVANCED_CAPABILITY, "title": "Turn one advanced capability off",
     "description": "Turn off one advanced capability, by the exact id list_advanced_capabilities "
                    "gives. Only ever reduces automation, so it needs no confirmation. " + _OFF_ONLY,
     "inputSchema": {"type": "object", "additionalProperties": False, "required": ["capability"],
                     "properties": {"capability": {"type": "string", "description":
                                                   "The capability's exact id."}}},
     "annotations": {"readOnlyHint": False, "destructiveHint": False, "idempotentHint": True,
                     "openWorldHint": False}},
    {"name": McpTool.DISARM_ALL_ADVANCED, "title": "Turn all advanced features off",
     "description": "Turn off every advanced capability at once. Only ever reduces automation, "
                    "so it needs no confirmation. " + _OFF_ONLY,
     "inputSchema": _NO_ARGUMENTS,
     "annotations": {"readOnlyHint": False, "destructiveHint": False, "idempotentHint": True,
                     "openWorldHint": False}},
]


def answer(runtime, name, facts):
    """What this edition shows on surface `name`, or DEFER."""
    if getattr(runtime, '_desktop', False) and name in BADGE_SURFACES:
        shown = badge(runtime)
        if name in (Surface.STATUS, Surface.TRAY, Surface.DIAGNOSTICS) and runtime.registry.get("usage_meter") is not None:
            from .engine import meter
            shown.update(meter.view(runtime))
        if name == Surface.STATUS and runtime.registry.get("crash_restart") is not None:
            from .engine import supervise
            shown.update(supervise.view(runtime))
        if name == Surface.STATUS and runtime.registry.get("early_reset") is not None:
            from .control import earlycheck
            shown.update(earlycheck.view(runtime))
        if name == Surface.STATUS and runtime.registry.get("prompt_queue") is not None:
            from .control import prompts
            shown.update(prompts.counts(runtime))
        if name == Surface.STATUS and runtime.registry.get("reset_message") is not None:
            from .control import resets
            shown.update(resets.counts(runtime))
        if name == Surface.TRAY and runtime.registry.get("idle_update_check") is not None:
            shown.update(update_view(runtime))
        if name == Surface.TRAY and runtime.registry.get("pool_switch") is not None:
            shown.update(model_view(runtime))
        if name == Surface.DIAGNOSTICS:
            from . import watchlog
            watch = watchlog.exported(runtime)
            if watch:
                shown["watch"] = watch
        return shown
    if name == Surface.DIAGNOSTICS:
        return diagnostics(runtime)
    if name == Surface.STATUS:
        return status(runtime)
    if name == Surface.TRAY:
        return dict(badge(runtime), **meter_view(runtime), **notice_view(runtime), **update_view(runtime),
                    **account_view(runtime), **autoswitch_view(runtime), **model_view(runtime))
    if name in BADGE_SURFACES:
        return badge(runtime)
    if not isinstance(facts, dict):
        return DEFER
    if name == Surface.BRIDGE:
        return bridge(runtime, facts.get("command"), facts.get("argument"))
    if name == Surface.MCP:
        return mcp(runtime, facts)
    return DEFER


# ---------------------------------------------------------------------------- the edition badge
def badge(runtime) -> dict:
    """Which edition this is, and how many capabilities are armed. Codes only.

    `on` is 0 while the registry is empty, and reading it opens nothing then: a home where
    nothing was ever turned on stays a home with no advanced state (state.AdvancedState). The
    word a person reads is this package's own (`edition.*` in the catalogs); this is the token
    core's own status uses for a machine value, so a front end says it in the reader's language.
    """
    try:
        on = sum(state == ArmingState.ARMED for state in runtime.states().values())
    except Exception:
        on = 0
    return {"edition": str(Edition.ADVANCED), "on": on}


def status(runtime) -> dict:
    """The status's badge, and - only where a reset rule waits (v0.6.14) - how many messages and credit rules wait
    and how many of them are due: counts, never a word of a message or a conversation (control/resets.counts)."""
    shown = badge(runtime)
    from .control import prompts as prompt_queue, resets as reset_actions
    try:
        shown.update(reset_actions.counts(runtime))
        shown.update(prompt_queue.counts(runtime))
    except Exception:
        pass
    shown.update(meter_view(runtime))
    # v0.6.20: what OpenAI's status page last said, only while it says something is wrong (status_feed).
    shown.update(feed_view(runtime))
    # v0.6.22: only that the Overview has an Other PCs list to read, while fleet_view is on (control/fleet.py).
    shown.update(fleet_view(runtime))
    # v0.6.16-beta.4: the turns run here now, only where there are any - and what Pending and History say of a row
    # the edition had a hand in, keyed by interruption id, only where there is something to say.
    found = runs(runtime)
    if found:
        shown["runs"] = found
    shown.update(rows(runtime))
    # v0.6.19 (issue #50): early_reset's last reading for Pending's Why it is waiting, only while it stands on
    # (control/earlycheck.py).
    from .control import earlycheck
    shown.update(earlycheck.view(runtime))
    # v0.6.20: the reset window_anchor's start fixed, for its line on the Advanced page, only while it stands on.
    from .engine import anchor
    shown.update(anchor.view(runtime))
    # v0.6.23: that the watcher running now started without crash restart's supervisor, only while that stands on.
    from .engine import supervise
    shown.update(supervise.view(runtime))
    return shown


def meter_view(runtime) -> dict:
    """The usage meter's last reading, for the tooltip and the popup (v0.6.16-beta.3, issue #29) - only while the
    meter is on, and {} otherwise, so with it off nothing here changes: {"meter": {"read_at", "windows": [each
    window's bucket, window_minutes, used_percent, reset_at and band - warn, wrap_up, pause or none, by the
    percentages of the stages that are on], "notices": [a warning the meter showed in the last NOTICE_FOR seconds:
    its key, window_minutes, used_percent, reset_at]}}. Numbers and closed words only, as core's own reading is."""
    from .engine import usage
    try:
        states = runtime.states()
        if states.get(usage.METER) != ArmingState.ARMED:
            return {}
        rows = runtime.state.meter()
        now = runtime.clock()
        options = {capability: runtime.state.options(capability)
                   for capability in (usage.METER, usage.WRAP_UP, usage.PAUSE)}
    except Exception:
        return {}
    if not rows:
        return {}
    shown, notices = [], []
    # v0.6.16 final: each stage by the windows its own switches leave on.
    on = {capability: usage.acting(values) for capability, values in options.items()}
    # v0.6.23 second round B1: a window read before the account changed is the old account's - shown as read, but in no
    # stage's band and with no warning: nothing acts on it (usage.of_account, the one rule every stage asks).
    try:
        current = {(row["bucket"], row["minutes"])
                   for row in usage.of_account(rows, runtime.paths, runtime.state.stamped)}
    except Exception:
        current = set(rows)
    for (bucket, minutes), row in sorted(rows.items()):
        band = "none"
        acts = (bucket, minutes) in current
        for capability, word in ((usage.PAUSE, "pause"), (usage.WRAP_UP, "wrap_up"), (usage.METER, "warn")):
            try:
                hit = (acts and minutes in on[capability] and states.get(capability) == ArmingState.ARMED
                       and usage.reached(row, usage.percent(options[capability], capability, minutes), now))
            except Exception:
                # Taken from Codex Auto Resume's v0.6.27 line: a damaged meter row (a percentage that is no number)
                # leaves the meter out, as an unreadable state does, instead of raising out of the status's and the
                # tray's surface.
                return {}
            if hit:
                band = word
                break
        shown.append({"bucket": bucket, "window_minutes": minutes, "used_percent": row["used_percent"],
                      "reset_at": row["reset_at"], "band": band})
        warned = row["warned_at"]
        if (acts and warned is not None and 0 <= now - warned < usage.NOTICE_FOR
                and row["warned_reset_at"] == row["reset_at"] and row["reset_at"] is not None):
            notices.append({"key": "%s:%d:%d" % (bucket, minutes, row["reset_at"]), "window_minutes": minutes,
                            "used_percent": row["used_percent"], "reset_at": row["reset_at"], "kind": "warn"})
    # v0.6.16-beta.4 (h): what the forced stop has to say - a turn it could not stop, a queue to Resume in Codex, a
    # conversation it could not continue after the reset.
    if states.get(usage.PAUSE) == ArmingState.ARMED:
        try:
            said = runtime._code_of(runtime.registry.get(usage.PAUSE)).notices(now)
        except Exception:
            said = []
        for notice in said:
            notices.append(dict(notice, used_percent=None))
    return {"meter": {"read_at": max(row["read_at"] for row in rows.values()), "windows": shown,
                      "notices": notices}}


def notice_view(runtime) -> dict:
    """What the watcher adds to the notices it builds (v0.6.18): {"notice": {"open_codex": true}} while Open Codex on
    a notice stands on and Windows can open a `codex:` link here (control/opencodex.py), and (v0.6.19) "chat": true
    while chat with a conversation is on, so a click on a notice may go where the person chose (core's
    notifier.click_uri); {} otherwise - so with both off, or with no handler, every notice is exactly the standard
    edition's. Closed flags, nothing else."""
    from .control import opencodex
    from .engine import chat
    found = {}
    try:
        definition = runtime.registry.get(opencodex.CAPABILITY)
        if (definition is not None and runtime.states().get(opencodex.CAPABILITY) == ArmingState.ARMED
                and runtime.action(definition).available() is True):
            found["open_codex"] = True
    except Exception:
        pass
    try:
        if (runtime.registry.get(chat.CAPABILITY) is not None
                and runtime.states().get(chat.CAPABILITY) == ArmingState.ARMED):
            found["chat"] = True
    except Exception:
        pass
    return {"notice": found} if found else {}


def update_view(runtime) -> dict:
    """What the weekly update check offers (v0.6.18), for the watcher to show once: {"update": {"notices": [{"key",
    "version", "prerelease"}]}} while it stands on and its last check in this process offered a newer version, {}
    otherwise. A version and a flag, both read back to their shapes by core before anything is shown."""
    from .engine import updatecheck
    try:
        definition = runtime.registry.get(updatecheck.CAPABILITY)
        if definition is None or runtime.states().get(updatecheck.CAPABILITY) != ArmingState.ARMED:
            return {}
        found = runtime._code_of(definition).offered()
    except Exception:
        return {}
    if found is None:
        return {}
    version, prerelease = found
    return {"update": {"notices": [{"key": "update:" + version, "version": version, "prerelease": prerelease}]}}


def autoswitch_view(runtime) -> dict:
    """What account_auto_switch asks the watcher to show once (v0.6.22): {"autoswitch": {"notices": [{"key"}]}} while it
    stands on and its last look in this process found every saved account at its limit, {} otherwise - a key, read back by
    core before anything is shown."""
    from .engine import autoswitch
    try:
        definition = runtime.registry.get(autoswitch.CAPABILITY)
        if definition is None or runtime.states().get(autoswitch.CAPABILITY) != ArmingState.ARMED:
            return {}
        found = runtime._code_of(definition).notice()
    except Exception:
        return {}
    return {"autoswitch": {"notices": [dict(found)]}} if found else {}


def account_view(runtime) -> dict:
    """What account_switch asks the watcher to show once (v0.6.20): {"account": {"notices": [{"key", "count"}]}} while it
    stands on and its last change of account in this process held something, {} otherwise. A key and a count, read back
    by core before anything is shown."""
    from .engine import account
    try:
        definition = runtime.registry.get(account.CAPABILITY)
        if definition is None or runtime.states().get(account.CAPABILITY) != ArmingState.ARMED:
            return {}
        found = runtime._code_of(definition).notice()
    except Exception:
        return {}
    return {"account": {"notices": [dict(found)]}} if found else {}


def model_view(runtime) -> dict:
    """What pool_switch asks the watcher to show once: model_switched or model_mismatch notices, {} if none."""
    from .engine import poolswitch
    try:
        definition = runtime.registry.get(poolswitch.CAPABILITY)
        if definition is None or definition.id not in runtime._code:
            return {}
        found = runtime._code_of(definition).notices()
    except Exception:
        return {}
    return {"model": {"notices": found}} if found else {}


def diagnostics(runtime) -> dict:
    """The badge, and - only where there are any - the samples of the last 30 days of failures nothing
    classified, aggregated: Codex's code, a status number, the error's form, how many times and the last
    day (arming.samples_view); and what each watched capability would have done in those 30 days: its
    id, since when it is watched, each answer's word, where it was asked, how many times and the first
    and last minute (watchlog.exported). No id of a conversation, a turn or an interruption, and never a
    word of an error or of a continuation (D5): nothing in either to alias, and nothing quoted. The
    export is the person's own, made when they ask for it; the status and the tray, which Codex sends
    on, never carry them, nor what the automatic check found (`auto_check`)."""
    shown = badge(runtime)
    try:
        found = runtime.arming.samples_view()
    except Exception:
        found = {}
    if found.get("samples"):
        shown["samples"] = found["samples"]
    from . import watchlog
    try:
        watch = watchlog.exported(runtime)
    except Exception:
        watch = []
    if watch:
        shown["watch"] = watch
    # v0.6.22: what the automatic check last found (autocheck.py), only where it ever ran: the engine it asked, when, and
    # each measurement's word, kept apart from every measurement. A grade, never a record of a person's.
    from . import autocheck
    try:
        check = autocheck.diagnostics(runtime.paths)
    except Exception:
        check = None
    if check:
        shown["auto_check"] = check
    return shown


# Commands for the offered capabilities and their common arming controls.
DESKTOP_COMMANDS = frozenset({
    "advanced-list", "advanced-words", "advanced-statement", "advanced-arm", "advanced-disarm",
    "advanced-disarm-all", "advanced-option", "advanced-watch-log", "advanced-keep-on",
    "advanced-send-now", "advanced-headless-stop", "advanced-early-check", "advanced-ceiling", "advanced-python", "advanced-python-check", "advanced-python-use",
    "advanced-python-back", "advanced-courier", "advanced-courier-save",
    "advanced-courier-forget", "advanced-courier-test",
    "advanced-api", "advanced-api-token-new",
    "advanced-remote-pair-start", "advanced-remote-pair-state",
    "advanced-fleet", "advanced-fleet-save",
    "advanced-report-build", "advanced-report-save", "advanced-report-check", "advanced-report-send", "advanced-report-job",
    "advanced-power-tasks",
    "advanced-analytics", "advanced-analytics-csv",
    "advanced-models", "advanced-model-pick",
    "advanced-power-tasks-arm",
    "advanced-prompts", "advanced-prompt-add", "advanced-prompt-cancel", "advanced-prompt-go-on",
    "advanced-prompts-clear-done", "advanced-prompt-edit", "advanced-prompt-follow", "advanced-conversations",
    "advanced-resets", "advanced-reset-add", "advanced-reset-cancel", "advanced-reset-go-on",
})


# ---------------------------------------------------------------------------- the Dashboard
def bridge(runtime, command, argument):
    if command not in tuple(BridgeCommand) or command in UNANSWERED or not isinstance(argument, dict):
        return DEFER
    command = BridgeCommand(command)
    if getattr(runtime, '_desktop', False) and command not in DESKTOP_COMMANDS:
        return DEFER
    if set(argument) - ARGUMENTS[command]:
        return {"done": False, "refusal": Refusal.INVALID_REQUEST}
    if command in REPORT_COMMANDS:
        return report(runtime, command, argument)
    arming = runtime.arming
    if command == BridgeCommand.ADVANCED_LIST:
        return dict(arming.listing(), done=True)
    if command == BridgeCommand.ADVANCED_WORDS:
        locale = _locale(argument.get("locale"))
        return {"done": True, "locale": locale, "words": arming.catalogs.words(locale)}
    if command == BridgeCommand.ADVANCED_STATEMENT:
        definition = runtime.registry.get(argument.get("capability"))
        if definition is None:
            return {"done": False, "refusal": Refusal.UNKNOWN_CAPABILITY}
        return dict(arming.statement(definition, _locale(argument.get("locale"))), done=True)
    if command == BridgeCommand.ADVANCED_ARM:
        return arming.arm(argument.get("capability"), state=argument.get("state"),
                          revision=argument.get("revision"), generation=argument.get("generation"),
                          acknowledged_version=argument.get("engine_version"),
                          warnings=argument.get("warnings"), also=argument.get("also"),
                          keep_on=argument.get("keep_on", False), actor=Actor.DASHBOARD)
    if command == BridgeCommand.ADVANCED_DISARM:
        return _nothing_stays_chosen(runtime, arming.disarm(argument.get("capability"), actor=Actor.DASHBOARD))
    if command == BridgeCommand.ADVANCED_WORDINGS:
        return arming.wordings_view(argument.get("capability"))
    if command == BridgeCommand.ADVANCED_WORDING:
        return arming.set_wording(argument.get("capability"), argument.get("key"), argument.get("words"),
                                  generation=argument.get("generation"), actor=Actor.DASHBOARD)
    if command == BridgeCommand.ADVANCED_DISARM_ALL:
        return _nothing_stays_chosen(runtime, arming.all_off(actor=Actor.DASHBOARD))
    if command == BridgeCommand.MEASURE:
        return measure(runtime, argument.get("measurement"), argument.get("thread"),
                       argument.get("may_spend", False))
    if command == BridgeCommand.MEASURE_VERDICT:
        return measure_verdict(runtime, argument.get("measurement"), argument.get("verdict"),
                               argument.get("note"))
    if command == BridgeCommand.ADVANCED_OPTION:
        return arming.set_option(argument.get("capability"), argument.get("key"), argument.get("value"),
                                 generation=argument.get("generation"), actor=Actor.DASHBOARD)
    if command == BridgeCommand.ADVANCED_RULES:
        return arming.rules_view()
    if command == BridgeCommand.ADVANCED_RULE_ADD:
        return arming.add_rule(argument.get("tag"), argument.get("status_from"), argument.get("status_to"),
                               argument.get("category"), generation=argument.get("generation"),
                               actor=Actor.DASHBOARD)
    if command == BridgeCommand.ADVANCED_RULE_REMOVE:
        return arming.remove_rule(argument.get("rule"), generation=argument.get("generation"),
                                  actor=Actor.DASHBOARD)
    if command == BridgeCommand.ADVANCED_SAMPLES:
        return arming.samples_view()
    if command == BridgeCommand.ADVANCED_SEND_NOW:
        from .control import sendnow
        return sendnow.request(runtime, argument.get("interruption_id"))
    if command == BridgeCommand.ADVANCED_HEADLESS_STOP:
        if getattr(runtime, "_desktop", False) and runtime.registry.get("other_sessions") is None:
            return {"done": False, "refusal": Refusal.UNKNOWN_CAPABILITY}
        return headless_stop(runtime, argument.get("interruption_id"))
    if command == BridgeCommand.ADVANCED_EARLY_CHECK:
        from .control import earlycheck
        return earlycheck.check(runtime)
    if command in (BridgeCommand.ADVANCED_CHAT_READ, BridgeCommand.ADVANCED_CHAT_SEND,
                   BridgeCommand.ADVANCED_CHAT_CANCEL):
        from .control import chat
        if command == BridgeCommand.ADVANCED_CHAT_READ:
            return chat.view(runtime, argument.get("thread_id"))
        if command == BridgeCommand.ADVANCED_CHAT_SEND:
            return chat.add(runtime, argument)
        return chat.cancel(runtime, argument)
    if command == BridgeCommand.ADVANCED_CONVERSATIONS:
        from .control import conversations
        return conversations.view(runtime)
    if command == BridgeCommand.ADVANCED_WATCH_LOG:
        from . import watchlog
        return watchlog.view(runtime, argument.get("capability"))
    if command in RESET_COMMANDS:
        return resets(runtime, command, argument)
    if command == BridgeCommand.ADVANCED_STEER:
        from .control import steer
        return steer.request(runtime, argument)
    if command in PROMPT_COMMANDS:
        from .control import prompts
        if command == BridgeCommand.ADVANCED_PROMPTS:
            return prompts.view(runtime)
        if command == BridgeCommand.ADVANCED_PROMPT_ADD:
            return prompts.add(runtime, argument)
        if command == BridgeCommand.ADVANCED_PROMPT_CANCEL:
            return prompts.cancel(runtime, argument.get("prompt"), argument.get("generation"))
        if command == BridgeCommand.ADVANCED_PROMPTS_CLEAR_DONE:
            return prompts.clear_done(runtime, argument)
        if command == BridgeCommand.ADVANCED_PROMPT_EDIT:
            return prompts.edit(runtime, argument)
        if command == BridgeCommand.ADVANCED_PROMPT_FOLLOW:
            from .control import follow
            return follow.view(runtime, argument.get("prompt"))
        return prompts.go_on(runtime, argument.get("prompt"), argument.get("generation"))
    if command in COURIER_COMMANDS:
        return courier(runtime, command, argument)
    if command in (BridgeCommand.ADVANCED_MODELS, BridgeCommand.ADVANCED_MODEL_PICK):
        from .control import models
        if command == BridgeCommand.ADVANCED_MODELS:
            return models.view(runtime, argument.get("list", False))
        return models.pick(runtime, argument.get("pool"), argument.get("model"), argument.get("generation"))
    if command in (BridgeCommand.ADVANCED_ANALYTICS, BridgeCommand.ADVANCED_ANALYTICS_CSV):
        if runtime.registry.get("usage_analytics") is None:
            return {"done": False, "refusal": Refusal.UNKNOWN_CAPABILITY}
        from .control import analytics
        if command == BridgeCommand.ADVANCED_ANALYTICS:
            return analytics.view(runtime, argument.get("days"))
        return analytics.save_csv(runtime, argument)
    if command in KEEP_GOING_COMMANDS:
        from .control import keepgoing
        if command == BridgeCommand.ADVANCED_KEEP_GOING:
            return keepgoing.view(runtime)
        if command == BridgeCommand.ADVANCED_KEEP_GOING_SET:
            return keepgoing.set_one(runtime, argument)
        return keepgoing.stop(runtime, argument)
    if command == BridgeCommand.ADVANCED_ACCOUNT:
        # v0.6.20 (account_switch): which account is signed in, for the card - the Dashboard's alone.
        from .control import account as account_card
        return account_card.view(runtime)
    if command == BridgeCommand.ADVANCED_ACCOUNT_SWITCH:
        # and Codex's own sign-out and sign-in, after the window asked first - never MCP's, the icon's or a card's.
        from .control import account as account_card
        return account_card.switch(runtime)
    if command == BridgeCommand.ADVANCED_ACCOUNT_RESTART:
        # v0.6.20 final: and Restart Codex or Not now, after that sign-in - the Dashboard's alone, as the switch is.
        from .control import account as account_card
        return account_card.restart(runtime, argument)
    if command in (BridgeCommand.ADVANCED_ACCOUNTS, BridgeCommand.ADVANCED_ACCOUNTS_ADD, BridgeCommand.ADVANCED_ACCOUNTS_SAVE,
                   BridgeCommand.ADVANCED_ACCOUNTS_DELETE, BridgeCommand.ADVANCED_ACCOUNTS_READ,
                   BridgeCommand.ADVANCED_ACCOUNTS_SWITCH):
        # v0.6.22 (account_auto_switch): the saved accounts - the Dashboard's alone, as the account card is.
        from .control import autoswitch as accounts
        if command == BridgeCommand.ADVANCED_ACCOUNTS:
            return accounts.view(runtime)
        if command == BridgeCommand.ADVANCED_ACCOUNTS_ADD:
            return accounts.add(runtime)
        if command == BridgeCommand.ADVANCED_ACCOUNTS_SAVE:
            return accounts.save(runtime)
        if command == BridgeCommand.ADVANCED_ACCOUNTS_READ:
            return accounts.read(runtime)
        if command == BridgeCommand.ADVANCED_ACCOUNTS_SWITCH:
            return accounts.switch(runtime, argument)
        return accounts.delete(runtime, argument)
    if command in (BridgeCommand.ADVANCED_PYTHON, BridgeCommand.ADVANCED_PYTHON_CHECK, BridgeCommand.ADVANCED_PYTHON_USE,
                   BridgeCommand.ADVANCED_PYTHON_BACK):
        # v0.6.23 (python_choice): the Dashboard's alone - no MCP tool, the icon or anything remote reaches these.
        if getattr(runtime, "_desktop", False) and runtime.registry.get("python_choice") is None:
            return {"done": False, "refusal": Refusal.UNKNOWN_CAPABILITY}
        from .control import pythons
        if command == BridgeCommand.ADVANCED_PYTHON:
            return pythons.view(runtime)
        if command == BridgeCommand.ADVANCED_PYTHON_CHECK:
            return pythons.check(runtime)
        if command == BridgeCommand.ADVANCED_PYTHON_USE:
            return pythons.use(runtime, argument)
        return pythons.back(runtime)
    if command in (BridgeCommand.ADVANCED_FLEET, BridgeCommand.ADVANCED_FLEET_SAVE):
        # v0.6.22 (fleet_view): the other PCs, read-only, and this PC's alias and folder - the Dashboard's alone.
        from .control import fleet as fleet_card
        if command == BridgeCommand.ADVANCED_FLEET:
            return fleet_card.view(runtime)
        return fleet_card.save(runtime, argument.get("alias"), argument.get("folder"), argument.get("generation"))
    if command in (BridgeCommand.ADVANCED_REMOTE_PAIR_START, BridgeCommand.ADVANCED_REMOTE_PAIR_STATE):
        # v0.6.22 (telegram_remote): the Dashboard's alone - no MCP tool reaches a pairing.
        from .control import remote
        if command == BridgeCommand.ADVANCED_REMOTE_PAIR_START:
            return remote.pair_start(runtime)
        return remote.pair_state(runtime)
    if command in (BridgeCommand.ADVANCED_API, BridgeCommand.ADVANCED_API_TOKEN_NEW):
        # v0.6.22 (local_api): the Dashboard's alone - no MCP tool reaches the token.
        from .control import remote
        if command == BridgeCommand.ADVANCED_API:
            return remote.api_view(runtime, copy=argument.get("copy", False), host=argument.get("host"),
                                   copy_token=argument.get("copy_token", False))
        return remote.api_token_new(runtime)
    if command == BridgeCommand.ADVANCED_POWER_TASKS:
        # v0.6.20 (power_after_tasks): the conversations running now and the tasks the power action waits for.
        from .control import powertasks
        return powertasks.view(runtime)
    if command == BridgeCommand.ADVANCED_POWER_TASKS_ARM:
        # and core's power action armed for the ones a person picked, after the window asked first - never MCP's.
        from .control import powertasks
        return powertasks.arm(runtime, argument.get("threads"), argument.get("action"), argument.get("grace_minutes"),
                              argument.get("failed"), argument.get("interrupted"), argument.get("generation"))
    if command == BridgeCommand.ADVANCED_KEEP_ON:
        return arming.set_keep_on(argument.get("capability"), argument.get("keep_on"),
                                  send_again=argument.get("send_again", False),
                                  generation=argument.get("generation"), confirmed=argument.get("confirmed"),
                                  actor=Actor.DASHBOARD)
    return arming.set_global_hourly(argument.get("global_hourly"), generation=argument.get("generation"),
                                    actor=Actor.DASHBOARD)


def _nothing_stays_chosen(runtime, answer, *, restart=True):
    """After a capability was turned off: python_choice off leaves nothing on a chosen Python (control/pythons.py)."""
    from .control import pythons
    pythons.back_when_off(runtime, restart=restart)
    return answer


def courier(runtime, command, argument):
    """The courier's commands (v0.6.20, control/courier.py), the Dashboard's alone."""
    from .control import courier as card
    if command == BridgeCommand.ADVANCED_COURIER:
        return card.view(runtime)
    if command == BridgeCommand.ADVANCED_COURIER_SAVE:
        return card.save(runtime, argument)
    if command == BridgeCommand.ADVANCED_COURIER_FORGET:
        return card.forget(runtime, argument.get("channel"))
    if command == BridgeCommand.ADVANCED_COURIER_TEST:
        return card.test(runtime, argument.get("channel"))
    return card.feed_refresh(runtime)


def feed_view(runtime) -> dict:
    """What OpenAI's status page last said (v0.6.20, status_feed), for the Overview: {"feed": {"word", "codex_word",
    "incidents", "checked_at", "reached"}} while status_feed stands on and the page said degraded or an outage - of the
    service or of Codex in it - at `checked_at`, the time it was read; or (v0.6.23 final, audit M9) the last reading
    could not reach the page, `reached` False with no words and `checked_at` when it was tried, so an old degraded or
    outage is never shown under a fresh time; and {} otherwise: nothing is shown while it is operational or unknown.
    Closed words and numbers; a word to show, never read by anything that decides."""
    from .courier import feed
    try:
        if runtime.registry.get(feed.CAPABILITY) is None or runtime.states().get(feed.CAPABILITY) != ArmingState.ARMED:
            return {}
        row = feed.read(runtime.state)
    except Exception:
        return {}
    if feed.unreached(row):
        return {"feed": {"word": None, "codex_word": None, "incidents": None, "checked_at": row["checked_at"],
                         "reached": False}}
    if not row or not {row.get("word"), row.get("codex_word")} & {"degraded", "outage"}:
        return {}
    return {"feed": {"word": row["word"], "codex_word": row["codex_word"], "incidents": row["incidents"],
                     "checked_at": row["checked_at"], "reached": True}}


def fleet_view(runtime) -> dict:
    """{"fleet_on": True} while See your other PCs is on, {} otherwise - for the window to ask for the list (advanced-fleet)
    on its own, never a read of the folder inside the status."""
    from .engine import fleet
    try:
        if runtime.registry.get(fleet.CAPABILITY) is None or runtime.states().get(fleet.CAPABILITY) != ArmingState.ARMED:
            return {}
    except Exception:
        return {}
    return {"fleet_on": True}


def headless_stop(runtime, interruption_id):
    """advanced-headless-stop (v0.6.16-beta.4): a person's Stop of the turn run here for `interruption_id`, asked
    from the Dashboard - written for the watcher's next tick to hand on (engine/headless.py), and the watcher woken.
    Refused for an id of the wrong shape and where no such run is going. Never an MCP tool's."""
    from antigravity_auto_resume.domain import ids
    from .control.sendnow import wake
    from .state import StateError
    if not ids.is_interruption_id(interruption_id):
        return {"done": False, "refusal": Refusal.INVALID_REQUEST}
    try:
        if getattr(runtime, "_desktop", False) and not any(
                row["interruption_id"] == interruption_id and row["capability"] == "other_sessions"
                for row in runtime.state.runs()):
            return {"done": False, "refusal": Refusal.INVALID_REQUEST}
        stopped = runtime.state.run_stop(interruption_id, at=runtime.clock())
    except StateError:
        return {"done": False, "refusal": Refusal.STATE_UNAVAILABLE}
    if not stopped:
        return {"done": False, "refusal": Refusal.NOT_ON}
    try:
        wake(runtime.paths)
    except Exception:
        pass                                         # the Stop stands; the next tick finds it
    return {"done": True, "refusal": None}


def runs(runtime) -> list:
    """The turns run here now, as Pending shows them (v0.6.16-beta.4): each one's interruption id, which capability
    runs it, when it began and by when its cap ends it, and whether a Stop was asked - never a conversation's word."""
    try:
        return [{"interruption_id": row["interruption_id"], "capability": row["capability"],
                 "started_at": row["started_at"], "ends_by": row["ends_by"],
                 "stopping": row["stop_requested_at"] is not None}
                for row in runtime.state.runs(live=True)]
    except Exception:
        return []


# ---------------------------------------------------------------------------- Pending's and History's rows
# The rows Pending and History list (control/records: the records still going, and the newest 200), and how long a
# conversation's kind is kept once read: a conversation the Codex app takes over from a terminal (issue #37) is the
# app's own from then on, so a kind is read again after a while.
ROWS_READ = 200
KIND_SECONDS = 600.0
# {(Codex home, conversation id): (its kind or None, when it was read)}, for the life of the bridge's process.
_KINDS = {}


def rows(runtime, *, store=None, source=None) -> dict:
    """What Pending and History say beside a row this edition had a hand in (P10, v0.6.16-beta.4), keyed by
    interruption id - words of this edition's own, never a conversation's: {"kinds": {id: "cli" or "ide"}} for a
    conversation of a terminal's Codex TUI or of VS Code (other_sessions: " · CLI" or " · VS Code" on its label line);
    {"compacting": [id, ...]} for a full conversation compact_continue holds until the person runs /compact in the
    Codex app (its row's status says so); {"model_not_restored": [id, ...]} for a turn model_fallback ran on Codex's
    default model whose conversation's own model Codex would not put back - its row says to switch it back in Codex,
    in words with no model's name (the review's finding 22), for as long as it is owed (state/runs.py), whatever the
    capability stands at now; {"silent": [id, ...]} for a continuation a turn run here started with no words and
    proved by its id (silent_continuation: History says so), while the edition keeps that run (engine/headless.py,
    KEEP_ENDED). Each part only where there is something in it, and read only while the capability it
    is of stands on (or, for the kinds, watched) - a model owed back aside, which is the edition's own state - so with
    none of them on nothing of core's or Codex's is read at all. `store` is core's state and `source` the Codex
    home's reader - the Dashboard's own, by default; a test's."""
    from .registry import COMPACT_CONTINUE, MODEL_FALLBACK, OTHER_SESSIONS
    if getattr(runtime, "_desktop", False):
        from antigravity_auto_resume.antigravity import paths
        from .engine.cli_sessions import home_key, local_home
        try:
            if store is None and not (runtime.paths.state_dir / "state.sqlite").is_file():
                return {}
            desktop = source.home if source is not None else paths.resolve_home()
            home = local_home(desktop) if desktop is not None else None
            if home is None:
                return {}
            key = home_key(home)
            kinds = {row["interruption_id"]: "cli" for row in _listed(runtime, store) if row.get("home_key") == key}
            return {"kinds": kinds} if kinds else {}
        except Exception:
            return {}
    try:
        states = runtime.states()
    except Exception:
        return {}
    shown = {}
    try:
        owed = [row["interruption_id"] for row in runtime.state.runs_owed(MODEL_FALLBACK.id)
                if row["ended_at"] is not None]
    except Exception:
        owed = []
    if owed:
        shown["model_not_restored"] = owed
    silent = _silent(runtime, store)
    if silent:
        shown["silent"] = silent
    kinds_wanted = states.get(OTHER_SESSIONS.id, ArmingState.OFF) != ArmingState.OFF
    compact_wanted = states.get(COMPACT_CONTINUE.id, ArmingState.OFF) == ArmingState.ARMED
    if not (kinds_wanted or compact_wanted):
        return shown
    try:
        listed = _listed(runtime, store)
    except Exception:
        return shown
    if kinds_wanted:
        try:
            reader = source if source is not None else _source(runtime)
            kinds = {key: kind for key, kind in ((row["interruption_id"], _kind(reader, row["thread_id"]))
                                                 for row in listed if not row.get("home_key")) if kind}
        except Exception:
            kinds = {}
        if kinds:
            shown["kinds"] = kinds
    if compact_wanted:
        compacting = [row["interruption_id"] for row in listed if _compacting(row)]
        if compacting:
            shown["compacting"] = compacting
    return shown


def _silent(runtime, store) -> list:
    """The interruptions a turn run here continued with no words (P15's SILENT): a run of headless_run's or
    compact_continue's the edition still keeps whose core record went by the client id core derives for it
    (engine/routes._silent) - the proof by id, which a marker-free send through a channel never had from a run here.
    Core's state is opened only where there is such a run."""
    from antigravity_auto_resume.domain import ids
    from antigravity_auto_resume.store import Store
    try:
        keys = [row["interruption_id"] for row in runtime.state.runs(live=False, limit=ROWS_READ)
                if row["capability"] in ("headless_run", "compact_continue") and row["ended_at"] is not None]
    except Exception:
        return []
    if not keys:
        return []
    try:
        if store is None:
            with Store(runtime.paths.state_dir) as opened:
                return _silent_of(opened, keys, ids)
        return _silent_of(store, keys, ids)
    except Exception:
        return []


def _silent_of(store, keys, ids) -> list:
    found = []
    for key in keys:
        row = store.get(key)
        if row is not None and row.get("recovery_client_id") == ids.continuation_client_id(key):
            found.append(key)
    return found


def _compacting(row) -> bool:
    """Whether core's record `row` is a full conversation compact_continue holds for the person's /compact: still
    waiting, of its kind, its conversation available to the app and held there at P3 (engine/compact.py)."""
    from antigravity_auto_resume import machine
    from .engine.compact import KIND
    if row.get("category") != KIND or row.get("state") not in machine.WAITING or not row.get("gate_eval"):
        return False
    try:
        return machine.decode_gates(row["gate_eval"]).get("thread_available") == (machine.WAIT, machine.HELD)
    except Exception:
        return False


def _listed(runtime, store) -> list:
    """The records Pending and History list, each once: those still going, then the newest ROWS_READ."""
    from antigravity_auto_resume.store import Store
    if store is None:
        with Store(runtime.paths.state_dir) as opened:
            return _listed(runtime, opened)
    seen, found = set(), []
    for row in store.pending() + store.history(limit=ROWS_READ):
        if row["interruption_id"] not in seen:
            seen.add(row["interruption_id"])
            found.append(row)
    return found


def _source(runtime):
    from antigravity_auto_resume_advanced.codex.legacy import LocalSource
    from .codex import inuse
    return LocalSource(inuse.home(runtime.paths))


def _kind(source, thread_id):
    """"cli" or "ide" for a conversation of a terminal's Codex TUI or of VS Code, judged as core judges one
    (LocalSource.taken: its row and its file's first line); None for the app's own - one it took over or forked from
    a terminal among them - and for anything else. Kept KIND_SECONDS; one that cannot be read is not kept."""
    from time import monotonic
    from antigravity_auto_resume.domain.plughands import SessionKind
    key, now = (str(getattr(source, "home", "")), thread_id), monotonic()
    held = _KINDS.get(key)
    if held is not None and 0 <= now - held[1] < KIND_SECONDS:
        return held[0]
    found = None
    if not source.taken(thread_id, frozenset()):
        found = next((str(kind) for kind in (SessionKind.CLI, SessionKind.IDE)
                      if source.taken(thread_id, frozenset({kind}))), None)
    if len(_KINDS) > 4096:
        _KINDS.clear()
    _KINDS[key] = (found, now)
    return found


def resets(runtime, command, argument):
    """One of the reset actions' commands (control/resets.py), the Dashboard's."""
    from .control import resets as reset_actions
    if command == BridgeCommand.ADVANCED_RESETS:
        return reset_actions.view(runtime)
    if command == BridgeCommand.ADVANCED_RESET_ADD:
        return reset_actions.add(runtime, argument)
    if command == BridgeCommand.ADVANCED_RESET_CANCEL:
        return reset_actions.cancel(runtime, argument.get("rule"), argument.get("generation"))
    if command == BridgeCommand.ADVANCED_RESET_GO_ON:
        return reset_actions.go_on(runtime, argument.get("rule"), argument.get("generation"))
    return reset_actions.credit_now(runtime, argument)


def report(runtime, command, argument):
    """One of the compatibility report's commands, put to the action's own code (report/flow.py), which
    answers it as the Dashboard's: write it, save it, check what sending would write, send it - which
    starts gh, as `measure` starts a session - or read how a job is getting on."""
    definition = runtime.registry.get(REPORT)
    if definition is None:
        return {"done": False, "refusal": Refusal.UNKNOWN_CAPABILITY}
    try:
        code = runtime.action(definition)
        return code.answer(runtime, definition, command, argument)
    except Exception:
        runtime.arming.trip(definition.id, OffReason.HOOK_EXCEPTION)
        return {"done": False, "refusal": Refusal.STATE_UNAVAILABLE}


def _locale(asked):
    """The locale a request's words are in: the Interface language the window names - `system`
    included, which is Windows' - or, where it names none, the one this process resolved to."""
    return l10n.resolve(asked) if isinstance(asked, str) and asked else l10n.current()


def measure(runtime, measurement, thread=None, may_spend=False):
    """Run one measurement the person named, and hand back what was recorded (measure.py).

    The id has to be one of the M-list, or it is refused as an invalid request; running it opens
    a real one-turn session and writes to the source tree, so it is the person's own action, made
    from the Dashboard, and never a model's - no MCP tool reaches this.

    `thread` is an optional real throwaway conversation the person points it at. It has to be a
    string when given; whether it is a Codex thread id is checked in the harness, which never
    writes it into the record. `may_spend` (v0.6.14) is the person's second, explicit yes that MR may
    spend one real reset credit: a boolean when given, true only in as many words, and read by MR
    alone - without it MR opens no session and spends nothing."""
    try:
        which = Measurement(measurement)
    except ValueError:
        return {"done": False, "refusal": Refusal.INVALID_REQUEST}
    if which == Measurement.AM8:  # The source probe takes a binary pin, which this Codex request does not take.
        return {"done": False, "refusal": Refusal.INVALID_REQUEST}
    if (thread is not None and not isinstance(thread, str)) or type(may_spend) is not bool:
        return {"done": False, "refusal": Refusal.INVALID_REQUEST}
    try:
        summary = runtime.run_measurement(which, thread=thread, may_spend=may_spend)
    except Exception:
        return {"done": False, "refusal": Refusal.STATE_UNAVAILABLE}
    return dict(summary, done=True)


def measure_verdict(runtime, measurement, verdict, note):
    """Record a person's completion of a blocked measurement (measure-verdict, measure.py).

    After a probe leaves a verdict blocked, the person does the step in the Codex app and records
    what they saw here: a pass or a fail, and one closed note code. It appends the completion to
    the newest blocked record of that measurement for this Codex version, and is refused when the
    id, the verdict or the note is not one of the closed sets, or when there is no such record.
    The Dashboard's like `measure`, and reached by no MCP tool."""
    try:
        which = Measurement(measurement)
        chosen = Verdict(verdict)
        code = NoteCode(note)
    except ValueError:
        return {"done": False, "refusal": Refusal.INVALID_REQUEST}
    if which == Measurement.AM8 or chosen not in (Verdict.PASS, Verdict.FAIL):
        return {"done": False, "refusal": Refusal.INVALID_REQUEST}
    try:
        summary = runtime.complete_measurement(which, chosen, code)
    except Exception:
        return {"done": False, "refusal": Refusal.STATE_UNAVAILABLE}
    return dict(summary, done=True)


# ---------------------------------------------------------------------------- a model
def mcp(runtime, facts):
    request = facts.get("request")
    if request == "tools":
        return {"tools": TOOLS}
    tool, arguments = facts.get("tool"), facts.get("arguments")
    if request != "call" or tool not in tuple(McpTool) or not isinstance(arguments, dict):
        return DEFER
    declared = next(entry for entry in TOOLS if entry["name"] == tool)
    if set(arguments) - set(declared["inputSchema"]["properties"]):
        return {"refused": "unrecognized tool arguments"}
    arming = runtime.arming
    if tool == McpTool.LIST_ADVANCED_CAPABILITIES:
        listing = arming.listing()
        # Its choices' values, read-only; never its rules or samples, which only the Dashboard reads.
        shown = [dict({key: item[key] for key in ("id", "state", "since", "by", "reason", "departs_from",
                                                  "keep_on", "send_again", "notice")},
                      options={option["key"]: option["value"] for option in item["options"]})
                 for item in listing["capabilities"]]
        return {"summary": "%d advanced capabilit%s, %d on." % (
                    len(shown), "y" if len(shown) == 1 else "ies", listing["on"]),
                "data": {"capabilities": shown, "on": listing["on"]}}
    if tool == McpTool.DISARM_ADVANCED_CAPABILITY:
        capability = arguments.get("capability")
        result = _nothing_stays_chosen(runtime, arming.disarm(capability, actor=Actor.MCP), restart=False)
        if not result["done"]:
            return {"refused": "no advanced capability has that id"
                    if result["refusal"] == Refusal.UNKNOWN_CAPABILITY
                    else "the advanced state could not be changed"}
        return {"summary": "%s is %s." % (capability, "now off" if result["changed"] else "off"),
                "data": {"capability": capability, "state": ArmingState.OFF, "changed": result["changed"]}}
    result = _nothing_stays_chosen(runtime, arming.all_off(actor=Actor.MCP), restart=False)
    if not result["done"]:
        return {"refused": "the advanced state could not be changed"}
    return {"summary": "All advanced features are off (%d turned off)." % result["count"],
            "data": {"count": result["count"]}}
