"""Read-only Antigravity desktop conversation history (A-M1 and Check 4)."""
from __future__ import annotations

from contextlib import closing
from pathlib import Path
import sqlite3

from ..domain import ids
from . import paths
from .paths import assert_safe_read_path, conversation_db, summaries_db
from .wire import MAX_BYTES, decode

IDLE_STATUSES = ("IDLE", "CASCADE_RUN_STATUS_IDLE")
# CascadeTrajectorySummary fields 23 `killed` and 25 `interrupted` (Check 7).
_CUT_OFF_FIELDS = (23, 25)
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


def _cut_off(row: sqlite3.Row) -> bool:
    """Whether `raw_summary` (CascadeTrajectorySummary, Check 7) says the turn was killed (23) or interrupted (25).

    No summary blob is no evidence either way. A blob that cannot be read counts as cut off: such a turn is never
    recovered until the desktop's own resume after a restart is measured, so doubt must not open a send.
    """
    kind = row["raw_summary_type"]
    if kind == "null":
        return False
    summary = decode(row["raw_summary"]) if kind == "blob" else None
    if summary is None:
        return True
    try:
        flags = [summary.one(number, int) for number in _CUT_OFF_FIELDS]
    except ValueError:
        return True
    return any(flags)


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
        if "raw_summary" in cols:
            selected += [
                "CASE WHEN typeof(raw_summary) = 'blob' AND length(raw_summary) <= ? "
                "THEN raw_summary END AS raw_summary",
                "typeof(raw_summary) AS raw_summary_type",
            ]
        rows = connection.execute(
            f"SELECT {', '.join(selected)} FROM conversation_summaries",
            (MAX_BYTES,) if "raw_summary" in cols else (),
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
            "cut_off": _cut_off(row) if "raw_summary" in cols else False,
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


def read_error_steps(home: Path, conversation_id: str, *, latest_only: bool = False) -> list[dict]:
    """Read type-17 payloads newest first, optionally requiring the latest turn step."""
    if not ids.is_uuid(conversation_id):
        raise ValueError("conversation_id must be a canonical lowercase UUID")
    path = assert_safe_read_path(conversation_db(home, conversation_id))
    if not path.is_file():
        return []
    path = assert_safe_read_path(path.resolve(strict=True))
    query = (
        "SELECT idx, status, CASE WHEN typeof(step_payload) = 'blob' AND length(step_payload) <= ? "
        "THEN step_payload END AS step_payload, "
        "(SELECT MAX(idx) FROM steps WHERE step_type = 14 AND idx < err.idx) AS user_step_index "
        "FROM steps AS err WHERE step_type = 17"
    )
    if latest_only:
        # The error and the absence of a later user turn must be read from the same snapshot.
        query += " AND idx = (SELECT MAX(idx) FROM steps WHERE step_type IN (14, 15, 17))"
    with closing(_open_readonly(path)) as db:
        rows = db.execute(query + " ORDER BY idx DESC", (MAX_BYTES,)).fetchall()
    return [{"step_index": row["idx"], "step_status": row["status"], "step_payload": row["step_payload"],
             "user_step_index": row["user_step_index"]} for row in rows]


def _summary_stamp(path: Path) -> tuple:
    for suffix in ("-wal", "-journal"):
        try:
            side_file = path.with_name(path.name + suffix).lstat()
        except FileNotFoundError:
            continue
        if side_file.st_size:
            raise OSError("Conversation status may be in a journal")
    stat = path.stat()
    return stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns


def conversation_is_idle(home: Path, conversation_id: str) -> bool:
    """Check the exact conversation's measured Check 5 status without taking SQLite locks."""
    if not ids.is_uuid(conversation_id):
        return False
    try:
        path = paths.assert_safe_read_path(paths.summaries_db(home))
        path = paths.assert_safe_read_path(path.resolve(strict=True))
        before = _summary_stamp(path)
        # A normal read-only connection can still lock or create a shared-memory file.
        # An immutable read skips the journal, so accept it only on a stable main file with no journal data.
        with closing(sqlite3.connect(path.as_uri() + "?mode=ro&immutable=1", uri=True)) as db:
            db.execute("PRAGMA trusted_schema = OFF")
            rows = db.execute(
                "SELECT status, not_fully_idle FROM conversation_summaries "
                "WHERE conversation_id = ? COLLATE BINARY LIMIT 2", (conversation_id,),
            ).fetchall()
        return (len(rows) == 1 and rows[0][0] in IDLE_STATUSES and rows[0][1] == 0
                and before == _summary_stamp(path))
    except (OSError, sqlite3.Error, ValueError, RuntimeError):
        return False
