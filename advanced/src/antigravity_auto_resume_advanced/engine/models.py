# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Cached listing of `agy models` for pool_switch (at most ten minutes old).

Never runs when pool_switch is off or has no model picked. Uses core's hidden childless
`quota.run_agy(..., command=("models",))` so no console window or child process escapes.
"""
from __future__ import annotations

from pathlib import Path
import threading
import time

from antigravity_auto_resume import failures, l10n, notify
from antigravity_auto_resume.antigravity import quota
from antigravity_auto_resume.domain import pools, states

from .. import statement
from ..vocabulary import WordingKey

# A listing is trusted for at most ten minutes (ADVANCED-INTERACTIONS.md section 5).
CACHE_SECONDS = 600
DEFAULT_MIN_PERCENT = 10
MIN_PERCENT_CHOICES = (5, 10, 15, 20, 25, 30)
MIN_PERCENT_RANGE = (1, 95)
RETURN_BACK = 1
RETURN_STAY = 2
RETURN_CHOICES = (RETURN_BACK, RETURN_STAY)
LIMIT_ORDER_CHOICES = (1, 2, 3, 4, 5, 6)
DEFAULT_LIMIT_ORDER = 1
CODES = (
    "switched",
    "returned",
    "wrong_model",
    "no_model_picked",
    "model_not_listed",
    "listing_unavailable",
    "listing_stale",
    "wrong_pool_prefix",
    "reading_unavailable",
    "reading_before_stop",
    "below_threshold",
    "both_pools_spent",
    "relay_unsupported",
    "user_picked_other",
    "guard_recheck_failed",
)
# A listing that could not be read is not asked for again at every look: each try holds the watcher's pass for seconds.
RETRY_SECONDS = 300


def parse_models(raw: bytes) -> dict[str, str] | None:
    """`agy models`' answer as {id: the name Antigravity shows}, the ids of the two quota pools alone; None where none can
    be read. A line is an id, a tab and the name (agy 1.6.4, 2026-12-25)."""
    if not isinstance(raw, bytes) or not raw or len(raw) > quota.MAX_OUTPUT:
        return None
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        return None
    found = {}
    for line in text.splitlines():
        model, _tab, name = line.partition("\t")
        model = model.strip()
        if pools.model_prefix_pool(model) in pools.KNOWN_POOLS:
            found.setdefault(model, " ".join(name.split())[:80] or model)
    return found or None


def _default_run_models(exe: Path, cwd: Path | None) -> bytes:
    return quota.run_agy(exe, cwd, command=("models",))


class ModelLister:
    """Caches `agy models` output for CACHE_SECONDS; never spawns on `fresh()`."""
    __slots__ = ("cwd", "_runner", "_locate", "_clock", "_cache_seconds", "_lock", "_cached", "_failed_at")

    def __init__(
        self,
        *,
        cwd: Path | str | None = None,
        runner=_default_run_models,
        locate=quota.agy_path,
        clock=time.time,
        cache_seconds: float = CACHE_SECONDS,
    ):
        self.cwd = None if cwd is None else Path(cwd)
        self._runner = runner
        self._locate = locate
        self._clock = clock
        self._cache_seconds = cache_seconds
        self._lock = threading.Lock()
        self._cached: tuple[float, dict[str, str]] | None = None
        self._failed_at: float | None = None

    def fresh(self, now: float | None = None) -> tuple[str, dict[str, str] | None]:
        """Return `("ok", models)` if the cached listing is still within CACHE_SECONDS, else a closed reason."""
        at = self._clock() if now is None else now
        with self._lock:
            cached = self._cached
        if cached is None:
            return "listing_unavailable", None
        taken_at, models = cached
        if at < taken_at - 1 or at - taken_at > self._cache_seconds:
            return "listing_stale", None
        return "ok", models

    def list_models(self, now: float | None = None, *, refresh: bool = True) -> tuple[str, dict[str, str] | None]:
        """Return a fresh listing, refreshing via `agy models` only when stale/absent and `refresh` is True."""
        at = self._clock() if now is None else now
        status, models = self.fresh(at)
        if status == "ok" or not refresh:
            return status, models
        if self._failed_at is not None and 0 <= at - self._failed_at < RETRY_SECONDS:
            return status, None
        try:
            exe = self._locate()
        except Exception:
            exe = None
        if exe is None:
            self._failed_at = at
            return status, None
        workdir = self.cwd if self.cwd is not None and self.cwd.is_dir() else exe.parent
        try:
            raw = self._runner(exe, workdir)
            parsed = parse_models(raw)
        except Exception:
            parsed = None
        if parsed is None:
            self._failed_at = at
            return status, None
        with self._lock:
            self._cached = (at, parsed)
        self._failed_at = None
        return "ok", parsed

    def name(self, model: str) -> str:
        """The name Antigravity shows for `model`, from the last listing, or its id."""
        with self._lock:
            cached = self._cached
        return model if cached is None else cached[1].get(model, model)


def direction_for_pool(from_pool: str) -> tuple[WordingKey | None, str | None]:
    """Return `(wording_key, target_pool)` for a stop in `from_pool`, or `(None, None)`."""
    if from_pool == pools.POOL_GEMINI:
        return WordingKey.POOL_SWITCH_TO_CLAUDE, pools.POOL_CLAUDE_GPT
    if from_pool == pools.POOL_CLAUDE_GPT:
        return WordingKey.POOL_SWITCH_TO_GEMINI, pools.POOL_GEMINI
    return None, None


def reading_problem(reading, reading_at, stop_at, target_pool: str, min_percent: int, now: float) -> str | None:
    """Return a closed stand-aside code when `reading` cannot authorize `target_pool`, or None if ready."""
    if reading_at is None or not isinstance(reading, dict):
        if isinstance(reading, dict):
            entry = reading.get(target_pool)
            if isinstance(entry, dict) and entry.get("reason") == pools.READING_PENDING:
                return pools.READING_PENDING
        return "reading_unavailable"
    if now - reading_at > pools.READING_SECONDS or now < reading_at - 1:
        return "reading_unavailable"
    if type(stop_at) in (int, float) and reading_at < stop_at:
        return "reading_before_stop"
    if pools.pool_room(reading, target_pool, min_percent):
        return None
    entry = reading.get(target_pool)
    if not isinstance(entry, dict):
        return "reading_unavailable"
    if entry.get("available") is False:
        return "both_pools_spent"
    if entry.get("available") is True:
        return "below_threshold"
    if entry.get("reason") == pools.READING_PENDING:
        return pools.READING_PENDING
    return "reading_unavailable"


def earlier_reset_for(view, now: float, wordings: dict | None) -> float | None:
    """Return the earliest pool B reset time for waiting usage-limit records when both pools are spent."""
    if not isinstance(wordings, dict) or not wordings:
        return None
    read = getattr(view, "live_quota", None)
    found = None
    if callable(read):
        found = read(refresh=False)
    reading = found[1] if isinstance(found, tuple) and len(found) == 2 and isinstance(found[1], dict) else None
    if reading is None:
        return None
    resets = []
    for row in view.records_in(states.WAITING):
        if row.get("category") != failures.USAGE_LIMIT:
            continue
        key, target_pool = direction_for_pool(row.get("blocked_pool") or "")
        raw = wordings.get(str(key)) if key is not None else None
        if not isinstance(raw, str) or not raw.strip() or target_pool not in pools.KNOWN_POOLS:
            continue
        entry = reading.get(target_pool)
        reset_at = entry.get("reset_at") if isinstance(entry, dict) else None
        if (isinstance(entry, dict) and entry.get("available") is False
                and type(reset_at) in (int, float) and reset_at > now):
            resets.append(float(reset_at))
    return min(resets) if resets else None


def _notice_content(title_key: str, body_key: str, *, page: str, **values) -> dict:
    locale = l10n.current()
    title = statement.CATALOGS.text(title_key, locale) or title_key
    body = statement.CATALOGS.text(body_key, locale) or body_key
    for name, value in values.items():
        title = title.replace("{" + name + "}", str(value))
        body = body.replace("{" + name + "}", str(value))
    return notify._content(title, body, more=[(l10n.message("toast_button_open"), notify.open_uri(page))])


def switched_notice(interruption_id: str, model: str) -> dict:
    return {
        "key": "model_switched:" + interruption_id,
        "kind": "model_switched",
        "content": _notice_content("notice.pool_switched.title", "notice.pool_switched.body",
                                   page="history", model=model),
    }


def mismatch_notice(interruption_id: str, expected: str, actual: str) -> dict:
    return {
        "key": "model_mismatch:" + interruption_id,
        "kind": "model_mismatch",
        "content": _notice_content("notice.pool_mismatch.title", "notice.pool_mismatch.body",
                                   page="advanced", expected=expected, actual=actual),
    }


class TripErrand:
    """Tick errand returned when transcript verification detects the wrong answer model."""
    __slots__ = ("reason",)

    def __init__(self, reason):
        self.reason = reason

    def run(self, guard):
        return {"trip": self.reason}
