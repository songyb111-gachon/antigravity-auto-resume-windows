"""Fail-closed per-pool usage and AI-credit safety probe stub (waits for A-M3, A-M9, A-M10)."""
from __future__ import annotations

from pathlib import Path

from .pools import POOL_CLAUDE_GPT, POOL_GEMINI

AWAITS_MEASUREMENTS = ("A-M3", "A-M9", "A-M10")
_UNMEASURED_REASON = "unmeasured:A-M3,A-M9,A-M10"


def ai_credits_spend_prevented() -> tuple[bool, str]:
    """Fail closed until A-M3/A-M9/A-M10 prove baseline refill without spending AI credits."""
    return (False, _UNMEASURED_REASON)


def probe_usage(home: Path | None = None) -> dict:
    """Return a fail-closed two-pool quota snapshot pending A-M3, A-M9, and A-M10."""
    _ = home
    return {
        "pools": {
            POOL_GEMINI: {
                "available": None,
                "reset_at": None,
                "reason": _UNMEASURED_REASON,
            },
            POOL_CLAUDE_GPT: {
                "available": None,
                "reset_at": None,
                "reason": _UNMEASURED_REASON,
            },
        },
        "ai_credits_safe": False,
        "reason": _UNMEASURED_REASON,
        "awaits": AWAITS_MEASUREMENTS,
    }
