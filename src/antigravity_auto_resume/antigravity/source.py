"""Read-only Antigravity 2.0 conversation source adapter over measured A-M1 storage."""
from __future__ import annotations

import hashlib
import json
import math
import os
from pathlib import Path
import sqlite3
import time
from typing import Callable
from urllib.parse import unquote, urlparse

from .. import config, failures, guards, projects
from ..domain import errors as domain_errors, ids, skips, states
from ..win import kernel
from . import delivery, errors, history, passed, paths, relay, transcript
from .passed import _is_int, _map_turn_status, step_turn_id
from .pools import KNOWN_POOLS


# B8 and D6: a label is one line of at most 72 characters, the cut one included.
MAX_LABEL_CHARS = 72
_DESKTOP_IMAGE = "Antigravity.exe"
_CLI_SOURCE = "CORTEX_TRAJECTORY_SOURCE_CLI"
# Check 8: right after startup the app may briefly write an IDLE row without termination reason 28 before auto-resuming.
_STARTUP_IDLE_WINDOW_SECONDS = 120.0
_FILE_MTIME_SKEW_SECONDS = 300.0
_STALL_START_SKEW_SECONDS = 5.0
_EPOCH_AS_FILETIME = 116444736000000000
_NEEDS_YOU_ALLOWED = failures.TERMINAL - {"terminal_user"}


def _row_modified_epoch(row: dict) -> float | None:
    """Latest plausible modification epoch from `last_modified_time` column and `raw_summary` field 3."""
    times = []
    col = transcript._parse_iso_epoch(row.get("last_modified_time"))
    if col is not None and math.isfinite(col) and domain_errors.epoch(col):
        times.append(col)
    blob = row.get("summary_last_modified_at")
    if blob is not None and math.isfinite(blob) and domain_errors.epoch(blob):
        times.append(blob)
    return max(times) if times else None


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
    if isinstance(workspace_uris, str) and workspace_uris.strip().startswith("["):
        try:
            loaded = json.loads(workspace_uris)
        except (ValueError, RecursionError):
            loaded = None
        workspace_uris = loaded if isinstance(loaded, list) else workspace_uris      # an empty list names no folder
    if isinstance(workspace_uris, list):
        raw_items = [str(item) for item in workspace_uris if isinstance(item, str)]
    elif isinstance(workspace_uris, str):
        raw_items = [part.strip() for part in workspace_uris.replace(",", "\n").splitlines() if part.strip()]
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
        product_home: Path | str | None = None,
        desktop_processes: Callable[[], list[dict]] | None = None,
    ):
        self.home = Path(home) if home is not None else paths.default_home()
        self._classifier = classifier
        self.product_home = Path(product_home) if product_home is not None else None
        self._desktop_processes = desktop_processes
        self._passed_cache: dict = {}

    def _desktop_state(self) -> tuple[bool | None, float | None]:
        """Return `(app_running, app_started_at)` using the relay heartbeat and Desktop process check."""
        relay_state, relay_identity = relay.relay_status(home=self.product_home)
        reader = self._desktop_processes
        try:
            entries = (
                list(reader())
                if reader is not None
                else kernel.processes_named((_DESKTOP_IMAGE,))
            )
        except Exception:
            entries = None
        if entries:
            created_epochs = []
            for entry in entries:
                created = entry.get("created") if isinstance(entry, dict) else None
                if type(created) is int and created > _EPOCH_AS_FILETIME:
                    started = (created - _EPOCH_AS_FILETIME) / 1e7
                    if domain_errors.epoch(started):
                        created_epochs.append(started)
            started_at = min(created_epochs) if created_epochs else (
                relay_identity[1] if relay_state == "on" and relay_identity is not None else None
            )
            return True, started_at
        if relay_state == "on" and relay_identity is not None:
            return True, relay_identity[1]
        if entries is not None:
            return False, None
        return None, None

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
        summary: dict | None = None,
        *,
        allow_subagent: bool = False,
        needs_you=frozenset(),
        admissible: bool = False,
        shapes: bool = False,
        strict: bool = False,
    ) -> dict | None:
        if not parsed["exists"]:
            return None
        if classify is errors.classify_error:
            try:
                steps, latest_idx = history.read_error_steps_with_latest(self.home, conversation_id, newest_only=True)
            except (OSError, sqlite3.Error, RuntimeError):
                if strict:
                    raise
                return None
            if not steps:
                return None
            step = steps[0]
            record, why, meta = passed.evaluate_error_step(
                conversation_id, step, parsed, summary, classify,
                latest_turn_step_index=latest_idx, allow_subagent=allow_subagent,
            )
            return self._decorate_failure(
                conversation_id, step, parsed, record, why, meta,
                is_default=True, needs_you=needs_you, admissible=admissible, shapes=shapes,
            )
        latest_err = max(
            parsed["errors"], default=None,
            key=lambda item: item["step_index"] if _is_int(item.get("step_index")) else -1,
        )
        if latest_err is None:
            return None
        record, why, meta = passed.evaluate_error_step(
            conversation_id, latest_err, parsed, summary, classify, allow_subagent=allow_subagent,
        )
        return self._decorate_failure(
            conversation_id, latest_err, parsed, record, why, meta,
            is_default=False, needs_you=needs_you, admissible=admissible, shapes=shapes,
        )

    @staticmethod
    def _decorate_failure(
        conversation_id: str,
        step: dict,
        parsed: dict,
        record: dict | None,
        why: tuple[str, str | None] | None,
        meta: dict,
        *,
        is_default: bool,
        needs_you=frozenset(),
        admissible: bool = False,
        shapes: bool = False,
    ) -> dict | None:
        if record is None:
            wanted_needs = frozenset(needs_you) & _NEEDS_YOU_ALLOWED
            if why is None or why[0] != skips.NOT_RECOVERED or not meta.get("valid"):
                return None
            category = meta.get("category")
            if not ((wanted_needs and category in wanted_needs) or (admissible and category in failures.ADMISSIBLE)):
                return None
            err_index = meta["step_index"]
            identity_at = meta["identity_at"]
            started_at = passed._started_at(parsed, err_index, identity_at)
            conv_model = parsed["conversation_model"] if is_default else (step.get("model") or parsed["conversation_model"])
            built = passed._build_record(
                conversation_id, meta["turn_id"], err_index, started_at, meta["completed_at"], identity_at,
                conv_model, parsed["conversation_pool"], {"category": category},
            )
            allowed = wanted_needs | (failures.ADMISSIBLE if admissible else frozenset())
            normalized = domain_errors.needing(built, allowed)
            if normalized is None:
                return None
            record = {**built, **normalized}
        user_index = passed.user_step_index(parsed, step, is_default=is_default)
        if user_index is not None:
            record["user_turn_id"] = step_turn_id(conversation_id, user_index)
        if admissible and record.get("category") in failures.ADMISSIBLE:
            record["admissible"] = True
        if shapes:
            record["shape"] = (
                errors.error_shape(step, admission=True)
                if is_default
                else failures.shape(step.get("error_info"), step.get("error"))
            )
        return record

    def latest(self, thread_id: str) -> dict | None:
        """Return latest turn or failure record for `thread_id`, matching Engine.valid_interruption. Steps that cannot be
        read raise, as v0.6.26's history did: a stop nobody can see now is not one the conversation went on after."""
        summary = self._conversation_row(thread_id)
        if summary is None or summary["killed"]:
            return None
        parsed = self.read_conversation(thread_id)
        if not parsed["exists"]:
            return None
        classify = self._effective_classifier(None)
        failure = self._failure_record_for(thread_id, parsed, classify, summary, strict=True)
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
        """Return recoverable failures that are still the latest turn of their conversation.

        `needs_you` adds terminal failures in those categories (never `unknown`, never user-cancelled)
        normalized with their interruption id so the engine tells them once and never registers them
        for recovery; `admissible` adds `failures.ADMISSIBLE` entries marked `admissible=True`; and
        `shapes` attaches the content-free structured error shape.
        """
        classify = self._effective_classifier(classifier)
        found = []
        for conv in self.conversations(include_subagents=include_subagents):
            if conv.get("killed") or any(exclude(conv["conversation_id"])
                                          for exclude in getattr(self, "extra_home_excludes", ())):
                continue
            conversation_id = conv["conversation_id"]
            try:
                parsed = self.read_conversation(conversation_id)
            except transcript.TranscriptTooLarge:
                # B6: one transcript past the cap leaves its own conversation alone, not the scan of the others.
                continue
            record = self._failure_record_for(
                conversation_id, parsed, classify, conv,
                allow_subagent=include_subagents,
                needs_you=needs_you, admissible=admissible, shapes=shapes,
            )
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
        record = self._failure_record_for(thread_id, parsed, classify, summary, allow_subagent=True)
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
        deadline=None,
    ) -> dict:
        """Why each failed turn `latest_failures` does not bring was passed over."""
        return passed.passed_over(
            self, since, before, every_status=every_status, known=known, newest=newest, deadline=deadline
        )

    def unknown_errors(self, since: float) -> list[dict]:
        """Latest-turn unknown error codes (passing failures.TAG_SHAPE) recorded since `since`."""
        return passed.unknown_errors(self, since)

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
        if not math.isfinite(users[0]["created_at_epoch"]):
            raise ValueError("The stopped turn has no valid time")
        at = passed.stop_time(step, users[0]["created_at_epoch"])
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
        """Top-level conversations whose newest step is RUNNING, GENERATING or WAITING with nothing written
        for `quiet_seconds` while Antigravity has been running at least `quiet_seconds` (E6: cut turns when
        Antigravity closed or right after a restart are resumed by the app itself and never reported)."""
        if (not states.epoch(since, *states.EPOCH_STORE, exact=True, finite=False)
                or type(quiet_seconds) not in (int, float) or not math.isfinite(quiet_seconds) or quiet_seconds <= 0
                or not states.epoch(now, *states.EPOCH_STORE, exact=True, finite=False)):
            raise domain_errors.SourceError("Invalid stall window")
        app_running, app_started = self._desktop_state()
        if app_running is not True or app_started is None or not math.isfinite(app_started):
            return []
        if now - app_started < quiet_seconds:
            return []
        found = []
        for summary in self.conversations(include_subagents=False):
            if summary.get("killed") or summary.get("cut_off") or summary.get("summary_unreadable"):
                continue
            if summary.get("background_task_count"):
                continue
            cid = summary["conversation_id"]
            try:
                step = history.read_latest_step(self.home, cid)
            except (OSError, sqlite3.Error, ValueError, RuntimeError):
                continue
            if step is None or step["status"] not in history.STALLABLE_STEP_STATUSES:
                continue
            if step["completed_at"] is not None:
                continue
            step_times = [t for t in (step["created_at"], step["started_at"]) if t is not None]
            if not step_times:
                continue
            mod = _row_modified_epoch(summary)
            moved = max((*step_times, mod) if mod is not None else step_times)
            if moved < app_started - _STALL_START_SKEW_SECONDS:
                continue
            if moved < since or now - moved < quiet_seconds:
                continue
            turn_step = step["user_step_index"] if _is_int(step["user_step_index"]) else step["idx"]
            if not _is_int(turn_step) or turn_step < 0:
                continue
            found.append({
                "thread_id": cid,
                "turn_id": step_turn_id(cid, turn_step),
                "moved_at": moved,
            })
        return found

    def identity(self, thread_id: str) -> dict:
        """Return display labels (`name`, `project`) from `conversation_summaries.db`."""
        return self._labels(self._conversation_row(thread_id, include_subagents=False))

    def identities(self) -> dict:
        """`identity` of every conversation there is, by its id, from one read of `conversation_summaries.db`: for a
        list of records, which would open that file again for each of them. One that is not here has no labels."""
        return {row["conversation_id"]: self._labels(row) for row in self.conversations(include_subagents=False)}

    @staticmethod
    def _labels(row: dict | None) -> dict:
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
        """Return guarded task fingerprint and cumulative token count for `thread_id`.

        The fingerprint hashes the conversation's newest-turn model (from `transcript_full.jsonl`) and
        the workspace's `.git/HEAD` (read as a file, never by starting git). Approval mode is left out
        as `None` because Antigravity does not record it in measured storage. Returns None where the
        task cannot be read; never changes from a continuation of ours.
        """
        found = {"print": None, "tokens": None}
        if not ids.is_uuid(thread_id) or not (fingerprint or tokens):
            return found
        try:
            parsed = self.read_conversation(thread_id)
        except (transcript.TranscriptTooLarge, OSError, ValueError, RuntimeError):
            return found
        if tokens:
            found["tokens"] = guards.tokens(parsed.get("token_total")) if parsed.get("exists") else None
        if fingerprint:
            try:
                row = self._conversation_row(thread_id, include_subagents=False)
            except (OSError, sqlite3.Error, ValueError, RuntimeError):
                row = None
            if row is None or not parsed.get("exists") or not parsed.get("complete"):
                return found
            model = parsed.get("conversation_model")
            ws_path = _first_workspace_path(row.get("workspace_uris"))
            head = history.workspace_head_digest(ws_path) if ws_path else history.HEAD_UNREADABLE
            if model is None and head == history.HEAD_UNREADABLE:
                return found
            found["print"] = guards.fingerprint(model, None, head)
        return found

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
        """Whether a user turn made progress, through the error step if given a failed turn id."""
        if not ids.is_uuid(thread_id) or not ids.is_uuid(turn_id):
            return None
        parsed = self.read_conversation(thread_id)
        if not parsed["complete"]:
            return None
        for user in parsed["user_inputs"]:
            index = user["step_index"]
            if step_turn_id(thread_id, index) == turn_id:
                turns, _, _ = _step_slice(parsed, index)
                return any(turn["type"] == "PLANNER_RESPONSE" for turn in turns)
        is_default = self._effective_classifier(None) is errors.classify_error
        try:
            steps = history.read_error_steps(self.home, thread_id) if is_default else parsed["errors"]
        except (OSError, sqlite3.Error, RuntimeError):
            return None
        for step in steps:
            index = step.get("step_index")
            if not _is_int(index) or step_turn_id(thread_id, index) != turn_id:
                continue
            user_index = passed.user_step_index(parsed, step, is_default=is_default)
            if user_index is None:
                return None
            return any(turn["type"] == "PLANNER_RESPONSE" and _is_int(turn.get("step_index"))
                       and user_index < turn["step_index"] < index for turn in parsed["turns"])
        return False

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
        parsed = self.read_conversation(thread_id) if row is not None else None
        return {"table": True, "fresh": self._projection_agrees(row, parsed)}

    @staticmethod
    def _projection_agrees(row, parsed) -> bool:
        if row is None or not parsed["complete"]:
            return False
        step_count = row.get("step_count")
        users = parsed["user_inputs"]
        # A summary that is ahead can hide a later user input just as a summary behind can hide a turn.
        last_user = row.get("last_user_input_step_index")
        user_agrees = (history.names_user_step(last_user, users[-1]["step_index"]) if users
                       else _is_int(last_user) and last_user in (-1, 0))
        return _is_int(step_count) and step_count >= len(parsed["turns"]) and user_agrees

    def _last_error_told(self, thread: str, parsed: dict, classify, summary) -> bool:
        """Whether the conversation's newest error, where no recovery comes of it, is known for what it is: none at all,
        one its conversation went on after, or one of a kind that is no usage limit. One that cannot be read, dated or
        named may be a limit whose reset is still ahead, so it lets no message pass."""
        latest = None
        if classify is errors.classify_error:
            try:
                steps, latest = history.read_error_steps_with_latest(self.home, thread, newest_only=True)
            except (OSError, sqlite3.Error, RuntimeError):
                return False
        else:
            steps = sorted(parsed["errors"], key=lambda item: item.get("step_index") or 0)[-1:]
        if not steps:
            return True
        _, why, meta = passed.evaluate_error_step(
            thread, steps[0], parsed, summary, classify, latest_turn_step_index=latest)
        if not meta.get("valid"):
            return False
        return bool(meta["later"]) or (
            why is not None and why[0] == skips.NOT_RECOVERED
            and meta["category"] not in (None, failures.UNKNOWN, failures.USAGE_LIMIT))

    def message_claim_binding(self, thread: str, marker: str, words: str, home_key: str, now: float, lifted=None):
        """Content-free binding for an ordinary message into a fully idle conversation.

        The current model and the actual database steps must still agree at relay launch. A summary
        or transcript behind the latest user input cannot authorize the send. A conversation stopped at a usage limit
        takes none before the reset its stop gave, but where that limit was seen to lift since the stop, at `lifted`.
        """
        if any(exclude(thread) for exclude in getattr(self, "extra_home_excludes", ())):
            return None
        summary = self._conversation_row(thread)
        parsed = self.read_conversation(thread)
        if (not self._projection_agrees(summary, parsed) or marker in parsed["markers"]
                or not history.conversation_is_idle(self.home, thread)):
            return None
        if not parsed["user_inputs"]:
            return None
        steps = self.conversation_steps(thread)
        users = [step["idx"] for step in steps if step["step_type"] == 14]
        if users != [step["step_index"] for step in parsed["user_inputs"]]:
            return None
        classify = self._effective_classifier(None)
        failure = self._failure_record_for(thread, parsed, classify, summary)
        if failure is None and not self._last_error_told(thread, parsed, classify, summary):
            return None
        model = parsed["conversation_model"]
        pool = parsed["conversation_pool"]
        if failure is not None and failure.get("conversation_pool") in KNOWN_POOLS:
            model = failure.get("conversation_model") or model
            pool = failure["conversation_pool"]
        if pool not in KNOWN_POOLS:
            return None
        if failure is not None and failure.get("category") == failures.USAGE_LIMIT:
            reset, stopped = failure.get("reset_at"), failure.get("completed_at")
            early = lifted is not None and stopped is not None and stopped < lifted
            if reset is None or (reset > now and not early) or failure.get("blocked_pool") != pool:
                return None
        facts = [thread, home_key, model, pool, steps,
                 parsed["last_step_index"], marker, words]
        digest = hashlib.sha256(json.dumps(facts, sort_keys=True, allow_nan=False).encode("utf-8")).hexdigest()
        return {"blocked_pool": pool, "relay_binding": digest}

    def failure_matches(self, claim: dict) -> bool:
        """The sidecar needs the same stopped turn and no trace of this submission."""
        thread = claim["thread_id"]
        summary = self._conversation_row(thread)
        parsed = self.read_conversation(thread)
        if not self._projection_agrees(summary, parsed) or claim["marker"] in parsed["markers"]:
            return False
        found = self._failure_record_for(thread, parsed, self._effective_classifier(None), summary)
        if found is None or any(found[field] != claim[field] for field in ("turn_id", "ordinal")):
            return False
        if claim.get("blocked_pool") and found.get("blocked_pool") != claim["blocked_pool"]:
            return False
        # By the id, never by `completed_at`: a record of 0.1.0-beta keeps the time of the person's message there.
        detected = domain_errors.normalize(found)
        return detected is not None and domain_errors.identify(detected, claim["home_key"]) == claim["interruption_id"]

    def _pending_relay_requests(self, booted: float) -> int | None:
        """Count unfinished relay requests created since `booted`, or None when unreadable."""
        try:
            root = relay.relay_root(self.product_home)
            if config.is_link(root):
                return None
            if not root.exists():
                return 0
            count = 0
            requests_dir = root / "requests"
            if config.is_link(requests_dir):
                return None
            if requests_dir.is_dir():
                for entry in requests_dir.iterdir():
                    if entry.suffix != ".json" or not relay.REQUEST_ID.fullmatch(entry.stem):
                        continue
                    try:
                        info = entry.lstat()
                    except FileNotFoundError:
                        continue
                    row = relay.read_json(entry)
                    created = row.get("created_at") if relay._timestamp(row.get("created_at")) else info.st_mtime
                    if states.ended_by_boot(created, booted):
                        continue
                    count += 1
            claims_dir = root / "claims"
            if config.is_link(claims_dir):
                return None
            if claims_dir.is_dir():
                for entry in claims_dir.iterdir():
                    if entry.suffix != ".part":
                        continue
                    try:
                        info = entry.lstat()
                    except FileNotFoundError:
                        continue
                    if states.ended_by_boot(info.st_mtime, booted):
                        continue
                    count += 1
            return count
        except (OSError, ValueError, RuntimeError):
            return None

    @staticmethod
    def _conversation_is_running(row: dict, now: float, booted: float) -> bool:
        """Whether one summary row (subagent included) shows work going on since `booted`."""
        mod = _row_modified_epoch(row)
        if mod is not None and states.ended_by_boot(mod, booted):
            return False
        status_idle = (
            history.is_idle_status(row.get("status"))
            and row.get("summary_status") in (None, history.RUN_STATUS_IDLE)
        )
        if not status_idle:
            return True
        if row.get("not_fully_idle") or row.get("summary_not_fully_idle"):
            return True
        if row.get("background_task_count"):
            return True
        if row.get("has_running_subagents"):
            return True
        if (row.get("termination_reason") in (None, 0)
                and mod is not None and mod >= now - _STARTUP_IDLE_WINDOW_SECONDS):
            return True
        return False

    def _counted_elsewhere(self, row) -> bool:
        """Whether a summary is of an `agy` conversation the edition's second engine answers for. The desktop lists each of
        them without its history (measured 2026-12-19), but for one opened there since, which is its own as well."""
        return (bool(getattr(self, "extra_home_excludes", ())) and row.get("source") == _CLI_SOURCE
                and not paths.assert_safe_read_path(
                    paths.transcript_full_path(self.home, row["conversation_id"])).is_file())

    def _history_agrees(self, summaries, threads, now, recent) -> bool | None:
        """Whether the summaries and the transcripts of `threads` (at any age) and of every conversation changed in the last
        `recent` seconds agree: False when one is behind, None when one cannot be read."""
        by_id = {row["conversation_id"]: row for row in summaries}
        wanted = {thread for thread in threads if ids.is_uuid(thread)}
        for tid in wanted:
            row = by_id.get(tid)
            if row is None:
                return False
            try:
                parsed = self.read_conversation(tid)
            except (transcript.TranscriptTooLarge, OSError, ValueError, RuntimeError):
                return None
            if not self._projection_agrees(row, parsed):
                return False
        for row in summaries:
            cid = row["conversation_id"]
            if cid in wanted:
                continue
            mod = _row_modified_epoch(row)
            try:
                tx_path = paths.assert_safe_read_path(paths.transcript_full_path(self.home, cid))
                try:
                    file_mtime = tx_path.stat().st_mtime
                except FileNotFoundError:
                    file_mtime = None
            except (OSError, ValueError, RuntimeError):
                return None
            is_subagent = bool(row.get("parent_conversation_id")) or (row.get("nesting_depth") or 0) > 0
            if is_subagent and file_mtime is None:
                continue
            summary_recent = mod is not None and mod >= now - recent
            file_recent = (
                file_mtime is not None
                and now - recent <= file_mtime <= now + _FILE_MTIME_SKEW_SECONDS
            )
            if summary_recent or file_recent:
                try:
                    parsed = self.read_conversation(cid)
                except (transcript.TranscriptTooLarge, OSError, ValueError, RuntimeError):
                    return None
                if not self._projection_agrees(row, parsed):
                    return False
        brain_dir = self.home / "brain"
        try:
            if not config.is_link(brain_dir) and brain_dir.is_dir():
                for entry in brain_dir.iterdir():
                    cid = entry.name
                    if cid in by_id or not ids.is_uuid(cid):
                        continue
                    tx_path = paths.assert_safe_read_path(paths.transcript_full_path(self.home, cid))
                    try:
                        file_mtime = tx_path.stat().st_mtime
                    except FileNotFoundError:
                        continue
                    if now - recent <= file_mtime <= now + _FILE_MTIME_SKEW_SECONDS:
                        return False
        except (OSError, ValueError, RuntimeError):
            return None
        return True

    def activity(self, threads=(), now=None, recent: float = 3600.0, booted=None) -> dict:
        """Whether anything may still run in this Antigravity home, for the power action.

        Returns `{"history", "running", "queued"}`, with None wherever a part cannot be told:
        - `history`: True when the summaries and transcripts of `threads` (at any age) and of every
          conversation changed in the last `recent` seconds agree; False when one is behind; None
          when unreadable.
        - `running`: conversations (subagents included) with work going on while Antigravity runs
          (status not IDLE, not_fully_idle, background tasks, running subagents, or IDLE with no
          termination reason changed within 2 minutes), ignoring work left over from before `booted`;
          0 while Antigravity is closed; None when app state or `booted` cannot be told.
        - `queued`: unfinished relay requests plus steps with status 11 (QUEUED) since `booted`,
          or None when unreadable.
        """
        unknown = {"history": None, "running": None, "queued": None}
        if (not domain_errors.epoch(now)
                or type(recent) not in (int, float) or not math.isfinite(recent) or recent < 0):
            return unknown
        try:
            db_path = paths.assert_safe_read_path(paths.summaries_db(self.home))
            if not db_path.is_file():
                return unknown
        except (OSError, ValueError, RuntimeError):
            return unknown
        try:
            rows = history.list_conversations(self.home, include_subagents=True, ownership=True)
            summaries = [row for row in rows if not self._counted_elsewhere(row)]
        except (OSError, sqlite3.Error, ValueError, RuntimeError):
            return unknown
        agrees = self._history_agrees(summaries, threads, now, recent)
        if agrees is not True:
            return unknown if agrees is None else {"history": False, "running": None, "queued": None}

        found = {"history": True, "running": None, "queued": None}
        if not domain_errors.epoch(booted):
            return found

        app_running, _ = self._desktop_state()
        if app_running is False:
            found["running"] = 0
        elif app_running is True:
            if not any(row.get("summary_unreadable") for row in summaries):
                found["running"] = sum(
                    1 for row in summaries if self._conversation_is_running(row, now, booted)
                )

        relay_queued = self._pending_relay_requests(booted)
        if relay_queued is not None:
            try:
                step_queued = sum(
                    history.count_queued_steps(
                        self.home,
                        row["conversation_id"],
                        booted=booted,
                        summary_modified=_row_modified_epoch(row),
                    )
                    for row in summaries
                )
            except (OSError, sqlite3.Error, ValueError, RuntimeError):
                step_queued = None
            if step_queued is not None:
                found["queued"] = relay_queued + step_queued
        return found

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
        return type(self)(
            Path(home),
            classifier=self._classifier,
            product_home=self.product_home,
            desktop_processes=self._desktop_processes,
        )
