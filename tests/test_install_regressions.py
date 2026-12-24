"""Installer ownership, retry, edition, pick and state-purge regressions in scratch homes."""
from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import Mock, patch

from antigravity_auto_resume import config, edition
from antigravity_auto_resume.domain.plug import Edition

ROOT = Path(__file__).resolve().parents[1]
INSTALL_PS1 = ROOT / "build" / "install" / "install.ps1"
BOOTSTRAP_PS1 = ROOT / "scripts" / "bootstrap.ps1"
POWERSHELL = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32" / "WindowsPowerShell" / "v1.0" / "powershell.exe"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
WINDOWS = os.name == "nt" and POWERSHELL.is_file()

_TESTS = str(Path(__file__).resolve().parent)
if _TESTS not in sys.path:
    sys.path.insert(0, _TESTS)

import test_installer_signin_kept as signin  # noqa: E402
import test_installer_uninstall_retry as uninstall_retry  # noqa: E402
import test_bootstrap_pick_restore as pick_restore  # noqa: E402


def _load_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _write_sqlite(path: Path, schema: int, word: str) -> None:
    path.unlink(missing_ok=True)
    db = sqlite3.connect(path)
    try:
        db.execute("CREATE TABLE said (word TEXT)")
        db.execute("INSERT INTO said VALUES (?)", (word,))
        db.execute("PRAGMA user_version = %d" % schema)
        db.commit()
    finally:
        db.close()


def _read_sqlite(path: Path) -> str:
    db = sqlite3.connect(path)
    try:
        return db.execute("SELECT word FROM said").fetchone()[0]
    finally:
        db.close()


def _populate_watcher_files(root: Path) -> None:
    for rel, content in (
        ("runtime/python.exe", b"MZ py"),
        ("runtime/pythonw.exe", b"MZ pyw"),
        ("runtime/python3.dll", b"MZ dll"),
        ("runtime/python314._pth", b"python314.zip\n.\n"),
        ("runtime/python314.dll", b"MZ dll"),
        ("runtime/python314.zip", b"PK zip"),
        ("runtime/vcruntime140.dll", b"MZ dll"),
        ("runtime/vcruntime140_1.dll", b"MZ dll"),
        ("runtime/sqlite3.dll", b"MZ dll"),
        ("app/scripts/watcher_launcher.py", b"# launcher\n"),
        ("app/scripts/plugin_setup.py", b"# setup\n"),
    ):
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)


class InstallationRegressions(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        self.home = self.root / "product"

    def test_purge_lists_state_backups_and_the_interrupted_restore(self):
        paths = config.Paths(self.home)
        paths.ensure()
        owned = ("state.v6-backup-20261224T012345Z.sqlite",
                 "state.v10-backup-20261224T012345Z.sqlite", "state.sqlite.restoring",
                 "sign-in-left.txt", "strings-cache.json", "strings-cache.42.tmp",
                 "reopen-after-update-42.txt", "update-unsaved-42.txt")
        foreign = ("state.v6-backup-notes.sqlite", "state.v6-backup-20261224T012345Z.sqlite.txt",
                   "reopen-after-update-notes.txt", "update-unsaved-notes.txt", "strings-cache.notes.tmp")
        for name in owned + foreign:
            (paths.state_dir / name).write_text("fixture", encoding="utf-8")
        listed = paths.owned_state_files()
        for name in owned:
            self.assertIn(paths.state_dir / name, listed)
        for name in foreign:
            self.assertNotIn(paths.state_dir / name, listed)

    def test_foreign_install_names_are_refused_regardless_of_case(self):
        setup = _load_module("install_regression_setup", ROOT / "scripts" / "plugin_setup.py")
        names = ("APP", "Runtime", "CONFIG", "Logs", "Runtimes", "Uninstall", "Accounts", "Runtime.JSON",
                 "Watcher-Launcher.PY", "AntigravityAutoResumeSettings.EXE", "Antigravity-Auto-Resume.ICO",
                 "APP.OLD-20261224012345", ".antigravity-auto-resume-install-journal.json")
        for index, name in enumerate(names):
            with self.subTest(name=name):
                home = self.home / str(index)
                home.mkdir(parents=True)
                entry = home / name
                entry.write_text("foreign", encoding="utf-8")
                output = io.StringIO()
                with patch.object(setup, "runtime_home", return_value=home), contextlib.redirect_stdout(output):
                    code = setup.cmd_claim_home(None)
                self.assertEqual(code, 1, output.getvalue())
                self.assertIn(name, output.getvalue().splitlines())
                self.assertFalse((home / config.OWNER_MARKER).exists())
                self.assertEqual(entry.read_text(encoding="utf-8"), "foreign")

    def test_a_left_uninstaller_folder_is_not_refused_unless_foreign(self):
        setup = _load_module("install_regression_left_uninst", ROOT / "scripts" / "plugin_setup.py")
        uninst = self.home / "uninstall"
        uninst.mkdir(parents=True)
        (uninst / "install.ps1").write_text("# kept", encoding="utf-8")
        output = io.StringIO()
        with patch.object(setup, "runtime_home", return_value=self.home), contextlib.redirect_stdout(output):
            code = setup.cmd_claim_home(None)
        self.assertEqual(code, 0, output.getvalue())
        self.assertEqual(output.getvalue().splitlines()[0], "claimed")

        home2 = self.root / "product2"
        uninst2 = home2 / "uninstall"
        uninst2.mkdir(parents=True)
        (uninst2 / "install.ps1").write_text("# kept", encoding="utf-8")
        (uninst2 / "notes.txt").write_text("somebody's", encoding="utf-8")
        output2 = io.StringIO()
        with patch.object(setup, "runtime_home", return_value=home2), contextlib.redirect_stdout(output2):
            code2 = setup.cmd_claim_home(None)
        self.assertEqual(code2, 1, output2.getvalue())
        self.assertIn("uninstall", output2.getvalue().splitlines())

    def test_a_root_marker_alone_does_not_authorize_replacing_foreign_files(self):
        setup = _load_module("install_regression_setup_marker", ROOT / "scripts" / "plugin_setup.py")
        paths = config.Paths(self.home)
        self.assertTrue(paths.claim_home())
        entry = self.home / "App" / "deep" / "notes.txt"
        entry.parent.mkdir(parents=True)
        entry.write_text("foreign", encoding="utf-8")
        output = io.StringIO()
        with patch.object(setup, "runtime_home", return_value=self.home), contextlib.redirect_stdout(output):
            code = setup.cmd_claim_home(None)
        self.assertEqual(code, 1, output.getvalue())
        self.assertIn("App", output.getvalue().splitlines())
        self.assertEqual(entry.read_text(encoding="utf-8"), "foreign")

    @unittest.skipUnless(WINDOWS, "Windows PowerShell")
    def test_a_missing_component_below_a_bracket_is_resolved(self):
        target = self.home / "parent[1]" / "new" / "path"
        target.parent.parent.mkdir(parents=True)
        source = INSTALL_PS1.read_text(encoding="utf-8")
        function = re.search(r"^function Resolve-Canonical \{.*?^\}$", source, re.M | re.S).group()
        script = self.home / "probe.ps1"
        script.write_text(function + "\nResolve-Canonical $env:TEST_TARGET\n", encoding="utf-8-sig")
        done = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                               "-File", str(script)], capture_output=True, encoding="utf-8", errors="replace",
                              creationflags=NO_WINDOW, env=dict(os.environ, TEST_TARGET=str(target)))
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(done.stdout.strip(), str(target))

    def test_sign_in_is_saved_before_the_autostart_value_is_removed(self):
        from antigravity_auto_resume.commands import install
        paths = config.Paths(self.home)
        paths.ensure()
        record = paths.state_dir / "sign-in-left.txt"
        app = Mock()
        app.watcher_running.return_value = False

        class Interrupted(BaseException):
            pass

        def cut():
            raise Interrupted()

        with patch.object(install, "App", return_value=app), \
                patch("antigravity_auto_resume.control.watcher.deliver_stop"), \
                patch.object(install.startup, "current_value", return_value="ours"), \
                patch.object(install.startup, "belongs_to", return_value=True), \
                patch.object(install.startup, "uninstall", side_effect=cut):
            with self.assertRaises(Interrupted):
                install.cmd_uninstall(SimpleNamespace(home=self.home, keep_state=True, keep_logs=True))
        self.assertEqual(record.read_bytes(), b"on\r\n")

    @unittest.skipUnless(WINDOWS, "Windows PowerShell")
    def test_pending_install_record_and_stale_record_never_comes_true_again(self):
        # Item 1: Get-PendingInstall matches between install.ps1 and bootstrap.ps1; Save-PendingInstall
        # writes the root record before tagging app\, so a stale first-install record cannot come true again.
        self.home.mkdir(parents=True)
        inst_text = INSTALL_PS1.read_text(encoding="utf-8")
        boot_text = BOOTSTRAP_PS1.read_text(encoding="utf-8")
        inst_fn = re.search(r"^function Get-PendingInstall \{.*?^\}\r?$", inst_text, re.M | re.S).group(0).replace("\r\n", "\n")
        boot_fn = re.search(r"^function Get-PendingInstall \{.*?^\}\r?$", boot_text, re.M | re.S).group(0).replace("\r\n", "\n")
        self.assertEqual(inst_fn, boot_fn)

        code, output = signin.run_ps(r"""
Set-StrictMode -Version 2.0
$pendingPath = Join-Path $OwnedHome '.antigravity-auto-resume-installing'
$AppDir = Join-Path $OwnedHome 'app'
$installTag = Join-Path $AppDir '.antigravity-auto-resume-installing'
$SkipStartup = $true
Save-PendingInstall -From $null -Running $false -Version ''
$first = Get-PendingInstall $OwnedHome
if ($first.From -cne 'first' -or -not $first.Skip) { throw 'first installation not recorded' }
$null = [IO.Directory]::CreateDirectory((Join-Path $AppDir 'plugin'))
[IO.File]::WriteAllText((Join-Path $AppDir 'plugin\plugin.json'), '{"version":"0.1.1"}')
if (Get-PendingInstall $OwnedHome) { throw 'untagged complete tree must supersede stale record' }
# Cut between root write and tag write while root is locked: stale record must stay void.
$held = [IO.File]::Open($pendingPath, 'Open', 'Read', 'None')
try { Save-PendingInstall -From standard -Running $true -Version '0.1.1' } catch { } finally { $held.Dispose() }
if (Get-PendingInstall $OwnedHome) { throw 'stale record came true again' }
# Real update record with tag survives moving app aside and completes cleanly.
Save-PendingInstall -From standard -Running $true -Version '0.1.1'
$upd = Get-PendingInstall $OwnedHome
if (-not $upd -or $upd.From -cne 'standard' -or -not $upd.Running -or $upd.Version -cne '0.1.1') { throw 'update record lost' }
Complete-InstallRecord
if (Test-Path -LiteralPath $pendingPath) { throw 'record not cleared' }
if (Test-Path -LiteralPath $installTag) { throw 'tag not cleared' }
""", self.home)
        self.assertEqual(code, 0, output)

    @unittest.skipUnless(WINDOWS and signin.window_tests.CSC.is_file(), "needs csc and PowerShell")
    def test_setup_window_flow_for_interrupted_install(self):
        # Item 1: SetupWindow.FlowFor recognizes .antigravity-auto-resume-installing.
        work = self.root / "setup_flow"
        work.mkdir()
        exe = signin.window_tests._build(work)
        cases = []
        for name, record in (("first", "first stopped off "), ("change", "standard running on 0.1.1"), ("healthy", None)):
            home = work / name
            (home / "app").mkdir(parents=True)
            if record:
                for place in (home, home / "app"):
                    (place / ".antigravity-auto-resume-installing").write_text(record, encoding="ascii")
            cases.append({"name": name, "home": str(home)})
        probe = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
$assembly = [Reflection.Assembly]::Load([IO.File]::ReadAllBytes($env:CAR_EXE))
$any = [Reflection.BindingFlags]'Static,Instance,NonPublic,Public'
$FlowType = $assembly.GetType('AntigravityAutoResume.InstallerFlow', $true)
$SetupType = $assembly.GetType('AntigravityAutoResumeSetup.SetupWindow', $true)
$out = @{}
foreach ($case in (ConvertFrom-Json $env:CAR_CASES)) {
    $argsIn = [object[]]@([string[]]@(), [string]$case.home, 'advanced', 'advanced', '0.1.2', '0.1.2')
    $flow = $SetupType.GetMethod('FlowFor', $any).Invoke($null, $argsIn)
    $out[[string]$case.name] = @($FlowType.GetProperty('Upgrade', $any).GetValue($flow, $null),
        $FlowType.GetProperty('EditionChange', $any).GetValue($flow, $null),
        $FlowType.GetField('Maintaining', $any).GetValue($flow),
        $FlowType.GetField('StartAtSignIn', $any).GetValue($flow))
}
$out | ConvertTo-Json -Depth 4 -Compress
"""
        done = signin.window_tests._powershell(probe, work, 300, CAR_EXE=str(exe), CAR_CASES=json.dumps(cases))
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(json.loads(done.stdout), {
            "first": [False, False, False, False],
            "change": [True, True, False, True],
            "healthy": [True, False, True, True],
        })

    @unittest.skipUnless(WINDOWS, "Windows PowerShell")
    def test_held_program_file_keeps_settings_exe_and_interrupted_uninstall_finishes(self):
        # Item 2: held file under app\ keeps AntigravityAutoResumeSettings.exe and runtime for Apps retry;
        # removal interrupted after runtime is gone finishes via .antigravity-auto-resume-removing.
        home = self.home
        (home / "app" / "scripts").mkdir(parents=True)
        (home / "app" / "src").mkdir()
        (home / "app" / "scripts" / "plugin_setup.py").write_text("# setup", encoding="utf-8")
        (home / "app" / "src" / "engine.py").write_text("# engine", encoding="utf-8")
        held = home / "app" / "held.bin"
        held.write_text("held", encoding="utf-8")
        (home / "runtime").mkdir()
        (home / "runtime" / "python.exe").write_text("py", encoding="utf-8")
        (home / "uninstall").mkdir()
        (home / "uninstall" / "install.ps1").write_text("# kept", encoding="utf-8")
        settings_exe = home / "AntigravityAutoResumeSettings.exe"
        settings_exe.write_text("window", encoding="utf-8")
        (home / ".owned-by-antigravity-auto-resume").write_text("owned", encoding="utf-8")

        base = (uninstall_retry.STRICT + uninstall_retry.VOICE
                + uninstall_retry.block("function Quote-Argument", "function Invoke-Setup")
                + uninstall_retry.block("function Remove-OwnUninstallEntry", "function Write-CopyJournal")
                + "\nfunction Read-UninstallEntry { param([string]$Name) return $null }\n"
                + "function Remove-UninstallEntry { param([string]$Name) }\n"
                + "function Invoke-AntigravityPlugin { return 0 }\nfunction Get-OwnedMcpProcess { return ,@() }\n"
                + "function Get-UninstallBlocker { return ,@() }\n")
        branch = uninstall_retry.block(
            "# ----------------------------------------------------------------------- uninstall",
            "# -------------------------------------------------------------------------- install",
        )
        tail = (base + "$OwnedHome = %s\n$InstallHome = $OwnedHome\n$AppDir = Join-Path $OwnedHome 'app'\n"
                "$RunDir = Join-Path $OwnedHome 'runtime'\n$Python = Join-Path $RunDir 'python.exe'\n"
                "$interpreter = $Python\n$verifier = Join-Path $AppDir 'scripts\\plugin_setup.py'\n"
                "$script:Failed = $false\n$Purge = $false\n$finishing = $false\n"
                "$script:ProgressLines = $false\n$script:ProgressSaid = @{}\n"
                % uninstall_retry.ps_literal(home)
                + "if ($true) {\n" + branch[branch.index("    Step 'Removing the Antigravity plugin'"):])
        with settings_exe.open("rb"):
            held_window = uninstall_retry.run_probe(self.root, tail)
        self.assertEqual(held_window.returncode, 1, held_window.stdout + held_window.stderr)
        self.assertTrue((home / "app" / "scripts" / "plugin_setup.py").is_file(),
                        "holding Settings.exe must stop before deleting app\\")
        self.assertTrue((home / "runtime" / "python.exe").is_file())

        # A running program shares deletion, so only opening it for writing tells: a window opened after the first check.
        window = settings_exe.read_bytes()
        settings_exe.write_bytes((Path(os.environ["SystemRoot"]) / "System32" / "PING.EXE").read_bytes())
        running = subprocess.Popen([str(settings_exe), "-n", "60", "127.0.0.1"], stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW)
        try:
            open_window = uninstall_retry.run_probe(self.root, tail)
        finally:
            running.kill()
            running.wait()
        self.assertEqual(open_window.returncode, 1, open_window.stdout + open_window.stderr)
        self.assertTrue((home / "app" / "scripts" / "plugin_setup.py").is_file())
        self.assertTrue((home / "runtime" / "python.exe").is_file())
        settings_exe.write_bytes(window)

        with held.open("rb"):
            stopped = uninstall_retry.run_probe(self.root, tail)
        self.assertEqual(stopped.returncode, 1, stopped.stdout + stopped.stderr)
        self.assertTrue(settings_exe.is_file(), "Settings > Apps needs AntigravityAutoResumeSettings.exe to retry")
        self.assertTrue((home / "runtime" / "python.exe").is_file())
        self.assertTrue((home / ".antigravity-auto-resume-removing").is_file())

        # Simulate a restart after runtime\ and app\ were deleted, leaving root files + removal note.
        import shutil
        shutil.rmtree(home / "app")
        shutil.rmtree(home / "runtime")
        full = (base + "$Uninstall = $true\n$Purge = $false\n$InstallHome = %s\n"
                "$AppDir = Join-Path $InstallHome 'app'\n$RunDir = Join-Path $InstallHome 'runtime'\n"
                "$Payload = Join-Path %s 'no-payload'\n$Python = Join-Path $RunDir 'python.exe'\n"
                "$script:Failed = $false\n$script:ProgressLines = $false\n$script:ProgressSaid = @{}\n"
                % (uninstall_retry.ps_literal(home), uninstall_retry.ps_literal(self.root)) + branch)
        finished = uninstall_retry.run_probe(self.root, full)
        self.assertEqual(finished.returncode, 0, finished.stdout + finished.stderr)
        self.assertIn("Finishing an uninstall that was interrupted", finished.stdout)
        self.assertFalse(settings_exe.exists())
        self.assertFalse((home / ".antigravity-auto-resume-removing").exists())
        self.assertFalse((home / ".owned-by-antigravity-auto-resume").exists())

        # Without the removal note, a missing runtime is refused and leaves files alone.
        home2 = self.root / "missing_rt"
        home2.mkdir()
        (home2 / ".owned-by-antigravity-auto-resume").write_text("owned", encoding="utf-8")
        (home2 / "AntigravityAutoResumeSettings.exe").write_text("window", encoding="utf-8")
        refused_script = (base + "$Uninstall = $true\n$Purge = $false\n$InstallHome = %s\n"
                          "$AppDir = Join-Path $InstallHome 'app'\n$RunDir = Join-Path $InstallHome 'runtime'\n"
                          "$Payload = Join-Path %s 'no-payload'\n$Python = Join-Path $RunDir 'python.exe'\n"
                          "$script:Failed = $false\n$script:ProgressLines = $false\n$script:ProgressSaid = @{}\n"
                          % (uninstall_retry.ps_literal(home2), uninstall_retry.ps_literal(self.root)) + branch)
        refused = uninstall_retry.run_probe(self.root, refused_script)
        self.assertEqual(refused.returncode, 1, refused.stdout + refused.stderr)
        self.assertTrue((home2 / "AntigravityAutoResumeSettings.exe").is_file())

    @unittest.skipUnless(WINDOWS, "Windows PowerShell")
    def test_sign_in_left_preserves_existing_choice_skips_unknown_and_silent_reinstall_keeps_off(self):
        # Item 6: Save-SignInLeft keeps existing choice on retry, writes nothing when Run key is unread/foreign,
        # and install.ps1 keeps Run at sign-in off on silent reinstall unless SetupWindow answered it.
        (self.home / "config").mkdir(parents=True)
        note = self.home / "config" / "sign-in-left.txt"
        for said in ("warning: Cannot read the current user's Run key",
                     "kept the login autostart value: it starts a different installation, not this one"):
            code, output = signin.run_ps(
                "Save-SignInLeft -Said @('%s','removed: start menu entry') -Config (Join-Path $OwnedHome 'config')\n"
                % said.replace("'", "''"), self.home)
            self.assertEqual(code, 0, output)
            self.assertFalse(note.exists(), said)

        note.write_bytes(b"on\r\n")
        code, output = signin.run_ps(
            "Save-SignInLeft -Said @('removed: start menu entry') -Config (Join-Path $OwnedHome 'config')\n", self.home)
        self.assertEqual(code, 0, output)
        self.assertEqual(note.read_bytes(), b"on\r\n", "retry must not overwrite earlier on with off")

        note.write_bytes(b"off\r\n")
        inst_text = INSTALL_PS1.read_text(encoding="utf-8")
        decision = inst_text[inst_text.index("    $upgrade = Test-Path -LiteralPath $AppDir"):
                             inst_text.index("    # Which edition is installed")]
        for answered, expected in (("$false", "True"), ("$true", "False")):
            with self.subTest(answered=answered):
                code, output = signin.run_ps(
                    "function Step { param([string]$m) Write-Host $m }\n"
                    "$AppDir = Join-Path $OwnedHome 'app'\n$SkipStartup = $false\n"
                    "$script:SignInAnswered = %s\n" % answered + decision
                    + "Write-Host ('SKIP=' + $SkipStartup)\n", self.home)
                self.assertEqual(code, 0, output)
                self.assertIn("SKIP=" + expected, output)

        setup_cs = (ROOT / "build" / "setup" / "Setup.cs").read_text(encoding="utf-8")
        self.assertIn('internal const string SignInAnswered = "ANTIGRAVITY_AUTO_RESUME_SETUP_SIGN_IN_ANSWERED";', setup_cs)
        self.assertIn("if (heard != null) start.EnvironmentVariables[SignInAnswered] = \"1\";", setup_cs)

    @unittest.skipUnless(WINDOWS, "Windows PowerShell")
    def test_interrupted_pick_and_replaced_meanwhile(self):
        # Item 7: Resume-InterruptedPick, Restore-PickedState, and Get-ReplacedMeanwhile.
        home = self.home
        (home / "app" / "plugin").mkdir(parents=True)
        (home / "app" / "plugin" / "plugin.json").write_text('{"version": "0.1.2"}', encoding="utf-8")
        (home / "runtime").mkdir()
        (home / "runtime" / "python.exe").write_text("py", encoding="utf-8")
        cfg = home / "config"
        cfg.mkdir()
        state = cfg / "state.sqlite"
        kept = self.root / "kept.ps1"
        kept.write_text("# kept uninstaller", encoding="utf-8")
        calls = self.root / "calls.txt"

        funcs = "\n".join(pick_restore.function_text(name) for name in (
            "Get-InstalledVersion", "Get-InstalledEdition", "Get-Edition", "Compare-ProductVersion",
            "Get-VersionParts", "Start-CurrentWatcher", "Test-CurrentWatcherStopped",
            "Get-StateBackupKeys", "Find-NewStateBackup", "Restore-AfterFailedPick",
            "Save-PickRecord", "Remove-PickRecord", "Get-StateForm", "Resume-InterruptedPick",
            "Get-ReplacedMeanwhile", "Write-ReplacedMeanwhile",
        ))
        prelude = ("Set-StrictMode -Version 2.0\n$ErrorActionPreference = 'Stop'\n"
                   + pick_restore.VOICE + funcs + pick_restore.STAND_IN
                   + "$calls = %s\n$watcherCode = 1\n"
                   "$PickRecordName = '.antigravity-auto-resume-pick.json'\n"
                   "$PickUninstallerName = '.antigravity-auto-resume-pick-uninstaller.ps1'\n"
                   % pick_restore.ps_literal(calls))

        # 1) Interrupted pick with schema-6 backup and schema-5 converted state -> restores state, uninstaller, calls setup.
        _write_sqlite(cfg / "state.v6-backup-20251208T120000Z.sqlite", 6, "earlier")
        p1 = self.root / "p1.ps1"
        p1.write_text(prelude + "Save-PickRecord -Home_ %s -Installed '0.1.2' -WasStopped $false "
                      "-Before (Get-StateBackupKeys -Home_ %s) -KeptCopy %s\n"
                      % (pick_restore.ps_literal(home), pick_restore.ps_literal(home), pick_restore.ps_literal(kept)),
                      encoding="utf-8-sig")
        r1 = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", str(p1)],
                            capture_output=True, text=True, encoding="utf-8", errors="replace", creationflags=NO_WINDOW)
        self.assertEqual(r1.returncode, 0, r1.stdout + r1.stderr)
        _write_sqlite(cfg / "state.v6-backup-20261224T120000Z.sqlite", 6, "original")
        _write_sqlite(state, 5, "converted")

        p2 = self.root / "p2.ps1"
        p2.write_text(prelude + "Resume-InterruptedPick -Home_ %s\n" % pick_restore.ps_literal(home), encoding="utf-8-sig")
        r2 = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", str(p2)],
                            capture_output=True, text=True, encoding="utf-8", errors="replace", creationflags=NO_WINDOW)
        self.assertEqual(r2.returncode, 0, r2.stdout + r2.stderr)
        self.assertEqual(_read_sqlite(state), "original")
        self.assertEqual((home / "uninstall" / "install.ps1").read_text(encoding="utf-8"), "# kept uninstaller")
        self.assertEqual(calls.read_text(encoding="utf-8-sig").splitlines()[-1], "setup --keep-state")
        self.assertFalse((home / ".antigravity-auto-resume-pick.json").exists())

        # 2) install.ps1 Restore-PickedState restores schema-6 backup before moving files aside, and leaves schema-6 alone.
        for schema, wanted in ((5, "whole"), (6, "converted")):
            with self.subTest(schema=schema):
                _write_sqlite(state, schema, "converted")
                backup = cfg / "state.v6-backup-20261225T000000Z.sqlite"
                _write_sqlite(backup, 6, "whole")
                (home / ".antigravity-auto-resume-pick.json").write_text(
                    json.dumps({"installed": "0.1.2", "stopped": False, "before": []}), encoding="utf-8")
                code, output = signin.run_ps(
                    "function Ok { param([string]$m) Write-Host $m }\n"
                    "function Warn { param([string]$m) Write-Host $m }\n"
                    "$PickRecord = '.antigravity-auto-resume-pick.json'\n"
                    "Restore-PickedState -Root $OwnedHome -Installed '0.1.2'\n", home)
                self.assertEqual(code, 0, output)
                self.assertEqual(_read_sqlite(state), wanted, output)
                backup.unlink(missing_ok=True)

        # 3) Get-ReplacedMeanwhile refuses newer version or other edition, allows same/older update, refuses any change on -Any.
        p3 = self.root / "p3.ps1"
        p3.write_text(prelude + r"""
$h = %s
$a = Get-ReplacedMeanwhile -Home_ $h -Was '0.1.0' -WasEdition 'standard' -Target '0.1.1' -Edition 'standard'
$b = Get-ReplacedMeanwhile -Home_ $h -Was '0.1.0' -WasEdition 'standard' -Target '0.1.2' -Edition 'standard'
$c = Get-ReplacedMeanwhile -Home_ $h -Was '0.1.0' -WasEdition 'standard' -Target '0.1.3' -Edition 'advanced'
$d = Get-ReplacedMeanwhile -Home_ $h -Was '0.1.1' -WasEdition 'standard' -Target '0.1.0' -Edition 'standard' -Any
Write-Output (ConvertTo-Json -InputObject @($a, $b, $c, $d) -Compress)
""" % pick_restore.ps_literal(home), encoding="utf-8-sig")
        r3 = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", str(p3)],
                            capture_output=True, text=True, encoding="utf-8", errors="replace", creationflags=NO_WINDOW)
        self.assertEqual(r3.returncode, 0, r3.stdout + r3.stderr)
        self.assertEqual(json.loads(r3.stdout), ["v0.1.2 (standard)", None, "v0.1.2 (standard)", "v0.1.2 (standard)"])

    def test_enter_edition_disarms_or_refuses_and_failed_setup_starts_nothing(self):
        # Item 8: enter-edition refuses unowned home, calls edition_changed on owned home, and
        # cmd_setup refuses to register startup or start watcher if --edition-from standard fails.
        setup = _load_module("install_regression_enter_edition", ROOT / "scripts" / "plugin_setup.py")
        self.home.mkdir(parents=True)
        err = io.StringIO()
        with patch.object(setup, "runtime_home", return_value=self.home), contextlib.redirect_stderr(err):
            code = setup.cmd_enter_edition(SimpleNamespace(previous="standard"))
        self.assertEqual(code, 1)
        self.assertIn("not this program's", err.getvalue())

        paths = config.Paths(self.home)
        self.assertTrue(paths.claim_home())
        told = []

        class StubPlug:
            edition = Edition.ADVANCED
            def edition_changed(self, prev):
                told.append(prev)

        out = io.StringIO()
        with patch.object(setup, "runtime_home", return_value=self.home), \
                patch.object(edition, "plug", return_value=StubPlug()), contextlib.redirect_stdout(out):
            code = setup.cmd_enter_edition(SimpleNamespace(previous="standard"))
        self.assertEqual((code, out.getvalue().strip(), told), (0, "entered: advanced", [Edition.STANDARD]))

        # Failing setup with --edition-from standard must not register startup or start watcher.
        (self.home / "runtime").mkdir()
        (self.home / "runtime" / "python.exe").write_text("py", encoding="utf-8")
        (self.home / "runtime" / "pythonw.exe").write_text("pyw", encoding="utf-8")
        (self.home / "app" / "src" / "antigravity_auto_resume").mkdir(parents=True)
        args = setup.build_parser().parse_args(["setup", "--edition-from", "standard"])
        with patch.object(setup, "runtime_home", return_value=self.home), \
                patch.object(setup, "conflicting_autostart", return_value=None), \
                patch.object(setup, "install_launcher"), \
                patch.object(setup, "_cli_silent", return_value=1), \
                patch.object(setup.startup, "install") as startup_install, \
                patch.object(setup, "start_watcher") as start_watcher, \
                contextlib.redirect_stdout(io.StringIO()):
            code = setup.cmd_setup(args)
        self.assertEqual(code, 1)
        startup_install.assert_not_called()
        start_watcher.assert_not_called()

    @unittest.skipUnless(WINDOWS, "Windows PowerShell")
    def test_missing_watcher_files_refused_in_installer_bootstrap_and_archive(self):
        # Item 9: Get-MissingWatcherFile (install.ps1), Get-IncompleteWatcherFile (bootstrap.ps1),
        # and write_archive (build/make_release.py) refuse missing or empty watcher files.
        _populate_watcher_files(self.home)
        code, output = signin.run_ps(r"""
Set-StrictMode -Version 2.0
$ok = Get-MissingWatcherFile -Root $OwnedHome
if ($null -ne $ok) { throw ('complete home flagged: ' + $ok) }
foreach ($rel in @('runtime\pythonw.exe', 'runtime\python314.dll', 'runtime\sqlite3.dll', 'app\scripts\watcher_launcher.py')) {
    $path = Join-Path $OwnedHome $rel
    $saved = [IO.File]::ReadAllBytes($path)
    [IO.File]::Delete($path)
    if ((Get-MissingWatcherFile -Root $OwnedHome) -cne $rel) { throw ('missing not caught: ' + $rel) }
    [IO.File]::WriteAllBytes($path, [byte[]]@())
    if ((Get-MissingWatcherFile -Root $OwnedHome) -cne $rel) { throw ('empty not caught: ' + $rel) }
    [IO.File]::WriteAllBytes($path, $saved)
}
""", self.home)
        self.assertEqual(code, 0, output)

        boot_fn = pick_restore.function_text("Get-IncompleteWatcherFile")
        p = self.root / "incomplete.ps1"
        p.write_text("Set-StrictMode -Version 2.0\n$ErrorActionPreference = 'Stop'\n" + boot_fn + r"""
$h = %s
if ($null -ne (Get-IncompleteWatcherFile -Home_ $h -Standing 0)) { throw 'complete rejected' }
if ($null -ne (Get-IncompleteWatcherFile -Home_ $h -Standing -1)) { throw 'standing -1 blocked' }
$target = Join-Path $h 'runtime\pythonw.exe'
[IO.File]::WriteAllBytes($target, [byte[]]@())
if ((Get-IncompleteWatcherFile -Home_ $h -Standing 0) -cne 'runtime\pythonw.exe') { throw 'empty pythonw accepted' }
""" % pick_restore.ps_literal(self.home), encoding="utf-8-sig")
        done = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", str(p)],
                              capture_output=True, text=True, encoding="utf-8", errors="replace", creationflags=NO_WINDOW)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

        make_release = _load_module("install_regression_make_release", ROOT / "build" / "make_release.py")
        stage = self.root / "stage"
        _populate_watcher_files(stage / "payload")
        (stage / "payload" / make_release.GUI_EXE).write_bytes(b"MZ gui")
        (stage / "payload" / "app" / "mcp").mkdir(parents=True, exist_ok=True)
        (stage / "payload" / "app" / "mcp" / make_release.MCP_EXE).write_bytes(b"MZ mcp")
        target = self.root / "out" / "release.zip"
        make_release.write_archive(stage, target)
        complete = target.read_bytes()
        for rel in ("payload/runtime/pythonw.exe", "payload/app/scripts/watcher_launcher.py"):
            victim = stage / rel
            saved = victim.read_bytes()
            victim.unlink()
            with self.assertRaisesRegex(SystemExit, "missing or empty"):
                make_release.write_archive(stage, target)
            self.assertEqual(target.read_bytes(), complete)
            victim.write_bytes(b"")
            with self.assertRaisesRegex(SystemExit, "missing or empty"):
                make_release.write_archive(stage, target)
            self.assertEqual(target.read_bytes(), complete)
            victim.write_bytes(saved)
