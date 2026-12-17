r"""The power card in Settings has a View logs... button that opens the Log dialog already searched for its lines.

The words half holds what the button searches for (gui/SettingsPower.cs, PowerLogWords) against the lines logbook.py
writes: every power_* line carries "power action" but the countdown's start and the unreadable file's, so the search finds
the power action's own lines and nothing is missed unawares. The built half compiles the real window, never shown and asking
no bridge (it is audited), presses the card's button - which notes what it asked for and opens nothing - and builds the Log
dialog with words given and without.
"""
from __future__ import annotations

import json
from pathlib import Path
import re
import tempfile
import unittest

import guiscan
from antigravity_auto_resume import l10n, settings
from test_gui_v0611_access import CSC, POWERSHELL, compile_window, reply, run_probe

ROOT = Path(__file__).resolve().parents[1]
KEY = "logs.view"
ENGLISH = "View logs..."
WORDS = "power action"
# The power action's lines that name it otherwise: the countdown's start ("every usage-limit recovery has ended; ...") and
# a power-action.json that cannot be read - the countdown's end and every other line say "power action".
NOT_SAYING_IT = {"power_countdown", "power_file_invalid"}


def power_lines() -> dict:
    text = (ROOT / "src" / "antigravity_auto_resume" / "logbook.py").read_text(encoding="utf-8")
    return {name: line for name, line in re.findall(r'\("(power_[a-z_]+)", None\): "([^"]*)"', text)}


class SourceTests(unittest.TestCase):
    def test_the_power_card_has_the_button_under_how_it_last_ended(self):
        body = guiscan.member_body("SettingsForm", "BuildPower")
        self.assertIn("powerLogs = LogsButton(PowerLogWords, title);", body)
        self.assertLess(body.index("powerCard.Controls.Add(powerLast);"), body.index("powerCard.Controls.Add(powerLogs);"))
        self.assertLess(body.index("powerCard.Controls.Add(powerLogs);"), body.index('S("power.help"'))
        whole = guiscan.whole()
        self.assertIn('internal const string PowerLogWords = "%s";' % WORDS, whole)

    def test_the_dialog_takes_the_words_once(self):
        body = guiscan.member_body("SettingsForm", "BuildLogs")
        self.assertIn("string prefill = logsPrefill;", body)
        self.assertIn("logsPrefill = null;", body)
        self.assertIn("if (!string.IsNullOrEmpty(prefill)) query.Box.Text = prefill;", body)
        # Searched at once: the first look reads the box the words are in.
        self.assertIn('Json.Escape(query.Box.Text ?? "")', body)
        self.assertIn("dialog.Shown += delegate { look(false);", body)


class LogWordsTests(unittest.TestCase):
    def test_every_power_line_but_two_carries_the_words(self):
        lines = power_lines()
        self.assertGreaterEqual(len(lines), 9)
        self.assertTrue(NOT_SAYING_IT <= set(lines))
        for code, line in lines.items():
            with self.subTest(code):
                if code in NOT_SAYING_IT:
                    self.assertNotIn(WORDS, line.casefold())
                else:
                    self.assertIn(WORDS, line.casefold())


class WordsTests(unittest.TestCase):
    def test_every_catalog_has_the_button_in_its_own_words(self):
        english = l10n._read(l10n.DEFAULT)
        self.assertEqual(english[KEY], ENGLISH)
        keys = list(english)
        self.assertEqual(keys.index(KEY), keys.index("logs.note") + 1, "right after the Log dialog's note")
        for locale in l10n.LOCALES:
            with self.subTest(locale):
                said = l10n._read(locale)[KEY]
                self.assertTrue(said.endswith("..."), "it opens a dialog")
                if locale != l10n.DEFAULT:
                    self.assertNotEqual(said, ENGLISH, "English left in another language")
                    self.assertNotEqual(said, l10n._read(locale)["logs.title"])


PROBE = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
[Windows.Forms.Application]::SetUnhandledExceptionMode('ThrowException')
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$flags = [Reflection.BindingFlags]'Instance,Static,NonPublic,Public'
$F = $assembly.GetType('AntigravityAutoResume.SettingsForm', $true)
$PB = $assembly.GetType('AntigravityAutoResume.PersistentBridge', $true)
$BT = $assembly.GetType('AntigravityAutoResume.Bridge', $true)
$J = $assembly.GetType('AntigravityAutoResume.Json', $true)
$utf8 = New-Object Text.UTF8Encoding $false
function Read($name) { return [IO.File]::ReadAllText((Join-Path $env:CAR_WORK $name), $utf8) }
function Parse([string]$text) { return ,$J.GetMethod('Parse', $flags).Invoke($null, [object[]]@($text)) }
function Call($name, $arguments) {
  $given = New-Object 'object[]' $arguments.Count
  for ($i = 0; $i -lt $arguments.Count; $i++) {
    $value = $arguments[$i]
    if ($null -ne $value -and $value -is [psobject]) { $value = $value.PSObject.BaseObject }
    $given[$i] = $value
  }
  return $F.GetMethod($name, $flags).Invoke($script:form, $given)
}
function Field($name) { return $F.GetField($name, $flags).GetValue($script:form) }
function SetField($name, $value) { $F.GetField($name, $flags).SetValue($script:form, $value) }
# SoftTextArea's Box is internal: read through reflection.
function Query() { $area = Field 'logsQuery'; return $area.GetType().GetField('Box', $flags).GetValue($area).Text }
$onClick = [Windows.Forms.Control].GetMethod('OnClick', $flags)
[string]$nowhere = Join-Path $env:CAR_WORK 'nowhere'
$make = $F.GetConstructor($flags, $null, [type[]]@($PB, [Collections.Generic.Dictionary[string,object]], [Drawing.Font]), $null)
$out = @{}
foreach ($locale in @('en', 'ko')) {
  # A window whose bridge does not exist, never shown (not a top-level window) and audited, so it asks nothing.
  $bridge = $BT.GetConstructor($flags, $null, [type[]]@([string]), $null).Invoke([object[]]@($nowhere))
  $persistent = $PB.GetConstructor($flags, $null, [type[]]@([string], $BT), $null).Invoke([object[]]@($nowhere, $bridge))
  $script:form = $make.Invoke([object[]]@($persistent.PSObject.BaseObject, (Parse (Read ('strings-' + $locale + '.json'))), [Drawing.SystemFonts]::MessageBoxFont))
  SetField 'auditing' $true
  $script:form.TopLevel = $false
  $script:form.ClientSize = New-Object Drawing.Size 1000, 664
  Call 'BuildEditors' @((Parse (Read 'schema.json')), (Parse (Read 'settings.json'))) | Out-Null
  $script:form.PerformLayout()
  $button = Field 'powerLogs'
  $seen = @{ text = $button.Text; description = $button.AccessibleDescription
             inCard = [object]::ReferenceEquals($button.Parent, (Field 'powerCard')); before = (Field 'logsAskedFor') }
  $onClick.Invoke($button, [object[]]@([EventArgs]::Empty)) | Out-Null
  $seen.asked = Field 'logsAskedFor'
  $seen.leftForTheDialog = Field 'logsPrefill'
  # The dialog as View logs... opens it, and as Search the log... does.
  SetField 'logsPrefill' 'power action'
  $dialog = Call 'BuildLogs' @()
  $seen.filled = Query
  $seen.takenOnce = Field 'logsPrefill'
  $dialog.Dispose()
  $dialog = Call 'BuildLogs' @()
  $seen.plain = Query
  $dialog.Dispose()
  $out[$locale] = $seen
  $script:form.Dispose()
}
[IO.File]::WriteAllText((Join-Path $env:CAR_WORK 'result.json'), ($out | ConvertTo-Json -Depth 6 -Compress), $utf8)
"""


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class BuiltCardTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        work = Path(cls.folder.name)
        exe = compile_window(work)
        (work / "schema.json").write_text(json.dumps(settings.describe(), ensure_ascii=False), encoding="utf-8")
        (work / "settings.json").write_text(json.dumps(settings.defaults(), ensure_ascii=False), encoding="utf-8")
        for locale in ("en", "ko"):
            (work / ("strings-%s.json" % locale)).write_text(json.dumps(reply(locale), ensure_ascii=False),
                                                             encoding="utf-8")
        cls.answer = run_probe(PROBE, work, 600, CAR_EXE=str(exe))

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def test_the_power_card_says_it_in_each_language_and_names_its_card(self):
        for locale in ("en", "ko"):
            with self.subTest(locale):
                seen = self.answer[locale]
                words = l10n._read(locale)
                self.assertEqual(seen["text"], words[KEY])
                self.assertEqual(seen["description"], words["power.title"])
                self.assertTrue(seen["inCard"])

    def test_pressing_it_asks_for_the_power_actions_lines(self):
        for locale in ("en", "ko"):
            with self.subTest(locale):
                seen = self.answer[locale]
                self.assertIsNone(seen["before"])
                self.assertEqual(seen["asked"], WORDS, "the same words in every language: the log is English")
                self.assertIsNone(seen["leftForTheDialog"], "an audited window opens no dialog, so leaves nothing for one")

    def test_the_log_dialog_starts_with_the_words_once(self):
        for locale in ("en", "ko"):
            with self.subTest(locale):
                seen = self.answer[locale]
                self.assertEqual(seen["filled"], WORDS)
                self.assertIsNone(seen["takenOnce"])
                self.assertEqual(seen["plain"], "", "Search the log... opens it empty, as ever")


if __name__ == "__main__":
    unittest.main()
