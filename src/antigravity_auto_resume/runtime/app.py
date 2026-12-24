"""The composition root: everything the product is wired out of, built once and handed round.

The log, the settings, the state, the Desktop reader, the relay backend, the engine, the icon
and the notifications are all opened here and only here, so a caller is handed what it uses
instead of reaching for it. What the watcher then does with them is `runtime/loop.py`, mixed
into this class.

So is the edition's plug: looked for once, and handed to the engine, the icon's control layer
and a card's button alike, so everything one watcher does is asked of the same plug.
"""
from __future__ import annotations

from functools import cached_property
import logging
import os
from pathlib import Path
import sys
import threading
import time
import traceback
import uuid

from .. import (config, edition, l10n, managed, needsyou, notice_kinds, notifier, notify, oncewords,
               settings as policy)
from ..antigravity import AntigravitySource, paths as desktop
from ..antigravity import relay, usage
from ..antigravity.transport import AntigravityBackend
from ..compat.desktopdata import DesktopVerdict
from ..domain.errors import AdapterError
from ..domain.plug import DEFER, EXTRA, Surface, guard
from ..engine import Engine
from ..logbook import LOGGER_NAME, EngineLog, setup_logging
from ..openstate import open_state
from ..store import SCHEMA_VERSION, Store, StoreError
from ..win import folderid, network
from ..win.homelock import HomeLock
from ..win.sync import Mutex, StopEvent, WakeEvent
from .homes import ExtraHomes, desktop_home
from .loop import EXIT_BUSY, EXIT_ERROR, EXIT_MEMORY_GUARD, EXIT_OK, EXIT_SCHEMA_NEWER, WatchLoop  # noqa: F401
from .plugnotices import PlugNotices
from .toasts import Toasts


# How long an ending watcher waits for the notifications it has not raised yet. An update waits for the watcher to end, so
# this is short; with none waiting it is nothing.
LAST_NOTICES_SECONDS = 5.0


class App(WatchLoop, PlugNotices):
    def __init__(self, paths: config.Paths, *, desktop_home=None, agy_exe=None, console=False, enable_logging=True,
                 log_mark=""):
        self.paths = paths
        if enable_logging:
            self.paths.ensure()
            self.logger = setup_logging(paths.log_file, console=console, mark=log_mark)
        else:
            # Management commands (uninstall) must never create or reopen a log file.
            self.logger = logging.getLogger(LOGGER_NAME + ".silent")
            self.logger.handlers = [logging.NullHandler()]
            self.logger.propagate = False
        # v0.6.11: what an administrator's policy keys hold (managed.py), and the settings as they
        # leave them - which is what every part of this process works from - kept apart from the
        # stored ones the engine is handed with them.
        self.managed = self._read_managed()
        # v0.6.18: a settings file that is there and cannot be read leaves the defaults on screen alone - no engine is
        # built, so nothing is sent or cancelled, until a read succeeds (`engine`, refresh_settings).
        self._settings_unread = False
        stored = self._read_settings()
        self._settings_good = stored is not None
        self._stored = stored if self._settings_good else policy.defaults()
        self.settings = managed.clamp(self._stored, self.managed)
        # Everything this process says - the icon, its menu, every notification - is in the
        # Interface language the user stored, which is `system` until they choose.
        from ..ui import popup
        l10n.set_preference(self.settings.get("interface_language"))
        # Reduce motion and, since v0.6.5, the Theme: the notification card is drawn in it before
        # anybody has opened the popup, which is where the icon used to take it up first.
        popup.adopt_settings(self.settings)
        self._tray = None
        # v0.6.5: notices on their way to the notification card on the icon's thread. Nothing is
        # attached until the icon's thread hosts the card; until then, and whenever it cannot,
        # every notification is today's toast (notifier.deliver).
        self._inbox = notifier.Inbox()
        # v0.6.11: notices about the watcher itself - the memory guard's - off the tick path.
        self._watcher_toasts = None
        self._desktop_home_override = desktop_home
        # The `agy` this command named (--agy-exe), as a path; None looks for it (antigravity/quota.py agy_path).
        self.agy_exe = agy_exe
        self.lock_dir = Path(os.environ.get("LOCALAPPDATA") or Path.home()) / "antigravity-auto-resume" / "homes"
        self._backend = None
        self._settings_stamp_seen = self._settings_stamp() if self._settings_good else False
        self._home_lock = None
        self._plug = None
        # A send and the watch of a record must never run at the same time.
        self._dispatch_lock = threading.RLock()

    @property
    def plug(self):
        """This process's plug, as core holds one (domain/plug.py): the edition's, looked for the
        first time it is needed and the same object for the rest of the process's life."""
        if getattr(self, "_plug", None) is None:
            self._plug = guard(edition.plug(self.paths))
        return self._plug

    # ------------------------------------------------------------ components
    def open_store(self, *, check: bool = False) -> Store:
        """Open the state for one command, as any per-call opener must (openstate.open_state).

        An older schema is upgraded only under the watcher's mutex, and while an older watcher
        holds it the command is refused (UpgradePending) until that watcher stops - as it is
        while an installation holds its lock, when the state may have been converted for the
        version being installed.
        """
        return open_state(self.paths.state_dir, legacy="never", check=check, hold_while_installing=True)

    @cached_property
    def desktop_home(self) -> Path | None:
        """Resolve the home once, after the start of the watcher has taken the mutex."""
        return desktop_home(self._desktop_home_override)

    def relay_status(self):
        return relay.relay_status(home=self.paths.home)

    def backend(self) -> AntigravityBackend:
        if self.desktop_home is None:
            raise AdapterError("home_unavailable")
        if self._backend is None:
            self._backend = AntigravityBackend(self.desktop_home, product_home=self.paths.home, agy_exe=self.agy_exe)
        return self._backend

    def source(self) -> AntigravitySource:
        if self.desktop_home is None:
            raise AdapterError("home_unavailable")
        return AntigravitySource(self.desktop_home)

    @cached_property
    def desktop_verdict(self) -> DesktopVerdict:
        """The Desktop compatibility data's word for the Desktop on this PC (compat/desktopdata.py), read again only
        when the refreshed data or the Desktop's executable changes."""
        return DesktopVerdict(self.paths, log=self.logger.info)

    def engine_state(self) -> str:
        """The engine gate's word: the relay's current availability (A30) first, then the Desktop compatibility
        data's word for this Desktop version (the maintainer, 2026-12-14) - incompatible and failed_here hold every
        send, an unreadable version holds it as unknown, and verified, checked and compatible send alike (J13)."""
        state, identity = self.relay_status()
        safe, _ = usage.ai_credits_spend_prevented()
        if self.desktop_home is not None and state == "on" and identity is not None and safe is True:
            return self.desktop_verdict.gate_word()
        return "unknown"

    def engine(self, store: Store, *, dispatch_lock=None) -> Engine:
        if not self._settings_good:
            # v0.6.18: never built on defaults a failed read left; the loop tries again next tick, quietly.
            self.refresh_settings(None)
            if not self._settings_good:
                raise policy.Unreadable("not read yet", True)
        source = self.source()
        return self._bound_engine(store, source, self.backend(), desktop.record_home_key(source.home),
                                  self._holds_desktop_home, self.engine_state,
                                  dispatch_lock=dispatch_lock)

    def _bound_engine(self, store, source, backend, key, held, compatibility, *,
                      dispatch_lock=None, primary=True):
        kwargs = {"log": EngineLog(self.logger), "notify": self._toasts(self._notifier(source)),
                  "language": l10n.current(), "engine_state": compatibility,
                  "home_key": key, "primary_home": primary,
                  "home_lock": held,
                  # v0.6.11: asked only while Wait for an internet connection is on (power.py).
                  "connectivity": network.internet}
        kwargs["dispatch_lock"] = dispatch_lock if dispatch_lock is not None else self.dispatch_lock
        # v0.6.15-beta (P12): a store of its own for each worker that waits for a receipt (engine/launches.py).
        kwargs["open_store"] = self.worker_store
        # v0.6.16-beta.3: the words for this time a person added in the Dashboard, beside the state (oncewords.py).
        kwargs["once_words"] = oncewords.OnceWords.of(self.paths)
        engine = Engine(store, source, backend, plug=self.plug, options=Engine.WATCHER_OPTIONS, **kwargs)
        engine.apply_policy(self._stored, self.managed)
        self._observe_only(engine)
        self._managed_pause(engine)
        return engine

    def extra_homes(self):
        if self.plug.null:
            return None
        if getattr(self, "_extra_homes", None) is None:
            self._extra_homes = ExtraHomes(self)
        return self._extra_homes

    def worker_store(self) -> Store:
        """A connection of its own to the watcher's state, for one worker's launch guard (engine/launches.py): the
        state the watcher has already opened and upgraded, so it is not checked again."""
        return Store(self.paths.state_dir, check=False)

    def dispatch_lock(self):
        """The watcher's one dispatch lock (v0.6.15-beta), as an engine asks for it: the same
        `threading.RLock` for every engine of this process, made once."""
        lock = getattr(self, "_dispatch_lock", None)
        if lock is None:
            lock = self._dispatch_lock = threading.RLock()
        return lock

    @staticmethod
    def _read_managed():
        """The policy keys in force (control/policy.py asks Windows, for an installed copy alone)."""
        from ..control import policy as settings_policy
        return settings_policy.managed_policy()

    def _managed_pause(self, engine: Engine) -> None:
        """An administrator's DisableAutoResume (v0.6.11), written into the state as a Pause before
        any tick - where the engine, the claim and every surface read it, and a queued continuation
        is taken back as a Pause takes it. The engine refuses on the key as well, so a write that
        fails sends nothing. Nothing here switches recovery back on when the key goes: that is a
        person's to do, as after an upgrade."""
        if not self.managed.disable_auto_resume:
            return
        try:
            if engine.store.settings()["enabled"]:
                engine.store.set_enabled(False, time.time())
                self.logger.info("auto-resume paused: an administrator's policy key says so (DisableAutoResume)")
        except Exception:
            self._record_failure("administrator's pause")

    def _observe_only(self, engine: Engine) -> None:
        """Write Observe only into the state as the settings say it (v0.6.11): the claim refuses on
        the state's switch, the engine on the setting, and this keeps the two saying one thing - a
        setting edited by hand, or saved while an older watcher held the state, included. A write
        that fails changes nothing that is sent: the engine still refuses on the setting alone."""
        try:
            policy.observed(self.paths.settings_file, lambda values: managed.clamp(values, self.managed),
                            self.settings, engine.store.set_observe_only)
        except Exception:
            self._record_failure("observe-only switch")

    def _settings_stamp(self):
        """A cheap identity for the settings file, used to notice edits while running."""
        try:
            status = self.paths.settings_file.stat()
        except OSError:
            return None
        return (status.st_mtime_ns, status.st_size)

    def _read_settings(self):
        """The stored settings, or None while the file is there and cannot be read (v0.6.18, settings.read): said in
        the log once, by its error's class name alone, and once more when it is read again."""
        try:
            stored = policy.read(self.paths.settings_file)
        except policy.Unreadable as exc:
            if not self._settings_unread:
                self._settings_unread = True
                self.logger.info("the settings file could not be read (%s); the settings in force are kept, nothing "
                                 "is done on the defaults, and it is read again at the next tick", exc.reason)
            return None
        if self._settings_unread:
            self._settings_unread = False
            self.logger.info("the settings file was read again")
        return stored

    def refresh_settings(self, engine) -> bool:
        """Adopt settings edited while the watcher is running.

        Someone changing a preference expects it to take effect, not to have to restart
        a background process they never started by hand. Only policy is re-read, and it
        goes through the same validator as every other path, so an edit made with a text
        editor cannot do anything an edit made in the window could not.
        """
        # v0.6.11: the policy keys are asked every tick, the way the file's stamp is, and a Pause one
        # holds is made good before the tick whatever else changed.
        held = self._read_managed()
        stamp = self._settings_stamp()
        if stamp == self._settings_stamp_seen and held == self.managed:
            if engine is not None:
                self._managed_pause(engine)
            return False
        keys_changed = held != self.managed
        if keys_changed:
            self.logger.info("administrator's policy keys: %s", ", ".join(held.codes()) or "none")
            self.managed = held
        if stamp != self._settings_stamp_seen:
            # v0.6.18: a read that fails keeps the settings in force, and the stamp unseen so the next tick reads again.
            stored = self._read_settings()
            if stored is not None:
                self._settings_stamp_seen, self._stored, self._settings_good = stamp, stored, True
        values = managed.clamp(self._stored, held)
        if values == self.settings and not keys_changed:
            return False
        previous = self.settings.get("interface_language")
        self.settings = values
        if engine is not None:
            engine.apply_policy(self._stored, held)
            self._observe_only(engine)
            self._managed_pause(engine)
        from ..ui import popup
        popup.adopt_settings(values)
        if values.get("interface_language") != previous:
            from .. import interface
            l10n.set_preference(values.get("interface_language"))
            if self._tray is not None:
                # The icon's words change with the language. Nothing else about the icon
                # does, and nothing about recovery does at all.
                self._tray.set_strings(interface.catalog())
        self.logger.info("settings reloaded")
        return True

    def _notifier(self, source):
        """Turn an engine lifecycle event into a notification: the card, or a Windows toast.

        Two things are deliberately decided here rather than in the engine. The labels
        - a task's title, its project - are looked up at notification time, so the
        engine never acquires a display dependency and keeps working purely from the
        exact thread UUID. And whether an event is shown at all is read from the
        settings on every event, so turning notifications off takes effect at once
        instead of at the next restart.

        Since v0.6.5 the event is built into one Notice (notifier.build: the same mapping,
        event for event, that was written out here until then) and shown by exactly one
        route (notifier.deliver): the product's card beside the notification area when the
        icon's thread hosts it and Windows says a notification may pop, else today's toast,
        byte for byte. This runs on the Toasts thread, never on the tick path.
        """
        def announce(event, detail):
            if not policy.notification_enabled(self.settings, event):
                return False
            thread_id = detail.get("thread_id")
            try:
                identity = source.identity(thread_id)
            except Exception:
                identity = None     # an unnamed task is still worth announcing
            # v0.6.11: a needs-you notice carries the sound its person chose, if any (notify.py).
            sound = event == needsyou.EVENT and self.settings.get(needsyou.SOUND_FIELD) is True
            notice = notifier.build(event, detail, identity, sound=sound,
                                    destination=notifier.click_destination(self.settings, getattr(self, "_chat", 0)),
                                    stay=notice_kinds.chosen(self.settings))
            # v0.6.18: Open Codex beside its other buttons, where the edition's plug asked for it (_edition_notices).
            notice = notifier.with_open_codex(notice, getattr(self, "_open_codex", False))
            if notice is None:
                return False
            return App._deliver(self, notice, detail, inbox=self._inbox,
                                setting=self.settings.get(notifier.CARD_SETTING, True) is True)[1]
        return announce

    def _deliver(self, notice, detail, **route):
        """notifier.deliver, told first to a plug that wants it (P20, v0.6.19, notifier.told); a stand-in has NULL's."""
        getattr(self, "plug", guard(None)).notice(lambda: notifier.told(notice, detail, self.worker_store))
        return notifier.deliver(notice, **route)

    def _watcher_notice(self, event, detail, *, final=False):
        """A notice about the watcher itself (v0.6.11: the memory guard's, memguard.py; v0.6.12: the power
        action's, runtime/afterwork.py, which no switch silences), under the notifications switch alone. Queued off the tick path like any other; but a `final` one - the
        watcher is stopping - is Windows' own toast, raised before it goes: the card lives on the icon's
        thread, which ends with this watcher, and a toast outlives it in the notification center."""
        if final:
            return self._show_watcher_notice(event, detail, final=True)
        if getattr(self, "_watcher_toasts", None) is None:
            self._watcher_toasts = App._toasts(self, self._show_watcher_notice)
        return self._watcher_toasts(event, detail)

    def _toasts(self, show) -> Toasts:
        """A queue of notifications of this watcher's, waited for as it ends (`_finish_notices`)."""
        made = Toasts(show, self.logger)
        self._toast_queues = [*getattr(self, "_toast_queues", ()), made]
        return made

    def _finish_notices(self) -> None:
        """The watcher is ending: what it has queued and not shown yet, and what its card hands back as the icon goes, is
        raised before the process ends - their threads end with it - for at most LAST_NOTICES_SECONDS in all. Called once
        the icon is gone, so each of them goes out as Windows' toast."""
        from .. import notice_window
        deadline = time.monotonic() + LAST_NOTICES_SECONDS
        for made in getattr(self, "_toast_queues", ()):
            made.finish(deadline - time.monotonic())
        notice_window.finish_workers(deadline - time.monotonic())

    def _show_watcher_notice(self, event, detail, final=False):
        # v0.6.12: the power action's notices are raised whatever the notification switches say - the
        # countdown's carries the promised way to stop it (Q8). Windows' Do not disturb may still hide one.
        if event not in notifier.POWER_EVENTS and not policy.notification_enabled(self.settings, event):
            return False
        notice = notifier.build(event, detail, destination=notifier.click_destination(self.settings),
                                stay=notice_kinds.chosen(self.settings))
        if notice is None:
            return False
        card = not final and self.settings.get(notifier.CARD_SETTING, True) is True
        return App._deliver(self, notice, detail, inbox=None if final else self._inbox, setting=card)[1]

    def _notice_action(self, uri):
        """A card's button, on a worker thread: what its toast button would do, done in process.

        Only an open URI for one of the window's pages, or a cancel of one exact interruption
        through the control layer with the toast's actor - or, since v0.6.16, where a click on the
        card itself goes, which may be the Codex app's link to its conversation; everything else is
        ignored (notifier.activate). What a cancel says afterwards goes out the way any notice does, and
        what the press did - or why it did nothing - is one line in this log, as the toast's is.
        """
        from ..ui import tray
        from ..control import Control
        return notifier.activate(uri, control=Control(self.paths, plug=self.plug),
                                 open_dashboard=lambda page: tray.open_dashboard(self.paths.home, page),
                                 announce=lambda notice: notifier.deliver(
                                     notifier.with_open_codex(notice, getattr(self, "_open_codex", False)),
                                     inbox=self._inbox,
                                     setting=self.settings.get(notifier.CARD_SETTING, True) is True),
                                 log=self.logger.info, open_link=notify.open_in_codex,
                                 stay=notice_kinds.chosen(self.settings),
                                 open_chat=lambda thread: tray.open_chat(self.paths.home, thread))

    def _demo(self):
        """Show me what happens (v0.6.11), asked from Diagnostics: one made-up card, on a worker thread
        (the presence checks are not the icon thread's to wait for), and only where a card may be shown
        now - never a toast (notifier.show_demo). The state, the engine and Codex are not touched."""
        def show():
            try:
                notifier.show_demo(notifier.build_demo(time.time()), inbox=self._inbox,
                                   setting=self.settings.get(notifier.CARD_SETTING, True) is True)
            except Exception as exc:
                self.logger.info("demo card not shown (%s)", type(exc).__name__)
        threading.Thread(target=show, name="demo", daemon=True).start()

    def mutex(self, timeout: float = 0.0) -> Mutex:
        return Mutex(str(self.paths.state_dir), timeout=timeout)

    def stop_event(self) -> StopEvent:
        return StopEvent(str(self.paths.state_dir))

    def wake_event(self) -> WakeEvent:
        return WakeEvent(str(self.paths.state_dir))

    def home_lock(self) -> HomeLock:
        if self.desktop_home is None:
            raise AdapterError("home_unavailable")
        return HomeLock(self.desktop_home, self.lock_dir)

    def _holds_desktop_home(self) -> bool:
        # A folder created or replaced after the lock was acquired cannot inherit its identity lock.
        held = self._home_lock
        return (held is not None and held.held and held.identity is not None
                and folderid.identity(self.desktop_home) == held.identity)

    def watcher_running(self) -> bool | None:
        """True/False, or None when the probe itself is unavailable."""
        try:
            with self.mutex(timeout=0.0):
                return False
        except AdapterError as exc:
            if str(exc) == "mutex_busy":
                return True
            return None

    # ------------------------------------------------------------------- run
    def _record_failure(self, label: str) -> None:
        # Class names only in the main log; the traceback goes to the rotating error log.
        exc_type = sys.exc_info()[0]
        self.logger.info("%s failed (%s); no submission was made", label, exc_type.__name__ if exc_type else "error")
        try:
            with self.paths.error_log.open("a", encoding="utf-8") as stream:
                stream.write(time.strftime("[%Y-%m-%d %H:%M:%S] ") + label + "\n")
                stream.write(traceback.format_exc())
            if self.paths.error_log.stat().st_size > 2_000_000:
                rotated = self.paths.error_log.with_suffix(".log.1")
                self.paths.error_log.replace(rotated)
        except OSError:
            pass


    def _start_tray(self, stop):
        """The icon, if the user wants one. A tray that cannot start costs the icon only."""
        if os.name != "nt" or not self.settings.get("show_tray", True):
            return None
        from .. import interface
        from ..ui import tray
        from ..control import Control
        home = self.paths.home

        def toggle(paused):
            Control(self.paths, plug=self.plug).set_enabled(bool(paused))

        icon = home / "antigravity-auto-resume.ico"
        if not icon.is_file():
            icon = config.PROJECT_ROOT / "assets" / "antigravity-auto-resume.ico"
        # The popup's names come through `list_pending`, which asks the same read-only
        # source the notifications use for a conversation's display name and nothing else.
        try:
            names = self.source()
        except Exception:
            names = None
        # The notification card lives on the icon's thread too (notice_window.CardStack): the
        # icon attaches the inbox once it hosts the card, a button on a card comes back to
        # `_notice_action` on a worker thread, and every notice the card took is ended once by
        # notifier.complete - its silent history copy, or today's toast if it was never seen.
        icon_tray = tray.Tray(icon_path=icon, strings=interface.catalog(), days=True,
                              on_open=lambda: tray.open_dashboard(home), on_toggle=toggle,
                              on_pending=lambda: tray.open_dashboard(home, "pending"),
                              on_stop=lambda: StopEvent(str(self.paths.state_dir)).signal(),
                              control=Control(self.paths, plug=self.plug), pending_source=names,
                              # v0.6.23: a row of its menu also names the row and the Dashboard's dialog to open for it.
                              on_dashboard=lambda row=None: tray.open_dashboard(home, "pending", row=row),
                              log=self.logger.info, inbox=self._inbox,
                              on_notice_action=self._notice_action,
                              on_notice_complete=notifier.complete,
                              demo_name=str(self.paths.state_dir), on_demo=self._demo,
                              edition=edition.shown(self.plug))
        if not icon_tray.start():
            return None
        self._tray = icon_tray
        return icon_tray

    def _update_tray(self, icon_tray, store):
        from ..ui import tray
        try:
            snapshot = tray.snapshot_from(store, time.time())
            # P10: what the edition's plug adds to what the icon draws from, under its one key.
            # The icon draws nothing from it yet; the standard edition adds nothing at all.
            added = self.plug.surface(Surface.TRAY, dict(snapshot))
            if added is not DEFER:
                snapshot[EXTRA] = added
            self._edition_notices(added)
            # v0.6.26: and whether the watcher's own judge found that recovery cannot work here (WatchLoop._self_check),
            # after the plug was asked, so it sees what it always saw.
            snapshot["blocked"] = (getattr(self, "_self_check_written", None) or {}).get("blocked") is not None
            icon_tray.update(snapshot)
        except Exception:
            pass

    def _edition_surface(self, store):
        """What the edition's plug adds to the icon's snapshot, read where there is no icon (v0.6.18): the notices
        it asks for and the buttons it adds are a watcher's, not the icon's - Windows' toast shows them where no card
        can. The standard edition's plug adds nothing, and is not asked."""
        from ..ui import tray
        try:
            if self.plug.null:
                return
            self._edition_notices(self.plug.surface(Surface.TRAY, dict(tray.snapshot_from(store, time.time()))))
        except Exception:
            pass
