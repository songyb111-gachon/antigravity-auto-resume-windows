r"""Going to an older version of another state schema (scripts/bootstrap.ps1) leaves the watcher as it found it, and no wait
of the installer follows a clock that is set back.

The conversion stops the watcher, and the older version's installer, which then finds none, leaves recovery off until the
next sign-in. The region after the installer starts it again, says so when it cannot, and keeps the installer's exit code.

The bootstrap's own text runs against stand-ins in a scratch folder: no installation, no registry, no watcher.
"""
from __future__ import annotations

from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import test_installer_v0623_audit as audit  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
BOOTSTRAP_PS1 = (ROOT / "scripts" / "bootstrap.ps1").read_text(encoding="utf-8")
INSTALL_PS1 = (ROOT / "build" / "install" / "install.ps1").read_text(encoding="utf-8")
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
ON_WINDOWS = audit.WINDOWS and audit.POWERSHELL.is_file()


class Scratch(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp(prefix="aar-olderwatcher-"))
        self.addCleanup(shutil.rmtree, self.root, True)

    def run_text(self, script):
        path = self.root / "region.ps1"
        path.write_text("Set-StrictMode -Version 2.0\n$ErrorActionPreference = 'Stop'\n" + script, encoding="utf-8-sig")
        return subprocess.run([str(audit.POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                               "-File", str(path)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                              encoding="utf-8", errors="replace", timeout=120, creationflags=NO_WINDOW)


@unittest.skipUnless(ON_WINDOWS, "the bootstrap is PowerShell on Windows")
class TheWatcherRunsAgainTests(Scratch):
    def region(self, *, converted=None, was_stopped=None, restored="$null", start="return 'started'", code=0):
        begin = BOOTSTRAP_PS1.index("    # The watcher a conversion stopped runs again")
        region = BOOTSTRAP_PS1[begin:BOOTSTRAP_PS1.index("    exit $code", begin) + len("    exit $code")]
        done = self.run_text(
            "function Ok { param([string]$m) Write-Host ('ok: ' + $m) }\n"
            "function Warn { param([string]$m) Write-Host ('warn: ' + $m) }\n"
            "function Start-WatcherAfterOlder { param($Home_, [switch]$NoStartup) Write-Host 'ASKED'; %s }\n"
            "$installHome = 'C:/scratch'; $NoStartup = $false; $code = %d; $restored = %s\n" % (start, code, restored)
            + ("" if converted is None else "$converted = '%s'\n" % converted)
            + ("" if was_stopped is None else "$pickWatcherStopped = %s\n" % was_stopped)
            + region + "\n")
        self.assertEqual(done.returncode, code, done.stdout)
        return done.stdout

    def test_one_the_conversion_stopped_runs_again(self):
        said = self.region(converted="converted 4", was_stopped="$false")
        self.assertIn("ASKED", said)
        self.assertIn("was started again", said)

    def test_one_that_was_not_running_or_not_known_to_be_stays_off(self):
        for was_stopped in ("$true", "$null"):
            with self.subTest(was_stopped=was_stopped):
                self.assertNotIn("ASKED", self.region(converted="converted 4", was_stopped=was_stopped))

    def test_nothing_is_started_without_a_conversion_or_a_pick(self):
        self.assertNotIn("ASKED", self.region(converted="nothing", was_stopped="$false"))
        self.assertNotIn("ASKED", self.region())

    def test_one_the_put_back_started_is_not_started_twice(self):
        self.assertNotIn("ASKED", self.region(converted="converted 4", was_stopped="$false", restored="'restored'", code=3))

    def test_a_start_that_throws_is_said_and_keeps_the_installers_code(self):
        for code in (0, 7):
            with self.subTest(code=code):
                said = self.region(converted="converted 4", was_stopped="$false", start="throw 'TEMP is not writable'", code=code)
                self.assertIn("The watcher could not be started: TEMP is not writable", said)
                self.assertIn("use Start watcher", said)

    def test_the_version_installed_now_is_asked_first(self):
        begin = BOOTSTRAP_PS1.index("function Start-WatcherAfterOlder")
        function = BOOTSTRAP_PS1[begin:BOOTSTRAP_PS1.index("\n}", begin) + 2]
        for stopped, setup, answer in (("$false", 0, "running"), ("$true", 0, "started"), ("$null", 0, "started"),
                                       ("$true", 1, "not-started")):
            with self.subTest(stopped=stopped, setup=setup):
                done = self.run_text("$script:CurrentWatcherCode = $null\n"
                                     "function Test-CurrentWatcherStopped { param($Home_) return %s }\n"
                                     "function Start-CurrentWatcher { param($Home_, [switch]$NoStartup) "
                                     "$script:CurrentWatcherCode = %d }\n" % (stopped, setup)
                                     + function + "\nWrite-Host ('answer: ' + (Start-WatcherAfterOlder -Home_ 'C:/scratch'))\n")
                self.assertIn("answer: " + answer, done.stdout)


class NoWallClockDeadlineTests(unittest.TestCase):
    def test_no_wait_reads_the_time_of_day(self):
        def deadlines(text):
            return [line.strip() for line in text.splitlines()
                    if not line.strip().startswith("#") and re.search(r"Get-Date\)( -(lt|ge|gt|le)|\.Add)", line)]
        self.assertEqual(deadlines(BOOTSTRAP_PS1), [])
        self.assertEqual(deadlines(INSTALL_PS1), [])

    def test_the_stop_is_watched_for_a_minute(self):
        self.assertIn("while ($stopClock.Elapsed.TotalSeconds -lt 60 -and (Get-OwnedWatcherProcess).Count -gt 0) {", INSTALL_PS1)


if __name__ == "__main__":
    unittest.main()
