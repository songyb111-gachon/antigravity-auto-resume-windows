"""Per-pool usage: Antigravity's recorded quota stops, combined with a live reading of `agy usage --json`."""
from __future__ import annotations

from pathlib import Path
import sqlite3
import time
from typing import Callable

from .. import failures
from . import errors, history, paths
from .pools import KNOWN_POOLS

# A-M3 (the reset is read from the stop itself) and A-M9 (credits are safe by sending only after it) are settled;
# a 5-hour and a Claude/GPT-pool stop are unmeasured, but they carry the same ErrorInfo shape or are refused.
AWAITS_MEASUREMENTS: tuple[str, ...] = ()


AFTER_RESET_REASON = "after_reset_only"


def ai_credits_spend_prevented() -> tuple[bool, str]:
    """AI credits are kept safe by sending only into quota (owner's decisions, 2026-12-13).

    The credit setting cannot be read locally (A-M9), so safety does not rest on it: a pool never reads `available`
    while the reset written in its newest quota stop is still ahead, and otherwise only where a live reading says
    every bucket of it that binds has quota left, or, with no reading, once that stop's reset has passed
    (`probe_usage`). `domain.pools.pool_ready` opens a recovery only for that exact pool when it is `available`. The
    continuation then draws on quota. With credit overages on, Antigravity does not stop at all, so nothing waits.
    """
    return (True, AFTER_RESET_REASON)


def _conversation_stops(home: Path, conversation_id: str) -> dict:
    latest = {}
    for step in history.read_error_steps(home, conversation_id):
        error = errors.classify_error(step)
        pool = error["blocked_pool"]
        # Only a quota stop carries a reset; a temporary kind's pool says nothing of the quota.
        if error["category"] == failures.USAGE_LIMIT and error["recoverable"] and pool in KNOWN_POOLS:
            latest.setdefault(pool, (error["stopped_at"], error["reset_at"]))
        if len(latest) == len(KNOWN_POOLS):
            break
    return latest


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


def _combined(reset: float | None, live: dict | None, now: float) -> dict:
    """One pool: a stop's reset still ahead holds it; else the live reading decides; else a stop's reset that has
    passed opens it (the e728fff rule, so a quota stop still continues where `agy` cannot be read); else unknown."""
    if reset is not None and now < reset:
        return {"available": False, "reset_at": reset, "reason": "quota_stop_reset"}
    if isinstance(live, dict) and live.get("available") in (True, False):
        return {"available": live["available"], "reset_at": live.get("reset_at"), "reason": "live_reading"}
    if reset is not None:
        return {"available": True, "reset_at": reset, "reason": "quota_stop_reset"}
    named = live.get("reason") if isinstance(live, dict) else None
    return {"available": None, "reset_at": None, "reason": named if isinstance(named, str) else "quota_stop_unknown"}


def probe_usage(home: Path | None = None, *, now: float | None = None,
                live: Callable[[], dict] | None = None) -> dict:
    """Report each pool's usage from its newest quota stop and, where that does not hold it, `live`'s reading.

    `live` is a quota.QuotaReader's `read`: called only when some pool is not held by a stop's reset still ahead,
    and at most once. Without it, only the stops decide.
    """
    home = Path(home) if home is not None else paths.default_home()
    now = time.time() if now is None else now
    safe, reason = ai_credits_spend_prevented()
    stops = {pool: [] for pool in KNOWN_POOLS}
    try:
        conversations = history.list_conversations(home, include_subagents=True)
        for row in conversations:
            for pool, stop in _conversation_stops(home, row["conversation_id"]).items():
                stops[pool].append(stop)
    except (OSError, sqlite3.Error, ValueError, RuntimeError):
        stops = {pool: [] for pool in KNOWN_POOLS}
    resets = {pool: _newest_reset(records) for pool, records in stops.items()}
    reading = {}
    if live is not None and any(reset is None or now >= reset for reset in resets.values()):
        try:
            taken = live()
        except Exception:
            taken = None
        reading = taken if isinstance(taken, dict) else {}
    snapshot = {pool: _combined(resets[pool], reading.get(pool), now) for pool in KNOWN_POOLS}
    return {
        "pools": snapshot,
        "ai_credits_safe": safe,
        "reason": reason,
        "awaits": AWAITS_MEASUREMENTS,
    }
