"""What usage says of one recovery's own quota pool, and when only the live reading may say it.

Antigravity counts two quotas apart - Gemini's, and the one Claude and GPT share - so a reading is taken for the pool a
record is blocked by (`usage_for`). A pool's newest stop holds it until the reset that stop gave: the rule every stop at a
usage limit keeps in the standard edition. A temporary error from after that stop is continued as v0.6.26 continued it, on
the live reading of the whole pool alone (`_live_usage`; the maintainer, 2026-12-13): work went on there, so a person may
have used a banked reset, or the limit have been lifted for everyone. v0.1.2 adds two cases in which the advanced edition's
plug may look past the reset, both off unless turned on there and both on that reading too: a send the plug brought forward
(a person's Send now, a capacity retry), and a look before the reset (EARLY, engine/relaxed.py).
"""
from __future__ import annotations

from .. import failures, ladder
from ..domain import pools
from ..domain.plug import Point

UNKNOWN = {"available": None, "reset_at": None, "reason": "usage_unknown"}
# How long a recovery waits for the usage reading its own look has just started: it is taken in the background, in about
# ten seconds, and the next look has it.
READING_WAIT = 15


class LiveQuotaMixin:
    def usage_for(self, row, relaxed=None, forced=False):
        """Usage reading scoped to `row`'s blocked quota pool (Antigravity two-pool isolation). A stop that is no
        usage limit's asks for a live reading, taken since that stop: an earlier limit's reset having passed is no word on
        the quota now, nor is a reading from before the failure, or of the account in use then.

        A look before the reset the pool's stop gave (`relaxed` "early") would always be answered by that reset: only the
        live reading can say the limit has lifted. Once such a look has continued one conversation, the same stop no
        longer holds another recovery in the pool, whatever it failed with: the live reading does."""
        if self._model_choice is not None:
            return self._model_usage(row, self._model_choice)
        pool, early = row.get("blocked_pool"), relaxed == "early"
        live = getattr(self.backend, "live_quota", None)
        if early and live is not None:
            return self._live_usage(row, live, early=True)
        if live is not None and pool is not None and self._told_lifted(row)[0] == pool:
            return self._live_usage(row, live)
        requires_live = self._requires_live()
        whole = forced or relaxed == "capacity" or requires_live
        found = pools.pool_usage(self.usage(), pool, live_only=whole or row.get("category") != failures.USAGE_LIMIT)
        if live is None:
            return found
        if (found.get("available") is False and found.get("reason") == "quota_stop_reset"
                and (self._lifted_early(pool) or self._failed_since_stop(row, pool))):
            return self._live_usage(row, live)
        if found.get("available") is not True:
            return found
        # The standard edition's own fallback stays; a send the plug brought forward needs both windows read.
        return (self._live_usage(row, live, binding_only=requires_live and not forced and relaxed != "capacity")
                if whole else self._read_since(row, live, found))

    def _read_since(self, row, live, found) -> dict:
        """`found`, which opens the pool of `row`, where the reading behind it was taken since the failure; an older one
        starts another, as v0.6.26 read usage in the look itself, and the next look has it."""
        longest = self._oldest_reading(row, self.clock())
        answer = live(longest) if longest is not None else None
        if answer is None:
            return found
        age, reading = answer
        if age is None or age > longest:
            return dict(UNKNOWN, reason=pools.READING_PENDING)
        entry = reading.get(row.get("blocked_pool"))
        if isinstance(entry, dict) and entry.get("available") is True:
            return found
        # Newer than the answer `found` was made of: the next look is made of it.
        self._usage_cache = None
        return dict(UNKNOWN, reason=pools.READING_PENDING)

    def _oldest_reading(self, row, now):
        """How old a reading may be that opens the pool of `row`, a stop that is no usage limit's (those are compared with
        the stop's own time): none from before it was found. None where that cannot be said, or the clock was set back."""
        since = row.get("detected_at")
        if row.get("category") == failures.USAGE_LIMIT or type(since) not in (int, float) or now < since:
            return None
        return min(pools.READING_SECONDS, now - since + 1)      # a second of grace: its age is told by another clock

    def _requires_live(self) -> bool:
        """Whether this home's backend sends only on a live reading; one that does not say so needs none."""
        try:
            return self.backend.requires_live_quota is True
        except AttributeError:
            return False

    def _told_lifted(self, record) -> tuple:
        """(the pool, when) of a record of the plug's whose limit the plug saw lift before its reset
        (domain/plughands.py), while nothing stopped in that pool since; (None, None) for any other."""
        pool, at = record.get("lifted") or (None, None)
        stopped = None if at is None else self._newest_stop(pool)
        return (None, None) if at is None or (stopped is not None and stopped >= at) else (pool, at)

    def _went_early(self, row, relaxed, at) -> None:
        """A continuation claimed at `at`: the one of a look before its reset says the limit of its pool has lifted."""
        if relaxed == "early":
            self._lifted[row.get("blocked_pool")] = at

    def _lifted_early(self, pool) -> bool:
        """Whether a look before its reset continued a conversation in `pool` after the pool's newest stop, while the
        plug still answers at the schedule. In memory only: a watcher started since waits for the reset again."""
        if not self._lifted:
            return False
        if self.plug.null or not self.plug.wants(Point.SCHEDULE):
            self._lifted.clear()
            return False
        lifted, stopped = self._lifted.get(pool), self._newest_stop(pool)
        return lifted is not None and stopped is not None and stopped < lifted

    def _failed_since_stop(self, row, pool) -> bool:
        """Whether `row` is no usage limit's and its turn failed after the newest quota stop of `pool`."""
        stopped, failed = self._newest_stop(pool), row.get("completed_at")
        return (row.get("category") != failures.USAGE_LIMIT and stopped is not None
                and type(failed) in (int, float) and failed > stopped)

    def _newest_stop(self, pool):
        """When the newest quota stop of `pool` was, as the usage reading says it, or None."""
        stops = self.usage().get("stopped_at")
        return stops.get(pool) if isinstance(stops, dict) else None

    def _early_open(self, now) -> bool:
        """Whether core's early window is open: as long as one usage reading lasts; and, where a reading is taken in the
        background, until its own has come, and then long enough for every record to be looked at with it."""
        if self._early_at is None:
            return False
        longest = (ladder.EARLY_SPACING if self._early_unread else
                   ladder.EARLY_WINDOW if getattr(self.backend, "live_quota", None) is None else ladder.EARLY_LANDED)
        return 0 <= now - self._early_at < longest

    def _live_usage(self, row, live, early=False, binding_only=False) -> dict:
        """What the live reading alone says of `row`'s pool: available only with quota left in both of its windows, read
        since the pool's newest stop. An early look takes none from before its window opened - two looks are two
        readings - and since a reading is taken in the background, its window stays open until its own has come."""
        pool, now = row.get("blocked_pool"), self.clock()
        if pool not in pools.KNOWN_POOLS or pool != row.get("conversation_pool"):
            return dict(UNKNOWN)
        # A second of grace: the reading's age is told by another clock.
        longest = (min(pools.READING_SECONDS, max(0, now - self._early_since) + 1) if early
                   else self._oldest_reading(row, now) or pools.READING_SECONDS)
        found = live(longest)
        age, reading = found or (None, None)
        if age is None or age > longest:
            return dict(UNKNOWN, reason=pools.READING_PENDING) if found is not None else dict(UNKNOWN)
        if early and self._early_unread:
            self._early_unread, self._early_at = False, now
        stopped = self._newest_stop(pool)
        if stopped is not None and now - age < stopped:
            return dict(UNKNOWN)
        entry = reading.get(pool) if isinstance(reading, dict) else None
        positive = (isinstance(entry, dict) and entry.get("available") is True
                    if binding_only else pools.complete_pool(reading, pool))
        if positive:
            return {"available": True, "reset_at": None, "pool": pool, "reason": pools.LIVE_READING}
        if isinstance(entry, dict) and entry.get("available") is False:
            return {"available": False, "reset_at": entry.get("reset_at"), "pool": pool, "reason": pools.LIVE_READING}
        return dict(UNKNOWN)

    def _unread_wait(self, limits, poll) -> float:
        """How long a usage answer that said neither available nor not makes a recovery wait: `poll`, but a moment where
        the reading it asked for is still being taken - v0.6.26 read it in the look itself and went on at once. A
        reading that fails is an answer, and waits `poll`."""
        if limits.get("available") is not None or limits.get("reason") != pools.READING_PENDING:
            return poll
        self._usage_cache = None                    # the next look asks again, not the answer of this one
        return min(READING_WAIT, poll)
