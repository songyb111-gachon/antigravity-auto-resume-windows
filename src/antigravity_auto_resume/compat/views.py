"""The view of this Desktop setup a reader - the window, the panel, the command line - may see.

Until the Antigravity port this module built the Codex Compatibility Registry's report and the views of it. The
registry left the standard edition with Codex (the advanced edition keeps its own copy); the Desktop view says what
can be told of the Antigravity Desktop here - its home, the relay, the app's version and where it was read
(the running app's executable or the default folder's), `agy` - and, since the
maintainer's word of 2026-12-14, the Desktop compatibility data's word for that version and which data said it
(compat/desktopdata.py): the word the engine's gate reads, so every surface says the gate's word (J13). No
executable is started to find any of it.
"""
from __future__ import annotations

import os
from pathlib import Path

from . import desktopdata, probes, reported

# A picture's capture (build/make_screenshots.py) pins the Desktop this view reports to the running app's, at the
# version it names, on every machine: the pictures are made on a PC whose own Desktop may be running, and a capture
# never looks at it - the window it photographs and the bridge that window starts are given this, as the offscreen
# render and the envelope are. Read by this view alone: the watcher's verdict (desktopdata.DesktopVerdict), the gate's
# word, never reads it. Anything but a version in the shape probes.desktop_version writes, or nothing, is the live
# choice.
STILL_DESKTOP = "ANTIGRAVITY_AR_STILL_DESKTOP"
# And its relay: "on", as beside a running Desktop whose plugin answers. No relay runs where a picture is made, and the
# running app with none reads as a plugin to check. Anything else, or nothing, reads the relay.
STILL_RELAY = "ANTIGRAVITY_AR_STILL_RELAY"


def _desktop_now():
    """(DesktopFound, version): the Desktop executable chosen now and its version, or a capture's pin of both."""
    still = os.environ.get(STILL_DESKTOP)
    if still and desktopdata.VERSION_KEY.fullmatch(still):
        return probes.DesktopFound(None, probes.RUNNING), still
    found = probes.find_desktop()
    return found, probes.desktop_version(found)


def reported_for(version) -> dict:
    """What other people's filed reports add up to for the Antigravity Desktop version a view names, for a
    person to read beside that version.

    Always every key, so each reply carries the same shape. Attached here, to what a reader is shown, and never
    to the watcher's verdict, which decides nothing about it: the watcher never reads Reported. Nor is it in the
    MCP summary (`mcp/server.py _status`), which stays codes only."""
    answer = reported.lookup(version)
    return dict(answer, state=str(answer["state"]))


def relay_word(view) -> str:
    """The relay's state as a person can act on it, the end of its `desktop.relay.` words - the Dashboard's rule
    (gui/DashboardCompat.cs RelayWord): on, unknown, and where it is off or its heartbeat is old, whether the app is closed
    (`app_closed`) or runs without this product's plugin answering (`no_answer`), as it does while the plugin is off."""
    state, source = view.get("relay", "unknown"), view.get("version_source")
    if source is None or state not in ("off", "stale"):
        return state
    return "no_answer" if source == probes.RUNNING else "app_closed"


def desktop_view(paths, home: Path | None, *, private: bool = True, relay_state=None,
                 agy_exe: Path | None = None) -> dict:
    """Facts about this Desktop setup, with the compatibility data's word for its version, and no executable start.

    `relay_state` is a (state, identity) the caller already read - the CLI's through its App, so the
    relay is read once and the same way as the watcher reads it; None reads it here, or takes a capture's pin.
    `agy_exe` is the `agy` a command named (`--agy-exe`)."""
    from ..antigravity import quota, relay

    if relay_state is None:
        relay_state = ("on", None) if os.environ.get(STILL_RELAY) == "on" else relay.relay_status(home=paths.home)
    state, identity = relay_state
    # Which executable the version is read from - the running app's, the default folder's, or none (probes.py) -
    # chosen once, and said with it.
    found, version = _desktop_now()
    view = {"home_found": home is not None and home.is_dir(),
            "relay": state, "relay_reachable": state == "on",
            "app": "Antigravity" if version is not None else None,
            "version": version, "version_source": found.source, "agy_found": quota.agy_path(named=agy_exe) is not None}
    view.update(desktopdata.desktop_compatibility(paths, version))
    view["reported"] = reported_for(version)
    if private:
        view.update(home=str(home) if home is not None else None,
                    identity=list(identity) if identity is not None else None)
    return view
