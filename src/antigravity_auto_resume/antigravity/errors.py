"""Classify the quota stop measured by Check 4 on Desktop 2.38.0."""
from __future__ import annotations

from datetime import datetime
import json
import math
import re

from .. import failures
from .pools import POOL_UNKNOWN, pool_for_model
from .wire import MAX_DEPTH, Message, decode

AWAITS_MEASUREMENTS = ("A-M2",)
_TRANSIENT_CODES = frozenset((408, 500, 502, 503, 504))
_RESET_TIME = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}[Tt][0-9]{2}:[0-9]{2}:[0-9]{2}"
                         r"(?:\.[0-9]+)?(?:[Zz]|\+00:00)")
_RESET_DELAY = re.compile(r"(?:([0-9]+)h)?(?:([0-9]+)m)?(?:([0-9]+(?:\.[0-9]+)?)s)?")
_RESOURCE_EXHAUSTED = "RESOURCE_EXHAUSTED"
_ERROR_INFO = "google.rpc.ErrorInfo"
_RETRY_INFO = "google.rpc.RetryInfo"


def _unique_object(pairs: list[tuple[str, object]]) -> dict:
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Duplicate JSON field")
        result[key] = value
    return result


def _check_json_depth(value: object, depth: int) -> None:
    if isinstance(value, (dict, list)):
        if depth > MAX_DEPTH:
            raise ValueError("Too many nested JSON details")
        items = value.values() if isinstance(value, dict) else value
        for item in items:
            _check_json_depth(item, depth + 1)


def _json_error_info(raw: bytes, depth: int) -> list[dict]:
    details = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique_object)
    _check_json_depth(details, depth)
    entries = details if isinstance(details, list) else [details]
    found = []
    for entry in entries:
        if not isinstance(entry, dict):
            raise ValueError("Invalid JSON error detail")
        kind = entry.get("@type", "")
        if not isinstance(kind, str):
            raise ValueError("Invalid JSON detail type")
        if kind.rsplit("/", 1)[-1] == _ERROR_INFO or (not kind and "reason" in entry):
            found.append(entry)
    return found


def _protobuf_error_info(detail: Message) -> dict | None:
    first = detail.text(1)
    if not first:
        raise ValueError("Missing protobuf detail type or reason")
    kind = first.rsplit("/", 1)[-1]
    if kind == _RETRY_INFO or ("/" in first and kind != _ERROR_INFO):
        return None
    if kind == _ERROR_INFO:
        detail = detail.child(detail.one(2, bytes))
    reason = detail.text(1)
    if reason is None or not re.fullmatch(r"[A-Z][A-Z0-9_]*", reason):
        raise ValueError("Invalid ErrorInfo reason")
    metadata = {}
    for raw in detail.fields.get(3, ()):
        item = detail.child(raw)
        key, value = item.text(1), item.text(2)
        if key is None or value is None or key in metadata:
            raise ValueError("Invalid ErrorInfo metadata")
        metadata[key] = value
    return {"reason": reason, "metadata": metadata}


def _detail(error: Message) -> dict:
    found = []
    for raw in error.fields.get(10, ()):
        if isinstance(raw, bytes) and raw.lstrip().startswith((b"{", b"[")):
            found.extend(_json_error_info(raw, error.depth + 1))
        else:
            info = _protobuf_error_info(error.child(raw))
            if info is not None:
                found.append(info)
    if len(found) > 1:
        raise ValueError("Ambiguous ErrorInfo details")
    return found[0] if found else {}


def _stop_time(reset_at: float, value: object) -> float | None:
    # Check 4 measured the delay relative to the error. Use it to order stops
    # across conversations, whose step indices and user turn times are unrelated.
    match = _RESET_DELAY.fullmatch(value) if isinstance(value, str) and value else None
    if match is None:
        return None
    hours, minutes, seconds = (float(part or 0) for part in match.groups())
    delay = hours * 3600 + minutes * 60 + seconds
    return reset_at - delay if math.isfinite(delay) else None


def _classify_payload(payload: object, step: object) -> tuple[float | None, str, str, float | None]:
    def refuse(reason: str) -> tuple[None, str, str, None]:
        return None, POOL_UNKNOWN, reason, None

    envelope = decode(payload)
    if envelope is None:
        return refuse("damaged_payload")
    try:
        error = envelope.child(envelope.one(24, bytes))
        code = error.one(7, int)
        if code in _TRANSIENT_CODES:
            return refuse("transient_error")
        if code != 429:
            return refuse("error_code_mismatch")
        statuses = [status for field in (2, 9) if (status := error.text(field)) is not None]
        if not statuses or not all(
            status == _RESOURCE_EXHAUSTED or status.startswith(_RESOURCE_EXHAUSTED + " (code 429):")
            for status in statuses
        ):
            return refuse("error_status_mismatch")
        trajectory, separator, index = (error.text(6) or "").rpartition("-")
        if type(step) is not int or step < 0 or not trajectory or not separator or index != str(step):
            return refuse("error_id_step_mismatch")
        detail = _detail(error)
        if detail.get("reason") != "QUOTA_EXHAUSTED":
            return refuse("unknown_error_reason")
        metadata = detail.get("metadata", {})
        if not isinstance(metadata, dict):
            return refuse("damaged_payload")
        reset = metadata.get("quotaResetTimeStamp")
        if reset is None or reset == "":
            return refuse("missing_reset_time")
        if not isinstance(reset, str) or not _RESET_TIME.fullmatch(reset):
            return refuse("invalid_reset_time")
        try:
            reset_at = datetime.fromisoformat(reset.upper()).timestamp()
        except (ValueError, OverflowError, OSError):
            return refuse("invalid_reset_time")
    except (ValueError, RecursionError):
        return refuse("damaged_payload")
    return (reset_at, pool_for_model(metadata.get("model")), "quota_exhausted",
            _stop_time(reset_at, metadata.get("quotaResetDelay")))


def classify_error(entry: dict | None, *, conversation_model: str | None = None) -> dict:
    """Classify one type-17 step and expose only its scheduling facts."""
    result = {
        "recoverable": False,
        "category": None,
        "conversation_model": conversation_model,
        "conversation_pool": pool_for_model(conversation_model),
        "blocked_pool": POOL_UNKNOWN,
        "reason": "unmeasured:A-M2",
        "awaits": AWAITS_MEASUREMENTS,
    }
    if isinstance(entry, dict) and "step_payload" in entry:
        reset_at, blocked_pool, reason, stopped_at = _classify_payload(entry["step_payload"], entry.get("step_index"))
        result.update(reason=reason, awaits=())
        if reset_at is not None:
            result.update(recoverable=True, category=failures.USAGE_LIMIT, blocked_pool=blocked_pool,
                          reset_at=reset_at, stopped_at=stopped_at, limit_type="unknown", uncertain=False)
    return result
