"""The registry's own check (`problems`) names a wording key given twice, a `requires` id that is
not shaped like an id, and a `sends` that disagrees with the points.

Taken from Codex Auto Resume's v0.6.27 line. The shipped registry has no problem under the new
rules, and each new finding is named alone (one problem, one name).

Run from the repository root:

    PYTHONPATH=src python -m unittest discover -s advanced/tests
"""
from __future__ import annotations

from dataclasses import replace
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

import advancedcase as ac  # noqa: E402
from antigravity_auto_resume.domain.plug import Point  # noqa: E402
from antigravity_auto_resume_advanced import registry, runtime  # noqa: E402
from antigravity_auto_resume_advanced.registry import problems  # noqa: E402
from antigravity_auto_resume_advanced.vocabulary import CapabilityKind, WordingKey  # noqa: E402


class RegistryChecksTests(unittest.TestCase):
    def shipped(self, capability):
        return next(definition for definition in registry.DEFINITIONS if definition.id == capability)

    def test_every_shipped_definition_keeps_the_new_rules_too(self):
        for definition in registry.DEFINITIONS:
            with self.subTest(definition.id):
                self.assertEqual(problems(definition), [])

    def test_a_wording_key_given_twice_is_named(self):
        base = ac.definition()
        self.assertEqual(problems(replace(base, wordings=(WordingKey.FLEET_ALIAS, WordingKey.FLEET_FOLDER))), [])
        self.assertEqual(problems(replace(base, wordings=(WordingKey.FLEET_ALIAS, WordingKey.FLEET_ALIAS))),
                         ["wordings"])
        self.assertEqual(problems(replace(base, wordings=[WordingKey.FLEET_ALIAS])), ["wordings"], "a tuple, as the rest")

    def test_a_required_id_that_has_no_ids_shape_is_named(self):
        base = ac.definition()
        for malformed in ("Not An Id", "", "x", "9lives", "a" * 49):
            with self.subTest(malformed=malformed):
                self.assertEqual(problems(replace(base, requires=(malformed,))), ["requires"])
        self.assertEqual(problems(replace(base, requires=("prompt_queue",))), [])

    def test_a_sends_that_disagrees_with_the_points_is_named(self):
        base = ac.definition()
        self.assertEqual(problems(replace(base, sends=False)), ["sends"], "it answers at points that send")
        self.assertEqual(problems(replace(base, sends=True)), [])
        self.assertEqual(problems(replace(base, sends=None)), [])
        pause = self.shipped("usage_pause")                      # P3 and P8: sends nothing, and says so
        self.assertEqual((pause.sends, problems(pause)), (False, []))
        steer = self.shipped("steer_send")                       # P8 alone: sends, and says so
        self.assertEqual((steer.sends, problems(steer)), (True, []))
        self.assertEqual(problems(replace(pause, points=frozenset({Point.GATES, Point.SENDER}))), ["sends"])
        action = next(definition for definition in registry.DEFINITIONS if definition.kind == CapabilityKind.ACTION)
        self.assertEqual(problems(replace(action, sends=True)), ["sends"], "an action sends nothing to Codex")

    def test_three_problems_are_named_one_each(self):
        found = problems(replace(ac.definition(), wordings=(WordingKey.FLEET_ALIAS,) * 2, requires=("",),
                                 sends=False))
        self.assertEqual(sorted(found), ["requires", "sends", "wordings"])

    def test_the_registrys_sending_points_are_the_runtimes(self):
        self.assertEqual(registry.SENDING_POINTS, frozenset(runtime.SENDING))


if __name__ == "__main__":
    unittest.main()
