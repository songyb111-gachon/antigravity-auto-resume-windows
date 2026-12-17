r"""The setup window's list of steps goes on with the run where the bar has passed a step's place already.

A setup program's uninstall unpacks itself first, which takes the bar to a quarter (InstallerProgress.UnpackedAt), past the
places of the uninstall's first steps: the list stood on "Unpacking" while the Dashboard was closed and the watcher removed.
The compiled window's own InstallerProgress.Advance is asked; no window is made.
"""
from __future__ import annotations

import json
from pathlib import Path
import tempfile
import unittest

from test_gui_v0611_access import CSC, POWERSHELL, compile_window, run_probe

PROBE = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
$type = [Reflection.Assembly]::LoadFile($env:ANTIGRAVITY_AR_EXE).GetType('AntigravityAutoResume.InstallerProgress', $true)
$advance = $type.GetMethod('Advance', [Reflection.BindingFlags]'Static,NonPublic')
$out = @()
foreach ($run in (ConvertFrom-Json $env:ANTIGRAVITY_AR_RUNS)) {
    $at = [double]$run.at; $step = [string]$run.step; $went = @()
    foreach ($line in $run.lines) {
        $arguments = [object[]]@([string]$run.mode, [string]$line, $at, $step)
        $moved = [bool]$advance.Invoke($null, $arguments)
        $at = [double]$arguments[2]; $step = [string]$arguments[3]
        $went += ,@($moved, $at, $step)
    }
    $out += ,$went
}
[IO.File]::WriteAllText((Join-Path $env:CAR_WORK 'result.json'), (ConvertTo-Json -InputObject @{ runs = $out } -Depth 6 -Compress), (New-Object Text.UTF8Encoding $false))
"""
RUNS = [
    # A setup program's uninstall, unpacked.
    {"mode": "uninstall", "at": 0.25, "step": "unpack", "lines": [
        "  Closing the Dashboard", "  Removing the watcher, autostart, its wake timer and its notification registration",
        "  Closing the Dashboard", "  Removing the Antigravity plugin", "  Removing program files"]},
    # An installation whose bar a step's own count took past the next one's place.
    {"mode": "install", "at": 0.50, "step": "watcher", "lines": ["  Closing the Dashboard so it opens again on the new version",
                                                                 "  Stopping the running watcher", "  nothing known"]},
]


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class PassedStepTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        work = Path(cls.folder.name)
        exe = compile_window(work)
        cls.uninstall, cls.install = run_probe(PROBE, work, 120, ANTIGRAVITY_AR_EXE=str(exe),
                                               ANTIGRAVITY_AR_RUNS=json.dumps(RUNS))["runs"]

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def test_an_uninstall_s_first_steps_begin_after_the_unpacking(self):
        self.assertEqual(self.uninstall[0], [True, 0.25, "dashboard"])
        self.assertEqual(self.uninstall[1], [True, 0.25, "unregister"], "the bar stays, the step goes on")
        self.assertEqual(self.uninstall[3], [True, 0.4, "remove_plugin"])
        self.assertEqual(self.uninstall[4], [True, 0.6, "remove_files"])

    def test_no_step_goes_back(self):
        self.assertEqual(self.uninstall[2], [False, 0.25, "unregister"])
        self.assertEqual(self.install, [[True, 0.5, "dashboard"], [False, 0.5, "dashboard"], [False, 0.5, "dashboard"]])


if __name__ == "__main__":
    unittest.main()
