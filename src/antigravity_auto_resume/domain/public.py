"""One record, as every interface shows it: one code, one reason, and what is on top of it.

A closed vocabulary throughout. A surface never reads a stored state, a category or a gate
vector directly - it reads `describe`, and what it may then show is the list of values these
names are drawn from, which is why nothing here reads settings or the clock.
"""
from __future__ import annotations

import re

from .vocabulary import (Actor, EventCode, GateName, GateResult, HoldKind, HomeState, ImportanceTier,
                         Overlay, Page, PublicCode, ReasonCode, RecordState, TurnStatus,
                         WithdrawReason)
from .states import CLAIMED, IN_FLIGHT, OBSERVING, TERMINAL, WAITING, waiting_state
from ..failures import TAG_SHAPE
# v0.6.19: whether a value is a conversation id, for a surface that puts one on a command line (ui/tray/dashboard.py).
from .ids import is_interruption_id, is_uuid  # noqa: F401


# ---------------------------------------------------------------------------- reasons
WITHDRAW_REASONS = frozenset(WithdrawReason)
SUPERSEDE_WITHDRAWALS = frozenset({"superseded", "superseded_by_user", "user_queued_input"})
# Taken back because nothing may go to Codex for now - a Pause, or (v0.6.11) Observe only - and so
# handed back to waiting once nothing ran; the same two over an uncertain submission end it final.
# v0.6.15-beta: and one queued for when its conversation is opened (P16's QUEUE_FOR_OPEN), taken back when the plug
# no longer keeps it there or 30 days and an hour passed, or when the conversation was opened and Codex did not
# deliver it: given back to waiting once nothing ran, to go the ordinary way.
RELEASABLE_WITHDRAWALS = frozenset({"paused", "observe_only", "window_ended", "not_delivered_on_open"})
# v0.6.16-beta.4: what a continuation sent to another Codex session (P16's TO_SESSION, engine/tosession.py) is taken
# back for, and the word every schema-5 reader knows each is stored as - both releasable alike (the review's blocker 2).
SESSION_WITHDRAWALS = {"session_ended": "window_ended", "session_expired": "not_delivered_on_open"}
# The reasons a withdrawal waits on while a later turn is not yet knowable - it may be the item running: foropen's
# not_delivered_on_open (v0.6.15-beta), and every one of a continuation sent to another session.
UNDETERMINED_WAITS = frozenset({"not_delivered_on_open", "expired", *SESSION_WITHDRAWALS})
TURN_STATUSES = frozenset(TurnStatus)
# v0.6.15-beta: what a watcher found of each Codex home it is set to watch (runtime/homes.py).
HOME_STATES = tuple(HomeState)
ACTORS = frozenset(Actor)
# Schema 4 (v0.6.11). Why a record waits for a person (`interruptions.hold`), and how much a
# conversation asks first (`threads.tier`). Neither is ever set at the defaults: a record with no
# hold and a conversation with no tier are what every record and conversation were until then.
HOLDS = frozenset(HoldKind)
IMPORTANCE_TIERS = tuple(ImportanceTier)
# The hold each tier puts on an interruption of its conversation: Ask me first waits for a person to
# let it continue, and Only notify me as well. Resume automatically and the objection window hold
# nothing - the window is a time (`not_before`), not a person.
_TIER_HOLDS = {ImportanceTier.ASK_FIRST: HoldKind.ASK, ImportanceTier.NOTIFY_ONLY: HoldKind.NOTIFY_ONLY}


def hold_for_tier(tier):
    """The hold `tier` puts on an interruption, or None: every tier but the two that ask a person."""
    return _TIER_HOLDS.get(tier) if isinstance(tier, str) else None

# Every reason the engine or the store writes. The journal stores only these; anything
# else is recorded as "other" rather than refused, because a journal entry must never
# be the thing that stops a state change from committing.
REASONS = frozenset(ReasonCode)

EVENT_CODES = frozenset(EventCode)
# Bits for `events.flags`. Integers only: nothing a person wrote can be stored here.
FLAG_AFTER_USER_WORK = 1
FLAG_USER_JOINED = 2
FLAG_WITHDRAW_DELETED = 4
FLAG_LEGACY = 8


def event_code(value) -> str:
    return value if isinstance(value, str) and value in EVENT_CODES else "other"


def reason_code(value):
    if value is None:
        return None
    return value if isinstance(value, str) and value in REASONS else "other"


def actor_code(value) -> str:
    return value if isinstance(value, str) and value in ACTORS else "engine"


def turn_status(value) -> str | None:
    if value is None:
        return None
    return value if isinstance(value, str) and value in TURN_STATUSES else "other"


# ------------------------------------------------------------------------ public codes
WAITING_CODES = frozenset({
    "waiting_reset", "waiting_usage", "waiting_thread", "scheduled", "failed_retryable",
})
PUBLIC_CODES = frozenset(PublicCode)
_DIRECT = {
    "waiting_reset": "waiting_reset", "waiting_poll": "waiting_reset",
    "waiting_for_usage": "waiting_usage",
    "waiting_for_app": "waiting_thread", "waiting_for_loaded_thread": "waiting_thread",
    "waiting_backoff": "scheduled",
    "queued": "submitted", "withdrawn_unconfirmed": "withdrawing",
    "turn_started": "turn_running", "turn_completed": "turn_finishing",
    "recovered": "recovered", "completed_no_progress": "no_progress",
    "handed_over": "handed_over", "recovery_turn_failed": "recovery_failed",
    "stopped_by_user": "stopped_by_user", "outcome_unverified": "outcome_unverified",
    "resumed": "delivered_legacy", "cancelled": "cancelled",
    "superseded": "superseded", "superseded_by_user": "superseded",
    "retry_budget_exhausted": "exhausted", "no_progress_exhausted": "exhausted",
    # `failed` is always final. Whether attempts "remain" is a setting, and a setting
    # must never change what an already-stopped record claims to be.
    "failed": "failed_terminal", "terminal_failure": "failed_terminal",
    "submission_unknown": "submission_unknown",
}


def public_code(record: dict) -> str:
    """The one public code for a stored record. Never reads settings."""
    state = record.get("state")
    if state == "waiting_retry":
        return ("failed_retryable" if record.get("last_error") == "queue_process_not_started"
                else "scheduled")
    if state == "submitting":
        if record.get("last_error") == "awaiting_delivery_receipt" or record.get("queue_id"):
            return "submitted"
        return "submission_claimed"
    return _DIRECT.get(state, "outcome_unverified")


def eligible_at(record: dict):
    """When a waiting record is next looked at: its schedule, or a later usage reset, or a
    later time a person postponed it to (`not_before`, schema 4), whichever is last.

    None for a record held for a person (`hold`, schema 4) as for one that is not waiting: no
    time will send it, only a person letting it continue, so no surface may say its time has
    come or that it is being checked (J7)."""
    if record.get("state") not in WAITING or record.get("hold") is not None:
        return None
    return max(record.get("next_retry_at") or 0, record.get("reset_at") or 0,
               record.get("not_before") or 0) or None


def own_postponement(record: dict, now=None):
    """The time a person postponed `record` to, or None (v0.6.11): its `not_before` when that is past
    the end of its objection window (`objection_until`), which the engine writes there as well and no
    person can take away. With `now`, only a postponement still ahead of it."""
    until = record.get("not_before")
    if until is None or until <= (record.get("objection_until") or 0):
        return None
    return None if now is not None and until <= now else until


def public_reason(record: dict):
    """The reason shown next to the code. A closed vocabulary; never free text."""
    if record.get("state") == "no_progress_exhausted":
        return "no_progress_budget"
    return reason_code(record.get("last_error"))


# The settings window's pages, in the order it shows them: the ones a notification's button
# or the icon may open it on. A closed list, because the page is spliced into a command line -
# nothing else may ever reach it, whatever a caller passes.
PAGES = tuple(Page)


# ----------------------------------------------------------------------------- overlays
OVERLAYS = tuple(Overlay)


def _unmatched(reason) -> bool:
    """Whether a reason is the app's server not matched (#58's follow-up), or one of its kinds - v0.6.26's
    "app_server_unmatched:named_engine" (update resilience #9): each a reason this product writes (REASONS)."""
    return (isinstance(reason, str) and reason in REASONS
            and (reason == ReasonCode.APP_SERVER_UNMATCHED or reason.startswith(ReasonCode.APP_SERVER_UNMATCHED + ":")))


def overlays(record: dict, *, enabled=True, thread_enabled=True, watcher=None) -> list:
    """Circumstances that change what a record will do next, without changing it.

    `cancel_pending` applies to anything still running. The rest apply only to a
    record that has not been sent: telling someone a sent message is "paused" would be
    a promise nothing can keep.
    """
    found = []
    state = record.get("state")
    if record.get("cancel_requested") and state not in TERMINAL:
        found.append("cancel_pending")
    if state not in WAITING:
        return found
    if not enabled:
        found.append("paused")
    if not thread_enabled:
        found.append("thread_disabled")
    # v0.6.11: it waits for a person (schema 4's hold) - its conversation asks first or only
    # notifies - and nothing is sent for it until one lets it continue. Read from the record, as
    # the two above are read from the switches: never from a setting or the clock.
    if record.get("hold") is not None:
        found.append("held")
    # #58's follow-up: the last look found the app open and no server of its matched. Nothing goes on by itself until
    # Codex or this product changes, so it asks for a person - while the watcher would act on it at all.
    elif _unmatched(record.get("last_error")) and enabled and thread_enabled:
        found.append("app_server_unmatched")
    watcher = watcher or {}
    if watcher.get("engine_state") == "incompatible":
        found.append("compatibility_blocked")
    elif watcher.get("engine_state") == "failed_here":
        # The data vouches for this Codex version and a check here failed: this computer, not the version.
        found.append("compatibility_failed_here")
    if watcher.get("running") is False:
        found.append("engine_unavailable")
    elif watcher.get("running") is True and watcher.get("ticking") is False:
        found.append("watcher_not_ticking")
    # v0.6.26: the watcher's own judge found that recovery cannot work here (engine/impossible.py) - Codex changed how it
    # runs, or cannot be read - while it runs and ticks: nothing goes on by itself until Codex or this product changes.
    elif watcher.get("running") is True and blocked(watcher) is not None:
        found.append("codex_changed")
    return found


def blocked(watcher):
    """The self-check word a watcher view carries (WORDS), or None."""
    check = (watcher or {}).get("self_check") if isinstance(watcher, dict) else None
    word = check.get("blocked") if isinstance(check, dict) else None
    return word if word in WORDS else None


def describe(record: dict, **surroundings) -> dict:
    """Everything an interface needs to show one record, as stable machine values."""
    return {
        "code": public_code(record),
        "reason": public_reason(record),
        "eligible_at": eligible_at(record),
        "overlays": overlays(record, **surroundings),
        "terminal": record.get("state") in TERMINAL,
    }


# -------------------------------------------------------------------------------- gates


# ----------------------------------------------------------------------- the watcher's self-check (v0.6.26)
# Whether recovery cannot work here, as the watcher's judge of its own looks says it (engine/impossible.py):
# "recovery_blocked:<rule>" or "detection_blocked:<rule>", in the order one is said where several hold.
DETECTION_RULES = ("engine_missing", "history_unreadable")
RECOVERY_RULES = ("held_elsewhere", "locks_unread", "stale_database", "usage_protocol")
WORDS = tuple("detection_blocked:" + rule for rule in DETECTION_RULES) + tuple(
    "recovery_blocked:" + rule for rule in RECOVERY_RULES)
SELF_CHECK_FORMAT = "antigravity-auto-resume/selfcheck/1"
# A version this product names - Codex's, where it runs in a layout this version has not been tested on, or this
# product's own it was updated from (#6, #11): letters, digits, dots and hyphens, at most this long.
VERSION_MAX = 32
_VERSION = re.compile(r"[0-9A-Za-z][0-9A-Za-z.\-]{0,%d}" % (VERSION_MAX - 1))
_TOKEN = re.compile(r"(?<![0-9A-Za-z.\-])[0-9][0-9A-Za-z.\-]*")


def version_word(text):
    """The version a text names, as the self-check keeps one, or None: the text itself where it is one and has a digit,
    or else its first word that starts with a digit - "codex-cli 0.171.0-alpha.13", `codex --version`'s line, is 0.171.0-alpha.13
    (fourth round A4: where the app's version cannot be read, the engine's stands in)."""
    if not isinstance(text, str):
        return None
    if _VERSION.fullmatch(text) and any(each.isdigit() for each in text):
        return text
    found = _TOKEN.search(text[:256])
    return found.group(0) if found and _VERSION.fullmatch(found.group(0)) else None


def self_check_note(started_at, word, unknown=None, layout=None, updated_from=None) -> dict:
    """What the watcher writes beside its heartbeat (Paths.self_check_file): the watcher it is of, by when it started;
    the word; the newest error code Codex reported that this version does not know, with how many in the last day
    (#10); Codex's version where it runs in a layout this version has not been tested on (#6); and the version of this
    product it was updated from, where no look since has paired a server and that version's did (#11). Closed words, a
    code of failures.TAG_SHAPE's, a count and versions: nothing else."""
    return {"format": SELF_CHECK_FORMAT, "started_at": float(started_at), "blocked": word if word in WORDS else None,
            "unknown_error": unknown, "layout_untested": layout, "updated_from": updated_from}


def self_check(value, started_at):
    """The self-check a reader may show, from what the file held, or None: only of the watcher that runs now (its
    `started_at` the heartbeat's), and only what self_check_note writes - {"blocked", "unknown_error",
    "layout_untested", "updated_from"}, each None where it says nothing."""
    if (not isinstance(value, dict) or value.get("format") != SELF_CHECK_FORMAT
            or not isinstance(started_at, (int, float)) or isinstance(started_at, bool)
            or not isinstance(value.get("started_at"), (int, float)) or value["started_at"] != float(started_at)):
        return None
    word = value.get("blocked") if value.get("blocked") in WORDS else None
    unknown = value.get("unknown_error")
    unknown = ({"code": unknown["code"], "count": unknown["count"]}
               if isinstance(unknown, dict) and isinstance(unknown.get("code"), str)
               and TAG_SHAPE.fullmatch(unknown["code"]) and type(unknown.get("count")) is int
               and 0 < unknown["count"] < 10 ** 6 else None)
    layout, updated = (found if isinstance(found, str) and _VERSION.fullmatch(found) else None
                       for found in (value.get("layout_untested"), value.get("updated_from")))
    if word is None and unknown is None and layout is None and updated is None:
        return None
    return {"blocked": word, "unknown_error": unknown, "layout_untested": layout, "updated_from": updated}
