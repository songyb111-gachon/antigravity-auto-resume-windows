"""Antigravity 2.0 adapter package: measured desktop readers, two-pool tracking, and fail-closed stubs."""
from __future__ import annotations

from .pools import (
    KNOWN_POOLS,
    POOL_CLAUDE_GPT,
    POOL_GEMINI,
    POOL_UNKNOWN,
    pool_for_model,
    pool_ready,
)
from .stubs import UnmeasuredCapabilityError

__all__ = [
    "KNOWN_POOLS",
    "POOL_CLAUDE_GPT",
    "POOL_GEMINI",
    "POOL_UNKNOWN",
    "UnmeasuredCapabilityError",
    "pool_for_model",
    "pool_ready",
]
