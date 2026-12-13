"""Read the lock-directory field of a historical compatibility report."""
from __future__ import annotations

from pathlib import Path
import tempfile
import unittest

from antigravity_auto_resume_advanced.codex.legacy import compat
from antigravity_auto_resume_advanced.codex.legacy import compatio
from antigravity_auto_resume_advanced.codex.legacy import LocalSource
from codexsim import CodexHome
from test_engine import T1


class LockDirectoryCheckTests(unittest.TestCase):
    """#4's other half: the compatibility report's lock_directory check."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = CodexHome(Path(temp.name) / "codex-home")

    def check(self):
        return compatio.source_checks(LocalSource(self.home.root))["lock_directory"]

    def test_a_home_with_conversations_and_no_lock_folder_fails(self):
        self.home.add_thread(T1)
        self.assertEqual(self.check(), compat.FAIL)
        (self.home.root / "thread-writer-locks").mkdir()
        self.assertEqual(self.check(), compat.PASS)

    def test_a_home_that_never_opened_a_conversation_is_not_yet_applicable(self):
        self.assertEqual(self.check(), compat.NOT_APPLICABLE)


if __name__ == "__main__":
    unittest.main()
