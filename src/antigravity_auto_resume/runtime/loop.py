"""What the watcher does every few seconds, and how long it waits before doing it again.

One tick reads what Antigravity recorded, registers what is new, sends what is due and reconciles
what was sent. The interval moves between `MIN_POLL` and `MAX_POLL` with how much there is to
do, and the wake event cuts the wait short when somebody presses Retry now.

A mixin rather than a module of functions, because a tick is the `App` it runs inside: the
store it opened, the backend it resolved, the settings it last read. `runtime/app.py` is what
this is mixed into, and is everything the loop is given rather than everything it does.
"""
from __future__ import annotations

import logging
import os
import sys
import threading
import time
import traceback
import uuid

from .. import compatio, config, failures, l10n, machine, power
from ..antigravity import relay
from ..compat import probes
from ..domain import public
from ..engine import impossible
from ..settings import Unreadable
from ..logbook import EngineLog
from ..openstate import open_state
from ..domain.vocabulary import KeepAwake, WatcherEnd
from ..store import (SCHEMA_VERSION, RecordSchemaMismatch, StateFromNewerVersion, Store,
                     StoreError)
from ..domain.errors import AdapterError
from ..win.sync import Mutex, StopEvent, wait_any
from .afterwork import AfterWork
from .health import Health
from ..setaside import LaterLooks
from ..setaside import sweep as sweep_set_aside
from .waking import Waking


EXIT_OK = 0
EXIT_ERROR = 1
EXIT_BUSY = 3
# The state was written by a newer version of this tool. The launcher re-reads the
# installation once and starts whatever is installed now.
EXIT_SCHEMA_NEWER = 4
# v0.6.11: the memory guard stopped the watcher, between two ticks (memguard.py). The launcher starts
# no watcher again for it (scripts/watcher_launcher.py): a person starts it, from the Dashboard.
EXIT_MEMORY_GUARD = 5


# Long enough that a status probe, which holds the single-instance mutex for
# microseconds, has certainly let go; short enough to be invisible at startup.
MUTEX_RETRY_SECONDS = 0.25
MIN_POLL = 5
MAX_POLL = 3600
DEFAULT_POLL = 30
# While a relay submission still needs delivery proof, look this often.
WATCH_SECONDS = 1.0
# However often Retry Now is pressed, at most one extra tick per this many seconds.
WAKE_COALESCE_SECONDS = 5.0
# A store that cannot be opened is retried with a growing wait, up to this.
OPEN_RETRY_MAX_SECONDS = 60.0


class WatchLoop:
    """One tick, and the wait before the next. Mixed into `App`."""

    def run(self, *, once: bool = False, poll: int | None = None) -> int:
        # Busy is checked twice, a moment apart, before it is believed.
        #
        # `watcher_running()` answers by taking this same mutex and letting it go again,
        # so every status read - the settings window, the MCP panel, `doctor`, and the
        # confirmation loop that now watches a start - holds it for a few microseconds.
        # A single instantaneous test can therefore lose to a status probe and conclude
        # that another watcher owns the machine, which is how a perfectly good watcher
        # could exit at the exact moment someone asked whether it was up.
        #
        # Single-instance safety is unchanged: a real second watcher holds this for its
        # whole life, so it fails both attempts. Only a microsecond-long probe passes.
        mutex = None
        for attempt in (0, 1):
            try:
                mutex = self.mutex(timeout=0.0).__enter__()
                break
            except AdapterError as exc:
                if str(exc) != "mutex_busy":
                    self.logger.info("single-instance mutex unavailable (%s); refusing to run (pid %d)", exc, os.getpid())
                    return EXIT_ERROR
                if attempt == 0:
                    time.sleep(MUTEX_RETRY_SECONDS)
                    continue
                self.logger.info("another watcher already holds the single-instance mutex; exiting (pid %d)", os.getpid())
                return EXIT_BUSY
        try:
            try:
                stop = self.stop_event().__enter__()
            except AdapterError as exc:
                # A stop event planted by a lower-integrity process would let that process
                # stop the watcher at will; refuse to run on it rather than obey it.
                self.logger.info("stop event unavailable (%s); refusing to run (pid %d)", exc, os.getpid())
                return EXIT_ERROR
            try:
                wake = None
                try:
                    wake = self.wake_event().__enter__()
                except AdapterError as exc:
                    # Only Retry Now loses its immediacy: the stored schedule still runs.
                    self.logger.info("wake event unavailable (%s); Retry Now waits for the next poll", exc)
                try:
                    try:
                        self._home_lock = self.home_lock().__enter__()
                    except AdapterError as exc:
                        self.logger.info("another engine or process holds this Desktop home (%s); "
                                         "refusing to run (pid %d)", exc, os.getpid())
                        return EXIT_BUSY
                    try:
                        return self._loop(mutex, stop, wake, once=once, poll=poll)
                    finally:
                        self._home_lock.__exit__(None, None, None)
                        self._home_lock = None
                finally:
                    if wake is not None:
                        wake.__exit__(None, None, None)
            finally:
                stop.__exit__(None, None, None)
        finally:
            mutex.__exit__(None, None, None)

    def _poll_interval(self, store: Store, poll: int | None) -> int:
        # A transient store read here must NOT end the watcher; fall back to a safe poll.
        try:
            interval = poll if poll else store.settings()["poll_seconds"]
        except Exception:
            self._record_failure("poll interval read")
            interval = poll or DEFAULT_POLL
        return max(MIN_POLL, min(int(interval), MAX_POLL))

    def _wait_for(self, stop, wake, seconds: float):
        """'stop', 'wake', or None when the time ran out."""
        if wake is None:
            return "stop" if stop.wait(seconds) else None
        fired = wait_any([stop.handle, wake.handle], seconds)
        return "stop" if fired == 0 else "wake" if fired == 1 else None

    def _open_for_watcher(self, stop):
        """The watcher's store: upgraded under the mutex it holds, retried with backoff.

        Returns a Store, or an exit code. A state from a newer version is never retried
        and never treated as damage; the launcher starts the installed code instead.
        """
        delay = 1.0
        while True:
            try:
                store = Store(self.paths.state_dir, migrate=True, check=True)
                if store.migrated_from is not None:
                    self.logger.info("state upgraded from schema %d to %d", store.migrated_from, SCHEMA_VERSION)
                return store
            except StateFromNewerVersion:
                self.logger.info("schema_newer_than_watcher; exiting so the installed version can start")
                return EXIT_SCHEMA_NEWER
            except Exception:
                self._record_failure("opening state")
            if self._wait_for(stop, None, delay) == "stop":
                return EXIT_OK
            delay = min(delay * 2, OPEN_RETRY_MAX_SECONDS)

    def _heartbeat(self, store, session, started, ok, engine=None, awake=None, health=None):
        try:
            store.heartbeat(time.time(), pid=os.getpid(), session_id=session, started_at=started,
                            ok=ok, engine_state=self.engine_state(), code_version=config.version(),
                            usage=self._new_reading(engine), awake_since=awake,
                            memory_peak=getattr(health, "peak", None), sign_in=getattr(health, "sign_in", None),
                            booted_at=getattr(health, "booted_at", None))
        except Exception:
            pass    # the heartbeat reports health; it must never be the thing that fails

    def _predecessor(self, store, health) -> None:
        """One line for the watcher before this one where it ended without stopping, in this sign-in of this start of
        Windows (control/watcher.how_it_ended, the Dashboard's own reading): its pid and when it was last seen. Read
        before this watcher's first heartbeat writes over its row (v0.6.23, M1 of the owner's logs of 2026-11-13: two
        such ends on one day, and nothing left to say when or under which pid). A reading that fails costs the line."""
        try:
            from ..control.watcher import how_it_ended
            status = store.watcher_status()
            ended, seen = how_it_ended(status, False, getattr(health, "sign_in", None), getattr(health, "booted_at", None))
            if ended == WatcherEnd.UNEXPECTED.value:
                self.logger.info("the watcher before this one (pid %s, last seen %s) ended without stopping, in this "
                                 "start of Windows", status.get("pid"), time.strftime("%H:%M:%S", time.localtime(seen)))
        except Exception:
            pass

    # ------------------------------------------------------------------ its own health (v0.6.11)
    def _new_health(self):
        """The watcher's memory, how it ends and the status file (runtime/health.py). Costs nothing
        else when it cannot be had."""
        try:
            return Health(paths=self.paths, log=self.logger.info, notice=self._watcher_notice)
        except Exception:
            self._record_failure("the watcher's own health")
            return None

    def _memory(self, health, *, guard=True) -> bool:
        """Look at the watcher's own memory after a tick; True when the memory guard stops it now - never
        for a single tick (`run --once`), which ends anyway. A failure here costs the look, never the
        watcher."""
        if health is None:
            return False
        try:
            health.look()
            return guard and health.over(self.settings)
        except Exception:
            self._record_failure("memory guard")
            return False

    def _status(self, health, store, *, running=True):
        """The status file for other tools, while its setting is on (statusfile.py)."""
        if health is None:
            return
        try:
            health.status(store, self.settings, running=running, engine=self.engine_state())
        except Exception:
            self._record_failure("status file")

    def _ended(self, health, store, end):
        """Write that the watcher stops on purpose, and how, and the status file's last word. Nothing is
        written of an end that was not chosen - a newer state's, or a failure's - so that one reads as
        what it is."""
        if health is None or end is None:
            return
        try:
            health.ended(store, end)
        except Exception:
            self._record_failure("recording how the watcher stopped")
        self._status(health, store, running=False)

    def _keep_awake(self, waking, store, ok):
        """v0.6.11: keep this PC awake while a task waits, or let it go (runtime/waking.py) - never at
        the defaults. Returns since when it is kept awake, or None. A failure here lets go, and costs
        nothing else."""
        if waking is None:
            return None
        try:
            # Off (the default): `after` only lets go, so no settings row is read for it.
            paused = (power.keep_awake(self.settings) != KeepAwake.OFF
                      and (not store.settings()["enabled"] or self.managed.disable_auto_resume))
            return waking.after(store, self.settings, ok=ok, paused=paused)
        except Exception:
            self._record_failure("keeping this PC awake")
            try:
                return waking.let_go()
            except Exception:
                return None

    def _new_afterwork(self):
        """v0.6.12: the power action after usage-limit recoveries (runtime/afterwork.py): off unless a
        person armed it in the Dashboard, and then asked once a tick. Costs nothing else when it cannot be
        had."""
        from ..control import Control
        try:
            made = AfterWork(control=Control(self.paths, plug=self.plug), log=self.logger.info,
                             notice=self._watcher_notice)
            made.say_if_turned_off()
            return made
        except Exception:
            self._record_failure("the power action")
            return None

    def _after_work(self, afterwork, store, engine, ok, waking):
        """v0.6.12: one look of the power action, after keeping this PC awake and on the same thread. With
        no file it reads that one file and nothing more. A failure here ends any countdown and costs
        nothing else - nothing is done for it."""
        if afterwork is None:
            return
        try:
            source = getattr(engine, "source", None)
            if (source is not None and hasattr(source, "product_home")
                    and getattr(source, "product_home", None) is None
                    and getattr(self, "paths", None) is not None):
                source.product_home = self.paths.home
            afterwork.look(store, engine, ok=ok, waking=waking, settings=self.settings, managed=self.managed)
        except Exception:
            self._record_failure("the power action")
            try:
                afterwork.halt()
            except Exception:
                pass

    def _new_reading(self, engine):
        """The engine's last usage reading, the first time the heartbeat is handed it (v0.6.11) - None
        otherwise, which leaves the one stored as it is. Asked of what the engine already read; this
        reads nothing."""
        try:
            reading = engine.last_usage() if engine is not None else None
        except Exception:
            return None
        if reading is None or reading[0] == getattr(self, "_reading_kept", None):
            return None
        self._reading_kept = reading[0]
        return reading

    def _between_ticks(self, stop, wake, engine, interval, last_tick):
        """Watch unconfirmed deliveries between ticks and coalesce Retry Now wakes."""
        deadline = time.monotonic() + interval
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                return None
            watching = False
            try:
                extra = getattr(self, "_extra_homes", None)
                watching = bool(getattr(engine, "watch_needed", lambda: False)()) or (
                    extra is not None and extra.watch_needed())
            except Exception:
                watching = False
            fired = self._wait_for(stop, wake, min(remaining, WATCH_SECONDS) if watching else remaining)
            if fired == "stop":
                return "stop"
            if fired == "wake":
                gap = WAKE_COALESCE_SECONDS - (time.monotonic() - last_tick)
                if gap > 0 and self._wait_for(stop, None, gap) == "stop":
                    return "stop"
                return "wake"
            if not watching:
                return None             # the whole interval was waited in one go
            try:
                if engine is not None:
                    engine.watch()
                if extra is not None:
                    extra.watch()
            except Exception:
                self._record_failure("watch")

    def _loop(self, mutex: Mutex, stop: StopEvent, wake=None, *, once: bool, poll: int | None) -> int:
        self.logger.info("watcher started (pid %d, state %s)", os.getpid(), self.paths.state_dir)
        # The edition, once, at the start - only where it says something. The standard edition's
        # plug is NULL and writes no line, so a standard watcher's log is what it always was
        # (decision C12).
        plug = getattr(self, "plug", None)
        if plug is not None and not plug.null:
            self.logger.info("edition %s", plug.badge)
        if mutex.abandoned:
            self.logger.info("previous watcher exited without releasing the mutex; reconciling before any send")
        store = self._open_for_watcher(stop)
        if isinstance(store, int):
            return store
        session, started = uuid.uuid4().hex[:12], time.time()
        engine = None
        last_enabled = None
        exit_code = EXIT_OK
        # v0.6.11: how this watcher ends, once it chooses to (WatcherEnd); None for any other end.
        end = None
        health = self._new_health()
        self._predecessor(store, health)
        later = None
        if not once:
            self._failure_baseline()
            sweep_set_aside(self.paths, self.logger.info)
            # v0.6.27 1.29: an install starts this watcher while it holds its lock, so the sweep above may sweep nothing.
            later = LaterLooks(self.paths, self.logger.info)
        # Not `tray`: `from . import tray` names the module in this file too, and a local
        # that shadows a module name reads as that module to anything scanning the source.
        icon = None if once else self._start_tray(stop)
        # v0.6.11: sleep and keeping this PC awake (power.py), which ask Windows nothing at the defaults.
        # A wake heard is a Retry Now's wake event: the tick then runs, every gate included.
        waking = None if once else Waking(signal=lambda: self.wake_event().signal(), log=self.logger.info)
        # v0.6.12: the power action after usage-limit recoveries, which reads nothing but its own file
        # until a person arms it - and is never asked in a single tick.
        afterwork = None if once else self._new_afterwork()
        try:
            while True:
                ok = False
                try:
                    # v0.6.18: a later version's schema marked readable from this one is used as it is (READABLE_FROM).
                    if store.schema_version() > SCHEMA_VERSION and store.readable_from() > SCHEMA_VERSION:
                        raise StateFromNewerVersion("newer schema")
                    # Retry a failed settings or adapter read at the next tick.
                    if engine is None:
                        engine = self.engine(store)
                    else:
                        self.refresh_settings(engine)
                    enabled = store.settings()["enabled"]
                    if enabled != last_enabled:
                        self.logger.info("auto-resume is %s", "enabled" if enabled else "disabled (kill switch active; no submissions)")
                        last_enabled = enabled
                    # Before any gate runs: what fell due during a long sleep waits for a person first.
                    if waking is not None:
                        waking.before(engine, self.settings)
                    extra = getattr(self, "extra_homes", lambda: None)()
                    if extra is not None:
                        try:
                            extra.sync(store, engine)
                        except Exception:
                            for run in extra.runs.values():
                                run.engine.retiring = True
                            self._record_failure("extra home discovery")
                    engine.tick()
                    if extra is not None:
                        extra.tick(before=(lambda: waking.before(engine, self.settings)) if waking is not None else None)
                    ok = True
                except (StateFromNewerVersion, RecordSchemaMismatch):
                    # A newer version's state, or its rows met mid-tick: never a corruption,
                    # and never something this version should keep trying to read.
                    self.logger.info("schema_newer_than_watcher; exiting so the installed version can start")
                    exit_code = EXIT_SCHEMA_NEWER
                    break
                except Unreadable:
                    # v0.6.18: no engine yet - said once (App._read_settings); nothing is sent or cancelled.
                    if engine is not None:
                        self._record_failure("tick")
                except StoreError:
                    self._record_failure("tick")
                except Exception:
                    self._record_failure("initialising Antigravity adapter" if engine is None else "tick")
                awake = self._keep_awake(waking, store, ok)
                self._after_work(afterwork, store, engine, ok, waking)
                # v0.6.11: after the tick, never inside it - its memory, and whether the guard stops it.
                stopping = self._memory(health, guard=not once)
                self._heartbeat(store, session, started, ok, engine, awake, health)
                if not once:
                    self._self_check(store, engine, started)
                self._status(health, store)
                if not once:
                    self._failure_baseline()            # made good at the next tick if a write was refused
                if icon is not None:
                    self._update_tray(icon, store)
                else:
                    self._edition_surface(store)
                last_tick = time.monotonic()
                if once:
                    if engine is None:
                        exit_code = EXIT_ERROR
                    end = WatcherEnd.CLEAN
                    break
                if stopping:
                    # The memory guard, between two ticks: the normal stop, with its own exit code.
                    end, exit_code = WatcherEnd.MEMORY_GUARD, EXIT_MEMORY_GUARD
                    break
                if later is not None:
                    later.look()
                interval = self._poll_interval(store, poll)
                if afterwork is not None:
                    interval = afterwork.cap(interval)      # every 15 s while a countdown runs
                if self._between_ticks(stop, wake, engine, interval, last_tick) == "stop":
                    self.logger.info("stop requested; watcher exiting")
                    end = WatcherEnd.CLEAN
                    break
        except KeyboardInterrupt:
            self.logger.info("interrupted; watcher exiting")
            end = WatcherEnd.CLEAN
        finally:
            if afterwork is not None:
                try:
                    afterwork.stop()        # a countdown simply ends: nothing is done
                except Exception:
                    self._record_failure("the power action")
            if waking is not None:
                try:
                    waking.stop()           # on the thread that made the request, which holds it
                except Exception:
                    self._record_failure("letting this PC sleep")
            if icon is not None:
                icon.stop()
            extra = getattr(self, "_extra_homes", None)
            if extra is not None:
                extra.close()
            self._ended(health, store, end)
            store.close()
            try:
                self._finish_notices()
            except Exception:
                self._record_failure("the last notifications")
            self.logger.info("watcher stopped")
        return exit_code

    # ------------------------------------------------------------------ whether recovery cannot work here (v0.6.26)
    def _self_check(self, store, engine, started):
        """One tick of the watcher's judge of its own looks (engine/impossible.py), and what it says written beside the
        heartbeat (selfcheck.json), only when that changed. Detection rules count every tick; recovery rules and unknown
        error codes are read once a minute; `updated_from` tracks whether this version has seen the relay on since an
        update from a version that had. Never sends, starts or holds anything."""
        judge = getattr(self, "_judge", None)
        if judge is None:
            judge = self._judge = impossible.Judge()
        relay_seen = getattr(self, "_relay_seen", None)
        if relay_seen is None:
            relay_seen = self._relay_seen = relay.RelaySeen(
                self.paths.relay_seen_file, config.version(), log=self.logger.info,
            )
        now = time.time()
        relay_cached = []

        def ask_relay():
            if not relay_cached:
                relay_cached.append(self.relay_status())
            return relay_cached[0]

        updated = None
        try:
            missing = engine is None and getattr(self, "_settings_good", True) is not False
            unreadable = getattr(engine, "detection_failed", None) is True
            running = ask_relay()[0] == "on" if missing or unreadable else False
            judge.tick(running, {"engine_missing": missing, "history_unreadable": unreadable})
            if engine is None:
                judge.look(now, None, {})
            elif now - getattr(self, "_judged_at", 0.0) >= impossible.LOOK_EVERY_SECONDS or now < self._judged_at:
                self._judged_at = now
                runs, facts = self._recovery_facts(store, engine, ask_relay)
                judge.look(now, runs, facts)
                if not unreadable:
                    self._unknown_error = self._unknown_errors(engine, now)
        except Exception:
            self._record_failure("the self-check")
            judge.look(now, None, {})
        try:
            if not relay_seen.seen_current or relay_cached:
                on = ask_relay()[0] == "on"
                updated = relay_seen.look(on, bool(relay_seen.updated_from) and not on and self._desktop_stays_open(now))
        except Exception:
            self._record_failure("the self-check")
            updated = None
        # `layout_untested` stays None: compat/desktopdata.py has no untested-layout fact, and Diagnostics' Antigravity
        # Desktop card already displays its compatibility verdict on the same page.
        written = public.self_check_note(started, judge.word(now), getattr(self, "_unknown_error", None),
                                         None, updated)
        if written != getattr(self, "_self_check_written", None):
            try:
                compatio.write_json_atomic(self.paths.self_check_file, written, "selfcheck.")
                self._self_check_written = written
                if written["blocked"] is not None:
                    self.logger.info("self-check: %s", written["blocked"])
            except OSError:
                self._record_failure("writing the self-check")

    def _desktop_stays_open(self, now):
        """Whether Antigravity runs, and ran at the look a minute before: its relay needs a moment after a start. Asked of
        Windows' process list, once a minute, only while an update waits for its relay."""
        asked, before, open_now = getattr(self, "_desktop_looks", (None, False, False))
        if asked is None or now < asked or now - asked >= impossible.LOOK_EVERY_SECONDS:
            before, open_now = open_now, bool(probes.running_desktops())
            self._desktop_looks = (now, before, open_now)
        return before and open_now

    def _recovery_facts(self, store, engine, ask_relay):
        """(relay_on, {rule: held}) for one look of the recovery rules, asked only while a record waits for one."""
        home_key = getattr(engine, "home_key", "")
        waiting = list(store.records_in(machine.WAITING, home_key=home_key)) if store is not None else []
        handed = getattr(engine, "handed_waits", None)
        if isinstance(handed, dict):
            waiting += [{"thread_id": thread, "last_error": reason} for thread, reason in sorted(handed.items())
                        if isinstance(thread, str) and isinstance(reason, str)]
        reasons = {row.get("last_error") for row in waiting}
        wanted = impossible.RELAY_WAIT_REASONS | impossible.USAGE_BROKEN_REASONS
        if not (reasons & wanted):
            return None, {}
        state, identity = ask_relay()
        runs = state == "on"
        last = getattr(getattr(engine, "backend", None), "last_relay_result", None)
        outcome = last[0] if isinstance(last, tuple) and len(last) == 2 else None
        sent_identity = last[1] if isinstance(last, tuple) and len(last) == 2 else None
        identity_matches = runs and identity is not None and sent_identity == identity
        facts = impossible.recovery_facts(
            reasons=reasons, relay_outcome=outcome, relay_identity_matches=identity_matches,
        )
        return runs, facts

    def _unknown_errors(self, engine, now):
        """The newest unknown error code Antigravity wrote in the last day, with how many latest turns failed with it."""
        reader = getattr(getattr(engine, "source", None), "unknown_errors", None)
        if not callable(reader):
            return None
        try:
            read = reader(max(0.0, now - 86400.0))
        except Exception:
            return getattr(self, "_unknown_error", None)
        found = [(entry.get("completed_at") or 0, code) for entry in read
                 for code in [entry.get("code")] if isinstance(code, str) and failures.TAG_SHAPE.fullmatch(code)]
        if not found:
            return None
        newest = max(found)[1]
        return {"code": newest, "count": sum(1 for _, code in found if code == newest)}

    # ------------------------------------------------------------------ tray
    def _failure_baseline(self):
        """Where no time a failure was last seen can be believed, now: a failure from before this watcher - or before
        the upgrade that brought the red icon - is never shown as new (control.acknowledge_failure). At the start and
        at every tick, which costs a look at one file, so a write Windows refused once is made good."""
        from ..control import Control
        try:
            Control(self.paths).acknowledge_failure(baseline=True)
        except Exception as exc:
            self.logger.info("failure baseline not written (%s)", type(exc).__name__)
