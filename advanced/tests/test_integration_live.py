"""Opt-in, READ-ONLY checks against the conversations of `agy` on this PC.

Set ANTIGRAVITY_AR_LIVE=1 on Windows to run them. They exercise the read paths of *Recover agy CLI conversations*: the
store beside the desktop app's, what is at work in it, and a detection pass over it. They start no program - no `agy`
either - send nothing, write nothing and touch no conversation.

What they print is fixed words, as tests/test_integration_live.py's: no path, id, name or text of anything read. The same
checks run in the ordinary suite over a scratch store (ScratchStoreTests), so they are known to work without anyone's data
having been read. The desktop app's side is tests/test_integration_live.py's.
"""
from __future__ import annotations

import os
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import patch

from antigravity_auto_resume import failures as failure_kinds
from antigravity_auto_resume.antigravity import paths
from antigravity_auto_resume.domain import ids
from antigravity_auto_resume_advanced.engine import cli_process, cli_sessions
from tests import test_integration_live as standard
from tests.test_antigravity_adapter import UUID_TOP_A

LIVE = standard.LIVE


class ReadOnlyChecks:
    """The checks, without a store: LiveReadOnlyTests gives them this PC's, ScratchStoreTests a scratch one."""

    desktop: Path | None = None
    hold, read = standard.ReadOnlyChecks.hold, standard.ReadOnlyChecks.read

    def store(self):
        home = cli_sessions.local_home(self.desktop) if self.desktop is not None else None
        if home is None or not paths.summaries_db(home).is_file():
            self.skipTest("no store of agy's here")
        return cli_sessions.CliSource(home, self.desktop)

    def test_the_store_lists_conversations_by_id(self):
        rows = self.read("the store", self.store().conversations)
        self.hold(isinstance(rows, list), "the store is not a list")
        self.hold(all(ids.is_uuid(row["conversation_id"]) for row in rows), "a conversation has no usable id")

    def test_what_is_at_work_is_answered(self):
        seen = self.read("what is at work", lambda: self.store().activity())
        self.hold(set(seen) == {"history", "running", "queued"}, "the answer is not the three known")
        self.hold(seen["history"] in (True, False, None), "whether the history caught up is not one of three answers")
        for word in ("running", "queued"):
            self.hold(seen[word] is None or type(seen[word]) is int and seen[word] >= 0, "a count is not a count")

    def test_a_detection_pass_reads_and_runs_nothing(self):
        source = self.store()
        with patch.object(cli_process, "Child", side_effect=AssertionError("a run")):
            failures = self.read("the failures", lambda: source.latest_failures(time.time() - 30 * standard.DAY))
        self.hold(isinstance(failures, list), "the failures are not a list")
        for record in failures:
            self.hold(ids.is_uuid(record["thread_id"]), "a failure has no usable id")
            self.hold(record["category"] == failure_kinds.USAGE_LIMIT, "a failure listed is not a usage limit")
            self.hold(0 < record["completed_at"] <= time.time() + 60, "a stop's time is not in the past")


@unittest.skipUnless(LIVE and os.name == "nt", "set ANTIGRAVITY_AR_LIVE=1 on Windows to run live read-only checks")
class LiveReadOnlyTests(ReadOnlyChecks, unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.desktop = paths.resolve_home()


@unittest.skipUnless(os.name == "nt", "Windows")
class ScratchStoreTests(ReadOnlyChecks, unittest.TestCase):
    """The checks over a store made here, with one conversation of agy's stopped at its limit."""

    def setUp(self):
        from advanced.tests.test_advanced_cli_detection import CliDetectionTests
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.desktop = Path(folder.name).resolve() / "antigravity"
        self.home = self.desktop.parent / cli_sessions.CLI_DIRECTORY
        self.summaries = []
        CliDetectionTests.seed(self, UUID_TOP_A)

    def files(self):
        return {str(path.relative_to(self.home)): path.read_bytes()
                for path in self.home.rglob("*") if path.is_file()}

    def test_the_store_is_left_as_it_was_and_no_program_starts(self):
        before = self.files()
        self.assertEqual(len(self.store().latest_failures(0)), 1, "the pass has a stop to find")
        with patch("subprocess.Popen", side_effect=AssertionError("a program")):
            for name in unittest.TestLoader().getTestCaseNames(ReadOnlyChecks):
                getattr(self, name)()
        self.assertEqual(self.files(), before)

    def test_a_failure_names_nothing_it_read(self):
        paths.summaries_db(self.home).write_bytes(b"not a database")
        with self.assertRaises(AssertionError) as failed:
            self.test_the_store_lists_conversations_by_id()
        self.assertIn("the store could not be read", str(failed.exception))
        self.assertIsNone(failed.exception.__context__)
        self.assertNotIn(str(self.home), str(failed.exception))


class OptInTests(unittest.TestCase):
    def test_agys_live_checks_are_skipped_unless_asked_for(self):
        self.assertEqual(getattr(LiveReadOnlyTests, "__unittest_skip__", False), not (LIVE and os.name == "nt"))


if __name__ == "__main__":
    unittest.main()
