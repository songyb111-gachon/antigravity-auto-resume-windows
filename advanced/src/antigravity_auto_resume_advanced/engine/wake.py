# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Wake this PC before the earliest time something waits for (wake_for_reset).

Once a tick (P8, an errand run last) the earliest of these, less the lead a person chose, is what a waitable timer of the
watcher's own is set for; it moves with that time, and goes when nothing waits, when the time has come, when Windows does
not allow wake timers, and when recovery is paused or the capability is turned off. It never changes a Windows setting:
* core's waiting usage-limit records (`earliest_due`): each one's schedule, its reset or a person's postponement,
  whichever is last, and none held for a person;
* the capabilities it stands beside, so that both keep their promise: the reset actions' pending rules that know when
  they act (`due_at`, and for a message the reset that will make it due), the reset a held usage window waits for (usage_pause), and while Start the 5-hour window early
  stands on, its next occasion (engine/anchor.next_due). One that is off or not offered has none of these.
"""
from __future__ import annotations

import math
import threading

from antigravity_auto_resume.domain.plug import DEFER

from ..vocabulary import OptionKey
from .windowcount import next_due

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
# Start the 5-hour window early, whose occasions it wakes for too (v0.6.20).
ANCHOR = "window_anchor"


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

    def _acting(self, capability) -> bool:
        """Whether `capability` stands armed now, both in the runtime's view and in stored state."""
        scoped = self._scoped
        if scoped.armed(capability) is not True:
            return False
        stored = getattr(scoped, "stored_on_of", None)
        return True if stored is None else stored(capability) is True

    def earliest(self, view):
        """The earliest time something waits for that is still to come, in Unix seconds, or None."""
        now = self._scoped.now()
        found = [earliest_due(view, now)]
        rules = self._scoped.resets.reset_rules()
        rows = self._scoped.resets.windows() if rules else {}
        for rule in rules:
            if not self._acting(rule["capability"]):
                continue
            # A message that counts for the reset open now waits for that reset (v0.1.2), as a recovery does.
            found += [_number(rule.get("due_at")), next_due(rule, rows.get((rule["bucket"], rule["minutes"])))]
        meter = self._scoped.meter.rows() if self._acting("usage_pause") else {}
        for row in meter.values():
            held = row.get("paused_reset_at")
            if held is not None and held == row.get("reset_at"):
                found.append(_number(held))
        found.append(_number(self._anchor_due(now)))
        if self._acting("pool_switch"):
            from .poolswitch import earlier_reset_for
            found.append(_number(earlier_reset_for(view, now, self._scoped.wordings_of("pool_switch"))))
        return min((at for at in found if at is not None and at > now), default=None)

    def _anchor_due(self, now):
        """window_anchor's next occasion while it stands on (engine/anchor.next_due), or None: off, or unreadable - and
        the next look of an occasion it holds open, a full weekly window's reset among them, which the stamps of what is
        done alone do not show (ANCHOR_NEXT_LOOK): the earlier of the two still ahead."""
        scoped = self._scoped
        try:
            if not self._acting(ANCHOR):
                return None
            from .anchor import next_due
            found = [next_due(scoped.options_of(ANCHOR), now, scoped.stamped_of(ANCHOR, OptionKey.ANCHOR_SLOT_DONE),
                              scoped.stamped_of(ANCHOR, OptionKey.ANCHOR_SEEN_RESET),
                              scoped.stamped_of(ANCHOR, OptionKey.ANCHOR_RESET_DONE))]
        except Exception:                              # noqa: BLE001
            return None
        try:
            found.append(scoped.stamped_of(ANCHOR, OptionKey.ANCHOR_NEXT_LOOK))
        except Exception:                              # noqa: BLE001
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
