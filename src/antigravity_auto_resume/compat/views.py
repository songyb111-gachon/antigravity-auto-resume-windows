"""The view of this Desktop setup a reader - the window, the panel, the command line - may see.

Until the Antigravity port this module built the Codex Compatibility Registry's report and the views of it. The
registry left the standard edition with Codex (the advanced edition keeps its own copy); the Desktop view says what
can be told of the Antigravity Desktop here - its home, the relay, the app's version, `agy` - and claims nothing
more: no registry verdict, and no executable is started to find any of it.
"""
from __future__ import annotations

from pathlib import Path

from . import probes


def desktop_view(paths, home: Path | None, *, private: bool = True, relay_state=None) -> dict:
    """Facts about this Desktop setup, without a registry verdict or an executable start.

    `relay_state` is a (state, identity) the caller already read - the CLI's through its App, so the
    relay is read once and the same way as the watcher reads it; None reads it here."""
    from ..antigravity import quota, relay

    state, identity = relay.relay_status(home=paths.home) if relay_state is None else relay_state
    version = probes.desktop_version()
    view = {"home_found": home is not None and home.is_dir(),
            "relay": state, "relay_reachable": state == "on",
            "app": "Antigravity" if version is not None else None,
            "version": version, "agy_found": quota.agy_path() is not None}
    if private:
        view.update(home=str(home) if home is not None else None,
                    identity=list(identity) if identity is not None else None)
    return view
