"""Read-only Antigravity desktop conversation history (A-M1, Check 4, Check 7 and Check 8)."""
from __future__ import annotations

from contextlib import closing
import hashlib
import os
from pathlib import Path
import sqlite3
import stat
from urllib.parse import quote

from ..domain import errors as domain_errors, ids, states
from ..domain.longpath import extended
from . import paths
from .paths import assert_safe_read_path, conversation_db, summaries_db
from .wire import MAX_BYTES, Message, decode

IDLE_STATUSES = ("IDLE", "CASCADE_RUN_STATUS_IDLE")
# CascadeRunStatus (Check 7): 1 IDLE, 2 RUNNING, 3 CANCELING, 4 BUSY.
RUN_STATUS_IDLE = 1
RUN_STATUS_RUNNING = 2
RUN_STATUS_CANCELING = 3
RUN_STATUS_BUSY = 4
# CascadeTrajectorySummary fields 3 `last_modified_time`, 5 `status`, 21 `not_fully_idle`,
# 23 `killed`, 25 `interrupted`, 28 `latest_executor_termination_reason`, 29 `background_task_count`,
# and 30 `has_running_subagents` (Check 7, Check 8).
_LAST_MODIFIED_TIME, _RUN_STATUS = 3, 5
# What the app's own list leaves out (Check 12): its annotations' `archived`, a conversation it made for itself by type (22 a
# side question, 23 a commit message), and one its source says to hide.
_ANNOTATIONS, _ARCHIVED, _TRAJECTORY_TYPE, _OWN_TYPES = 15, 4, 22, frozenset({22, 23})
_METADATA, _SOURCE_METADATA, _HIDDEN = 17, 12, 3
_CUT_OFF_FIELDS = (23, 25)
_NOT_FULLY_IDLE, _TERMINATION_REASON, _BACKGROUND_TASKS, _HAS_RUNNING_SUBAGENTS = 21, 28, 29, 30
# ExecutorTerminationReason (Check 7): 1 ERROR, 2 USER_CANCELED, 4 NO_TOOL_CALL (normal end).
TERMINATION_ERROR = 1
TERMINATION_USER_CANCELED = 2
TERMINATION_NO_TOOL_CALL = 4
# CortexStepStatus (Check 7): 2 RUNNING, 3 DONE, 6 CANCELED, 7 ERROR, 8 GENERATING, 9 WAITING, 11 QUEUED, 12 INTERRUPTED.
STEP_RUNNING = 2
STEP_DONE = 3
STEP_CANCELED = 6
STEP_ERROR = 7
STEP_GENERATING = 8
STEP_WAITING = 9
STEP_QUEUED = 11
STEP_INTERRUPTED = 12
STALLABLE_STEP_STATUSES = (STEP_RUNNING, STEP_GENERATING, STEP_WAITING)
# CortexStepMetadata timestamps (Check 8): 1 created_at, 8 completed_at, 32 started_at.
_META_CREATED_AT, _META_COMPLETED_AT, _META_STARTED_AT = 1, 8, 32
_STEP_METADATA_FIELD = 5
# Safe local-file-only `.git/HEAD` reader for the task-changed guard (same bounds as codex/workspace.py).
MAX_HEAD_BYTES = 4096
HEAD_NONE, HEAD_UNREADABLE = "none", "unreadable"

NOT_FULLY_IDLE, BACKGROUND_TASKS, TERMINATION_NOT_ERROR = "not_fully_idle", "background_tasks", "termination_not_error"
STOP_REFUSALS = (NOT_FULLY_IDLE, BACKGROUND_TASKS, TERMINATION_NOT_ERROR)
_NO_SUMMARY = {
    "cut_off": False,
    "summary_status": None,
    "summary_not_fully_idle": None,
    "termination_reason": None,
    "background_task_count": None,
    "has_running_subagents": None,
    "summary_last_modified_at": None,
    "summary_unreadable": False,
}
_UNREADABLE_SUMMARY = {**_NO_SUMMARY, "cut_off": True, "summary_unreadable": True}
_OPTIONAL_SUMMARY_COLUMNS = (
    "title",
    "workspace_uris",
    "project_id",
    "last_modified_time",
    "last_user_input_time",
)


def is_idle_status(status: object) -> bool:
    """Whether a `conversation_summaries.status` value represents IDLE (string or Check 7 enum 1)."""
    return status in IDLE_STATUSES or (type(status) is int and status == RUN_STATUS_IDLE)


def _timestamp_epoch(message: Message, field_number: int) -> float | None:
    """Decode a google.protobuf.Timestamp sub-message ({1: seconds, 2: nanos}) into a plausible epoch."""
    values = message.fields.get(field_number, ())
    if len(values) != 1 or not isinstance(values[0], bytes):
        return None
    ts = decode(values[0], depth=message.depth + 1)
    if ts is None:
        return None
    try:
        seconds = ts.one(1, int)
        nanos = ts.one(2, int) or 0
    except ValueError:
        return None
    if seconds is None or seconds >= (1 << 63) or not 0 <= nanos <= 999_999_999:
        return None
    value = seconds + nanos / 1e9
    return value if domain_errors.epoch(value) else None


def _is_file(path: Path) -> bool:
    return os.path.isfile(extended(path))


def _open_readonly(db_path: Path) -> sqlite3.Connection:
    resolved = assert_safe_read_path(Path(extended(db_path)).resolve(strict=True))
    text = extended(resolved)
    if text.startswith("\\\\?\\"):
        uri = "file:///" + quote(text, safe="") + "?mode=ro"
    else:
        uri = resolved.as_uri() + "?mode=ro"
    connection = sqlite3.connect(uri, uri=True)
    connection.row_factory = sqlite3.Row
    connection.execute("PRAGMA query_only = ON")
    connection.execute("PRAGMA trusted_schema = OFF")
    return connection


def _summary_facts(kind: object, blob: object) -> dict:
    """What `raw_summary` (CascadeTrajectorySummary, Check 7 & Check 8) says: cut off (23 `killed` or
    25 `interrupted`), and fields 3, 5, 21, 28, 29 and 30, each None where absent.

    No summary blob is no evidence either way. A blob that cannot be read counts as cut off: a cut-off turn is resumed
    by the desktop itself at its next start (Check 8) and never sent into, so doubt must not open a send.
    """
    if kind == "null":
        return dict(_NO_SUMMARY)
    summary = decode(blob) if kind == "blob" else None
    if summary is None:
        return dict(_UNREADABLE_SUMMARY)
    try:
        flags = [summary.one(number, int) for number in _CUT_OFF_FIELDS]
        facts = {
            "summary_status": summary.one(_RUN_STATUS, int),
            "summary_not_fully_idle": summary.one(_NOT_FULLY_IDLE, int),
            "termination_reason": summary.one(_TERMINATION_REASON, int),
            "background_task_count": summary.one(_BACKGROUND_TASKS, int),
            "has_running_subagents": summary.one(_HAS_RUNNING_SUBAGENTS, int),
            "summary_last_modified_at": _timestamp_epoch(summary, _LAST_MODIFIED_TIME),
            "summary_unreadable": False,
        }
    except ValueError:
        return dict(_UNREADABLE_SUMMARY)
    return {"cut_off": any(flags), **facts}


def kept_out_of_sight(home: Path) -> frozenset[str]:
    """The conversations Antigravity's own list does not offer as the person's: archived ones, a side question's, a commit
    message's and any it hides (CascadeTrajectorySummary fields 15.4, 22 and 17.12.3, Check 12). One whose summary cannot
    be read says nothing of it."""
    db_path = assert_safe_read_path(summaries_db(home))
    if not _is_file(db_path):
        return frozenset()
    connection = _open_readonly(db_path)
    try:
        if "raw_summary" not in {row[1] for row in connection.execute("PRAGMA table_info(conversation_summaries)")}:
            return frozenset()
        rows = connection.execute("SELECT conversation_id, raw_summary FROM conversation_summaries WHERE "
                                  "typeof(raw_summary) = 'blob' AND length(raw_summary) <= ?", (MAX_BYTES,)).fetchall()
    finally:
        connection.close()
    found = set()
    for conversation_id, blob in rows:
        summary = decode(blob)
        try:
            if summary is None:
                continue
            noted, about = summary.one(_ANNOTATIONS, bytes), summary.one(_METADATA, bytes)
            made_by = summary.child(about).one(_SOURCE_METADATA, bytes) if about is not None else None
            if (summary.one(_TRAJECTORY_TYPE, int) in _OWN_TYPES
                    or (noted is not None and summary.child(noted).one(_ARCHIVED, int))
                    or (made_by is not None and summary.child(made_by).one(_HIDDEN, int))):
                found.add(conversation_id)
        except ValueError:
            continue
    return frozenset(found)


def stop_refusal(summary: dict) -> str | None:
    """Why `summary` (a list_conversations row) does not show a fully idle conversation whose turn ended in an error,
    or None where it does (Check 7, Check 8).

    Its status IDLE is checked by the caller. Fully idle also needs `not_fully_idle` (the column and field 21) unset
    or 0 and `background_task_count` (29) unset or 0: a background task kept a conversation busy after an IDLE row.
    And the turn must have ended in ERROR (28 = 1), as the app's own stop banner requires: right after the language
    server starts, the app writes an IDLE row without field 28 for a few seconds before it resumes a cut turn itself.
    """
    if summary.get("not_fully_idle") or summary.get("summary_not_fully_idle"):
        return NOT_FULLY_IDLE
    if summary.get("background_task_count"):
        return BACKGROUND_TASKS
    if summary.get("termination_reason") != TERMINATION_ERROR:
        return TERMINATION_NOT_ERROR
    return None


def names_user_step(last_user_input: object, user_index: object) -> bool:
    """Whether a row's `last_user_input_step_index` names `user_index`, the newest user step of the transcript.

    Antigravity writes -1 while that step is step 0: a conversation with one message in it (measured 2026-12-19 on the
    desktop 2.38.0 and `agy` 1.6.1, where the row of a stop on the first message says -1). On any later step -1 is a
    row that is behind, as any other number that differs.
    """
    if type(last_user_input) is not int or type(user_index) is not int:
        return False
    return last_user_input == user_index or (last_user_input == -1 and user_index == 0)


def list_conversations(home: Path, *, include_subagents: bool = False, ownership: bool = False) -> list[dict]:
    """Read conversation_summaries read-only without creating WAL/SHM sidecar files.

    Enforces A15 standard-edition subagent exclusion when `include_subagents` is False:
    only top-level rows with empty `parent_conversation_id` and `nesting_depth == 0`
    and a canonical lowercase UUID identifier are returned.
    """
    db_path = assert_safe_read_path(summaries_db(home))
    if not _is_file(db_path):
        return []
    connection = _open_readonly(db_path)
    try:
        cols = {row[1] for row in connection.execute("PRAGMA table_info(conversation_summaries)").fetchall()}
        optional = _OPTIONAL_SUMMARY_COLUMNS + (("app_data_dir", "source") if ownership else ())
        present_optional = [col for col in optional if col in cols]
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
            **(_summary_facts(row["raw_summary_type"], row["raw_summary"]) if "raw_summary" in cols
               else _NO_SUMMARY),
        }
        for col in optional:
            entry[col] = row[col] if col in present_optional else None
        items.append(entry)
    return items


def read_conversation_steps(home: Path, conversation_id: str) -> list[dict]:
    """Read per-conversation `conversations/<uuid>.db` `steps` metadata read-only (measured A-M1)."""
    if not ids.is_uuid(conversation_id):
        raise ValueError("conversation_id must be a canonical lowercase UUID")
    db_path = assert_safe_read_path(conversation_db(home, conversation_id))
    if not _is_file(db_path):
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


def _metadata_column(db: sqlite3.Connection) -> str:
    """The `metadata` expression of a steps read (?1 is MAX_BYTES), or NULL where the table has no such column."""
    cols = {row[1] for row in db.execute("PRAGMA table_info(steps)").fetchall()}
    return ("CASE WHEN typeof(metadata) = 'blob' AND length(metadata) <= ?1 THEN metadata END" if "metadata" in cols
            else "NULL")


def _error_step(row: sqlite3.Row) -> dict:
    """One type-17 row. `stop_epoch`, when it ended its turn, is its completed_at, else its created_at: the quota
    stops of Check 4 carried created_at alone, and such a step is written at once (Check 7)."""
    times = _step_times(row["metadata"], row["step_payload"])
    return {"step_index": row["idx"], "step_status": row["status"], "step_payload": row["step_payload"],
            "user_step_index": row["user_step_index"],
            "stop_epoch": times["created_at"] if times["completed_at"] is None else times["completed_at"]}


def read_error_steps(home: Path, conversation_id: str, *, latest_only: bool = False) -> list[dict]:
    """Read type-17 payloads newest first, optionally requiring the latest turn step."""
    if not ids.is_uuid(conversation_id):
        raise ValueError("conversation_id must be a canonical lowercase UUID")
    path = assert_safe_read_path(conversation_db(home, conversation_id))
    if not _is_file(path):
        return []
    path = assert_safe_read_path(Path(extended(path)).resolve(strict=True))
    query = (
        "SELECT idx, status, CASE WHEN typeof(step_payload) = 'blob' AND length(step_payload) <= ?1 "
        "THEN step_payload END AS step_payload, %s AS metadata, "
        "(SELECT MAX(idx) FROM steps WHERE step_type = 14 AND idx < err.idx) AS user_step_index "
        "FROM steps AS err WHERE step_type = 17"
    )
    if latest_only:
        # The error and the absence of a later user turn must be read from the same snapshot.
        query += " AND idx = (SELECT MAX(idx) FROM steps WHERE step_type IN (14, 15, 17))"
    with closing(_open_readonly(path)) as db:
        rows = db.execute((query + " ORDER BY idx DESC") % _metadata_column(db), (MAX_BYTES,)).fetchall()
    return [_error_step(row) for row in rows]


def read_error_steps_with_latest(home: Path, conversation_id: str, *,
                                 newest_only: bool = False) -> tuple[list[dict], int | None]:
    """Read type-17 error steps newest first, or the newest alone, with the latest turn step index in one snapshot."""
    if not ids.is_uuid(conversation_id):
        raise ValueError("conversation_id must be a canonical lowercase UUID")
    path = assert_safe_read_path(conversation_db(home, conversation_id))
    if not _is_file(path):
        return [], None
    path = assert_safe_read_path(Path(extended(path)).resolve(strict=True))
    query = (
        "SELECT idx, status, CASE WHEN typeof(step_payload) = 'blob' AND length(step_payload) <= ?1 "
        "THEN step_payload END AS step_payload, %s AS metadata, "
        "(SELECT MAX(idx) FROM steps WHERE step_type = 14 AND idx < err.idx) AS user_step_index, "
        "(SELECT MAX(idx) FROM steps WHERE step_type IN (14, 15, 17)) AS latest_turn_step_index "
        "FROM steps AS err WHERE step_type = 17 ORDER BY idx DESC"
    )
    if newest_only:
        query += " LIMIT 1"
    with closing(_open_readonly(path)) as db:
        rows = db.execute(query % _metadata_column(db), (MAX_BYTES,)).fetchall()
    if not rows:
        return [], None
    return [_error_step(row) for row in rows], rows[0]["latest_turn_step_index"]


def conversation_is_idle(home: Path, conversation_id: str) -> bool:
    """Check the exact conversation's measured Check 5 status, as Antigravity last committed it.

    An ordinary read-only connection, as every other read here: it sees what is still in the write-ahead log and holds
    no writer up. Antigravity keeps data in that log from the start of any turn until about 30 s after the last one
    (Check 4 sitting; live check of 0.1.0), so a reader that asked for an empty log would hold a recovery back for as
    long as any other conversation works.
    """
    if not ids.is_uuid(conversation_id):
        return False
    try:
        path = paths.assert_safe_read_path(paths.summaries_db(home))
        with closing(_open_readonly(path)) as db:
            cols = {row[1] for row in db.execute("PRAGMA table_info(conversation_summaries)").fetchall()}
            summary = ("CASE WHEN typeof(raw_summary) = 'blob' AND length(raw_summary) <= ? THEN raw_summary END, "
                       "typeof(raw_summary)" if "raw_summary" in cols else "NULL, 'null'")
            rows = db.execute(
                f"SELECT status, not_fully_idle, {summary}, killed, parent_conversation_id, nesting_depth "
                "FROM conversation_summaries "
                "WHERE conversation_id = ? COLLATE BINARY LIMIT 2",
                ((MAX_BYTES,) if "raw_summary" in cols else ()) + (conversation_id,),
            ).fetchall()
        if len(rows) != 1:
            return False
        status, not_idle, blob, kind, killed, parent, depth = rows[0]
        if status not in IDLE_STATUSES or not_idle != 0 or killed != 0 or parent not in (None, "") or depth != 0:
            return False
        # Fully idle (Check 8): no background task (29) and field 21 clear, and a summary that can be read.
        facts = _summary_facts(kind, blob)
        return not facts["cut_off"] and not facts["summary_not_fully_idle"] and not facts["background_task_count"]
    except (OSError, sqlite3.Error, ValueError, RuntimeError):
        return False


def _step_times(metadata_blob: object, payload_blob: object) -> dict[str, float | None]:
    """Decode CortexStepMetadata timestamps (Check 8): 1 created_at, 32 started_at, 8 completed_at."""
    meta = decode(metadata_blob) if isinstance(metadata_blob, bytes) else None
    if meta is None and isinstance(payload_blob, bytes):
        step = decode(payload_blob)
        if step is not None:
            raw_meta = step.fields.get(_STEP_METADATA_FIELD, ())
            if len(raw_meta) == 1 and isinstance(raw_meta[0], bytes):
                meta = decode(raw_meta[0], depth=step.depth + 1)
    if meta is None:
        return {"created_at": None, "started_at": None, "completed_at": None}
    return {
        "created_at": _timestamp_epoch(meta, _META_CREATED_AT),
        "started_at": _timestamp_epoch(meta, _META_STARTED_AT),
        "completed_at": _timestamp_epoch(meta, _META_COMPLETED_AT),
    }


def read_latest_step(home: Path, conversation_id: str) -> dict | None:
    """Read the newest step and its CortexStepMetadata timestamps from `conversations/<uuid>.db`."""
    if not ids.is_uuid(conversation_id):
        raise ValueError("conversation_id must be a canonical lowercase UUID")
    db_path = assert_safe_read_path(conversation_db(home, conversation_id))
    if not _is_file(db_path):
        return None
    with closing(_open_readonly(db_path)) as db:
        if not db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='steps'").fetchone():
            return None
        cols = {row[1] for row in db.execute("PRAGMA table_info(steps)").fetchall()}
        meta_expr = (
            "CASE WHEN typeof(metadata) = 'blob' AND length(metadata) <= ? THEN metadata END AS metadata"
            if "metadata" in cols
            else "NULL AS metadata"
        )
        payload_expr = (
            "CASE WHEN typeof(step_payload) = 'blob' AND length(step_payload) <= ? THEN step_payload END AS step_payload"
            if "step_payload" in cols
            else "NULL AS step_payload"
        )
        params = tuple(MAX_BYTES for col in ("metadata", "step_payload") if col in cols)
        row = db.execute(
            f"SELECT idx, step_type, status, {meta_expr}, {payload_expr}, "
            "(SELECT MAX(idx) FROM steps WHERE step_type = 14 AND idx <= s.idx) AS user_step_index "
            "FROM steps AS s ORDER BY idx DESC LIMIT 1",
            params,
        ).fetchone()
    if row is None:
        return None
    times = _step_times(row["metadata"], row["step_payload"])
    return {
        "idx": row["idx"],
        "step_type": row["step_type"],
        "status": row["status"],
        "user_step_index": row["user_step_index"],
        **times,
    }


def count_queued_steps(
    home: Path,
    conversation_id: str,
    *,
    booted: float | None = None,
    summary_modified: float | None = None,
) -> int:
    """Count steps in `conversations/<uuid>.db` with status 11 (QUEUED) not ended by `booted`."""
    if not ids.is_uuid(conversation_id):
        raise ValueError("conversation_id must be a canonical lowercase UUID")
    db_path = assert_safe_read_path(conversation_db(home, conversation_id))
    if not _is_file(db_path):
        return 0
    with closing(_open_readonly(db_path)) as db:
        if not db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='steps'").fetchone():
            return 0
        cols = {row[1] for row in db.execute("PRAGMA table_info(steps)").fetchall()}
        meta_expr = (
            "CASE WHEN typeof(metadata) = 'blob' AND length(metadata) <= ? THEN metadata END AS metadata"
            if "metadata" in cols
            else "NULL AS metadata"
        )
        payload_expr = (
            "CASE WHEN typeof(step_payload) = 'blob' AND length(step_payload) <= ? THEN step_payload END AS step_payload"
            if "step_payload" in cols
            else "NULL AS step_payload"
        )
        params = tuple(MAX_BYTES for col in ("metadata", "step_payload") if col in cols) + (STEP_QUEUED,)
        rows = db.execute(
            f"SELECT idx, {meta_expr}, {payload_expr} FROM steps WHERE status = ?",
            params,
        ).fetchall()
    total = 0
    for row in rows:
        times = _step_times(row["metadata"], row["step_payload"])
        when = times["started_at"] or times["created_at"] or summary_modified
        if when is not None and states.ended_by_boot(when, booted):
            continue
        total += 1
    return total


def _local_workspace_folder(text: object) -> Path | None:
    """A local, absolute folder, or None: no extended-path prefix, no share, nothing that is not a path."""
    if not isinstance(text, str) or not text.strip() or any(ch in text for ch in "\r\n\x00"):
        return None
    plain = text.strip()
    if plain.startswith("\\\\?\\"):
        plain = plain[4:]
        if plain.upper().startswith("UNC\\"):
            return None
    plain = plain.replace("/", "\\")
    if plain.startswith("\\\\") or not os.path.isabs(plain):
        return None
    return Path(plain)


def _small_regular_file(path: Path) -> bytes | None:
    """Bytes of a regular file of at most MAX_HEAD_BYTES that is not a link, or None."""
    try:
        found = os.lstat(path)
        if not stat.S_ISREG(found.st_mode) or found.st_size > MAX_HEAD_BYTES:
            return None
        with open(path, "rb") as stream:
            data = stream.read(MAX_HEAD_BYTES + 1)
    except (OSError, ValueError):
        return None
    return data if len(data) <= MAX_HEAD_BYTES else None


def _git_folder(folder: Path) -> Path | str | None:
    """The folder holding this checkout's HEAD: `.git` itself, or the one a worktree's `.git` file names."""
    try:
        root_stat = os.lstat(folder)
        if not stat.S_ISDIR(root_stat.st_mode):
            return None
    except (OSError, ValueError):
        return None
    marker = folder / ".git"
    try:
        found = os.lstat(marker)
    except FileNotFoundError:
        return HEAD_NONE
    except (OSError, ValueError):
        return None
    if stat.S_ISDIR(found.st_mode):
        return marker
    if not stat.S_ISREG(found.st_mode):
        return None
    data = _small_regular_file(marker)
    if data is None:
        return None
    try:
        line = data.decode("utf-8").splitlines()[0].strip() if data.strip() else ""
    except UnicodeError:
        return None
    if not line.startswith("gitdir:"):
        return None
    target = line[len("gitdir:"):].strip()
    if not target or target.replace("/", "\\").startswith("\\\\"):
        return None
    return _local_workspace_folder(target) if os.path.isabs(target) else _local_workspace_folder(str(folder / target))


def workspace_head_digest(cwd: object) -> str:
    """HEAD_NONE, HEAD_UNREADABLE, or the SHA-256 of the `.git/HEAD` bytes of `cwd` (never starts git)."""
    folder = _local_workspace_folder(cwd)
    if folder is None:
        return HEAD_UNREADABLE
    holder = _git_folder(folder)
    if holder == HEAD_NONE:
        return HEAD_NONE
    if holder is None:
        return HEAD_UNREADABLE
    data = _small_regular_file(Path(holder) / "HEAD")
    return HEAD_UNREADABLE if data is None else hashlib.sha256(data).hexdigest()
