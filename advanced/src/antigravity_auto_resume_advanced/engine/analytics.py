# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Read bounded transcript increments as a tick errand, every ten minutes.
Counts and quota samples are for display and CSV only; no recovery decision reads them.
"""
from __future__ import annotations

from datetime import date, timedelta
import time

from antigravity_auto_resume.domain.plug import DEFER

from . import tokens
from ..vocabulary import OptionKey

CAPABILITY = "usage_analytics"
# How often a pass may run, in seconds, and how long one may take.
INGEST_EVERY = 600
PASS_SECONDS = 2.0
# The days the card may show, the default first offered; the journal keeps 90 (state/journal.TOKENS_MAX_AGE).
DAYS = (7, 30, 90)
DEFAULT_DAYS = 7
# The pace: the samples of the last PACE_SECONDS of the current window, at least PACE_SAMPLES over at least
# PACE_SPAN seconds, with a rising slope.
PACE_SECONDS = 3600
PACE_SAMPLES = 3
PACE_SPAN = 900
# Its journal words.
INGESTED, CAPPED, UNREADABLE = "ingested", "capped", "unreadable"


def pace(samples, row, now) -> dict:
    """The pace of one usage window - `row`, the meter's last reading of it (bucket, minutes, used_percent, reset_at)
    - from `samples` (usage_samples rows): its share now, the change over the last hour, and when it would be full at
    this pace (`eta`), given only with PACE_SAMPLES samples over PACE_SPAN at least in the last PACE_SECONDS since its
    last reset, a rising least-squares slope, and an answer before the window resets (never a promise: the card says
    "around", beside the reset). Pure."""
    used, reset = row.get("used_percent"), row.get("reset_at")
    found = {"bucket": row.get("bucket"), "minutes": row.get("minutes"), "used": used, "reset_at": reset,
             "change_hour": None, "eta": None, "enough": False}
    if not row.get("read_at") or type(reset) is not int or reset <= now:
        return found
    start = now - PACE_SECONDS
    if type(reset) is int and type(row.get("minutes")) is int:
        start = max(start, reset - row["minutes"] * 60)          # this window's samples alone, after its last reset
    points = sorted((sample["at"], float(sample["used_percent"])) for sample in samples
                    if sample.get("bucket") == row.get("bucket") and sample.get("minutes") == row.get("minutes")
                    and start <= sample.get("at", 0) <= now
                    and (reset is None or sample.get("reset_at") == reset))
    if points and isinstance(used, (int, float)):
        found["change_hour"] = round(float(used) - points[0][1], 1)
    if len(points) < PACE_SAMPLES or points[-1][0] - points[0][0] < PACE_SPAN:
        return found
    found["enough"] = True
    count = len(points)
    mean_t = sum(at for at, _ in points) / count
    mean_u = sum(share for _, share in points) / count
    spread = sum((at - mean_t) ** 2 for at, _ in points)
    if spread <= 0:
        return found
    slope = sum((at - mean_t) * (share - mean_u) for at, share in points) / spread    # percent a second
    if slope <= 0 or not isinstance(used, (int, float)):
        return found
    eta = now + max(0.0, 100.0 - float(used)) / slope
    if type(reset) is int and eta >= reset:
        return found                                              # full only after it resets: no estimate
    found["eta"] = int(eta)
    return found


class _Errand:
    __slots__ = ("code",)

    def __init__(self, code):
        self.code = code

    def run(self, guard):
        return self.code.ingest()


class UsageAnalytics:
    """The bounded transcript errand, with seams for homes and clocks."""
    __slots__ = ("paths", "_scoped", "_homes", "_clock", "_local", "_looked")

    def __init__(self, paths, *, homes=None, clock=time.monotonic, local=time.localtime):
        self.paths = paths
        self._scoped = None
        self._homes = homes
        self._clock = clock
        self._local = local
        self._looked = None

    def bind(self, scoped):
        self._scoped = scoped

    def tick(self, view):
        scoped = self._scoped
        if scoped is None:
            return DEFER
        try:
            now = scoped.now()
            if self._looked is not None and 0 <= now - self._looked < INGEST_EVERY:
                return DEFER
            last = scoped.stamped(OptionKey.LAST_INGEST)
            if type(last) is int and 0 <= now - last < INGEST_EVERY:
                return DEFER
        except Exception:
            return DEFER
        return _Errand(self)

    def _watched(self) -> list:
        if self._homes is not None:
            return list(self._homes())
        return tokens.watched_homes(self._scoped.armed("other_sessions"))

    def ingest(self):
        scoped = self._scoped
        handle = scoped.analytics
        if not handle.on():
            return None
        now = scoped.now()
        self._looked = now
        started = self._clock()
        budget = tokens.PASS_BYTES
        first_day = (date(*self._local(now)[:3]) - timedelta(days=tokens.KEEP_DAYS - 1)).isoformat()
        known = handle.files()
        capped = unreadable = ingested = False
        for transcript in tokens.transcripts(self._watched(), now):
            if not handle.on():
                break
            row = known.get(transcript.key)
            if tokens.unchanged(transcript, row):
                continue
            if budget <= 0 or self._clock() - started >= PASS_SECONDS:
                capped = True
                break
            agys = known.get(transcript.twin)           # what was counted of it from agy's own file (engine/tokens.py)
            read = tokens.read(transcript, row, budget, local=self._local,
                               after=agys["mtime_ns"] / 1e9 if agys is not None else None)
            budget -= read.consumed
            if read.outcome == tokens.UNREADABLE or read.thread_id is None:
                unreadable = True                      # tried again once it changes, or at the next pass
                continue
            if read.outcome == tokens.CAPPED:
                capped = True
            days = {day: numbers for day, numbers in read.days.items() if day >= first_day}
            try:
                handle.ingest(transcript.key, read.thread_id, size=read.size, offset=read.offset,
                              changed_ns=read.changed_ns, days=days, project_key=read.project_key, at=now)
            except Exception:
                unreadable = True
                continue
            ingested = ingested or bool(days)
        scoped.stamp(OptionKey.LAST_INGEST, max(1, int(now)))
        for flag, code in ((ingested, INGESTED), (capped, CAPPED), (unreadable, UNREADABLE)):
            if flag:
                self._count(code)
        return None

    def _count(self, code) -> None:
        try:
            self._scoped.count(code)
        except Exception:
            pass


def make(paths):
    return UsageAnalytics(paths)
