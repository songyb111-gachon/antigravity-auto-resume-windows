"""No probe of these tests stands a window a person can see on a monitor (cloaked_monitor.py).

The window's own cloak is let go once it has painted, so a probe that cloaked its window before showing it put it on the desk
in full. Every probe that needs a monitor goes through CloakedMonitor, which cloaks after the first paint, reads the cloak
back, and names any window that stood there without one.
"""
from __future__ import annotations

from pathlib import Path
import re
import unittest

import cloaked_monitor

TESTS = Path(__file__).resolve().parent
# Shows its window on purpose, and only where nobody sits at the screen (WholeFirstFrameTests).
SHOWS = {"test_gui_first_frame.py"}


class CloakedMonitorTests(unittest.TestCase):
    def test_a_window_seen_without_its_cloak_is_a_problem(self):
        stayed = {"cloaked": True, "uncloaked_on_monitor": []}
        self.assertIsNone(cloaked_monitor.problem(stayed))
        self.assertIn("0,0 1000x618", cloaked_monitor.problem(dict(stayed, uncloaked_on_monitor=["0,0 1000x618"])))
        self.assertIn("could not be cloaked", cloaked_monitor.problem(dict(stayed, cloaked=False)))
        self.assertIn("did not say", cloaked_monitor.problem({"cloaked": True}))

    def test_it_cloaks_and_reads_the_cloak_back_before_it_moves_the_window_and_again_after(self):
        enter = cloaked_monitor.SOURCE[cloaked_monitor.SOURCE.index("internal static bool Enter("):]
        steps = ["DoEvents()", "if (!CloakAll() || !Cloaked(form.Handle)) return false;", "watch.Start();",
                 "SetWindowPos(form.Handle, System.IntPtr.Zero, at.X, at.Y", "if (Cloaked(form.Handle)) return true;"]
        places = [enter.index(step) for step in steps]
        self.assertEqual(places, sorted(places))

    def test_no_probe_moves_its_window_onto_a_monitor_by_itself(self):
        moved = re.compile(r"SetWindowAttribute\([^)]*\b13,|= Screen\.PrimaryScreen\.WorkingArea\.Location;")
        found = [path.name for path in sorted(TESTS.glob("test_*.py"))
                 if path.name not in SHOWS | {Path(__file__).name} and moved.search(path.read_text(encoding="utf-8"))]
        self.assertEqual(found, [])


if __name__ == "__main__":
    unittest.main()
