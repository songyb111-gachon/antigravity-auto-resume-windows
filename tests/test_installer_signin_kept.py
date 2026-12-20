r"""A reinstall after an uninstall that kept the data keeps the "Run at Windows sign-in" choice (taken from Codex Auto
Resume's v0.6.27 line, 2026-12-11: the switch started on although the installation had not started at sign-in, for the
choice lived only in the Run value the uninstall removes).

* build/install/install.ps1 Save-SignInLeft writes config\sign-in-left.txt (`on`/`off`) from the engine's `removed:`
  line after an uninstall that keeps the data, and Remove-SignInLeft takes it away once an installation has been set up
  again - lifted out of the script and run against scratch folders (no registry, no engine).
* build/setup/SetupWindow.cs FlowFor starts the switch from it (gui/InstallerFlow.cs SignInLeftAt): compiled into a
  setup program around a TEST archive and called through reflection, as tests/test_installer_window.py does, no window.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import test_installer_window as window_tests  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
INSTALL = ROOT / "build" / "install" / "install.ps1"
INSTALL_PS1 = INSTALL.read_text(encoding="utf-8")
SYSTEM = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
POWERSHELL = SYSTEM / "WindowsPowerShell" / "v1.0" / "powershell.exe"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
WINDOWS = os.name == "nt"

# Every function install.ps1 defines, lifted by the parser and defined, nothing of the script run.
LIFT = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($env:CAR_SCRIPT, [ref]$null, [ref]$errors)
if ($errors -and $errors.Count) { throw 'the script does not parse' }
foreach ($node in $ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] }, $true)) {
    Invoke-Expression $node.Extent.Text
}
$SignInLeftName = 'sign-in-left.txt'
$OwnedHome = $env:CAR_HOME
$InstallHome = $env:CAR_HOME
"""


def run_ps(body: str, home: Path) -> tuple[int, str]:
    done = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command",
                           LIFT + body], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8",
                          errors="replace", timeout=180, creationflags=NO_WINDOW,
                          env=dict(os.environ, CAR_SCRIPT=str(INSTALL), CAR_HOME=str(home)))
    return done.returncode, done.stdout


@unittest.skipUnless(WINDOWS and POWERSHELL.is_file(), "install.ps1 is Windows PowerShell")
class InstallerRecordTests(unittest.TestCase):
    def setUp(self):
        self.home = Path(tempfile.mkdtemp(prefix="aar-signin-"))
        (self.home / "config").mkdir()
        self.record = self.home / "config" / "sign-in-left.txt"

    def tearDown(self):
        shutil.rmtree(self.home, ignore_errors=True)

    def save(self, *said: str) -> tuple[int, str]:
        lines = ",".join("'%s'" % line.replace("'", "''") for line in said) or "@()"
        return run_ps("Save-SignInLeft -Said @(%s) -Config (Join-Path $OwnedHome 'config')\n" % lines, self.home)

    def test_a_removed_login_autostart_value_is_kept_as_on(self):
        code, output = self.save("stopped the watcher", "removed: login autostart value, start menu entry",
                                 "kept your settings and pending recoveries in X")
        self.assertEqual(code, 0, output)
        self.assertEqual(self.record.read_bytes(), b"on\r\n")

    def test_an_uninstall_that_removed_no_autostart_value_is_kept_as_off(self):
        code, output = self.save("removed: notification sender identity, start menu entry")
        self.assertEqual(code, 0, output)
        self.assertEqual(self.record.read_bytes(), b"off\r\n")

    def test_no_removed_line_leaves_no_record(self):
        code, output = self.save("a watcher is still running")
        self.assertEqual(code, 0, output)
        self.assertFalse(self.record.exists())

    def test_no_config_folder_leaves_no_record(self):
        shutil.rmtree(self.home / "config")
        code, output = self.save("removed: login autostart value")
        self.assertEqual(code, 0, output)
        self.assertFalse((self.home / "config").exists())

    def test_the_record_goes_once_an_installation_is_set_up_again(self):
        self.record.write_bytes(b"off\r\n")
        code, output = run_ps("Remove-SignInLeft\n", self.home)
        self.assertEqual(code, 0, output)
        self.assertFalse(self.record.exists())


class InstallerSourceTests(unittest.TestCase):
    def test_the_uninstall_keeps_the_choice_only_where_it_keeps_the_data(self):
        start = INSTALL_PS1.index("if ($Uninstall) {")
        branch = INSTALL_PS1[start:INSTALL_PS1.index("Step 'Removing the Antigravity plugin'", start)]
        self.assertIn("if (-not $Purge) { Save-SignInLeft -Said @($script:SetupLines) -Config (Join-Path $OwnedHome 'config') }",
                      branch)

    def test_the_record_is_taken_away_after_the_new_setup_has_run(self):
        text = INSTALL_PS1.replace("\r\n", "\n")
        ran = text.index("    try { $code = Invoke-Setup $setupArgs }")
        failed = text.index("\n        exit 1\n    }\n", ran)
        self.assertIn("\n    Remove-SignInLeft\n",
                      text[failed:text.index("    Step 'Checking the installation'", failed)],
                      "only once setup has not failed")
        self.assertEqual(text.count("\n    Remove-SignInLeft\n"), 1)

    def test_the_window_and_the_installer_name_the_same_file(self):
        flow = (ROOT / "gui" / "InstallerFlow.cs").read_text(encoding="utf-8")
        self.assertIn('internal const string SignInLeftFile = "sign-in-left.txt";', flow)
        self.assertIn("$SignInLeftName = 'sign-in-left.txt'", INSTALL_PS1)


PROBE = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$any = [Reflection.BindingFlags]'Static,Instance,NonPublic,Public'
$FlowType = $assembly.GetType('AntigravityAutoResume.InstallerFlow', $true)
$SetupType = $assembly.GetType('AntigravityAutoResumeSetup.SetupWindow', $true)
$out = @{}
foreach ($case in (ConvertFrom-Json $env:CAR_CASES)) {
    $given = [string[]]@($case.given)
    $flow = $SetupType.GetMethod('FlowFor', $any).Invoke($null, [object[]]@($given, [string]$case.home, 'standard', $null, '9.9.9', ''))
    $switches = @($FlowType.GetMethod('Switches', $any).Invoke($flow, [object[]]@(,[string[]]@($given))))
    $out[[string]$case.name] = @([bool]$FlowType.GetField('StartAtSignIn', $any).GetValue($flow), ($switches -join ' '))
}
$out | ConvertTo-Json -Depth 4 -Compress
"""


@unittest.skipUnless(window_tests.CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class SetupWindowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.work = Path(tempfile.mkdtemp(prefix="aar-signin-window-"))
        exe = window_tests._build(cls.work)
        cases = []
        for name, record, given in (("none", None, []), ("off", "off\r\n", []), ("on", "on\r\n", []),
                                    ("other", "maybe\r\n", []), ("on_skip", "on\r\n", ["-SkipStartup"])):
            home = cls.work / "homes" / name
            (home / "config").mkdir(parents=True)
            if record is not None:
                (home / "config" / "sign-in-left.txt").write_text(record, encoding="utf-8", newline="")
            cases.append({"name": name, "home": str(home), "given": given})
        cls.result = window_tests._powershell(PROBE, cls.work, 300, CAR_EXE=str(exe), CAR_CASES=json.dumps(cases))
        cls.answer = json.loads(cls.result.stdout) if cls.result.returncode == 0 and cls.result.stdout.strip() else {}

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.work, ignore_errors=True)

    def setUp(self):
        if not self.answer:
            self.fail("the probe did not run: " + (self.result.stderr or self.result.stdout)[-3000:])

    def test_a_kept_off_choice_starts_the_switch_off_and_passes_skip_startup(self):
        self.assertEqual(self.answer["off"][0], False)
        self.assertIn("-SkipStartup", self.answer["off"][1].split())

    def test_with_no_record_or_a_kept_on_choice_the_switch_starts_on(self):
        for name in ("none", "on", "other"):
            with self.subTest(name):
                self.assertEqual(self.answer[name][0], True)
                self.assertNotIn("-SkipStartup", self.answer[name][1].split())

    def test_the_command_lines_skip_startup_still_wins(self):
        self.assertEqual(self.answer["on_skip"][0], False)


if __name__ == "__main__":
    unittest.main()
