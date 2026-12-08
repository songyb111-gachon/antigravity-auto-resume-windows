"""Fail-closed `agy` CLI discovery stub (waits for A-M8; never spawns `agy`)."""
from __future__ import annotations

AWAITS_MEASUREMENTS = ("A-M8",)


def probe_agy_cli() -> dict:
    """Report `agy` CLI availability without spawning any binary until A-M8 completes."""
    return {
        "installed": False,
        "supported": False,
        "reason": "unmeasured:A-M8",
        "awaits": AWAITS_MEASUREMENTS,
    }
