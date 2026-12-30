"""Classify an Antigravity error step (type 17) by the codes the app itself uses.

Check 4 (Desktop 2.38.0) measured the quota stop. Check 7 read the app's own protobuf descriptors and the classifier
that picks its stop banner: step field 24 is `CortexStepErrorMessage`, whose field 3 is `CortexErrorDetails` and field
6 an `ErrorEffect`, and `error_code` (24.3.7) holds either an HTTP status or a gRPC code. Each kind below follows that
classifier's order, mapped onto the engine's categories (failures.py) as Codex's classifier filled them. A kind whose
shape those codes do not settle is `unknown`, which is never recovered.

No error text leaves this module: callers receive a category, a pool, a reset or a wait, and a reason name.
"""
from __future__ import annotations

from datetime import datetime
import json
import math
import re

from .. import failures
from ..domain.plug import FailureForm
from .history import STOP_REFUSALS
from .pools import POOL_UNKNOWN, pool_for_model
from .wire import MAX_DEPTH, Message, decode

AWAITS_MEASUREMENTS = ("A-M2",)
_RESET_TIME = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}[Tt][0-9]{2}:[0-9]{2}:[0-9]{2}"
                         r"(?:\.[0-9]+)?(?:[Zz]|\+00:00)")
_RESET_DELAY = re.compile(r"(?:([0-9]+)h)?(?:([0-9]+)m)?(?:([0-9]+(?:\.[0-9]+)?)s)?")
# google.rpc.RetryInfo.retryDelay in proto3 JSON: a Duration is always written in seconds.
_JSON_DURATION = re.compile(r"([0-9]{1,12})(?:\.([0-9]{1,9}))?s")
# E6: a turn cut off when Antigravity closed is resumed by the app itself (Check 8) and never sent into.
CUT_OFF_REASON = "interrupted_app_resumes"
_RESOURCE_EXHAUSTED = "RESOURCE_EXHAUSTED"
_ERROR_INFO = "google.rpc.ErrorInfo"
_RETRY_INFO = "google.rpc.RetryInfo"

# The step: gemini_coder.Step field 1 `type`, field 4 `status` (CortexStepStatus), field 24 `error_message`.
_ERROR_MESSAGE_STEP = 17
_STEP_DONE, _STEP_ERROR, _STEP_INTERRUPTED = 3, 7, 12
# CortexStepErrorMessage.effect (ErrorEffect). Unset, 0 or TERMINAL: the app has finished with the step. Each RETRY_*
# means the app goes on by itself, so a continuation from here could be the second; INLINE is shown, not a stop.
_FINISHED_EFFECTS = (0, 1)
_EFFECT_REASONS = {2: "effect_retry_feedback", 3: "effect_retry_silent", 4: "effect_retry_transient",
                   5: "effect_inline"}

# gRPC codes (1-16, Check 7 prefix table) and HTTP statuses (100-599) never overlap, so one number names one of them.
_GRPC_CANCELED = 1
_GRPC_INVALID_ARGUMENT, _GRPC_DEADLINE_EXCEEDED, _GRPC_NOT_FOUND, _GRPC_ALREADY_EXISTS = 3, 4, 5, 6
_GRPC_PERMISSION_DENIED, _GRPC_RESOURCE_EXHAUSTED, _GRPC_FAILED_PRECONDITION, _GRPC_ABORTED = 7, 8, 9, 10
_GRPC_OUT_OF_RANGE, _GRPC_UNIMPLEMENTED, _GRPC_INTERNAL, _GRPC_UNAVAILABLE = 11, 12, 13, 14
_GRPC_DATA_LOSS, _GRPC_UNAUTHENTICATED = 15, 16
_INVALID_CODES = frozenset({
    _GRPC_INVALID_ARGUMENT, _GRPC_FAILED_PRECONDITION, _GRPC_OUT_OF_RANGE, _GRPC_UNIMPLEMENTED, 400, 413, 422,
})
_NOT_FOUND_CODES = frozenset({_GRPC_NOT_FOUND, 404})
_TERMINAL_FAILURE_CODES = frozenset({_GRPC_ALREADY_EXISTS, _GRPC_ABORTED, _GRPC_DATA_LOSS})

# ErrorInfo reasons, from the Desktop's classifier and the names in its language server (Check 7). Money first, as the
# app checks prepaidBalanceExhausted first: a person must act, and a send could spend money.
_MONEY_REASONS = frozenset({
    "PREPAID_BALANCE_EXHAUSTED", "INSUFFICIENT_G1_CREDITS_BALANCE",
    "BILLING_ACCOUNT_SPEND_LIMIT_EXCEEDED", "PROJECT_SPEND_CAP_EXCEEDED", "USER_SPEND_CAP_EXCEEDED",
})
_PERMISSION_REASONS = frozenset({
    "VALIDATION_REQUIRED", "TOS_VIOLATION", "TOS_VIOLATION_CONTACT_SUPPORT", "WORKSPACE_TOS_VIOLATION_CONTACT_SUPPORT",
})
_PERMISSION_LINKS = ("appeal_url", "validation_url")
_INVALID_REASONS = frozenset({"MODEL_NOT_FOUND"})
_FAILURE_REASONS = frozenset({"NON_RETRYABLE_QUOTA_EXCEEDED", "TURN_BUDGET_EXCEEDED"})
_CAPACITY_REASONS = frozenset({"MODEL_CAPACITY_EXHAUSTED", "PREFILL_QUEUE_OVERLOADED"})
_QUOTA_EXHAUSTED = "QUOTA_EXHAUSTED"
_RATE_LIMIT_EXCEEDED = "RATE_LIMIT_EXCEEDED"


class _Refused(Exception):
    """A step the classifier will not place: its reason names the missing or contrary evidence."""

    def __init__(self, reason: str):
        super().__init__(reason)
        self.reason = reason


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


def _json_delay(value: object) -> float:
    match = _JSON_DURATION.fullmatch(value) if isinstance(value, str) else None
    if match is None:
        raise ValueError("Invalid RetryInfo delay")
    seconds, fraction = match.groups()
    return int(seconds) + (int(fraction.ljust(9, "0")) / 1e9 if fraction else 0.0)


def _json_details(raw: bytes, depth: int) -> tuple[list[dict], list[float]]:
    details = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique_object)
    _check_json_depth(details, depth)
    entries = details if isinstance(details, list) else [details]
    infos, delays = [], []
    for entry in entries:
        if not isinstance(entry, dict):
            raise ValueError("Invalid JSON error detail")
        kind = entry.get("@type", "")
        if not isinstance(kind, str):
            raise ValueError("Invalid JSON detail type")
        name = kind.rsplit("/", 1)[-1]
        if name == _ERROR_INFO or (not kind and "reason" in entry):
            infos.append(entry)
        elif name == _RETRY_INFO:
            delays.append(_json_delay(entry.get("retryDelay")))
    return infos, delays


def _protobuf_delay(retry_info: Message) -> float:
    # RetryInfo{1: Duration{1: seconds, 2: nanos}}. A negative int64 arrives as a huge varint and is refused.
    duration = retry_info.child(retry_info.one(1, bytes) or b"")
    seconds, nanos = duration.one(1, int) or 0, duration.one(2, int) or 0
    if seconds >= 1 << 63 or nanos > 999_999_999:
        raise ValueError("Invalid RetryInfo delay")
    return seconds + nanos / 1e9


def _protobuf_detail(detail: Message) -> tuple[str, object] | None:
    first = detail.text(1)
    if not first:
        raise ValueError("Missing protobuf detail type or reason")
    kind = first.rsplit("/", 1)[-1]
    if kind == _RETRY_INFO:
        return "delay", _protobuf_delay(detail.child(detail.one(2, bytes) or b""))
    if "/" in first and kind != _ERROR_INFO:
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
    return "info", {"reason": reason, "metadata": metadata}


def _details(error: Message) -> tuple[dict, float | None]:
    """The one ErrorInfo and the one RetryInfo delay in `rpc_error_details` (24.3.10), each or nothing."""
    infos, delays = [], []
    for raw in error.fields.get(10, ()):
        if isinstance(raw, bytes) and raw.lstrip().startswith((b"{", b"[")):
            found_infos, found_delays = _json_details(raw, error.depth + 1)
            infos.extend(found_infos)
            delays.extend(found_delays)
        else:
            found = _protobuf_detail(error.child(raw))
            if found is not None:
                (infos if found[0] == "info" else delays).append(found[1])
    if len(infos) > 1 or len(delays) > 1:
        raise ValueError("Ambiguous error details")
    info = infos[0] if infos else {}
    reason, metadata = info.get("reason"), info.get("metadata", {})
    if (reason is not None and not isinstance(reason, str)) or not isinstance(metadata, dict):
        raise ValueError("Invalid ErrorInfo")
    return info, delays[0] if delays else None


def _stop_time(reset_at: float, value: object) -> float | None:
    # Check 4 measured the delay relative to the error. Use it to order stops
    # across conversations, whose step indices and user turn times are unrelated.
    match = _RESET_DELAY.fullmatch(value) if isinstance(value, str) and value else None
    if match is None:
        return None
    hours, minutes, seconds = (float(part or 0) for part in match.groups())
    delay = hours * 3600 + minutes * 60 + seconds
    return reset_at - delay if math.isfinite(delay) else None


def _check_step(envelope: Message, column_status: object) -> None:
    """The app must have finished with the step: an ERROR_MESSAGE step, DONE or ERROR, never cut off."""
    step_type = envelope.one(1, int)
    if step_type is not None and step_type != _ERROR_MESSAGE_STEP:
        raise _Refused("step_type_mismatch")
    if column_status is not None and type(column_status) is not int:
        raise _Refused("damaged_payload")
    statuses = [status for status in (envelope.one(4, int), column_status) if status is not None]
    # A step cut off by a quit is resumed by the desktop itself at its next start (Check 8, Desktop 2.38.0), so a
    # continuation of ours would be the second: never sent into (E6).
    if _STEP_INTERRUPTED in statuses:
        raise _Refused(CUT_OFF_REASON)
    if any(status not in (_STEP_DONE, _STEP_ERROR) for status in statuses):
        raise _Refused("step_not_finished")


def _check_effect(error_message: Message) -> None:
    effect = error_message.one(6, int)
    if effect is not None and effect not in _FINISHED_EFFECTS:
        raise _Refused(_EFFECT_REASONS.get(effect, "effect_unknown"))


def _check_error_id(error: Message, step: object) -> None:
    trajectory, separator, index = (error.text(6) or "").rpartition("-")
    if type(step) is not int or step < 0 or not trajectory or not separator or index != str(step):
        raise _Refused("error_id_step_mismatch")


def _usage_limit(error: Message, metadata: dict) -> dict:
    """Check 4's measured stop: 429, RESOURCE_EXHAUSTED and QUOTA_EXHAUSTED with the reset written in it."""
    statuses = [status for field in (2, 9) if (status := error.text(field)) is not None]
    if not statuses or not all(
        status == _RESOURCE_EXHAUSTED or status.startswith(_RESOURCE_EXHAUSTED + " (code 429):")
        for status in statuses
    ):
        raise _Refused("error_status_mismatch")
    reset = metadata.get("quotaResetTimeStamp")
    if reset is None or reset == "":
        raise _Refused("missing_reset_time")
    if not isinstance(reset, str) or not _RESET_TIME.fullmatch(reset):
        raise _Refused("invalid_reset_time")
    try:
        reset_at = datetime.fromisoformat(reset.upper()).timestamp()
    except (ValueError, OverflowError, OSError):
        raise _Refused("invalid_reset_time") from None
    return {"category": failures.USAGE_LIMIT, "reason": "quota_exhausted",
            "blocked_pool": pool_for_model(metadata.get("model")), "blocked_model": metadata.get("model"),
            "reset_at": reset_at,
            "stopped_at": _stop_time(reset_at, metadata.get("quotaResetDelay")),
            "limit_type": "unknown", "uncertain": False}


def _kind(code: int | None, reason: str | None, metadata: dict) -> tuple[str, str]:
    """(category, reason) in the order of the Desktop's own classifier (Check 7), each never-recovered kind first."""
    if reason in _MONEY_REASONS:
        return "terminal_policy", "credits_or_spend"
    if reason in _PERMISSION_REASONS or any(metadata.get(key) for key in _PERMISSION_LINKS):
        return "terminal_permission", "verification_required"
    if code in (_GRPC_UNAUTHENTICATED, 401):
        return "terminal_auth", "unauthenticated"
    if code == _GRPC_PERMISSION_DENIED or (code == 403 and reason in _CAPACITY_REASONS):
        return "terminal_permission", "permission_denied"
    if reason in _INVALID_REASONS:
        return "terminal_invalid", "not_found"
    if reason in _FAILURE_REASONS:
        return "terminal_failure", "terminal_error"
    if code == 429 and reason == _QUOTA_EXHAUSTED:
        return failures.USAGE_LIMIT, "quota_exhausted"
    if reason in _CAPACITY_REASONS:
        return "server_5xx", "capacity_exhausted"
    if code in (429, _GRPC_RESOURCE_EXHAUSTED) and reason == _RATE_LIMIT_EXCEEDED:
        return "rate_limit_transient", "rate_limit_exceeded"
    if reason is not None:
        # Another quota name (MODEL_QUOTA_EXHAUSTED, a Workspace quota) or a reason no source names: the app's generic.
        return failures.UNKNOWN, "unknown_error_reason"
    if code is None:
        return failures.UNKNOWN, "missing_error_code"
    if code == _GRPC_CANCELED:
        return "terminal_user", "canceled"
    if code in _NOT_FOUND_CODES:
        return "terminal_invalid", "not_found"
    if code in _INVALID_CODES:
        return "terminal_invalid", "invalid_argument"
    if code in _TERMINAL_FAILURE_CODES:
        return "terminal_failure", "terminal_error"
    if code == _GRPC_RESOURCE_EXHAUSTED:
        return "rate_limit_transient", "resource_exhausted"
    if code in (_GRPC_INTERNAL, _GRPC_UNAVAILABLE) or 500 <= code <= 599:
        return "server_5xx", "server_error"
    if code == _GRPC_DEADLINE_EXCEEDED:
        return "timeout", "deadline_exceeded"
    if code == 429:
        # Neither the long-term quota nor the short rate limit: the app shows its generic banner.
        return failures.UNKNOWN, "quota_reason_missing"
    return failures.UNKNOWN, "unknown_error_code"


_REASON_SHAPE = re.compile(r"[A-Za-z][A-Za-z0-9_]{0,63}")


def _unknown_tag(code: int | None, reason: str | None) -> str | None:
    """Closed-shape tag passing failures.TAG_SHAPE for an unknown code or ErrorInfo reason, never free text."""
    if reason is not None:
        if not isinstance(reason, str) or not _REASON_SHAPE.fullmatch(reason):
            return None
        if failures.TAG_SHAPE.fullmatch(reason):
            return reason
        parts = [part for part in reason.split("_") if part]
        tag = "".join(part[:1].upper() + part[1:].lower() for part in parts)
        return tag if failures.TAG_SHAPE.fullmatch(tag) else None
    if type(code) is not int or code < 0 or code >= 10 ** 6:
        return None
    if 1 <= code <= 16:
        tag = f"GRPC{code}"
    elif 100 <= code <= 599:
        tag = f"HTTP{code}"
    else:
        tag = f"Code{code}"
    return tag if failures.TAG_SHAPE.fullmatch(tag) else None


def _classify_payload(entry: dict, conversation_pool: str) -> dict:
    envelope = decode(entry["step_payload"])
    if envelope is None:
        raise _Refused("damaged_payload")
    try:
        _check_step(envelope, entry.get("step_status"))
        error_message = envelope.child(envelope.one(24, bytes))
        _check_effect(error_message)
        error = error_message.child(error_message.one(3, bytes))
        _check_error_id(error, entry.get("step_index"))
        code = error.one(7, int)
        info, delay = _details(error)
        metadata = info.get("metadata", {})
        category, reason = _kind(code, info.get("reason"), metadata)
        if category == failures.USAGE_LIMIT:
            return _usage_limit(error, metadata)
    except (ValueError, RecursionError):
        raise _Refused("damaged_payload") from None
    found = {"category": category, "reason": reason}
    if category == failures.UNKNOWN and reason in ("unknown_error_reason", "unknown_error_code"):
        tag = _unknown_tag(code, info.get("reason"))
        if tag is not None:
            found["unknown_code"] = tag
    if category in failures.TRANSIENT:
        # The server's RetryInfo is the least the first wait may be (ladder.py), as Codex's Retry-After was. A wait
        # past what the engine keeps (a day) would be cut to the ladder's own: leave such a stop for a person.
        wait = math.ceil(delay) if delay else None
        if wait is not None and failures.wait_seconds(wait) is None:
            return {"category": failures.UNKNOWN, "reason": "retry_delay_beyond_a_day"}
        error_model = metadata.get("model")
        model_pool = pool_for_model(error_model)
        found.update(blocked_pool=model_pool if model_pool != POOL_UNKNOWN else conversation_pool,
                     blocked_model=error_model,
                     retry_after=wait, uncertain=False)
    return found


def classify_error(entry: dict | None, *, conversation_model: str | None = None, blocked_model=False) -> dict:
    """Classify one type-17 step and expose only its scheduling facts.

    `recoverable` is the category's own (failures.is_recoverable) once every guard passed. A refusal keeps
    `category` None and names its reason; a kind that is never recovered keeps its category and an unknown pool.
    `entry` is a history.read_error_steps row; the source sets `summary_cut_off` when the conversation's summary
    says its turn was killed or interrupted, and `summary_refusal` (history.stop_refusal) when it is not fully idle
    or its turn did not end in ERROR.
    """
    conversation_pool = pool_for_model(conversation_model)
    result = {
        "recoverable": False,
        "category": None,
        "conversation_model": conversation_model,
        "conversation_pool": conversation_pool,
        "blocked_pool": POOL_UNKNOWN,
        "reason": "unmeasured:A-M2",
        "awaits": AWAITS_MEASUREMENTS,
    }
    if not isinstance(entry, dict) or "step_payload" not in entry:
        return result
    result["awaits"] = ()
    try:
        if entry.get("summary_cut_off"):
            raise _Refused(CUT_OFF_REASON)
        refusal = entry.get("summary_refusal")
        if refusal is not None:
            # Check 8: the conversation is not fully idle, or its turn did not end in ERROR.
            raise _Refused(refusal if refusal in STOP_REFUSALS else "summary_refused")
        found = _classify_payload(entry, conversation_pool)
    except _Refused as refused:
        result["reason"] = refused.reason
        return result
    if not blocked_model:
        found.pop("blocked_model", None)
    result.update(found, recoverable=failures.is_recoverable(found["category"]))
    if not result["recoverable"]:
        result["blocked_pool"] = POOL_UNKNOWN
    return result


def error_shape(entry: dict | None, *, admission=False) -> dict:
    """Structured shape of one type-17 step ({code, status, form, has_message}), never raw error text."""
    absent = {"code": None, "status": None, "form": FailureForm.ABSENT, "has_message": False}
    if admission:
        absent.update(antigravity=True, capacity_reason=None)
    if not isinstance(entry, dict) or "step_payload" not in entry:
        return absent
    envelope = decode(entry.get("step_payload"))
    if envelope is None:
        return absent
    try:
        error_message = envelope.child(envelope.one(24, bytes))
        error = error_message.child(error_message.one(3, bytes))
        code = error.one(7, int)
        info, _ = _details(error)
        reason = info.get("reason")
        message = error.text(1)
    except (ValueError, RecursionError):
        return absent
    has_message = isinstance(message, str) and bool(message.strip())
    status = code if type(code) is int and 100 <= code <= 599 else None
    tag = _unknown_tag(code, reason)
    if tag is not None:
        form = FailureForm.TAGGED
    elif status is not None:
        form = FailureForm.STATUS_ONLY
    elif has_message:
        form = FailureForm.MESSAGE_ONLY
    else:
        form = FailureForm.ABSENT
    facts = {"code": tag, "status": status, "form": form, "has_message": has_message}
    if admission:
        facts.update(antigravity=True, capacity_reason=reason if reason in _CAPACITY_REASONS else None)
    return facts
