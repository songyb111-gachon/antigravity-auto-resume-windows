# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The resident courier (v0.6.22, plans/v0619-design/D-remote.md): `courier --serve`, the roles that stay while local_api or
telegram_remote stands on - the loopback API (api.py) and Telegram's long poll (telegram.py).

It holds a mutex of its own (`mutex`), not the short-lived courier's: the push drain, the status feed's reading and a
pairing keep their own round as the courier always did (__main__.py), beside a resident that runs for hours - so a
notice is never held behind a server, and a second resident for the same home exits at once. The watcher starts it
(engine/remote.py) only where none answers this mutex (`running`, which opens the mutex and never takes it).

`serve` reads the capabilities' states every CHECK seconds: the API's server is started while local_api stands on - on
127.0.0.1 alone, or on every network while local_api_lan stands on too - and started again when its port or its reach
changes; the long poll runs while telegram_remote stands on; each is closed within CHECK seconds of being turned off, and
with neither on the process ends. Where the server stands is stamped beside local_api's choices (state/choices.STAMPS):
when it bound its port, or when it found the port held by another program - one or the other, never both, and neither
before this resident has tried. The card says the server runs, and offers the address with its token, on the first
alone (control/remote.py; the reachability audit's R1: a journal line read only for an hour went stale while the port
stayed taken). Recovery paused changes nothing here: what it serves only reads, and what it does only
reduces (or is the person's own release under telegram_continue).
"""
from __future__ import annotations

import ipaddress
import threading
import time

from ..vocabulary import ArmingState, OptionKey

BOUND, TAKEN = str(OptionKey.API_BOUND_AT), str(OptionKey.API_TAKEN_AT)
# This PC's addresses the server answers on beyond 127.0.0.1, while it is bound for the local network: each IPv4 address
# kept as its number, as the stamps hold whole numbers alone (the card reads them: control/remote.recorded_addresses).
LAN_KEYS = (str(OptionKey.API_LAN_1), str(OptionKey.API_LAN_2), str(OptionKey.API_LAN_3), str(OptionKey.API_LAN_4))

API = "local_api"
API_LAN = "local_api_lan"
TELEGRAM = "telegram_remote"
CHECK = 10                       # seconds between two reads of the states
# v0.6.26 (the owner's logs, O2): a read of the states that fails - the state busy, a read that took 90-105 s on 2026-11-19
# - is no reading that says off. What runs keeps running, and the read is tried again every CHECK seconds, for up to this
# long in a row; only then is nothing served and the process ended, as before. On 2026-11-19 one failed read each time
# ended the resident, and four ends in an hour left the local API down for the hour (engine/remote.py RESTARTS). Counted by
# the monotonic clock from the first failed read (audit4 J1/L1): a failed read is not instant - the state's open waits up
# to 10 s, and the 2026-11-19 reads took 90-105 s - so sixty reads counted as CHECK each lasted up to 100 minutes.
UNREADABLE_FOR = 600
UNREADABLE = "unreadable"        # its journal code, once for each run of failed reads, beside each role that runs
SYNCHRONIZE = 0x00100000


class Unreadable(Exception):
    """The states read as failed (runtime._unreadable): what runs is kept, and the read tried again."""


def mutex(paths, timeout=0):
    """This home's resident mutex: core's named mutex under a name of the resident's own."""
    from antigravity_auto_resume.win.sync import Mutex
    return Mutex("courier-resident\0" + str(paths.state_dir), timeout=timeout)


def running(paths) -> bool:
    """Whether a resident courier holds this home's mutex now: the mutex opened, never taken (a probe that took it
    would turn a resident starting at that moment away)."""
    import ctypes
    from ctypes import wintypes
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.OpenMutexW.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.LPCWSTR]
    kernel.OpenMutexW.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    handle = kernel.OpenMutexW(SYNCHRONIZE, False, mutex(paths).name)
    if not handle:
        return False
    kernel.CloseHandle(handle)
    return True


class Roles:
    """What the resident runs now, and what it was asked to run. `server` and `poller` are the seams a test fills:
    `server(runtime, port, lan)` returns something with `close()`; `poller(runtime, stop)` runs until `stop` is set."""

    def __init__(self, runtime, *, server=None, poller=None):
        self.runtime = runtime
        self._clock = time.monotonic                    # a run of failed reads is timed by it (a test sets its own)
        self._server_factory = server or _server
        self._poller = poller or _poll
        self.thread, self.stop = None, None
        self.server, self.serving = None, None          # the server, and the (port, lan) it serves on
        self._taken = None                              # the (port, lan) last found taken, journalled once
        self._unread_since = None                       # the monotonic time the first of a run of failed reads ended
        self._mark(None)                                # a resident before this one said nothing about this one

    def wanted(self) -> tuple:
        """(port or None, lan, telegram): what the states ask for now."""
        states = self.runtime.states(fresh=True)
        if getattr(self.runtime, "_unreadable", False):
            # audit4 J1/L1: a state busy or locked does not raise out of `states` - arming.read turns its StateError into
            # every capability OFF, marked failed (runtime._unreadable). That is no reading that says off.
            raise Unreadable("the advanced state could not be read")
        api = states.get(API) == ArmingState.ARMED
        port = None
        if api:
            from ..engine.remote import DEFAULT_PORT
            chosen = self.runtime.state.options(API).get(OptionKey.API_PORT, DEFAULT_PORT)
            port = chosen if type(chosen) is int else DEFAULT_PORT
        return port, api and states.get(API_LAN) == ArmingState.ARMED, states.get(TELEGRAM) == ArmingState.ARMED

    def follow(self) -> bool:
        """The roles brought to what the states ask for; whether any is wanted."""
        try:
            port, lan, telegram = self.wanted()
            self._unread_since = None
        except Exception:
            now = self._clock()
            if self._unread_since is None:
                self._unread_since = now
                self._count_unreadable()
            if now - self._unread_since < UNREADABLE_FOR:
                return True                                   # nothing read says off: kept as it is, read again
            port, lan, telegram = None, False, False          # unreadable this long: nothing is served
        if self.server is not None and self.serving != (port, lan):
            self._close_server()
        if port is not None and self.server is None:
            try:
                self.server = self._server_factory(self.runtime, port, lan)
                self.serving, self._taken = (port, lan), None
                self._mark(BOUND)
                self.runtime.state.counted(API, "started")
            except Exception:
                self.server, self.serving = None, None        # the port is taken: tried again at the next check
                if self._taken != (port, lan):
                    self._taken = (port, lan)
                    self._mark(TAKEN)
                    self.runtime.state.counted(API, "port_taken")
        if self.thread is not None and (not telegram or not self.thread.is_alive()):
            self._stop_poll()
        if telegram and self.thread is None:
            self.stop = threading.Event()
            self.thread = threading.Thread(target=self._poller, args=(self.runtime, self.stop), daemon=True,
                                           name="telegram")
            self.thread.start()
            self.runtime.state.counted(TELEGRAM, "started")
        return port is not None or telegram

    def _count_unreadable(self) -> None:
        """A run of failed reads, journalled once beside each role that runs (local_api's where none does), so a later
        end or gave_up can be told from a person turning it off. Never fatal."""
        for capability in [API] * (self.server is not None) + [TELEGRAM] * (self.thread is not None) or [API]:
            try:
                self.runtime.state.counted(capability, UNREADABLE)
            except Exception:
                pass

    def _close_server(self) -> None:
        try:
            self.server.close()
        except Exception:
            pass
        self.server, self.serving = None, None
        self._mark(None)
        self.runtime.state.counted(API, "stopped")

    def _mark(self, stamp) -> None:
        """Where the server stands, as the card reads it: `stamp` (BOUND or TAKEN) kept with the time now and the other
        taken away - or neither, for None. Never fatal: a stamp that cannot be written leaves the card short of
        "running", which offers nothing."""
        state = self.runtime.state
        found = list(getattr(self.server, "addresses", None) or ()) if stamp == BOUND else []
        for place, key in enumerate(LAN_KEYS):
            try:
                if place < len(found):
                    state.stamp(API, key, int(ipaddress.IPv4Address(found[place])))
                else:
                    state.unstamp(API, key)
            except Exception:
                pass
        for key in (BOUND, TAKEN):
            try:
                if key == stamp:
                    state.stamp(API, key, max(1, int(self.runtime.clock())))
                else:
                    state.unstamp(API, key)
            except Exception:
                pass

    def _stop_poll(self) -> None:
        self.stop.set()
        self.thread.join(timeout=1)                      # a read held open ends by itself and obeys nothing it brought
        self.thread, self.stop = None, None
        self.runtime.state.counted(TELEGRAM, "stopped")

    def close(self) -> None:
        if self.server is not None:
            self._close_server()
        if self.thread is not None:
            self._stop_poll()


def serve(runtime, *, server=None, poller=None, sleep=None, rounds=None) -> int:
    """The resident's life: its roles followed every CHECK seconds until none is wanted (or `rounds` checks, for a
    test). Its exit code."""
    from .__main__ import EXIT_DONE
    sleep = sleep or time.sleep
    roles = Roles(runtime, server=server, poller=poller)
    try:
        count = 0
        while roles.follow():
            count += 1
            if rounds is not None and count >= rounds:
                break
            sleep(CHECK)
    finally:
        roles.close()
    return EXIT_DONE


def _server(runtime, port, lan):
    from . import api
    return api.start(runtime, port, lan)


def _poll(runtime, stop):
    from . import telegram
    telegram.run(runtime, stop)
