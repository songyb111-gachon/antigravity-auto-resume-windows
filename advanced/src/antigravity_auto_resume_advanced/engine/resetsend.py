# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""A person's message at a reset, as P2 hands it to core: which one is due, its words, and when one ends unsent.

The part of reset_message that is the same wherever its message goes (v0.1.2): engine/resetmessage.py is v0.6.26's, with
Codex's windows and its forced stop; engine/poolresets.py is Antigravity's."""
from __future__ import annotations

from antigravity_auto_resume.domain import ids
from antigravity_auto_resume.domain.plug import DEFER
from antigravity_auto_resume.domain.plughands import RECORDS_LIMIT

from ..vocabulary import RecordState, RuleReason, RuleState
from . import windowcount

CAPABILITY = "reset_message"
LONG = "long_reset_message"
# A message's words, at most: A27's 2,000 characters, unless Longer reset messages is on.
SHORT_LIMIT = 2000
# How long one waits to be sent, at most: eight days from when it was written, a day from when it fell due.
KEEP_FOR = 8 * 86400
DUE_FOR = 86400
# How long a core record of its conversation is held for one due or being sent, at most, from when it fell due:
# then a recovery waiting there goes on (H7), whatever became of the message.
HOLD_FOR = 1800
USAGE = "usage"


def handed(rule) -> dict | None:
    """What core is handed of one message (P2: plughands.records_of), or None for one not to hand."""
    key = rule["record_id"]
    # A person's own message (P2's MESSAGE, v0.6.15-beta): no turn it follows, the queue item Codex took it as, and
    # whether a person's Cancel asked for it back out of Codex's queue.
    own = {"record_id": key, "thread_id": rule["thread_id"], "marker": ids.short_marker(key),
           "purpose": "message", "ordinal": None}
    if rule["record_state"] == RecordState.IN_FLIGHT:
        return dict(own, state="in_flight", words=None, sent_at=rule["sent_at"], queue_id=rule.get("queue_id"),
                    withdraw=bool(rule.get("withdraw")))
    if rule["state"] == RuleState.READY and rule["record_state"] == RecordState.WAITING and rule["words"]:
        return dict(own, state="waiting", words=rule["words"], sent_at=None, queue_id=None, withdraw=False)
    return None


class MessageAtReset:
    """What both share of the capability's code. The windows counted up to now are `_counted`'s; a message another sends
    in this one's place is `_left`; one that does not expire is `_kept`."""
    __slots__ = ("paths", "_scoped", "_turn")

    def __init__(self, paths):
        self.paths = paths
        self._scoped = None
        self._turn = 0

    def bind(self, scoped):
        self._scoped = scoped

    def _counted(self) -> dict:
        raise NotImplementedError

    def _left(self, rule) -> bool:
        return False

    def _kept(self, rule, now) -> bool:
        return False

    def _handed(self, rule):
        return handed(rule)

    def records(self, view):
        """P2: the windows closed by time first, then every message due, with its words, and every one in
        flight. Those whose conversation is off, and those that waited too long, end here."""
        scoped = self._scoped
        if scoped is None:
            return DEFER
        handle = scoped.resets
        rows = self._counted()
        now = scoped.now()
        found, waiting = [], []
        for rule in handle.reset_rules(capability=CAPABILITY):
            if rule["record_state"] == RecordState.IN_FLIGHT:
                if rule["words"] is not None and rule["launching_at"] is not None:
                    # Sent, by its launch, though the move that said so was not written: its words go now.
                    handle.change_rule(rule["rule_id"], expect=RuleState.READY, sent_at=rule["launching_at"])
                    rule = dict(rule, sent_at=rule["launching_at"])
                handed_ = handed(rule)
                if handed_ is not None:
                    found.append(handed_)
                continue
            ended = self._ended(rule, view, now)
            if ended is not None:
                handle.end_rule(rule["rule_id"], *ended)
                if ended[1] == RuleReason.EXPIRED:
                    self._count("expired")
                continue
            rule = self._fall_due(rule, rows, now)
            if self._left(rule):
                continue
            handed_ = self._handed(rule)
            if handed_ is not None:
                waiting.append(handed_)
        # Core tries RECORDS_LIMIT a tick, and up to fifty (MESSAGES_LIMIT) may be due: those due are handed in turn, from a place
        # that moves on each tick, so none waits behind the others for good.
        if waiting:
            start = (self._turn * RECORDS_LIMIT) % len(waiting)
            waiting = waiting[start:] + waiting[:start]
            self._turn += 1
        return found + waiting or DEFER

    def _fall_due(self, rule, rows, now) -> dict:
        """The rule as it stands at `now`: due, and written so, where its window's count has come."""
        if not windowcount.due(rule, rows.get((rule["bucket"], rule["minutes"]))):
            return rule
        self._scoped.resets.change_rule(rule["rule_id"], expect=RuleState.COUNTING, state=RuleState.READY, due_at=now)
        self._count("due")
        return dict(rule, state=RuleState.READY, due_at=now)

    def watched_due(self, view):
        """While watched (v0.6.16-beta.3, runtime.Runtime._watched_records): the id of each message whose reset has come by
        the windows as last stored - the time-based step alone, saved nowhere - or that is due already; nothing is
        written, and usage is not read for it (a watched capability's errand is only journalled)."""
        scoped = self._scoped
        if scoped is None:
            return []
        handle = scoped.resets
        now = scoped.now()
        rows = {family: windowcount.by_time(row, now)[0] for family, row in (handle.windows() or {}).items()}
        found = []
        for rule in handle.reset_rules(capability=CAPABILITY):
            if rule["record_state"] == RecordState.IN_FLIGHT or rule["words"] is None:
                continue
            try:
                on = view.thread_enabled(rule["thread_id"])
            except Exception:
                on = True
            if on is False:
                continue
            if rule["state"] == RuleState.READY or windowcount.due(rule, rows.get((rule["bucket"], rule["minutes"]))):
                # A key the runtime journals (runtime._watched_records takes text): the rule's own id, as text.
                found.append("rule:%d" % rule["rule_id"])
        return found

    def _ended(self, rule, view, now):
        """(state, reason) a message not yet sent ends with now, or None. One kept (`_kept`) does not expire."""
        try:
            on = view.thread_enabled(rule["thread_id"])
        except Exception:
            on = True                                    # what cannot be read cancels nothing
        if on is False:
            return RuleState.CANCELLED, RuleReason.CONVERSATION_OFF
        if (now - rule["created_at"] >= KEEP_FOR or (rule["due_at"] is not None
                                                     and now - max(rule["due_at"], rule.get("waiting_since") or 0)
                                                     >= DUE_FOR)) and not self._kept(rule, now):
            return RuleState.DONE, RuleReason.EXPIRED
        if rule["words"] is not None and len(rule["words"]) > SHORT_LIMIT and not self._scoped.armed(LONG):
            return RuleState.CANCELLED, RuleReason.TURNED_OFF
        return None

    def _count(self, code) -> None:
        try:
            self._scoped.count(code)
        except Exception:
            pass
