"""Why each Antigravity failed turn `latest_failures` does not bring was passed over.

Shares one decision helper (`evaluate_error_step`) with `AntigravitySource._failure_record_for`
so detection and skip reporting cannot disagree. Read-only, content-free (ids, statuses,
categories and closed reason/kind words only), and cached per unchanged conversation so
repeated watcher ticks do not reopen unchanged databases or transcripts.
"""
from __future__ import annotations

import math
from pathlib import Path
import sqlite3
import time
from typing import Callable
import uuid

from .. import failures
from ..domain import errors as domain_errors, skips
from . import errors, history, paths, transcript
from .pools import KNOWN_POOLS, POOL_UNKNOWN, pool_for_model

_STEP_TURN_NS = uuid.uuid5(uuid.NAMESPACE_URL, "urn:antigravity-auto-resume:step-turn-id")
# Bounded per-source cache of unchanged conversation inspections (FIFO eviction).
MAX_CACHE = 4096
# A step time further past the PC's clock than this is impossible (the skew source.py allows a file's time).
STOP_SKEW_SECONDS = 300.0


def step_turn_id(conversation_id: str, step_index: int) -> str:
    """Derive a deterministic canonical UUID for one Antigravity step index."""
    return str(uuid.uuid5(_STEP_TURN_NS, f"{conversation_id}:{step_index}"))


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def user_step_index(parsed: dict, step: dict, *, is_default: bool) -> int | None:
    """The USER_INPUT that started an error's turn, independently of the error's identity."""
    err_index = step.get("step_index")
    if not parsed["complete"] or not _is_int(err_index):
        return None
    users = [turn["step_index"] for turn in parsed["user_inputs"]
             if _is_int(turn["step_index"]) and 0 <= turn["step_index"] < err_index]
    if is_default:
        # The real classifier has the preceding user index from the same database snapshot as the error.
        index = step.get("user_step_index")
        return index if _is_int(index) and users.count(index) == 1 and index == max(users) else None
    return max(users, default=None)


def _map_turn_status(raw_status: object) -> str:
    if raw_status == "DONE":
        return "completed"
    if raw_status == "ERROR":
        return "failed"
    if raw_status == "RUNNING":
        return "inProgress"
    return "inProgress"


def _is_subagent(summary: dict) -> bool:
    return bool(summary.get("parent_conversation_id")) or int(summary.get("nesting_depth") or 0) != 0


def _started_at(parsed: dict, err_step: object, completed_at: float | None) -> float | None:
    if not _is_int(err_step):
        return completed_at
    prior_users = [
        turn
        for turn in parsed["turns"]
        if turn.get("type") == "USER_INPUT"
        and _is_int(turn.get("step_index"))
        and turn["step_index"] <= err_step
        and turn.get("created_at_epoch") is not None
    ]
    if prior_users:
        return max(prior_users, key=lambda turn: turn["step_index"])["created_at_epoch"]
    return completed_at


def stop_time(step: dict, user_at: float) -> float:
    """When the turn of error step `step` stopped: the step's own time, as v0.6.26 took the turn's completion (A16).

    One that is missing or impossible - before the person's message, or past the PC's clock - leaves the time of
    that message, which the interruption's id is made from either way (domain/errors.identify). Detection, the skip
    reasons and the Diagnostics check all ask this one function.
    """
    when = step.get("stop_epoch")
    if not domain_errors.epoch(when) or not user_at <= when <= time.time() + STOP_SKEW_SECONDS:
        return user_at
    return when


def _of_replaced_turns(step: dict, parsed: dict, user_at: float) -> bool:
    """Whether an error step is left over from turns a person replaced by editing or retrying an earlier message.

    The new turns take the replaced ones' step numbers again, so a row left above them in the steps table would stand
    under a message sent after it, with a reset time of the past. In a conversation with no such edit a time before
    the message is only a wrong time, which stop_time reads as v0.6.26 did.
    """
    when = step.get("stop_epoch")
    return bool(parsed.get("rewound")) and domain_errors.epoch(when) and when < user_at


def _build_record(
    conversation_id: str,
    turn_uuid: str | None,
    err_step: object,
    started_at: float | None,
    completed_at: float | None,
    identity_at: float | None,
    conv_model: str | None,
    conversation_pool: str,
    classified: dict,
) -> dict:
    category = classified.get("category")
    return {
        "thread_id": conversation_id,
        "turn_id": turn_uuid,
        "ordinal": err_step,
        "status": "failed",
        "started_at": started_at,
        "completed_at": completed_at,
        "identity_at": identity_at,
        "conversation_model": classified.get("conversation_model", conv_model),
        "conversation_pool": classified.get("conversation_pool", conversation_pool),
        "blocked_pool": classified.get("blocked_pool", POOL_UNKNOWN),
        "step_index": err_step,
        "category": category,
        "limit_type": classified.get("limit_type") or category or "unknown",
        "reset_at": classified.get("reset_at"),
        "uncertain": bool(classified.get("uncertain", False)),
        # The server's RetryInfo as the least first wait of a temporary kind (domain/errors.normalize keeps it).
        "retry_after": classified.get("retry_after"),
    }


def _unrecoverable_why(classified: object) -> tuple[str, str | None]:
    if not isinstance(classified, dict):
        return skips.NOT_RECOVERED, skips.kind(None)
    reason_word = classified.get("reason")
    if reason_word == errors.CUT_OFF_REASON:
        return skips.INTERRUPTED_APP_RESUMES, None
    if reason_word in history.STOP_REFUSALS:
        return reason_word, None
    category = classified.get("category")
    return skips.NOT_RECOVERED, skips.kind(category if category is not None else reason_word)


def evaluate_error_step(
    conversation_id: str,
    step: dict,
    parsed: dict,
    summary: dict | None,
    classify: Callable[..., dict],
    *,
    latest_turn_step_index: int | None = None,
    allow_subagent: bool = False,
) -> tuple[dict | None, tuple[str, str | None] | None, dict]:
    """Decide whether one error step is brought by `latest_failures`, or why it is not.

    Returns `(record, why, meta)` where `record` is the exact failure dict when brought,
    `why` is `(reason, kind)` when refused (or `None` when brought), and `meta` holds
    scalar turn fields (`valid`, `turn_id`, `step_index`, `completed_at`, `identity_at`, `later`, `category`).
    """
    err_index = step.get("step_index")
    valid_idx = _is_int(err_index) and err_index >= 0
    turn_id = step_turn_id(conversation_id, err_index) if valid_idx else None

    if classify is errors.classify_error:
        if not valid_idx:
            return None, None, {"valid": False}
        user_index = step.get("user_step_index")
        valid_user = _is_int(user_index) and 0 <= user_index < err_index
        users = (
            [
                turn
                for turn in parsed["user_inputs"]
                if _is_int(turn.get("step_index")) and turn["step_index"] == user_index
            ]
            if valid_user
            else []
        )
        user_ts = users[0].get("created_at_epoch") if len(users) == 1 else None
        has_valid_ts = user_ts is not None and math.isfinite(user_ts)
        completed_at = stop_time(step, user_ts) if has_valid_ts else None

        later_db = _is_int(latest_turn_step_index) and latest_turn_step_index > err_index
        later_tx = (
            (parsed["last_step_index"] is not None and parsed["last_step_index"] > err_index)
            or any(_is_int(turn.get("step_index")) and turn["step_index"] > err_index for turn in parsed["turns"])
        )
        later_summary = (
            summary is not None
            and _is_int(summary.get("last_user_input_step_index"))
            and summary["last_user_input_step_index"] > err_index
        )
        later = later_db or later_tx or later_summary

        def _meta(cat: str | None, unknown_code: str | None = None) -> dict:
            return {
                "valid": True,
                "turn_id": turn_id,
                "step_index": err_index,
                "completed_at": completed_at,
                "identity_at": user_ts if has_valid_ts else None,
                "later": later,
                "category": cat,
                "unknown_code": unknown_code,
            }

        def _probe_category() -> str | None:
            probed = errors.classify_error(step, conversation_model=parsed["conversation_model"])
            return probed.get("category") if isinstance(probed, dict) else None

        if later:
            return None, (skips.NEWER_TURN, None), _meta(_probe_category())
        if summary is None:
            return None, (skips.UNKNOWN_CONVERSATION, None), _meta(_probe_category())
        if not allow_subagent and _is_subagent(summary):
            return None, (skips.OTHER_KIND, "subagent"), _meta(_probe_category())
        if summary.get("killed") or summary.get("cut_off"):
            return None, (skips.INTERRUPTED_APP_RESUMES, None), _meta(_probe_category())
        if summary.get("status") not in history.IDLE_STATUSES:
            return None, (skips.CONVERSATION_NOT_IDLE, None), _meta(_probe_category())
        refusal = history.stop_refusal(summary)
        if refusal is not None:
            return None, (refusal, None), _meta(_probe_category())
        summary_user_agrees = valid_user and history.names_user_step(
            summary.get("last_user_input_step_index"), user_index)
        if (not parsed["exists"] or not parsed["complete"] or not summary_user_agrees or not has_valid_ts
                or _of_replaced_turns(step, parsed, user_ts)):
            return None, (skips.PROJECTION_STALE, None), _meta(_probe_category())

        conv_model = parsed["conversation_model"]
        conv_pool = parsed["conversation_pool"]
        payload_entry = {**step, "created_at_epoch": completed_at, "summary_cut_off": False, "summary_refusal": None}
        classified = classify(payload_entry, conversation_model=conv_model, blocked_model=True)
        category = classified.get("category") if isinstance(classified, dict) else None
        raw_code = classified.get("unknown_code") if isinstance(classified, dict) and category == failures.UNKNOWN else None
        unknown_code = raw_code if isinstance(raw_code, str) and failures.TAG_SHAPE.fullmatch(raw_code) else None
        if not isinstance(classified, dict) or not classified.get("recoverable"):
            return None, _unrecoverable_why(classified), _meta(category, unknown_code)
        # Desktop transcripts omit `model` on USER_INPUT rows; on first-turn, UI model-switch, or cross-pool
        # Orchestrator stops, the error step's own concrete model is authoritative for both pool and model.
        blocked_model = classified.pop("blocked_model", None)
        if isinstance(blocked_model, str) and blocked_model.strip():
            model_pool = pool_for_model(blocked_model)
            if model_pool in KNOWN_POOLS:
                conv_model = blocked_model.strip()
                conv_pool = model_pool
                classified = {**classified, "conversation_model": conv_model, "conversation_pool": conv_pool}
        started_at = _started_at(parsed, err_index, user_ts)
        record = _build_record(
            conversation_id, turn_id, err_index, started_at, completed_at, user_ts,
            conv_model, conv_pool, classified,
        )
        return record, None, _meta(category)

    # Custom classifier mode (transcript ERROR_MESSAGE rows).
    completed_at = step.get("created_at_epoch")
    has_valid_ts = completed_at is not None and math.isfinite(completed_at)
    later = _is_int(err_index) and (
        any(_is_int(turn.get("step_index")) and turn["step_index"] > err_index for turn in parsed["turns"])
        or any(_is_int(err.get("step_index")) and err["step_index"] > err_index for err in parsed["errors"])
    )
    conv_model = step.get("model") or parsed["conversation_model"]

    def _custom_meta(cat: str | None, unknown_code: str | None = None) -> dict:
        return {
            "valid": valid_idx,
            "turn_id": turn_id,
            "step_index": err_index,
            "completed_at": completed_at if has_valid_ts else None,
            "identity_at": completed_at if has_valid_ts else None,
            "later": later,
            "category": cat,
            "unknown_code": unknown_code,
        }

    if not parsed["exists"]:
        return None, (skips.PROJECTION_STALE, None), _custom_meta(None)
    if later:
        return None, (skips.NEWER_TURN, None), _custom_meta(None)
    if summary is not None and not allow_subagent and _is_subagent(summary):
        return None, (skips.OTHER_KIND, "subagent"), _custom_meta(None)
    if summary is not None and summary.get("killed"):
        return None, (skips.INTERRUPTED_APP_RESUMES, None), _custom_meta(None)
    classified = classify(step, conversation_model=conv_model)
    category = classified.get("category") if isinstance(classified, dict) else None
    raw_code = classified.get("unknown_code") if isinstance(classified, dict) and category == failures.UNKNOWN else None
    unknown_code = raw_code if isinstance(raw_code, str) and failures.TAG_SHAPE.fullmatch(raw_code) else None
    if not isinstance(classified, dict) or not classified.get("recoverable"):
        return None, _unrecoverable_why(classified), _custom_meta(category, unknown_code)
    conv_pool = pool_for_model(conv_model) if conv_model else parsed["conversation_pool"]
    started_at = _started_at(parsed, err_index, completed_at)
    record = _build_record(
        conversation_id, turn_id, err_index, started_at, completed_at, completed_at,
        conv_model, conv_pool, classified,
    )
    return record, None, _custom_meta(category)


def _summary_stamp(summary: dict) -> tuple:
    return (
        summary.get("parent_conversation_id"),
        summary.get("nesting_depth"),
        summary.get("status"),
        summary.get("step_count"),
        summary.get("last_user_input_step_index"),
        summary.get("not_fully_idle"),
        summary.get("killed"),
        summary.get("cut_off"),
        summary.get("summary_not_fully_idle"),
        summary.get("termination_reason"),
        summary.get("background_task_count"),
        summary.get("last_modified_time"),
        summary.get("last_user_input_time"),
    )


def _file_stamp(path: Path) -> tuple[int, int, int, int] | None:
    safe = paths.assert_safe_read_path(path)
    try:
        st = safe.stat()
        return st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns
    except OSError:
        return None


def _conversation_stamp(home: Path, conversation_id: str, summary: dict) -> tuple:
    db_path = paths.conversation_db(home, conversation_id)
    return (
        _summary_stamp(summary),
        _file_stamp(db_path),
        _file_stamp(db_path.with_name(db_path.name + "-wal")),
        _file_stamp(paths.transcript_full_path(home, conversation_id)),
    )


def _store_cache(cache: dict, key: str, value: tuple) -> None:
    if key in cache:
        cache[key] = value
        return
    if len(cache) >= MAX_CACHE:
        cache.pop(next(iter(cache)))
    cache[key] = value


def _latest_non_error_turn(conversation_id: str, parsed: dict) -> dict | None:
    if not parsed["exists"]:
        return None
    turns = [
        turn
        for turn in parsed["turns"]
        if _is_int(turn.get("step_index")) and turn["step_index"] >= 0
    ]
    if not turns:
        return None
    last = max(turns, key=lambda turn: turn["step_index"])
    when = last.get("created_at_epoch")
    return {
        "turn_id": step_turn_id(conversation_id, last["step_index"]),
        "status": _map_turn_status(last.get("status")),
        "completed_at": when if when is not None and math.isfinite(when) else None,
    }


def _inspect_conversation(
    source,
    conversation_id: str,
    summary: dict,
    classify: Callable[..., dict],
    is_default: bool,
    cache: dict,
    *,
    need_non_error: bool,
    known,
) -> dict | None:
    """Return cached or freshly inspected window-independent turn facts, or None when skipped cleanly."""
    stamp = _conversation_stamp(source.home, conversation_id, summary)
    cached = cache.get(conversation_id)
    if cached is not None and cached[0] == stamp and cached[1] is classify:
        entry = cached[2]
        if entry["too_large"]:
            raise transcript.TranscriptTooLarge("Transcript larger than the read cap")
        if not need_non_error or entry["checked_non_error"]:
            return entry

    if is_default:
        steps, latest_idx = history.read_error_steps_with_latest(source.home, conversation_id)
        if not steps and not need_non_error:
            entry = {"errors": (), "latest_turn": None, "checked_non_error": False, "too_large": False}
            _store_cache(cache, conversation_id, (stamp, classify, entry))
            return entry
        if (
            steps
            and not need_non_error
            and known
            and all(
                _is_int(s.get("step_index"))
                and s["step_index"] >= 0
                and step_turn_id(conversation_id, s["step_index"]) in known
                and _is_int(latest_idx)
                and latest_idx > s["step_index"]
                for s in steps
            )
        ):
            # Every error step here is both superseded (never counted in `seen`) and already known.
            return {"errors": (), "latest_turn": None, "checked_non_error": False, "too_large": False}
        try:
            parsed = source.read_conversation(conversation_id)
        except transcript.TranscriptTooLarge:
            entry = {"errors": (), "latest_turn": None, "checked_non_error": True, "too_large": True}
            _store_cache(cache, conversation_id, (stamp, classify, entry))
            raise
        error_items = []
        for step in steps:
            _, why, meta = evaluate_error_step(
                conversation_id, step, parsed, summary, classify,
                latest_turn_step_index=latest_idx, allow_subagent=False,
            )
            if meta["valid"]:
                error_items.append({
                    "turn_id": meta["turn_id"],
                    "completed_at": meta["completed_at"],
                    "later": meta["later"],
                    "category": meta["category"],
                    "unknown_code": meta.get("unknown_code"),
                    "why": why,
                })
        latest_turn = _latest_non_error_turn(conversation_id, parsed)
        entry = {
            "errors": tuple(error_items),
            "latest_turn": latest_turn,
            "checked_non_error": True,
            "too_large": False,
        }
        _store_cache(cache, conversation_id, (stamp, classify, entry))
        return entry

    # Custom classifier mode.
    try:
        parsed = source.read_conversation(conversation_id)
    except transcript.TranscriptTooLarge:
        entry = {"errors": (), "latest_turn": None, "checked_non_error": True, "too_large": True}
        _store_cache(cache, conversation_id, (stamp, classify, entry))
        raise
    ordered = sorted(
        parsed["errors"],
        key=lambda item: item["step_index"] if _is_int(item.get("step_index")) else -1,
        reverse=True,
    )
    error_items = []
    for step in ordered:
        _, why, meta = evaluate_error_step(
            conversation_id, step, parsed, summary, classify, allow_subagent=False,
        )
        if meta["valid"]:
            error_items.append({
                "turn_id": meta["turn_id"],
                "completed_at": meta["completed_at"],
                "later": meta["later"],
                "category": meta["category"],
                "unknown_code": meta.get("unknown_code"),
                "why": why,
            })
    latest_turn = _latest_non_error_turn(conversation_id, parsed)
    entry = {
        "errors": tuple(error_items),
        "latest_turn": latest_turn,
        "checked_non_error": True,
        "too_large": False,
    }
    _store_cache(cache, conversation_id, (stamp, classify, entry))
    return entry


def _modified_epoch(row: dict) -> float | None:
    value = transcript._parse_iso_epoch(row.get("last_modified_time"))
    return value if value is not None and math.isfinite(value) else None


def passed_over(
    source,
    since: float,
    before: float,
    *,
    every_status: bool = False,
    known=frozenset(),
    newest=None,
    deadline=None,
) -> dict:
    """What `latest_failures` does not bring, and why, for Antigravity Desktop conversations.

    Returns `{"seen": int, "passed": list[dict], "more": int, "unchecked": int}`.
    When `every_status` is False (the watcher's tick), `"passed"` lists only failed turns
    that `latest_failures` would not bring (each with its closed reason name) whose turn id
    is not in `known`. When `every_status` is True (Diagnostics), `"passed"` lists each
    recent conversation's latest turn (`reason` is None where brought or not failed).
    """
    if not domain_errors.epoch(since) or not domain_errors.epoch(before):
        raise domain_errors.SourceError("Invalid detection start timestamp")

    summaries = source.conversations(include_subagents=True)
    recent = []
    for row in summaries:
        modified = _modified_epoch(row)
        if modified is None or modified >= before:
            recent.append((modified, row))
    if newest is not None:
        limit = max(0, int(newest))
        recent.sort(key=lambda item: item[0] or 0, reverse=True)
        more = max(0, len(recent) - limit)
        selected = recent[:limit]
    else:
        more = 0
        selected = recent

    classify = source._effective_classifier(None)
    is_default = classify is errors.classify_error
    cache = source._passed_cache
    seen, found, unchecked = 0, [], 0

    for _, summary in selected:
        if deadline is not None and time.monotonic() > deadline:
            unchecked += 1
            continue
        conv_id = summary["conversation_id"]
        try:
            inspected = _inspect_conversation(
                source, conv_id, summary, classify, is_default, cache,
                need_non_error=every_status, known=known,
            )
        except (OSError, sqlite3.Error, ValueError, RuntimeError, transcript.TranscriptTooLarge):
            unchecked += 1
            continue
        if inspected is None:
            continue

        has_latest_error = False
        for item in inspected["errors"]:
            later = item["later"]
            if not later:
                has_latest_error = True
            when = item["completed_at"]
            valid_when = domain_errors.epoch(when)
            if valid_when and when < before:
                continue
            inside = valid_when and when >= since
            if inside and not later:
                seen += 1
            if every_status and later:
                continue
            turn_id = item["turn_id"]
            if turn_id in known:
                continue
            if later:
                why = (skips.NEWER_TURN, None)
            elif valid_when and not inside:
                why = (skips.BEFORE_WINDOW, None)
            else:
                why = item["why"]
            if why is None and not every_status:
                continue
            found.append({
                "thread_id": conv_id,
                "turn_id": turn_id,
                "turns_id": None,
                "status": "failed",
                "category": item["category"],
                "completed_at": when if valid_when else None,
                "reason": why[0] if why else None,
                "kind": why[1] if why else None,
            })

        if every_status and not has_latest_error:
            latest_turn = inspected["latest_turn"]
            if latest_turn is not None:
                when = latest_turn["completed_at"]
                valid_when = domain_errors.epoch(when)
                if (not valid_when or when >= before) and latest_turn["turn_id"] not in known:
                    found.append({
                        "thread_id": conv_id,
                        "turn_id": latest_turn["turn_id"],
                        "turns_id": None,
                        "status": latest_turn["status"],
                        "category": None,
                        "completed_at": when if valid_when else None,
                        "reason": None,
                        "kind": None,
                    })

    return {"seen": seen, "passed": found, "more": more, "unchecked": unchecked}


def unknown_errors(source, since: float) -> list[dict]:
    """Latest-turn unknown error codes (passing failures.TAG_SHAPE) recorded since `since` across desktop turns."""
    if not domain_errors.epoch(since):
        return []
    summaries = source.conversations(include_subagents=False)
    classify = source._effective_classifier(None)
    is_default = classify is errors.classify_error
    cache = source._passed_cache
    found = []
    for summary in summaries:
        if summary.get("killed"):
            continue
        modified = _modified_epoch(summary)
        if modified is not None and modified < since:
            continue
        conv_id = summary["conversation_id"]
        try:
            inspected = _inspect_conversation(
                source, conv_id, summary, classify, is_default, cache,
                need_non_error=False, known=frozenset(),
            )
        except (OSError, sqlite3.Error, ValueError, RuntimeError, transcript.TranscriptTooLarge):
            continue
        if inspected is None:
            continue
        for item in inspected["errors"]:
            if item["later"]:
                continue
            code = item.get("unknown_code")
            when = item["completed_at"]
            if (isinstance(code, str) and failures.TAG_SHAPE.fullmatch(code)
                    and domain_errors.epoch(when) and when >= since):
                found.append({"completed_at": when, "code": code})
    return found
