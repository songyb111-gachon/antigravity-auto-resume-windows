"""Fail-closed lifecycle hook stub (waits for A-M6; adds no hooks under workspace config)."""
from __future__ import annotations

AWAITS_MEASUREMENTS = ("A-M6",)


def hook_status() -> dict:
    """Report Stop hook support as unmeasured until A-M6 settles."""
    return {
        "supported": False,
        "reason": "unmeasured:A-M6",
        "awaits": AWAITS_MEASUREMENTS,
    }
