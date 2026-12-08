"""Fail-closed quota/transient error classifier stub (waits for A-M2)."""
from __future__ import annotations

from .pools import POOL_UNKNOWN, pool_for_model

AWAITS_MEASUREMENTS = ("A-M2",)


def classify_error(entry: dict | None, *, conversation_model: str | None = None) -> dict:
    """Fail closed until A-M2 measures Antigravity quota/transient error payloads.

    Preserves `conversation_pool` from `conversation_model`, keeps `blocked_pool` as
    POOL_UNKNOWN, and marks `recoverable` False so no unmeasured failure triggers a send.
    """
    return {
        "recoverable": False,
        "category": None,
        "conversation_model": conversation_model,
        "conversation_pool": pool_for_model(conversation_model),
        "blocked_pool": POOL_UNKNOWN,
        "reason": "unmeasured:A-M2",
        "awaits": AWAITS_MEASUREMENTS,
    }
