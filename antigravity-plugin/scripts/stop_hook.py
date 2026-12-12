"""Discard the Stop event's input and record a wake hint."""
from __future__ import annotations

import os
import sys
from pathlib import Path

MAX_STDIN_BYTES = 1024 * 1024


def main(source: str, home: str) -> int:
    if sys.stdin is not None:
        try:
            sys.stdin.buffer.read(MAX_STDIN_BYTES)
        except OSError:
            pass

    # The installed runtime is isolated. The installer supplies its own source tree.
    sys.path.insert(0, source)
    from antigravity_auto_resume.config import ENV_HOME
    from antigravity_auto_resume.antigravity.relay import record_stop

    record_stop(Path(os.environ.get(ENV_HOME) or home))
    if sys.stdout is not None:
        sys.stdout.write('{"decision":"stop"}')
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
