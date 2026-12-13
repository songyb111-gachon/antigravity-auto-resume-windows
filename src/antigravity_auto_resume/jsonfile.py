"""A JSON file written whole or not at all, and a path told apart without writing it down.

Both were the Codex Compatibility Registry's (compat/files.py) until the Antigravity port took the registry out of
the standard edition; the watcher's self-check still writes through `write_json_atomic` (runtime/loop.py, through
the `compatio` name it has always used), and the advanced edition's own checks use both.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import tempfile


def write_json_atomic(path: Path, value, prefix: str) -> None:
    """temp + fsync + os.replace, the settings file's pattern: a reader sees the old file or
    the new one, never half of one, and a planted link at a predictable name is never
    followed. Raises OSError; the caller decides what a failed write costs."""
    target = Path(path)
    target.parent.mkdir(parents=True, exist_ok=True)
    descriptor, temporary = tempfile.mkstemp(dir=str(target.parent), prefix=prefix,
                                             suffix=".json.tmp")
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8") as stream:
            json.dump(value, stream, ensure_ascii=False, separators=(",", ":"), sort_keys=True, allow_nan=False)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, target)
    except BaseException:
        try:
            os.unlink(temporary)
        except OSError:
            pass
        raise


def path_digest(path):
    """SHA-256 of the resolved, case-folded path: enough to tell which file a record describes
    without writing the path - which holds the Windows user name - anywhere."""
    try:
        resolved = os.path.normcase(str(Path(path).resolve()))
    except (OSError, TypeError, ValueError, RuntimeError):
        return None
    return hashlib.sha256(resolved.encode("utf-8")).hexdigest()
