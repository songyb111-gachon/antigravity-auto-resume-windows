"""Safe adapter errors and the scalar failure records supplied by history adapters."""
from __future__ import annotations

from .. import failures
from . import ids, pools, states
from .vocabulary import TurnStatus


class AdapterError(RuntimeError):
    """Contains only a static reason code; never raw CLI/protocol output."""


class SourceError(RuntimeError):
    """Safe diagnostic: never include database contents or underlying errors."""


class HistoryNotYet(SourceError):
    """A fresh home has no history to read until it saves its first conversation."""


KNOWN_STATUSES = frozenset(TurnStatus) - {"other"}
RECOVERABLE = frozenset(category for category in failures.CATEGORIES if failures.is_recoverable(category))


def epoch(value) -> bool:
    return states.epoch(value, *states.EPOCH_HISTORY, exact=True, finite=False)


def normalize(row) -> dict | None:
    """Normalize just the required scalar fields, discarding raw error text."""
    if not isinstance(row, dict):
        return None
    tid, turn = row.get("thread_id"), row.get("turn_id")
    status = row.get("status")
    ordinal = row.get("ordinal")
    if (not ids.is_uuid(tid) or not ids.is_uuid(turn)
            or not isinstance(status, str) or status not in KNOWN_STATUSES
            or type(ordinal) is not int or ordinal < 0):
        return None
    started, completed = row.get("started_at"), row.get("completed_at")
    if not epoch(started) or (completed is not None and not epoch(completed)):
        return None
    if completed is not None and completed < started:
        return None
    category = row.get("category")
    if not isinstance(category, str) or category not in failures.CATEGORIES:
        category = None
    wait = failures.wait_seconds(row.get("retry_after"))
    identity = row.get("identity_at")
    if identity is not None and not epoch(identity):
        return None
    found = {"thread_id": tid, "turn_id": turn, "status": status,
             "started_at": started, "completed_at": completed,
             "ordinal": ordinal, "category": category}
    if wait is not None and category in failures.TRANSIENT:
        found["retry_after"] = wait
    if identity is not None:
        found["identity_at"] = identity
    for key in ("conversation_pool", "blocked_pool"):
        pool = row.get(key)
        if isinstance(pool, str) and pool and pool in pools.STORED_POOLS:
            found[key] = pool
    return found


def identify(failure, home_key="") -> ids.InterruptionId:
    """The interruption id of a failure: of its `identity_at` where the source gives one, else of `completed_at`.
    Antigravity's stops are known by the time of the person's message, which never changes and which every record
    of 0.1.0-beta was made from; when the turn stopped is `completed_at` alone (antigravity/passed.stop_time)."""
    when = failure.get("identity_at")
    return ids.interruption_id(failure["thread_id"], failure["turn_id"],
                               failure["completed_at"] if when is None else when, failure["ordinal"], home_key=home_key)


def needing(row, kinds):
    """A completed failure in one of the given categories, with the id of that interruption."""
    normalized = normalize(row)
    if (normalized is None or normalized["status"] != "failed"
            or normalized["category"] not in kinds or normalized["completed_at"] is None):
        return None
    normalized["interruption_id"] = identify(normalized)
    return normalized


def detect(row) -> dict | None:
    """Unknown and terminal failures never become recovery records."""
    return needing(row, RECOVERABLE)


def admissible(row) -> dict | None:
    """A failed turn of a kind the standard edition never recovers alone and the edition's plug may
    take up (failures.ADMISSIBLE, domain/plug.py P17), as `detect` has a failure, or None. Registered
    only once the plug took it up, and checked again with this, never `detect`, before it is sent."""
    return needing(row, failures.ADMISSIBLE)
