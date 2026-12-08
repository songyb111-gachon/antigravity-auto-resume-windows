"""Read-only Antigravity desktop conversation summary reader (measured A-M1)."""
from __future__ import annotations

from pathlib import Path
import sqlite3

from ..domain import ids
from .paths import assert_safe_read_path, summaries_db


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
        rows = connection.execute(
            "SELECT conversation_id, parent_conversation_id, nesting_depth, status, "
            "step_count, last_user_input_step_index, not_fully_idle, killed "
            "FROM conversation_summaries"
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
        items.append({
            "conversation_id": conversation_id,
            "parent_conversation_id": parent_id or None,
            "nesting_depth": depth,
            "status": row["status"],
            "step_count": row["step_count"],
            "last_user_input_step_index": row["last_user_input_step_index"],
            "not_fully_idle": bool(row["not_fully_idle"]),
            "killed": bool(row["killed"]),
        })
    return items
