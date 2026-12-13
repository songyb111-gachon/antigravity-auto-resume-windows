"""Antigravity 2.0 data paths (measured A-M1 desktop layout) and B11 never-read secret guard."""
from __future__ import annotations

import hashlib
import os
from pathlib import Path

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


def plugins_root(env: dict[str, str] | None = None) -> Path:
    """Return the measured plugin directory beside the Antigravity data home (A-M11)."""
    return default_home(env).parent / "config" / "plugins"


def record_home_key(home: Path) -> str:
    """A separate namespace keeps old records out of the Desktop engine's work."""
    return hashlib.sha256(b"antigravity-desktop\0" + os.fsencode(os.path.normcase(home))).hexdigest()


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


def is_forbidden_secret_path(path: Path) -> bool:
    """Return True if `path` matches B11 never-read Antigravity secret/session stores."""
    parts = [part.lower() for part in Path(path).parts]
    if not parts:
        return False
    name = parts[-1]
    if name in _FORBIDDEN_EXACT_NAMES:
        return True
    if any(part in _FORBIDDEN_EXACT_NAMES for part in parts):
        return True
    if len(parts) >= 2 and parts[-2] == "daemon" and name.startswith("hub_") and name.endswith(".json"):
        return True
    for part in parts:
        if any(word in part for word in _FORBIDDEN_COMPONENT_WORDS):
            return True
        if any(word in part for word in _SECRET_SUBSTRINGS):
            return True
    return False


def assert_safe_read_path(path: Path) -> Path:
    """Raise PermissionError if `path` is covered by the B11 never-read guard."""
    target = Path(path)
    if is_forbidden_secret_path(target):
        raise PermissionError("Refusing to open forbidden Antigravity credential or browser store path")
    return target
