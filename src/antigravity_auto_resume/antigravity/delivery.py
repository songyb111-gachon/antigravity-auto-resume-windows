"""Fail-closed live delivery confirmation stub (waits for A-M5; uses A-M1 marker scan)."""
from __future__ import annotations

from pathlib import Path

from .transcript import read_transcript_full

AWAITS_MEASUREMENTS = ("A-M5",)


def check_marker_in_transcript(home: Path, conversation_id: str, marker: str) -> bool:
    """Check whether `marker` appears on any USER_INPUT step in `transcript_full.jsonl` (A-M1)."""
    if not marker:
        return False
    parsed = read_transcript_full(home, conversation_id)
    return marker in parsed["markers"]


def confirm_live_delivery(home: Path, conversation_id: str, marker: str) -> dict:
    """Report transcript marker visibility while failing closed on live send confirmation (A-M5)."""
    seen = check_marker_in_transcript(home, conversation_id, marker)
    return {
        "confirmed": False,
        "marker_seen": seen,
        "reason": "unmeasured:A-M5",
        "awaits": AWAITS_MEASUREMENTS,
    }
