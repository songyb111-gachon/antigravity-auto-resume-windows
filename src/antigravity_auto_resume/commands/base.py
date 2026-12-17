"""What every command has: the error it refuses with, the App it is given, the state it opens.

`PROG` is the name the parser prints and the name the shortcut runs, and is written here once.
"""
from __future__ import annotations

import os
from pathlib import Path
import time

from .. import config
from ..app import App
from ..domain import ids
from ..openstate import open_state


PROG = "auto_resume"


class CliError(RuntimeError):
    pass


def canonical_thread_id(value: str) -> str:
    problem = ids.uuid_problem(value, as_text=True)
    if problem == ids.MALFORMED:
        raise CliError("thread id must be a canonical UUID (never --last or a name)")
    if problem is not None or str(value) != value:
        raise CliError("thread id must be lowercase canonical UUID text")
    return value


def _now() -> float:
    return time.time()


def _print(text: str = "") -> None:
    print(text)


# The setup window's request for progress lines (gui/InstallerFlow.cs, InstallerProgress.Variable), which install.ps1
# passes on to the setup step and the health check alone.
PROGRESS_LINES = "ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES"


def progress(step: str, done: int, total: int) -> None:
    """`progress: <step> <done>/<total>` - how much of an installer step is really done, for the setup window's bar,
    which reads the line and keeps it out of the log it shows. Only when the window asked for it: every other run
    prints exactly what it always did. Flushed, so the window has it while the step goes on, not when it ends."""
    if os.environ.get(PROGRESS_LINES) != "1" or total <= 0:
        return
    print("progress: %s %d/%d" % (step, max(0, min(done, total)), total), flush=True)


# v0.6.26 (the third audit's O4): the commands that look at the engine and the app without being the watcher. What they
# log goes into the watcher's log, and an unmarked "engine ... is verified" there read as the watcher finding its engine.
HEALTH_CHECKS = ("doctor", "status")


def log_mark(args) -> str:
    """What begins each log line a command other than the watcher writes: "(doctor, pid 4321) "; none for the rest."""
    command = getattr(args, "command", None)
    return "(%s, pid %d) " % (command, os.getpid()) if command in HEALTH_CHECKS else ""


def _named_agy(value: str | None) -> Path | None:
    """`--agy-exe` as a path, or a refusal: a file named for this command is never second-guessed, so one that is not
    there is said at once rather than another one found."""
    if not value:
        return None
    path = Path(value).expanduser().resolve()
    if not path.is_file():
        raise config.ConfigError("Configured agy.exe does not exist")
    return path


def _app(args) -> App:
    paths = config.Paths(args.home)
    # Made absolute here and checked as every home is (antigravity/paths.py resolve_home).
    home = os.path.abspath(os.path.expanduser(args.antigravity_home)) if args.antigravity_home else None
    return App(paths, desktop_home=home, agy_exe=_named_agy(args.agy_exe), console=not args.quiet,
               log_mark=log_mark(args))


def _open_state(app):
    """The state for a command that only switches things on or off, or cancels.

    While an older watcher still owns an unmigrated state, these keep working through
    the schema that watcher understands; nothing else does until it stops. So they do while an
    installation holds its lock: a notification's Cancel pressed during a pick, or the
    installer's own setup, works through that schema and upgrades nothing (openstate).
    """
    return open_state(app.paths.state_dir, legacy="always", hold_while_installing=True)
