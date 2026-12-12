"""Per-pool reset evidence from Antigravity's recorded quota stops."""
from __future__ import annotations

from pathlib import Path
import sqlite3
import time

from .. import failures
from . import errors, history, paths
from .pools import KNOWN_POOLS

# A-M3 (the reset is read from the stop itself) and A-M9 (credits are safe by sending only after it) are settled;
# a 5-hour and a Claude/GPT-pool stop are unmeasured, but they carry the same ErrorInfo shape or are refused.
AWAITS_MEASUREMENTS: tuple[str, ...] = ()


AFTER_RESET_REASON = "after_reset_only"


def ai_credits_spend_prevented() -> tuple[bool, str]:
    """AI credits are kept safe by sending only after the stop's own reset (owner's decision, 2026-12-13).

    The credit setting cannot be read locally (A-M9), so safety does not rest on it: a pool reads `available`
    only once the reset time written in its newest quota stop has passed (`probe_usage`), and
    `domain.pools.pool_ready` opens a recovery only for that exact pool when it is `available`. The continuation
    then draws on the refreshed quota. With credit overages on, Antigravity does not stop at all, so nothing waits.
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


def probe_usage(home: Path | None = None, *, now: float | None = None) -> dict:
    """Report each pool's latest known reset independently of the AI-credit gate."""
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
    snapshot = {}
    for pool, records in stops.items():
        reset = _newest_reset(records)
        snapshot[pool] = {
            "available": None if reset is None else now >= reset,
            "reset_at": reset,
            "reason": "quota_stop_unknown" if reset is None else "quota_stop_reset",
        }
    return {
        "pools": snapshot,
        "ai_credits_safe": safe,
        "reason": reason,
        "awaits": AWAITS_MEASUREMENTS,
    }
