"""The name the watcher's self-check has always written its file through.

Until the Antigravity port this was the front of the Codex Compatibility Registry's files, checks and views, which
left the standard edition with Codex. `runtime/loop.py` still writes its self-check through
`compatio.write_json_atomic`, which is `jsonfile.write_json_atomic`.
"""
from __future__ import annotations

from .jsonfile import write_json_atomic  # noqa: F401

__all__ = ["write_json_atomic"]
