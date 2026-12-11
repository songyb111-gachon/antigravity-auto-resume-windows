"""advanced-reset-go-on over a state that cannot be read refuses, it does not raise.

Taken from Codex Auto Resume's v0.6.27 line: every other card answers `state_unavailable` for a
state it cannot read; this one read the rule outside any guard and let the error out of the bridge.

Run from the repository root:

    PYTHONPATH=src python -m unittest discover -s advanced/tests
"""
from __future__ import annotations

from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

import advancedcase as ac  # noqa: E402
from antigravity_auto_resume_advanced.control import resets  # noqa: E402
from antigravity_auto_resume_advanced.state import StateError  # noqa: E402
from antigravity_auto_resume_advanced.vocabulary import Refusal  # noqa: E402


class GoOnUnreadableTests(ac.AdvancedCase):
    def unreadable(self, *unused, **unused_too):
        raise StateError("the state cannot be read")

    def test_a_state_that_cannot_be_read_refuses_with_state_unavailable(self):
        runtime = self.runtime()
        generation = runtime.state.meta()["generation"]
        with patch.object(runtime.state, "reset_rule", self.unreadable):
            answer = resets.go_on(runtime, 1, generation)
        self.assertEqual((answer["done"], answer["refusal"]), (False, Refusal.STATE_UNAVAILABLE))

    def test_a_rule_that_is_not_there_is_still_unknown_and_a_stale_generation_still_stale(self):
        runtime = self.runtime()
        generation = runtime.state.meta()["generation"]
        self.assertEqual(resets.go_on(runtime, 1, generation)["refusal"], Refusal.UNKNOWN_RULE)
        self.assertEqual(resets.go_on(runtime, 1, generation + 1)["refusal"], Refusal.STALE_GENERATION)
        self.assertEqual(resets.go_on(runtime, "1", generation)["refusal"], Refusal.INVALID_REQUEST)


if __name__ == "__main__":
    unittest.main()
