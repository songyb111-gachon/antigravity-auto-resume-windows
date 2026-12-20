# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""A message of a person's own, sent to the conversation they picked when the window they picked resets
(v0.6.14): reset_message, at P8, P2 and P3.

The standard edition sends one thing of its own: a continuation, from its own templates or the Custom
message, for a recovery that is due (A26, C4). With this on, a person writes a message in the Dashboard
for one conversation that is switched on, and picks an occasion - "when the next 5-hour limit resets",
"the 3rd reset from now", "when the weekly limit resets" (engine/resetwatch.py) - and when that window
resets, core sends it, once, as it sends its own continuations: through its gates, its one claim and its
one send, with the record's marker after a blank line (engine/plugrecords.py, P2). It goes exactly as
typed: nothing is filled in, and it is at most 2,000 characters unless Longer reset messages is on
(A27's bound, departed from only there).

* P8, the errand: the usage windows counted - core's own reading, and this edition's where one is due -
  and the rules adopted (engine/resetwatch.py).
* P2: first the windows closed by time, with no reading, so a message is due at the very tick its window
  closes; then every message due is handed core with its words, and every one in flight, to be watched.
  One whose conversation is found switched off is cancelled (H5: the switch itself cancels it, as it
  happens, runtime.conversation_off - this is for what that could not write); one unsent eight days after
  it was written, or a day after it fell due, has expired. Either way its words go. The day counts on from the last
  time the claim's pace held it (v0.6.23, finding B2: twenty a day, four a conversation - `waiting_since`,
  state/resets.paced_wait), so all fifty that may wait are sent, twenty a day, and none expires for that pace.
  From v0.6.26 (review V1) one due in a conversation usage_pause stopped, whose continuation after that window's reset
  waits there, is not handed to core: the app paused that queue, and the stop's own turn after the reset carries the
  message in that continuation's place (`carried_by_stop`, engine/usagestop.py) - whatever window the message was
  written for (audit4 B3, the owner's answer of 2026-11-23: "carry it at the stop's own turn"). While the stop holds it,
  it does not expire, and its day counts on from the hold's end (`_held_by_stop`).
* P3 `usage`: a core record of the same conversation is held while one of its messages is due or in
  flight, and while one counts for the very reset that record waits for - so when a continuation and the
  person's message wait for the same reset, only the message is sent, in the continuation's place (the
  owner's answer); a newer user turn then supersedes core's record (A17). Held at most thirty minutes
  after the message fell due (HOLD_FOR): one that cannot go by then holds no recovery longer (H7).

The runtime keeps what core tells it at P14 (runtime.py): sent, the words are gone; delivered, done;
unproven a day after it was sent, done as unknown, and the capability turns itself off (K7). The words
leave the disk at the send's start, at a cancel, at expiry, when the conversation is switched off (at the
switch itself: runtime.conversation_off) and when the capability is turned off - watched, it keeps them (v0.6.16-beta.3) - (at the move
itself, state/resets.end_pending, and at the sweep for a policy that reads it down, arming.py); the file
refuses words on a finished rule (state/schema.py). They never reach a log, the journal, diagnostics, a
notification, the status, MCP or a golden.
"""
from __future__ import annotations

from antigravity_auto_resume import failures
from antigravity_auto_resume.domain.plug import DEFER, Alternative

from ..codex import credits
from ..vocabulary import ContinuationKind, Measurement, RecordState, RuleState
from .resetsend import (CAPABILITY, DUE_FOR, HOLD_FOR, KEEP_FOR, LONG, SHORT_LIMIT, USAGE, MessageAtReset,  # noqa: F401
                        handed)
from .resetwatch import TOL, Watch

# v0.6.26 (review V1): the forced stop near a usage limit (engine/usagestop.py), whose turn after the reset carries a
# message due in a conversation it stopped.
PAUSE = "usage_pause"


def carried_by_stop(rule, stops) -> bool:
    """Whether a message due is the forced stop's turn to carry (v0.6.26, review V1; the owner's answer of 2026-11-22,
    "the reset message only"): usage_pause stopped its conversation and that stop's continuation after the reset still
    waits there (`stops`, usage_pause's continuations still to go in that conversation). The app paused that
    conversation's queue, and only the turn that continuation starts lets it go (codex/ipc.py, MIPC): queued by core, the
    message would sit there until that turn, behind the product's own continuation. So it is not handed to core; the
    stop's turn after the reset carries its words in that continuation's place, once (engine/usagestop.py) - for a
    message of either window (audit4 B3, the owner's answer of 2026-11-23: "carry it at the stop's own turn"), which then
    waits for the stop's window. One that fell due before the stop is not that turn's to carry."""
    due = rule.get("due_at")
    if not isinstance(due, (int, float)) or isinstance(due, bool):
        return False
    return any(stop.get("capability") == PAUSE and stop.get("kind") == ContinuationKind.AFTER_RESET
               and stop.get("thread_id") == rule.get("thread_id")
               and stop.get("finished_at") is None and stop.get("record_state") == RecordState.WAITING
               and isinstance(stop.get("created_at"), (int, float))
               and due >= stop["created_at"] for stop in stops)


class _Errand:
    __slots__ = ("code", "view")

    def __init__(self, code, view):
        self.code, self.view = code, view

    def run(self, guard):
        return self.code.look(self.view)


class ResetMessage(MessageAtReset):
    """The capability's code: its hooks at P8, P2 and P3. `bind` gives it its view of the state."""
    __slots__ = ("_open",)

    def __init__(self, paths, *, session=None):
        super().__init__(paths)
        self._open = session

    def _watch(self, reader=None):
        scoped = self._scoped
        return Watch(scoped.resets, scoped.now, reader=reader, early=not scoped.failed(Measurement.MU),
                     light=scoped.passed(Measurement.MU), keep_credits=False)

    # ------------------------------------------------------------------ P8
    def tick(self, view):
        scoped = self._scoped
        if scoped is None:
            return DEFER
        try:
            pending = scoped.resets.reset_rules(capability=CAPABILITY)
        except Exception:
            return DEFER
        return _Errand(self, view) if pending else DEFER

    def look(self, view):
        """The errand: one look of the tracker's, this edition's own reading made where it is due."""
        if not self._scoped.resets.on():
            return None
        opened = []

        def reader(params):
            session = self._session()
            session.__enter__()
            opened.append(session)
            return session.call(credits.READ, params)
        try:
            looked = self._watch(reader).step(view)
        finally:
            for session in opened:
                try:
                    session.__exit__(None, None, None)
                except Exception:
                    pass
        for events in looked["events"].values():
            for event in events:
                if event in ("gap", "gone"):
                    self._count(event)
        return None

    # ------------------------------------------------------------------ P2
    def _counted(self) -> dict:
        return self._watch().by_time()

    # ------------------------------------------------------------------ P3
    def gate(self, name, record, facts):
        """P3 `usage`: HOLD a core record of a conversation one of these messages is due or in flight in -
        or one that counts for the very reset this usage-limit record waits for - for at most HOLD_FOR after
        it fell due. DEFER otherwise."""
        scoped = self._scoped
        if name != USAGE or scoped is None or not isinstance(record, dict):
            return DEFER
        thread = record.get("thread_id")
        try:
            rules = [rule for rule in scoped.resets.reset_rules(capability=CAPABILITY) if rule["thread_id"] == thread]
            rows = scoped.resets.windows() if rules else {}
            now = scoped.now()
        except Exception:
            return DEFER
        for rule in rules:
            if rule["state"] == RuleState.READY or rule["record_state"] == RecordState.IN_FLIGHT:
                if rule["due_at"] is not None and 0 <= now - rule["due_at"] < HOLD_FOR:
                    return Alternative.HOLD
                continue
            if self._same_reset(rule, rows.get((rule["bucket"], rule["minutes"])), record, now):
                return Alternative.HOLD
        return DEFER

    @staticmethod
    def _same_reset(rule, row, record, now) -> bool:
        """Whether a counting message falls due at the reset a usage-limit record of core's waits for: its
        next reset is its occasion, and the window open now resets when the record's reset is - that reset
        not yet HOLD_FOR past."""
        reset_at = record.get("reset_at")
        if (rule["state"] != RuleState.COUNTING or rule["base"] is None or row is None
                or record.get("category") != failures.USAGE_LIMIT or not isinstance(reset_at, (int, float))
                or row["open_reset_at"] is None):
            return False
        return (row["resets"] + 1 >= rule["base"] + rule["ordinal"]
                and abs(reset_at - row["open_reset_at"]) <= TOL and now < row["open_reset_at"] + HOLD_FOR)

    # ------------------------------------------------------------------ helpers
    def _stop_carries(self, rule) -> bool:
        """Whether a message due waits for the forced stop's turn after the reset to carry it (`carried_by_stop`),
        usage_pause on. Where usage_pause's continuations cannot be read it is held that look: handed to core, it might
        go into a queue the stop paused."""
        scoped = self._scoped
        if rule["state"] != RuleState.READY or rule["record_state"] != RecordState.WAITING or not rule["words"]:
            return False
        try:
            if scoped.armed(PAUSE) is not True:
                return False
        except Exception:
            return False
        try:
            return carried_by_stop(rule, scoped.continuations_of(PAUSE, rule["thread_id"]))
        except Exception:
            return True

    def _left(self, rule) -> bool:
        return self._stop_carries(rule)

    def _kept(self, rule, now) -> bool:
        return self._held_by_stop(rule, now)

    def _held_by_stop(self, rule, now) -> bool:
        """audit4 B3: whether a message that would expire is held by the forced stop instead - carried by its turn after
        the reset (`_stop_carries`), or let go by that stop less than DUE_FOR ago (its continuation finished after the
        message fell due: carried by another message, ended by newer work, or the capability turned off). A message
        held for days waiting for the stop's window is never deleted for that wait. matrix5 M3: one still counting
        toward its reset is held as well while the stop's turn waits in its conversation - the eight days from its
        writing expired it there, and the stop's turn never got to carry it. Asked only of one about to expire."""
        if (rule["state"] not in (RuleState.READY, RuleState.COUNTING) or rule["record_state"] != RecordState.WAITING
                or not rule["words"]):
            return False
        if self._stop_carries(rule):
            return True
        due = rule.get("due_at")
        due = due if isinstance(due, (int, float)) and not isinstance(due, bool) else None
        try:
            armed = self._scoped.armed(PAUSE) is True
            stops = [stop for stop in self._scoped.continuations_of(PAUSE, rule["thread_id"], pending=None)
                     if stop.get("kind") == ContinuationKind.AFTER_RESET
                     and isinstance(stop.get("created_at"), (int, float))]
        except Exception:
            return False
        if armed and any(stop.get("finished_at") is None and stop.get("record_state") == RecordState.WAITING
                         for stop in stops):
            return True
        since = due if due is not None else rule["created_at"]
        return any(isinstance(stop.get("finished_at"), (int, float)) and stop["finished_at"] >= since
                   and (due is None or stop["created_at"] <= due) and now - stop["finished_at"] < DUE_FOR
                   for stop in stops)

    def _session(self):
        if self._open is not None:
            return self._open()
        from ..codex import inuse
        from ..codex.protocol import Session
        return Session(inuse.backend(self.paths), capability=CAPABILITY)


def make(paths) -> ResetMessage:
    """The capability's factory (registry.CapabilityDef.make): its code for one installation."""
    return ResetMessage(paths)


class LongMessages:
    """Longer reset messages (registry.LONG_RESET_MESSAGE), an action: nothing of it runs. While it stands on,
    reset_message takes a message up to what one continuation carries (continuation.PROMPT_LIMIT) instead of
    2,000 characters, and when it is turned off every waiting message longer than that is cancelled (P2)."""
    __slots__ = ("paths",)

    def __init__(self, paths):
        self.paths = paths


def make_long(paths) -> LongMessages:
    return LongMessages(paths)
