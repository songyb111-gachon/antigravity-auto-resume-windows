"""A Dashboard whose own update or pick has ended answers the next update's request to close.

Taken from Codex Auto Resume's v0.6.27 line. While the Dashboard runs its own update (InstallUpdate) or version pick
(InstallPick), the installer's request to close it (CloseForUpdate) is not its to answer: `updatingHere` holds it open,
or it would close mid-run and never say how the run went. v0.6.26 cleared that flag only once the installer window
closed - and the window stays on its Finish page until the person closes it. So a setup program run beside that page (a
reinstall, another update) asked the Dashboard to close, was refused, waited 10 + 20 s on "Closing the Dashboard" and
warned that the Dashboard was still open.

Now the flag is cleared once the run itself has ended - installed, failed, put off or handed over (OwnRunEnded), on the
window's thread where CloseForUpdate reads it - and a bootstrap still at work past the window's limit ("running") keeps
it until its window closes, as before. A Dashboard closed for the next update while its Finish page stood opens nothing
and says nothing afterwards: that update opens the Dashboard again itself, and a Dashboard started then would run from
the files it is replacing.

Source tests (guiscan), as tests/test_upgrade_handover.py holds the flag: the Dashboard's update runs a real bootstrap
and cannot be run here.
"""
from __future__ import annotations

from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
for _path in (str(ROOT / "src"), str(ROOT / "tests")):
    if _path not in sys.path:
        sys.path.insert(0, _path)

import guiscan  # noqa: E402


def body(member: str) -> str:
    return guiscan.member_body("SettingsForm", member)


def runner(member: str) -> str:
    """The runner the installer window runs on its worker: from the delegate to the window's construction's end."""
    text = body(member)
    start = text.index("delegate(InstallerFlow answered, Action<string> line, Action<double> unpacked)")
    return text[start:text.index("}, null, Font);", start)]


class OwnRunEndedTests(unittest.TestCase):
    def test_the_update_lets_go_once_its_bootstrap_has_ended(self):
        run = runner("InstallUpdate")
        started = run.index("RunBootstrap(root, script, flag + \" -AskFirst\"")
        ended = run.index("finally { Heard = null; Asked = null; OwnRunEnded(answer); }")
        self.assertGreater(ended, started, "told once the bootstrap has returned - or thrown, in the finally")
        update = body("InstallUpdate")
        self.assertLess(update.index("OwnRunEnded(answer)"), update.index("window.ShowDialog(this);"),
                        "before the window closes, not when it does")

    def test_the_pick_lets_go_once_its_bootstrap_has_ended(self):
        run = runner("InstallPick")
        started = run.index("ran = StartBootstrap(root, script, flag, UpdateMilliseconds, out printed, out errors, out code);")
        self.assertGreater(run.index("OwnRunEnded(ran);"), run.index("finally { Heard = null; }", started))
        pick = body("InstallPick")
        self.assertLess(pick.index("OwnRunEnded(ran);"), pick.index("window.ShowDialog(this);"))

    def test_only_a_run_that_has_ended_lets_go_and_on_the_windows_thread(self):
        ended = body("OwnRunEnded")
        self.assertIn("if (!RunEnded(ran)) return;", ended)
        self.assertLess(ended.index("if (!RunEnded(ran)) return;"), ended.index("updatingHere = false;"))
        # Told on the installer window's worker; CloseForUpdate reads the flag on the Dashboard's own thread.
        self.assertIn("if (IsHandleCreated && !IsDisposed) BeginInvoke(new MethodInvoker(delegate { updatingHere = false; }));",
                      ended)
        self.assertIn('return ran != "running";', body("RunEnded"),
                      "a bootstrap still at work past the window's limit has not ended: it keeps the flag")

    def test_the_flag_still_holds_while_the_run_goes_on(self):
        for member, start in (("InstallUpdate", "RunBootstrap("), ("InstallPick", "StartBootstrap(")):
            text = body(member)
            with self.subTest(member):
                self.assertLess(text.index("updatingHere = true;"), text.index(start), "set before the bootstrap starts")
                # And cleared when the window closes too, for a run that was still going then.
                self.assertGreater(text.index("updatingHere = false;"), text.index("window.ShowDialog(this);"))
        self.assertIn("if (updatingHere || reopening || auditing || Dirty())", body("CloseForUpdate"))

    def test_a_dashboard_closed_for_the_next_update_opens_nothing_after_its_finish_page(self):
        """Closed by CloseForUpdate while its own Finish page stood, the Dashboard's ShowDialog returns on a window that is
        gone: the code after it would have opened the new Dashboard (an update's Finish opens it by default) while the next
        update replaces its files."""
        for member, first in (("InstallUpdate", 'if (answer == "handover") { Close(); return; }'),
                              ("InstallPick", 'if (outcome == "handover") { Close(); return; }')):
            text = body(member)
            with self.subTest(member):
                cleared = text.index("updatingHere = false;")
                gone = text.index("if (IsDisposed || !IsHandleCreated) return;")
                self.assertLess(cleared, gone)
                self.assertLess(gone, text.index(first))
                self.assertLess(gone, text.index("OpenNewDashboard(root, PageArgument())"))


if __name__ == "__main__":
    unittest.main()
