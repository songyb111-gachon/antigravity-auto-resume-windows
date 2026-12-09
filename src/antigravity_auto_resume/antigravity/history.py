"""Read-only Antigravity desktop conversation summary reader (measured A-M1)."""
from __future__ import annotations

from pathlib import Path
import sqlite3

from ..domain import ids
from .paths import assert_safe_read_path, conversation_db, summaries_db

_OPTIONAL_SUMMARY_COLUMNS = (
    "title",
    "workspace_uris",
    "project_id",
    "last_modified_time",
    "last_user_input_time",
)


def _open_readonly(db_path: Path) -> sqlite3.Connection:
    uri = db_path.resolve().as_uri() + "?mode=ro"
    connection = sqlite3.connect(uri, uri=True)
    connection.row_factory = sqlite3.Row
    connection.execute("PRAGMA query_only = ON")
    connection.execute("PRAGMA trusted_schema = OFF")
    return connection


def list_conversations(home: Path, *, include_subagents: bool = False) -> list[dict]:
    """Read conversation_summaries read-only without creating WAL/SHM sidecar files.

    Enforces A15 standard-edition subagent exclusion when `include_subagents` is False:
    only top-level rows with empty `parent_conversation_id` and `nesting_depth == 0`
    and a canonical lowercase UUID identifier are returned.
    """
    db_path = assert_safe_read_path(summaries_db(home))
    if not db_path.is_file():
        return []
    connection = _open_readonly(db_path)
    try:
        cols = {row[1] for row in connection.execute("PRAGMA table_info(conversation_summaries)").fetchall()}
        present_optional = [col for col in _OPTIONAL_SUMMARY_COLUMNS if col in cols]
        selected = [
            "conversation_id",
            "parent_conversation_id",
            "nesting_depth",
            "status",
            "step_count",
            "last_user_input_step_index",
            "not_fully_idle",
            "killed",
            *present_optional,
        ]
        rows = connection.execute(
            f"SELECT {', '.join(selected)} FROM conversation_summaries"
        ).fetchall()
    finally:
        connection.close()
    items = []
    for row in rows:
        conversation_id = row["conversation_id"]
        if not ids.is_uuid(conversation_id):
            continue
        parent_id = row["parent_conversation_id"] or ""
        depth = int(row["nesting_depth"] or 0)
        if not include_subagents and (parent_id or depth != 0):
            continue
        entry = {
            "conversation_id": conversation_id,
            "parent_conversation_id": parent_id or None,
            "nesting_depth": depth,
            "status": row["status"],
            "step_count": row["step_count"],
            "last_user_input_step_index": row["last_user_input_step_index"],
            "not_fully_idle": bool(row["not_fully_idle"]),
            "killed": bool(row["killed"]),
        }
        for col in _OPTIONAL_SUMMARY_COLUMNS:
            entry[col] = row[col] if col in present_optional else None
        items.append(entry)
    return items


def read_conversation_steps(home: Path, conversation_id: str) -> list[dict]:
    """Read per-conversation `conversations/<uuid>.db` `steps` metadata read-only (measured A-M1)."""
    if not ids.is_uuid(conversation_id):
        raise ValueError("conversation_id must be a canonical lowercase UUID")
    db_path = assert_safe_read_path(conversation_db(home, conversation_id))
    if not db_path.is_file():
        return []
    connection = _open_readonly(db_path)
    try:
        exists = connection.execute(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='steps'"
        ).fetchone()
        if not exists:
            return []
        rows = connection.execute(
            "SELECT idx, step_type, status, has_subtrajectory, "
            "length(error_details) AS error_details_bytes "
            "FROM steps ORDER BY idx ASC"
        ).fetchall()
    finally:
        connection.close()
    return [
        {
            "idx": row["idx"],
            "step_type": row["step_type"],
            "status": row["status"],
            "has_subtrajectory": bool(row["has_subtrajectory"]),
            "error_details_bytes": int(row["error_details_bytes"] or 0),
        }
        for row in rows
    ]
