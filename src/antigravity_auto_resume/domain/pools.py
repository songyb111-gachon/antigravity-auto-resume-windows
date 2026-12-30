"""Two independent Antigravity 2.0 quota pools: Gemini vs Claude and GPT."""
from __future__ import annotations

import math
import re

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

# Model ids passed to --model: letters, digits, '.', '-', at most 64 chars, never starting with '-'.
MODEL_ID_SHAPE = re.compile(r"[A-Za-z0-9][A-Za-z0-9.-]{0,63}")

_GEMINI_MARKERS = ("gemini",)
_CLAUDE_GPT_MARKERS = ("claude", "chatgpt", "gpt", "o1", "o3", "o4")
_GEMINI_PREFIXES = ("gemini-",)
_CLAUDE_GPT_PREFIXES = ("claude-", "gpt-")


def valid_model_id(value: object) -> bool:
    """Whether `value` is a syntactically valid Antigravity model id for --model."""
    return isinstance(value, str) and MODEL_ID_SHAPE.fullmatch(value) is not None


def _is_orchestrator_model(lowered: str) -> bool:
    """Orchestrator aliases pair two roles (potentially across both quota pools) and never appear on answer steps."""
    return "orchestrator" in re.split(r"[^a-z0-9]+", lowered)


def model_prefix_pool(model_name: str | None) -> str:
    """Map a model id a message may be sent with strictly by its pool prefix (`gemini-` vs `claude-`/`gpt-`). An
    Orchestrator alias has none: a conversation sent on with it is answered by a model of another name."""
    if not valid_model_id(model_name):
        return POOL_UNKNOWN
    lowered = model_name.lower()
    if _is_orchestrator_model(lowered):
        return POOL_UNKNOWN
    if lowered.startswith(_GEMINI_PREFIXES):
        return POOL_GEMINI
    if lowered.startswith(_CLAUDE_GPT_PREFIXES):
        return POOL_CLAUDE_GPT
    return POOL_UNKNOWN


def other_pool(pool: str | None) -> str | None:
    """The complementary quota pool for a known pool, or None."""
    if pool == POOL_GEMINI:
        return POOL_CLAUDE_GPT
    if pool == POOL_CLAUDE_GPT:
        return POOL_GEMINI
    return None


def pool_for_model(model_name: str | None) -> str:
    """Map the model a conversation or a stop names to its independent quota pool. An Orchestrator alias counts as its
    name says: Antigravity's own usage lists Orchestrator under the Gemini models, and a stop of no known pool would
    never be continued."""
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


def answer_model(parsed, marker) -> str | None:
    """The model that answered the turn `marker`'s message began, as the conversation's own record - parsed, as
    the source reads it - names it on that turn's last answer, or None while there is none."""
    if not isinstance(parsed, dict) or not parsed.get("exists") or not isinstance(marker, str) or not marker:
        return None
    turns = [turn for turn in parsed.get("turns") or () if type(turn.get("step_index")) is int]
    asked = [turn["step_index"] for turn in turns if turn.get("type") == "USER_INPUT"]
    began = max((turn["step_index"] for turn in turns
                 if turn.get("type") == "USER_INPUT" and marker in (turn.get("markers") or ())), default=None)
    if began is None:
        return None
    ended = min((step for step in asked if step > began), default=None)
    answers = [(turn["step_index"], turn["model"]) for turn in turns
               if turn.get("type") == "PLANNER_RESPONSE" and turn.get("model")
               and turn["step_index"] >= began and (ended is None or turn["step_index"] < ended)]
    return max(answers, key=lambda answer: answer[0])[1] if answers else None


def pool_room(reading, pool, min_percent: int = 10) -> bool:
    """Whether `reading` shows at least `min_percent` percent left in both windows of `pool`.
    A binding window with no `reset_at` and positive remaining is idle and full."""
    if not isinstance(reading, dict) or pool not in KNOWN_POOLS:
        return False
    if type(min_percent) is not int or not 1 <= min_percent <= 100:
        return False
    entry = reading.get(pool)
    if not isinstance(entry, dict) or entry.get("available") is not True:
        return False
    binding = [bucket for bucket in entry.get("buckets", ())
               if isinstance(bucket, dict) and bucket.get("disabled") is False]
    by_window = {}
    for bucket in binding:
        window = bucket.get("window")
        if window not in KNOWN_WINDOWS:
            continue
        if window in by_window:
            return False
        by_window[window] = bucket
    if set(by_window) != set(KNOWN_WINDOWS):
        return False
    threshold = min_percent / 100.0
    for bucket in by_window.values():
        if bucket.get("fraction") is not True:
            return False
        remaining = bucket.get("remaining")
        if type(remaining) not in (int, float) or not math.isfinite(remaining) or not 0.0 <= remaining <= 1.0:
            return False
        if bucket.get("reset_at") is None:
            if remaining <= 0:
                return False
            continue
        if remaining + 1e-9 < threshold:
            return False
    return True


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
