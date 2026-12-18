"""The Desktop facts card on the Dashboard's Diagnostics page, with the Antigravity Desktop compatibility data's word,
the data in force, and its refresh (the maintainer, 2026-12-14; v0.6.26's card had the same refresh and words)."""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

import guiscan
from antigravity_auto_resume import l10n

CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")


STATES = ("VERIFIED", "CHECKED", "COMPATIBLE", "FAILED_HERE", "INCOMPATIBLE", "UNKNOWN")


class DesktopCardTests(unittest.TestCase):
    SOURCE = (guiscan.sources()[0].parent / "DashboardCompat.cs").read_text(encoding="utf-8")

    def test_the_card_reads_local_facts_and_refreshes_only_over_the_one_shot_bridge(self):
        source = self.SOURCE
        self.assertIn('CallAsync("compatibility", null', source)
        self.assertIn('bridge.Call("plugin-copy", null)', source)
        # The refresh can take minutes: never over the long-lived pipe the page is painted from.
        self.assertEqual(re.findall(r'bridge\.\w+\("compat-refresh"', source), ['bridge.CallOnce("compat-refresh"'])
        self.assertIn('S("desktop.plugin.missing"', source)
        names = set(re.findall(r'S\("((?:desktop|compat|diag\.compat)[a-z_.]*)"', source))
        names -= {"desktop.relay.", "compat.state.", "compat.source.", "desktop.found."}
        names.update("desktop.relay." + state for state in ("on", "off", "stale", "unknown", "app_closed",
                                                               "no_answer"))
        names.update("compat.state." + state for state in STATES)
        names.update("compat.source." + source for source in ("bundled", "cache", "none"))
        names.update("desktop.found." + source for source in ("running", "default_folder", "none"))
        for locale in l10n.available():
            with self.subTest(locale):
                self.assertLessEqual(names, set(l10n.catalog(locale)))

    def test_the_word_is_one_of_six_and_anything_else_is_unknown(self):
        """The window never shows a word it does not know as compatible (J13): the gate's words, and UNKNOWN."""
        body = guiscan.member_body("SettingsForm", "CompatState")
        self.assertEqual(set(re.findall(r'word == "([A-Z_]+)"', body)), set(STATES) - {"UNKNOWN"})
        self.assertIn('return "UNKNOWN";', body)

    def test_a_refresh_waits_for_an_installation_and_says_every_answer(self):
        run = guiscan.member_body("SettingsForm", "RunCompatibilityRefresh")
        self.assertIn('"Local\\\\AntigravityAutoResume.Install"', run)
        self.assertIn('outcome = "busy"', run)
        said = guiscan.member_body("SettingsForm", "CompatibilitySaid")
        for answer in ("refreshed", "refused", "unavailable", "incomplete", "busy"):
            self.assertIn('outcome == "%s"' % answer, said)
        self.assertIn('S("diag.compat_failed"', said)


PROBE = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
[Windows.Forms.Application]::EnableVisualStyles()
[Windows.Forms.Application]::SetCompatibleTextRenderingDefault($false)
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$static = [Reflection.BindingFlags]'Static,NonPublic,Public'
$instance = [Reflection.BindingFlags]'Instance,NonPublic,Public'
$form = $assembly.GetType('AntigravityAutoResume.SettingsForm', $true)
$parse = $assembly.GetType('AntigravityAutoResume.Json', $true).GetMethod('Parse', $static)
$utf8 = New-Object Text.UTF8Encoding $false
$work = [string]$env:CAR_WORK
function Read-Json([string]$name) { return $parse.Invoke($null, [object[]]@([IO.File]::ReadAllText((Join-Path $work $name), $utf8))) }
function Get-Field($target, [string]$name) { return $form.GetField($name, $instance).GetValue($target) }
function Set-Field($target, [string]$name, $value) { $form.GetField($name, $instance).SetValue($target, $value) }
function Invoke-Window($target, [string]$name, [object[]]$arguments) {
    $m = @($form.GetMethods($instance) | Where-Object { $_.Name -eq $name -and $_.GetParameters().Count -eq $arguments.Count })[0]
    return $m.Invoke($target, $arguments)
}
$nowhere = [string](Join-Path $work 'nowhere')
$bridgeType = $assembly.GetType('AntigravityAutoResume.Bridge', $true)
$persistentType = $assembly.GetType('AntigravityAutoResume.PersistentBridge', $true)
$three = @($form.GetConstructors($instance) | Where-Object { $_.GetParameters().Count -eq 3 })[0]
function New-Window($strings) {
    $once = $bridgeType.GetConstructors($instance)[0].Invoke([object[]]@($nowhere))
    $bridge = $persistentType.GetConstructors($instance)[0].Invoke([object[]]@($nowhere, $once))
    $window = $three.Invoke([object[]]@($bridge, $strings, [Drawing.SystemFonts]::MessageBoxFont))
    Set-Field $window 'auditing' $true
    $window.TopLevel = $false
    return $window
}

function Facts($window) {
    return @('compatOverall', 'compatEngine', 'compatWord', 'compatSource', 'compatServer', 'compatData' | ForEach-Object {
        (Get-Field $window $_).Text
    })
}
$window = New-Window (Read-Json 'strings.json')
try {
    Invoke-Window $window 'BuildCompatibility' @() | Out-Null
    $unread = Facts $window
    Set-Field $window 'compatView' (Read-Json 'view.json')
    Invoke-Window $window 'WriteCompatibility' @() | Out-Null
    $current = Facts $window
    $reportedNow = (Get-Field $window 'compatReported').Text
    $legendNow = (Get-Field $window 'compatLegend').Text
    $withCounts = Read-Json 'view.json'
    $withCounts['reported'] = $parse.Invoke($null, [object[]]@('{"state":"reported","reports":3,"worked":2,"failed":1,"neither":1,"both":1}'))
    Set-Field $window 'compatView' $withCounts
    Invoke-Window $window 'WriteCompatibility' @() | Out-Null
    $reportedCounts = (Get-Field $window 'compatReported').Text
    $legendCounts = (Get-Field $window 'compatLegend').Text
    $withCounts['agy_found'] = $false
    Invoke-Window $window 'WriteCompatibility' @() | Out-Null
    $legendBoth = (Get-Field $window 'compatLegend').Text
    $relay = @{}
    foreach ($case in @('off running', 'stale running', 'off default_folder', 'stale none', 'on running', 'off')) {
        $seen = Read-Json 'view.json'
        $seen['relay'] = $case.Split(' ')[0]
        if ($case.Contains(' ')) { $seen['version_source'] = $case.Split(' ')[1] }
        else { $seen.Remove('version_source') | Out-Null }
        Set-Field $window 'compatView' $seen
        Invoke-Window $window 'WriteCompatibility' @() | Out-Null
        $relay[$case] = @((Get-Field $window 'compatServer').Text, (Get-Field $window 'compatLegend').Text)
    }
    Set-Field $window 'compatView' $null
    Invoke-Window $window 'WriteCompatibility' @() | Out-Null
    $lost = Facts $window
    $legendLost = (Get-Field $window 'compatLegend').Text
    $odd = Read-Json 'view.json'
    $odd['compatibility'] = 'SOMETHING_NEW'
    $odd['compatibility_data'] = $null
    $odd['version_source'] = 'somewhere_new'
    Set-Field $window 'compatView' $odd
    Invoke-Window $window 'WriteCompatibility' @() | Out-Null
    $strange = Facts $window
    $static = [Reflection.BindingFlags]'Static,NonPublic,Public'
    $line = $form.GetMethod('CompatibilityLine', $static)
    $lines = @{}
    foreach ($case in @('refreshed 3', 'refused rollback', 'unavailable', 'refused roll-back', 'refreshed x',
                        'refreshed 3 more', 'nothing')) {
        $read = $line.Invoke($null, [object[]]@("update: current 0.1.0`r`ncompatibility: " + $case + "`r`n"))
        $lines[$case] = $read
    }
    $said = @{}
    foreach ($case in @('refreshed', 'refused', 'unavailable', 'incomplete', 'busy', 'failed', 'other')) {
        $said[$case] = Invoke-Window $window 'CompatibilitySaid' @($case, '3', 'rollback')
    }
    [IO.File]::WriteAllText((Join-Path $work 'result.json'),
        (@{ unread = $unread; current = $current; lost = $lost; strange = $strange; lines = $lines; said = $said;
            reportedNow = $reportedNow; legendNow = $legendNow; reportedCounts = $reportedCounts; legendCounts = $legendCounts;
            legendBoth = $legendBoth; legendLost = $legendLost; relay = $relay } |
         ConvertTo-Json -Compress), $utf8)
} finally {
    $window.Dispose()
}
"""


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class CompiledCardTests(unittest.TestCase):
    def test_desktop_facts_are_replaced_by_unknown_when_a_read_is_lost(self):
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            exe = work / "AntigravityAutoResumeSettings.exe"
            flags = getattr(subprocess, "CREATE_NO_WINDOW", 0)
            built = subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(exe),
                                    "/reference:System.dll", "/reference:System.Drawing.dll",
                                    "/reference:System.Windows.Forms.dll", *map(str, guiscan.sources())],
                                   capture_output=True, text=True, encoding="utf-8", errors="replace",
                                   timeout=300, creationflags=flags)
            self.assertEqual(built.returncode, 0, built.stdout + built.stderr)
            view = {"home": r"C:\Users\Example User\.gemini\antigravity", "version": "2.38.0",
                    "version_source": "running",
                    "app": "Antigravity", "relay": "on", "relay_reachable": True, "agy_found": True,
                    "compatibility": "COMPATIBLE", "compatibility_data": {"source": "cache", "sequence": 3},
                    "reported": {"state": "none_yet", "reports": 0, "worked": 0, "failed": 0, "neither": 0, "both": 0}}
            words = l10n.catalog("en")
            for name, payload in (("strings", {"ok": True, "language": "en", "strings": words}), ("view", view)):
                (work / (name + ".json")).write_text(json.dumps(payload), encoding="utf-8")
            script = work / "probe.ps1"
            script.write_text(PROBE, encoding="utf-8")
            env = dict(os.environ, CAR_EXE=str(exe), CAR_WORK=str(work))
            run = subprocess.run([str(POWERSHELL), "-STA", "-NoProfile", "-NonInteractive", "-ExecutionPolicy",
                                  "Bypass", "-File", str(script)], capture_output=True, text=True, encoding="utf-8",
                                 errors="replace", env=env, timeout=120, creationflags=flags)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            shown = json.loads((work / "result.json").read_text(encoding="utf-8"))
        self.assertEqual(shown["lost"], [words["diag.unknown"], words["diag.unknown"], words["compat.state.UNKNOWN"],
                                         words["diag.unknown"], words["desktop.relay.unknown"], words["diag.unknown"]])
        self.assertEqual(shown["unread"], shown["lost"])
        self.assertIn(view["home"], shown["current"][0])
        in_force = words["compat.source_sequence"].replace("{source}", words["compat.source.cache"]).replace(
            "{sequence}", "3")
        # The version, and where it was read: here the running app's executable (compat/probes.py find_desktop).
        version = words["desktop.version_from"].replace("{version}", "2.38.0")
        self.assertEqual(shown["current"][1:], [version.replace("{source}", words["desktop.found.running"]),
                                                words["compat.state.COMPATIBLE"], in_force,
                                                words["desktop.relay.on"], words["check.found"]])
        # Where the relay is not on, whether the app is closed or runs without the plugin answering (the live check of
        # 0.1.0: with the plugin off the Dashboard said only that a heartbeat was old), and then what to do about it.
        missing = words["desktop.relay_missing"]
        self.assertEqual({case: tuple(said) for case, said in shown["relay"].items()}, {
            "off running": (words["desktop.relay.no_answer"], missing),
            "stale running": (words["desktop.relay.no_answer"], missing),
            "off default_folder": (words["desktop.relay.app_closed"], ""),
            "stale none": (words["desktop.relay.app_closed"], ""),
            "on running": (words["desktop.relay.on"], ""),
            "off": (words["desktop.relay.off"], "")})
        # A word this window does not know is unknown, never compatible (J13); no data said is "-".
        self.assertEqual(shown["strange"][2:4], [words["compat.state.UNKNOWN"], "-"])
        # And a source it does not know is none.
        self.assertEqual(shown["strange"][1], version.replace("{source}", words["desktop.found.none"]))
        # The update check's `compatibility:` line, as the refresh's own words or nothing.
        self.assertEqual(shown["lines"], {"refreshed 3": "refreshed 3", "refused rollback": "refused rollback",
                                          "unavailable": "unavailable", "refused roll-back": None,
                                          "refreshed x": None, "refreshed 3 more": None, "nothing": None})
        said = shown["said"]
        self.assertEqual(said["refreshed"], words["diag.compat_refreshed"].replace("{sequence}", "3"))
        self.assertEqual(said["refused"], words["diag.compat_refused"].replace("{code}", "rollback")
                         .replace("{reason}", words["compat.refused.rollback"]))
        for answer in ("unavailable", "incomplete", "busy", "failed"):
            self.assertEqual(said[answer], words["diag.compat_" + answer])
        self.assertEqual(said["other"], words["diag.compat_failed"])
        self.assertEqual(shown["reportedNow"], words["compat.reported.none_yet"])
        self.assertEqual(shown["legendNow"], "")
        expected_counts = (words["compat.reported.counts"].replace("{worked}", "2").replace("{failed}", "1")
                           .replace("{neither}", "1") + " · " + words["compat.reported.both"].replace("{both}", "1"))
        self.assertEqual(shown["reportedCounts"], expected_counts)
        self.assertEqual(shown["legendCounts"], words["compat.reported.meaning"])
        # Without `agy`, what is not continued - said only where it is known to be missing.
        self.assertEqual(shown["legendBoth"].splitlines(), [words["desktop.agy_missing"], words["compat.reported.meaning"]])
        self.assertEqual(shown["legendLost"], "")
