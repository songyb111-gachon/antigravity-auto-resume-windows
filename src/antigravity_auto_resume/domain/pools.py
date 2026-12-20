"""Two independent Antigravity 2.0 quota pools: Gemini vs Claude and GPT."""
from __future__ import annotations

POOL_GEMINI = "gemini"
POOL_CLAUDE_GPT = "claude_gpt"
POOL_UNKNOWN = "unknown"
KNOWN_POOLS = (POOL_GEMINI, POOL_CLAUDE_GPT)
STORED_POOLS = ("", POOL_GEMINI, POOL_CLAUDE_GPT, POOL_UNKNOWN)
# A live reading of the pools (antigravity/quota.py takes it), as the engine asks about one: the windows each pool has,
# the reason the reading gives, the one given while it is still being taken, and for how many seconds one is used before
# another is taken.
KNOWN_WINDOWS = ("5h", "weekly")
LIVE_READING = "live_reading"
READING_PENDING = "agy_reading_pending"
READING_SECONDS = 300

_GEMINI_MARKERS = ("gemini",)
_CLAUDE_GPT_MARKERS = ("claude", "chatgpt", "gpt", "o1", "o3", "o4")


def pool_for_model(model_name: str | None) -> str:
    """Map an Antigravity model identifier to its independent quota pool."""
    if not isinstance(model_name, str):
        return POOL_UNKNOWN
    normalized = model_name.strip().lower()
    if not normalized:
        return POOL_UNKNOWN
    if any(token in normalized for token in _GEMINI_MARKERS):
        return POOL_GEMINI
    if any(token in normalized for token in _CLAUDE_GPT_MARKERS):
        return POOL_CLAUDE_GPT
    return POOL_UNKNOWN


def complete_pool(reading, pool) -> bool:
    """Advanced sends require a live positive reading of both windows in the sending pool."""
    entry = reading.get(pool) if isinstance(reading, dict) and pool in KNOWN_POOLS else None
    if not isinstance(entry, dict) or entry.get("available") is not True:
        return False
    binding = [bucket for bucket in entry.get("buckets", ()) if bucket.get("disabled") is False]
    return ({bucket.get("window") for bucket in binding} >= set(KNOWN_WINDOWS)
            and all(type(bucket.get("remaining")) in (float, int) and bucket["remaining"] > 0 for bucket in binding))


def pool_ready(usage_snapshot: dict | None, blocked_pool: str | None) -> tuple[bool, str]:
    """Fail-closed readiness check for waiting recoveries.

    Unlocks ONLY when the exact exceeded pool (`blocked_pool`) is known,
    `ai_credits_safe` is explicitly True, and that pool reports `available` True.
    Never unlocks one pool from the other pool's availability or when the pool
    is unknown.
    """
    if blocked_pool not in KNOWN_POOLS:
        return (False, "unknown_blocked_pool")
    if not isinstance(usage_snapshot, dict):
        return (False, str(POOL_UNKNOWN) + "_usage")
    if usage_snapshot.get("ai_credits_safe") is not True:
        return (False, "ai_credits_not_safe")
    pools = usage_snapshot.get("pools")
    if not isinstance(pools, dict):
        return (False, "missing_pool_state")
    entry = pools.get(blocked_pool)
    if not isinstance(entry, dict):
        return (False, "missing_blocked_pool")
    if entry.get("available") is True:
        return (True, "ready")
    reason = entry.get("reason")
    return (False, str(reason) if reason else "pool_unavailable")


def pool_usage(usage_snapshot: dict | None, blocked_pool: str | None, *, live_only: bool = False) -> dict:
    """Project a backend usage reading onto a record's exact blocked quota pool.

    For legacy single-pool records (`blocked_pool` empty and no `"pools"` dict in
    the snapshot), the usage reading is returned untouched. Once a record carries a
    pool (or the snapshot carries `"pools"`), availability and `reset_at` come ONLY
    from `usage_snapshot["pools"][blocked_pool]` and fail closed when unknown or
    when `ai_credits_safe` is not explicitly True.

    `live_only` is for a record that is no quota stop: an earlier quota stop's reset having passed (antigravity/usage.py
    `quota_stop_reset`) says nothing of the quota now, so only a live reading opens the pool for it - without one
    (no `agy`, or a reading that failed) it is unknown, and nothing is sent (the maintainer, 2026-12-13).
    """
    if not isinstance(usage_snapshot, dict):
        return {"available": None, "reset_at": None}
    if not blocked_pool and not isinstance(usage_snapshot.get("pools"), dict):
        return usage_snapshot
    ready, reason = pool_ready(usage_snapshot, blocked_pool)
    pools = usage_snapshot.get("pools")
    entry = (pools.get(blocked_pool)
             if isinstance(pools, dict) and blocked_pool in KNOWN_POOLS else None)
    reset_at = entry.get("reset_at") if isinstance(entry, dict) else None
    if ready and live_only and entry.get("reason") == "quota_stop_reset":
        return {"available": None, "reset_at": None, "pool": blocked_pool,
                "reason": entry.get("unread") or "quota_stop_reset"}
    if ready:
        return {"available": True, "reset_at": reset_at, "pool": blocked_pool, "reason": reason}
    if (usage_snapshot.get("ai_credits_safe") is True
            and isinstance(entry, dict) and entry.get("available") is False):
        return {"available": False, "reset_at": reset_at, "pool": blocked_pool, "reason": reason}
    return {"available": None, "reset_at": reset_at, "pool": blocked_pool or "", "reason": reason}
