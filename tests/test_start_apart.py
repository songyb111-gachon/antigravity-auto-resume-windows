"""A watcher started from inside Antigravity outlives Antigravity (win/apart.py).

Measured on Antigravity Desktop 2.38.0 (2026-12-15): when it quits it runs `taskkill` on its language server's process
tree. The plugin's tool server is in that tree, and so was a watcher the server had started, in the server's job or out
of it. The reply said nothing of it, because the job the server runs in ends nothing.

* TreeTests - the same end made here, with real processes: a stand-in server starts a stand-in watcher and the server's
  tree is ended with `taskkill /T /F`. Started plainly the watcher goes with it; started on its own it stays.
* StartTests - what a start on its own hands back, and what it raises.
* CallerTests - the tool server asks for it, and the window's bridge and the command line do not.

Scratch folders and this test's own processes only, each ended by its number.

    PYTHONPATH="src;tests" python -m unittest test_start_apart
"""
from __future__ import annotations

import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
for _entry in (str(ROOT / "src"), str(ROOT / "tests")):
    if _entry not in sys.path:
        sys.path.insert(0, _entry)

from antigravity_auto_resume import config, control, startup, windows  # noqa: E402
from antigravity_auto_resume.control import watcher as control_watcher  # noqa: E402
from antigravity_auto_resume.mcp import server as mcpserver  # noqa: E402
from antigravity_auto_resume.win import apart  # noqa: E402

NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)

# The stand-in for the installed launcher: it says which process it is and stays until its folder says stop.
LAUNCHER = '''import json, os, sys, time
here = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(here, "seen.tmp"), "w", encoding="utf-8") as out:
    json.dump({"pid": os.getpid(), "argv": sys.argv[1:], "cwd": os.getcwd(), "xoptions": sorted(sys._xoptions)}, out)
os.replace(os.path.join(here, "seen.tmp"), os.path.join(here, "seen.json"))
end = time.monotonic() + 90
while time.monotonic() < end and not os.path.exists(os.path.join(here, "stop")):
    time.sleep(0.05)
'''

# The stand-in for the tool server: it starts the watcher the way it is told and then stays, as the real one does.
SERVER = '''import sys, time
sys.path.insert(0, sys.argv[1])
from pathlib import Path
from antigravity_auto_resume import config, control
process = control.Control(config.Paths(Path(sys.argv[2])))._launch_watcher(on_its_own=sys.argv[3] == "apart")
print(process.pid, flush=True)
time.sleep(90)
'''


@unittest.skipUnless(os.name == "nt", "Windows starts")
class RealStarts(unittest.TestCase):
    def setUp(self):
        if not Path(sys.executable).resolve().with_name("pythonw.exe").is_file():
            self.skipTest("no pythonw.exe beside %s" % sys.executable)
        temporary = tempfile.TemporaryDirectory(prefix="aar-apart-", ignore_cleanup_errors=True)
        self.addCleanup(temporary.cleanup)
        self.home = Path(temporary.name).resolve()
        (self.home / "watcher-launcher.py").write_text(LAUNCHER, encoding="utf-8")
        self.addCleanup(self.let_go)

    def let_go(self):
        """The stand-in watcher ends by itself once told, and the folder is free before it is removed."""
        (self.home / "stop").write_text("", encoding="utf-8")
        seen = self.home / "seen.json"
        if seen.is_file():
            self.ended(json.loads(seen.read_text(encoding="utf-8"))["pid"])

    def seen(self, timeout=60.0) -> dict:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if (self.home / "seen.json").is_file():
                return json.loads((self.home / "seen.json").read_text(encoding="utf-8"))
            time.sleep(0.05)
        self.fail("the stand-in watcher never started")

    @staticmethod
    def ended(pid, timeout=20.0) -> bool:
        process, deadline = apart.Started(pid), time.monotonic() + timeout
        while process.poll() is None and time.monotonic() < deadline:
            time.sleep(0.05)
        return process.poll() is not None


class TreeTests(RealStarts):
    def quit_after(self, how: str):
        """The stand-in watcher's number, once the server that started it has been ended with its whole tree."""
        server = subprocess.Popen([sys.executable, "-c", SERVER, str(ROOT / "src"), str(self.home), how],
                                  stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, creationflags=NO_WINDOW)
        self.addCleanup(server.stdout.close)
        self.addCleanup(server.wait)
        self.addCleanup(server.kill)
        number = int(server.stdout.readline())
        self.assertEqual(self.seen()["pid"], number)
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(server.pid)], capture_output=True, timeout=60,
                       creationflags=NO_WINDOW, check=True)
        server.wait(timeout=20)
        return number

    def test_a_watcher_started_plainly_ends_with_the_servers_tree(self):
        """What Antigravity's quit did: without this the next test would prove nothing."""
        self.assertTrue(self.ended(self.quit_after("plain")))

    def test_a_watcher_started_on_its_own_outlives_the_servers_tree(self):
        number = self.quit_after("apart")
        self.assertFalse(self.ended(number, timeout=3.0))


class StartTests(RealStarts):
    def panel(self):
        return control.Control(config.Paths(self.home))

    def test_it_is_the_same_start_with_the_same_arguments(self):
        process = self.panel()._launch_watcher(on_its_own=True)
        seen = self.seen()
        self.assertEqual((seen["pid"], seen["argv"]), (process.pid, ["run"]))
        self.assertEqual(Path(seen["cwd"]).resolve(), self.home)
        self.assertEqual(seen["xoptions"], [startup.NO_REMOTE_DEBUG[1]])

    def test_the_number_answers_as_the_process_does(self):
        process = self.panel()._launch_watcher(on_its_own=True)
        self.seen()
        self.assertIsNone(process.poll())
        (self.home / "stop").write_text("", encoding="utf-8")
        self.assertTrue(self.ended(process.pid))
        self.assertIsNotNone(process.poll())

    def test_a_watcher_that_stopped_at_once_is_reported_as_exited(self):
        (self.home / "watcher-launcher.py").write_text("raise SystemExit(3)\n", encoding="utf-8")
        with mock.patch.object(control.Control, "watcher_running", return_value=False), \
                mock.patch.object(windows, "install_in_progress", return_value=False), \
                mock.patch.object(control_watcher, "start_timeout", return_value=30.0):
            result = self.panel().start_watcher(on_its_own=True)
        self.assertEqual((result["started"], result["state"]), (True, "exited"))

    def test_a_start_windows_refuses_is_an_oserror(self):
        with self.assertRaises(OSError):
            control_watcher._start_apart(startup.python_launcher(), [str(self.home / "watcher-launcher.py"), "run"],
                                         self.home, 0x7FFFFFFF)          # flags no CreateProcess takes
        self.assertFalse((self.home / "seen.json").exists())


class OutcomeTests(unittest.TestCase):
    def start(self, **outcome):
        with mock.patch("subprocess.run", **outcome):
            return control_watcher._start_apart(Path("pythonw.exe"), ["launcher.py", "run"], Path("."), 0)

    @unittest.skipUnless(os.name == "nt", "Windows starts")
    def test_a_start_that_could_not_be_followed_is_never_called_ended(self):
        """The middle process may have started the watcher before it was given up on: the mutex answers, not this."""
        for outcome in (dict(side_effect=subprocess.TimeoutExpired("pythonw.exe", 30)),
                        dict(return_value=subprocess.CompletedProcess([], 0, stdout=b""))):
            with self.subTest(outcome=outcome):
                process = self.start(**outcome)
                self.assertEqual(process.pid, 0)
                self.assertIsNone(process.poll())
                self.assertEqual(control.await_watcher(lambda: False, process, timeout=0, interval=0)["state"],
                                 "unconfirmed")
                self.assertEqual(control.await_watcher(lambda: True, process, timeout=0, interval=0)["state"], "running")

    def test_the_middle_process_that_failed_is_an_oserror(self):
        with self.assertRaises(OSError):
            self.start(return_value=subprocess.CompletedProcess([], 1, stdout=b""))

    def test_the_script_keeps_the_products_own_option(self):
        self.assertEqual(apart.NO_REMOTE_DEBUG, startup.NO_REMOTE_DEBUG)


class CallerTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.control = control.Control(config.Paths(Path(temporary.name)))
        self.asked = []

        def launch(_self, extra_flags=0, *, launcher_only=False, on_its_own=False):
            self.asked.append(on_its_own)
            return type("Process", (), {"pid": 7, "poll": lambda _self: None})()

        for target, name, value in ((control.Control, "watcher_running", False), (windows, "install_in_progress", False),
                                    (windows, "process_context", {"in_job": False}),
                                    (control_watcher, "start_timeout", 0.0)):
            self.enterContext(mock.patch.object(target, name, return_value=value))
        self.enterContext(mock.patch.object(control.Control, "_launch_watcher", launch))

    def test_the_tool_server_starts_it_on_its_own(self):
        server = mcpserver.Server(self.control, io.StringIO(), io.StringIO())
        server._tool_start_watcher({})
        self.assertEqual(self.asked, [True])

    def test_a_start_with_antigravity_does_too(self):
        self.control.update_settings({"start_with_codex": True})
        (self.control.paths.home / "watcher-launcher.py").write_text("", encoding="utf-8")
        self.assertIn("started pid 7", self.control.start_for_codex())
        self.assertEqual(self.asked, [True])

    def test_the_bridge_and_the_command_line_start_it_plainly(self):
        """Both end by themselves, so nothing of theirs is left for a tree to hold."""
        self.control.start_watcher()
        self.assertEqual(self.asked, [False])


if __name__ == "__main__":
    unittest.main()
