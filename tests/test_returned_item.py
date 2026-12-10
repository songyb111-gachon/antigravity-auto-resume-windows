"""A withdrawn continuation whose item comes back to the queue is never sent again (taken from Codex Auto Resume's
v0.6.27 line, 2026-12-11, for every backend that has a queue to take an item back from).

v0.6.26's settle (engine/reconcile.py) deleted a returned item again but kept the delivery window counted from the
FIRST delete, so the row was released - and the ordinary continuation sent a second time - seconds after the second
delete, while the item could still run. Now the pass that finds the item back deletes it again and ends the row
`submission_unknown` / `withdraw_unconfirmed`: watched as before, never released, never sent again.

The world is test_outcomes' (a real Engine, Store and LocalSource over a simulated home), in the T24/T25 flow where
the first delete is reported done while the item stays in the queue.
"""
from __future__ import annotations

from pathlib import Path
import sys
import unittest

_HERE = Path(__file__).resolve().parent
if str(_HERE) not in sys.path:
    sys.path.insert(0, str(_HERE))

from test_outcomes import World  # noqa: E402

from antigravity_auto_resume import machine  # noqa: E402


class ReturnedItemTests(unittest.TestCase):
    def take_back(self, w, how):
        """A continuation in the queue, taken back by `how`; the first delete is reported done but the item stays,
        then every later delete really deletes it."""
        w.enable()
        thread, key = w.queued()
        w.backend.delete_result = True
        how()
        w.tick(1)
        row = w.get(key)
        self.assertEqual(row["state"], "withdrawn_unconfirmed")
        self.assertTrue(row["withdraw_deleted"])
        self.assertEqual(len(w.home.queued(thread)), 1, "the item is still in the queue")
        w.backend.delete_result = None
        deletes = len(w.backend.deleted)
        w.tick(1)
        self.assertGreater(len(w.backend.deleted), deletes, "the returned item is deleted again")
        self.assertEqual(w.home.queued(thread), [])
        return thread, key

    def never_sent_again(self, w, thread, key):
        row = w.get(key)
        self.assertEqual((row["state"], row["last_error"]), ("submission_unknown", "withdraw_unconfirmed"))
        w.store.set_observe_only(False)
        w.enable()
        for _ in range(40):
            w.tick(60)
        row = w.get(key)
        self.assertNotIn(row["state"], machine.WAITING)
        self.assertNotIn("release_withdrawn", w.event_codes(key))
        self.assertEqual(w.sends(thread), 1)

    def test_a_paused_continuation_whose_item_comes_back_is_never_sent_again(self):
        w = World(self)
        thread, key = self.take_back(w, w.pause)
        self.never_sent_again(w, thread, key)

    def test_an_observe_only_take_back_whose_item_comes_back_is_never_sent_again(self):
        w = World(self)
        thread, key = self.take_back(w, lambda: w.store.set_observe_only(True))
        self.never_sent_again(w, thread, key)

    def test_a_take_back_whose_item_stays_gone_is_still_released_once(self):
        """The unchanged half: a delete that really deleted, nothing back, nothing ran - released as before."""
        w = World(self)
        w.enable()
        thread, key = w.queued()
        w.pause()
        for _ in range(8):
            w.tick(30)
        row = w.get(key)
        self.assertIn(row["state"], machine.WAITING)
        self.assertIn("release_withdrawn", w.event_codes(key))
        self.assertEqual(w.sends(thread), 1)


if __name__ == "__main__":
    unittest.main()
