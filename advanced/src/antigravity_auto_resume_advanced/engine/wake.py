# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Wake this PC for a reset (wake_for_reset, v0.6.19): a waitable timer for the earliest reset something waits for.

The standard edition can keep the PC awake while a task waits (core's power.py, runtime/waking.py), and looks again at
once when the PC wakes; it never wakes a sleeping PC on a schedule of its own (C4), and asks Windows only the listed
questions (B16). With this capability on, at P8 - once a tick, as an errand - the watcher finds the earliest time
something it waits for falls due:

* core's waiting usage-limit records: when each record in category usage_limit is next looked at (core's view,
  `records_in`; domain/public.eligible_at - its schedule, its reset or a person's postponement, whichever is last; none
  for a record held for a person);
* the reset actions' pending rules - a reset credit, a message of a person's own - that know when they act (`due_at`);
* the forced stop's held window (usage_pause): the reset its pause holds for (the meter's `paused_reset_at`);
* (v0.6.20, the pair audit; the owner's word of 2026-10-31) while Start the 5-hour window early stands on too, its next
  time picked and - Start right after a reset on - the reset it waits for (engine/anchor.next_due), read from its own
  choices and stamps, never written: a PC asleep at a time picked still has its window started.

The earliest of them all, less the lead a person chose (1, 2 or 5 minutes; 2 by default), is when a waitable timer of
the watcher's own wakes the PC (win/waketimer.py) - set, moved when that time changes, and cancelled when nothing waits
any more, when that time has come (the watcher is awake to act then), or when Windows does not allow wake timers for the
power source in use: the product never changes that setting (F1); the statement says where it is. Waking only lets the
watcher run its ordinary tick sooner: every gate a recovery passes is unchanged.

Cancelled too when recovery is paused or the capability is turned off. Neither asks P8 again - a pause asks the plug
nothing, a capability off is asked nothing - so a small watch on a thread of its own looks every WATCH_EVERY seconds
and takes the timer back once the capability no longer stands on, or no tick has come for STALE seconds. And when the
watcher stops, Windows drops the timer with the handle: a PC is never woken for a watcher that is not there.

Measurement MWAKE (whether such a timer wakes this PC - Modern Standby, the lid, the battery) is the measurement
session's; until it passes the statement carries the warning that it was not measured.
"""
from __future__ import annotations

import threading

from antigravity_auto_resume.domain.plug import DEFER

from ..vocabulary import OptionKey

CAPABILITY = "wake_for_reset"
LEADS = (1, 2, 5)
DEFAULT_LEAD = 2
# How often the watch looks whether the timer is still wanted, and how long with no tick it waits before it lets go.
WATCH_EVERY = 15
STALE = 180
# How long Windows' answer about wake timers is taken as read.
ASK_EVERY = 60
# Core's waiting states, and the category a usage-limit record is in.
WAITING = "WAITING"
USAGE_LIMIT = "usage_limit"
# Start the 5-hour window early, whose occasions it wakes for too (v0.6.20).
ANCHOR = "window_anchor"


def _number(value):
    return float(value) if type(value) in (int, float) and value > 0 else None


class _Errand:
    """Run last in the tick, after the other capabilities' errands - the reset actions' and the forced stop's among
    them - so the due times it reads are the ones they just kept."""
    __slots__ = ("code", "view")

    def __init__(self, code, view):
        self.code, self.view = code, view

    def run(self, guard):
        self.code.learn_poll(self.view)
        try:
            due = self.code.earliest(self.view)
        except Exception:                              # noqa: BLE001 - what cannot be read wakes nothing
            due = None
        self.code.apply(due)
        return None


class WakeForReset:
    """wake_for_reset's code: its P8 errand and the watch beside it. `timer` (win/waketimer.WakeTimer's shape) and
    `start` (how the watch's thread is started, `start(target)`) are the seams a test fills; no real timer is set and no
    thread is started in a test."""
    __slots__ = ("paths", "_scoped", "_timer", "_start", "_lock", "_ticked", "_stale", "_watching", "_allowed",
                 "_asked")

    def __init__(self, paths, *, timer=None, start=None):
        self.paths = paths
        self._scoped = None
        self._timer = timer
        self._start = start or (lambda target: threading.Thread(target=target, name="wake-timer", daemon=True).start())
        self._lock = threading.Lock()
        self._ticked = None
        self._stale = STALE           # STALE, or longer where the watcher ticks less often (`learn_poll`)
        self._watching = False
        self._allowed, self._asked = None, None

    def bind(self, scoped):
        self._scoped = scoped

    def timer(self):
        if self._timer is None:
            from ..win.waketimer import WakeTimer
            self._timer = WakeTimer()
        return self._timer

    # ------------------------------------------------------------------ P8
    def tick(self, view):
        if self._scoped is None:
            return DEFER
        return _Errand(self, view)

    def learn_poll(self, view) -> None:
        """How long the watch waits for a tick before it takes the timer back: STALE, or two of the watcher's own tick
        intervals and a look where those are longer (the settings' poll_seconds, up to an hour) - so a watcher that
        ticks every five minutes keeps its timer between two ticks (v0.6.23 audit seatA:B-M4)."""
        try:
            poll = (view.settings() or {}).get("poll_seconds")
        except Exception:                              # noqa: BLE001
            poll = None
        stale = STALE
        if type(poll) is int and 0 < poll <= 3600:
            stale = max(STALE, 2 * poll + WATCH_EVERY)
        with self._lock:
            self._stale = stale

    def earliest(self, view):
        """The earliest time something waits for that is still to come, in Unix seconds, or None."""
        from antigravity_auto_resume.domain import states
        from antigravity_auto_resume.domain.public import eligible_at
        now = self._scoped.now()
        found = []
        for row in view.records_in(getattr(states, WAITING)):
            if row.get("category") == USAGE_LIMIT:
                found.append(_number(eligible_at(row)))
        for rule in self._scoped.resets.reset_rules():
            found.append(_number(rule.get("due_at")))
        for row in self._scoped.meter.rows().values():
            held = row.get("paused_reset_at")
            if held is not None and held == row.get("reset_at"):
                found.append(_number(held))
        found.append(_number(self._anchor_due(now)))
        later = [when for when in found if when is not None and when > now]
        return min(later) if later else None

    def _anchor_due(self, now):
        """window_anchor's next occasion while it stands on (engine/anchor.next_due), or None: off, or unreadable - and
        (v0.6.26, audit A3) the next look of an occasion it holds open, a full weekly window's reset among them, which
        the stamps of what is done alone do not show (ANCHOR_NEXT_LOOK): the earlier of the two still ahead."""
        scoped = self._scoped
        try:
            if scoped.armed(ANCHOR) is not True:
                return None
            from .anchor import next_due
            found = [next_due(scoped.options_of(ANCHOR), now, scoped.stamped_of(ANCHOR, OptionKey.ANCHOR_SLOT_DONE),
                              scoped.stamped_of(ANCHOR, OptionKey.ANCHOR_SEEN_RESET),
                              scoped.stamped_of(ANCHOR, OptionKey.ANCHOR_RESET_DONE))]
        except Exception:
            return None
        try:
            found.append(scoped.stamped_of(ANCHOR, OptionKey.ANCHOR_NEXT_LOOK))
        except Exception:
            pass
        ahead = [at for at in found if isinstance(at, (int, float)) and not isinstance(at, bool) and at > now]
        return min(ahead) if ahead else None

    def lead(self) -> int:
        value = (self._scoped.options() or {}).get(OptionKey.WAKE_LEAD_MINUTES, DEFAULT_LEAD)
        return value if value in LEADS else DEFAULT_LEAD

    def apply(self, due):
        """The errand: the timer set for `due` less the lead, moved, or cancelled - and the watch started."""
        scoped = self._scoped
        now = scoped.now()
        with self._lock:
            self._ticked = now
        timer = self.timer()
        wake_at = None if due is None else due - 60 * self.lead()
        if wake_at is None or wake_at <= now:
            if timer.cancel():
                scoped.count("cancelled")
            return
        if not self._windows_allows(now):
            if timer.cancel():
                scoped.count("cancelled")
            return
        if timer.due == wake_at:
            self._watch()
            return
        first = timer.due is None
        if timer.set(wake_at):
            if first:
                scoped.count("set")          # a move is not counted: core's next look moves it often
            self._watch()
        elif timer.cancel():                 # a move Windows refused leaves no timer at the old time (seatA:B-M6)
            scoped.count("cancelled")

    def _windows_allows(self, now) -> bool:
        """Windows' Allow wake timers for the power source in use, asked at most once in ASK_EVERY seconds; a change to
        not allowed is counted once."""
        if self._asked is None or not 0 <= now - self._asked < ASK_EVERY:
            allowed = self.timer().allowed() is True
            if not allowed and self._allowed is not False:
                self._scoped.count("not_allowed")
            self._allowed, self._asked = allowed, now
        return self._allowed is True

    # ------------------------------------------------------------------ the watch
    def _watch(self):
        with self._lock:
            if self._watching:
                return
            self._watching = True
        try:
            self._start(self._loop)
        except Exception:                              # noqa: BLE001
            with self._lock:
                self._watching = False

    def _loop(self):
        import time
        while self.look():
            time.sleep(WATCH_EVERY)

    def look(self) -> bool:
        """One look of the watch: the timer cancelled where the capability no longer stands on or no tick came for
        STALE seconds (a pause, a capability off). Whether to go on looking - not once nothing is set."""
        scoped, timer = self._scoped, self.timer()
        if timer.due is None:
            with self._lock:
                self._watching = False
            return False
        with self._lock:
            ticked, stale = self._ticked, self._stale
        try:
            # Its stored state read afresh too: a turn-off takes the timer back at this look, not after the next tick
            # has refreshed the runtime's view (v0.6.23 audit seatA:B-M5).
            standing = scoped.armed(CAPABILITY) is True and scoped.stored_on() is True
            fresh = ticked is not None and 0 <= scoped.now() - ticked < stale
        except Exception:                              # noqa: BLE001
            standing = fresh = False
        if standing and fresh:
            return True
        timer.cancel()
        try:
            scoped.count("cancelled")
        except Exception:                              # noqa: BLE001 - counted only while on
            pass
        with self._lock:
            self._watching = False
        return False


def make(paths) -> WakeForReset:
    return WakeForReset(paths)
