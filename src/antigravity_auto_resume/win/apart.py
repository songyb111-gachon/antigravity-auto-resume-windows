"""A watcher started so that nothing above it can take it down: the script in the middle, and the number it hands back.

Measured on Antigravity Desktop 2.38.0 (2026-12-15): when Antigravity quits it runs `taskkill` on the tree of its
language server, and everything below goes with it - the plugin's tool server, and any process that server started,
whether or not it had left the job it was started in. `taskkill /T` finds a process by its parent, so one whose
parent has already ended is in nobody's tree: it stayed, in the job and out of it.

So the tool server does not start the watcher itself. It runs this file, which starts the watcher, prints its
number and ends. Nothing else is different: the same pythonw.exe, the same launcher and the same arguments.

Run as a script it imports nothing of the product's: it is started with `-I`, beside an engine that may be another
version's.
"""
from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys

# startup.NO_REMOTE_DEBUG, kept here because this file runs alone (tests/test_start_apart.py holds the two together).
NO_REMOTE_DEBUG = ("-X", "disable-remote-debug")

SYNCHRONIZE = 0x00100000
WAIT_TIMEOUT = 258


class Started:
    """A process known by its number: what is asked of a Popen after a start, `pid` and `poll()`.

    The number 0 is a start whose outcome this process did not learn. It is never reported as ended: the watcher's
    own mutex says whether it runs (control.watcher.await_watcher)."""

    def __init__(self, pid: int):
        from .kernel import _kernel
        self.pid = pid
        self._kernel32 = _kernel()
        self._handle = self._kernel32.OpenProcess(SYNCHRONIZE, False, pid) if pid else None

    def poll(self):
        """None while it runs, 0 once it has ended. The code it ended with is not asked: no caller reads it."""
        if not self.pid:
            return None
        if not self._handle:
            return 0            # gone before it could be opened
        return None if self._kernel32.WaitForSingleObject(self._handle, 0) == WAIT_TIMEOUT else 0

    def __del__(self):
        handle, self._handle = getattr(self, "_handle", None), None
        if handle:
            self._kernel32.CloseHandle(handle)


def main(argv) -> int:
    """`<extra creation flags> <folder> <script> [argument ...]`: start it, print its number, end."""
    extra_flags, folder, script, rest = int(argv[0]), argv[1], argv[2], argv[3:]
    interpreter = Path(sys.executable).resolve().with_name("pythonw.exe")
    flags = 0
    if os.name == "nt":
        # A GUI program: Windows makes no console for it, so a detached one opens nothing (startup.python_launcher).
        flags = subprocess.DETACHED_PROCESS | subprocess.CREATE_NEW_PROCESS_GROUP | extra_flags
    try:
        process = subprocess.Popen([str(interpreter), *NO_REMOTE_DEBUG, script, *rest], cwd=folder, close_fds=True,
                                   creationflags=flags, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL)
    except OSError:
        return 1
    sys.stdout.write(str(process.pid))
    sys.stdout.flush()
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
