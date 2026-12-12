"""Read-only Antigravity 2.0 conversation source adapter over measured A-M1 storage."""
from __future__ import annotations

from contextlib import closing
import json
from pathlib import Path
import sqlite3
from typing import Callable
from urllib.parse import unquote, urlparse
import uuid

from .. import projects
from ..domain import ids
from . import delivery, errors, history, paths, transcript
from .pools import POOL_UNKNOWN

_STEP_TURN_NS = uuid.uuid5(uuid.NAMESPACE_URL, "urn:antigravity-auto-resume:step-turn-id")


def step_turn_id(conversation_id: str, step_index: int) -> str:
    """Derive a deterministic canonical UUID for one Antigravity step index."""
    return str(uuid.uuid5(_STEP_TURN_NS, f"{conversation_id}:{step_index}"))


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
        return rows == [("IDLE", 0)] and before == _summary_stamp(path)
    except (OSError, sqlite3.Error, ValueError, RuntimeError):
        return False


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _clamp_label(value: object, limit: int = 80) -> str | None:
    if not isinstance(value, str):
        return None
    cleaned = "".join(ch for ch in value if ch >= " " or ch == " ").split()
    if not cleaned:
        return None
    text = " ".join(cleaned)
    return text if len(text) <= limit else text[: limit - 1] + "..."


def _first_workspace_path(workspace_uris: object) -> str | None:
    raw_items: list[str] = []
    if isinstance(workspace_uris, list):
        raw_items = [str(item) for item in workspace_uris if isinstance(item, str)]
    elif isinstance(workspace_uris, str) and workspace_uris.strip():
        stripped = workspace_uris.strip()
        if stripped.startswith("["):
            try:
                loaded = json.loads(stripped)
            except ValueError:
                loaded = None
            if isinstance(loaded, list):
                raw_items = [str(item) for item in loaded if isinstance(item, str)]
        if not raw_items:
            raw_items = [part.strip() for part in stripped.replace(",", "\n").splitlines() if part.strip()]
    for item in raw_items:
        if item.lower().startswith("file://"):
            parsed = urlparse(item)
            path_part = unquote(parsed.path or "")
            if len(path_part) >= 3 and path_part[0] == "/" and path_part[2] == ":":
                path_part = path_part[1:]
            if path_part:
                return str(Path(path_part))
        else:
            return item
    return None


def _map_turn_status(raw_status: object) -> str:
    if raw_status == "DONE":
        return "completed"
    if raw_status == "ERROR":
        return "failed"
    if raw_status == "RUNNING":
        return "inProgress"
    return "inProgress"


def _step_slice(parsed: dict, user_step_index: int) -> tuple[list[dict], list[dict], bool]:
    """Return (turns_in_slice, errors_in_slice, later_started) for a USER_INPUT step."""
    next_user_idx: int | None = None
    for turn in parsed["turns"]:
        idx = turn.get("step_index")
        if turn.get("type") == "USER_INPUT" and _is_int(idx) and idx > user_step_index:
            if next_user_idx is None or idx < next_user_idx:
                next_user_idx = idx
    slice_turns = [
        turn
        for turn in parsed["turns"]
        if _is_int(turn.get("step_index"))
        and turn["step_index"] >= user_step_index
        and (next_user_idx is None or turn["step_index"] < next_user_idx)
    ]
    slice_errors = [
        err
        for err in parsed["errors"]
        if _is_int(err.get("step_index"))
        and err["step_index"] >= user_step_index
        and (next_user_idx is None or err["step_index"] < next_user_idx)
    ]
    return slice_turns, slice_errors, next_user_idx is not None


def _slice_status(slice_turns: list[dict], slice_errors: list[dict]) -> str:
    planner_steps = [turn for turn in slice_turns if turn.get("type") == "PLANNER_RESPONSE"]
    max_planner = max(
        (turn["step_index"] for turn in planner_steps if _is_int(turn.get("step_index"))),
        default=-1,
    )
    max_error = max(
        (err["step_index"] for err in slice_errors if _is_int(err.get("step_index"))),
        default=-1,
    )
    if max_error >= 0 and max_error >= max_planner:
        return "failed"
    if planner_steps:
        if any(turn.get("status") == "RUNNING" for turn in planner_steps):
            return "inProgress"
        return "completed"
    return "inProgress"


class AntigravitySource:
    """Read-only adapter exposing Antigravity desktop conversations and Engine source hooks.

    All file reads pass through `paths.assert_safe_read_path` (B11 secret guard), and
    failure classification remains fail-closed via `errors.classify_error` until A-M2 settles.
    """

    widened = frozenset()
    session_kinds = frozenset()

    def __init__(
        self,
        home: Path | str | None = None,
        *,
        classifier: Callable[..., dict] | None = None,
    ):
        self.home = Path(home) if home is not None else paths.default_home()
        self._classifier = classifier

    def conversations(self, *, include_subagents: bool = False) -> list[dict]:
        """List desktop conversations, excluding subagents by default (A15)."""
        return history.list_conversations(self.home, include_subagents=include_subagents)

    def _conversation_row(self, conversation_id: str, *, include_subagents: bool = False) -> dict | None:
        if not ids.is_uuid(conversation_id):
            return None
        for row in self.conversations(include_subagents=include_subagents):
            if row["conversation_id"] == conversation_id:
                return row
        return None

    def conversation_steps(self, conversation_id: str) -> list[dict]:
        """Read per-conversation SQLite steps metadata read-only (measured A-M1)."""
        return history.read_conversation_steps(self.home, conversation_id)

    def read_conversation(self, conversation_id: str) -> dict:
        """Read one conversation's untruncated `transcript_full.jsonl` metadata and turns."""
        return transcript.read_transcript_full(self.home, conversation_id)

    def conversation_pool(self, conversation_id: str) -> tuple[str | None, str]:
        """Return `(conversation_model, conversation_pool)` for `conversation_id`."""
        parsed = self.read_conversation(conversation_id)
        return (parsed["conversation_model"], parsed["conversation_pool"])

    def has_marker(self, conversation_id: str, marker: str) -> bool:
        """Return True iff `marker` appears on a trusted USER_INPUT step in `transcript_full.jsonl`."""
        return delivery.check_marker_in_transcript(self.home, conversation_id, marker)

    def presence_locked(self, conversation_id: str) -> bool:
        """Read-only check whether `presence/<uuid>.lock` currently exists."""
        if not ids.is_uuid(conversation_id):
            return False
        lock_path = paths.assert_safe_read_path(paths.presence_lock(self.home, conversation_id))
        return lock_path.is_file()

    def taken(self, thread_id: str, kinds=frozenset(), widened=None) -> bool:
        """Whether `thread_id` is an eligible desktop conversation under A15."""
        _ = (kinds, widened)
        row = self._conversation_row(thread_id, include_subagents=False)
        return row is not None and not row.get("killed", False)

    def newer_than_engine(self, thread_id: str, kinds, engine_version) -> bool:
        """Antigravity standard edition never watches separate IDE/CLI kinds here."""
        _ = (thread_id, kinds, engine_version)
        return False

    def _effective_classifier(self, classifier: Callable[..., dict] | None) -> Callable[..., dict]:
        if classifier is not None:
            return classifier
        if self._classifier is not None:
            return self._classifier
        return errors.classify_error

    def _failure_record_for(
        self,
        conversation_id: str,
        parsed: dict,
        classify: Callable[..., dict],
    ) -> dict | None:
        if not parsed["exists"] or not parsed["errors"]:
            return None
        latest_err = max(
            parsed["errors"],
            key=lambda item: item["step_index"] if _is_int(item.get("step_index")) else -1,
        )
        err_step = latest_err.get("step_index")
        if _is_int(err_step):
            superseded = any(
                _is_int(turn.get("step_index")) and turn["step_index"] > err_step
                for turn in parsed["turns"]
            )
            if superseded:
                return None
        conv_model = latest_err.get("model") or parsed["conversation_model"]
        classified = classify(latest_err, conversation_model=conv_model)
        if not isinstance(classified, dict) or not classified.get("recoverable"):
            return None
        completed_at = latest_err.get("created_at_epoch")
        started_at = completed_at
        if _is_int(err_step):
            prior_users = [
                turn
                for turn in parsed["turns"]
                if turn.get("type") == "USER_INPUT"
                and _is_int(turn.get("step_index"))
                and turn["step_index"] <= err_step
                and turn.get("created_at_epoch") is not None
            ]
            if prior_users:
                started_at = max(prior_users, key=lambda turn: turn["step_index"])["created_at_epoch"]
        turn_uuid = step_turn_id(conversation_id, err_step) if _is_int(err_step) and err_step >= 0 else None
        category = classified.get("category")
        return {
            "thread_id": conversation_id,
            "turn_id": turn_uuid,
            "ordinal": err_step,
            "status": "failed",
            "started_at": started_at,
            "completed_at": completed_at,
            "conversation_model": classified.get("conversation_model", conv_model),
            "conversation_pool": classified.get("conversation_pool", parsed["conversation_pool"]),
            "blocked_pool": classified.get("blocked_pool", POOL_UNKNOWN),
            "step_index": err_step,
            "category": category,
            "limit_type": classified.get("limit_type") or category or "unknown",
            "reset_at": classified.get("reset_at"),
            "uncertain": bool(classified.get("uncertain", False)),
        }

    def latest(self, thread_id: str) -> dict | None:
        """Return latest turn or failure record for `thread_id`, matching Engine.valid_interruption."""
        if not self.taken(thread_id):
            return None
        parsed = self.read_conversation(thread_id)
        if not parsed["exists"]:
            return None
        classify = self._effective_classifier(None)
        failure = self._failure_record_for(thread_id, parsed, classify)
        if failure is not None:
            return failure
        turns = [turn for turn in parsed["turns"] if _is_int(turn.get("step_index")) and turn["step_index"] >= 0]
        if not turns:
            return None
        last_turn = max(turns, key=lambda turn: turn["step_index"])
        idx = last_turn["step_index"]
        epoch = last_turn.get("created_at_epoch")
        return {
            "thread_id": thread_id,
            "turn_id": step_turn_id(thread_id, idx),
            "ordinal": idx,
            "status": _map_turn_status(last_turn.get("status")),
            "started_at": epoch,
            "completed_at": epoch,
            "category": None,
        }

    def latest_failures(
        self,
        since: float | None = None,
        *,
        include_subagents: bool = False,
        classifier: Callable[..., dict] | None = None,
        needs_you=frozenset(),
        admissible: bool = False,
        shapes: bool = False,
    ) -> list[dict]:
        """Return recoverable non-superseded failures; fails closed with default `errors.classify_error`."""
        _ = (needs_you, admissible, shapes)
        classify = self._effective_classifier(classifier)
        found = []
        for conv in self.conversations(include_subagents=include_subagents):
            if conv.get("killed"):
                continue
            conversation_id = conv["conversation_id"]
            parsed = self.read_conversation(conversation_id)
            record = self._failure_record_for(conversation_id, parsed, classify)
            if record is None:
                continue
            if since is not None:
                completed_at = record.get("completed_at")
                if completed_at is None or completed_at < since:
                    continue
            found.append(record)
        return found

    def reset_hint(self, thread_id: str, turn_id: str) -> dict:
        """Return reset timestamp and blocking pool limit type for a classified interruption."""
        fallback = {"reset_at": None, "limit_type": "unknown", "uncertain": True}
        if not ids.is_uuid(thread_id) or not ids.is_uuid(turn_id):
            return fallback
        parsed = self.read_conversation(thread_id)
        classify = self._effective_classifier(None)
        record = self._failure_record_for(thread_id, parsed, classify)
        if record is None or record.get("turn_id") != turn_id:
            return fallback
        return {
            "reset_at": record.get("reset_at"),
            "limit_type": record.get("limit_type") or "unknown",
            "uncertain": bool(record.get("uncertain", False)),
        }

    def passed_over(
        self,
        since: float,
        before: float,
        *,
        every_status: bool = False,
        known=frozenset(),
        newest=None,
        **_kwargs,
    ) -> dict:
        """Report failed turns outside the active collection window (none built yet)."""
        _ = (since, before, every_status, known, newest)
        return {"passed": [], "seen": 0}

    def stalled_turns(self, since: float, quiet_seconds: float, now: float) -> list[dict]:
        """Stall detection waits for live Antigravity runtime measurements."""
        _ = (since, quiet_seconds, now)
        return []

    def identity(self, thread_id: str) -> dict:
        """Return display labels (`name`, `project`) from `conversation_summaries.db`."""
        row = self._conversation_row(thread_id, include_subagents=False)
        if row is None:
            return {"name": None, "project": None}
        ws_path = _first_workspace_path(row.get("workspace_uris"))
        project_name = Path(ws_path).name if ws_path else None
        return {
            "name": _clamp_label(row.get("title")),
            "project": _clamp_label(project_name),
        }

    def project_key(self, thread_id: str) -> str | None:
        """Return SHA-256 project key (never raw workspace paths) for policy filtering."""
        row = self._conversation_row(thread_id, include_subagents=False)
        if row is None:
            return None
        ws_path = _first_workspace_path(row.get("workspace_uris"))
        return projects.key_for(project_id=row.get("project_id"), cwd=ws_path)

    def task_facts(self, thread_id: str, *, fingerprint: bool = False, tokens: bool = False) -> dict:
        """Return guarded task fingerprint (`None`) and cumulative token count from `transcript_full.jsonl`."""
        _ = fingerprint
        if not ids.is_uuid(thread_id) or not tokens:
            return {"print": None, "tokens": None}
        parsed = self.read_conversation(thread_id)
        return {
            "print": None,
            "tokens": parsed.get("token_total") if parsed.get("exists") else None,
        }

    def progress(self, thread_id: str, after_ordinal: int) -> dict:
        """Check whether USER_INPUT or PLANNER_RESPONSE steps exist after `after_ordinal`."""
        parsed = self.read_conversation(thread_id)
        later_turns = [
            turn
            for turn in parsed["turns"]
            if _is_int(turn.get("step_index")) and turn["step_index"] > after_ordinal
        ]
        later_turn = bool(later_turns)
        assistant_reply = any(turn.get("type") == "PLANNER_RESPONSE" for turn in later_turns)
        later_completed = any(turn.get("status") == "DONE" for turn in later_turns)
        return {
            "later_turn": later_turn,
            "last_step_index": parsed["last_step_index"],
            "markers": tuple(parsed["markers"]),
            "assistant_reply": assistant_reply,
            "later_completed": later_completed,
        }

    def later_turns(self, thread_id: str, after_ordinal: int, marker: str) -> list[dict]:
        """Classify USER_INPUT turns after `after_ordinal` as ours (marker match) or foreign."""
        parsed = self.read_conversation(thread_id)
        found = []
        for turn in parsed["turns"]:
            idx = turn.get("step_index")
            if turn.get("type") != "USER_INPUT" or not _is_int(idx) or idx <= after_ordinal or idx < 0:
                continue
            is_ours = marker in turn.get("markers", ())
            found.append({
                "turn_id": step_turn_id(thread_id, idx),
                "ordinal": idx,
                "status": _map_turn_status(turn.get("status")),
                "kind": "ours" if is_ours else "foreign",
                "reason": None if is_ours else "later_turn_exists",
            })
        return found

    def marker_rows(self, thread_id: str, marker: str) -> list[dict]:
        """Return USER_INPUT turns carrying `marker` in `transcript_full.jsonl`."""
        if not ids.is_uuid(thread_id) or not ids.is_delivery_proof(marker):
            return []
        parsed = self.read_conversation(thread_id)
        found = []
        for turn in parsed["turns"]:
            idx = turn.get("step_index")
            if turn.get("type") != "USER_INPUT" or not _is_int(idx) or idx < 0:
                continue
            if marker not in turn.get("markers", ()):
                continue
            slice_turns, slice_errors, _ = _step_slice(parsed, idx)
            found.append({
                "turn_id": step_turn_id(thread_id, idx),
                "ordinal": idx,
                "status": _slice_status(slice_turns, slice_errors),
                "first_unset": False,
                "starts_turn": True,
                "client_id": None,
            })
        return found

    def queued_rows(self, thread_id: str, marker: str) -> list[dict]:
        """Antigravity does not maintain an external queue table."""
        _ = (thread_id, marker)
        return []

    def queue_row(self, thread_id: str, queue_id: str, marker: str) -> dict:
        """Antigravity does not maintain an external queue table."""
        _ = (thread_id, queue_id, marker)
        return {"exists": False, "has_marker": False}

    def foreign_queued(self, thread_id: str, marker: str) -> int:
        """Antigravity does not maintain an external queue table."""
        _ = (thread_id, marker)
        return 0

    def marker_presence(self, thread_id: str, marker: str) -> dict:
        """Count delivery proof occurrences in `transcript_full.jsonl` (queue always 0)."""
        return {"history": len(self.marker_rows(thread_id, marker)), "queue": 0}

    def turn_observation(self, thread_id: str, turn_id: str, marker: str) -> dict:
        """Inspect one USER_INPUT turn slice for Engine outcome tracking."""
        _ = marker
        if not ids.is_uuid(thread_id) or not ids.is_uuid(turn_id):
            return {"found": False}
        parsed = self.read_conversation(thread_id)
        if not parsed["exists"]:
            return {"found": False}
        matched_idx: int | None = None
        for turn in parsed["turns"]:
            idx = turn.get("step_index")
            if turn.get("type") == "USER_INPUT" and _is_int(idx) and idx >= 0:
                if step_turn_id(thread_id, idx) == turn_id:
                    matched_idx = idx
                    break
        if matched_idx is None:
            return {"found": False}
        slice_turns, slice_errors, later_started = _step_slice(parsed, matched_idx)
        planner_turns = [turn for turn in slice_turns if turn.get("type") == "PLANNER_RESPONSE"]
        epochs = [
            item["created_at_epoch"]
            for item in (*slice_turns, *slice_errors)
            if item.get("created_at_epoch") is not None
        ]
        return {
            "found": True,
            "status": _slice_status(slice_turns, slice_errors),
            "progress": bool(planner_turns),
            "foreign_user_messages": 0,
            "progress_before_foreign": False,
            "completed_at": max(epochs) if epochs else None,
            "later_started": later_started,
        }

    def turn_progress(self, thread_id: str, turn_id: str) -> bool | None:
        """Return whether a turn produced a PLANNER_RESPONSE, or None if unreadable."""
        if not ids.is_uuid(thread_id) or not ids.is_uuid(turn_id):
            return None
        parsed = self.read_conversation(thread_id)
        if not parsed["exists"]:
            return None
        seen = self.turn_observation(thread_id, turn_id, "")
        return bool(seen.get("progress")) if seen.get("found") else False

    def turn_markers(self, thread_id: str, turn_id: str, markers) -> list[str]:
        """Return delivery proof tokens appearing on the USER_INPUT matching `turn_id`."""
        if not ids.is_uuid(thread_id) or not ids.is_uuid(turn_id):
            return []
        parsed = self.read_conversation(thread_id)
        for turn in parsed["turns"]:
            idx = turn.get("step_index")
            if turn.get("type") == "USER_INPUT" and _is_int(idx) and idx >= 0:
                if step_turn_id(thread_id, idx) == turn_id:
                    present = set(turn.get("markers", ()))
                    return [m for m in markers if ids.is_delivery_proof(m) and m in present]
        return []

    def projection(self, thread_id: str) -> dict:
        """Check whether `conversation_summaries.db` is present and caught up with `transcript_full.jsonl`."""
        if not ids.is_uuid(thread_id):
            return {"table": None, "fresh": None}
        db_path = paths.assert_safe_read_path(paths.summaries_db(self.home))
        if not db_path.is_file():
            return {"table": False, "fresh": None}
        row = self._conversation_row(thread_id, include_subagents=False)
        if row is None:
            return {"table": True, "fresh": False}
        parsed = self.read_conversation(thread_id)
        if not parsed["exists"]:
            return {"table": True, "fresh": False}
        step_count = row.get("step_count")
        fresh = _is_int(step_count) and step_count >= len(parsed["turns"])
        return {"table": True, "fresh": fresh}

    def activity(self, threads=(), now=None, recent: float = 3600.0, booted=None) -> dict:
        """Count active conversations from `not_fully_idle` and `presence/<uuid>.lock`."""
        _ = (threads, now, recent, booted)
        db_path = paths.assert_safe_read_path(paths.summaries_db(self.home))
        if not db_path.is_file():
            return {"history": None, "running": None, "queued": None}
        running = 0
        for conv in self.conversations(include_subagents=True):
            if conv.get("not_fully_idle") or self.presence_locked(conv["conversation_id"]):
                running += 1
        return {"history": True, "running": running, "queued": 0}

    def rescan_evidence(self, thread_id: str, turn_id: str) -> str:
        """Determine whether `turn_id` is still latest or superseded by later turns."""
        if not ids.is_uuid(thread_id) or not ids.is_uuid(turn_id):
            return "unreadable"
        parsed = self.read_conversation(thread_id)
        if not parsed["exists"]:
            return "unreadable"
        matched_idx: int | None = None
        for idx, turn in enumerate(parsed["turns"]):
            step_idx = turn.get("step_index")
            if _is_int(step_idx) and step_idx >= 0 and step_turn_id(thread_id, step_idx) == turn_id:
                matched_idx = step_idx
                break
        if matched_idx is None:
            for err in parsed["errors"]:
                step_idx = err.get("step_index")
                if _is_int(step_idx) and step_idx >= 0 and step_turn_id(thread_id, step_idx) == turn_id:
                    matched_idx = step_idx
                    break
        if matched_idx is None:
            return "unreadable"
        if any(_is_int(turn.get("step_index")) and turn["step_index"] > matched_idx for turn in parsed["turns"]):
            return "superseded"
        return "still_latest"

    def elsewhere(self, home: Path | str) -> "AntigravitySource":
        """Build an `AntigravitySource` pointing at another scratch/desktop home."""
        return type(self)(Path(home), classifier=self._classifier)
