"""A tended capability whose `make` raises fails only its own tend at P8.

Taken from Codex Auto Resume's v0.6.27 line: the tick used to let the raise out of the whole
tick, so one faulty `make` stopped the clean-up of every other run kind. Now that capability's
tend alone fails (it is off or watched; its make is asked again on the next tick) and the tick
goes on to the others.

Run from the repository root:

    PYTHONPATH=src python -m unittest discover -s advanced/tests
"""
from __future__ import annotations

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

import advancedcase as ac  # noqa: E402
from antigravity_auto_resume.domain.plug import DEFER, Point  # noqa: E402
from antigravity_auto_resume_advanced import runtime as advanced_runtime  # noqa: E402
from antigravity_auto_resume_advanced.runtime import TENDED  # noqa: E402


class TendMakeRaisesTests(ac.AdvancedCase):
    def definitions(self):
        faulty_asked = []
        tended = []

        class Tended:
            def __init__(self, paths):
                self.paths = paths

            def tend(self, view):
                tended.append(self.paths)
                return DEFER

        def raising(paths):
            faulty_asked.append(paths)
            raise RuntimeError("a make that raises")

        faulty = ac.definition(id=TENDED[0], make=raising, points=frozenset({Point.TICK}),
                                journal_prefix="ta")
        others = [ac.definition(id=name, make=Tended, points=frozenset({Point.TICK}), journal_prefix=prefix)
                  for name, prefix in zip(TENDED[1:3], ("tb", "tc"))]
        return faulty, others, faulty_asked, tended

    def test_the_tick_goes_on_to_the_other_tended_capabilities(self):
        faulty, others, faulty_asked, tended = self.definitions()
        runtime = self.runtime(faulty, *others)
        self.assertEqual(runtime.tick(None), DEFER)          # no raise out of the tick
        self.assertEqual(len(faulty_asked), 1)
        self.assertEqual(len(tended), len(others))           # every other one was tended
        runtime.tick(None)
        self.assertEqual(len(faulty_asked), 2)               # the make is asked again next tick
        self.assertEqual(len(tended), 2 * len(others))

    def test_a_watched_capability_whose_make_raises_does_not_stop_the_tick_either(self):
        faulty, others, faulty_asked, tended = self.definitions()
        runtime = self.runtime(faulty, *others)
        self.arm(runtime, faulty.id, state="shadow")
        self.assertEqual(runtime.tick(None), DEFER)
        self.assertEqual(len(tended), len(others))


if __name__ == "__main__":
    unittest.main()
