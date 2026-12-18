"""A finished page the Dashboard waits on stands until the person closes it.

Install another version... ran well, and with no keyboard or mouse input after the click the setup window's finished page
could go away by itself, seconds or minutes later, and the Dashboard took the `installed && OpenDashboard` way out: it
opened the installed version's Dashboard (or found it open) and closed. The page's log was never read.

Four things ended that page's modal loop without the person: an update's request to close heard while the page stands
(WindowReopen.CloseForUpdate); a WM_CLOSE from another program, or the Dashboard's own close reaching it as
FormOwnerClosing, which the page took once its run had ended; the Dashboard minimized under it, which hides the windows it
owns (SW_PARENTCLOSING) and so ends a modal loop with no close - guarded only while the run went on; and the Dashboard's
pick and update taking a loop that ended as a page that was closed (InstallPick re-showed it only while the run went on,
InstallUpdate never).

Now: a request to close closes the finished page only while an installation runs now - every installer holds its lock
from its start to its end (InstallationRunsNow) - so it makes way for a later update, and nothing else closes the page;
another program's close and the Dashboard's own leave the page standing; the Dashboard minimized does not hide it; and both
installs show it again until it was closed (InstallerWindow.Shut), not only hidden.

The window's sources are compiled. The requests are put to a Dashboard that is never made (its fields only) and to
windows never shown, under a lock of the test's own name.
Nothing is installed and the real installer's lock is never touched.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import uuid

ROOT = Path(__file__).resolve().parents[1]
for _path in (str(ROOT / "src"), str(ROOT / "tests")):
    if _path not in sys.path:
        sys.path.insert(0, _path)

import guiscan  # noqa: E402

CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
POWERSHELL = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32" / "WindowsPowerShell" / "v1.0" / "powershell.exe"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)

# The requests, on a Dashboard that is never made and windows that are never shown.
REQUESTS = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
Add-Type -AssemblyName System.Windows.Forms
[System.Windows.Forms.Application]::SetUnhandledExceptionMode('ThrowException')
Add-Type -TypeDefinition @'
using System; using System.Threading;
public static class AarLockHolder {
    static ManualResetEvent letGo = new ManualResetEvent(false);
    static Thread holder;
    // Another thread holds the lock - as an installer's process does - until Release; or ends holding it (abandoned).
    public static void Hold(string name, bool abandon) {
        var taken = new ManualResetEvent(false);
        letGo.Reset();
        holder = new Thread(delegate() {
            var gate = new Mutex(false, name);
            gate.WaitOne();
            taken.Set();
            if (abandon) return;
            letGo.WaitOne();
            gate.ReleaseMutex();
            gate.Dispose();
        });
        holder.IsBackground = true;
        holder.Start();
        taken.WaitOne();
        if (abandon) holder.Join();     // abandoned once its thread has ended, not when it has only taken it
    }
    public static void Release() { letGo.Set(); holder.Join(); }
}
'@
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
                                                               'advanced', 'advanced', '0.6.26'))
    $FlowType.GetField('Another', $any).SetValue($flow, $true)
    $window = $WindowType.GetConstructors($any)[0].Invoke([object[]]@($flow, $words, $null, $null, $null,
                                                                     [System.Drawing.SystemFonts]::MessageBoxFont))
    $WindowType.GetField('running', $any).SetValue($window, [bool]$running)
    $WindowType.GetField('code', $any).SetValue($window, [int]$code)
    $window
}
$runs = $FormType.GetField('InstallationRunsNow', $any).GetValue($null)
function Runs { [bool]$runs.Invoke() }
function Asked($own) {
    $form = [System.Runtime.Serialization.FormatterServices]::GetUninitializedObject($FormType)
    $FormType.GetField('updatingHere', $any).SetValue($form, $true)
    $FormType.GetField('ownInstall', $any).SetValue($form, $own)
    $FormType.GetMethod('CloseForUpdate', $any).Invoke($form, [object[]]@()) | Out-Null
    @{ asked = [bool]$FormType.GetField('askedAfterOwn', $any).GetValue($form);
       rearm = [bool]$FormType.GetField('updateRearm', $any).GetValue($form);
       closed = [bool]$own.IsDisposed }
}
$out = @{}
$out.lockFree = Runs
# The pick's own run has ended, and no installer runs: what is heard now - a stale request, anything on the event - is no
# later update.
$out.finishedNoInstaller = Asked (NewOwn $false 0)
$out.failedNoInstaller = Asked (NewOwn $false 12)
# A later update: its installer holds the lock while it asks.
[AarLockHolder]::Hold($env:ANTIGRAVITY_AR_LOCK, $false)
$out.lockHeld = Runs
$out.finishedLaterUpdate = Asked (NewOwn $false 0)
$out.runningLaterUpdate = Asked (NewOwn $true ([int]::MinValue))
[AarLockHolder]::Release()
$out.lockLetGo = Runs
# An installer that died holding it: gone, no installation.
[AarLockHolder]::Hold($env:ANTIGRAVITY_AR_LOCK, $true)
$out.lockAbandoned = Runs
$out.finishedAbandoned = Asked (NewOwn $false 0)
[Console]::Out.Write(($out | ConvertTo-Json -Depth 4 -Compress))
"""

def run_probe(probe: Path, arguments: list, timeout: int, **env) -> subprocess.CompletedProcess:
    """`probe` in Windows PowerShell, its output in files beside it, never in pipes (tests/test_probe_never_waits.py);
    one that has not ended in `timeout` seconds is ended and answers code None."""
    said, errors = probe.with_suffix(".out"), probe.with_suffix(".err")
    try:
        with open(said, "wb") as out, open(errors, "wb") as err:
            code = subprocess.run([str(POWERSHELL), "-STA", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                                   "-File", str(probe), *arguments], stdin=subprocess.DEVNULL, stdout=out, stderr=err,
                                  timeout=timeout, creationflags=NO_WINDOW, env=dict(os.environ, **env)).returncode
    except subprocess.TimeoutExpired:
        code = None
    text = lambda path: path.read_text(encoding="utf-8", errors="replace") if path.is_file() else ""
    if code is None:
        return subprocess.CompletedProcess([], None, text(said), "the probe did not end within %d s: %s" % (timeout, text(errors)))
    return subprocess.CompletedProcess([], code, text(said), text(errors))


def build(folder: Path) -> tuple[Path, subprocess.CompletedProcess]:
    exe = folder / "AntigravityAutoResumeSettings.exe"
    built = subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(exe),
                            "/reference:System.dll", "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll",
                            *[str(path) for path in guiscan.sources()]],
                           capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300,
                           creationflags=NO_WINDOW)
    return exe, built


def squeeze(text: str) -> str:
    return " ".join(text.split())


@unittest.skipUnless(os.name == "nt" and CSC.is_file() and POWERSHELL.is_file(),
                     "needs Windows, the in-box compiler and PowerShell")
class RequestTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        work = Path(cls.folder.name)
        exe, cls.built = build(work)
        probe = work / "requests.ps1"
        probe.write_text(REQUESTS, encoding="utf-8-sig")
        lock = "Local\\AntigravityAutoResume.Install.test-" + uuid.uuid4().hex[:16]
        cls.result = run_probe(probe, [], 240, ANTIGRAVITY_AR_EXE=str(exe), ANTIGRAVITY_AR_LOCK=lock) if cls.built.returncode == 0 else None
        lines = cls.result.stdout.strip().splitlines() if cls.result is not None else []
        cls.answer = json.loads(lines[-1]) if cls.result is not None and cls.result.returncode == 0 and lines else {}

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def setUp(self):
        if not self.answer:
            said = self.built.stdout if self.result is None else (self.result.stderr or self.result.stdout)
            self.fail("the probe did not run: " + said[-3000:])

    def test_an_installation_runs_only_while_another_holds_the_installers_lock(self):
        self.assertEqual({name: self.answer[name] for name in ("lockFree", "lockHeld", "lockLetGo", "lockAbandoned")},
                         {"lockFree": False, "lockHeld": True, "lockLetGo": False, "lockAbandoned": False})

    def test_with_no_installer_running_a_request_leaves_the_picks_finished_page_standing(self):
        for name in ("finishedNoInstaller", "failedNoInstaller", "finishedAbandoned"):
            with self.subTest(name=name):
                self.assertEqual(self.answer[name], {"asked": False, "rearm": True, "closed": False})

    def test_a_later_update_still_closes_the_finished_page_and_x(self):
        self.assertEqual(self.answer["finishedLaterUpdate"], {"asked": True, "rearm": False, "closed": True})

    def test_while_its_own_install_runs_a_request_is_still_not_its_to_answer(self):
        self.assertEqual(self.answer["runningLaterUpdate"], {"asked": False, "rearm": True, "closed": False})


class SourceTests(unittest.TestCase):
    def test_a_request_closes_the_finished_page_only_while_an_installation_runs(self):
        close = guiscan.member_body("SettingsForm", "CloseForUpdate")
        branch = close[close.index("if (updatingHere && OwnRunEnded(ownInstall))"):close.index("if (updatingHere ||")]
        self.assertLess(branch.index("if (!InstallationRunsNow())"), branch.index("askedAfterOwn = true;"))
        kept = branch[branch.index("if (!InstallationRunsNow())"):branch.index("askedAfterOwn = true;")]
        self.assertIn("updateRearm = true;", kept)
        self.assertIn("return;", kept)
        # The look is the installer's lock by its literal name, beside Repair's (DashboardMaintenance.cs): the window's
        # mutex names stay readable (tests/test_gui_theme.py), and a test looks at a lock of its own through InstallLockHeld.
        self.assertIn("InstallationRunsNow = LookAtInstallLock;", guiscan.type_body("SettingsForm", "gui/DashboardMaintenance.cs"))
        look = guiscan.member_body("SettingsForm", "LookAtInstallLock")
        self.assertIn('new System.Threading.Mutex(false, "Local\\\\AntigravityAutoResume.Install")', look)
        self.assertIn("bool held = InstallLockHeld(gate);", look)
        held = guiscan.member_body("SettingsForm", "InstallLockHeld")
        self.assertIn("free = gate.WaitOne(0);", held)
        self.assertIn("gate.ReleaseMutex();", held)

    def test_both_installs_follow_the_window_until_it_was_closed_and_open_nothing_after_an_answer(self):
        after = guiscan.member_body("SettingsForm", "AnsweredAfterOwn")
        self.assertIn("CloseForUpdate();\n            return true;", after.replace("\r\n", "\n"))
        for member in ("InstallUpdate", "InstallPick"):
            body = squeeze(guiscan.member_body("SettingsForm", member))
            with self.subTest(member=member):
                shown = body.index("window.ShowDialog(this);")
                loop = body.index("while (!window.Shut && !window.IsDisposed && !IsDisposed)")
                self.assertLess(shown, loop)
                self.assertLess(loop, body.index("updatingHere = false;"))
                self.assertLess(body.index("if (AnsweredAfterOwn())"), body.index("OpenNewDashboard("))

    def test_the_finished_page_is_the_persons_to_close(self):
        window = squeeze(guiscan.type_body("InstallerWindow", "gui/InstallerWindow.cs"))
        self.assertIn("if (m.Msg == WM_SHOWWINDOW && (running || Modal) && m.WParam == IntPtr.Zero && "
                      "m.LParam.ToInt64() == SW_PARENTCLOSING)", window)
        closing = squeeze(guiscan.member_body("InstallerWindow", "OnFormClosing"))
        self.assertIn("if (!running && Modal && (e.CloseReason == CloseReason.TaskManagerClosing || "
                      "e.CloseReason == CloseReason.FormOwnerClosing))", closing)
        self.assertIn("shut = true;", guiscan.member_body("InstallerWindow", "OnFormClosed"))


if __name__ == "__main__":
    unittest.main()
