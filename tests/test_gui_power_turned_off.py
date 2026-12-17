r"""While ANTIGRAVITY_AR_NO_POWER_ACTION is set for this program it offers no power action and takes none.

The Windows half (win/powerdown.py) answers each action with the reason `no_power_action`, so the control layer offers and
arms nothing, the watcher's check before a countdown finds the action unavailable, and `act` refuses whatever was asked of it
- with no Windows call made. The window half holds that the Dashboard's power card says so in one line, as it says an account
without the privilege once for all three (gui/SettingsPower.cs, ShowPower), in every language the product ships; it compiles
the real window, never shown and asking no bridge (it is audited), and drives the card in English and in Korean.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import sys
import tempfile
import unittest
from unittest.mock import patch

import guiscan
import test_power_action_watcher as watching
from antigravity_auto_resume import l10n, poweraction, settings
from antigravity_auto_resume.win import powerdown
from test_gui_v0611_access import CSC, POWERSHELL, compile_window, reply, run_probe

ROOT = Path(__file__).resolve().parents[1]
KEY = "power.unavailable.no_power_action"
REASON = "no_power_action"
ENGLISH = ("Nothing is offered: ANTIGRAVITY_AR_NO_POWER_ACTION is set for this program, so it never puts this PC to sleep or shuts it "
           "down.")


def show_power() -> str:
    whole = guiscan.whole()
    found = re.search(r"(?m)^[ \t]*private void ShowPower\(", whole)
    if found is None:
        raise guiscan.ScanError("SettingsForm has no ShowPower")
    return guiscan._block(whole, found.start())


class SourceTests(unittest.TestCase):
    def test_the_reason_is_said_once_for_all_three_as_no_privilege_is(self):
        shown = show_power()
        self.assertIn('else if (reason == "%s") turnedOff = true;' % REASON, shown)
        self.assertIn("if (privilege || turnedOff) offered.Clear();", shown)
        self.assertRegex(shown, r'turnedOff\s*\?\s*S\("%s",\s*"%s"\)' % (re.escape(KEY), re.escape(ENGLISH)))

    def test_nothing_can_be_turned_on_or_picked_while_it_is_set(self):
        shown = show_power()
        self.assertIn("&& !privilege && !turnedOff;", shown)
        self.assertIn("(!privilege && !turnedOff && powerAction.Items.Count > 0)", shown)


class WordsTests(unittest.TestCase):
    def test_every_catalog_has_the_line_in_its_own_words(self):
        english = l10n._read(l10n.DEFAULT)
        self.assertEqual(english[KEY], ENGLISH)
        keys = list(english)
        self.assertEqual(keys.index(KEY), keys.index("power.unavailable.privilege") + 1, "right after the privilege line")
        for locale in l10n.LOCALES:
            with self.subTest(locale):
                said = l10n._read(locale)[KEY]
                self.assertIn("ANTIGRAVITY_AR_NO_POWER_ACTION", said)
                if locale != l10n.DEFAULT:
                    self.assertNotEqual(said, ENGLISH, "English left in another language")
                    self.assertNotEqual(said, l10n._read(locale)["power.unavailable.privilege"])


class WindowsTests(unittest.TestCase):
    """The Windows half: nothing here asks Windows anything, so nothing here can act on this PC."""

    def setUp(self):
        asking = patch.object(powerdown, "_load", side_effect=OSError("Windows was asked"))
        self.asked = asking.start()
        self.addCleanup(asking.stop)

    def test_every_action_is_unavailable_while_it_is_set_to_anything(self):
        for value in ("1", "0"):
            with self.subTest(value), patch.dict(os.environ, {powerdown.NO_POWER_ACTION: value}):
                for action in poweraction.ACTIONS:
                    self.assertEqual(powerdown.available(action), (False, REASON))
                self.assertEqual(powerdown.available("restart"), (False, None), "a word that is no action is no offer either")
        self.asked.assert_not_called()

    def test_nothing_is_done_while_it_is_set(self):
        # The guard of every test run is taken away, so what refuses here is the variable.
        kept = {name: module for name, module in sys.modules.items() if name != "unittest"}
        with patch.dict(os.environ, {powerdown.NO_POWER_ACTION: "1"}), patch.object(powerdown, "sys") as without:
            without.modules = kept
            for action in poweraction.ACTIONS:
                self.assertFalse(powerdown.act(action))
        self.asked.assert_not_called()

    def test_its_word_is_one_the_control_layer_passes_on(self):
        self.assertEqual(powerdown.NO_POWER_ACTION, "ANTIGRAVITY_AR_NO_POWER_ACTION")
        self.assertIn(REASON, poweraction.UNAVAILABLE)


class WatcherTests(watching.WatcherCase):
    """The watcher's side, with a stand-in for Windows that answers what powerdown answers with the variable set."""

    def test_an_armed_action_ends_as_unavailable_and_no_countdown_starts(self):
        self.ready()
        self.port.available = powerdown.available
        with patch.dict(os.environ, {powerdown.NO_POWER_ACTION: "1"}), \
             patch.object(powerdown, "holds_shutdown_privilege", side_effect=AssertionError("Windows was asked")):
            self.look()
        self.assertFalse(self.work.counting)
        self.assertEqual(self.grace_notices(), [])
        self.assertEqual(self.stored()["last"]["result"], "unavailable")
        self.assertNotIn("act", self.port.names())

    def test_the_watcher_says_so_once_as_it_starts(self):
        self.work._port = powerdown
        with patch.dict(os.environ):
            os.environ.pop(powerdown.NO_POWER_ACTION, None)
            self.work.say_if_turned_off()
            self.assertEqual(self.lines, [])
            os.environ[powerdown.NO_POWER_ACTION] = ""
            self.work.say_if_turned_off()
        self.assertEqual(len(self.lines), 1)
        self.assertIn("power action turned off: ANTIGRAVITY_AR_NO_POWER_ACTION is set", self.lines[0])
        loop = (ROOT / "src" / "antigravity_auto_resume" / "runtime" / "loop.py").read_text(encoding="utf-8")
        self.assertEqual(loop.count("made.say_if_turned_off()"), 1)
        self.assertLess(loop.index('"watcher started (pid'), loop.index("else self._new_afterwork()"))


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
$CH = $assembly.GetType('AntigravityAutoResume.Choice', $true)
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
[string]$nowhere = Join-Path $env:CAR_WORK 'nowhere'
$make = $F.GetConstructor($flags, $null, [type[]]@($PB, [Collections.Generic.Dictionary[string,object]], [Drawing.Font]), $null)
$out = @{}
foreach ($locale in @('en', 'ko')) {
  # A window whose bridge does not exist, never shown (not a top-level window) and audited, so it asks nothing.
  $bridge = $BT.GetConstructor($flags, $null, [type[]]@([string]), $null).Invoke([object[]]@($nowhere))
  $persistent = $PB.GetConstructor($flags, $null, [type[]]@([string], $BT), $null).Invoke([object[]]@($nowhere, $bridge))
  $script:form = $make.Invoke([object[]]@($persistent.PSObject.BaseObject, (Parse (Read ('strings-' + $locale + '.json'))), [Drawing.SystemFonts]::MessageBoxFont))
  $F.GetField('auditing', $flags).SetValue($script:form, $true)
  $script:form.TopLevel = $false
  $script:form.ClientSize = New-Object Drawing.Size 1000, 664
  Call 'BuildEditors' @((Parse (Read 'schema.json')), (Parse (Read 'settings.json'))) | Out-Null
  $script:form.PerformLayout()
  $out[$locale] = @{}
  foreach ($case in (ConvertFrom-Json (Read 'options.json'))) {
    Call 'ApplyPowerOptions' @((Parse ($case.options | ConvertTo-Json -Depth 8 -Compress))) | Out-Null
    $s = Field 'powerSwitch'
    $out[$locale][$case.case] = @{ enabled = $s.Enabled; on = $s.Checked
      then = @((Field 'powerAction').Items | ForEach-Object { $CH.GetField('Value', $flags).GetValue($_) })
      rows = (Field 'powerAfter').Enabled; picks = (Field 'powerAction').Enabled
      unavailable = (Field 'powerUnavailable').Text; shown = (Field 'powerUnavailable').Visible
      card = (Field 'powerCard').Enabled }
  }
  $script:form.Dispose()
}
[IO.File]::WriteAllText((Join-Path $env:CAR_WORK 'result.json'), ($out | ConvertTo-Json -Depth 6 -Compress), $utf8)
"""


def options(reasons: list) -> dict:
    """The core's `power-action` answer with nothing armed and each action's reason (None: offered)."""
    return {"view": {"armed": None, "shown": None, "last": None},
            "actions": [{"value": value, "available": reason is None, "reason": reason}
                        for value, reason in zip(("sleep", "hibernate", "shut_down"), reasons)],
            "managed": False, "upgrade_pending": False}


CASES = {
    "turned off": options([REASON, REASON, REASON]),
    # Never both from one core; if a core said so, the variable is what is said.
    "turned off and no privilege": options([REASON, "no_privilege", REASON]),
    "no privilege": options(["no_privilege"] * 3),
    "every action offered": options([None, None, None]),
}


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
        (work / "options.json").write_text(json.dumps([{"case": case, "options": answer}
                                                       for case, answer in CASES.items()]), encoding="utf-8")
        cls.answer = run_probe(PROBE, work, 600, CAR_EXE=str(exe))

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def test_it_is_offered_nothing_and_told_why_once_in_each_language(self):
        for locale in ("en", "ko"):
            for case in ("turned off", "turned off and no privilege"):
                with self.subTest(locale=locale, case=case):
                    state = self.answer[locale][case]
                    self.assertEqual(state["then"], [])
                    self.assertEqual(state["unavailable"], l10n._read(locale)[KEY])
                    self.assertFalse(state["enabled"])
                    self.assertFalse(state["on"])
                    self.assertFalse(state["rows"])
                    self.assertFalse(state["picks"])
                    self.assertTrue(state["card"], "the card is not an administrator's: only its rows are greyed")

    def test_the_other_answers_are_said_as_before(self):
        for locale in ("en", "ko"):
            with self.subTest(locale):
                words = l10n._read(locale)
                self.assertEqual(self.answer[locale]["no privilege"]["unavailable"], words["power.unavailable.privilege"])
                offered = self.answer[locale]["every action offered"]
                self.assertEqual(offered["then"], ["sleep", "hibernate", "shut_down"])
                self.assertEqual(offered["unavailable"], "")
                self.assertTrue(offered["enabled"])


if __name__ == "__main__":
    unittest.main()
