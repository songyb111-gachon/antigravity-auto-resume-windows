"""Installing, uninstalling, the diagnostics bundle, and putting the state back a version.

Each of these changes the machine rather than the state, which is why they are together and
apart from the commands that read.
"""
from __future__ import annotations

import json
import os
from pathlib import Path

from .. import addremove, config, edition, notify, settings, shortcut, startup
from ..app import EXIT_ERROR, EXIT_OK, App
from ..domain.plug import DamagedPlug, Edition
from ..store import LegacyStore, StoreError, downgrade_state
from ..windows import AdapterError
from .base import CliError, _app, _open_state, _print


def cmd_install(args) -> int:
    app = _app(args)
    # Reads one setting; while an older watcher still owns the state it is read through
    # that watcher's schema, and the upgrade happens when a current watcher starts.
    with _open_state(app) as store:
        enabled = store.settings()["enabled"]
    _print("owned state directory : %s" % app.paths.state_dir)
    _print("owned log directory   : %s" % app.paths.logs_dir)
    if getattr(args, "edition_from", None):
        _edition_changed(app, Edition(args.edition_from))
    # The installer has read it by now (build/install/install.ps1): which edition was uninstalled here says nothing
    # once a program is installed again, and a later install must not take an old one for the last word.
    _forget_edition_left(app.paths)
    if args.startup:
        # Always register the home actually in effect. Passing it only when it came from
        # --home would let ANTIGRAVITY_AUTO_RESUME_HOME silently drop out at login, pointing the
        # autostarted watcher at a different state DB *and* a different single-instance mutex.
        command = startup.command_line(app.paths.entry_script, app.paths.home,
                                       launcher=startup.watcher_python(app.paths.home))
        changed = startup.install(command)
        app.logger.info("login autostart %s", "registered" if changed else "already registered")
        _print("login autostart       : %s" % ("registered" if changed else "already registered (unchanged)"))
        _print("  %s" % command)
    else:
        _print("login autostart       : not requested (use install --startup to opt in)")
    if app.settings.get("notifications", True):
        try:
            icon = app.paths.icon_file if app.paths.icon_file.is_file() else None
            startup.register_aumid(icon)
            # Windows will not DISPLAY a toast from an unpackaged application until a
            # Start Menu shortcut carries the same AppUserModelID - without it the
            # platform accepts and logs the toast and then draws nothing. Measured, not
            # assumed. The same entry is how a user opens settings from Windows.
            # Prefer the settings window: the Start Menu entry should open something a
            # person can use, not a headless command. It also carries the AUMID that
            # makes Windows display our notifications at all.
            shortcut.install(**_what_the_entry_opens(app.paths))
            _print("notification sender   : %s" % startup.AUMID_DISPLAY_NAME)
            _print("start menu entry      : %s" % shortcut.shortcut_path().name)
        except (startup.StartupError, shortcut.ShortcutError) as exc:
            _print("notification sender   : unavailable (%s)" % exc)
        # Without this the notification's "Don't resume" button has no handler. It is a
        # per-user class registration only, and uninstall removes it again.
        try:
            command = startup.protocol_command_line(app.paths.entry_script, app.paths.home,
                                                    launcher=startup.watcher_python(app.paths.home))
            changed = startup.install_protocol(command)
            _print("notification action   : %s" % ("registered" if changed else "already registered (unchanged)"))
        except startup.StartupError as exc:
            _print("notification action   : unavailable (%s)" % exc)
    else:
        _print("notification action   : notifications are disabled in settings")
    _print("auto-resume is %s; use `enable` then `run`." % ("enabled" if enabled else "disabled"))
    return EXIT_OK


def _what_the_entry_opens(paths) -> dict:
    """What the Start Menu entry, and a shortcut on the Desktop, open and look like."""
    icon = paths.icon_file if paths.icon_file.is_file() else None
    window = paths.home / "AntigravityAutoResumeSettings.exe"
    if window.is_file():
        return {"target": window, "icon": icon, "description": "Antigravity Auto Resume Settings"}
    launcher = paths.home / "watcher-launcher.py"
    target = launcher if launcher.is_file() else paths.entry_script
    arguments = " ".join(startup.quote_argument(argument) for argument in
                         (*startup.NO_REMOTE_DEBUG, str(target), "--home", str(paths.home), "status"))
    return {"target": startup.python_launcher(), "arguments": arguments, "icon": icon,
            "description": "Antigravity Auto Resume"}


def make_desktop_shortcut(paths) -> None:
    """This installation's shortcut on the Desktop: what the setup window's box, or -DesktopShortcut, asked for."""
    try:
        opens = _what_the_entry_opens(paths)
    except startup.StartupError as exc:
        raise shortcut.ShortcutError(str(exc)) from None
    shortcut.install_desktop(paths.home, **opens)


def tell_edition_changed(paths, previous: Edition) -> tuple[Edition, bool]:
    """Tell the new edition's plug that it replaces `previous`: returns `(edition, changed)`.

    Only the new edition knows what that means for it - entering the advanced edition turns
    every capability off, whatever an earlier advanced installation had left on - so its plug
    is told, once, here. The standard edition's plug has nothing to do. An advanced package
    that cannot be loaded cannot be told, and the change is refused rather than left half made:
    whatever it would have turned off would still be on the day it loads."""
    plug = edition.plug(paths)
    if isinstance(plug, DamagedPlug):
        raise CliError("the advanced package could not be loaded (%s); the edition change "
                       "was not completed" % plug.reason)
    if plug.edition == previous:
        return plug.edition, False
    try:
        plug.edition_changed(previous)
    except Exception:
        raise CliError("the %s edition could not be set up after the change" % plug.edition) from None
    return plug.edition, True


def _edition_changed(app, previous: Edition) -> None:
    """The installer has replaced an installation of edition `previous` with this one."""
    current, changed = tell_edition_changed(app.paths, previous)
    if not changed:
        _print("edition               : %s (unchanged)" % current)
        return
    app.logger.info("edition changed from %s to %s", previous, current)
    _print("edition               : %s (was %s)" % (current, previous))


def _note_edition_left(paths) -> None:
    """Say, beside the state an uninstall keeps, which edition it took away (v0.6.16).

    The program goes and config/ stays, so nothing else says which edition ran here last. The installer reads this
    (build/install/install.ps1) when it installs the advanced edition over advanced state with no program in the
    home: the advanced edition here means the same edition is coming back, and its choices stay as an update keeps
    them (K2, as the owner amended it on 2026-10-18); the standard edition, or nothing written - an uninstall by an
    older version - means the advanced edition is entered, and every capability starts off. A failed write is said
    and leaves the cautious reading."""
    target = paths.edition_left_file
    if not paths.owns(paths.state_dir) or config.is_link(target) or not paths.confined(target.parent):
        return
    temporary = paths.state_dir / ("edition-left.%d.tmp" % os.getpid())
    try:
        temporary.write_text(edition.name().value + "\n", encoding="ascii")
        os.replace(temporary, target)
    except OSError:
        _print("warning: could not note which edition was uninstalled; reinstalling it starts its features off")
        try:
            temporary.unlink()
        except OSError:
            pass


def _forget_edition_left(paths) -> None:
    """Take _note_edition_left's note away, as every install does once the installer has read it."""
    target = paths.edition_left_file
    try:
        if target.is_file() and not config.is_link(target) and paths.confined(target):
            target.unlink()
    except OSError:
        pass


def _note_sign_in_on(paths) -> None:
    """Before the Run value goes: record that this installation started at sign-in.

    install.ps1 writes the choice down from what uninstall prints once it ends, so a
    restart between removing the Run value and that write lost it, and a retried
    uninstall found no value and wrote `off`."""
    target = paths.state_dir / "sign-in-left.txt"
    if not paths.owns(paths.state_dir) or config.is_link(target) or not paths.confined(target.parent):
        return
    try:
        with open(target, "wb") as handle:
            handle.write(b"on\r\n")
            handle.flush()
            os.fsync(handle.fileno())
    except OSError:
        pass


def cmd_uninstall(args) -> int:
    paths = config.Paths(args.home)
    removed = []
    foreign_autostart = None
    keep_state = getattr(args, "keep_state", False)

    # Stop the watcher and refuse to go on unless it is *definitely* gone. This has to
    # be the first thing, before a single registration is touched: it used to sit after
    # the autostart value, the notification identity, the Start Menu entry and the toast
    # handler had all been deleted, so the abort left an installation that still ran and
    # still had pending recoveries but no longer started at sign-in and could no longer
    # draw a notification - while printing "aborted before deleting any state", which
    # was true only of *state*, and the README promised more than that.
    app = App(paths, console=False, enable_logging=False)
    from ..control.watcher import deliver_stop
    deliver_stop(app.stop_event().signal, app.watcher_running, timeout=15.0, interval=0.25)
    # Tri-state probe: only a definite False permits deletion. 'unknown' fails CLOSED.
    running = app.watcher_running()
    if running is not False:
        _print("a watcher is still running" if running else "watcher state could not be verified")
        _print("uninstall aborted before removing anything; stop the watcher and retry")
        return EXIT_ERROR

    try:
        # Only ever unregister OUR OWN autostart. A second installation (a different
        # checkout, or the Codex plugin) registers a different command, and deleting
        # that one would silently stop a watcher this uninstall does not own.
        value = startup.current_value()
        if value is None:
            pass
        elif startup.belongs_to(value, paths.home):
            if keep_state:
                _note_sign_in_on(paths)
            if startup.uninstall():
                removed.append("login autostart value")
        else:
            foreign_autostart = value
    except startup.StartupError as exc:
        _print("warning: %s" % exc)
    # The notification identity and the Start Menu shortcut are one registration in two
    # places, and both are per-user singletons at fixed locations - so a second copy of
    # this tool overwrites them rather than adding its own. They get the same ownership
    # check the autostart gets, for the same reason: removing them would leave the other
    # installation running and silently unable to show a notification ever again.
    try:
        owner = startup.notification_identity_owner(paths.home)
    except startup.StartupError as exc:
        _print("warning: %s" % exc)
        owner = False
    if owner is False:
        _print("kept the notification identity and Start Menu entry: they belong to a "
               "different installation")
    else:
        try:
            if startup.unregister_aumid():
                removed.append("notification sender identity")
        except startup.StartupError as exc:
            _print("warning: %s" % exc)
        if shortcut.uninstall():
            removed.append("start menu entry")
    # Not a per-user singleton, so not the check above: whose it is is read from the shortcut itself.
    try:
        if shortcut.uninstall_desktop(paths.home):
            removed.append("desktop shortcut")
    except shortcut.ShortcutError as exc:
        _print("warning: %s" % exc)
    try:
        registered = startup.protocol_value()
        if registered and startup.belongs_to(registered, paths.home):
            if startup.uninstall_protocol():
                removed.append("notification action registration")
        elif registered:
            _print("kept the antigravity-auto-resume: protocol: it points at a different installation")
    except startup.StartupError as exc:
        _print("warning: %s" % exc)
    # The entry in Add or remove programs goes the same way: only the one that names this installation. Not when
    # the installer asked to keep it: it removes the entry itself after the last removal has succeeded.
    try:
        if not os.environ.get(addremove.KEEP_ENTRY_ENV) and addremove.unregister(paths.home):
            removed.append("entry in Add or remove programs")
    except startup.StartupError as exc:
        _print("warning: %s" % exc)
    # Any file handlers from an earlier command in this process must be closed first.
    import logging
    for logger_name in ("antigravity_auto_resume",):
        for handler in list(logging.getLogger(logger_name).handlers):
            logging.getLogger(logger_name).removeHandler(handler)
            handler.close()
    # `--keep-state` is what the installer's ordinary uninstall uses. Settings and pending
    # recoveries are the user's, not the program's: removing them by default made a plain
    # uninstall/reinstall silently lose everything that was waiting to resume, while the
    # installer said in the same breath that they had been kept.
    # The advanced edition's directory goes before config/, which holds it, so each is empty
    # when its turn comes. It is there only in an installation that has been advanced; a link
    # or a junction in its place is not considered at all (config.owned_advanced_files).
    edition_state = [] if config.is_link(paths.advanced_dir) else [paths.advanced_dir]
    considered = (([] if args.keep_logs else [paths.logs_dir])
                  + ([] if keep_state else edition_state + [paths.state_dir]))
    owned_dirs = [d for d in considered if paths.owns(d)]
    skipped = [d for d in considered if d.is_dir() and not paths.owns(d)]
    targets = ([] if keep_state else list(paths.owned_state_files()) + paths.owned_account_files())
    # v0.6.22: the advanced edition's saved sign-ins go with the settings, deepest folder first (config.owned_account_dirs).
    owned_dirs = ([] if keep_state else paths.owned_account_dirs()) + owned_dirs
    if not args.keep_logs:
        targets += list(paths.owned_log_files())
    for path in targets:
        try:
            # Never follow a link/junction out of the owned home when deleting.
            if path.is_file() and not config.is_link(path) and paths.confined(path):
                path.unlink()
                removed.append(str(path))
        except OSError:
            _print("warning: could not delete %s" % path)
    for directory in owned_dirs:
        try:
            if directory.is_dir() and not any(directory.iterdir()):
                directory.rmdir()
        except OSError:
            pass
    _print("removed: %s" % (", ".join(removed) if removed else "nothing (already clean)"))
    if keep_state:
        _note_edition_left(paths)
        _print("kept your settings and pending recoveries in %s" % paths.state_dir)
    for directory in skipped:
        _print("skipped %s (no provenance marker; not created by this tool, nothing deleted there)" % directory)
    if foreign_autostart:
        _print("kept the login autostart value: it starts a different installation, not this one")
        _print("  %s" % foreign_autostart)
    _print("Antigravity files and repositories were not touched")
    return EXIT_OK


def cmd_diagnostics(args) -> int:
    from .. import checkup, control, diagnostics, ownreport
    paths = config.Paths(args.home)
    target = Path(args.out) if args.out else Path.cwd() / diagnostics.default_name()
    try:
        surface = control.Control(paths)
        written = diagnostics.write(surface, target, check=checkup.for_bundle(surface),
                                    report=ownreport.for_bundle(paths),
                                    local=ownreport.local_for_bundle(paths))
    except FileExistsError as exc:
        raise CliError(str(exc)) from None
    _print("diagnostics written to %s" % written)
    _print("ids are aliases and paths are removed; read the file before sharing it")
    return EXIT_OK


# downgrade-state --stop-watcher: the watcher did not let go of its mutex within STOP_WAIT_SECONDS
# of being asked to stop. Nothing was converted. The number `run` exits with when another watcher
# holds that mutex (EXIT_BUSY), for the same fact.
EXIT_WATCHER_RUNNING = 3
# As long as a wait for the watcher's mutex may be (win/sync.py caps it there).
STOP_WAIT_SECONDS = 60.0


def cmd_downgrade_state(args) -> int:
    """Rewrite the state so an older release can read it - schema 4 for v0.6.11 to v0.6.14,
    schema 3 for v0.6.0 to v0.6.10, schema 2 for v0.5 - keeping every record.

    Needs the watcher stopped: it runs only while holding the watcher's mutex, so a
    watcher cannot be writing rows while their schema changes. Deleting the state is
    never the way back - it would forget which failures were already cancelled,
    exhausted or possibly sent, and which conversations were switched off.

    With --stop-watcher (the bootstrap's -Pick) it asks a running watcher to stop and waits
    for it instead (`_downgrade_stopping_watcher`).
    """
    app = _app(args)
    target = args.to
    if getattr(args, "stop_watcher", False):
        return _downgrade_stopping_watcher(app, target)
    try:
        with app.mutex(timeout=0.0):
            result = downgrade_state(app.paths.state_dir, target)
    except AdapterError:
        _print("the watcher is running; stop it first (stop), then run this again")
        return EXIT_ERROR
    if not result["changed"]:
        _print("the state is already schema %d or older; nothing to do" % target)
        return EXIT_OK
    app.logger.info("state downgraded to schema %d (%d records kept)", target, result["rows"])
    _print("state rewritten as schema %d; %d records kept, and a copy of the previous state "
           "was saved beside it" % (target, result["rows"]))
    # What the older release could not have kept as it was (store/downgrade.py, _to_v3).
    if result.get("made_final"):
        _print("%d continuation(s) already handed to Antigravity were marked final: the older release "
               "could not follow them, and never sends them again" % result["made_final"])
    if result.get("extra_home_rows"):
        _print("%d record(s) of other Codex homes were kept, and none of them is waiting any more: the "
               "older release watches one home" % result["extra_home_rows"])
    if result.get("conversations_off"):
        _print("%d conversation(s) were switched off because they waited for you to say so; "
               "switch them back on in the older release to let them resume"
               % result["conversations_off"])
    if result.get("unfollowed_off"):
        _print("%d conversation(s) were switched off because Antigravity may still deliver a continuation "
               "the older release could not follow, and it would take a failure of that one for a new "
               "task; switch them back on in the older release when you want them to resume"
               % result["unfollowed_off"])
    if result.get("observe_only_paused"):
        _print("observe-only became a pause: resume recovery in the older release when you "
               "want it to send")
    _print("install the older release now; starting this version's watcher again upgrades "
           "the state again")
    return EXIT_OK


def _downgrade_stopping_watcher(app, target: int) -> int:
    """downgrade-state --stop-watcher: ask the watcher to stop, wait for its mutex at most
    STOP_WAIT_SECONDS, convert, and say what happened on one closed line - the bootstrap reads it,
    and holds it to the exit code:

        downgrade: converted <rows> <made_final> <conversations_off> <unfollowed_off> <0|1>   0
        downgrade: nothing          the state is already that schema or older              0
        downgrade: watcher-running  it did not stop in time; nothing was converted        3
        downgrade: failed           the state could not be converted, and is as it was    1

    The watcher is asked to stop with its stop event and never killed: one still running at the
    end of the wait goes on running, asked. The last field of `converted` is whether Observe only
    became a pause."""
    from ..control.watcher import deliver_stop
    asked = deliver_stop(app.stop_event().signal, app.watcher_running, timeout=STOP_WAIT_SECONDS, interval=0.25)
    if asked["signalled"]:
        app.logger.info("downgrade-state asked the watcher to stop")
    try:
        # The wait was the one above; a watcher still holding the mutex after it is not waited for twice.
        with app.mutex(timeout=STOP_WAIT_SECONDS if asked["stopped"] else 0.0):
            result = downgrade_state(app.paths.state_dir, target)
    except AdapterError as exc:
        if str(exc) == "mutex_busy":
            _print("downgrade: watcher-running")
            return EXIT_WATCHER_RUNNING
        _print("downgrade: failed")
        return EXIT_ERROR
    except StoreError:
        _print("downgrade: failed")
        return EXIT_ERROR
    if not result["changed"]:
        _print("downgrade: nothing")
        return EXIT_OK
    app.logger.info("state downgraded to schema %d (%d records kept)", target, result["rows"])
    _print("downgrade: converted %d %d %d %d %d" % (
        result["rows"], result.get("made_final", 0), result.get("conversations_off", 0),
        result.get("unfollowed_off", 0), 1 if result.get("observe_only_paused") else 0))
    return EXIT_OK
