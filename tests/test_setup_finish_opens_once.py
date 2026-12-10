r"""The setup program's Finish opens no second Dashboard beside one that is open.

Taken from Codex Auto Resume's v0.6.27 line, which found two Dashboards after an update in the Dashboard: one opened from the
Start menu was still starting as the Finish page closed, and the old window started one more. The Dashboard's own
OpenNewDashboard was fixed first; the setup program's Finish (build/setup/SetupWindow.cs OpenDashboard) started the Dashboard
the same way with no look at all, so the same first-seconds race stood there. The ask-then-look-then-start now lives in
gui/HostApp.cs (HandOver.OpenOnce), which both programs compile, and both open the Dashboard through it.

The harness is compiled from gui/HostApp.cs alone - what the setup program has of it, nothing of the settings window - and
calls HandOver.OpenOnce on a scratch installation whose Dashboard is tests/test_dashboard_not_opened_twice.py's stand-in:
started with no arguments it writes a mark beside itself and ends; started by the test it is the Dashboard that is open (an
offscreen, never-activated window answering the open request) or one still starting (a process with no window). No real
Dashboard is started or asked.
"""
from __future__ import annotations

import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "build"))

import guiscan  # noqa: E402
import make_setup  # noqa: E402
from test_dashboard_not_opened_twice import STAND_IN  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
SETUP_WINDOW = (ROOT / make_setup.WINDOW).read_text(encoding="utf-8")

HARNESS = r"""
using System;
using AntigravityAutoResume;

static class OpenOnceProbe
{
    static int Main(string[] args)
    {
        try { Console.Write(HandOver.OpenOnce(args[0], args[1], null) ? "True" : "False"); return 0; }
        catch (Exception error) { Console.Error.Write(error.ToString()); return 2; }
    }
}
"""


def setup_window_method(name: str) -> str:
    found = re.search(r"\n[ \t]+(?:internal |private |public )?static \w+ %s\(" % re.escape(name), SETUP_WINDOW)
    return guiscan._block(SETUP_WINDOW, found.start())


@unittest.skipUnless(os.name == "nt" and CSC.is_file(), "needs Windows and its compiler")
class FinishOpensOnceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        work = Path(cls.folder.name)
        references = ["/reference:System.dll", "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll"]
        harness = work / "probe.cs"
        harness.write_text(HARNESS, encoding="utf-8")
        cls.probe = work / "probe.exe"
        subprocess.run([str(CSC), "/nologo", "/target:exe", "/platform:x64", "/out:" + str(cls.probe), *references,
                        str(ROOT / "gui" / "HostApp.cs"), str(harness)],
                       check=True, capture_output=True, timeout=300, creationflags=NO_WINDOW)
        source = work / "standin.cs"
        source.write_text(STAND_IN, encoding="utf-8")
        built = work / "standin.exe"
        subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(built), *references,
                        str(source)], check=True, capture_output=True, timeout=300, creationflags=NO_WINDOW)
        # A scratch installation whose Dashboard is the stand-in.
        cls.root = work / "home"
        cls.root.mkdir()
        cls.dashboard = cls.root / setup_dashboard()
        shutil.copyfile(built, cls.dashboard)

    @classmethod
    def tearDownClass(cls):
        # The stand-in OpenOnce started writes its mark and ends; it may still be ending here, and Windows refuses to
        # delete its file meanwhile: wait for it to end.
        deadline = time.monotonic() + 30
        while True:
            try:
                cls.folder.cleanup()
                return
            except PermissionError:
                if time.monotonic() >= deadline:
                    raise
                time.sleep(0.2)

    def setUp(self):
        for mark in self.root.glob("started-*.txt"):
            mark.unlink()
        self.running = None

    def tearDown(self):
        if self.running is not None and self.running.poll() is None:
            self.running.kill()
            self.running.wait(10)

    def open_once(self, exe=None):
        result = subprocess.run([str(self.probe), str(exe or self.dashboard), str(self.root)], capture_output=True, text=True,
                                encoding="utf-8", errors="replace", timeout=120, creationflags=NO_WINDOW)
        self.assertEqual(result.returncode, 0, result.stderr[-2000:])
        return result.stdout.strip() == "True"

    def started(self, wait):
        deadline = time.monotonic() + wait
        while True:
            marks = list(self.root.glob("started-*.txt"))
            if marks or time.monotonic() >= deadline:
                return len(marks)
            time.sleep(0.1)

    def test_with_none_open_it_starts_the_dashboard(self):
        self.assertTrue(self.open_once())
        self.assertEqual(self.started(10), 1)

    def test_an_open_window_comes_forward_and_none_is_started(self):
        record = Path(self.folder.name) / "asked.txt"
        ready = Path(self.folder.name) / "ready.txt"
        for path in (record, ready):
            if path.exists():
                path.unlink()
        self.running = subprocess.Popen([str(self.dashboard), "window", str(record), str(ready)], creationflags=NO_WINDOW)
        deadline = time.monotonic() + 20
        while not ready.exists() and time.monotonic() < deadline:
            time.sleep(0.1)
        self.assertTrue(ready.exists(), "the stand-in's window was not shown")
        self.assertTrue(self.open_once())
        self.assertEqual(self.started(2), 0, "a second Dashboard was started beside the open one")
        self.assertEqual(record.read_text(encoding="utf-8").splitlines(), ["<>"])

    def test_one_still_starting_starts_none(self):
        self.running = subprocess.Popen([str(self.dashboard), "silent"], creationflags=NO_WINDOW)
        time.sleep(0.5)
        self.assertIsNone(self.running.poll())
        self.assertTrue(self.open_once())
        self.assertEqual(self.started(2), 0, "a second Dashboard was started beside the one starting")

    def test_a_missing_program_is_not_started(self):
        self.assertFalse(self.open_once(self.root / "absent.exe"))


def setup_dashboard() -> str:
    found = re.search(r'internal const string Dashboard = "([^"]+)";', SETUP_WINDOW)
    return found.group(1)


class FinishOpensOnceSourceTests(unittest.TestCase):
    def test_finish_opens_the_dashboard_through_the_shared_look(self):
        opened = setup_window_method("OpenDashboard")
        self.assertIn("HandOver.OpenOnce(exe, home, null);", opened)
        self.assertNotIn("StartInFront(", opened)
        self.assertNotIn("Process.Start(", opened)

    def test_the_look_is_compiled_into_the_setup_program(self):
        self.assertIn("gui/HostApp.cs", make_setup.window_sources())
        self.assertIn("internal static class HandOver", (ROOT / "gui" / "HostApp.cs").read_text(encoding="utf-8"))

    def test_the_mark_and_the_answer_are_the_window_s_own(self):
        """HandOver sends what the window's TakeOpenRequest takes: the same message, mark and answer."""
        sender = guiscan.type_body("HandOver", "gui/HostApp.cs")
        receiver = guiscan.type_body("SettingsForm", "gui/WindowReopen.cs")

        def constant(text, name):
            found = re.search(r"internal const (?:int|long) %s = (0x[0-9A-Fa-f]+);" % name, text)
            self.assertIsNotNone(found, name)
            return int(found.group(1), 16)

        for name in ("WM_COPYDATA", "OpenRequestMark", "OpenRequestTaken"):
            with self.subTest(name):
                self.assertEqual(constant(sender, name), constant(receiver, name))


if __name__ == "__main__":
    unittest.main()
