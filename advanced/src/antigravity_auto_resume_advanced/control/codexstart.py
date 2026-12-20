# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Opt in to core's detached watcher launch when Antigravity starts the MCP server."""
from __future__ import annotations


class StartWithCodex:
    """Name the measured detached launch and journal core's outcome."""
    detached_only = True
    __slots__ = ("paths", "_scoped", "_acted")

    def __init__(self, paths):
        self.paths = paths
        self._scoped = None
        self._acted = None

    def bind(self, scoped):
        """Its view of the state (runtime.Runtime._code_of): the one write it uses is `count`, its own
        codes with their journal lines, made only while it is on."""
        self._scoped = scoped

    def told(self, word):
        """What core made of the route it named (core's control/codexstart.OUTCOMES): written to the
        journal as the capability's own code - started, refused, already running, held by a pause or an
        installation, a watcher that ended at once (v0.6.16-beta.3, issue #31). A word it has no code
        for is not written. Never raises.

        `running` changed nothing and comes many times a day - Antigravity can start multiple servers: it is counted by the day (the sampler) and leaves no journal line, neither its own nor the `acted`
        written for the route named. On the owner's PC the two were 2,840 of 4,029 rows, and the 5,000-row bound would
        have cut arming and trip history near 50 days instead of the promised 90 (v0.6.23)."""
        try:
            acted, self._acted = self._acted, None
            if self._scoped is None or not isinstance(word, str):
                return
            if word == "running":
                self._scoped.sample(word)
                return
            if acted is not None:
                acted()
            self._scoped.count(word)
        except Exception:
            pass

    def acted_when_told(self, write):
        """The `acted` line of this start, written by `told` once what core made of the route is known (runtime `ask`)."""
        self._acted = write

    def start_route(self, request):
        return self

    def start(self, command):
        """The guarded route shape; a kill-on-close job has no supported escape."""
        return {"code": "job_ends"}


def make(paths) -> StartWithCodex:
    """The capability's factory (registry.CapabilityDef.make): its code for one installation."""
    return StartWithCodex(paths)
