"""The setup window's Welcome page: each point's number disc centred on its whole block (taken from Codex Auto Resume's
v0.6.27 line: the maintainer, during a live check of 2026-12-10, found that the numbers here would be better centred).

Each of the page's three points is a title in the name's weight and a line under it, in the column past a numbered disc
at the card's leading edge (gui/InstallerWindow.cs Point). The disc stood level with the title's line; it now stands in
the middle of the block - the title's top to the bottom of the line under it, however many lines each wraps to - and
nothing else moves. Held here on the window built and never shown (the probe pattern of
tests/test_installer_page_fill.py), left to right and right to left, at Windows' usual text size and at larger ones where
the line under a title wraps.
"""
from __future__ import annotations

import json
from pathlib import Path
import shutil
import tempfile
import unittest

from antigravity_auto_resume import l10n
from test_installer_window import CSC, POWERSHELL, _build, _powershell

RIGHT_TO_LEFT = ("ar", "he", "fa")

PROBE = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
Add-Type -AssemblyName System.Windows.Forms
[System.Windows.Forms.Application]::SetUnhandledExceptionMode('ThrowException')
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$any = [Reflection.BindingFlags]'Static,Instance,NonPublic,Public'
function T($name) { $assembly.GetType('AntigravityAutoResume.' + $name, $true) }
$FlowType = T 'InstallerFlow'
$WindowType = T 'InstallerWindow'
$WordsType = T 'InstallerWords'
$FormType = T 'SettingsForm'
$GetState = [System.Windows.Forms.Control].GetMethod('GetState', [Reflection.BindingFlags]'NonPublic,Instance')
function Own($control) { [bool]$GetState.Invoke($control, [object[]]@(2)) }
function Of($object, $name) { $object.GetType().GetProperty($name, $any).GetValue($object, $null) }
function CallOn($object, $name, $arguments) { $object.GetType().GetMethod($name, $any).Invoke($object, [object[]]$arguments) }
function Box($c) { @($c.Left, $c.Top, $c.Width, $c.Height) }
$parse = $FlowType.GetMethod('ParseObject', $any)
function WordsOf($locale) {
    $path = Join-Path $env:CAR_LOCALES ($locale + '.json')
    $WordsType.GetConstructors($any)[0].Invoke([object[]]@($parse.Invoke($null, [object[]]@([IO.File]::ReadAllText($path, [Text.Encoding]::UTF8))), $locale))
}
$out = @{}
foreach ($case in (ConvertFrom-Json $env:CAR_CASES)) {
    $locale = [string]$case[0]; $display = [double]$case[1]; $text = [double]$case[2]
    $FormType.GetMethod('StandIn', $any).Invoke($null, [object[]]@($display, $text)) | Out-Null
    $WindowType.GetField('WorkHeightStandIn', $any).SetValue($null, 5000)
    $box = [System.Drawing.SystemFonts]::MessageBoxFont
    $system = [double]$FormType.GetField('SystemScale', $any).GetValue($null)
    $font = New-Object System.Drawing.Font($box.FontFamily, [single]($box.SizeInPoints * $text * $display / $system), $box.Style, [System.Drawing.GraphicsUnit]::Point)
    $words = WordsOf $locale
    $flow = $FlowType.GetConstructors($any)[0].Invoke([object[]]@('install', 'C:\Users\ExampleUser\.antigravity-auto-resume', 'standard', $null, '9.9.9'))
    $FlowType.GetField('From', $any).SetValue($flow, '')
    $script:spoken = $words
    $speaker = [System.Management.Automation.LanguagePrimitives]::ConvertTo([scriptblock]{ param($language) $script:spoken }, (T 'InstallerWindow+Speaker'))
    $window = $WindowType.GetConstructors($any)[0].Invoke([object[]]@($flow, $words, $speaker, $null, $null, $font.PSObject.BaseObject))
    CallOn $window 'ShowPage' @('welcome') | Out-Null
    $window.PerformLayout()
    $sheet = Of $window 'Body'
    $card = $sheet.Parent
    $width = $card.Width - $card.Padding.Horizontal
    CallOn $window 'Arrange' @($width) | Out-Null
    $rows = @()
    foreach ($c in @(CallOn $window 'ShownRows' @())) {
        $line = $c.GetPreferredSize((New-Object System.Drawing.Size(100000, 0)))
        $rows += ,@{ text = [string]$c.Text; box = (Box $c); line = [int]$line.Height }
    }
    $marks = @()
    foreach ($c in $sheet.Controls) {
        if ($c.GetType().Name -ceq 'StepMark' -and (Own $c)) { $marks += ,@{ kind = [string](Of $c 'Kind'); box = (Box $c) } }
    }
    $out[('{0}/{1:F2}/{2:F2}' -f $locale, $display, $text)] = @{ width = $width; rows = $rows; marks = $marks }
    $window.Dispose()
}
$FormType.GetMethod('StandIn', $any).Invoke($null, [object[]]@([double]$FormType.GetField('SystemScale', $any).GetValue($null), 1.0)) | Out-Null
$WindowType.GetField('WorkHeightStandIn', $any).SetValue($null, 0)
[IO.File]::WriteAllText($env:CAR_RESULT, ($out | ConvertTo-Json -Depth 8 -Compress), (New-Object Text.UTF8Encoding $false))
"""

# Left to right and right to left, at Windows' usual text size and scaling (the pinned stills' 150% among them) and at
# larger text sizes, where the line under a title wraps to a second line.
CASES = [["en", 1.0, 1.0], ["en", 1.5, 1.0], ["ko", 1.0, 1.0], ["de", 1.0, 2.25], ["ar", 1.0, 1.0], ["he", 1.0, 1.5],
         ["fa", 1.75, 1.0], ["ja", 2.0, 1.0]]
POINTS = (("installer.welcome.notices", "installer.welcome.notices_help"),
          ("installer.welcome.resumes", "installer.welcome.resumes_help"),
          ("installer.welcome.message", "installer.welcome.message_help"))


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class WelcomeDiscTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.work = Path(tempfile.mkdtemp(prefix="welcome-disc-"))
        exe = _build(cls.work)
        result = cls.work / "result.json"
        cls.probe = _powershell(PROBE, cls.work, 600, CAR_EXE=str(exe), CAR_CASES=json.dumps(CASES),
                                CAR_LOCALES=str(l10n.DIRECTORY), CAR_RESULT=str(result))
        cls.answer = (json.loads(result.read_text(encoding="utf-8-sig"))
                      if cls.probe.returncode == 0 and result.is_file() else {})

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.work, ignore_errors=True)

    def setUp(self):
        if not self.answer:
            self.fail("the probe did not run: " + (self.probe.stderr or self.probe.stdout)[-3000:])

    def blocks(self, case):
        """Each point's disc, title row and help row, in the page's order."""
        snap = self.answer["%s/%.2f/%.2f" % tuple(case)]
        words = l10n.catalog(case[0])
        texts = [row["text"] for row in snap["rows"]]
        discs = sorted((mark for mark in snap["marks"] if mark["kind"] == "Number"), key=lambda mark: mark["box"][1])
        self.assertEqual(len(discs), 3, "a numbered disc beside each point")
        return snap, [(disc, snap["rows"][texts.index(words[title])], snap["rows"][texts.index(words[help_])])
                      for disc, (title, help_) in zip(discs, POINTS)]

    def test_each_disc_is_centred_on_its_title_and_the_line_under_it(self):
        for case in CASES:
            with self.subTest(case=case):
                _, blocks = self.blocks(case)
                for disc, title, help_ in blocks:
                    top = title["box"][1]
                    bottom = help_["box"][1] + help_["box"][3]
                    x, y, w, h = disc["box"]
                    self.assertLessEqual(abs((y + h / 2) - (top + bottom) / 2), 1,
                                         "disc %s, block %d-%d (%s)" % (disc["box"], top, bottom, title["text"][:30]))

    def test_the_disc_stays_at_the_leading_edge_and_the_words_in_its_column(self):
        for case in CASES:
            with self.subTest(case=case):
                snap, blocks = self.blocks(case)
                for disc, title, help_ in blocks:
                    x, y, w, h = disc["box"]
                    if case[0] in RIGHT_TO_LEFT:
                        self.assertEqual(x + w, snap["width"], "on the right, mirrored")
                        self.assertLess(title["box"][0] + title["box"][2], x)
                    else:
                        self.assertEqual(x, 0, "on the left")
                        self.assertGreater(title["box"][0], x + w)
                    self.assertEqual(title["box"][0], help_["box"][0], "a title and its line share the column")

    def test_the_cases_include_a_line_that_wraps(self):
        """The block is the real one: somewhere a point's line wraps to a second line, left to right and right to left."""
        wrapped = set()
        for case in CASES:
            _, blocks = self.blocks(case)
            if any(help_["box"][3] > 1.5 * help_["line"] for _, _, help_ in blocks):
                wrapped.add(case[0] in RIGHT_TO_LEFT)
        self.assertEqual(wrapped, {False, True})


if __name__ == "__main__":
    unittest.main()
