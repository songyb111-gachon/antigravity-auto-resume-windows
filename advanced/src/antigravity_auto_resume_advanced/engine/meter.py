# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The desktop usage meter, sharing the engine's measured agy quota reader."""
from __future__ import annotations

from antigravity_auto_resume.antigravity import quota
from antigravity_auto_resume.antigravity.usage import live_windows
from antigravity_auto_resume.domain.plug import DEFER
from antigravity_auto_resume.domain.pools import KNOWN_POOLS

from ..vocabulary import ArmingState, OptionKey

METER = "usage_meter"
POLL_CHOICES = (5, 10, 15, 20, 30, 45, 60)
DEFAULT_POLL = 15
PERCENTS = (50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 96, 97, 98, 99)
DEFAULT_WARN = 85
WINDOW_OPTIONS = {300: (OptionKey.WINDOW_FIVE_HOUR, OptionKey.WARN_FIVE_HOUR),
                  10080: (OptionKey.WINDOW_WEEKLY, OptionKey.WARN_WEEKLY)}
NOTICE_FOR = 900
SKIP_WAIT = 60


def band(row, warned, runtime, now):
    """What stands at a window: the pause near a limit (engine/pause.py) before the warning."""
    if runtime.states().get("usage_pause") == ArmingState.ARMED and row["paused_reset_at"] is not None:
        return "pause"
    return "warn" if warned else "none"


def warns(row, options, now):
    switch, threshold = WINDOW_OPTIONS[row["minutes"]]
    reset = row["reset_at"]
    return (options.get(switch, 1) == 1 and row["used_percent"] >= options.get(threshold, DEFAULT_WARN)
            and reset is not None and now < reset + 60)


class Meter:
    def __init__(self, paths):
        self.paths = paths
        self._scoped = None
        self._looked = None
        self._skipped = None
        self._said = None

    def bind(self, scoped):
        self._scoped = scoped

    def tick(self, view):
        now = self._scoped.now()
        spacing = 60 * self._scoped.options().get(OptionKey.POLL_MINUTES, DEFAULT_POLL)
        last = max([self._looked or 0] + [row["read_at"] for row in self._scoped.meter.rows().values()])
        if last and 0 <= now - last < spacing:
            return DEFER
        if self._skipped is not None and 0 <= now - self._skipped < SKIP_WAIT:
            return DEFER
        return _Look(self, view)

    def look(self, view):
        scoped = self._scoped
        if not scoped.meter.on():
            return
        now = scoped.now()
        read = getattr(view, "live_quota", None)
        reading = read() if read is not None else None
        if reading is None:
            self._skipped = now
            if self._said != "app_closed":
                scoped.count("app_closed")
            self._said = "app_closed"
            return
        age, raw = reading
        if age is None or age >= quota.CACHE_SECONDS:
            # Refreshes are asynchronous. Do not spend the meter's interval on a pending reading.
            return
        self._looked = now
        self._skipped = None
        self._said = None
        windows = live_windows(raw)
        scoped.meter.save(windows or (), at=now - age, preserve_missing=True)
        scoped.count("read" if windows else "unreadable")
        options = scoped.options()
        for (pool, minutes), row in scoped.meter.rows().items():
            if pool not in KNOWN_POOLS or minutes not in WINDOW_OPTIONS or not row["read_at"]:
                continue
            if warns(row, options, now) and row["warned_reset_at"] != row["reset_at"]:
                if scoped.meter.mark(pool, minutes, warned_reset_at=row["reset_at"]):
                    scoped.count("warned")
        if scoped.armed("usage_analytics"):
            try:
                scoped.analytics.sample(windows or (), at=now - age)
            except Exception:
                # A history write must not interfere with the meter or its warnings.
                pass


class _Look:
    def __init__(self, meter, view):
        self.meter, self.view = meter, view

    def run(self, guard):
        self.meter.look(self.view)


def last(rows) -> dict:
    """The meter's last reading as domain/usage.newest takes it, of the rows it keeps; {} where it has read nothing."""
    rows = [row for row in rows if row["bucket"] in KNOWN_POOLS and row["minutes"] in WINDOW_OPTIONS and row["read_at"] > 0]
    return {"meter": {"read_at": max(row["read_at"] for row in rows), "windows": [
        dict(bucket=row["bucket"], window_minutes=row["minutes"], used_percent=row["used_percent"], reset_at=row["reset_at"])
        for row in rows]}} if rows else {}


def view(runtime):
    if runtime.states().get(METER) != ArmingState.ARMED:
        return {}
    options = runtime.state.options(METER)
    now = runtime.clock()
    rows = [row for row in runtime.state.meter().values()
            if row["bucket"] in KNOWN_POOLS and row["minutes"] in WINDOW_OPTIONS and row["read_at"] > 0]
    if not rows:
        return {}
    windows, notices = [], []
    for row in rows:
        pool, minutes, reset = row["bucket"], row["minutes"], row["reset_at"]
        windows.append(dict(bucket=pool, window_minutes=minutes, used_percent=row["used_percent"],
                            reset_at=reset, band=band(row, warns(row, options, now), runtime, now)))
        warned = row["warned_at"]
        if (warned is not None and 0 <= now - warned < NOTICE_FOR
                and reset is not None and row["warned_reset_at"] == reset and warns(row, options, now)):
            notices.append(dict(key="%s:%d:%d" % (pool, minutes, reset), bucket=pool,
                                window_minutes=minutes, used_percent=row["used_percent"], reset_at=reset, kind="warn"))
    return {"meter": {"read_at": max(row["read_at"] for row in rows), "windows": windows, "notices": notices}}
