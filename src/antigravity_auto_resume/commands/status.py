"""Watcher state and the Antigravity Desktop relay it uses."""
from __future__ import annotations

import json
import os
import time
from pathlib import Path

from .. import config, l10n, machine, startup
from ..app import EXIT_ERROR, EXIT_OK
from ..antigravity import paths as desktop, usage
from ..compat import desktopdata
from ..compat.views import desktop_view
from ..domain.compat_vocabulary import CompatState
from ..domain.plug import Surface
from ..logbook import format_local
from ..store import StoreError
from ..windows import AdapterError, WakeEvent, resource_users
from .base import _app, _now, _print, progress
from .records import _record_view


def _edition_line(plug):
    """The edition badge for the status line, or None in the standard edition.

    The standard edition's plug is NULL, so this returns None and the status prints no edition
    line at all - it is exactly what it was. An advanced installation shows its badge and, when
    its package loaded, how many capabilities are armed, read from the plug's own status surface
    (the `on` field get_status carries under `advanced`); one whose package could not be loaded
    shows only its badge, which already says so.
    """
    if plug.null:
        return None
    fields = plug.surface(Surface.STATUS, {})
    on = fields.get("on") if isinstance(fields, dict) else None
    return "%s (%d armed)" % (plug.badge, on) if isinstance(on, int) else plug.badge


def cmd_status(args) -> int:
    app = _app(args)
    with app.open_store() as store:
        settings = store.settings()
        counts = store.status_counts()
        pending = store.pending()
    running = app.watcher_running()
    _print("auto-resume      : %s" % ("ENABLED" if settings["enabled"] else "disabled"))
    if settings["enabled"]:
        _print("enabled since    : %s" % format_local(settings["armed_at"]))
    _print("watcher          : %s" % {True: "running", False: "not running", None: "unknown"}[running])
    # The edition badge, only where it says something: the standard edition's plug is NULL and
    # adds no line, so a standard status is exactly what it always was (decision C12).
    edition_line = _edition_line(app.plug)
    if edition_line is not None:
        _print("edition          : %s" % edition_line)
    try:
        value = startup.current_value()
        _print("login autostart  : %s" % ("registered" if value else "not registered"))
    except startup.StartupError:
        _print("login autostart  : unavailable")
    for line, _ in _desktop_lines(app):
        _print(line)
    _print("pending          : %d" % len(pending))
    for state in sorted(counts):
        _print("  %-22s %d" % (state, counts[state]))
    _print("lookback         : %.1f h" % app.settings["detection_lookback_hours"])
    _print("state file       : %s" % (app.paths.state_dir / "state.sqlite"))
    _print("log file         : %s" % app.paths.log_file)
    return EXIT_OK


# The health check's checks, counted for the setup window's bar during installation.
DOCTOR_CHECKS = 8
PROBLEM = "health check     : problem - "
# v0.6.26's rule (update resilience, proposal 8): the app simply closed is no failure - its relay starts and ends with it,
# and recoveries wait until it opens - and the line that says so says it is not a problem.
CLOSED_APP = "not a problem while Antigravity is closed: recoveries wait until it opens"
# The app runs and its relay does not: nothing can be sent, as when Codex Auto Resume could not match the app's server.
NO_RELAY = "Antigravity is running without it: restart Antigravity, and check that the plugin is turned on there"
# A home with no conversation yet has no list of them either: no failure. One with a conversation and no list is.
HISTORY_NOT_YET = "not created yet (Antigravity makes it with the first conversation)"
NO_HISTORY = "conversations are there, but the list of them is missing"
# How long the health check waits for the relay of a running app. Antigravity starts a plugin just put in place within a
# second and its plugins about nine seconds after its own start (plans/MEASUREMENTS.md, Checks 6 and 10), so a check that
# ran right after setup, or right after the app, would call a relay on its way a missing one.
RELAY_WAIT, RELAY_LOOK = 15.0, 0.5


# Where the app's version was read (compat/probes.py SOURCES).
_FOUND = {"running": "running app", "default_folder": "default folder", "none": "not found"}
# The compatibility words of a version nothing is sent to, which were a failure here in v0.6.26 too.
_HELD = (CompatState.INCOMPATIBLE, CompatState.FAILED_HERE)
# Said after every Reported line that says something, whichever state it is in.
_REPORTED_QUALIFIER = " (others' reports; changes nothing)"


def _reported_words(view) -> str:
    """What other people's filed reports add up to for the Antigravity Desktop version a view names, in one line.
    Counts of reports, beside the version and never a verdict: nothing reads them to decide, and the line says so."""
    reported = view.get("reported") if isinstance(view, dict) else None
    reported = reported if isinstance(reported, dict) else {}
    state = reported.get("state")
    if state == "reported":
        counts = {name: reported.get(name) if isinstance(reported.get(name), int) else 0
                  for name in ("worked", "failed", "neither", "both")}
        text = "worked %(worked)d, failed %(failed)d, neither %(neither)d" % counts
        if counts["both"] > 0:
            text += ", counted in both %(both)d" % counts
        return text + _REPORTED_QUALIFIER
    if state == "none_yet":
        return "none yet" + _REPORTED_QUALIFIER
    if state == "rejected":
        return "could not be read" + _REPORTED_QUALIFIER
    return "-"


def _relay_awaited(app, view) -> None:
    """Where the app runs and its relay is not on, look again for RELAY_WAIT; `view` then says the relay found."""
    until = time.monotonic() + RELAY_WAIT
    while view["version_source"] == "running" and not view["relay_reachable"] and time.monotonic() < until:
        time.sleep(RELAY_LOOK)
        state, identity = app.relay_status()
        view.update(relay=state, relay_reachable=state == "on",
                    identity=list(identity) if identity is not None else None)


def _has_conversation(home: Path) -> bool:
    """Whether a conversation is saved in this home; True too where that cannot be told."""
    try:
        with os.scandir(home / "conversations") as entries:
            return any(entry.name.endswith(".db") for entry in entries)
    except FileNotFoundError:
        return False
    except OSError:
        return True


def _desktop_lines(app, *, wait=False):
    """(line, problem) for the local Desktop home, relay, app and history; `problem` is the words of what fails here, or
    None. What fails is what failed in Codex Auto Resume: an app that runs and cannot be reached, a version nothing is
    sent to, and a history that cannot be read - never an app that is simply closed. Neither the app nor the CLI is
    started. `wait` gives the relay of a running app a moment (the health check's)."""
    home = app.desktop_home
    line = "Antigravity home : %s" % (home or "unavailable")
    yield line, line if home is None else None
    view = desktop_view(app.paths, home, relay_state=app.relay_status(), agy_exe=app.agy_exe)
    if wait:
        _relay_awaited(app, view)
    state, identity = view["relay"], view["identity"]
    missing = not view["relay_reachable"] and view["version_source"] == "running"
    line = "Desktop relay    : %s (%s)" % (state, "reachable" if view["relay_reachable"] else
                                           "not reachable; " + (NO_RELAY if missing else CLOSED_APP))
    yield line, line if missing else None
    identity_word = "pid %d, started %s" % (identity[0], format_local(identity[1])) if identity else "unavailable"
    # With the app's version, the word the engine's gate reads for it and the data that said it (compat/desktopdata.py):
    # one check of the doctor's count (DOCTOR_CHECKS), as the app's version always was.
    data = view["compatibility_data"]
    yield ("relay identity   : %s\nAntigravity app  : %s\nQuota CLI (agy)  : %s\ncompatibility    : %s (data %s%s)"
           "\nreported         : %s" %
           (identity_word, ("Antigravity %s (%s)" % (view["version"], _FOUND[view["version_source"]])
                            if view["version"] else "unavailable (%s)" % _FOUND[view["version_source"]]),
            "found" if view["agy_found"] else "not found\n                   "
            + l10n.text("desktop.agy_missing", l10n.DEFAULT), view["compatibility"], data["source"],
            " #%d" % data["sequence"] if data["sequence"] is not None else "",
            _reported_words(view))), (
        "compatibility    : %s (nothing is sent to this version)" % view["compatibility"]
        if view["compatibility"] in _HELD else None)
    if home is None:
        yield "local history    : unavailable", None        # the home's own line already failed
    elif not desktop.summaries_db(home).is_file():
        if _has_conversation(home):
            line = "local history    : FAIL (%s)" % NO_HISTORY
            yield line, line
        else:
            yield "local history    : " + HISTORY_NOT_YET, None
    else:
        try:
            app.source().conversations()
        except Exception as exc:
            line = "local history    : FAIL (%s)" % type(exc).__name__
            yield line, line
        else:
            yield "local history    : readable", None


def _autostart_line():
    """(ok, line) for the Run value that starts the watcher at sign-in: not registered (a choice, not a failure),
    registered, or registered with its interpreter or its launcher gone - which starts nothing at the next sign-in."""
    try:
        value = startup.current_value()
        if not value:
            return True, "autostart        : not registered"
        argv = startup.parse_command(value)
        script = startup.script_index(argv)
        missing = [part for part in (argv[:1] + argv[script:script + 1]) if not Path(part).exists()]
        if missing:
            return False, "autostart        : registered, but %s is missing (run install again)" % (
                "its interpreter" if argv and missing[0] == argv[0] else "its launcher")
        return True, "autostart        : registered"
    except (startup.StartupError, OSError, IndexError) as exc:
        return True, "autostart        : unavailable (%s)" % type(exc).__name__


def cmd_doctor(args) -> int:
    app = _app(args)
    # v0.6.26: every failing line, so the last one can name the first (PROBLEM), which the installer's last word repeats.
    failed = []

    def fail(line):
        failed.append(line)
        _print(line)
    for done, (line, problem) in enumerate(_desktop_lines(app, wait=True), start=1):
        _print(line)
        if problem is not None:
            failed.append(problem)
        progress("check", done, DOCTOR_CHECKS)
    running = app.watcher_running()
    _print("watcher mutex    : %s" % {True: "held by a running watcher", False: "free", None: "unavailable"}[running])
    progress("check", 5, DOCTOR_CHECKS)
    safe, _ = usage.ai_credits_spend_prevented()
    _print("credit safety    : %s" % ("after the recorded quota reset" if safe is True else "unknown; recovery waits"))
    progress("check", 6, DOCTOR_CHECKS)
    # The notification's button goes through a registered URL protocol. If its target has
    # gone - an installation moved, or a temporary home that no longer exists - the button
    # silently does nothing, and nothing else in the product would ever mention it.
    try:
        registered = startup.protocol_value()
        if not registered:
            _print("notification action: not registered (the button would do nothing)")
        else:
            argv = startup.parse_command(registered)
            script = startup.script_index(argv)
            target = Path(argv[script]) if len(argv) > script else None
            if target is not None and not target.exists():
                fail("notification action: registered, but its target is missing")
                _print("                     re-run install to point it at this installation")
            else:
                _print("notification action: registered")
    except startup.StartupError as exc:
        _print("notification action: unavailable (%s)" % exc)
    progress("check", 7, DOCTOR_CHECKS)
    # v0.6.26, with the other registration: whether the watcher starts at the next sign-in (U5) - a Run value whose
    # interpreter or launcher is gone starts nothing, and nothing else would say so.
    good, line = _autostart_line()
    (_print if good else fail)(line)
    progress("check", 8, DOCTOR_CHECKS)
    if failed:
        _print(PROBLEM + " ".join(failed[0].split()))
    return EXIT_ERROR if failed else EXIT_OK


def cmd_compat(args) -> int:
    """Current Desktop facts: the home, the relay, the app's version and `agy`; or an offline import of the
    compatibility data, as the Diagnostics refresh makes it."""
    app = _app(args)
    if args.import_file:
        result = desktopdata.import_desktop_data(app.paths, args.import_file)
        if not result["imported"]:
            _print("refused: %s; the compatibility data was left as it was" % result["reason"])
            return EXIT_ERROR
        try:
            WakeEvent(str(app.paths.state_dir)).signal()      # a running watcher reads it now, not at its next look
        except Exception:
            pass
        _print("imported compatibility data #%d" % result["sequence"])
        return EXIT_OK
    if args.json:
        view = desktop_view(app.paths, app.desktop_home, relay_state=app.relay_status(), agy_exe=app.agy_exe)
        _print(json.dumps(view, indent=2, ensure_ascii=False, allow_nan=False))
    else:
        for line, _ in _desktop_lines(app):
            _print(line)
    return EXIT_OK
