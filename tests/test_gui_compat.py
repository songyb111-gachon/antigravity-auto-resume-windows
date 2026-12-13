"""The Desktop facts card on the Dashboard's Diagnostics page."""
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


class DesktopCardTests(unittest.TestCase):
    def test_the_card_reads_local_facts_and_does_not_refresh_a_registry(self):
        source = (guiscan.sources()[0].parent / "DashboardCompat.cs").read_text(encoding="utf-8")
        self.assertIn('bridge.Call("compatibility", null)', source)
        self.assertIn('bridge.Call("plugin-copy", null)', source)
        self.assertNotIn('bridge.CallOnce(', source)
        self.assertNotIn('compat-refresh', source)
        self.assertIn('S("desktop.plugin.missing"', source)
        names = set(re.findall(r'S\("(desktop\.[a-z_.]+)"', source))
        names.remove("desktop.relay.")
        names.update("desktop.relay." + state for state in ("on", "off", "stale", "unknown"))
        for locale in l10n.available():
            self.assertLessEqual(names, set(l10n.catalog(locale)))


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
    return @('compatOverall', 'compatEngine', 'compatServer', 'compatData' | ForEach-Object {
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
    Set-Field $window 'compatView' $null
    Invoke-Window $window 'WriteCompatibility' @() | Out-Null
    [IO.File]::WriteAllText((Join-Path $work 'result.json'),
        (@{ unread = $unread; current = $current; lost = (Facts $window) } | ConvertTo-Json -Compress), $utf8)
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
                    "app": "Antigravity", "relay": "on", "relay_reachable": True, "agy_found": True}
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
        self.assertEqual(shown["lost"], [words["diag.unknown"], words["diag.unknown"],
                                         words["desktop.relay.unknown"], words["diag.unknown"]])
        self.assertEqual(shown["unread"], shown["lost"])
        self.assertIn(view["home"], shown["current"][0])
        self.assertEqual(shown["current"][1:], ["2.38.0", words["desktop.relay.on"], words["check.found"]])
