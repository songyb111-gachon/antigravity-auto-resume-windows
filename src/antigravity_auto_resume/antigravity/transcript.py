"""Read-only parser for Antigravity untruncated transcript_full JSONL logs (measured A-M1)."""
from __future__ import annotations

from datetime import datetime, timezone
import json
import os
from pathlib import Path

from ..domain import ids
from ..domain.errors import SourceError
from .paths import assert_safe_read_path, transcript_full_path
from .pools import POOL_UNKNOWN, pool_for_model

# B6: a transcript is read whole, a line at a time, only up to this size - v0.6.26's cap on a rollout read from start
# to end. A larger one is not read at all: a decision made from part of a conversation could miss our marker or a later
# turn of the person's, so its conversation is left alone rather than judged from what fitted.
MAX_TRANSCRIPT_BYTES = 32 * 1024 * 1024


class TranscriptTooLarge(SourceError):
    """A transcript past MAX_TRANSCRIPT_BYTES, or one that grew past it while it was read: nothing of it is used."""


def can_trust_compact_row(row: dict) -> bool:
    """Return False when a compact transcript row has truncated fields (A-M1)."""
    if not isinstance(row, dict):
        return False
    truncated = row.get("truncated_fields")
    return not truncated


def _user_markers(row: dict) -> list[str]:
    content = row.get("content")
    if row.get("source") != "USER_EXPLICIT" or not isinstance(content, str) or not can_trust_compact_row(row):
        return []
    # Check 5: the app appends metadata after the request. It cannot prove what a person sent.
    tag = "<USER_REQUEST>\n"
    if content.startswith(tag):
        content, end, _ = content[len(tag):].partition("\n</USER_REQUEST>")
        if not end:
            return []
    return ids.find_markers(content)


def _parse_iso_epoch(value: object) -> float | None:
    """Parse ISO-8601 UTC timestamp string or numeric epoch into seconds since epoch."""
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value)
    if not isinstance(value, str) or not value.strip():
        return None
    text = value.strip()
    if text.endswith("Z"):
        text = text[:-1] + "+00:00"
    try:
        parsed = datetime.fromisoformat(text)
    except ValueError:
        return None
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return parsed.timestamp()


def read_transcript_full(home: Path, conversation_id: str) -> dict:
    """Read `transcript_full.jsonl` read-only and return structured metadata and markers.

    Never raises or logs raw prompt content; extracts only delivery markers,
    error text on ERROR_MESSAGE steps, token counts, and per-step `model` -> `conversation_pool`.
    A transcript past MAX_TRANSCRIPT_BYTES raises TranscriptTooLarge (B6), which the engine reads as a failed read.
    """
    if not ids.is_uuid(conversation_id):
        raise ValueError("conversation_id must be a canonical lowercase UUID")
    path = assert_safe_read_path(transcript_full_path(home, conversation_id))
    if not path.is_file():
        return {
            "exists": False,
            "complete": False,
            "user_inputs": [],
            "turns": [],
            "errors": [],
            "markers": [],
            "last_step_index": None,
            "token_total": None,
            "conversation_model": None,
            "conversation_pool": POOL_UNKNOWN,
        }
    user_inputs = []
    turns = []
    errors = []
    markers = []
    last_step_index: int | None = None
    token_sum = 0
    saw_tokens = False
    complete = True
    latest_model: str | None = None
    path = assert_safe_read_path(path.resolve(strict=True))
    with path.open("rb") as handle:
        before = os.fstat(handle.fileno())
        if before.st_size > MAX_TRANSCRIPT_BYTES:
            raise TranscriptTooLarge("Transcript larger than the read cap")
        taken = 0
        while True:
            # Bounded even for one long line, and for a file that grows while it is read.
            raw = handle.readline(MAX_TRANSCRIPT_BYTES - taken + 1)
            if not raw:
                break
            taken += len(raw)
            if taken > MAX_TRANSCRIPT_BYTES:
                raise TranscriptTooLarge("Transcript larger than the read cap")
            if not raw.strip():
                continue
            try:
                row = json.loads(raw.decode("utf-8"))
            except (ValueError, RecursionError):
                complete = False
                continue
            if not isinstance(row, dict):
                complete = False
                continue
            step_index = row.get("step_index")
            if type(step_index) is not int or step_index < 0 or (
                    last_step_index is not None and step_index <= last_step_index):
                complete = False
            else:
                last_step_index = step_index
            for token_field in ("input_tokens", "output_tokens", "cache_read_tokens"):
                tok = row.get(token_field)
                if isinstance(tok, int) and not isinstance(tok, bool) and tok >= 0:
                    token_sum += tok
                    saw_tokens = True
            model = row.get("model")
            if isinstance(model, str) and model.strip():
                latest_model = model.strip()
            step_type = row.get("type")
            created_at = row.get("created_at")
            created_at_epoch = _parse_iso_epoch(created_at)
            if step_type == "USER_INPUT":
                trusted = can_trust_compact_row(row)
                row_markers = _user_markers(row)
                if trusted:
                    markers.extend(ids.find_markers(row.get("content")))
                user_inputs.append({
                    "step_index": step_index,
                    "created_at": created_at,
                    "created_at_epoch": created_at_epoch,
                    "source": row.get("source"),
                    "content_complete": trusted and isinstance(row.get("content"), str) and bool(row["content"].strip()),
                    "status": row.get("status"),
                    "markers": row_markers,
                })
                turns.append({
                    "type": step_type,
                    "step_index": step_index,
                    "created_at": created_at,
                    "created_at_epoch": created_at_epoch,
                    "status": row.get("status"),
                    "markers": row_markers,
                })
            elif step_type == "PLANNER_RESPONSE":
                turns.append({
                    "type": step_type,
                    "step_index": step_index,
                    "created_at": created_at,
                    "created_at_epoch": created_at_epoch,
                    "status": row.get("status"),
                    "model": model.strip() if isinstance(model, str) and model.strip() else None,
                    "markers": [],
                })
            if step_type == "ERROR_MESSAGE" or row.get("status") == "ERROR":
                error_value = row.get("error")
                row_model = model.strip() if isinstance(model, str) and model.strip() else latest_model
                errors.append({
                    "type": step_type,
                    "status": row.get("status"),
                    "step_index": step_index,
                    "created_at": created_at,
                    "created_at_epoch": created_at_epoch,
                    "model": row_model,
                    "error": error_value if isinstance(error_value, str) else str(error_value or ""),
                })
        after = path.stat()
        # There is no read lock. A file that grew or was replaced during the read may hide a later turn.
        complete = complete and taken == before.st_size and os.path.samestat(before, after) and (
            before.st_size, before.st_mtime_ns) == (after.st_size, after.st_mtime_ns)
    return {
        "exists": True,
        "complete": complete,
        "user_inputs": user_inputs,
        "turns": turns,
        "errors": errors,
        "markers": list(dict.fromkeys(markers)),
        "last_step_index": last_step_index,
        "token_total": token_sum if saw_tokens else None,
        "conversation_model": latest_model,
        "conversation_pool": pool_for_model(latest_model),
    }


def answer_model(parsed, marker) -> str | None:
    """The model that answered the turn `marker`'s message began, as the transcript (`read_transcript_full`) names it on
    that turn's last answer, or None while there is none."""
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
