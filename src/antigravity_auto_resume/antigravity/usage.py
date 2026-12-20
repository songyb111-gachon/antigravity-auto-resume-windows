"""Per-pool usage: Antigravity's recorded quota stops, combined with a live reading of `agy usage --json`."""
from __future__ import annotations

import math
from pathlib import Path
import sqlite3
import time
from typing import Callable

from .. import failures
from ..domain.states import EPOCH_USAGE
from ..domain import usage as readings
from . import errors, history, paths
from .pools import KNOWN_POOLS

_WINDOWS = {"5h": ("primary", 300), "weekly": ("secondary", 10080)}
_SLOT_ORDER = {slot: index for index, slot in enumerate(readings.SLOTS)}

# A-M3 (the reset is read from the stop itself) and A-M9 (credits are safe by sending only after it) are settled;
# a 5-hour and a Claude/GPT-pool stop are unmeasured, but they carry the same ErrorInfo shape or are refused.
AWAITS_MEASUREMENTS: tuple[str, ...] = ()


AFTER_RESET_REASON = "after_reset_only"


def ai_credits_spend_prevented() -> tuple[bool, str]:
    """AI credits are kept safe by sending only into quota (owner's decisions, 2026-12-13).

    The credit setting cannot be read locally (A-M9), so safety does not rest on it: a pool never reads `available`
    while the reset written in its newest quota stop is still ahead, and otherwise only where a live reading says
    every bucket of it that binds has quota left, or, with no reading, once that stop's reset has passed
    (`probe_usage`). Only a temporary error from after that stop is answered by the live reading of both windows before
    that reset (engine/livequota.py). `domain.pools.pool_ready` opens a recovery only for that exact pool when it is
    `available`. The continuation then draws on quota. With credit overages on, Antigravity does not stop at all, so
    nothing waits.
    """
    return (True, AFTER_RESET_REASON)


def _conversation_stops(home: Path, conversation_id: str) -> dict:
    latest = {}
    for step in history.read_error_steps(home, conversation_id):
        error = errors.classify_error(step)
        pool = error["blocked_pool"]
        # Only a quota stop carries a reset; a temporary kind's pool says nothing of the quota.
        if error["category"] == failures.USAGE_LIMIT and error["recoverable"] and pool in KNOWN_POOLS:
            # Its time by the limit's own words, and where they say none the step's: the second orders nothing.
            stopped = error["stopped_at"]
            latest.setdefault(pool, (stopped, error["reset_at"], step["stop_epoch"] if stopped is None else stopped))
        if len(latest) == len(KNOWN_POOLS):
            break
    return latest


def _newest_stop(times: list[float | None]) -> float | None:
    """When a pool's newest quota stop was, or None where there is none or one of them does not say."""
    return max(times) if times and None not in times else None


def _newest_reset(stops: list[tuple[float | None, float]]) -> float | None:
    if not stops:
        return None
    if any(timestamp is None for timestamp, _ in stops):
        # Across conversations, unrelated step indices cannot establish which stop came last.
        resets = {reset for _, reset in stops}
    else:
        newest = max(timestamp for timestamp, _ in stops)
        resets = {reset for timestamp, reset in stops if timestamp == newest}
    return resets.pop() if len(resets) == 1 else None


def _combined(reset: float | None, live: dict | None, now: float, unread: bool = False) -> dict:
    """One pool: a stop's reset still ahead holds it; else the live reading decides; else a stop's reset that has
    passed opens it (the e728fff rule, so a quota stop still continues where `agy` cannot be read); else unknown. Where a
    conversation's stops could not be read (`unread`), a later one may be among them: no passed reset opens the pool."""
    if reset is not None and now < reset:
        return {"available": False, "reset_at": reset, "reason": "quota_stop_reset"}
    if isinstance(live, dict) and live.get("available") in (True, False):
        return {"available": live["available"], "reset_at": live.get("reset_at"), "reason": "live_reading"}
    named = live.get("reason") if isinstance(live, dict) else None
    named = named if isinstance(named, str) else "quota_stop_unknown"
    if reset is not None and not unread:
        # With why no live reading said it: for a temporary stop this opens nothing (domain/pools.py pool_usage).
        return {"available": True, "reset_at": reset, "reason": "quota_stop_reset", "unread": named}
    return {"available": None, "reset_at": None, "reason": named}


def live_windows(reading: dict) -> list[dict] | None:
    """Allowlisted usage windows from `live`'s reading only (never from a stop's reset), in fixed pool and slot order."""
    if not isinstance(reading, dict):
        return None
    found = []
    for pool in KNOWN_POOLS:
        entry = reading.get(pool)
        buckets = entry.get("buckets") if isinstance(entry, dict) else None
        if not isinstance(buckets, list):
            continue
        pool_windows = []
        for bucket in buckets:
            if not isinstance(bucket, dict) or bucket.get("disabled") is not False:
                continue
            if bucket.get("fraction") is not True:
                continue
            mapped = _WINDOWS.get(bucket.get("window"))
            if mapped is None:
                continue
            remaining = bucket.get("remaining")
            if type(remaining) not in (int, float) or not math.isfinite(remaining) or not 0.0 <= remaining <= 1.0:
                continue
            used = round((1.0 - float(remaining)) * 100.0, 6)
            if remaining > 0.0 and used >= 100.0:
                used = 99.999999
            if used < 0.0:
                used = 0.0
            reset = bucket.get("reset_at")
            reset_at = (int(reset) if type(reset) in (int, float) and math.isfinite(reset)
                        and EPOCH_USAGE[0] <= int(reset) <= EPOCH_USAGE[1] else None)
            slot, minutes = mapped
            pool_windows.append({
                "bucket": pool,
                "window": slot,
                "used_percent": used,
                "window_minutes": minutes,
                "reset_at": reset_at,
            })
        pool_windows.sort(key=lambda item: _SLOT_ORDER[item["window"]])
        found.extend(pool_windows)
    return readings.windows_of({"windows": found})


def probe_usage(home: Path | None = None, *, now: float | None = None,
                live: Callable[[], dict] | None = None, age: Callable[[], float | None] | None = None,
                extra_sources=()) -> dict:
    """Report each pool's usage from its newest quota stop and, where that does not hold it, `live`'s reading.

    `live` is a quota.QuotaReader's `read`: called only when some pool is not held by a stop's reset still ahead,
    and at most once. Without it, only the stops decide. `age` is its `age`: a reading it returns may be minutes old,
    and is said with the time it was taken (`windows_at`). `extra_sources` are other stores that spend the same pools: their
    stops count beside `home`'s, and `extra_unread` says that one of them could not be read.
    """
    home = Path(home) if home is not None else paths.default_home()
    now = time.time() if now is None else now
    safe, reason = ai_credits_spend_prevented()
    stops = {pool: [] for pool in KNOWN_POOLS}
    stopped = {pool: [] for pool in KNOWN_POOLS}
    # Each store, and each conversation of it, read by itself: one that cannot be read costs its own stops alone.
    unread = {True: False, False: False}                        # of this home (True), and of the other stores
    for source in (None, *extra_sources):
        try:
            root, rows = ((home, history.list_conversations(home, include_subagents=True)) if source is None
                          else (source.home, source.conversations()))
        except (OSError, sqlite3.Error, ValueError, RuntimeError):
            unread[source is None] = True
            continue
        for row in rows:
            try:
                found = _conversation_stops(root, row["conversation_id"])
            except (OSError, sqlite3.Error, ValueError, RuntimeError):
                unread[source is None] = True
                continue
            for pool, stop in found.items():
                stops[pool].append(stop[:2])
                stopped[pool].append(stop[2])
    resets = {pool: _newest_reset(records) for pool, records in stops.items()}
    reading, taken_ago = {}, None
    if live is not None and any(reset is None or now >= reset for reset in resets.values()):
        try:
            # Asked first: a refresh that ends between the two makes the reading younger than it is said to be, never older.
            taken_ago = age() if age is not None else None
            taken = live()
        except Exception:
            taken = None
        reading = taken if isinstance(taken, dict) else {}
    snapshot = {pool: _combined(resets[pool], reading.get(pool), now, unread[True]) for pool in KNOWN_POOLS}
    result = {
        "pools": snapshot,
        "ai_credits_safe": safe,
        "reason": reason,
        "awaits": AWAITS_MEASUREMENTS,
        # When each pool's newest stop was: a live reading taken before it says nothing of the quota since.
        "stopped_at": {pool: _newest_stop(times) for pool, times in stopped.items()},
    }
    windows = live_windows(reading)
    if windows is not None:
        result["windows"] = windows
        result["windows_at"] = round(now - (taken_ago or 0))
    if unread[False]:
        result["extra_unread"] = True
    return result
