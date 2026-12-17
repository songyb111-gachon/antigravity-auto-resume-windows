"""Opt-in, READ-ONLY checks against the Antigravity on this PC.

Set ANTIGRAVITY_AR_LIVE=1 on Windows to run them. They never send a continuation, never write a relay request, never
start the Desktop and never touch a conversation. They only exercise the product's real read paths: the Desktop's signed
executable and its version, the conversation history, how a conversation is judged free, one quota reading, and a
detection pass over the real history. `agy usage --json` is the one program started, hidden, exactly as the watcher starts
it (it keeps a log of its own, as it does for the watcher); it runs no turn.

What they print is fixed words: no path, id, name, title or text of anything read. A check that fails says which one,
and an error from a reader gives its type alone.

The same checks run in the ordinary suite over a scratch Antigravity home (ScratchHomeTests), so they are known to work
without anyone's data having been read.
"""
from __future__ import annotations

from contextlib import closing
import os
from pathlib import Path
import sqlite3
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
for entry in (str(Path(_HERE).parent / "src"), _HERE):
    if entry not in sys.path:
        sys.path.insert(0, entry)

from antigravity_auto_resume import failures as failure_kinds  # noqa: E402
from antigravity_auto_resume.antigravity import AntigravitySource, paths, quota, transport  # noqa: E402
from antigravity_auto_resume.compat import probes  # noqa: E402
from antigravity_auto_resume.domain import ids  # noqa: E402
from antigravity_auto_resume.win.sync import Mutex, StopEvent  # noqa: E402

LIVE = os.environ.get("ANTIGRAVITY_AR_LIVE") == "1"
ABSENT = "00000000-0000-4000-8000-000000000000"
LOOKED_AT = 20
DAY = 86400.0


class ReadOnlyChecks:
    """The checks, without a home: LiveReadOnlyTests gives them this PC's, ScratchHomeTests a scratch one."""

    home: Path | None = None

    def hold(self, condition, what: str) -> None:
        """assertTrue that never prints the value it looked at."""
        if not condition:
            raise self.failureException(what)

    def read(self, what: str, reader):
        """reader()'s answer, or a failure naming only the error's type: its words may hold a path."""
        try:
            return reader()
        except Exception as exc:
            failed = type(exc).__name__
        raise self.failureException("%s could not be read (%s)" % (what, failed))

    def history(self):
        if self.home is None or not paths.summaries_db(self.home).is_file():
            self.skipTest("no conversation history here")
        return AntigravitySource(self.home)

    def test_the_desktop_is_found_signed_and_its_version_reads(self):
        found = self.read("the Desktop", probes.find_desktop)
        if found.path is None:
            self.skipTest("no signed Antigravity desktop app found")
        self.hold(found.source in (probes.RUNNING, probes.DEFAULT_FOLDER), "where the app was found is not one of ours")
        self.hold(found.path.name.lower() == "antigravity.exe", "what was found is not the Desktop's executable")
        version = self.read("the version", lambda: probes.desktop_version(found))
        self.hold(isinstance(version, str) and version[:1].isdigit(), "the version is not a number")

    def test_the_history_lists_conversations_by_id(self):
        source = self.history()
        rows = self.read("the history", source.conversations)
        self.hold(isinstance(rows, list), "the history is not a list")
        self.hold(all(ids.is_uuid(row["conversation_id"]) for row in rows), "a conversation has no usable id")
        self.hold(self.read("the summaries", source.summary_problem) is None, "the history reports a problem")

    def test_whether_a_conversation_is_free_is_answered_and_never_for_one_that_is_not_there(self):
        source = self.history()
        with tempfile.TemporaryDirectory() as product:
            # Over an empty product folder no relay is on: a conversation can be judged, and nothing could be sent.
            backend = transport.AntigravityBackend(self.home, product_home=product)
            identity = backend.app_identity()
            for row in self.read("the history", source.conversations)[:LOOKED_AT] + [{"conversation_id": ABSENT}]:
                state = self.read("a conversation's state", lambda: backend.loaded(row["conversation_id"], identity))
                self.hold(state in ("notLoaded", "unknown"), "a conversation reads as ready with no relay on")
            self.hold(not os.listdir(product), "a look wrote into the product's folder")

    def test_one_quota_reading_is_shape_safe(self):
        if quota.agy_path() is None:
            self.skipTest("agy is not found")
        with tempfile.TemporaryDirectory() as folder:
            reading = self.read("the quota", quota.QuotaReader(cwd=folder)._take)
        self.hold(sorted(reading) == sorted(quota.KNOWN_POOLS), "the pools are not the ones known")
        for entry in reading.values():
            self.hold(entry["available"] in (True, False, None), "a pool's answer is not one of three")
            self.hold(set(entry) == {"available", "reset_at", "buckets", "reason"}, "a pool carries a field not known")
        text = repr(reading).lower()
        for forbidden in ("email", "token", "account", "credit", "@"):
            self.hold(forbidden not in text, "the parsed reading carries an account's facts")

    def test_a_detection_pass_reads_and_sends_nothing(self):
        source = self.history()
        with patch.object(transport.AntigravityBackend, "send", side_effect=AssertionError("a send")):
            failures = self.read("the failures", lambda: source.latest_failures(time.time() - 30 * DAY))
        self.hold(isinstance(failures, list), "the failures are not a list")
        for record in failures:
            self.hold(ids.is_uuid(record["thread_id"]), "a failure has no usable id")
            self.hold(failure_kinds.is_recoverable(record["category"]), "a failure listed is not one to continue")
            self.hold(0 < record["completed_at"] <= time.time() + 60, "a stop's time is not in the past")

    def test_the_single_instance_mutex_and_the_stop_event_go_round(self):
        # A Windows mutex is re-entrant within one thread; a second process being refused is
        # tests/test_engine.py SingleInstanceTests' check.
        with tempfile.TemporaryDirectory() as folder:
            name = str(Path(folder) / "live-selftest")
            with Mutex(name, timeout=0) as mutex:
                self.hold(mutex.handle is not None, "the mutex was not taken")
            with StopEvent(name) as event:
                self.hold(not event.wait(0.05), "a new stop event is already set")
                self.hold(StopEvent(name).signal(), "the stop event could not be signalled")
                self.hold(event.wait(1), "the signal did not arrive")


@unittest.skipUnless(LIVE and os.name == "nt", "set ANTIGRAVITY_AR_LIVE=1 on Windows to run live read-only checks")
class LiveReadOnlyTests(ReadOnlyChecks, unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.home = paths.resolve_home()


@unittest.skipUnless(os.name == "nt", "Windows")
class ScratchHomeTests(ReadOnlyChecks, unittest.TestCase):
    """The checks over a home made here: one conversation stopped at its limit and one at rest."""

    def setUp(self):
        from test_antigravity_passed_over import PRIVATE, PassedOverHome, _cid, _iso
        from test_antigravity_quota import _stop
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.private = PRIVATE
        sim = PassedOverHome(self.root / "desktop")
        now = time.time()
        for number, stop in ((1, _stop()), (2, None)):
            sim.seed(_cid(number), stop=stop, title=PRIVATE, user_time=_iso(now - 7200), modified_time=_iso(now - 3600))
        self.home = sim.home
        self.usage = b'{"status": "SUCCESS", "command": {"data": {"groups": []}}}'
        for target, name, value in (
                (probes, "find_desktop", lambda: probes.DesktopFound(self.root / "Antigravity.exe", probes.RUNNING)),
                (probes, "desktop_version", lambda found=None: "2.38.0"),
                (quota, "agy_path", lambda: self.root / "agy.exe")):
            guard = patch.object(target, name, value)
            guard.start()
            self.addCleanup(guard.stop)
        # QuotaReader's defaults are bound where it is defined.
        guard = patch.dict(quota.QuotaReader.__init__.__kwdefaults__,
                           {"locate": lambda: self.root / "agy.exe", "runner": lambda path, cwd: self.usage})
        guard.start()
        self.addCleanup(guard.stop)

    def files(self):
        return {str(path.relative_to(self.home)): path.read_bytes()
                for path in self.home.rglob("*") if path.is_file()}

    def test_the_home_is_left_as_it_was(self):
        before = self.files()
        self.assertEqual(len(AntigravitySource(self.home).latest_failures(0)), 1, "the pass has a stop to find")
        for name in unittest.TestLoader().getTestCaseNames(ReadOnlyChecks):
            getattr(self, name)()
        self.assertEqual(self.files(), before)

    def test_a_failure_names_nothing_it_read(self):
        with closing(sqlite3.connect(paths.summaries_db(self.home))) as db, db:
            db.execute("DROP TABLE conversation_summaries")
        with self.assertRaises(AssertionError) as failed:
            self.test_the_history_lists_conversations_by_id()
        said = str(failed.exception)
        self.assertIn("the history could not be read", said)
        self.assertIsNone(failed.exception.__context__, "the reader's own error is not printed with it")
        for private in (self.private, str(self.home), "conversation_summaries"):
            self.assertNotIn(private, said)


class OptInTests(unittest.TestCase):
    def test_the_live_class_is_skipped_unless_asked_for(self):
        self.assertEqual(getattr(LiveReadOnlyTests, "__unittest_skip__", False), not (LIVE and os.name == "nt"))


if __name__ == "__main__":
    unittest.main()
