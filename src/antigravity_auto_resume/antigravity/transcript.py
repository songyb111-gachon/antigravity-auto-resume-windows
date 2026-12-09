"""Read-only parser for Antigravity untruncated transcript_full JSONL logs (measured A-M1)."""
from __future__ import annotations

import json
from pathlib import Path

from ..domain import ids
from .paths import assert_safe_read_path, transcript_full_path
from .pools import POOL_UNKNOWN, pool_for_model


def can_trust_compact_row(row: dict) -> bool:
    """Return False when a compact transcript row has truncated fields (A-M1)."""
    if not isinstance(row, dict):
        return False
    truncated = row.get("truncated_fields")
    return not truncated


def _extract_markers(content: object) -> list[str]:
    return ids.find_markers(content)


def read_transcript_full(home: Path, conversation_id: str) -> dict:
    """Read `transcript_full.jsonl` read-only and return structured metadata and markers.

    Never raises or logs raw prompt content; extracts only delivery markers,
    error text on ERROR_MESSAGE steps, and per-step `model` -> `conversation_pool`.
    """
    if not ids.is_uuid(conversation_id):
        raise ValueError("conversation_id must be a canonical lowercase UUID")
    path = assert_safe_read_path(transcript_full_path(home, conversation_id))
    if not path.is_file():
        return {
            "exists": False,
            "user_inputs": [],
            "turns": [],
            "errors": [],
            "markers": [],
            "last_step_index": None,
            "conversation_model": None,
            "conversation_pool": POOL_UNKNOWN,
        }
    user_inputs = []
    turns = []
    errors = []
    markers = []
    last_step_index: int | None = None
    latest_model: str | None = None
    with path.open("r", encoding="utf-8") as handle:
        for line in handle:
            stripped = line.strip()
            if not stripped:
                continue
            try:
                row = json.loads(stripped)
            except ValueError:
                continue
            if not isinstance(row, dict):
                continue
            step_index = row.get("step_index")
            if isinstance(step_index, int) and not isinstance(step_index, bool):
                last_step_index = step_index if last_step_index is None else max(last_step_index, step_index)
            model = row.get("model")
            if isinstance(model, str) and model.strip():
                latest_model = model.strip()
            step_type = row.get("type")
            if step_type == "USER_INPUT":
                trusted = can_trust_compact_row(row)
                row_markers = _extract_markers(row.get("content")) if trusted else []
                markers.extend(row_markers)
                user_inputs.append({
                    "step_index": step_index,
                    "created_at": row.get("created_at"),
                    "source": row.get("source"),
                    "status": row.get("status"),
                    "markers": row_markers,
                })
                turns.append({
                    "type": step_type,
                    "step_index": step_index,
                    "created_at": row.get("created_at"),
                    "status": row.get("status"),
                })
            elif step_type == "PLANNER_RESPONSE":
                turns.append({
                    "type": step_type,
                    "step_index": step_index,
                    "created_at": row.get("created_at"),
                    "status": row.get("status"),
                })
            if step_type == "ERROR_MESSAGE" or row.get("status") == "ERROR":
                error_value = row.get("error")
                row_model = model.strip() if isinstance(model, str) and model.strip() else latest_model
                errors.append({
                    "type": step_type,
                    "status": row.get("status"),
                    "step_index": step_index,
                    "created_at": row.get("created_at"),
                    "model": row_model,
                    "error": error_value if isinstance(error_value, str) else str(error_value or ""),
                })
    return {
        "exists": True,
        "user_inputs": user_inputs,
        "turns": turns,
        "errors": errors,
        "markers": list(dict.fromkeys(markers)),
        "last_step_index": last_step_index,
        "conversation_model": latest_model,
        "conversation_pool": pool_for_model(latest_model),
    }
