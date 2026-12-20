# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""A person's queued messages at P2: which one of each conversation is due, and what becomes of one that is late.

The part of the prompt queue that is the same wherever its messages go (v0.1.2): engine/promptqueue.py is v0.6.26's,
with its pictures and Codex's own queue; engine/messages.py is Antigravity's."""
from __future__ import annotations

import secrets

from antigravity_auto_resume import continuation
from antigravity_auto_resume.domain import ids
from antigravity_auto_resume.domain.plug import DEFER

from ..vocabulary import PromptEvery, PromptReason, PromptState, PromptTrigger, RecordState

CAPABILITY = "prompt_queue"
LONG = "long_reset_message"
SHORT_LIMIT = 2000
DUE_FOR = 86400
# How far apart a series' occurrences fall (state/prompts.PERIODS, which the state's moves read the same way).
PERIODS = {PromptEvery.DAY: 86400, PromptEvery.WEEK: 7 * 86400}


def handed(row) -> dict | None:
    """What core is handed of one prompt's occurrence (P2: plughands.records_of), or None for one not to hand."""
    key = row.get("record_id")
    if key is None or row["state"] not in (PromptState.READY,):
        return None
    own = {"record_id": key, "thread_id": row["thread_id"], "marker": ids.short_marker(key), "purpose": "message",
           "ordinal": None}
    if row["record_state"] == RecordState.IN_FLIGHT:
        return dict(own, state="in_flight", words=None, sent_at=row.get("sent_at") or row.get("launching_at"),
                    queue_id=row.get("queue_id"), withdraw=bool(row.get("withdraw")))
    if row["record_state"] == RecordState.WAITING and row["words"]:
        return dict(own, state="waiting", words=row["words"], sent_at=None, queue_id=None, withdraw=False)
    return None


def could_go(row, queue) -> float:
    """When a ready occurrence could first go (v0.6.23, finding B2), which its day before it expires counts from: when it
    fell due, or later where only the product's own pace kept it - the end of the last prompt before it in its
    conversation (only the first still to go is handed), or the last time the claim's pace held it (its record's
    `waiting_since`, state/resets.paced_wait). Anything else that keeps it - the PC off, the app not running, the
    conversation not open - moves none of these, so it still expires a day after it fell due."""
    ended = [other["finished_at"] for other in queue
             if other["position"] < row["position"] and other.get("finished_at") is not None]
    return max([row["due_at"], row.get("waiting_since") or row["due_at"]] + ended)


def words_problem(words, long_on) -> bool:
    """Whether `words` are no message of a person's that core sends: empty, product text, a marker, or longer than
    2,000 characters while Longer messages is off (what one continuation carries while it is on)."""
    try:
        continuation.validate_prompt(words)
    except Exception:
        return True
    return not long_on and len(words) > SHORT_LIMIT


class Queue:
    """The capability's code: its hook at P2. `bind` gives it its view of the state (state.Scoped)."""
    __slots__ = ("paths", "_scoped")

    def __init__(self, paths):
        self.paths = paths
        self._scoped = None

    def bind(self, scoped):
        self._scoped = scoped

    def records(self, view):
        """P2: each conversation's first prompt still to go, made due and handed with its words where it is due."""
        scoped = self._scoped
        if scoped is None:
            return DEFER
        handle = scoped.prompts
        if not handle.on():
            return DEFER
        try:
            rows = handle.prompts(pending=None)
        except Exception:
            return DEFER
        now = handle.now()
        self._sweep(rows)
        long_on = scoped.armed(LONG)
        found, by_thread = [], {}
        for row in rows:
            by_thread.setdefault(row["thread_id"], []).append(row)
        for thread, queue in by_thread.items():
            try:
                record = self._first(handle, view, thread, queue, now, long_on)
            except Exception:
                continue
            if record is not None:
                found.append(record)
        return found or DEFER

    def watched_due(self, view):
        """While watched (v0.6.16-beta.3, runtime.Runtime._watched_records): the prompt id of each conversation's first
        prompt still to go that `_first` would make due and hand now, decided from the stored rows alone - nothing is
        written, cancelled, held, caught up or made due."""
        scoped = self._scoped
        if scoped is None:
            return []
        handle = scoped.prompts
        rows = handle.prompts(pending=None)
        now = handle.now()
        long_on = scoped.armed(LONG)
        found, by_thread = [], {}
        for row in rows:
            by_thread.setdefault(row["thread_id"], []).append(row)
        for thread, queue in by_thread.items():
            pending = [row for row in queue if row["state"] in (PromptState.WAITING, PromptState.READY)]
            if not pending or pending[0]["record_state"] == RecordState.IN_FLIGHT:
                continue
            row = pending[0]
            if view.thread_enabled(thread) is False or row["words"] is None or words_problem(row["words"], long_on):
                continue
            if row["depends"]:
                before = [other for other in queue if other["position"] < row["position"]]
                last = before[-1] if before else None
                if last is not None and (last["state"] in (PromptState.WAITING, PromptState.READY, PromptState.HELD)
                                         or last["reason"] != PromptReason.DELIVERED):
                    continue
            due = row["due_at"] if row["due_at"] is not None else now
            if now >= due and not self._waits(row, view):
                found.append("%s:%d" % (row["prompt_id"], int(due)))
        return found

    def _first(self, handle, view, thread, queue, now, long_on):
        """The record to hand of `thread`'s first prompt still to go, or None."""
        pending = [row for row in queue if row["state"] in (PromptState.WAITING, PromptState.READY,
                                                            PromptState.HELD)]
        if not pending:
            return None
        row = pending[0]
        if row["state"] == PromptState.HELD or row["record_state"] == RecordState.IN_FLIGHT:
            return None                                  # held for the person, or core's to watch (runtime.records)
        if view.thread_enabled(thread) is False:
            handle.end(PromptReason.CONVERSATION_OFF, thread_id=thread)
            return None
        if row["words"] is None or words_problem(row["words"], long_on):
            handle.change(row["prompt_id"], state=PromptState.CANCELLED, reason=PromptReason.TOO_LONG,
                          finished_at=now)
            return None
        if row["state"] == PromptState.READY:
            if row["due_at"] is not None and now - could_go(row, queue) >= DUE_FOR:
                return self._expired(handle, row, now)
            if self._held(handle, row, view)[0]:
                return None
            return handed(row)
        if row["depends"]:
            before = [other for other in queue if other["position"] < row["position"]]
            last = before[-1] if before else None
            if last is not None and last["state"] in (PromptState.WAITING, PromptState.READY, PromptState.HELD):
                return None
            if last is not None and last["reason"] != PromptReason.DELIVERED:
                handle.change(row["prompt_id"], state=PromptState.HELD, reason=PromptReason.DEPENDENCY_FAILED)
                self._count("held")
                return None
        due = row["due_at"] if row["due_at"] is not None else now
        if now < due:
            return None
        held, lapses = self._held(handle, row, view)
        if held:
            # v0.6.23 (M1): one whose pictures cannot go is used as expired a day on, a series too - it goes on to its
            # next occurrence, never holding its conversation's queue for good. A series a running turn holds is caught
            # up once that turn ends, as before.
            if lapses and now - due >= DUE_FOR:
                return self._expired(handle, row, now)
            return None
        if row["trigger"] == PromptTrigger.RECURRING:
            due = self._catch_up(handle, row, due, now)
            if due is None:
                return None
        key = secrets.token_hex(32)
        if not handle.occur(row["prompt_id"], key, thread, due):
            return None
        self._count("due")
        fresh = handle.prompt(row["prompt_id"])
        return handed(fresh) if fresh is not None else None

    def _waits(self, row, view) -> bool:
        """Whether something of `row`'s conversation holds it now: nothing is written."""
        raise NotImplementedError

    def _held(self, handle, row, view) -> tuple:
        """(whether `row` is held this tick, whether one held a day after it fell due is used as expired)."""
        raise NotImplementedError

    def _sweep(self, rows) -> None:
        """What is kept beside the prompts and belongs to none still to go, removed."""

    def _catch_up(self, handle, row, due, now):
        """A series' latest occurrence that fell, the earlier ones that fell while nothing ran counted as used
        (`missed`): when that one is due, or None where the series ended."""
        period = PERIODS[row["every"]]
        late = int((now - due) // period)
        if late <= 0:
            return due
        used = min(row["sent_count"] + late, row["occurrences"])
        latest = due + late * period
        if used >= row["occurrences"] or (row["until"] is not None and latest > row["until"]):
            handle.change(row["prompt_id"], state=PromptState.DONE, reason=PromptReason.MISSED, sent_count=used,
                          finished_at=now)
            self._count("missed")
            return None
        handle.change(row["prompt_id"], sent_count=used, due_at=latest)
        self._count("missed")
        return latest

    def _expired(self, handle, row, now):
        """An occurrence not sent a day after it fell due: used, as expired - a series waits for its next - and its record,
        which no move of core's will end now, dropped (v0.6.23, M3: a waiting record is never pruned)."""
        if row["record_id"] is not None:
            handle.drop(row["record_id"])
        period = PERIODS.get(row["every"]) if row["trigger"] == PromptTrigger.RECURRING else None
        used = row["sent_count"] + 1
        following = None if period is None else row["due_at"] + period
        if following is None or used >= row["occurrences"] or (row["until"] is not None and following > row["until"]):
            handle.change(row["prompt_id"], state=PromptState.DONE, reason=PromptReason.EXPIRED, sent_count=used,
                          finished_at=now)
        else:
            handle.change(row["prompt_id"], state=PromptState.WAITING, reason=PromptReason.EXPIRED, sent_count=used,
                          record_id=None, due_at=following)
        self._count("expired")
        return None

    def _count(self, code) -> None:
        try:
            self._scoped.count(code)
        except Exception:
            pass
