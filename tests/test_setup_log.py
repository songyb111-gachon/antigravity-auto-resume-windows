r"""The setup window writes a log on every run.

Taken from Codex Auto Resume's v0.6.27 line. In v0.6.26 a Repair, an uninstall or a reinstall from the setup window left
no record anywhere: its lines lived only on the window's pages, gone once it closed. Now each windowed run of the setup
program writes a fresh %TEMP%\AntigravityAutoResume-Setup.log (build/setup/Setup.cs, SetupLog): every line the window
hears but the progress counts - `progress: <step> <done>/<total>`, which move the window's bar and are kept out of its
log too - and the run's exit code, last. A -Silent run passes its bytes to its caller as before, and leaves %TEMP% as it
found it.

* LogTests - the setup program built around a TEST archive (tests/test_setup.py's, whose Install.cmd only writes down
  what it was given) and its SetupLog called through reflection, with no window shown: what is written, what is passed
  on, a fresh file each run, two threads at once, a folder it cannot write in, and its name.
* SilentTests - run with -Silent, as winget runs it: its output reaches its caller and no log is left in %TEMP%.
* SourceTests - the window's run, and only the window's, goes through the log.

GUI test module: compiles the setup program, runs on its own.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import shutil
import tempfile
import unittest

import test_installer_window as window
import test_setup as setup

ROOT = Path(__file__).resolve().parents[1]
SOURCE = (ROOT / "build" / "setup" / "Setup.cs").read_text(encoding="utf-8")
NAME = "AntigravityAutoResume-Setup.log"

HEARD = ["Antigravity Auto Resume setup: unpacking Test-v9.9.9-win-x64.zip into C:\\Users\\Example User\\AppData\\Local\\Temp\\x",
         "progress: unpack 3/10",
         "  [ok] The previous watcher stopped",
         "progress: files 10/10",
         "progress: not a count",
         "",
         "Uninstalled - \u00fcbersetzt, \ud55c\uad6d\uc5b4, \u0627\u0644\u0639\u0631\u0628\u064a\u0629"]

PROBE = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Threading;
public static class CarLogProbe {
    public static readonly List<string> Heard = new List<string>();
    public static void Hear(string line) { lock (Heard) Heard.Add(line); }
    public static Action<string> Passer() { return Hear; }
    // Two threads at once, as Install.cmd's output and error streams are read.
    public static void Both(Action<string> said, int each) {
        Thread[] pumps = new Thread[2];
        for (int t = 0; t < 2; t++) {
            string name = t == 0 ? "out" : "err";
            pumps[t] = new Thread(delegate() { for (int i = 0; i < each; i++) said(name + " " + i + " " + new string('x', 40)); });
            pumps[t].Start();
        }
        foreach (Thread pump in pumps) pump.Join();
    }
}
'@
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$any = [Reflection.BindingFlags]'Static,Instance,NonPublic,Public'
$type = $assembly.GetType('AntigravityAutoResumeSetup.SetupLog', $true)
$fresh = $type.GetMethod('Fresh', $any, $null, [Type[]]@([string]), $null)
function Fresh([string]$Path) { $fresh.Invoke($null, [object[]]@($Path)) }
function Hearing($log) { $type.GetMethod('Hearing', $any).Invoke($log, [object[]]@(,[CarLogProbe]::Passer())) }
function Ended($log, [int]$Code) { $type.GetMethod('Ended', $any).Invoke($log, [object[]]@($Code)) | Out-Null }
$cases = Get-Content -LiteralPath $env:CAR_CASES -Raw -Encoding UTF8 | ConvertFrom-Json
$work = [string]$env:CAR_WORK
$out = [ordered]@{}

# A run: what the window heard, then its code, then a line that comes after the end (Install.cmd still printing).
$path = Join-Path $work 'run.log'
[IO.File]::WriteAllText($path, "what an earlier run left`r`n")
$log = Fresh $path
$said = Hearing $log
foreach ($line in $cases.heard) { $said.Invoke($line) }
Ended $log 14
$said.Invoke('after the end')
$out.written = [Convert]::ToBase64String([IO.File]::ReadAllBytes($path))
$out.heard = @([CarLogProbe]::Heard.ToArray())

# The next run starts the file afresh.
$log = Fresh $path
(Hearing $log).Invoke('the next run')
Ended $log 0
$out.next = [IO.File]::ReadAllText($path, [Text.Encoding]::UTF8)

# Two threads at once.
$both = Join-Path $work 'both.log'
$log = Fresh $both
[CarLogProbe]::Both((Hearing $log), 500)
Ended $log 1
$out.both = [IO.File]::ReadAllLines($both, [Text.Encoding]::UTF8)

# A folder it cannot write in: no log, and the run goes on all the same.
[CarLogProbe]::Heard.Clear()
$log = Fresh (Join-Path $work 'no-such-folder\run.log')
(Hearing $log).Invoke('still heard')
Ended $log 47
$out.unwritable = @([CarLogProbe]::Heard.ToArray())
$out.unwritable_left = Test-Path -LiteralPath (Join-Path $work 'no-such-folder')

# Where a windowed run writes it.
$out.default = [string]$type.GetProperty('DefaultPath', $any).GetValue($null, $null)
$out | ConvertTo-Json -Depth 5 -Compress
"""


class LogTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.work = Path(tempfile.mkdtemp(prefix="setup-log-"))
        exe = window._build(cls.work)
        temp = cls.work / "temp"
        temp.mkdir()
        cases = cls.work / "cases.json"
        cases.write_text(json.dumps({"heard": HEARD}), encoding="utf-8")
        cls.temp = temp
        cls.result = window._powershell(PROBE, cls.work, 300, CAR_EXE=str(exe), CAR_CASES=str(cases),
                                        CAR_WORK=str(cls.work), TEMP=str(temp), TMP=str(temp))
        out = cls.result.stdout.strip()
        cls.answer = json.loads(out.splitlines()[-1]) if cls.result.returncode == 0 and out else {}

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.work, ignore_errors=True)

    def setUp(self):
        if not self.answer:
            self.fail("the probe did not run: " + (self.result.stderr or self.result.stdout)[-3000:])

    def test_every_line_but_the_progress_counts_and_the_exit_code_last(self):
        import base64
        written = base64.b64decode(self.answer["written"])
        self.assertFalse(written.startswith(b"\xef\xbb\xbf"), "UTF-8 without a byte-order mark")
        expected = [line for line in HEARD if not re.match(r"\Aprogress: [a-z_]+ \d+/\d+\Z", line)]
        expected.append("exit code: 14")
        self.assertEqual(written.decode("utf-8"), "".join(line + "\r\n" for line in expected))
        self.assertIn("progress: not a count\r\n", written.decode("utf-8"), "only a count is the bar's alone")
        self.assertNotIn("what an earlier run left", written.decode("utf-8"), "a fresh file, not added to")
        self.assertNotIn("after the end", written.decode("utf-8"), "nothing after the exit code")

    def test_the_window_still_hears_every_line(self):
        self.assertEqual(self.answer["heard"], HEARD + ["after the end"])

    def test_each_run_starts_the_file_afresh(self):
        self.assertEqual(self.answer["next"], "the next run\r\nexit code: 0\r\n")

    def test_two_streams_at_once_are_written_line_by_line(self):
        lines = self.answer["both"]
        self.assertEqual(lines[-1], "exit code: 1")
        body = lines[:-1]
        self.assertEqual(len(body), 1000)
        for name in ("out", "err"):
            with self.subTest(name):
                self.assertEqual([line for line in body if line.startswith(name + " ")],
                                 ["%s %d %s" % (name, i, "x" * 40) for i in range(500)])

    def test_a_log_that_cannot_be_written_never_stops_the_run(self):
        self.assertEqual(self.answer["unwritable"], ["still heard"])
        self.assertFalse(self.answer["unwritable_left"], "no folder is made for it")

    def test_it_is_this_apps_own_file_in_the_temporary_folder(self):
        # The same folder, however it is spelled: a runner whose TEMP is an 8.3 short name (RUNNER~1) hands the
        # probe its long name.
        default = Path(self.answer["default"])
        self.assertEqual(default.name.lower(), NAME.lower())
        self.assertTrue(os.path.samefile(default.parent, self.temp), default)
        self.assertNotIn("Codex", self.answer["default"])


class SilentTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.work = Path(tempfile.mkdtemp(prefix="setup-log-silent-"))
        cls.archive, cls.exe = setup.build_around(setup.TEST_ENTRIES, cls.work)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.work, ignore_errors=True)

    def test_a_silent_run_passes_its_bytes_on_and_leaves_the_temporary_folder_as_it_was(self):
        scratch = setup.Scratch(self)
        done = scratch.run(self.exe, "-SkipStartup", "-Silent", exit_code=0)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn(b"said by Install.cmd\r\n", done.stdout)
        self.assertEqual(scratch.left(), [], "no log, and no folder")


class SourceTests(unittest.TestCase):
    def method(self, name: str) -> str:
        start = re.search(r"\n[ \t]+static \w+ %s\(" % re.escape(name), SOURCE).start()
        return SOURCE[start:SOURCE.index("\n        }", start)]

    def test_the_windows_run_and_only_it_goes_through_the_log(self):
        windowed = self.method("Windowed")
        opened = windowed.index("using (SetupLog log = SetupLog.Fresh())")
        self.assertLess(opened, windowed.index("SetupWindow.Run(archive, arguments,"))
        self.assertIn("return InstallFrom(archive, switches, log.Hearing(heard), unpacked);", windowed)
        self.assertLess(windowed.index("SetupWindow.Run(archive, arguments,"), windowed.index("log.Ended(code);"))
        self.assertLess(windowed.index("log.Ended(code);"), windowed.index("return code;"))
        self.assertEqual(SOURCE.count("SetupLog.Fresh()"), 1, "the window's run alone")
        self.assertNotIn("SetupLog", self.method("Started"), "a console or -Silent run writes none")

    def test_the_progress_counts_are_the_windows_own_rule(self):
        self.assertIn("if (!AntigravityAutoResume.InstallerProgress.IsProgress(line))", SOURCE)
        self.assertIn('internal const string Name = "AntigravityAutoResume-Setup.log";', SOURCE)
        self.assertNotIn("CodexAutoResume", SOURCE)


if __name__ == "__main__":
    unittest.main()
