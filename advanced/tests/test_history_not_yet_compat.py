"""v0.6.26 final: the compatibility checks of a fresh Codex home with no history database yet.

Moved from tests/test_history_not_yet.py (CompatTests) when the registry's local checks moved from the standard
edition to the advanced edition's codex/legacy/compat. The rule is the same as the readers' there: absent history is
"not yet" while the newest state database holds no conversation, and the alarm it was when one holds one.
"""
from __future__ import annotations

from pathlib import Path
import tempfile
import unittest

import codexsim
from antigravity_auto_resume.codex import LocalSource
from antigravity_auto_resume_advanced.codex.legacy import compat
from antigravity_auto_resume_advanced.codex.legacy.compat import probes
from test_history_not_yet import add_conversation, without_history


class CompatTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "codex-home"
        codexsim.CodexHome(self.root)
        self.source = LocalSource(self.root)

    def checks(self):
        found = probes.source_checks(self.source)
        return found["history_schema"], found["projection_table"]

    def test_a_fresh_homes_history_checks_do_not_apply_yet(self):
        without_history(self.root)
        self.assertEqual(self.checks(), (compat.NOT_APPLICABLE, compat.NOT_APPLICABLE))

    def test_with_a_conversation_they_stay_unavailable(self):
        without_history(self.root)
        add_conversation(self.root)
        self.assertEqual(self.checks(), (compat.UNAVAILABLE, compat.UNAVAILABLE))
        self.assertEqual(probes.source_checks(self.source)["lock_directory"], compat.FAIL)

    def test_a_history_that_is_there_passes_as_it_did(self):
        self.assertEqual(self.checks(), (compat.PASS, compat.PASS))


if __name__ == "__main__":
    unittest.main()
