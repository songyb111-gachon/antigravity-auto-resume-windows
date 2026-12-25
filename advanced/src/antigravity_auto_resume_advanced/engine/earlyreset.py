# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Notice a usage limit that lifts early: the advanced edition's answer at P7 and P3 (v0.6.14).

A conversation that waits for a usage limit to reset waits, in the standard edition, until the time
Codex gave, and usage is read only when a recovery is due (A12, C9). This looks earlier: at P7, asked
by core before such a record's time (EARLY, engine/relaxed.py), it answers EARLY once a probe - one
every five minutes, for every waiting conversation together, as core's own early window is - so core
reads usage once for them all. At P3 `usage`, which core reaches only when that reading said usage is
available, it holds the record the first time, and lets core go on - DEFER - only when a reading at
least five minutes after a first one says so again. Every wait a record meets in a look like this is
its gate vector alone (core's EARLY): it keeps its state, its reason and its next look.

Its memory is the process's, and only this: when the current probe began, whether that probe reached
the usage gate, when a probe first found usage available, and which records it released into the
probe. A probe that never reached the usage gate - an unavailable or failed reading, a spend block, a
gate before it - forgets the first yes, so two answers in a row, five minutes apart, are what lift a
limit early. It counts its own two words, once a probe: `probed` for a first early yes, `lifted` for
the second. It sends nothing but the continuation core sends, and never a turn to start a usage
window or keep one open (the plan's exclusion).

v0.6.19 (issue #50): what it did is shown on Pending, so it keeps three times beside its choices (state `stamp`, written
only while it is on): when a probe last began (CHECKED_AT), when the first yes of the count now running was found
(AVAILABLE_AT, taken away when the count starts again), when a probe last found usage (FOUND_AT) and when two readings
last lifted a limit (LIFTED_AT). And a person's Retry now or Rescan there (control/earlycheck.py, CHECK_ASKED, which core
is asked with too) opens the next probe at once, past the five minutes between two - never inside one reading's life,
and every click made before that probe began is the one request. The probe it opens is a probe like any other: it is
one of the two readings, and the two still have to be at least five minutes apart.

Antigravity (v0.1.2): the quota is two pools', and each has its own count of answers - one pool's yes says nothing of
the other's. A reading is taken in the background, so a probe stays open until its own has come (`patient`), and the
five minutes are counted from the look it came at. And an answer from before a conversation stopped is none about its
stop: a conversation stopped again after a limit was lifted waits for two new ones.
"""
from __future__ import annotations

import time

from antigravity_auto_resume import failures, ladder, machine
from antigravity_auto_resume.domain.plug import DEFER, Alternative

from ..vocabulary import OptionKey

# The waits a record may be looked at early in: a usage limit's, as core's own (engine/relaxed.py).
EARLY_STATES = ("waiting_reset", "waiting_poll")
# Five minutes between two probes, and at least as much between the two answers that lift a limit.
SPACING = 300
# A probe's first seconds, in which every waiting record is looked at with it; and, where the reading comes later, those
# after it came (core's own two, ladder.py).
WINDOW = ladder.EARLY_WINDOW
LANDED = ladder.EARLY_LANDED
# How many of a pool's answers in a row are kept, the first aside: an hour's, for any conversation stopped meanwhile.
KEPT_ANSWERS = 12
USAGE = "usage"
# The schedule gate of a record looked at early (core's EARLY: passed, by the plug).
LOOKED_EARLY = machine.gate(machine.PASS, machine.PLUGGED)


def _time(value) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def _pool(record) -> str:
    """The quota pool a record waits for; a record of no pool (Codex's one) counts in one of its own."""
    pool = record.get("blocked_pool")
    return pool if isinstance(pool, str) else ""


class EarlyReset:
    """The capability's code: its hooks at P7 and P3. `bind` gives it the runtime's clock and the
    count of its own two words (state.Scoped)."""
    __slots__ = ("paths", "_scoped", "_patient", "probe_at", "read_at", "reached", "answers", "lifted_at", "released")

    def __init__(self, paths, patient=False):
        self.paths = paths
        self._scoped = None
        self._patient = patient              # a probe waits for its reading, which comes a look or two later
        self.probe_at = None
        self.read_at = None                  # the look its reading came at, once it found usage
        self.reached = set()                 # the pools this probe found usage in
        self.answers = {}                    # each pool's answers in a row, as the looks they came at
        self.lifted_at = None
        self.released = set()

    @property
    def first_available_at(self):
        """The first yes of the counts now running, or None."""
        return min((times[0] for times in self.answers.values()), default=None)

    def _open(self, now) -> bool:
        """Whether the probe is still open: its first seconds, those after its reading came, or the wait for it."""
        if self.probe_at is None:
            return False
        if not self._patient:
            return 0 <= now - self.probe_at < WINDOW
        if self.read_at is None:
            return 0 <= now - self.probe_at < SPACING
        return 0 <= now - self.read_at < LANDED

    def bind(self, scoped):
        self._scoped = scoped

    def _now(self) -> float:
        return self._scoped.now() if self._scoped is not None else time.time()

    def _stamp(self, key, at) -> None:
        if self._scoped is not None:
            try:
                if at is None:
                    self._scoped.unstamp(key)
                else:
                    self._scoped.stamp(key, max(1, int(at)))
            except Exception:
                pass                                 # a time that cannot be written changes nothing

    def _asked(self, opened, now) -> bool:
        """Whether a person's click (CHECK_ASKED: a Retry now's or a Rescan's reading) asks for a probe that has not begun since: made after `opened` and
        within the five minutes before `now`."""
        try:
            asked = self._scoped.stamped(OptionKey.CHECK_ASKED) if self._scoped is not None else None
        except Exception:
            return False
        return (_time(asked) and 0 <= now - asked < SPACING + 1
                and (opened is None or asked > int(opened)))

    def _count(self, code) -> None:
        if self._scoped is not None:
            try:
                self._scoped.count(code)
            except Exception:
                pass                                 # a count that cannot be written changes nothing

    def schedule(self, record, eligible_at):
        """P7, asked early by core for a record that waits for a usage limit to reset: EARLY while a
        probe is open - one begins five minutes after the last - and DEFER for anything else, a record
        that is due among them."""
        now = self._now()
        if (not isinstance(record, dict) or record.get("category") != failures.USAGE_LIMIT
                or record.get("state") not in EARLY_STATES or not _time(eligible_at) or eligible_at <= now
                or (_time(record.get("not_before")) and record["not_before"] > now)):
            # A postponed record is never looked at early (core's EARLY), though P7 is asked about it
            # for a person's Send now: no probe is opened for it.
            return DEFER
        opened = self.probe_at
        if not self._open(now):
            last = opened if self.read_at is None else self.read_at
            if opened is not None and 0 <= now - last < SPACING and not self._asked(opened, now):
                return DEFER
            forgotten = [pool for pool in self.answers if pool not in self.reached]
            for pool in forgotten:                   # the last probe found no yes there: start again
                del self.answers[pool]
            if forgotten:
                self._stamp(OptionKey.AVAILABLE_AT, self.first_available_at)
            self.probe_at, self.read_at, self.reached, self.released = now, None, set(), set()
            self._stamp(OptionKey.CHECKED_AT, now)
            self._stamp(OptionKey.CHECK_ASKED, None)   # every click before it is this probe's
        self.released.add(record.get("interruption_id"))
        return Alternative.EARLY

    def not_taken(self, record) -> None:
        """P7's answer of another capability was the one taken for `record` (runtime.py, v0.6.14): a reset credit's
        EARLY after its own reset, say. The record is not one released into this probe, so its first yes holds it
        not: what lifted the limit early was the credit."""
        if isinstance(record, dict):
            self.released.discard(record.get("interruption_id"))

    def gate(self, name, record, facts):
        """P3 `usage` for a record it released into this probe, which core reaches only once the
        reading said usage is available: HOLD on a first yes, DEFER - core goes on - on a second at
        least five minutes after it. Every other gate, and every record looked at in its own time,
        is core's alone."""
        if (name != USAGE or not isinstance(record, dict) or not isinstance(facts, dict)
                or record.get("interruption_id") not in self.released
                or tuple(facts.get("schedule") or ()) != LOOKED_EARLY):
            return DEFER
        if record.get("sending_pool") and record.get("sending_pool") != record.get("blocked_pool"):
            return DEFER
        if self.read_at is None:
            self.read_at = self._now()
            self._stamp(OptionKey.FOUND_AT, self.probe_at)   # this probe's reading found usage (the line on Pending)
        pool = _pool(record)
        answers = self.answers.setdefault(pool, [])
        if pool not in self.reached:
            self.reached.add(pool)
            answers.append(self.read_at)
            del answers[1:-KEPT_ANSWERS]
            if len(answers) == 1:
                self._stamp(OptionKey.AVAILABLE_AT, self.first_available_at)
                self._count("probed")
        stopped = record.get("detected_at")
        first = next((at for at in answers if not _time(stopped) or at >= stopped), None)
        if first is None or self.read_at - first < SPACING:
            return Alternative.HOLD
        if self.lifted_at != self.probe_at:
            self.lifted_at = self.probe_at
            self._count("lifted")
            self._stamp(OptionKey.LIFTED_AT, self.probe_at)
        return DEFER


def make(paths) -> EarlyReset:
    """The capability's factory (registry.CapabilityDef.make): its code for one installation."""
    return EarlyReset(paths)


def make_patient(paths) -> EarlyReset:
    """The same for a product whose usage is read in the background."""
    return EarlyReset(paths, patient=True)
