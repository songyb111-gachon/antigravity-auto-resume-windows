"""A live quota reading per pool, from `agy usage --json` (Check 9, `agy` 1.5.30).

Codex Auto Resume v0.6.26 sent a continuation only when a live usage reading said the pool had quota left, and an
unreadable reading sent nothing (owner's decision 2026-12-13, "코덱스 쪽과 같은 방법"). Antigravity's reading is `agy
usage --json`: hidden, it exits 0 in about 7 s with strict UTF-8 JSON, starts no conversation and no turn, and works
with the Desktop closed. `language_server agentapi` has no quota command, and the language server's own quota RPC sits
on the hub's CSRF-protected port, which the product never uses.

`agy` checks for updates at most once per 15 minutes, in a child pair whose grandchild opens a terminal window for a
few seconds, so a reading runs it where it can start no other program (win/childless.py). And `agy` runs rarely: a reading, good or failed, is kept
for CACHE_SECONDS, and it is taken only when the engine asks for usage, which it does only for a record at its usage
gate or for a person's Retry now or Rescan (engine/freshness.py). It is taken on a background thread (QuotaReader),
so the watcher's tick never waits for it.

No text of the reading leaves this module: callers get, per pool, available, reset_at and the buckets' numbers.
"""
from __future__ import annotations

from datetime import datetime
import json
import math
import os
from pathlib import Path
import re
import subprocess
import threading
import time
from typing import Callable

from .. import config
from ..domain.errors import AdapterError
from ..win import childless
from .pools import KNOWN_POOLS, POOL_CLAUDE_GPT, POOL_GEMINI

AGY_TIMEOUT = 30
CACHE_SECONDS = 300
# How long a reading older than CACHE_SECONDS is still used while its refresh runs. More than the engine's
# conservative poll (900 s, engine/options.py): a read that starts a refresh answers unknown, the engine then looks
# again after that poll, and the reading the refresh took must still be usable then, or every look starts a new
# refresh and answers unknown again - a record that never sends.
STALE_SECONDS = 1200
# Check 9 measured about 2.2 KB. Anything far larger is not the reading.
MAX_OUTPUT = 256 * 1024
# How long a killed child's pipes are waited for: a grandchild holding them must not hold the watcher.
_KILL_WAIT = 5
# Closed window words this version reads from `agy usage --json` (Check 9).
KNOWN_WINDOWS = ("5h", "weekly")

READ = "live_reading"
REFRESHING = "agy_reading_pending"
AGY_MISSING, AGY_FAILED, AGY_TIMEOUT_REASON, UNREADABLE, POOL_ABSENT, NO_BINDING_BUCKET = (
    "agy_missing", "agy_failed", "agy_timeout", "agy_output_unreadable", "pool_absent", "no_binding_bucket")

# Bucket ids carry the pool (Check 9): `gemini-weekly`, `gemini-5h`; `3p-weekly`, `3p-5h`.
_BUCKET_PREFIXES = (("gemini-", POOL_GEMINI), ("3p-", POOL_CLAUDE_GPT))
# RFC 3339 in UTC or with an offset; the fraction is cut to microseconds, which datetime keeps.
_RFC3339 = re.compile(r"([0-9]{4}-[0-9]{2}-[0-9]{2})[Tt]([0-9]{2}:[0-9]{2}:[0-9]{2})(?:\.([0-9]{1,9}))?"
                      r"([Zz]|[+-][0-9]{2}:[0-9]{2})")


class QuotaUnavailable(Exception):
    """The reading could not be taken: its reason names why, never with the program's output."""

    def __init__(self, reason: str):
        super().__init__(reason)
        self.reason = reason


def agy_path(environ: dict | None = None, *, named: Path | str | None = None) -> Path | None:
    """`agy.exe` where it is installed, without running it, or None.

    A path named for one command (`--agy-exe`) wins alone, then the product's own variable, alone too (tests point it at
    a path that does not exist, so nothing finds the real one). Otherwise its official default
    `%LOCALAPPDATA%\\agy\\bin\\agy.exe` (A-M8), then PATH's absolute folders - never the current folder. `agy` updates
    itself in place, so no hash is pinned.
    """
    environ = os.environ if environ is None else environ
    explicit = named or environ.get(config.ENV_AGY_EXE)
    if explicit:
        path = Path(explicit)
        return path if path.is_absolute() and path.is_file() else None
    candidates = []
    local = environ.get("LOCALAPPDATA")
    if local and Path(local).is_absolute():
        candidates.append(Path(local) / "agy" / "bin" / "agy.exe")
    for folder in (environ.get("PATH") or "").split(os.pathsep):
        folder = folder.strip().strip('"')
        if folder and Path(folder).is_absolute():
            candidates.append(Path(folder) / "agy.exe")
    for candidate in candidates:
        try:
            if candidate.is_file():
                return candidate
        except OSError:
            continue
    return None


def run_agy(path: Path, cwd: Path | None = None, *, timeout: float = AGY_TIMEOUT) -> bytes:
    """Run `agy usage --json` hidden and return its stdout, or raise QuotaUnavailable.

    No console window (CREATE_NO_WINDOW), no input (stdin is the null device), no shell, and no program started by it
    in turn (win/childless.py). On timeout only this child is killed, by its own handle.
    """
    try:
        child = subprocess.Popen([str(path), "usage", "--json"], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                 stderr=subprocess.DEVNULL, cwd=None if cwd is None else str(cwd), shell=False,
                                 creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0) | childless.CREATE_SUSPENDED)
    except (OSError, ValueError):
        raise QuotaUnavailable(AGY_FAILED) from None
    try:
        childless.let_run(child)
    except (AdapterError, OSError):
        child.kill()
        child.communicate()
        raise QuotaUnavailable(AGY_FAILED) from None
    try:
        out, _ = child.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        child.kill()
        try:
            child.communicate(timeout=_KILL_WAIT)
        except (subprocess.TimeoutExpired, OSError, ValueError):
            pass
        raise QuotaUnavailable(AGY_TIMEOUT_REASON) from None
    if child.returncode != 0:
        raise QuotaUnavailable(AGY_FAILED)
    return out or b""


def _epoch(value: object) -> float | None:
    match = _RFC3339.fullmatch(value) if isinstance(value, str) else None
    if match is None:
        return None
    day, clock, fraction, offset = match.groups()
    text = f"{day}T{clock}" + (f".{fraction[:6].ljust(6, '0')}" if fraction else "")
    text += "+00:00" if offset in ("Z", "z") else offset
    try:
        return datetime.fromisoformat(text).timestamp()
    except (ValueError, OverflowError, OSError):
        return None


def _number(value: object) -> float | None:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return None
    value = float(value)
    return value if math.isfinite(value) and value >= 0 else None


def _bucket_pool(bucket_id: str, group_name: object) -> str | None:
    for prefix, pool in _BUCKET_PREFIXES:
        if bucket_id.startswith(prefix):
            return pool
    # A group named like "Claude and GPT models" whose bucket ids changed still names its pool.
    name = group_name.casefold() if isinstance(group_name, str) else ""
    return POOL_CLAUDE_GPT if "claude" in name or "gpt" in name else None


def _bucket(raw: dict) -> dict:
    disabled = raw.get("disabled", False)
    if not isinstance(disabled, bool):
        raise ValueError("Invalid quota bucket")
    # QuotaSummaryBucket: 4 remaining_fraction or 5 remaining_amount, a oneof; proto3 JSON omits whichever is unset.
    is_fraction = "remaining_fraction" in raw
    remaining = (_number(raw["remaining_fraction"]) if is_fraction
                 else _number(raw["remaining_amount"]) if "remaining_amount" in raw else None)
    reset = raw.get("reset_time")
    reset_at = None if reset is None else _epoch(reset)
    if not disabled and (remaining is None or (reset is not None and reset_at is None)):
        raise ValueError("Unreadable quota bucket")
    window = raw.get("window")
    return {"id": raw["id"], "window": window if window in KNOWN_WINDOWS else None, "disabled": disabled,
            "remaining": remaining, "fraction": is_fraction, "reset_at": reset_at}


def _pool_reading(buckets: list[dict]) -> dict:
    """Available only when every bucket that binds now (not `disabled`) has quota left. When any is at 0, not until
    the latest of their resets: every exhausted window must have reset first."""
    binding = [bucket for bucket in buckets if not bucket["disabled"]]
    if not binding:
        return {"available": None, "reset_at": None, "buckets": buckets, "reason": NO_BINDING_BUCKET}
    empty = [bucket for bucket in binding if bucket["remaining"] <= 0]
    if not empty:
        return {"available": True, "reset_at": None, "buckets": buckets, "reason": READ}
    resets = [bucket["reset_at"] for bucket in empty]
    return {"available": False, "reset_at": None if None in resets else max(resets), "buckets": buckets,
            "reason": READ}


def complete_pool(reading, pool) -> bool:
    """Advanced sends require a live positive reading of both windows in the sending pool."""
    entry = reading.get(pool) if isinstance(reading, dict) and pool in KNOWN_POOLS else None
    if not isinstance(entry, dict) or entry.get("available") is not True:
        return False
    binding = [bucket for bucket in entry.get("buckets", ()) if bucket.get("disabled") is False]
    return ({bucket.get("window") for bucket in binding} >= set(KNOWN_WINDOWS)
            and all(type(bucket.get("remaining")) in (float, int) and bucket["remaining"] > 0 for bucket in binding))


def unread(reason: str) -> dict:
    """Every pool unknown, for `reason`."""
    return {pool: {"available": None, "reset_at": None, "buckets": [], "reason": reason} for pool in KNOWN_POOLS}


def parse_usage(raw: bytes) -> dict:
    """Per-pool readings `{pool: {available, reset_at, buckets, reason}}` from `agy usage --json`'s stdout.

    Output that is not the measured shape gives every pool None; a pool the output does not name gives that pool None.
    """
    try:
        if not isinstance(raw, bytes) or len(raw) > MAX_OUTPUT:
            raise ValueError("Unexpected output size")
        data = json.loads(raw.decode("utf-8"))
        if not isinstance(data, dict) or data.get("status", "SUCCESS") != "SUCCESS":
            raise ValueError("Not a successful reading")
        groups = data["command"]["data"]["groups"]
        if not isinstance(groups, list):
            raise ValueError("Invalid quota groups")
        found = {pool: [] for pool in KNOWN_POOLS}
        for group in groups:
            if not isinstance(group, dict) or not isinstance(group.get("buckets"), list):
                raise ValueError("Invalid quota group")
            for raw_bucket in group["buckets"]:
                if not isinstance(raw_bucket, dict) or not isinstance(raw_bucket.get("id"), str):
                    raise ValueError("Invalid quota bucket")
                pool = _bucket_pool(raw_bucket["id"], group.get("name"))
                # A bucket of neither pool binds nothing here, whatever its shape.
                if pool is not None:
                    found[pool].append(_bucket(raw_bucket))
    except (ValueError, TypeError, KeyError, RecursionError):
        return unread(UNREADABLE)
    return {pool: _pool_reading(buckets) if buckets else unread(POOL_ABSENT)[pool]
            for pool, buckets in found.items()}


def _start_daemon(job: Callable[[], None]) -> None:
    threading.Thread(target=job, name="agy-usage", daemon=True).start()


class QuotaReader:
    """One cached `agy usage --json` reading, refreshed in the background so a read never waits for `agy` (about 7 s,
    more than the watcher's tick may take).

    A reading younger than CACHE_SECONDS is returned as it is. An older one, or none, starts one refresh unless one
    already runs - so two `agy` never run at once - and the read returns what it has meanwhile: the last reading while
    it is younger than STALE_SECONDS, otherwise every pool unknown (REFRESHING), which sends nothing. The refresh
    stores its reading, good or failed, when it ends.
    """

    def __init__(
        self,
        *,
        cwd: Path | str | None = None,
        runner: Callable[[Path, Path | None], bytes] = run_agy,
        locate: Callable[[], Path | None] = agy_path,
        clock: Callable[[], float] = time.monotonic,
        cache_seconds: float = CACHE_SECONDS,
        stale_seconds: float = STALE_SECONDS,
        spawn: Callable[[Callable[[], None]], None] = _start_daemon,
    ):
        self.cwd = None if cwd is None else Path(cwd)
        self._runner, self._locate, self._clock, self._spawn = runner, locate, clock, spawn
        self._seconds, self._stale = cache_seconds, stale_seconds
        self._lock = threading.Lock()
        self._cached: tuple[float, dict] | None = None
        self._running = False

    def _take(self) -> dict:
        path = self._locate()
        if path is None:
            return unread(AGY_MISSING)
        # Its log names the working folder as the workspace (Check 9): run it from the product's own folder.
        cwd = self.cwd if self.cwd is not None and self.cwd.is_dir() else path.parent
        try:
            return parse_usage(self._runner(path, cwd))
        except QuotaUnavailable as failed:
            return unread(failed.reason)
        except Exception:
            return unread(AGY_FAILED)

    def _refresh(self) -> None:
        taken_at = self._clock()
        reading = unread(AGY_FAILED)
        try:
            reading = self._take()
        finally:
            with self._lock:
                self._cached = (taken_at, reading)
                self._running = False

    def read(self, longest: float | None = None) -> dict:
        """The reading as it stands now, never waiting for `agy` (see the class). One older than `longest` seconds,
        where that is given, starts a refresh too, however young the cache holds it to be."""
        with self._lock:
            now = self._clock()
            age = None if self._cached is None else now - self._cached[0]
            # A clock set back ends a reading too.
            if age is not None and 0 <= age < self._seconds and (longest is None or age <= longest):
                return self._cached[1]
            current = self._cached[1] if age is not None and 0 <= age < self._stale else unread(REFRESHING)
            start, self._running = not self._running, True
        if start:
            try:
                self._spawn(self._refresh)
            except Exception:
                with self._lock:
                    self._running = False
        return current

    def newest(self) -> tuple[float, dict] | None:
        """The reading held now and its age, or None where there is none. Starts nothing."""
        with self._lock:
            age = None if self._cached is None else self._clock() - self._cached[0]
            return (age, self._cached[1]) if age is not None and 0 <= age < self._stale else None

    def snapshot(self, longest: float | None = None) -> tuple[float | None, dict]:
        """Read once (`read`) and return its age, keeping the reading and its timestamp paired."""
        reading = self.read(longest)
        with self._lock:
            if self._cached is None or self._cached[1] is not reading:
                return None, reading
            age = self._clock() - self._cached[0]
            return (age if 0 <= age < self._stale else None), reading

    def age(self) -> float | None:
        """How many seconds ago the reading `read` would return now was taken, or None where there is none."""
        with self._lock:
            age = None if self._cached is None else self._clock() - self._cached[0]
        return age if age is not None and 0 <= age < self._stale else None

    def refreshing(self) -> bool:
        """Whether a refresh is running now."""
        with self._lock:
            return self._running

    def forget(self) -> None:
        """Drop the cached reading, so the next read starts a new one."""
        with self._lock:
            self._cached = None
