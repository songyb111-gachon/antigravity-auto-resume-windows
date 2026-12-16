"""Watcher state and the Antigravity Desktop relay it uses."""
from __future__ import annotations

import json
import os
from pathlib import Path

from .. import config, machine, startup
from ..app import EXIT_ERROR, EXIT_OK
from ..antigravity import paths as desktop, usage
from ..compat import desktopdata
from ..compat.views import desktop_view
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


# Where the app's version was read (compat/probes.py SOURCES).
_FOUND = {"running": "running app", "default_folder": "default folder", "none": "not found"}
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


def _desktop_lines(app):
    """The local Desktop home, relay and history. Neither the app nor the CLI is started."""
    home = app.desktop_home
    yield "Antigravity home : %s" % (home or "unavailable"), home is None
    view = desktop_view(app.paths, home, relay_state=app.relay_status())
    state, identity = view["relay"], view["identity"]
    yield "Desktop relay    : %s (%s)" % (state, "reachable" if view["relay_reachable"] else "not reachable"), False
    identity_word = "pid %d, started %s" % (identity[0], format_local(identity[1])) if identity else "unavailable"
    # With the app's version, the word the engine's gate reads for it and the data that said it (compat/desktopdata.py):
    # one check of the doctor's count (DOCTOR_CHECKS), as the app's version always was.
    data = view["compatibility_data"]
    yield ("relay identity   : %s\nAntigravity app  : %s\nQuota CLI (agy)  : %s\ncompatibility    : %s (data %s%s)"
           "\nreported         : %s" %
           (identity_word, ("Antigravity %s (%s)" % (view["version"], _FOUND[view["version_source"]])
                            if view["version"] else "unavailable (%s)" % _FOUND[view["version_source"]]),
            "found" if view["agy_found"] else "not found", view["compatibility"], data["source"],
            " #%d" % data["sequence"] if data["sequence"] is not None else "",
            _reported_words(view))), False
    if home is None or not desktop.summaries_db(home).is_file():
        yield "local history    : unavailable", False
    else:
        try:
            app.source().conversations()
        except Exception as exc:
            yield "local history    : FAIL (%s)" % type(exc).__name__, True
        else:
            yield "local history    : readable", False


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
    for done, (line, failed_check) in enumerate(_desktop_lines(app), start=1):
        (fail if failed_check else _print)(line)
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
        view = desktop_view(app.paths, app.desktop_home, relay_state=app.relay_status())
        _print(json.dumps(view, indent=2, ensure_ascii=False, allow_nan=False))
    else:
        for line, _ in _desktop_lines(app):
            _print(line)
    return EXIT_OK
