"""Antigravity 2.0 adapter package: measured desktop readers, two-pool tracking, and fail-closed stubs."""
from __future__ import annotations

from .pools import (
    KNOWN_POOLS,
    POOL_CLAUDE_GPT,
    POOL_GEMINI,
    POOL_UNKNOWN,
    STORED_POOLS,
    pool_for_model,
    pool_ready,
    pool_usage,
)
from .source import AntigravitySource, step_turn_id
from .stubs import UnmeasuredCapabilityError

__all__ = [
    "AntigravitySource",
    "KNOWN_POOLS",
    "POOL_CLAUDE_GPT",
    "POOL_GEMINI",
    "POOL_UNKNOWN",
    "STORED_POOLS",
    "UnmeasuredCapabilityError",
    "pool_for_model",
    "pool_ready",
    "pool_usage",
    "step_turn_id",
]
