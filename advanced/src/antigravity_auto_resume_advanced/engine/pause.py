# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Pause near a limit for Antigravity: usage_pause, at P8 and P3 (v0.1.2).

When a window of one quota pool reaches the percentage a person chose, this product sends nothing of its own into that
pool until the window resets. The other pool goes on. v0.6.26's Stop near a limit also stopped the running turns, through
the Codex app's internal channel; no way to stop a turn is measured in Antigravity, so here none is stopped, and the
statement says so.

* P8: each window held is marked in the meter's row (`paused_reset_at`), which the wake timer reads; let go once the
  window is under the percentage again, past its reset, switched off, or the percentage is raised.
* P3 `usage`: a record of core's, whose own pool is held, waits. `holds` says the same of the edition's own continuations.
* A person's order goes: a Send now still fresh, and every message a person wrote.

It decides on the meter's rows, and on a newer reading the product already holds - a limit seen lifted early lets go at
once, not at the meter's next reading. It starts no reading of its own.
"""
from __future__ import annotations

from antigravity_auto_resume.antigravity.usage import live_windows
from antigravity_auto_resume.domain.plug import DEFER, Alternative
from antigravity_auto_resume.domain.pools import KNOWN_POOLS

from . import limits

USAGE = "usage"
SEND_NOW = "send_now"


class HoldNearLimit:
    __slots__ = ("paths", "_scoped", "_until")

    def __init__(self, paths):
        self.paths = paths
        self._scoped = None
        self._until = {}                             # each pool held, and when its last held window is past its reset

    def bind(self, scoped):
        self._scoped = scoped

    def tick(self, view):
        if self._scoped is not None:
            try:
                self._look(view)
            except Exception:                        # noqa: BLE001 - what cannot be read holds what it held
                pass
        return DEFER

    def _rows(self, view, now) -> dict:
        """Each pool's two windows: the meter's row, with the numbers of a newer reading the product holds."""
        rows = {key: dict(row) for key, row in self._scoped.meter.rows().items()
                if key[0] in KNOWN_POOLS and key[1] in limits.WINDOWS}
        read = getattr(view, "live_quota", None)
        age, reading = (read(refresh=False) if read is not None else None) or (None, None)
        if age is not None:
            for window in live_windows(reading) or ():
                row = rows.get((window["bucket"], window["window_minutes"]))
                if row is not None and now - age > row["read_at"]:
                    row.update(used_percent=window["used_percent"], reset_at=window["reset_at"], read_at=now - age)
        return rows

    def _look(self, view) -> None:
        scoped, now = self._scoped, self._scoped.now()
        options = scoped.options()
        on, until = limits.acting(options), {}
        rows = self._rows(view, now)
        # A window read before the account in use changed is the old account's: nothing is held for it.
        current = [(row["bucket"], row["minutes"]) for row in limits.of_account(
            rows, self.paths, getattr(scoped, "stamped_of", None), profiles=False)]
        for key, row in rows.items():
            over = (key in current and row["minutes"] in on
                    and limits.reached(row, limits.percent(options, limits.PAUSE, row["minutes"]), now))
            if over:
                until[row["bucket"]] = max(until.get(row["bucket"], 0), row["reset_at"] + limits.CLOSE_AFTER)
            held = row["paused_reset_at"]
            if over and held != row["reset_at"]:
                if scoped.meter.mark(row["bucket"], row["minutes"], paused_reset_at=row["reset_at"]):
                    scoped.count("paused")
            elif held is not None and not over:
                if scoped.meter.mark(row["bucket"], row["minutes"], clear_pause=True):
                    scoped.count("resumed")
        self._until = until

    def _held(self, pool) -> bool:
        until = self._until.get(pool)
        return until is not None and self._scoped.now() < until

    def _ordered(self, record) -> bool:
        """Whether a person asked for this very recovery with Send now, and the request still stands."""
        from ..control.sendnow import fresh
        scoped = self._scoped
        return scoped.armed(SEND_NOW) is True and fresh(
            scoped.request_of(SEND_NOW, record["interruption_id"]), scoped.since_of(SEND_NOW), scoped.now())

    def gate(self, name, record, facts):
        """P3: HOLD a recovery of core's at its usage gate while its own pool is held, but for a person's Send now."""
        if name != USAGE or not isinstance(record, dict) or "interruption_id" not in record:
            return DEFER
        if not self._held(record.get("sending_pool") or record.get("blocked_pool")):
            return DEFER
        try:
            if self._ordered(record):
                return DEFER
        except Exception:                            # noqa: BLE001 - an order that cannot be read is none
            pass
        return Alternative.HOLD

    def holds(self, record) -> bool:
        """Whether a continuation of the edition's own waits too: never a person's message, never one in flight."""
        return (isinstance(record, dict) and record.get("state") == "waiting"
                and record.get("purpose") == "continuation" and self._held(record.get("blocked_pool")))
