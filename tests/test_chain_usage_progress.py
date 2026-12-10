"""A usage limit that ends a turn after it made progress spends no continuation of its chain (the maintainer,
2026-12-11, taken from Codex Auto Resume's v0.6.27 line for both editions).

A task whose every continuation does work until the next usage limit used to stop at the chain's cap
(`max_chain_continuations`, 6 at the defaults) with `retry_budget_exhausted` / `chain_cap`, although each turn moved
it on. The link such a continuation spends is now free (store/validate.py `progress_link`): the record is a usage
limit and its no-progress count is its parent's, unchanged - the same sign of progress the no-progress count reads.
Everything else stays: a usage limit after a turn with no progress and a transient failure each spend a link, a
chain already at its cap from other failures is born stopped, the no-progress budget stops a run that does nothing,
and a conversation still takes at most 5 claims in any 24 h, 15 minutes apart (STANDARDS A20, A21).

The world is test_outcomes' (a real Engine, Store and LocalSource over a simulated home).
"""
from __future__ import annotations

from contextlib import closing
from pathlib import Path
import sys
import tempfile
import unittest

_HERE = Path(__file__).resolve().parent
if str(_HERE) not in sys.path:
    sys.path.insert(0, str(_HERE))

from test_outcomes import SERVER_5XX, USAGE_ERROR, World  # noqa: E402
from test_store import ALL_PASS, LIMITS, THREAD, failure, force, raw  # noqa: E402

from antigravity_auto_resume import machine  # noqa: E402
from antigravity_auto_resume.store import Store  # noqa: E402

DAY = 86400.0
# As test_outcomes' ChainBase: no cooldown and no daily cap of the test's own, so only the budgets stop a chain.
UNPACED = {"thread_cooldown_seconds": 0, "max_submissions_per_thread_per_day": 1000}


class ChainWorld:
    """A conversation whose first failure is `first`, then one failure per continuation, each of `errors` in turn."""

    def __init__(self, test, **options):
        self.test = test
        self.w = World(test, **options)
        self.w.enable()
        self.w.backend.after_accept = "queue"
        self.thread = self.w.thread()
        self.sent_at: list[float] = []

    def start(self, error_json):
        self.w.fail(self.thread, error_json)
        self.w.tick()

    def hop(self, error_json, *, progress, step, limit=40) -> bool:
        """The next continuation sent, its turn run (with or without progress) and failed with `error_json`."""
        if not self.w.tick_until_sent(self.thread, step=step, limit=limit):
            return False
        self.sent_at.append(self.w.now)
        turn = self.w.home.dispatch(self.thread, status="inProgress", progress=progress)
        self.w.finish(self.thread, turn, "failed", error_json)
        self.w.tick(1)
        return True

    def run(self, error_json, *, progress, step, hops, limit=40):
        for _ in range(hops):
            if (self.rows()[-1]["state"] in machine.TERMINAL
                    or not self.hop(error_json, progress=progress, step=step, limit=limit)):
                break
        return self.rows()

    def rows(self):
        return self.w.records(self.thread)

    def sends(self) -> int:
        return self.w.sends(self.thread)

    def linked(self, rows):
        for parent, child in zip(rows, rows[1:]):
            self.test.assertEqual(child["parent_interruption_id"], parent["interruption_id"])
            self.test.assertEqual(child["chain_origin_id"], rows[0]["interruption_id"])


class UsageAfterProgressTests(unittest.TestCase):
    def test_a_usage_chain_that_makes_progress_passes_the_default_cap_and_keeps_recovering(self):
        """A long task's run: every continuation works until the next usage limit. Twelve continuations, twice the
        default cap of 6, and the chain is still waiting for its next reset; only the first record's claim spent a
        link (the person's own turn started the chain), every later one inherited it and spent none."""
        chain = ChainWorld(self, **UNPACED)
        self.assertEqual(chain.w.engine.options["max_chain_continuations"], 6)
        chain.start(USAGE_ERROR)
        rows = chain.run(USAGE_ERROR, progress=True, step=900, hops=12)
        self.assertEqual(chain.sends(), 12)
        self.assertEqual(len(rows), 13)
        chain.linked(rows)
        self.assertTrue(all(row["category"] == "usage_limit" for row in rows))
        self.assertEqual([row["chain_continuations"] for row in rows], [1] * 13)
        self.assertEqual([row["no_progress_count"] for row in rows], [0] * 13)
        self.assertNotIn(rows[-1]["state"], machine.TERMINAL)
        self.assertNotIn("chain_cap", [row["last_error"] for row in rows])
        # And the next one goes too: nothing of the chain's budgets blocks it.
        self.assertTrue(chain.hop(USAGE_ERROR, progress=True, step=900))
        self.assertEqual(chain.sends(), 13)

    def test_a_usage_limit_after_a_turn_with_no_progress_still_spends_a_continuation(self):
        chain = ChainWorld(self, max_no_progress=10, max_chain_continuations=3, **UNPACED)
        chain.start(USAGE_ERROR)
        rows = chain.run(USAGE_ERROR, progress=False, step=900, hops=12)
        self.assertEqual(chain.sends(), 3)
        chain.linked(rows)
        self.assertEqual([row["chain_continuations"] for row in rows], [1, 2, 3, 3])
        self.assertEqual((rows[-1]["state"], rows[-1]["last_error"]), ("retry_budget_exhausted", "chain_cap"))

    def test_a_transient_failure_after_progress_still_spends_a_continuation(self):
        chain = ChainWorld(self, max_chain_continuations=3, max_recovery_attempts=10, **UNPACED)
        chain.start(SERVER_5XX)
        rows = chain.run(SERVER_5XX, progress=True, step=5, hops=12)
        self.assertEqual(chain.sends(), 3)
        chain.linked(rows)
        self.assertEqual([row["chain_continuations"] for row in rows], [1, 2, 3, 3])
        self.assertEqual((rows[-1]["state"], rows[-1]["last_error"]), ("retry_budget_exhausted", "chain_cap"))

    def test_a_chain_already_at_its_cap_from_other_failures_stays_blocked(self):
        """Three transient continuations spend the cap of 3; the usage limit that ends the third one's turn, after
        it made progress, is born stopped at the cap like any other failure."""
        chain = ChainWorld(self, max_chain_continuations=3, max_recovery_attempts=10, **UNPACED)
        chain.start(SERVER_5XX)
        self.assertTrue(chain.hop(SERVER_5XX, progress=True, step=5))
        self.assertTrue(chain.hop(SERVER_5XX, progress=True, step=5))
        self.assertTrue(chain.hop(USAGE_ERROR, progress=True, step=5))
        rows = chain.rows()
        chain.linked(rows)
        self.assertEqual(rows[-1]["category"], "usage_limit")
        self.assertEqual([row["chain_continuations"] for row in rows], [1, 2, 3, 3])
        self.assertEqual((rows[-1]["state"], rows[-1]["last_error"]), ("retry_budget_exhausted", "chain_cap"))
        self.assertFalse(chain.w.tick_until_sent(chain.thread, step=900, limit=40))
        self.assertEqual(chain.sends(), 3)

    def test_a_usage_limit_after_progress_spends_none_but_a_later_transient_one_does(self):
        """Mixed: the usage links after progress cost nothing, the transient ones one each, so a cap of 3 is reached
        at the third transient continuation however many usage limits came between."""
        chain = ChainWorld(self, max_chain_continuations=3, max_recovery_attempts=10, **UNPACED)
        chain.start(SERVER_5XX)                                    # root: transient, its claim spends 1
        for error in (USAGE_ERROR, USAGE_ERROR, SERVER_5XX, USAGE_ERROR, USAGE_ERROR, SERVER_5XX, USAGE_ERROR):
            self.assertTrue(chain.hop(error, progress=True, step=900))
        rows = chain.rows()
        chain.linked(rows)
        self.assertEqual(chain.sends(), 7)
        self.assertEqual([row["chain_continuations"] for row in rows], [1, 1, 1, 2, 2, 2, 3, 3])
        self.assertEqual((rows[-1]["state"], rows[-1]["last_error"]), ("retry_budget_exhausted", "chain_cap"))

    def test_the_no_progress_budget_still_stops_a_usage_run_that_does_nothing(self):
        chain = ChainWorld(self, max_no_progress=3, max_chain_continuations=10, **UNPACED)
        chain.start(USAGE_ERROR)
        rows = chain.run(USAGE_ERROR, progress=False, step=900, hops=12)
        self.assertEqual(chain.sends(), 3)
        self.assertEqual([row["no_progress_count"] for row in rows], [0, 1, 2, 3])
        self.assertEqual((rows[-1]["state"], rows[-1]["last_error"]),
                         ("no_progress_exhausted", "no_progress_budget"))

    def test_the_daily_claim_cap_and_the_spacing_still_hold(self):
        """At the engine's own caps (A20): at most 5 claims in any 24 h, at least 15 minutes apart, however long the
        usage chain runs without spending its cap."""
        chain = ChainWorld(self)
        chain.start(USAGE_ERROR)
        chain.run(USAGE_ERROR, progress=True, step=900, hops=12, limit=200)
        self.assertGreater(chain.sends(), 6, "the chain went past the default cap")
        times = chain.sent_at
        for at in times:
            self.assertLessEqual(sum(1 for other in times if at <= other < at + DAY), 5, times)
        for earlier, later in zip(times, times[1:]):
            self.assertGreaterEqual(later - earlier, 15 * 60)


PARENT, CHILD = "parent-0073", "child-0073"
FAILED_TURN = "0a1b2c3d-0007-7000-8000-000000000073"


class ClaimPriceTests(unittest.TestCase):
    """The store's half: what one claim of a chain's child costs, and that a claim given back returns exactly that."""

    def child(self, *, category="usage_limit", progress=True):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        store = Store(Path(temp.name))
        self.addCleanup(store.close)
        store.register(failure(PARENT, THREAD, "0a1b2c3d-0002-7000-8000-000000000002", category), 100.0)
        with closing(raw(temp.name)) as db:
            # The parent's continuation was claimed (2 links so far) and its turn ran: an outcome, nothing in flight.
            force(db, PARENT, state="recovered", last_error="progress_then_turn_failed", submitted_at=151.0,
                  last_claim_at=151.0, recovery_turn_id=FAILED_TURN, turn_started_at=155.0, resumed_at=155.0,
                  first_queued_at=152.0, recovery_turn_status="failed", outcome_at=170.0, chain_continuations=2,
                  no_progress_count=1)
        store.register(failure(CHILD, THREAD, FAILED_TURN, category), 300.0, state="waiting_poll",
                       next_retry_at=360.0, owner_id=PARENT, failed_turn_progress=progress, limits=LIMITS)
        store.set_enabled(True, 100.0)
        return store, temp.name

    def counters(self, store):
        row = store.get(CHILD)
        return row["chain_continuations"], row["no_progress_count"], row["recovery_attempts"]

    def test_a_usage_limit_after_progress_claims_without_a_link_and_a_release_gives_back_none(self):
        store, _ = self.child()
        self.assertEqual(self.counters(store), (2, 1, 0))
        self.assertEqual(store.reserve_detailed(CHILD, 400.0, limits=LIMITS, gates=ALL_PASS), (True, None, None))
        self.assertEqual(self.counters(store), (2, 1, 0))
        self.assertTrue(store.release_claim(CHILD, "waiting_poll", "released_before_send", 401.0))
        self.assertEqual(self.counters(store), (2, 1, 0))

    def test_a_usage_limit_after_no_progress_spends_one_and_gets_it_back(self):
        store, _ = self.child(progress=False)
        self.assertEqual(self.counters(store), (2, 2, 0))
        self.assertTrue(store.reserve_detailed(CHILD, 400.0, limits=LIMITS, gates=ALL_PASS)[0])
        self.assertEqual(self.counters(store), (3, 2, 0))
        self.assertTrue(store.release_claim(CHILD, "waiting_poll", "released_before_send", 401.0))
        self.assertEqual(self.counters(store), (2, 2, 0))

    def test_a_transient_failure_after_progress_spends_one(self):
        store, _ = self.child(category="server_5xx")
        self.assertTrue(store.reserve_detailed(CHILD, 400.0, limits=LIMITS, gates=ALL_PASS)[0])
        self.assertEqual(self.counters(store), (3, 1, 1))

    def test_a_child_whose_budget_was_given_back_spends_one_again(self):
        """Give attempts back zeroes the child's counters: its count no longer says what its failed turn did."""
        store, root = self.child()
        with closing(raw(root)) as db:
            force(db, CHILD, chain_continuations=0, no_progress_count=1, budget_resets=1)
        self.assertTrue(store.reserve_detailed(CHILD, 400.0, limits=LIMITS, gates=ALL_PASS)[0])
        self.assertEqual(self.counters(store), (1, 1, 0))

    def test_a_child_at_the_cap_is_refused_whatever_its_failed_turn_did(self):
        store, root = self.child()
        with closing(raw(root)) as db:
            force(db, CHILD, chain_continuations=6)
        self.assertEqual(store.reserve_detailed(CHILD, 400.0, limits=LIMITS, gates=ALL_PASS),
                         (False, "chain_budget", "chain_cap"))
        self.assertEqual(self.counters(store), (6, 1, 0))


if __name__ == "__main__":
    unittest.main()
