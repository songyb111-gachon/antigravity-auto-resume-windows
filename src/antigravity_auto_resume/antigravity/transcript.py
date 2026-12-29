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
    active_steps: list[tuple[int, int, bool, str | None]] = []
    abandoned_markers: set[str] = set()
    last_step_index: int | None = None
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
            step_type = row.get("type")
            rewound_step = False
            if type(step_index) is not int or step_index < 0:
                complete = False
            elif last_step_index is not None and step_index <= last_step_index:
                # Antigravity Desktop appends the new branch when a person edits, retries, or rewinds an earlier user
                # turn, starting at that active USER_INPUT step_index while overwriting SQLite steps from there onward.
                if (
                    complete
                    and step_type == "USER_INPUT"
                    and row.get("source") == "USER_EXPLICIT"
                    and any(item["step_index"] == step_index for item in user_inputs)
                ):
                    for item in user_inputs:
                        if item["step_index"] >= step_index:
                            abandoned_markers.update(item["markers"])
                    active_steps = [entry for entry in active_steps if entry[0] < step_index]
                    user_inputs = [item for item in user_inputs if item["step_index"] < step_index]
                    turns = [item for item in turns if item["step_index"] < step_index]
                    errors = [item for item in errors if item["step_index"] < step_index]
                    latest_model = next(
                        (entry[3] for entry in reversed(active_steps) if entry[3] is not None),
                        None,
                    )
                    last_step_index = step_index
                    rewound_step = True
                else:
                    complete = False
            else:
                last_step_index = step_index
            row_tokens = 0
            row_saw_tokens = False
            for token_field in ("input_tokens", "output_tokens", "cache_read_tokens"):
                tok = row.get(token_field)
                if isinstance(tok, int) and not isinstance(tok, bool) and tok >= 0:
                    row_tokens += tok
                    row_saw_tokens = True
            model = row.get("model")
            clean_model = model.strip() if isinstance(model, str) and model.strip() else None
            if clean_model is not None:
                latest_model = clean_model
            active_steps.append((step_index if type(step_index) is int else -1, row_tokens, row_saw_tokens, clean_model))
            created_at = row.get("created_at")
            created_at_epoch = _parse_iso_epoch(created_at)
            if step_type == "USER_INPUT":
                trusted = can_trust_compact_row(row)
                body_markers = _user_markers(row)
                if trusted:
                    markers.extend(ids.find_markers(row.get("content")))
                if rewound_step:
                    abandoned_markers.update(body_markers)
                    row_markers = []
                else:
                    row_markers = [m for m in body_markers if m not in abandoned_markers]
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
                    "model": clean_model,
                    "markers": [],
                })
            if step_type == "ERROR_MESSAGE" or row.get("status") == "ERROR":
                error_value = row.get("error")
                row_model = clean_model if clean_model is not None else latest_model
                errors.append({
                    "type": step_type,
                    "status": row.get("status"),
                    "step_index": step_index,
                    "created_at": created_at,
                    "created_at_epoch": created_at_epoch,
                    "model": row_model,
                    "error": error_value if isinstance(error_value, str) else str(error_value or ""),
                })
        if abandoned_markers:
            for item in user_inputs:
                if item["markers"]:
                    item["markers"] = [m for m in item["markers"] if m not in abandoned_markers]
            for item in turns:
                if item["markers"]:
                    item["markers"] = [m for m in item["markers"] if m not in abandoned_markers]
        saw_tokens = any(entry[2] for entry in active_steps)
        token_sum = sum(entry[1] for entry in active_steps)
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
