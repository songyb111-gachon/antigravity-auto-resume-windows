"""Every offered capability sharing a decision moment has a documented pair."""
import re
from itertools import combinations
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest import TestCase

from antigravity_auto_resume_advanced.pairs import MOMENTS, PAIRS
from antigravity_auto_resume_advanced.registry import offered_registry


class PairCompletenessTests(TestCase):
    def test_every_shared_moment_has_a_pair(self):
        with TemporaryDirectory() as home:
            runtime = Path(home) / "runtime"
            runtime.mkdir()
            (runtime / "python.exe").touch()
            offered = set(offered_registry(Path(home)).ids)
        self.assertEqual(set(MOMENTS), offered)
        shared = {frozenset((left, right)) for left, right in combinations(offered, 2)
                  if MOMENTS[left] & MOMENTS[right]}
        self.assertEqual(set(PAIRS), shared)
        written = set()
        for source in Path(__file__).parent.glob("test_*.py"):
            written |= set(re.findall(r"^class (\w+)\(", source.read_text(encoding="utf-8"), re.M))
        for result, test in PAIRS.values():
            self.assertIn(test, written, "the pair's own test")
            self.assertIn(result, ("COMPOSE", "SPLIT", "EXCLUSIVE"))
            self.assertTrue(test.endswith("Tests"))
