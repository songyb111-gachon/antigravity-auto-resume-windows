# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""A person's message at a reset, into an Antigravity conversation: reset_message at P8, P2 and P3 (v0.1.2).

A window is one of a quota pool's two - Gemini's, or the one Claude and GPT share; 5 hours or a week - and is counted by
v0.6.26's rules (engine/windowcount.py) from the one usage reading everything here shares (`view.live_quota`).

* P8, before core looks at its recoveries: the windows closed by time, the messages due by it, then a newer reading
  applied. A message is due before the recovery that waits for the same reset is looked at, however long the PC was off,
  so never both go. A window `agy` lists as not in force (the 5-hour one while the weekly is used up) is not missing.
* P2: every message due, and those in flight. Core sends each once, into an idle conversation, with its own checks.
* P3 `usage`: a recovery of that conversation is held while its message is due, on its way, or counts for the very reset
  that recovery waits for: the message goes in its place, and the newer turn supersedes it (A17). Held for HOLD_FOR at
  most from when the message could go; and not at all where a person pressed Send now for that recovery.

With early_reset on, a limit seen to lift early is the reset for the message as for the recovery: core reaches this gate
before the reset only after two readings agreed, so the window counts as reset there and core is told the pool lifted
(`lifted`). Without it, a message waits for the reset its conversation's stop gave, as everything does.
"""
from __future__ import annotations

from antigravity_auto_resume import failures
from antigravity_auto_resume.antigravity.usage import live_windows
from antigravity_auto_resume.domain import states
from antigravity_auto_resume.domain.plug import DEFER, Alternative

from ..vocabulary import RecordState, RuleState
from . import windowcount
from .earlyreset import LOOKED_EARLY
from .resetsend import CAPABILITY, HOLD_FOR, USAGE, MessageAtReset
from .windowcount import CLOSE_AFTER, TOL

SEND_NOW = "send_now"
# A reading is asked for every fifteen minutes while a message waits, and five minutes after one that failed.
POLL = 900
AFTER_FAILED = 300
# How far a due message's day may fall behind, while its conversation's limit is full, before it is moved on.
MOVE_AFTER = 3600
# A recovery that is not over.
UNFINISHED = states.STATES - states.TERMINAL
NAMES = {"5h": 300, "weekly": 10080}


def _number(value) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def resting(reading) -> set:
    """The windows of `reading` that are listed but not in force now, as families."""
    found = set()
    for pool, entry in (reading.items() if isinstance(reading, dict) else ()):
        for bucket in (entry.get("buckets") if isinstance(entry, dict) else None) or ():
            if isinstance(bucket, dict) and bucket.get("disabled") is True and bucket.get("window") in NAMES:
                found.add((pool, NAMES[bucket["window"]]))
    return found


class MessageAtPoolReset(MessageAtReset):
    """The capability's code for Antigravity. What it saw lift early is the process's: a watcher started since waits for
    the reset the stop gave."""
    __slots__ = ("_lifted", "_closes")

    def __init__(self, paths):
        super().__init__(paths)
        self._lifted = {}                            # each conversation whose limit lifted early: its pool, and when
        self._closes = []                            # the windows such a lift ended, still to count: (pool, reset, when)

    # ------------------------------------------------------------------ P8
    def tick(self, view):
        from ..state import StateError
        if self._scoped is not None and self._scoped.resets.on():
            try:
                self._look(view)
            except (StateError, OSError):            # the state is busy: tried again at the next look
                pass
        return DEFER

    def _look(self, view) -> None:
        handle, now = self._scoped.resets, self._scoped.now()
        rules = handle.reset_rules(capability=CAPABILITY)
        if not rules:
            self._lifted, self._closes = {}, []
            if handle.windows():
                handle.save_windows([])
            return
        self._lifted = {rule["thread_id"]: self._lifted[rule["thread_id"]] for rule in rules
                        if rule["thread_id"] in self._lifted}
        rows = self._counted()
        rules = [self._fall_due(rule, rows, now) for rule in rules]
        self._keep(rules, view, now)
        self._read(view, rules, rows, now)

    def _counted(self) -> dict:
        """The windows the messages name, each closed where its time has come or an early lift ended it."""
        handle, now = self._scoped.resets, self._scoped.now()
        stored, rows = handle.windows(), {}
        closes, self._closes = self._closes, []
        for family in {(rule["bucket"], rule["minutes"]) for rule in handle.reset_rules(capability=CAPABILITY)}:
            row, _ = windowcount.by_time(stored.get(family) or windowcount.blank(*family), now)
            for pool, reset, at in closes:
                opened = row["open_reset_at"]
                if pool == family[0] and opened is not None and abs(opened - reset) <= TOL:
                    row = windowcount.closed(row, at)
            rows[family] = row
        if rows != stored:
            handle.save_windows(list(rows.values()))
        return rows

    def _keep(self, rules, view, now) -> None:
        """A due message's day does not run while its conversation's limit is full: a 5-hour window resets many times
        within a week that is used up, and the message goes when that week's limit does."""
        resets = {}
        for record in view.records_in(UNFINISHED):
            if record.get("category") == failures.USAGE_LIMIT and _number(record.get("reset_at")):
                resets[record["thread_id"]] = max(record["reset_at"], resets.get(record["thread_id"], 0))
        for rule in rules:
            if (rule["state"] == RuleState.READY and rule["record_state"] == RecordState.WAITING
                    and rule["due_at"] is not None and now - rule["due_at"] >= MOVE_AFTER
                    and (resets.get(rule["thread_id"], 0) > rule["due_at"]
                         or rule["gate_reason"] == "usage_unavailable")):
                self._scoped.resets.change_rule(rule["rule_id"], expect=RuleState.READY, due_at=now)

    def _wanted(self, rules, rows, now):
        """Since when a reading must be: the newest message not counted yet, or the newest window closed and not seen
        again; None where any of the last quarter of an hour will do."""
        since = [rule["created_at"] for rule in rules
                 if rule["state"] == RuleState.COUNTING and rule["adopted_at"] is None]
        since += [row["last_closed_at"] + CLOSE_AFTER for row in rows.values() if row["last_closed_at"] is not None
                  and row["last_closed_at"] + CLOSE_AFTER <= now
                  and (row["seen_at"] or 0) < row["last_closed_at"] + CLOSE_AFTER]
        return max(since, default=None)

    def _read(self, view, rules, rows, now) -> None:
        """The newest reading applied to the windows once, and another asked for where one is due."""
        read = getattr(view, "live_quota", None)
        if read is None:
            return
        since = self._wanted(rules, rows, now)
        age, reading = read(refresh=False) or (None, None)
        windows = None if age is None else live_windows(reading)
        if age is None or age > (AFTER_FAILED if windows is None else POLL) or (since is not None and now - age < since):
            longest = POLL if since is None else max(0, min(POLL, now - since))
            age, reading = read(longest=longest) or (None, None)
            windows = None if age is None else live_windows(reading)
        if windows is None:
            return
        handle, at = self._scoped.resets, now - age
        applied = handle.reading()["applied_at"]
        # The same reading's time is worked out again at each look, by another clock than the one that took it.
        if applied is not None and at <= applied + 1:
            return
        idle, events = resting(reading), {}
        for family, row in list(rows.items()):
            window = windowcount.family_window(windows, family)
            if window is None and family in idle:
                rows[family] = dict(row, seen_at=at, misses=0)
                continue
            rows[family], events[family] = windowcount.advance(row, window, at)
            for event in events[family]:
                if event in ("gap", "gone"):
                    self._count(event)
        handle.save_windows(list(rows.values()))
        handle.set_reading(applied_at=at)
        windowcount.settle(handle, rules, rows, events, lambda rule: at >= rule["created_at"], now)

    # ------------------------------------------------------------------ P2
    def _handed(self, rule):
        found, lifted = super()._handed(rule), self._lifted.get(rule["thread_id"])
        if found is None or found["state"] != "waiting" or lifted is None:
            return found
        return dict(found, lifted=lifted)

    # ------------------------------------------------------------------ P3
    def gate(self, name, record, facts):
        scoped = self._scoped
        if name != USAGE or scoped is None or not isinstance(record, dict) or "interruption_id" not in record:
            return DEFER
        try:
            rules = [rule for rule in scoped.resets.reset_rules(capability=CAPABILITY)
                     if rule["thread_id"] == record.get("thread_id")]
            rows = scoped.resets.windows() if rules else {}
            now = scoped.now()
            if not rules or self._ordered(record):
                return DEFER
        except Exception:                            # noqa: BLE001 - what cannot be read holds nothing
            return DEFER
        since = self._goes_since(record, facts, now)
        for rule in rules:
            if rule["state"] == RuleState.READY or rule["record_state"] == RecordState.IN_FLIGHT:
                if rule["due_at"] is not None and 0 <= now - max(rule["due_at"], since) < HOLD_FOR:
                    return Alternative.HOLD
            elif self._same_reset(rule, rows.get((rule["bucket"], rule["minutes"])), record, now):
                return Alternative.HOLD
        return DEFER

    def _ordered(self, record) -> bool:
        """Whether a person asked for this very recovery with Send now, and the request still stands."""
        from ..control.sendnow import fresh
        scoped = self._scoped
        return scoped.armed(SEND_NOW) is True and fresh(
            scoped.request_of(SEND_NOW, record["interruption_id"]), scoped.since_of(SEND_NOW), scoped.now())

    def _goes_since(self, record, facts, now) -> float:
        """Since when the limit this recovery waits for has been over: its reset, or when it was first seen lifted."""
        reset = record.get("reset_at")
        if record.get("category") != failures.USAGE_LIMIT or not _number(reset):
            return 0
        if reset <= now:
            return reset
        if tuple((facts or {}).get("schedule") or ()) != LOOKED_EARLY:
            return 0
        if record.get("sending_pool") and record.get("sending_pool") != record.get("blocked_pool"):
            return 0
        thread, pool = record["thread_id"], record.get("blocked_pool")
        stopped = record.get("completed_at")
        known = self._lifted.get(thread)
        if known is None or known[0] != pool or (_number(stopped) and known[1] <= stopped):
            known = self._lifted[thread] = (pool, now)
            self._closes.append((pool, reset, now))
        return known[1]

    @staticmethod
    def _same_reset(rule, row, record, now) -> bool:
        """Whether a counting message falls due at the very reset this usage-limit recovery waits for, or waited for
        until it lifted."""
        due, reset = windowcount.next_due(rule, row), record.get("reset_at")
        pool = record.get("sending_pool") or record.get("blocked_pool")
        return (due is not None and record.get("category") == failures.USAGE_LIMIT and _number(reset)
                and rule["bucket"] == pool and abs(reset - row["open_reset_at"]) <= TOL
                and now < row["open_reset_at"] + HOLD_FOR)


def make(paths) -> MessageAtPoolReset:
    return MessageAtPoolReset(paths)
