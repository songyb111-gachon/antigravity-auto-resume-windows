r"""Diagnostics shows the watcher's memory now beside its peak: a peak alone reads as if it used that much all the time.

`memory_now` is an optional key of the `watcher` of the Dashboard's own read (the bridge's `dashboard` command) and of no
other: there only where the running watcher's process was read, by the pid and the start its heartbeat recorded
(win/ownprocess.py private_bytes_of, control/watcher.py add_memory_now). The window half reads the source of the Diagnostics
page and of the snapshot's writer: the row is built hidden, shown only for a value above zero, in the peak's own unit, and
the peak shown is never below it. The words half holds the catalogs.
"""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

import guiscan
from antigravity_auto_resume import config, controlcli, l10n
from antigravity_auto_resume.control import Control
from antigravity_auto_resume.store import Store
from antigravity_auto_resume.win import ownprocess

ROOT = Path(__file__).resolve().parents[1]
KEY = "diag.memory_now"
PEAK = "diag.memory_peak"
LOCALES = ROOT / "src" / "antigravity_auto_resume" / "locales"
BASES = ROOT / "build" / "l10n"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def catalog(folder: Path, locale: str) -> dict:
    return json.loads((folder / ("%s.json" % locale)).read_text(encoding="utf-8"))


def locales() -> list[str]:
    return sorted(path.stem for path in LOCALES.glob("*.json"))


class WordsTests(unittest.TestCase):
    def test_every_language_has_the_word_beside_the_peaks(self):
        found = locales()
        self.assertEqual(len(found), 22)
        for locale in found:
            with self.subTest(locale):
                words = catalog(LOCALES, locale)
                self.assertTrue(words[KEY].strip())
                keys = list(words)
                self.assertEqual(keys.index(KEY), keys.index(PEAK) + 1, "right after the peak's word")
        self.assertEqual(catalog(LOCALES, "en")[KEY], "Current memory")
        self.assertEqual(catalog(LOCALES, "ko")[KEY], "현재 메모리")

    def test_no_language_says_the_peaks_word_for_it(self):
        for locale in locales():
            with self.subTest(locale):
                words = catalog(LOCALES, locale)
                self.assertNotEqual(words[KEY], words[PEAK])

    def test_the_bases_say_the_english_they_were_made_from(self):
        digest = hashlib.sha256(b"Current memory").hexdigest()[:16]
        for locale in locales():
            if locale == "en":
                continue
            with self.subTest(locale):
                basis = json.loads((BASES / ("%s.basis.json" % locale)).read_text(encoding="utf-8"))
                self.assertEqual(basis[KEY], digest)

    def test_the_shipped_loader_finds_it_in_korean(self):
        self.assertEqual(l10n.catalog("ko")[KEY], "현재 메모리")


class WindowTests(unittest.TestCase):
    def test_the_row_is_built_hidden_right_after_the_peaks(self):
        body = guiscan.member_body("SettingsForm", "DiagnosticsSteps")
        peak = body.index('diagMemory = Fact(facts, S("diag.memory_peak", "Peak memory"));')
        now = body.index('diagMemoryNow = Fact(facts, S("diag.memory_now", "Current memory"));')
        self.assertEqual(body[peak:now].count("Fact("), 1, "no row between the peak's and the new one")
        self.assertLess(now, body.index('S("diag.state_access"'))
        self.assertIn("diagMemoryNowName = (Label)facts.Controls[facts.Controls.Count - 2];", body)
        # name and value both out of the grid until the bridge says a value (a hidden row of an auto-sized grid takes no height)
        self.assertIn("diagMemoryNow.Visible = diagMemoryNowName.Visible = false;", body)
        # stretched across its column like the other values, so a longer one wraps rather than being cut off
        self.assertRegex(body, r"diagMemory, diagMemoryNow, diagStateAccess")

    def test_the_snapshot_shows_it_only_for_a_value_and_says_it_in_the_peaks_unit(self):
        body = guiscan.member_body("SettingsForm", "ApplySnapshot")
        self.assertIn('double now = Number(watcher, "memory_now");', body)
        self.assertIn("diagMemoryNow.Visible = diagMemoryNowName.Visible = now > 0;", body)
        self.assertRegex(body, r'if \(now > 0\) diagMemoryNow\.Text = S\("diag\.memory_mb", "\{n\} MB", "n",\s+Math\.Ceiling\(now /')
        # the peak is a heartbeat old: it is never shown below what the watcher holds now
        self.assertIn("peak = Math.Max(peak, now);", body)
        self.assertLess(body.index("peak = Math.Max(peak, now);"), body.index("diagMemory.Text = peak > 0"))

    def test_the_fields_are_declared_once(self):
        whole = guiscan.whole()
        self.assertEqual(len(re.findall(r"private Label diagMemoryNow, diagMemoryNowName;", whole)), 1)


class ProcessTests(unittest.TestCase):
    """A child of this test's own, holding a known amount of memory, stands for the watcher."""
    HELD = 64 * ownprocess.MIB

    @classmethod
    def setUpClass(cls):
        cls.started = time.time()
        cls.child = subprocess.Popen(
            [sys.executable, "-I", "-c", "import sys; held = bytearray(b'x' * %d); print('ready', flush=True); sys.stdin.read()"
             % cls.HELD], stdin=subprocess.PIPE, stdout=subprocess.PIPE, creationflags=NO_WINDOW)
        cls.child.stdout.readline()

    @classmethod
    def tearDownClass(cls):
        cls.child.stdin.close()
        cls.child.wait(timeout=30)
        cls.child.stdout.close()

    def test_a_process_of_known_size_is_read(self):
        read = ownprocess.private_bytes_of(self.child.pid, self.started + 0.5)
        self.assertGreaterEqual(read, self.HELD)
        self.assertLess(read, self.HELD + 64 * ownprocess.MIB)

    def test_a_reused_id_is_another_process(self):
        # The heartbeat says its watcher began an hour after, or ten minutes before, this process was made.
        self.assertIsNone(ownprocess.private_bytes_of(self.child.pid, self.started + 3600))
        self.assertIsNone(ownprocess.private_bytes_of(self.child.pid, self.started - 600))

    def test_a_process_that_ended_or_is_no_process_gives_nothing(self):
        started = time.time()
        gone = subprocess.Popen([sys.executable, "-I", "-c", ""], creationflags=NO_WINDOW)
        gone.wait(timeout=30)                                        # its handle is still held here: its exit time says so
        self.assertIsNone(ownprocess.private_bytes_of(gone.pid, started + 0.5))
        for pid in (0, -4, None, True, "12", 2 ** 32, 1.5):
            with self.subTest(pid=pid):
                self.assertIsNone(ownprocess.private_bytes_of(pid, started))
        for when in (None, float("nan"), "now"):
            with self.subTest(started=when):
                self.assertIsNone(ownprocess.private_bytes_of(self.child.pid, when))


class ReadTests(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.paths = config.Paths(Path(self.folder.name) / "product")
        self.paths.ensure()
        self.control = Control(self.paths)
        with Store(self.paths.state_dir) as store:
            store.heartbeat(time.time(), pid=4321, session_id="s", started_at=1000.0, ok=True,
                            engine_state="ready", code_version="0.1.0", memory_peak=50 * ownprocess.MIB)

    def asked(self, command, running=True, answer=44 * ownprocess.MIB):
        with patch.object(Control, "watcher_running", lambda _self: running), \
             patch.object(ownprocess, "private_bytes_of", return_value=answer) as read:
            reply = controlcli.dispatch(self.control, command, {})
        self.assertTrue(reply["ok"], reply)
        return reply["status"]["watcher"], read

    def test_the_dashboards_read_carries_it_by_the_heartbeats_pid_and_start(self):
        watcher, read = self.asked("dashboard")
        self.assertEqual(watcher["memory_now"], 44 * ownprocess.MIB)
        read.assert_called_once_with(4321, 1000.0)

    def test_there_is_no_key_for_a_watcher_not_running_or_not_readable(self):
        for running in (False, None):
            with self.subTest(running=running):
                watcher, read = self.asked("dashboard", running=running)
                self.assertNotIn("memory_now", watcher)
                read.assert_not_called()
        self.assertNotIn("memory_now", self.asked("dashboard", answer=None)[0])

    def test_no_other_command_reads_the_watchers_process(self):
        watcher, read = self.asked("status")
        self.assertNotIn("memory_now", watcher)
        read.assert_not_called()
        for path in (ROOT / "tests" / "golden").rglob("*.json"):
            with self.subTest(path.name):
                self.assertNotIn('"memory_now"', path.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
