"""Whether Codex is in a state worth reading: the app, the usage, the projection.

A projection that has fallen behind its rollout is the one that matters most - reading a turn
from a history that has not caught up is reading a past that is already wrong.

v0.6.11 adds two things that say whether a reading may be trusted at all, both off by default
(power.py): a PC that has just woken, whose last readings of the app and of usage are forgotten -
and, after a sleep longer than Settings allow, whose recoveries that fell due meanwhile wait for a
person - and a PC Windows reports without internet, for which usage is not read.

v0.6.19 (issue #50; A12 amended by the owner on 2026-10-24): a person's Retry now on a recovery that waits for a usage
reset is a moment usage is read too - once, at the look the click brought forward (`_asked_usage`), a reading taken in
the last 30 seconds answering it (C9). A request is served at the watcher's next look or not at all; one it could not
serve - paused, observe only, quiet hours, no internet, busy too long, held - is never read later, and the row says why
(`_usage_checks_left`). So is a person's Rescan (the owner's decision of 2026-10-24, "check all"): one request for each
recovery that waits for a usage reset, served at its next look - which a Rescan does not bring forward - and all of them
answered by one reading, the 30 seconds' cache.
"""
from __future__ import annotations

from .. import failures, machine, power
from ..domain import gates
from ..domain import usage as readings
from ..machine import WAITING, WATCHED

# v0.6.19 (the review of 2026-10-24): a person's request to read usage is served at the watcher's next look, or not at
# all: one older than this at that look - a watcher busy that long - is not read, and the row says so.
USAGE_CHECK_LONGEST = 120


class FreshnessMixin:
    def _no_app_reason(self) -> str:
        """Why a record waits where the backend's last look paired no app (#58's follow-up): no app, as ever; or, only where
        that look found a process of the app's package running, an app whose server could not be matched. A backend that
        cannot say - one of no such attribute, or a look that read no rows - says what it always said. Starts nothing.
        v0.6.26 (update resilience #9): and which kind, where the backend names one (`app_unmatched_reason`, e.g. the
        engine named in Settings is not the one the app runs) and it is a reason this product writes."""
        if getattr(self.backend, "app_look", None) != "unmatched":
            return "desktop_app_unavailable"
        # Asked as an attribute, not spelled as a string: the standard edition's backend has no such answer and is
        # asked nothing new; the advanced edition's Codex backend (codex/legacy/transport.py) declares it.
        try:
            named = self.backend.app_unmatched_reason
        except AttributeError:
            named = None
        return named if isinstance(named, str) and named in machine.REASONS and named.startswith(
            "app_server_unmatched") else "app_server_unmatched"

    def usage(self):
        now = self.clock()
        # v0.6.18: a clock set back (a manual change, an NTP step) ends a cached reading too.
        if self._usage_cache is None or not 0 <= now - self._usage_cache[0] <= 30:
            self._usage_cache = (now, self.backend.usage())
        return self._usage_cache[1]

    def _schedule_gate(self, row, vector, now, quiet_until):
        """The schedule gate for `row`, and the record it is for: a usage reset still ahead is first put to
        `_asked_usage` - at a look a person's Retry now brought forward, or (v0.6.19, the owner's decision of 2026-10-24)
        at any look where a person's Rescan asked, which brings no schedule forward - and where the reading lifted it,
        the record goes on from here as usual. A record that moved meanwhile is not due this look."""
        gate = machine.gate_schedule(row, now, quiet_until=quiet_until)
        if not (gate[1] == "waiting_reset" or (gate[1] == "not_due" and (row.get("reset_at") or 0) > now)):
            return gate, row
        found = self._asked_usage(row, vector, now, quiet_until)
        if found is None:
            return machine.gate(machine.WAIT, "not_due"), row
        return machine.gate_schedule(found, now, quiet_until=quiet_until), found

    def _asked_usage(self, row, vector, now, quiet_until):
        """A person's Retry now asked for usage to be read for `row`, which waits for a usage reset still ahead
        (store/actions.py USAGE_CHECKS): the request taken, and - only where every gate before the schedule passed, the
        record is a usage limit's, and no postponement or quiet hours hold it - usage read once, afresh. What it read
        is written with the record (store usage_checked): available lifts the reset to now, and the record goes on
        through every gate from the schedule as usual; still limited, unknown or a failed read changes nothing. The
        record as it stands after, or None where it moved. Never a send of its own."""
        key = row["interruption_id"]
        try:
            asked = self.store.usage_checks_asked(now).get(key)
        except Exception:
            asked = None
        if asked is None or self._usage_answered.get(key) == asked:     # or answered, and its file would not go
            return row
        why = self._not_served(row, now, quiet_until, vector, asked)
        if why is not None:
            self._usage_told(key, asked, lambda: self.store.usage_not_checked(key, now, why))
            return row
        source = self.store.usage_check_asked_by(key)
        try:
            # A reading of the last 30 seconds answers it (C9): a Rescan's requests, one per recovery, are one reading.
            available = self.usage_for(row).get("available")
        except Exception:
            available = None
        read = ("usage_available" if available is True else "usage_unavailable" if available is False
                else "usage_unknown")
        told, found = self._usage_told(key, asked, lambda: self.store.usage_checked(key, now, read, source=source))
        if not told:
            return row
        self.store.usage_check_taken(key, asked)
        return found

    def _usage_told(self, key, asked, write):
        """The answer to a request, written (`write`) before the request is taken: (whether it was, what it gave). Where the
        state is busy the request stands, and the next look answers it - it is not lost without a word."""
        try:
            found = write()
        except Exception:
            self._usage_untold.add(key)
            return False, None
        self._usage_answered[key] = asked
        return True, found

    def _not_served(self, row, now, quiet_until, vector=None, asked=None):
        """Why a person's request to read usage for `row` cannot be served at this look (store/schedule.NOT_CHECKED),
        or None where it can: recovery paused or the conversation's off, observe only, quiet hours, no internet while
        the watcher waits for one, a request older than USAGE_CHECK_LONGEST, or anything else that holds the record."""
        settings = self.store.settings()
        stopped = gates.usage_read_stopped(enabled=settings["enabled"] and not self.managed.disable_auto_resume,
                                           conversation_on=self.store.thread_enabled(row["thread_id"]),
                                           observing=self.observing(settings), quiet=quiet_until is not None)
        if stopped is not None:
            return stopped
        # Not the click's _reads_usage (control/actions.py) written again: only the watcher has the record's gates, so
        # only it can say a record the click rightly asked about is held (tests/test_deliberate_differences.py).
        if (vector is None or vector["consent"][0] != machine.PASS or row["category"] != failures.USAGE_LIMIT
                or machine.gate_schedule(row, now, early=True)[0] != machine.PASS):
            return "held"
        if self.offline():
            return "offline"
        if asked is None or not 0 <= now - asked <= USAGE_CHECK_LONGEST:
            return "busy"
        return None

    def _usage_checks_left(self, before) -> None:
        """At the end of a tick: each request already standing when it began that its looks did not serve, taken and
        said not checked, with why - never served at a later look (`before`, store.usage_checks_asked then). One whose
        answer could not be written, and one made anew meanwhile, stand for the next look."""
        untold, self._usage_untold = self._usage_untold, set()
        if not before:
            self._usage_answered.clear()
            return
        try:
            now = self.clock()
            standing = self.store.usage_checks_asked(now)
            for key in set(before) & set(standing):
                if key in untold or standing[key] in (self._usage_answered.get(key), None) or before[key] != standing[key]:
                    continue
                row = self.store.get(key)
                if row is None:
                    self.store.usage_check_taken(key)
                    continue
                if (self.primary_home and row["home_key"] not in getattr(self, "_extra_home_keys", ())) or (
                        not self.primary_home and row["home_key"] == self.home_key):
                    self.store.usage_not_checked(key, now, self._not_served(row, now, self.quiet_until(now)) or "held")
        except Exception:
            pass                                        # a state that cannot be read now is swept at the next tick

    def last_usage(self):
        """The last usage reading this engine made that had windows, as (time, windows) - None until it
        has made one (v0.6.11). What the watcher's heartbeat keeps (domain/usage.py). The time is the one the
        reading was taken at where the backend says it (`windows_at`), else when it was asked. It reads nothing:
        usage is still read only when a recovery is due, and a reading reused for 30 seconds is the
        same reading (C4, C9)."""
        cached = self._usage_cache
        if cached is None:
            return None
        windows = readings.windows_of(cached[1])
        if windows is None:
            return None
        taken = cached[1].get("windows_at")
        return (taken if type(taken) in (int, float) and 0 < taken <= cached[0] else cached[0]), windows

    def loaded(self, thread_id):
        """The loaded state of one thread, re-read at most every few seconds."""
        now = self.clock()
        cached = self._loaded_cache.get(thread_id)
        if cached and 0 <= now - cached[0] < self.options["loaded_check_seconds"]:
            return cached[1]
        app = self.backend.app_identity()
        value = self.backend.loaded(thread_id, app) if app else "unknown"
        if len(self._loaded_cache) > 512:
            self._loaded_cache.clear()
        self._loaded_cache[thread_id] = (now, value)
        return value

    def _identity_waits(self, row, vector, fresh, poll) -> bool:
        """The identity gate, once the projection table is there: True, and the record waits, where Codex's history
        is behind (projection_stale) or - v0.6.16-beta.4, only while the plug names a terminal's or VS Code's kind -
        where a newer Codex wrote the conversation than the engine here is (version_newer_than_engine, engine/kinds.py:
        it waits for Codex to be updated). False, the gate passed, otherwise."""
        vector["identity"] = (machine.gate(machine.PASS) if fresh
                              else machine.gate(machine.UNKNOWN, "projection_stale"))
        if not fresh:
            self._wait(row, "waiting_for_loaded_thread", "projection_stale", poll, vector)
            return True
        if self.newer_than_engine(row):
            vector["identity"] = machine.gate(machine.WAIT, "version_newer_than_engine")
            self._wait(row, "waiting_for_loaded_thread", "version_newer_than_engine", poll, vector)
            return True
        return False

    def _projection_now(self, thread_id):
        """Exactly current right now: True, False (behind, or not knowable), or None
        when the projection table itself is missing. Also records what was seen, so a
        lag is measured from when it began, not from when a decision first looked."""
        try:
            found = self.source.projection(thread_id)
        except Exception:
            found = {"table": None, "fresh": None}
        if found.get("table") is False:
            return None
        now = self.clock()
        if found.get("fresh") is True:
            self._stale_since.pop(thread_id, None)
            return True
        if len(self._stale_seen) >= 512 and thread_id not in self._stale_seen:
            # The one seen behind longest ago goes, one that still is only where all are; what was seen up to then is no
            # longer known (fresh_throughout, engine/resend.py).
            passed = [key for key in self._stale_seen if key not in self._stale_since] or list(self._stale_seen)
            oldest = min(passed, key=self._stale_seen.get)
            self._stale_cleared_at = max(self._stale_cleared_at, self._stale_seen.pop(oldest))
            self._stale_since.pop(oldest, None)
        self._stale_since.setdefault(thread_id, now)
        self._stale_seen[thread_id] = now
        return False

    def projection_fresh(self, thread_id):
        """True when Codex's history is current enough to decide from, False when it
        has lagged for longer than the grace period, None when that cannot be told
        because the projection table itself is missing.

        A short lag passes: Codex writes the file and then the tables, so a lag of a
        moment is normal. The grace is measured from the first time any pass saw the
        lag, and the watcher looks at every thread with a pending record every tick."""
        current = self._projection_now(thread_id)
        if current is not False:
            return current
        return self.clock() - self._stale_since[thread_id] < self.options["projection_grace_seconds"]

    def fresh_throughout(self, thread_id, since: float) -> bool:
        """Exactly current now, and not seen behind at any point since `since`.

        What a settle needs before concluding that nothing ran: a lag anywhere in the
        window could be hiding the very turn our item started. After a restart only the
        present can be checked, which is still the strict half of the rule."""
        if self._projection_now(thread_id) is not True:
            return False
        return max(self._stale_cleared_at, self._stale_seen.get(thread_id, float("-inf"))) < since

    def activity(self, threads=()) -> dict:
        """Ask the source for boot-scoped activity, including the batch's conversations.

        The power action asks only after its own checks. Any evidence the source cannot establish
        stays unknown, so a countdown cannot start or continue on it (E1).
        """
        try:
            booted = (self.store.watcher_status() or {}).get("booted_at")
        except Exception:
            booted = None
        try:
            extra = getattr(self, "_extra_activity_sources", ())
            remaining, results = set(threads), []
            for source in extra:
                owned = {row["conversation_id"] for row in source.conversations()}
                results.append(source.activity(tuple(remaining & owned), self.clock(), booted=booted))
                remaining -= owned
            found = self.source.activity(tuple(remaining) if extra else tuple(threads), self.clock(), booted=booted)
            if results:
                results.append(found)
                found = {name: (None if any(result.get(name) is None for result in results)
                                else all(result[name] for result in results) if name == "history"
                                else sum(result[name] for result in results))
                         for name in ("history", "running", "queued")}
        except Exception:
            found = None
        if not isinstance(found, dict):
            return {"history": None, "running": None, "queued": None}
        return {name: found.get(name) for name in ("history", "running", "queued")}

    def observe_projections(self):
        """Look at the history of every thread with something pending, so a lag that
        starts long before a record is due is already known when it becomes due."""
        threads = {row["thread_id"] for row in self._records(WAITING | WATCHED)}
        for thread in threads:
            self._projection_now(thread)

    # ------------------------------------------------------------ sleep and the network (v0.6.11)
    def offline(self) -> bool:
        """Whether Windows reports no internet: asked only while Wait for an internet connection is on,
        and never at the defaults, where usage is read as in v0.6.10. A question that could not be asked
        or was not answered is no answer - usage is then read, and decides, as without it (E1)."""
        if not power.waits_for_network(self.policy_values):
            return False
        try:
            return self.connectivity() is False
        except Exception:
            return False

    def _offline(self, row, vector, now) -> bool:
        """Just before usage would be read for a due record: True if it waits because Windows reports no
        internet. Usage is then not read - no App Server is started for it - and the record waits a poll
        with the usage gate's reason `offline`, the time counting toward nothing, as quiet time does not
        (engine/announce.py). False, and nothing asked, at the defaults."""
        if not self.offline():
            return False
        vector["usage"] = machine.gate(machine.WAIT, power.OFFLINE)
        if not self._parked(row, vector):
            self.store.record_gates(row["interruption_id"], vector, now)
            self.transition(row, "waiting_for_usage", power.OFFLINE,
                            delay=self.options["state_poll_seconds"], usage_probe_at=None)
        return True

    def after_sleep(self, since, slept, woke=None) -> int:
        """This PC has woken (v0.6.11): the watcher heard it, or its clocks say it slept `slept`
        seconds since its look at `since`. What was read of the app and of usage before is forgotten,
        so nothing from before the sleep decides after it. With Ask after a long sleep on and a sleep
        at least that long, each waiting recovery that fell due while it slept - after `since`, and by
        `woke`, when it woke (or now), in every home the watcher looks at - waits for a person (power.HOLD): only one that still waits unsent, with no hold and no
        cancel, in one transaction (store.hold_waiting), and one notice says how long it slept and how
        many wait. Nothing is sent or made sooner. Asked only while the watcher listens, which it never
        does at the defaults. Returns how many were held."""
        engines = (self, *getattr(self, "_extra_engines", ()))
        for engine in engines:
            engine._usage_cache = None
            engine._loaded_cache.clear()
        threshold = power.sleep_threshold(self.policy_values)
        if threshold is None or not slept or slept < threshold:
            return 0
        now = self.clock()
        due = [row["interruption_id"] for row in self.store.records_in(WAITING)
               if power.fell_due(row, since, now if woke is None else woke)]
        held = self.store.hold_waiting(due, power.HOLD, now, actor="engine") if due else 0
        if held:
            self.log(None, "held_after_sleep", held)
            try:
                self.notify("after_sleep", {"slept": float(slept), "count": held})
            except Exception:
                self.log(None, "notification_failed", "after_sleep")
        return held
