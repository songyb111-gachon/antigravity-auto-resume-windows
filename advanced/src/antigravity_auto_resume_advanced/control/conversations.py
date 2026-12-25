# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The Dashboard's Find a conversation (v0.6.20, issue #50): the person's own conversations in Antigravity, with their
names, for the pickers to offer beyond the ones Pending and History list.

Read-only and the Dashboard's alone (surfaces.py); no MCP tool reaches it, and nothing it reads reaches a log, the journal,
diagnostics, a notification or the status. A conversation's id and its name - never a word of what it says. Only the
person's own, newest first, at most LIMIT: no subagent's, none archived or made by the app for itself
(antigravity/history.kept_out_of_sight), none that was ended, and not one the person switched off for recovery: that
consent is core's (`switched_off`), and a conversation off is left out before the count is made, so it takes no place of an
offered one.
"""
from __future__ import annotations

from ..vocabulary import Refusal
from .resets import _refused

LIMIT = 200


def view(runtime, home=None) -> dict:
    """advanced-conversations: [{thread_id, name}], newest first, at most `limit`."""
    from antigravity_auto_resume.antigravity import history
    from antigravity_auto_resume.antigravity.source import AntigravitySource, _row_modified_epoch
    from antigravity_auto_resume.store import Store
    from ..engine.tokens import watched_homes
    try:
        with Store(runtime.paths.state_dir) as store:
            off = store.disabled_threads()
        homes = [home] if home is not None else watched_homes()
        if not homes:
            return _refused(Refusal.STATE_UNAVAILABLE)
        out = history.kept_out_of_sight(homes[0])
        rows = sorted(AntigravitySource(homes[0]).conversations(), key=lambda row: _row_modified_epoch(row) or 0, reverse=True)
    except Exception:
        return _refused(Refusal.STATE_UNAVAILABLE)
    found = []
    for row in rows:
        thread = row["conversation_id"]
        if thread in off or thread in out or row["killed"]:
            continue
        labels = AntigravitySource._labels(row)
        found.append({"thread_id": thread, "name": labels["name"] or labels["project"] or thread})
        if len(found) == LIMIT:
            break
    return {"done": True, "refusal": None, "limit": LIMIT, "conversations": found}
