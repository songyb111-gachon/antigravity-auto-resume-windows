"""A Dashboard whose own update or pick has ended answers the next update's request to close.

Install another version... finished, its finished page left open on the Dashboard that ran it: the NEXT update waited about
30 seconds on "Closing the Dashboard" and then said a window could not be closed ([!]). The
cause: the window sets updatingHere while its own install runs, so the installer's close request is not its to answer -
and cleared it only once the finished page was closed. While that page stood, every request went unanswered: the
installer's ten seconds for an answer (install.ps1 Close-OwnedDashboard, AnswerSeconds), then its close as a person
closes a window, which a window with a modal page open does not take, then twenty seconds more (CloseSeconds).

Now a request that comes while the window's own install has ended - its run over, only the finished page left, nothing
lost by closing it - closes that page, and once the install has returned the window answers as any other does
(AnsweredAfterOwn: its reopen record and its own close, or its unsaved changes kept and said). The update opens it again on
the new version. While its own install still runs, the request is not its to answer, as before.

The real window's sources are compiled and its methods called through reflection on windows that are never shown.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import uuid

import guiscan

CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)

PROBE = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
Add-Type -AssemblyName System.Windows.Forms
[System.Windows.Forms.Application]::SetUnhandledExceptionMode('ThrowException')
$assembly = [Reflection.Assembly]::LoadFile($env:ANTIGRAVITY_AR_EXE)
$any = [Reflection.BindingFlags]'Static,Instance,NonPublic,Public'
$FlowType = $assembly.GetType('AntigravityAutoResume.InstallerFlow', $true)
$WindowType = $assembly.GetType('AntigravityAutoResume.InstallerWindow', $true)
$WordsType = $assembly.GetType('AntigravityAutoResume.InstallerWords', $true)
$FormType = $assembly.GetType('AntigravityAutoResume.SettingsForm', $true)
# A look at a lock of the test's own name through the window's own look (InstallLockHeld), never the real installer's.
$held = $FormType.GetMethod('InstallLockHeld', $any)
$FormType.GetField('InstallationRunsNow', $any).SetValue($null, [Func[bool]]{
    $gate = [System.Threading.Mutex]::new($false, $env:ANTIGRAVITY_AR_LOCK)
    try { [bool]$held.Invoke($null, [object[]]@([System.Threading.Mutex]$gate)) } finally { $gate.Dispose() }
})
$words = $WordsType.GetConstructors($any)[0].Invoke([object[]]@($null, 'en'))
function NewOwn($running, $code) {
    $flow = $FlowType.GetConstructors($any)[0].Invoke([object[]]@('update', 'C:\Users\ExampleUser\.antigravity-auto-resume',
                                                               'standard', 'standard', '9.9.9'))
    $window = $WindowType.GetConstructors($any)[0].Invoke([object[]]@($flow, $words, $null, $null, $null,
                                                                     [System.Drawing.SystemFonts]::MessageBoxFont))
    $WindowType.GetField('running', $any).SetValue($window, [bool]$running)
    $WindowType.GetField('code', $any).SetValue($window, [int]$code)
    $window
}
$ended = $FormType.GetMethod('OwnRunEnded', $any)
function Ended($window) { [bool]$ended.Invoke($null, [object[]]@($window)) }
$out = @{}
$out.none = Ended $null
$out.opened = Ended (NewOwn $false ([int]::MinValue))
$out.running = Ended (NewOwn $true ([int]::MinValue))
$out.finished = Ended (NewOwn $false 0)
$out.failed = Ended (NewOwn $false 12)
$gone = NewOwn $false 0
$gone.Dispose()
$out.disposed = Ended $gone

# CloseForUpdate on a Dashboard that is never made (no constructor run: only the fields this asks about).
function Asked($own) {
    $form = [System.Runtime.Serialization.FormatterServices]::GetUninitializedObject($FormType)
    $FormType.GetField('updatingHere', $any).SetValue($form, $true)
    $FormType.GetField('ownInstall', $any).SetValue($form, $own)
    $FormType.GetMethod('CloseForUpdate', $any).Invoke($form, [object[]]@()) | Out-Null
    @{ asked = [bool]$FormType.GetField('askedAfterOwn', $any).GetValue($form);
       rearm = [bool]$FormType.GetField('updateRearm', $any).GetValue($form);
       closed = [bool]$own.IsDisposed }
}
$out.whileFinished = Asked (NewOwn $false 0)
$out.whileRunning = Asked (NewOwn $true ([int]::MinValue))
[Console]::Out.Write(($out | ConvertTo-Json -Depth 4 -Compress))
"""


def squeeze(text: str) -> str:
    return " ".join(text.split())


@unittest.skipUnless(os.name == "nt" and CSC.is_file() and POWERSHELL.is_file(),
                     "needs Windows, the in-box compiler and PowerShell")
class AnsweredAfterOwnFinishTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        work = Path(cls.folder.name)
        exe = work / "AntigravityAutoResumeSettings.exe"
        cls.built = subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(exe),
                                    "/reference:System.dll", "/reference:System.Drawing.dll",
                                    "/reference:System.Windows.Forms.dll", *[str(path) for path in guiscan.sources()]],
                                   capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300, creationflags=NO_WINDOW)
        probe = work / "probe.ps1"
        probe.write_text(PROBE, encoding="utf-8-sig")
        cls.result = subprocess.run(
            [str(POWERSHELL), "-STA", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", str(probe)],
            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300, creationflags=NO_WINDOW,
            env=dict(os.environ, ANTIGRAVITY_AR_EXE=str(exe),
                     ANTIGRAVITY_AR_LOCK="Local\\AntigravityAutoResume.Install.test-" + uuid.uuid4().hex[:16])) if cls.built.returncode == 0 else None
        cls.answer = (json.loads(cls.result.stdout)
                      if cls.result is not None and cls.result.returncode == 0 and cls.result.stdout.strip() else {})

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def setUp(self):
        if not self.answer:
            said = self.built.stdout if self.result is None else (self.result.stderr or self.result.stdout)
            self.fail("the probe did not run: " + said[-3000:])

    def test_only_a_finished_page_counts_as_a_run_that_has_ended(self):
        self.assertEqual({name: self.answer[name] for name in ("none", "opened", "running", "finished", "failed", "disposed")},
                         {"none": False, "opened": False, "running": False, "finished": True, "failed": True,
                          "disposed": False})

    def test_a_request_while_the_finished_page_stands_and_no_installer_runs_leaves_it(self):
        # Only a later update that runs now closes it - with its installer holding the lock,
        # tests/test_finished_page_stands.py.
        self.assertEqual(self.answer["whileFinished"], {"asked": False, "rearm": True, "closed": False})

    def test_a_request_while_its_own_install_runs_is_still_not_its_to_answer(self):
        self.assertEqual(self.answer["whileRunning"], {"asked": False, "rearm": True, "closed": False})


class SourceTests(unittest.TestCase):
    def test_the_finished_page_is_looked_at_before_the_window_declines(self):
        close = guiscan.member_body("SettingsForm", "CloseForUpdate")
        self.assertLess(close.index("if (updatingHere && OwnRunEnded(ownInstall))"),
                        close.index("if (updatingHere || reopening || auditing || Dirty())"))
        branch = close[close.index("if (updatingHere && OwnRunEnded(ownInstall))"):close.index("if (updatingHere ||")]
        self.assertIn("askedAfterOwn = true;", branch)
        self.assertIn("ownInstall.Close();", branch)
        self.assertLess(branch.index("if (!InstallationRunsNow())"), branch.index("askedAfterOwn = true;"))
        after = guiscan.member_body("SettingsForm", "AnsweredAfterOwn")
        self.assertLess(after.index("ownInstall = null;"), after.index("if (!askedAfterOwn) return false;"))
        self.assertIn("CloseForUpdate();", after)

    def test_both_installs_name_their_window_and_answer_once_it_has_returned(self):
        for member in ("InstallUpdate", "InstallPick"):
            body = squeeze(guiscan.member_body("SettingsForm", member))
            with self.subTest(member=member):
                self.assertLess(body.index("ownInstall = window;"), body.index("window.ShowDialog(this);"))
                cleared = body.index("updatingHere = false;")
                answered = body.index("if (AnsweredAfterOwn())")
                self.assertLess(cleared, answered, "answered once the window no longer runs its own")
                for later in ("OpenNewDashboard(", "if (answer == \"handover\")" if member == "InstallUpdate"
                              else "if (outcome == \"handover\")"):
                    self.assertLess(answered, body.index(later), "nothing opened or said after it has closed: " + later)


if __name__ == "__main__":
    unittest.main()
