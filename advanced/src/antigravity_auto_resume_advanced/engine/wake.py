# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Wake this PC before the earliest waiting usage-limit recovery.

The timer belongs to the watcher process and never changes Windows settings.
A move in a waiting record's due time moves the timer on the next tick.
"""
from __future__ import annotations

import math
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
USAGE_LIMIT = "usage_limit"


def _number(value):
    return float(value) if type(value) in (int, float) and math.isfinite(value) and value > 0 else None


def earliest_due(view, now):
    """One due-time reader for waiting recoveries, including future schedule changes."""
    from antigravity_auto_resume.domain.states import WAITING
    from antigravity_auto_resume.domain.public import eligible_at

    times = (_number(eligible_at(row)) for row in view.records_in(WAITING)
             if row.get("category") == USAGE_LIMIT)
    return min((at for at in times if at is not None and at > now), default=None)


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
                 "_asked", "_paused")

    def __init__(self, paths, *, timer=None, start=None, paused=None):
        self.paths = paths
        from ..ownreport.reading import paused as recovery_paused
        self._paused = paused or recovery_paused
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
        return earliest_due(view, self._scoped.now())

    def lead(self) -> int:
        value = (self._scoped.options() or {}).get(OptionKey.WAKE_LEAD_MINUTES, DEFAULT_LEAD)
        return value if value in LEADS else DEFAULT_LEAD

    def apply(self, due):
        """The errand: the timer set for `due` less the lead, moved, or cancelled - and the watch started."""
        scoped = self._scoped
        now = scoped.now()
        with self._lock:
            self._ticked = now
        if due is None and self._timer is None:
            return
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
            if self.timer().cancel():
                self._scoped.count("cancelled")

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
            standing = (scoped.armed(CAPABILITY) is True and scoped.stored_on() is True
                        and self._paused(self.paths) is False)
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
