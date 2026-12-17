"""Whether the watcher runs, whether it starts at sign-in, starting it and asking it to stop.

A stop is a request and never a kill: the watcher finishes the tick it is in, because a tick
that is submitting a continuation must not be cut short - a watcher stopped mid-submission
cannot prove whether it sent.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import time

from .. import chosen_runtime, config, edition, homes, machine, managed, settings, startup, windows
from ..domain import usage as usage_rule
from ..domain.plug import DEFER, EXTRA, Surface
from ..domain.public import self_check
from ..domain.vocabulary import WatcherEnd
from ..store import TERMINAL, LegacyStore, Store, StoreError
from ..win import apart, ownprocess
from ..windows import AdapterError, Mutex, StopEvent
from .errors import ControlError



# How long to wait for a launched watcher to become visible, and how often to look.
#
# The watcher takes the single-instance mutex early in `App.run` - but early is still
# after a Python interpreter has started and imported the engine. Measured over five
# launches on a warm machine, the standard edition: 0.156 s to 0.297 s. The advanced edition's
# launcher imports the engine and asks the plug whether to supervise before its child imports it
# again: 12 to 20 seconds in all (v0.6.22 acceptance, launcher.log). The owner set 45 seconds on
# 2026-11-10, more than twice the slowest of those, for a cold disk or a scan of fresh files; setup
# waits this same constant (scripts/plugin_setup.py). The wait ends the moment the mutex is held or
# the process ends, so only a watcher alive and not yet seen takes the whole of it, and the interval
# is short so the ordinary case returns almost at once. This is longer than the window's long-lived
# pipe answers in (Dashboard.cs, 30 s): the window asks through its one-shot bridge (SettingsPage.cs).
WATCHER_START_TIMEOUT = 45.0
WATCHER_START_INTERVAL = 0.1
# v0.6.23: where the person chose another Python (a record in chosen_runtime's folder), the launcher first asks the
# edition's plug, on the bundled runtime, which Python to run the watcher under, and only then starts the child that takes
# the mutex - and gives that child its own WATCHER_START_TIMEOUT, counted from the child's start. That question took 41 and
# 48 s on the owner's PC on 2026-11-11, before children that came up (CHOSEN_ASK_SECONDS, the longest seen). So a start
# there is waited for, from its launch, by the question, the launcher's whole wait for its child, and the interpreters'
# starts before the launcher's clock begins (INTERPRETER_STARTS_SECONDS: 2.7 to 5.9 s each, measured offline 2026-11-12;
# two where a program on the chosen Python starts it and the launcher starts again under the bundled runtime, with room):
# 45 + 48 + 15 = 108 s (CHOSEN_START_TIMEOUT), within the window's one-shot call (SettingsApp.cs, 180 s) with an
# interpreter's start on top. Not the longer wait the advanced edition's restart of a choice has, which also covers the
# launcher's going on under the bundled runtime after a child that did not come up: that wait takes the choice back if it
# ends; this one only reports, and a watcher seen later is seen by the next look (plugin_setup.looked_again, the window's
# next status). With no record the launcher asks nothing first and the wait stays 45 s; a real failure is nearly always a
# process that ends, which ends the wait at once, whatever the bound.
CHOSEN_ASK_SECONDS = 48.0
INTERPRETER_STARTS_SECONDS = 15.0
CHOSEN_START_TIMEOUT = WATCHER_START_TIMEOUT + CHOSEN_ASK_SECONDS + INTERPRETER_STARTS_SECONDS
# How long to wait for a signalled watcher to let the single-instance mutex go, and how
# often to look. A stop is a request and never a kill: the watcher finishes the tick it is
# in first, and a tick that is submitting a continuation must not be cut short, because a
# watcher stopped mid-submission cannot prove whether it sent. Ten seconds is what
# `antigravity-auto-resume stop` has always waited, and "still finishing" is an ordinary answer
# here rather than a failure.
WATCHER_STOP_TIMEOUT = 10.0
WATCHER_STOP_INTERVAL = 0.25
# The start's refusal while an installation holds its lock: start_failed, since the start is what
# did not happen, with the reason and what to do in the sentence beside it.
INSTALLING = "could not start the watcher: an installation is in progress; start it once it has finished"


# A heartbeat older than this, from a watcher that holds the mutex, is not ticking.
TICK_STALE_SECONDS = 180.0
# Two readings of when Windows started, each the wall clock less the time since, that differ by no more
# than this are one start of Windows: the wall clock may be set right by a little between them.
BOOT_SLACK_SECONDS = 300.0


def how_it_ended(status, running, sign_in, booted_at):
    """How a watcher that is not running ended, and when: (WatcherEnd, time) or (None, None).

    Only of a watcher known not to run (`running` False). CLEAN and MEMORY_GUARD are what a watcher that
    stopped on purpose wrote, with when. UNEXPECTED is a heartbeat still saying RUNNING, from a watcher
    that ran in this sign-in of this start of Windows - `sign_in` and `booted_at` are this process's own
    (win/ownprocess.py) - at the last time it was seen alive. A watcher that ended with an earlier sign-in
    or an earlier start of Windows was ended with it, which is no surprise, and a heartbeat from before
    v0.6.11 says nothing of how it ended: for both, and whenever a reading is missing, (None, None) -
    "not running", as it always said. Never "unexpected" on a guess."""
    if running is not False or not isinstance(status, dict):
        return None, None
    mark = status.get("end_mark")
    if mark in (WatcherEnd.CLEAN, WatcherEnd.MEMORY_GUARD):
        return WatcherEnd(mark).value, status.get("ended_at")
    if mark != WatcherEnd.RUNNING:
        return None, None
    then, now = status.get("booted_at"), booted_at
    same = (isinstance(sign_in, str) and status.get("sign_in") == sign_in
            and isinstance(then, float) and isinstance(now, float) and abs(then - now) <= BOOT_SLACK_SECONDS)
    return (WatcherEnd.UNEXPECTED.value, status.get("last_tick_at")) if same else (None, None)


def start_timeout(home, wait=None) -> float:
    """How long a start of the watcher of the installation at `home` is waited for, from its launch: `wait` (by default
    WATCHER_START_TIMEOUT), and where a choice of Python is recorded, the launcher's question before its child and the
    interpreters' starts on top (CHOSEN_ASK_SECONDS, INTERPRETER_STARTS_SECONDS) - the launcher's own wait counts from
    its child's start, and so does this one. A record that cannot be looked at is no record."""
    wait = WATCHER_START_TIMEOUT if wait is None else wait
    try:
        recorded = (chosen_runtime.root(home) / chosen_runtime.RECORD).is_file()
    except (OSError, TypeError, ValueError):
        recorded = False
    return wait + CHOSEN_ASK_SECONDS + INTERPRETER_STARTS_SECONDS if recorded else wait


# How long the script in the middle has to start the watcher and end. It imports nothing of the product's; a cold
# interpreter behind an antivirus scan is what the rest of the time is for.
APART_TIMEOUT = 30.0


def _start_apart(interpreter, script, folder, extra_flags: int):
    """`script` (its path and its arguments) started on `interpreter` by a process that then ends (win/apart.py).

    OSError where Windows refused it. A middle process that could not be followed to its end may or may not have
    started it: that is the number 0, and the watcher's mutex answers instead."""
    import subprocess
    try:
        done = subprocess.run([str(interpreter), *startup.NO_REMOTE_DEBUG, "-I", str(apart.__file__), str(extra_flags),
                               str(folder), *script], cwd=str(folder), close_fds=True, timeout=APART_TIMEOUT,
                              creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0), stdin=subprocess.DEVNULL,
                              stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        return apart.Started(0)
    if done.returncode != 0:
        raise OSError("Windows refused to start it")
    number = done.stdout.strip()
    return apart.Started(int(number) if number.isdigit() else 0)


def await_watcher(probe, process, *, timeout=None, interval=None) -> dict:
    """Wait, briefly and by the clock, for a launched watcher to become real.

    `Popen` returning proves one thing: Windows created a process. It does not prove the
    watcher survived its imports, took the single-instance mutex, opened its state, or
    stayed alive - and `watcher_running()` is the only thing that can say so, because the
    mutex is what the rest of the product asks about too.

    Reporting the launch as a running watcher produced exactly the contradiction you
    would expect: "The watcher is running." followed immediately by a status saying it
    was not. So this waits for the authoritative answer instead of assuming it.

    Bounded, on `time.monotonic`, so that a clock change cannot cut the window short or
    extend it forever, and in several short probes rather than one long sleep: measured
    over five launches on a warm machine the watcher becomes visible in 0.16-0.30 s, so
    the common case returns almost at once, while a first start behind an antivirus scan
    of a cold interpreter is still reported correctly rather than as a failure.

    The probe takes the mutex for microseconds to test it. `App.run` retries a busy mutex
    once for that reason: a status check must never be able to convince a starting
    watcher that it lost a race to itself.

    `probe` is the authoritative `watcher_running`; `process` is the `Popen` handle, or
    None where the caller has no handle to watch.
    """
    timeout = WATCHER_START_TIMEOUT if timeout is None else timeout
    interval = WATCHER_START_INTERVAL if interval is None else interval
    deadline = time.monotonic() + timeout
    while True:
        if probe() is True:
            return {"confirmed": True, "state": "running", "reason": None}
        if process is not None and process.poll() is not None:
            # It ran and stopped. Nearly always a second watcher already holding the
            # mutex, or an installation the launcher could not resolve; either way the
            # logs say which, and claiming success would not. The wording surfaces name
            # the directory rather than `launcher.log`, because the entry-script path
            # this function also supports never writes that file.
            return {"confirmed": False, "state": "exited", "reason": "exited"}
        if time.monotonic() >= deadline:
            return {"confirmed": False, "state": "unconfirmed", "reason": "unconfirmed"}
        time.sleep(interval)


def await_stopped(probe, *, timeout=None, interval=None) -> dict:
    """Wait, briefly and by the clock, for a signalled watcher to let the mutex go.

    The stop event only delivers a request. The single-instance mutex is what says whether
    the watcher is still there, and it is the authoritative answer the rest of the product
    asks for too, so a stop reported here means the same thing a status read means.

    Bounded on `time.monotonic`, like `await_watcher` above, so that a clock change can
    neither cut the wait short nor extend it for ever.

    A probe that cannot tell keeps the wait running and, if it is still the answer when the
    time is up, is reported as `unknown` rather than as a watcher that is still finishing:
    the two have different fixes, and only one of them is safe to upgrade over.
    """
    timeout = WATCHER_STOP_TIMEOUT if timeout is None else timeout
    interval = WATCHER_STOP_INTERVAL if interval is None else interval
    deadline = time.monotonic() + timeout
    while True:
        answer = probe()
        if answer is False:
            return {"stopped": True, "state": "stopped", "reason": None}
        if time.monotonic() >= deadline:
            state = "still-finishing" if answer is True else "unknown"
            return {"stopped": False, "state": state, "reason": state}
        time.sleep(interval)


def deliver_stop(signal, probe, *, timeout=None, interval=None) -> dict:
    """Ask a watcher to stop until it has taken the request, and wait, by the clock, for it to let the mutex go.

    The watcher takes its single-instance mutex first and makes its stop event a moment later (runtime/loop.py), so a
    stop asked in between found no event to set: `signal` answered False, the request was dropped, and the watcher it
    was meant for ran on - the command line even said no watcher was running (v0.6.27 1.25/1.26). So the request is
    made again every interval, while nothing has taken it and the mutex is not free, and never again once one has
    been taken. What the reply says about stopping is the mutex's answer, as `await_stopped` gives it, with
    `signalled`: whether any request was taken.
    """
    timeout = WATCHER_STOP_TIMEOUT if timeout is None else timeout
    interval = WATCHER_STOP_INTERVAL if interval is None else interval
    deadline = time.monotonic() + timeout
    signalled = False
    while True:
        if not signalled:
            try:
                signalled = bool(signal())
            except Exception:
                # Not Windows, or the event could not be opened: what the mutex says is a question for the probe.
                signalled = False
        answer = probe()
        if answer is False:
            return {"stopped": True, "state": "stopped", "reason": None, "signalled": signalled}
        if time.monotonic() >= deadline:
            state = "still-finishing" if answer is True else "unknown"
            return {"stopped": False, "state": state, "reason": state, "signalled": signalled}
        time.sleep(interval)


def _version() -> str:
    return config.version()


def read_self_check(paths, status):
    """The running watcher's self-check (Paths.self_check_file, domain/public.self_check), or None: a file of another
    watcher, or one that cannot be read, says nothing (v0.6.26)."""
    try:
        path = paths.self_check_file
        if not path.is_file() or path.is_symlink() or path.stat().st_size > 4096:
            return None
        return self_check(json.loads(path.read_text(encoding="utf-8")), (status or {}).get("started_at"))
    except (OSError, ValueError, AttributeError, TypeError, RecursionError, MemoryError):
        # Fourth round (audit-security D1): 4096 bytes of `[` raise RecursionError under Python 3.13.
        return None


class WatcherMixin:
    """The watcher's life, as this layer asks about it."""

    def watcher_running(self):
        """True / False / None, where None means the probe itself was unavailable.

        The same probe as `App.watcher_running`, made here rather than borrowed. Building an
        `App` only to ask imported the whole watcher - the engine, the icon's window code and
        the notifications - so the first `status` of every bridge process waited 0.1 to 0.3 s
        on imports, measured, holding the bridge lock the whole time. The tests hold the two
        probes to the same answers.
        """
        try:
            with Mutex(str(self.paths.state_dir), timeout=0.0):
                return False
        except AdapterError as exc:
            if str(exc) == "mutex_busy":
                return True
            return None

    def _watcher(self, store) -> dict:
        """What is known about the watcher: the mutex probe plus its own heartbeat."""
        running = self.watcher_running()
        status = None
        try:
            status = store.watcher_status() if isinstance(store, Store) else None
        except StoreError:
            status = None
        ticking = None
        if running is True and status and status.get("last_tick_at"):
            ticking = time.time() - status["last_tick_at"] < TICK_STALE_SECONDS
        ended, ended_at = (how_it_ended(status, running, ownprocess.sign_in(), ownprocess.booted_at())
                           if running is False and status else (None, None))
        return {"running": running, "ticking": ticking,
                "engine_state": (status or {}).get("engine_state", "unknown"),
                "last_tick_at": (status or {}).get("last_tick_at"),
                "last_tick_ok": (status or {}).get("last_tick_ok"),
                "code_version": (status or {}).get("code_version"),
                # The identity of the process making the claim, which is the only thing here
                # that can prove a handover. `app.py` writes `config.version()` into the
                # heartbeat on every tick, so the moment an upgrade replaces the files a
                # still-running *old* watcher starts reporting the *new* version: a changed
                # `code_version` therefore proves nothing about a restart, while a
                # `started_at` that moved, from a watcher that holds the mutex, does.
                "pid": (status or {}).get("pid"),
                "started_at": (status or {}).get("started_at"),
                # v0.6.11: Codex's usage as the watcher last read it, with when (domain/usage.py) -
                # None until a recovery was due and usage was read for it. Nothing reads it for this.
                "usage": (status or {}).get("usage"),
                # v0.6.11: since when it keeps this PC awake while a task waits (power.py), or None -
                # always None unless Keep this PC awake is on and something waits, and never said of a
                # watcher that is not running, whose request ended with it.
                "awake_since": (status or {}).get("awake_since") if running is True else None,
                # v0.6.11: the most private memory the watcher committed, in bytes, whether or not it runs
                # now (memguard.py) - and, for one that does not, how it ended and when (how_it_ended):
                # clean, stopped by the memory guard, or stopped unexpectedly in this sign-in; else None.
                "memory_peak": (status or {}).get("memory_peak"),
                "ended": ended, "ended_at": ended_at,
                # v0.6.26: what the running watcher's judge of its own looks says (domain/public.self_check) - that
                # recovery cannot work here, an error code Codex reported that this version does not know, a layout
                # this version has not been tested on - or None: of no other watcher, and never of one not running.
                "self_check": read_self_check(self.paths, status) if running is True else None}

    def add_memory_now(self, status: dict) -> dict:
        """`status` with what the running watcher holds in memory now, as `memory_now` beside its `memory_peak`.

        Asked of Windows only here, and only for the Dashboard's own read: by the pid and the start the heartbeat
        recorded, while the mutex says the watcher runs. Where it cannot be read there is no key, never a zero."""
        watcher = status.get("watcher")
        if isinstance(watcher, dict) and watcher.get("running") is True:
            held = ownprocess.private_bytes_of(watcher.get("pid"), watcher.get("started_at"))
            if held is not None:
                watcher["memory_now"] = held
        return status

    def desktop_view(self, *, private: bool = True) -> dict:
        from ..compat.views import desktop_view
        from ..antigravity.paths import resolve_home

        return desktop_view(self.paths, resolve_home(), private=private)

    def plugin_copy(self) -> dict:
        from ..antigravity import relay
        from ..antigravity.paths import resolve_home

        return relay.plugin_copy(resolve_home(), self.paths.home, edition.name().value)

    def startup_enabled(self) -> bool:
        try:
            value = startup.current_value()
        except startup.StartupError:
            return False
        return bool(value and startup.belongs_to(value, self.paths.home))

    def set_startup_enabled(self, enabled: bool) -> bool:
        if not isinstance(enabled, bool):
            raise ControlError("enabled must be true or false", code="invalid_enabled")
        try:
            if enabled:
                launcher = self.paths.home / "watcher-launcher.py"
                entry = launcher if launcher.is_file() else self.paths.entry_script
                startup.install(startup.command_line(entry, None if launcher.is_file() else self.paths.home,
                                                     launcher=startup.watcher_python(self.paths.home)))
            else:
                value = startup.current_value()
                # Only ever unregister our own; a foreign value is left alone.
                if value and startup.belongs_to(value, self.paths.home):
                    startup.uninstall()
        except startup.StartupError as exc:
            # The registry layer's own sentence, and the generic code for the reason given
            # at `update_settings`: the set has no word for a registration that failed.
            raise ControlError(str(exc), code="request_failed") from None
        return self.startup_enabled()

    def start_watcher(self, *, on_its_own: bool = False) -> dict:
        """Start the watcher if it is not already running.

        `on_its_own` is the tool server's: the watcher is started outside its process tree, which Antigravity
        ends when it quits (win/apart.py). The window's bridge and the command line end on their own.

        Still not a recovery engine: this launches the same process the installer
        launches, with the same arguments, and then has nothing more to do with it. It
        decides nothing about any interruption.

        It exists because the alternative was a dead end. A settings window that
        reports "watcher not running" and offers no way to start one leaves the user
        with a product that has quietly stopped working and no route back except
        re-running the installer - and the whole point of the watcher is that it is the
        part nobody should have to think about.
        """
        running = self.watcher_running()
        if running is True:
            return {"started": False, "confirmed": True,
                    "state": "already-running", "reason": "already running"}
        # While an installation holds its lock nothing starts a watcher (win/homelock.py), as the
        # start with Codex has always waited for it. A pick holds the lock from before it converts
        # the state for an older version until that version's installer has run, and this version's
        # watcher started in between - by Codex's start_watcher or any caller of the bridge - would
        # upgrade the state back, which the older watcher then refuses. A lock that cannot be looked
        # at holds the start too, as it holds the reads (openstate, hold_while_installing).
        if windows.install_in_progress() is not False:
            raise ControlError(INSTALLING, code="start_failed")
        try:
            process = self._launch_watcher(on_its_own=on_its_own)
        except OSError as exc:
            raise ControlError("could not start the watcher: %s" % exc,
                               code="start_failed") from None
        result = self._confirm_watcher(process)
        result["started"] = True
        return result

    def _launch_watcher(self, extra_flags: int = 0, *, launcher_only: bool = False,
                        on_its_own: bool = False):
        """Start the watcher the way the installer and sign-in do, and return its Popen.

        Raises ControlError `not_installed` when there is nothing to start - with `launcher_only`,
        when the installation's stable launcher is missing, whatever else is there, and when
        there is no pythonw.exe to run it under - and OSError when Windows refuses the process.
        With `on_its_own` it is started by a process that has ended by the time this returns, and what
        comes back is that start's number with a Popen's `pid` and `poll` (win/apart.py).
        """
        import subprocess

        launcher = self.paths.home / "watcher-launcher.py"
        if launcher_only and not launcher.is_file():
            raise ControlError("the watcher is not installed here", code="not_installed")
        entry = launcher if launcher.is_file() else self.paths.entry_script
        if not Path(entry).is_file():
            raise ControlError("the watcher is not installed here", code="not_installed")
        # DETACHED_PROCESS below is safe only because this is pythonw.exe, a GUI program: a
        # detached python.exe would have no console to hand down, and anything it started
        # plainly would open a window. python_launcher refuses rather than return python.exe.
        try:
            interpreter = startup.python_launcher()
        except startup.StartupError as exc:
            raise ControlError(str(exc), code="not_installed") from None
        flags = 0
        if os.name == "nt":
            flags = (getattr(subprocess, "DETACHED_PROCESS", 0)
                     | getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0) | extra_flags)
        arguments = [str(interpreter), *startup.NO_REMOTE_DEBUG, str(entry)]
        if entry != launcher:
            # The stable launcher already knows its home; the raw entry point does not.
            arguments += ["--home", str(self.paths.home), "--quiet"]
        arguments.append("run")
        if on_its_own:
            return _start_apart(interpreter, arguments[1 + len(startup.NO_REMOTE_DEBUG):], self.paths.home, extra_flags)
        return subprocess.Popen(arguments, cwd=str(self.paths.home), close_fds=True,
                                creationflags=flags, stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


    def _confirm_watcher(self, process) -> dict:
        return await_watcher(self.watcher_running, process, timeout=start_timeout(self.paths.home))

    def stop_watcher(self) -> dict:
        """Ask a running watcher to stop, and report only what the probe can prove.

        The product's own upgrade-pending message tells people to use Stop watcher and then
        Start watcher. Start existed and stop did not, so that instruction could not be
        followed from any front end - the only stop lived in the command line, which is
        exactly the place a user of the window or the panel never goes.

        This is that same stop and not a second mechanism: the named event the watcher
        already waits on, signalled once. Nothing here kills a process, and nothing here may,
        because a watcher stopped mid-submission cannot prove whether it sent the
        continuation, and a continuation that may have been sent is never sent again. The
        only safe stop is the one the watcher performs itself at the end of the tick it is in.

        The four answers are the four things the single-instance mutex - the same probe
        `watcher_running` uses, so every part of the product means one thing by "running" -
        can say. `stopped` is the one that may never be guessed: "the probe could not tell"
        and "it let go" are different sentences, and rounding the first into the second is how
        a front end ends up inviting an upgrade that the old watcher is still holding.
        """
        def probe():
            try:
                return self.watcher_running()
            except Exception:
                # A probe that failed has not said the mutex is free. It says nothing at all,
                # and nothing is not evidence of a stop.
                return None

        if probe() is False:
            # Nothing holds the mutex, so there is nothing to ask and nothing to wait for.
            return {"stopped": False, "signalled": False, "state": "not-running",
                    "reason": "not-running"}
        # Taken once, and asked only where something may be listening. `signal` opens the
        # watcher's own event and creates nothing, so a stop can never be left lying around for
        # a later watcher to find and obey; it is asked again only while no event has taken it.
        return deliver_stop(StopEvent(str(self.paths.state_dir)).signal, probe)

    def homes_view(self, configured, found) -> dict:
        """The historical homes response retained for older clients."""
        return homes.view(configured, found, None, asked=False)

    def get_status(self) -> dict:
        held = self.managed()
        values = managed.clamp(settings.load(self.settings_path()), held)
        with self._open(legacy_ok=True) as store:
            stored = store.settings()
            counts = store.status_counts()
            legacy = isinstance(store, LegacyStore)
            watcher = self._watcher(store)
            codes: dict[str, int] = {}
            pending = 0
            marks = None
            if not legacy:
                for row in store.pending():
                    pending += 1
                    code = machine.public_code(row)
                    codes[code] = codes.get(code, 0) + 1
                marks = store.failure_marks()
            else:
                pending = sum(count for state, count in counts.items() if state not in TERMINAL)
        status = {
            "version": _version(),
            # v0.6.11: the edition, which every surface that shows the version names beside it (edition.shown) -
            # since v0.6.14 an advanced one only: the code stays, the standard edition's word is shown nowhere.
            "edition": edition.shown(self.plug),
            # v0.6.11: an administrator's DisableAutoResume is a pause at once, before the watcher has
            # written it into the state (runtime/app.py).
            "enabled": bool(stored["enabled"]) and not held.disable_auto_resume,
            # v0.6.11: observe only - the state's switch or the setting it is written from, either of
            # which the watcher obeys - so every surface says nothing will be sent. False at the defaults.
            "observe_only": bool(stored.get("observe_only") or values.get("observe_only")),
            "watcher_running": watcher["running"],
            "watcher": watcher,
            "upgrade_pending": legacy,
            "startup_enabled": self.startup_enabled(),
            "pending": pending,
            "states": counts,
            "codes": codes,
            # A certain failure nobody has seen yet (unseen_failure): the taskbar button's red, as the icon's.
            "failure_unseen": self.failure_unseen(marks),
            # v0.6.20: and a sending nobody has confirmed (unseen_unconfirmed): the same button, amber and not red.
            "unconfirmed_unseen": self.unconfirmed_unseen(marks),
            "settings": values,
        }
        # v0.6.11: the policy keys in force, by name (managed.py) - only while there is one, so a PC
        # no administrator manages is told exactly what it was told before.
        if held.active:
            status["managed"] = held.codes()
        # Older Dashboard versions still expect this field. Avoid resolving historical home paths.
        status["codex_homes"] = homes.view([], None, None, asked=False)
        status["desktop"] = self.desktop_view()
        # v0.6.12: the power action (poweraction.view), only while its file is there - so at the
        # defaults, where it has never been armed, the status is exactly what it was.
        power = self.power_view()
        if power is not None:
            status["power_action"] = power
        # P10: what the edition's plug shows beside this, under its one key - on the Dashboard,
        # the panel and get_status alike. The standard edition adds nothing.
        added = self.plug.surface(Surface.STATUS, dict(status))
        if added is not DEFER:
            status[EXTRA] = added
            # v0.6.26 final: the last usage reading is the newest of the watcher's and the meter's (domain/usage.newest),
            # the one every surface says - the Dashboard, the panel, the popup and the checkup read it here alike. Only a
            # plug's meter can make it another, so the standard edition's status is exactly what it was.
            newest = usage_rule.newest(watcher.get("usage"), added)
            if newest is not watcher.get("usage"):
                status["watcher"] = dict(watcher, usage=newest)
        return status
