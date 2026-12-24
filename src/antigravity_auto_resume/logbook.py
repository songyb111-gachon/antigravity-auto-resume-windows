"""Rotating local log. Only static reason codes, UUIDs and timestamps are written.

Prompt text, Codex error text, usage-account fields and secrets never reach
this module: the engine passes (thread_id, code, detail) where detail is an
interruption hash or an integer timestamp string.
"""
from __future__ import annotations

from datetime import datetime, timezone
import logging
import os
from logging.handlers import RotatingFileHandler
from pathlib import Path
import re
import sys

from . import machine
from .domain import ids, skips

LOGGER_NAME = "antigravity_auto_resume"
MAX_BYTES = 1_000_000
BACKUP_COUNT = 5
# A detail is printed if it is hex no longer than an interruption id, or a count of seconds.
_HEX = re.compile(r"[0-9a-f]{1,%d}\Z" % ids.INTERRUPTION_ID_LENGTH)
_DIGITS = re.compile(r"[0-9]{1,12}\Z")


def format_local(timestamp) -> str:
    """Unix seconds -> Windows local time with explicit UTC offset."""
    try:
        moment = datetime.fromtimestamp(float(timestamp), timezone.utc).astimezone()
    except (OverflowError, OSError, ValueError, TypeError):
        return "unknown-time"
    offset = moment.strftime("%z")
    return moment.strftime("%Y-%m-%d %H:%M:%S") + " " + offset[:3] + ":" + offset[3:]


class _PreservingRotatingHandler(RotatingFileHandler):
    def doRollover(self):
        if self.stream:
            self.stream.close()
            self.stream = None
        if self.backupCount > 0:
            try:
                free = next((index for index in range(1, self.backupCount + 1)
                             if not os.path.exists(self.baseFilename + "." + str(index))), None)
                if free is None:
                    free = self.backupCount
                    os.remove(self.baseFilename + "." + str(free))
                for index in range(free - 1, -1, -1):
                    source = self.baseFilename + ("." + str(index) if index else "")
                    if os.path.exists(source):
                        os.rename(source, self.baseFilename + "." + str(index + 1))
            except OSError:
                # A held file stops the move; the next rollover fills the gap without losing another backup.
                pass
        if not self.delay:
            self.stream = self._open()


def setup_logging(log_file: Path, *, console: bool = False, level: int = logging.INFO, mark: str = "") -> logging.Logger:
    """The watcher's log. `mark` (v0.6.26) begins every line a process other than the watcher writes through it - a
    health check's engine lines are not the watcher looking for its engine again."""
    logger = logging.getLogger(LOGGER_NAME)
    logger.setLevel(level)
    logger.propagate = False
    for handler in list(logger.handlers):
        logger.removeHandler(handler)
        handler.close()
    log_file = Path(log_file)
    log_file.parent.mkdir(parents=True, exist_ok=True)
    formatter = logging.Formatter("[%(asctime)s] " + mark.replace("%", "%%") + "%(message)s", "%Y-%m-%d %H:%M:%S")
    file_handler = _PreservingRotatingHandler(log_file, maxBytes=MAX_BYTES, backupCount=BACKUP_COUNT, encoding="utf-8")
    file_handler.setFormatter(formatter)
    logger.addHandler(file_handler)
    if console and sys.stderr is not None:
        stream = logging.StreamHandler(sys.stderr)
        stream.setFormatter(formatter)
        logger.addHandler(stream)
    return logger


def tail(path: Path, count: int) -> list[str]:
    try:
        with Path(path).open("r", encoding="utf-8", errors="replace") as stream:
            lines = stream.readlines()
    except OSError:
        return []
    count = max(0, int(count))
    return [line.rstrip("\r\n") for line in lines[-count:]] if count else []


# (state-or-code, reason) -> human message. Reason None matches any reason as fallback.
_MESSAGES = {
    ("usageLimitExceeded_detected", None): "usageLimitExceeded detected (interruption {detail12})",
    ("reset_expected", None): "reset expected at {detail_time}",
    ("reset_unknown_conservative_poll", None): "no reset timestamp available; conservative polling every {detail}s",
    ("blocking_limit_uncertain", None): "blocking limit bucket uncertain; live usage will be verified before resume",
    ("checking_eligibility", None): "checking eligibility",
    ("loaded", None): "loaded",
    ("queue_submission_started", None): "reserved interruption; submitting continuation via Antigravity relay",
    # The relay may have accepted a continuation even when its receipt was lost or changed.
    # None of these read or print stdout, stderr, the message or any error text.
    ("queue_receipt_exit_nonzero", None):
        "Antigravity relay exited without a confirmed receipt (exit code {detail}); delivery unknown, held for reconciliation",
    ("queue_receipt_empty_stdout", None):
        "Antigravity relay exited successfully without a receipt; delivery unknown, held for reconciliation",
    ("queue_receipt_unrecognized_stdout", None):
        "Antigravity relay returned an unrecognized receipt; delivery unknown, held for reconciliation",
    ("continuation_submitted", None): "continuation submitted",
    # v0.6.16-beta.3: the words for this time a person added for one waiting recovery (oncewords.py) - never the words.
    ("once_words_sent", None): "the words for this time go with this continuation, and are deleted",
    ("once_words_kept", None): "the words for this time could not be taken off; this continuation goes without them",
    ("once_words_unavailable", None): "the words for this time could not be checked; nothing is deleted",
    ("resume_confirmed", None): "resume confirmed",
    ("waiting_reset", None): "waiting for reset",
    ("waiting_poll", None): "waiting (no reset timestamp; conservative polling)",
    ("waiting_for_app", "desktop_app_unavailable"): "Antigravity Desktop or its relay not running; waiting",
    ("waiting_for_app", "app_server_unmatched"): "desktop app is running, but its relay could not be matched; waiting",
    # v0.6.26: and the engine set in Settings is not the one the app runs (update resilience, proposal 9).
    ("waiting_for_app", "app_server_unmatched:named_engine"):
        "desktop app is running a different engine from the one set in Settings; waiting until they match",
    ("waiting_for_loaded_thread", "notLoaded"): "notLoaded\nwaiting until Antigravity Desktop relay is on",
    ("waiting_for_loaded_thread", "loaded_state_unknown"): "loaded state unknown; waiting safely without queueing",
    ("waiting_for_loaded_thread", "held_by_other_session"):
        "open in a terminal; waiting until it is closed there",
    ("waiting_for_loaded_thread", "version_newer_than_engine"):
        "a newer version wrote this conversation than the one here; waiting until Antigravity is updated",
    ("waiting_for_loaded_thread", "loaded_recheck_failed"): "loaded re-check failed at dispatch time; waiting",
    ("waiting_for_usage", "usage_unavailable"): "usage still unavailable; waiting for reset",
    ("waiting_for_usage", "usage_unknown"): "usage status unknown; waiting without queueing",
    # v0.6.26: and which way the usage read broke, where the reading said (engine/impossible.py usage_reason).
    ("waiting_for_usage", "usage_probe_broken_answer"):
        "usage could not be read: Antigravity answered in a way this version does not know; waiting without queueing",
    ("waiting_for_usage", "usage_probe_broken_request"):
        "usage could not be read: Antigravity refused the usage request; waiting without queueing",
    ("waiting_for_usage", "usage_probe_broken_start"):
        "usage could not be read: Antigravity's usage helper did not answer; waiting without queueing",
    ("waiting_for_usage", "usage_recheck_failed"): "usage re-check failed at dispatch time; waiting",
    # v0.6.11: Wait for an internet connection (power.py), only when it is on.
    ("waiting_for_usage", "offline"): "Windows reports no internet connection; waiting without reading usage",
    ("waiting_retry", "queue_process_not_started"): "queue process did not start; retrying with bounded backoff",
    ("waiting_retry", "thread_submission_cooldown"): "recent submission on this thread; cooling down",
    ("waiting_retry", "daily_submission_cap"): "daily submission cap reached; deferring until the 24h window rolls over",
    ("submitting", "awaiting_delivery_receipt"): "awaiting delivery receipt",
    ("queued", None): "queued; awaiting delivery receipt",
    ("resumed", None): "resumed",
    ("submission_unknown", None): "submission outcome unknown; will NOT resend automatically ({reason})",
    ("superseded", "latest_turn_changed"): "latest turn changed; interruption superseded, no resume",
    ("superseded", "owned_queue_removed"): "undelivered continuation removed from queue; interruption superseded",
    ("failed", "daily_submission_cap"): "daily submission cap reached; giving up on this interruption",
    ("failed", "queue_launch_retry_limit"): "queue launch retry limit reached; giving up on this interruption",
    ("failed", "owned_queue_removed"): "undelivered continuation removed from queue; marked failed (no resend)",
    ("cancelled", "owned_queue_removed"): "undelivered continuation removed from queue; cancelled",
    ("cancelled", None): "cancelled",
    ("reconciliation_unavailable", None): "reconciliation unavailable this tick; no submission",
    ("detection_unavailable_no_submission", None): "Antigravity local state unavailable; detection skipped, no submission",
    ("eligibility_check_failed_no_submission", None): "eligibility check failed; no submission",
    ("would_send", None): "observe only: every other check passed; a continuation would have been sent now, and none was",
    # v0.6.14: P8's errand of the edition's plug raised; nothing else of the tick was lost.
    ("plug_errand_failed", None): "an advanced capability's errand failed; it was skipped this time",
    # v0.6.14: a record of the edition's plug's own (P2) - a message a person wrote - as core carried it out.
    ("plug_record_check_failed", None): "an advanced record could not be checked; nothing was sent",
    ("plug_record_would_send", None): "observe only: an advanced record would have been sent now, and none was",
    ("plug_record_released", None): "an advanced record was handed back before its send",
    ("plug_record_send_started", None): "an advanced record's send started",
    ("plug_record_sent", None): "an advanced record was sent",
    ("plug_record_not_started", None): "an advanced record's send never started; it waits again",
    # v0.6.15-beta: one taken back out of Codex's queue on a Cancel or a Pause, or one Codex would not give back.
    ("plug_record_withdrawn", None): "an advanced record was taken back before sending; nothing was sent",
    ("plug_record_withdraw_refused", None): "Antigravity did not give an advanced record back; it is left there, never sent again",
    # v0.6.14: a failure the edition's plug took up (domain/plug.py, P17); never in the standard edition.
    ("failure_taken_up", None): "failure of a kind recovered only on request taken up (interruption {detail12})",
    # v0.6.11: the two guards (guards.py), each only when it is on.
    ("held_by_guard_workspace_changed", None): "its task's workspace changed since it stopped; held for a person",
    ("held_by_guard_context_cost", None): "its conversation is over the context-cost limit; held for a person",
    ("task_changed_told", None): "its task's workspace changed since it stopped; its notice will say so",
    # v0.6.11: a needs-you notice, raised once; nothing is resumed for it.
    ("needs_you_notice", None): "needs a person; one notice raised (notice {detail12}), nothing resumed",
    ("needs_you_unavailable", None): "needs-you notices skipped this tick; nothing is sent either way",
    # v0.6.11: Ask after a long sleep (power.py), only when it is on.
    ("held_after_sleep", None): "{detail} waiting recoveries fell due while this PC slept; held for a person",
    # v0.6.12: the power action after usage-limit recoveries (runtime/afterwork.py), only once it is armed.
    ("power_armed", None): "power action armed in the Dashboard: {reason}; {detail} usage-limit recoveries open now",
    ("power_off", None): "power action turned off ({reason})",
    ("power_waiting", None): "power action waits: {reason}",
    ("power_countdown", None): "every usage-limit recovery has ended; {reason} in {detail}s unless stopped",
    ("power_countdown_ended", None): "power action countdown ended: {reason}",
    ("power_batch_ended", None): "usage-limit recoveries ended without the power action: {reason}",
    ("power_now", None): "power action now: {reason}",
    ("power_failed", None): "Windows refused the power action (error {detail})",
    ("power_file_invalid", None): "power-action.json cannot be read as written; treated as off",
    # v0.6.16-beta.3 (issue #27): how many failed turns a check saw, said when the number changes, and that
    # automatic recovery is off, said once each time it is found off (engine/detect.py).
    ("failed_turns_seen", None): "{detail} failed turn(s) seen since the look-back window opened",
    (skips.RECOVERY_OFF, None): "automatic recovery is off; no failed turn is taken up until it is on again",
    ("not_taken_up_more", None): "{detail} more failed turns were not taken up; the Diagnostics check says why for each",
}

# v0.6.16-beta.3 (issue #27): why a failed turn was not taken up, said once per turn and reason
# (engine/detect.py). Codes, ids and a kind word Codex uses (skips.kind) only.
SKIPPED = "not_taken_up"
SKIP_WORDS = {
    skips.BEFORE_WINDOW: "it completed before the look-back window (automatic recovery turned on, minus the look-back)",
    skips.NEWER_TURN: "a newer turn came after it in its conversation",
    skips.OTHER_KIND: "its conversation is not a desktop conversation of a person's own",
    skips.UNKNOWN_CONVERSATION: "Antigravity knows no conversation by its id",
    skips.CONTINUED_ELSEWHERE: "its conversation goes on under another id",
    skips.NOT_RECOVERED: "it is not a kind of failure this recovers",
    skips.CATEGORY_OFF: "recovery of this kind is turned off in Settings",
    skips.CONVERSATION_OFF: "recovery is turned off for its conversation",
    skips.RECOVERY_OFF: "automatic recovery is off",
    skips.INTERRUPTED_APP_RESUMES: "Antigravity resumes this interrupted turn when it starts",
    skips.CONVERSATION_NOT_IDLE: "the conversation is still active",
    skips.NOT_FULLY_IDLE: "the conversation is not fully idle",
    skips.BACKGROUND_TASKS: "background tasks are still running",
    skips.TERMINATION_NOT_ERROR: "the Desktop has not recorded an error termination",
    skips.PROJECTION_STALE: "the Desktop's conversation history has not caught up",
}
# The line `skipped` writes, as the Diagnostics check reads it back (checkup.py).
SKIP_LINE = re.compile(r"(?:thread (?P<thread>\S+): )?failed turn (?P<turn>\S+) not taken up \((?P<reason>[a-z_]+)"
                       r"(?:: (?P<kind>[A-Za-z0-9_. -]{1,48}))?\)")


def skipped(thread_id, turn_id, reason, kind=None) -> str:
    """The one line for a failed turn not taken up: its conversation, the turn, the reason's code and words."""
    if reason not in SKIP_WORDS:
        reason = skips.UNKNOWN_CONVERSATION if reason is None else "other"
    turn = turn_id if ids.is_uuid(turn_id) else "?"
    said = reason + (": " + kind if isinstance(kind, str) and re.fullmatch(r"[A-Za-z0-9_. -]{1,48}", kind) else "")
    prefix = "thread " + thread_id + ": " if ids.is_uuid(thread_id) else ""
    return "%sfailed turn %s not taken up (%s): %s" % (prefix, turn, said, SKIP_WORDS.get(reason, "unspecified"))


def _safe_detail(detail) -> str:
    if detail is None:
        return ""
    text = str(detail)
    if _HEX.fullmatch(text) or _DIGITS.fullmatch(text):
        return text
    return "?"


def render(thread_id, code, reason, detail=None) -> str:
    """One line for one transition or event, with the reason for it whenever there is one.

    A (state, reason) pair that has been given words keeps them: those words say the
    reason better than its code would, and appending the code beside them would read like
    two reasons. Everything else - a general message for the state, or no message at all -
    gets the reason added, because a line that says only what a record became sends its
    reader back to the source for why.
    """
    template = _MESSAGES.get((code, reason))
    if template is None:
        template = _MESSAGES.get((code, None), str(code))
        if reason and "{reason}" not in template:
            template += " ({reason})"
    safe_detail = _safe_detail(detail)
    values = {
        "detail": safe_detail,
        "detail12": safe_detail[:12],
        "detail_time": format_local(int(safe_detail)) if _DIGITS.fullmatch(safe_detail) else "unknown-time",
        "reason": reason if isinstance(reason, str) and re.fullmatch(r"[A-Za-z0-9_]{1,80}", reason) else "unspecified",
    }
    text = template.format(**values)
    prefix = ""
    if ids.is_uuid(thread_id):
        prefix = "thread " + thread_id + ": "
    return "\n".join(prefix + line for line in text.split("\n"))


# Which of the engine's two logging shapes a code is: a state transition, whose second
# argument is the reason for it, or an event, whose second argument is a detail. This was
# a hand-written list of 13 names and the state machine has 27, so for the other 14 -
# every outcome of a recovery turn among them - the reason arrived in the detail slot,
# where no template prints it, and the line came out as the bare state name. Derived from
# the state machine now, so a state added there is a state here on the same commit.
STATE_CODES = frozenset(machine.STATES)


class EngineLog:
    """Callable adapter with the engine's (thread_id, code, detail) signature."""

    def __init__(self, logger: logging.Logger):
        self.logger = logger
        self._said = None          # the (turn, reason) pairs the log already holds a skip line for

    # v0.6.16-beta.3: how much of the log is read back, once, for the skip lines a watcher before this one wrote.
    SAID_BYTES = 2 * 1024 * 1024

    def _already_said(self) -> set:
        """The (turn, reason) of every skip line in the end of the log files this logger writes, read once: so a
        watcher started again does not say again what the one before it said (engine/detect.py)."""
        if self._said is None:
            self._said = set()
            for handler in self.logger.handlers:
                name = getattr(handler, "baseFilename", None)
                for path in ([Path(name + ".1"), Path(name)] if name else []):
                    try:
                        with path.open("rb") as stream:
                            stream.seek(max(0, stream.seek(0, 2) - self.SAID_BYTES))
                            text = stream.read().decode("utf-8", errors="replace")
                    except OSError:
                        continue
                    for found in SKIP_LINE.finditer(text):
                        self._said.add((found.group("turn"), found.group("reason")))
        return self._said

    def __call__(self, thread_id, code, detail=None):
        # Engine transitions call log(thread, state, reason); events call log(thread, code, detail).
        if code == SKIPPED and isinstance(detail, tuple) and len(detail) == 3:
            said = self._already_said()
            if (detail[0], detail[1]) not in said:
                said.add((detail[0], detail[1]))
                self.logger.info(skipped(thread_id, *detail))
            return
        reason = None
        if code in STATE_CODES:
            reason, detail = (detail if isinstance(detail, str) else None), None
        for line in render(thread_id, code, reason, detail).split("\n"):
            self.logger.info(line)
