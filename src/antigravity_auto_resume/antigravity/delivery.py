"""Delivery proof: our marker in a person's turn of the conversation's full transcript (A-M5, A4).

Check 5 (2026-12-11, Desktop 2.38.0) measured it: the relay's message lands verbatim in that conversation's
`transcript_full.jsonl` as a USER_INPUT row, marker included. The relay's receipt only says the send was accepted;
the marker in the transcript is what proves the message arrived. The compact `transcript.jsonl` is never trusted.
"""
from __future__ import annotations

from pathlib import Path

from .transcript import read_transcript_full

AWAITS_MEASUREMENTS: tuple[str, ...] = ()
CONFIRMED, NOT_SEEN = "marker_in_transcript", "marker_not_in_transcript"


def check_marker_in_transcript(home: Path, conversation_id: str, marker: str, *, after_ordinal=-1) -> bool:
    """Count only an unambiguous marker in a complete user request after the given step."""
    if not marker:
        return False
    parsed = read_transcript_full(home, conversation_id)
    hits = [row["step_index"] for row in parsed["user_inputs"] for proof in row["markers"] if proof == marker]
    return parsed["complete"] and len(hits) == 1 and hits[0] > after_ordinal


def confirm_live_delivery(home: Path, conversation_id: str, marker: str, *, after_ordinal=-1) -> dict:
    """Whether the continuation carrying `marker` reached the conversation, by the measured proof (A-M5).

    Confirmed only by the marker in a trusted USER_INPUT row; anything else is not confirmed, never "not sent".
    """
    seen = check_marker_in_transcript(home, conversation_id, marker, after_ordinal=after_ordinal)
    return {
        "confirmed": seen,
        "marker_seen": seen,
        "reason": CONFIRMED if seen else NOT_SEEN,
        "awaits": AWAITS_MEASUREMENTS,
    }


def user_input_after(parsed: dict, step_index: int) -> dict:
    """Trusted USER_INPUT rows for a read-only comparison to the Desktop's steps database."""
    users = {}
    if not parsed["complete"]:
        return users
    for row in parsed["user_inputs"]:
        index = row["step_index"]
        if type(index) is int and index > step_index:
            # Two rows for an index make its sender and marker ambiguous.
            users[index] = row if row["content_complete"] and index not in users else None
    return users
