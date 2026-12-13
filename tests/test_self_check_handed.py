"""Handed records keep their waits without setting a Desktop history warning.

The handed-record harness uses codexsim, and the Desktop relay and homes are scratch fixtures.
"""
from __future__ import annotations

import json
from pathlib import Path
import sys
import unittest

_HERE = str(Path(__file__).resolve().parent)
for entry in (str(Path(_HERE).parent / "src"), _HERE):
    if entry not in sys.path:
        sys.path.insert(0, entry)

from antigravity_auto_resume import machine  # noqa: E402
from test_engine import T1  # noqa: E402
from test_recovery_blocked import Watcher  # noqa: E402
import test_plug_records as plug_records  # noqa: E402  (a module, so its cases are not bound here)


def judged(case):
    """Read the Desktop history self-check over a fake engine with handed records."""
    h = case.h
    watcher = Watcher(case.root / "product")
    watcher.relay_status = lambda: ("on", (1234, 500.0))
    for _ in range(3):
        watcher._self_check(h.store, h.engine, 500.0)
    case.assertEqual(watcher.failures, [])
    return json.loads(watcher.paths.self_check_file.read_text(encoding="utf-8"))["blocked"]


class HandedTests(plug_records.RecordCase):
    def test_a_handed_record_keeps_its_wait_without_a_false_history_warning(self):
        self.h.backend.loaded_map[T1] = "notLoaded"
        plug = self.plug()
        self.h.tick()
        self.assertEqual(plug.moves[-1], ("waiting", "thread_available", "notLoaded"))
        self.assertEqual(self.h.backend.send_calls, [])
        self.assertEqual(self.h.store.records_in(machine.WAITING, home_key=""), [], "no record of core's waits")
        self.assertIsNone(judged(self))
        self.assertEqual(getattr(self.h.engine, "handed_waits", None), {T1: "notLoaded"})

    def test_a_handed_record_that_went_says_nothing(self):
        plug = self.plug()
        self.h.tick()
        self.assertEqual(plug.moves[-1][0], "sent")
        self.assertIsNone(judged(self))
        self.assertEqual(getattr(self.h.engine, "handed_waits", None), {})


if __name__ == "__main__":
    unittest.main()
