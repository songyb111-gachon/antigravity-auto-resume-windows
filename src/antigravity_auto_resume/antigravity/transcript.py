"""Read-only parser for Antigravity untruncated transcript_full JSONL logs (measured A-M1)."""
from __future__ import annotations

import json
from pathlib import Path
import re

from ..domain import ids
from .paths import assert_safe_read_path, transcript_full_path
from .pools import POOL_UNKNOWN, pool_for_model

_MARKER_RE = re.compile(re.escape(ids.MARKER_PREFIX) + r"(?:[0-9a-f]{16}|[0-9a-f]{64})\]")


def can_trust_compact_row(row: dict) -> bool:
    """Return False when a compact transcript row has truncated fields (A-M1)."""
    if not isinstance(row, dict):
        return False
    truncated = row.get("truncated_fields")
    return not truncated


def _extract_markers(content: object) -> list[str]:
    if not isinstance(content, str) or ids.MARKER_PREFIX not in content:
        return []
    return [match for match in _MARKER_RE.findall(content) if ids.is_marker(match)]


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
            "errors": [],
            "markers": [],
            "conversation_model": None,
            "conversation_pool": POOL_UNKNOWN,
        }
    user_inputs = []
    errors = []
    markers = []
    latest_model: str | None = None
    with path.open("r", encoding="utf-8") as handle:
        for line in handle:
            stripped = line.strip()
            if not stripped:
                continue
            row = json.loads(stripped)
            model = row.get("model")
            if isinstance(model, str) and model.strip():
                latest_model = model.strip()
            step_type = row.get("type")
            if step_type == "USER_INPUT":
                row_markers = _extract_markers(row.get("content"))
                markers.extend(row_markers)
                user_inputs.append({
                    "step_index": row.get("step_index"),
                    "created_at": row.get("created_at"),
                    "source": row.get("source"),
                    "status": row.get("status"),
                    "markers": row_markers,
                })
            elif step_type == "ERROR_MESSAGE":
                error_value = row.get("error")
                errors.append({
                    "step_index": row.get("step_index"),
                    "created_at": row.get("created_at"),
                    "error": error_value if isinstance(error_value, str) else str(error_value or ""),
                })
    return {
        "exists": True,
        "user_inputs": user_inputs,
        "errors": errors,
        "markers": list(dict.fromkeys(markers)),
        "conversation_model": latest_model,
        "conversation_pool": pool_for_model(latest_model),
    }
