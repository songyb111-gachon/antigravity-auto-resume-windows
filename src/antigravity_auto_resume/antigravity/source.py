"""Read-only Antigravity 2.0 conversation source adapter over measured A-M1 storage."""
from __future__ import annotations

import json
import math
from pathlib import Path
import sqlite3
import time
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


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


# B8 and D6: a label is one line of at most 72 characters, the cut one included.
MAX_LABEL_CHARS = 72


def _clamp_label(value: object, limit: int = MAX_LABEL_CHARS) -> str | None:
    if not isinstance(value, str):
        return None
    # A line break or another control character becomes a space: one line, and no two words glued together.
    cleaned = "".join(ch if ch >= " " else " " for ch in value).split()
    if not cleaned:
        return None
    text = " ".join(cleaned)
    return text if len(text) <= limit else text[: limit - 1].rstrip() + "\u2026"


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

    File readers apply the B11 secret guard. Check 4 quota stops come from the
    conversation database, and the transcript supplies turn timing and delivery proof.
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

    def _latest_error_step(self, conversation_id: str, parsed: dict, summary: dict | None) -> dict | None:
        # Not fully idle, a background task or a turn that did not end in ERROR is the classifier's to refuse by
        # name (history.stop_refusal, errors.classify_error).
        if (not parsed["complete"] or summary is None or summary["status"] not in history.IDLE_STATUSES
                or summary["killed"]):
            return None
        try:
            steps = history.read_error_steps(self.home, conversation_id, latest_only=True)
        except (OSError, sqlite3.Error, RuntimeError):
            return None
        if len(steps) != 1:
            return None
        step = steps[0]
        err_index = step["step_index"]
        user_index = step["user_step_index"]
        if (not _is_int(err_index) or not _is_int(user_index) or not 0 <= user_index < err_index
                or user_index != summary["last_user_input_step_index"]):
            return None
        last_index = parsed["last_step_index"]
        if last_index is not None and last_index > err_index:
            return None
        users = [turn for turn in parsed["user_inputs"]
                 if _is_int(turn["step_index"]) and turn["step_index"] == user_index]
        if len(users) != 1:
            return None
        # Check 4 has no transcript row for the error. A stable time for its identity
        # and age is the timestamp of the USER_INPUT that started the stopped turn.
        timestamp = users[0]["created_at_epoch"]
        if timestamp is None or not math.isfinite(timestamp):
            return None
        # A killed or interrupted summary, or one not fully idle after an error, is the classifier's to refuse by name
        # (errors.classify_error).
        return {**step, "created_at_epoch": timestamp, "summary_cut_off": bool(summary.get("cut_off")),
                "summary_refusal": history.stop_refusal(summary)}

    def _failure_record_for(
        self,
        conversation_id: str,
        parsed: dict,
        classify: Callable[..., dict],
        summary: dict | None = None,
    ) -> dict | None:
        if not parsed["exists"]:
            return None
        if classify is errors.classify_error:
            latest_err = self._latest_error_step(conversation_id, parsed, summary)
        else:
            latest_err = max(
                parsed["errors"], default=None,
                key=lambda item: item["step_index"] if _is_int(item.get("step_index")) else -1,
            )
        if latest_err is None:
            return None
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
            # The server's RetryInfo as the least first wait of a temporary kind (domain/errors.normalize keeps it).
            "retry_after": classified.get("retry_after"),
        }

    def latest(self, thread_id: str) -> dict | None:
        """Return latest turn or failure record for `thread_id`, matching Engine.valid_interruption."""
        summary = self._conversation_row(thread_id)
        if summary is None or summary["killed"]:
            return None
        parsed = self.read_conversation(thread_id)
        if not parsed["exists"]:
            return None
        classify = self._effective_classifier(None)
        failure = self._failure_record_for(thread_id, parsed, classify, summary)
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
        """Return recoverable failures that are still the latest turn of their conversation."""
        _ = (needs_you, admissible, shapes)
        classify = self._effective_classifier(classifier)
        found = []
        for conv in self.conversations(include_subagents=include_subagents):
            if conv.get("killed"):
                continue
            conversation_id = conv["conversation_id"]
            try:
                parsed = self.read_conversation(conversation_id)
            except transcript.TranscriptTooLarge:
                # B6: one transcript past the cap leaves its own conversation alone, not the scan of the others.
                continue
            record = self._failure_record_for(conversation_id, parsed, classify, conv)
            if record is None:
                continue
            if since is not None:
                completed_at = record.get("completed_at")
                if completed_at is None or completed_at < since:
                    continue
            found.append(record)
        return found

    def reset_hint(self, thread_id: str, turn_id: str) -> dict:
        """Return the reset of the exact interruption if it is still current."""
        fallback = {"reset_at": None, "limit_type": "unknown", "uncertain": True}
        if not ids.is_uuid(thread_id) or not ids.is_uuid(turn_id):
            return fallback
        parsed = self.read_conversation(thread_id)
        classify = self._effective_classifier(None)
        summary = (self._conversation_row(thread_id, include_subagents=True)
                   if classify is errors.classify_error else None)
        record = self._failure_record_for(thread_id, parsed, classify, summary)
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
        """The watcher does not open transcripts solely to explain a skipped turn."""
        return {"passed": [], "seen": 0}

    def diagnostic_turns(self, since, before, *, newest, deadline) -> dict:
        """Explain recent Desktop stops using the same classifier as the failure scan."""
        if not paths.assert_safe_read_path(paths.summaries_db(self.home)).is_file():
            raise FileNotFoundError("The conversation index is missing")
        summaries = self.conversations()

        def modified(row):
            value = transcript._parse_iso_epoch(row.get("last_modified_time"))
            return value if value is not None and math.isfinite(value) else None

        recent = [(modified(row), row) for row in summaries]
        recent = sorted(((at, row) for at, row in recent if at is None or at >= before),
                        key=lambda item: item[0] or 0, reverse=True)
        keep = len(recent) if newest is None else newest
        found, unchecked, unreadable = [], 0, 0
        for _, summary in recent[:keep]:
            if deadline is not None and time.monotonic() > deadline:
                unchecked += 1
                continue
            try:
                row = self._diagnostic_turn(summary, since)
            except (OSError, sqlite3.Error, ValueError, RuntimeError, transcript.TranscriptTooLarge):
                unreadable += 1
                continue
            if row and row["completed_at"] >= before:
                found.append(row)
        return {"passed": found, "seen": len(recent), "more": max(0, len(recent) - keep),
                "unchecked": unchecked + unreadable, "unreadable": unreadable}

    def _diagnostic_turn(self, summary: dict, since: float) -> dict | None:
        thread = summary["conversation_id"]
        if not paths.assert_safe_read_path(paths.conversation_db(self.home, thread)).is_file():
            raise FileNotFoundError("The conversation steps are missing")
        parsed = self.read_conversation(thread)
        if not parsed["exists"]:
            raise FileNotFoundError("The full transcript is missing")
        steps = history.read_error_steps(self.home, thread, latest_only=True)
        kind = "desktop"
        entry = {"thread_id": thread, "category": None, "kind": kind, "turns_id": None, "reason": None}
        if not steps:
            turns = [turn for turn in parsed["turns"] if _is_int(turn["step_index"])
                     and turn["created_at_epoch"] is not None and math.isfinite(turn["created_at_epoch"])]
            last = max(turns, default=None, key=lambda turn: turn["step_index"])
            if last is None:
                return None
            return {**entry, "turn_id": step_turn_id(thread, last["step_index"]),
                    "status": _map_turn_status(last["status"]), "completed_at": last["created_at_epoch"]}
        step = steps[0]
        ordinal = step["step_index"]
        if not _is_int(ordinal) or ordinal < 0:
            raise ValueError("The stop has no step index")
        users = [turn for turn in parsed["user_inputs"] if turn["step_index"] == step["user_step_index"]]
        if len(users) != 1 or users[0]["created_at_epoch"] is None:
            raise ValueError("The stopped turn has no matching user step")
        at = users[0]["created_at_epoch"]
        if not math.isfinite(at):
            raise ValueError("The stopped turn has no valid time")
        classified = errors.classify_error(
            {**step, "summary_cut_off": summary["cut_off"] or summary["killed"],
             "summary_refusal": history.stop_refusal(summary)},
            conversation_model=parsed["conversation_model"])
        reason = classified.get("reason")
        if classified["recoverable"]:
            failure = self._failure_record_for(thread, parsed, errors.classify_error, summary)
            if failure is not None:
                return {**failure, "kind": kind, "turns_id": None,
                        "reason": "before_window" if at < since else None}
            reason = "conversation_not_idle" if summary["status"] not in history.IDLE_STATUSES else "projection_stale"
        return {**entry, "turn_id": step_turn_id(thread, ordinal), "status": "failed", "completed_at": at,
                "category": classified.get("category"), "reason": reason}

    def stalled_turns(self, since: float, quiet_seconds: float, now: float) -> list[dict]:
        """None, ever (E6): a turn cut off when Antigravity closed is resumed by the app itself at its next start
        (Check 8), so it never needs the person and is never sent into (errors.CUT_OFF_REASON)."""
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
        return self._marker_rows(thread_id, marker, self.read_conversation(thread_id))

    @staticmethod
    def _marker_rows(thread_id, marker, parsed) -> list[dict]:
        if not parsed["complete"]:
            return []
        found = []
        for turn in parsed["user_inputs"]:
            copies = turn["markers"].count(marker)
            if not copies:
                continue
            idx = turn["step_index"]
            slice_turns, slice_errors, _ = _step_slice(parsed, idx)
            found.extend([{
                "turn_id": step_turn_id(thread_id, idx),
                "ordinal": idx,
                "status": _slice_status(slice_turns, slice_errors),
                "first_unset": False,
                "starts_turn": True,
                "client_id": None,
            }] * copies)
        return found

    def delivery_rows(self, thread_id: str, marker: str, after_ordinal: int) -> list[dict]:
        """Reconcile a marker only when the steps database agrees about user order through it."""
        if not ids.is_uuid(thread_id) or not ids.is_marker(marker):
            return []
        parsed = self.read_conversation(thread_id)
        found = self._marker_rows(thread_id, marker, parsed)
        if len(found) != 1 or found[0]["ordinal"] <= after_ordinal:
            return found
        last = found[0]["ordinal"]
        try:
            steps = self.conversation_steps(thread_id)
        except (OSError, sqlite3.Error, RuntimeError):
            return []
        if any(not _is_int(row["idx"]) for row in steps):
            return []
        indexed = [row["idx"] for row in steps if row["step_type"] == 14 and after_ordinal < row["idx"] <= last]
        users = [row["step_index"] for row in parsed["user_inputs"] if after_ordinal < row["step_index"] <= last]
        if indexed != users:
            return []
        found[0]["before_user_work"] = len(users) > 1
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
        parsed = self.read_conversation(thread_id)
        # Even an ambiguous copy makes a new submission unsafe. Only marker_rows can prove delivery.
        return {"history": int(marker in parsed["markers"]), "queue": 0}

    def turn_observation(self, thread_id: str, turn_id: str, marker: str) -> dict:
        """Inspect one USER_INPUT turn slice for Engine outcome tracking."""
        _ = marker
        if not ids.is_uuid(thread_id) or not ids.is_uuid(turn_id):
            return {"found": False}
        parsed = self.read_conversation(thread_id)
        if not parsed["complete"]:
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

    def summary_problem(self) -> str | None:
        return history.summary_problem(self.home)

    def projection(self, thread_id: str) -> dict:
        """Check whether `conversation_summaries.db` is present and caught up with `transcript_full.jsonl`."""
        if not ids.is_uuid(thread_id):
            return {"table": None, "fresh": None}
        db_path = paths.assert_safe_read_path(paths.summaries_db(self.home))
        if not db_path.is_file():
            return {"table": False, "fresh": None}
        if self.summary_problem():
            return {"table": True, "fresh": False}
        row = self._conversation_row(thread_id, include_subagents=False)
        parsed = self.read_conversation(thread_id) if row is not None else None
        return {"table": True, "fresh": self._projection_agrees(row, parsed)}

    @staticmethod
    def _projection_agrees(row, parsed) -> bool:
        if row is None or not parsed["complete"]:
            return False
        step_count = row.get("step_count")
        last_user = row.get("last_user_input_step_index")
        users = parsed["user_inputs"]
        # A summary that is ahead can hide a later user input just as a summary behind can hide a turn.
        user_agrees = _is_int(last_user) and (last_user == users[-1]["step_index"] if users else last_user in (-1, 0))
        return _is_int(step_count) and step_count >= len(parsed["turns"]) and user_agrees

    def failure_matches(self, claim: dict) -> bool:
        """The sidecar needs the same stopped turn and no trace of this submission."""
        if self.summary_problem():
            return False
        thread = claim["thread_id"]
        summary = self._conversation_row(thread)
        parsed = self.read_conversation(thread)
        if not self._projection_agrees(summary, parsed) or claim["marker"] in parsed["markers"]:
            return False
        found = self._failure_record_for(thread, parsed, self._effective_classifier(None), summary)
        return found is not None and all(found[field] == claim[field] for field in ("turn_id", "ordinal", "completed_at"))

    def activity(self, threads=(), now=None, recent: float = 3600.0, booted=None) -> dict:
        """A11: the measured Desktop records cannot establish batch activity since this boot.

        Presence means open in a view. Even a complete, idle summary gives no boot-scoped activity
        or pending-input evidence. Until that evidence is measured the power action must wait.
        """
        return {"history": None, "running": None, "queued": None}

    def rescan_evidence(self, thread_id: str, turn_id: str) -> str:
        """Determine whether `turn_id` is still latest or superseded by later turns."""
        if not ids.is_uuid(thread_id) or not ids.is_uuid(turn_id):
            return "unreadable"
        parsed = self.read_conversation(thread_id)
        if not parsed["exists"]:
            return "unreadable"
        classify = self._effective_classifier(None)
        if classify is errors.classify_error:
            summary = self._conversation_row(thread_id)
            failure = self._failure_record_for(thread_id, parsed, classify, summary)
            if failure is not None and failure["turn_id"] == turn_id:
                return "still_latest"
            try:
                for step in history.read_error_steps(self.home, thread_id):
                    idx = step["step_index"]
                    if not _is_int(idx) or step_turn_id(thread_id, idx) != turn_id:
                        continue
                    if not classify(step)["recoverable"]:
                        break
                    newest_user = summary["last_user_input_step_index"] if summary is not None else None
                    if _is_int(newest_user) and newest_user > idx:
                        return "superseded"
                    if any(_is_int(turn["step_index"]) and turn["step_index"] > idx for turn in parsed["turns"]):
                        return "superseded"
                    if any(row["step_type"] in (14, 15, 17) and _is_int(row["idx"]) and row["idx"] > idx
                           for row in self.conversation_steps(thread_id)):
                        return "superseded"
                    break
            except (OSError, sqlite3.Error, RuntimeError):
                pass  # Ordinary transcript turns can still be read if the steps schema is older.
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
