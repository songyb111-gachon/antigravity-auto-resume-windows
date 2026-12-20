"""Antigravity 2.0 data paths (measured A-M1 desktop layout) and B11 never-read secret guard."""
from __future__ import annotations

import hashlib
import os
from pathlib import Path

from ..config import LEGACY_PROFILE_DIRS

ENV_ANTIGRAVITY_HOME = "ANTIGRAVITY_HOME"

_FORBIDDEN_EXACT_NAMES = frozenset({
    "app_storage.json",
    "cookies",
    "local state",
    "network",
    "local storage",
    "session storage",
    "indexeddb",
})
_FORBIDDEN_COMPONENT_WORDS = ("auth", "oauth", "cookie", "cred", "csrf")
_SECRET_SUBSTRINGS = ("to" + "ken", "sec" + "ret", "pass" + "word", "api_" + "key", "apikey")


def default_home(env: dict[str, str] | None = None) -> Path:
    """Return the Antigravity data folder without touching the real profile unless unoverridden."""
    source = os.environ if env is None else env
    configured = source.get(ENV_ANTIGRAVITY_HOME)
    if configured:
        return Path(configured).expanduser()
    user_root = source.get("USERPROFILE") or source.get("HOME")
    if user_root:
        return Path(user_root).expanduser() / ".gemini" / "antigravity"
    return Path.home() / ".gemini" / "antigravity"


def resolve_home(home: Path | None = None) -> Path | None:
    """Resolve a local data home before giving it to the watcher or to a reader."""
    try:
        candidate = default_home() if home is None else Path(home)
        if not _local_desktop_path(candidate):
            return None
        candidate = candidate.resolve()
        return candidate if _local_desktop_path(candidate) else None
    except (OSError, ValueError, RuntimeError):
        return None


def _local_desktop_path(candidate: Path) -> bool:
    return (candidate.is_absolute() and not candidate.drive.startswith(("\\", "//"))
            and not is_forbidden_secret_path(candidate))


def plugins_root(env: dict[str, str] | None = None) -> Path:
    """Return the measured plugin directory beside the Antigravity data home (A-M11)."""
    return default_home(env).parent / "config" / "plugins"


def record_home_key(home: Path) -> str:
    """A separate namespace keeps old records out of the Desktop engine's work.

    The key is of the folder, not of how it was spelled: a reader handed the home as written (an 8.3
    short name, as TEMP often is, or a junction) and a watcher handed it resolved must agree, or every
    record looks foreign to the reader and loses its name. realpath expands what exists and leaves the
    rest as written, so a key made of an already resolved path does not change."""
    try:
        canonical = os.path.realpath(home)
    except (OSError, ValueError):
        canonical = os.fspath(home)
    return hashlib.sha256(b"antigravity-desktop\0" + os.fsencode(os.path.normcase(canonical))).hexdigest()


def summaries_db(home: Path) -> Path:
    """Path to the desktop conversation summary index database (A-M1)."""
    return Path(home) / "conversation_summaries.db"


def conversation_db(home: Path, conversation_id: str) -> Path:
    """Path to one conversation's WAL SQLite database (A-M1)."""
    return Path(home) / "conversations" / f"{conversation_id}.db"


def presence_lock(home: Path, conversation_id: str) -> Path:
    """Path to the 0-byte presence lock file held while a conversation is active (A-M1)."""
    return Path(home) / "presence" / f"{conversation_id}.lock"


def transcript_full_path(home: Path, conversation_id: str) -> Path:
    """Path to the untruncated per-conversation transcript JSONL (A-M1)."""
    return Path(home) / "brain" / conversation_id / ".system_generated" / "logs" / "transcript_full.jsonl"


def transcript_path(home: Path, conversation_id: str) -> Path:
    """Path to the compact per-conversation transcript JSONL (may truncate rows; see A-M1)."""
    return Path(home) / "brain" / conversation_id / ".system_generated" / "logs" / "transcript.jsonl"


def agentapi_bat(home: Path) -> Path:
    """Path to the desktop-provisioned agentapi sidecar wrapper (A-M1)."""
    return Path(home) / "bin" / "agentapi.bat"


def _named_parts(parts: list[str], above: bool) -> list[str]:
    """The parts of a path whose words can name a secret: those inside Antigravity's data folder, or the path's own last
    name where it shows no such folder. The folders above are the person's: an account called Gauthier or a folder
    called "tokens" says nothing about a file below it (until v0.1.2 such a PC's conversations were never read)."""
    if ".gemini" in parts:
        return parts[len(parts) - parts[::-1].index(".gemini"):]
    return [] if above else parts[-1:]


def is_forbidden_secret_path(path: Path, *, above: bool = False) -> bool:
    """Return True if `path` matches B11 never-read Antigravity secret/session stores. `above`: the path may be a folder
    above Antigravity's data, whose name is the person's."""
    parts = [part.lower() for part in Path(path).parts]
    if not parts:
        return False
    name = parts[-1]
    if name in _FORBIDDEN_EXACT_NAMES:
        return True
    if any(part in _FORBIDDEN_EXACT_NAMES or part in LEGACY_PROFILE_DIRS for part in parts):
        return True
    if len(parts) >= 2 and parts[-2] == "daemon" and name.startswith("hub_") and name.endswith(".json"):
        return True
    for part in _named_parts(parts, above):
        if any(word in part for word in _FORBIDDEN_COMPONENT_WORDS):
            return True
        if any(word in part for word in _SECRET_SUBSTRINGS):
            return True
    return False


def assert_safe_read_path(path: Path, *, above: bool = False) -> Path:
    """Raise PermissionError if `path` is covered by the B11 never-read guard."""
    target = Path(path)
    if is_forbidden_secret_path(target, above=above):
        raise PermissionError("Refusing to open forbidden Antigravity credential or browser store path")
    return target
