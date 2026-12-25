"""The setup window says that Antigravity is open, in the person's language, and offers Try again.

An install, an update and a repair stop before they change anything while Antigravity runs this product's relay from the
files they would replace, and an uninstall stops the same way (standard E8: the person is asked to close Antigravity, and
nothing of it is ended). The window said only "It did not finish (exit code 1)": the reason was an English line in the log,
and the way on was to close the window and begin again (the maintainer's own update from v0.1.0, 2026-12-21).

Held here:

* SourceTests - InstallerFlow.HeldLine is the start of the line install.ps1 prints, before its first step that changes
  anything, and of no other line of it; HeldUninstallLine is the blocker's own, not the line a later step prints.
* CatalogTests - both texts are in every catalog, and the sentence names the button by the button's own words.
* FinishPageTests - the setup program's own window, built and never shown (called through reflection): the Finish page
  after each way a run can end, with its boxes and its buttons, in every catalog.
* TryAgainTests - the same window with a handle and a run of its own, never shown: pressed, the same run starts over - its
  page, its steps, its bar - goes on to its end, keeps both runs' lines in the log, and asks nothing a second time.
"""
from __future__ import annotations

import json
from pathlib import Path
import shutil
import tempfile
import unittest

from test_installer_window import CSC, POWERSHELL, _build, _powershell

from antigravity_auto_resume import l10n

ROOT = Path(__file__).resolve().parents[1]
INSTALL = (ROOT / "build" / "install" / "install.ps1").read_text(encoding="utf-8")
FLOW = (ROOT / "gui" / "InstallerFlow.cs").read_text(encoding="utf-8")
WINDOW = (ROOT / "gui" / "InstallerWindow.cs").read_text(encoding="utf-8")
LOCALES = ROOT / "src" / "antigravity_auto_resume" / "locales"
KEY, BUTTON = "installer.done.antigravity_open", "installer.try_again"


def constant(name: str) -> str:
    marker = 'internal const string %s = "' % name
    start = FLOW.index(marker) + len(marker)
    return FLOW[start:FLOW.index('";', start)]


def catalog(locale: str) -> dict:
    return json.loads((LOCALES / ("%s.json" % locale)).read_text(encoding="utf-8"))


def buttons(page: dict) -> list:
    """The page's buttons: PowerShell writes a list of one as the one."""
    return page["buttons"] if isinstance(page["buttons"], list) else [page["buttons"]]


# What install.ps1 prints as it stops.
HELD = ("  [x]  Antigravity is holding the plugin files; the program files were not replaced.\n"
        "       Close Antigravity and run this installer again.")
HELD_UNINSTALL = ("  [x]  Antigravity Auto Resume is still in use here, so nothing was removed:\n"
                  "       Close Antigravity to release the plugin files, then run this uninstaller again.\n"
                  "       Close the program holding the files, then run this uninstaller again.")

COMMON = r"""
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
function Of($object, $name) { $object.GetType().GetProperty($name, $any).GetValue($object, $null) }
function CallOn($object, $name, $arguments) { $object.GetType().GetMethod($name, $any).Invoke($object, [object[]]$arguments) }
function NewFlow($mode, $from) {
    $flow = $FlowType.GetConstructors($any)[0].Invoke([object[]]@([string]$mode, 'C:\Users\ExampleUser\.antigravity-auto-resume',
                                                               'standard', 'standard', '9.9.9'))
    $FlowType.GetField('From', $any).SetValue($flow, [string]$from)
    $flow
}
function TextOf($control) {
    $notice = $control.GetType().GetField('notice', $any)
    if ($notice) { return [string]$notice.GetValue($control) }
    [string]$control.Text
}
function Rows($window) { @(@(CallOn $window 'ShownRows' @()) | ForEach-Object { TextOf $_ }) }
function Buttons($window) { @(@(CallOn $window 'Buttons' @()) | ForEach-Object { [string]$_.Text }) }
$parse = $FlowType.GetMethod('ParseObject', $any)
function WordsOf($path, $language) {
    $WordsType.GetConstructors($any)[0].Invoke([object[]]@(
        $parse.Invoke($null, [object[]]@([IO.File]::ReadAllText($path, [Text.Encoding]::UTF8))), $language))
}
$font = [System.Drawing.SystemFonts]::MessageBoxFont
function Window($flow, $words, $runner) {
    $WindowType.GetConstructors($any)[0].Invoke([object[]]@($flow, $words, $null, $runner, $null, $font))
}
"""

FINISHES = COMMON + r"""
function Finish($mode, $words, $code, $said) {
    $window = Window (NewFlow $mode '9.9.8') $words $null
    $null = CallOn $window 'Finished' @([int]$code, [string]$said)
    @{ rows = (Rows $window); buttons = (Buttons $window) }
}
$said = ConvertFrom-Json $env:CAR_SAID
$out = @{ locale = @{} }
$english = WordsOf (Join-Path $env:CAR_LOCALES 'en.json') 'en'
foreach ($mode in 'install', 'update') {
    $out[$mode] = Finish $mode $english 1 $said.held
    $out[$mode + '_other'] = Finish $mode $english 1 '  [x]  Something did not work.'
    $out[$mode + '_uninstall_line'] = Finish $mode $english 1 $said.held_uninstall
    $out[$mode + '_done'] = Finish $mode $english 0 '  Antigravity Auto Resume'
}
$out.uninstall = Finish 'uninstall' $english 1 $said.held_uninstall
$out.uninstall_other = Finish 'uninstall' $english 1 '       Close Antigravity to release the plugin files, then run setup again'
$out.still_running = Finish 'update' $english $FlowType.GetField('StillRunning', $any).GetValue($null) $said.held
foreach ($path in (Get-ChildItem $env:CAR_LOCALES -Filter *.json)) {
    $language = [IO.Path]::GetFileNameWithoutExtension($path.Name)
    $out.locale[$language] = Finish 'update' (WordsOf $path.FullName $language) 1 $said.held
}
$out | ConvertTo-Json -Depth 8 -Compress
"""

# The run: what it says the first time and the second, and - an update from the Dashboard - the question before it installs.
AGAIN = COMMON + r"""
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Reflection;
public sealed class HeldRun
{
    public object Window;
    public bool Asks;
    public int HeldRuns, Runs;
    public readonly List<string> Answers = new List<string>();
    public int Run(object flow, Action<string> line, Action<double> unpacked)
    {
        Runs++;
        line("run " + Runs);
        line("edition: standard");
        if (Asks) Answers.Add(Window.GetType().GetMethod("Ask", BindingFlags.NonPublic | BindingFlags.Instance)
                                    .Invoke(Window, new object[] { "- What is new." }).ToString());
        line("  Checking the Antigravity plugin");
        if (Runs <= HeldRuns)
        {
            line("  [x]  Antigravity is holding the plugin files; the program files were not replaced.");
            line("       Close Antigravity and run this installer again.");
            return 1;
        }
        line("  Installing program files");
        line("  Checking the installation");
        return 0;
    }
}
'@
$RunnerType = $assembly.GetType('AntigravityAutoResume.InstallerWindow+Runner', $true)
$english = WordsOf (Join-Path $env:CAR_LOCALES 'en.json') 'en'
function Field($object, $name) { $object.GetType().GetField($name, $any).GetValue($object) }
function State($window) {
    @{ page = [string](Of $window 'Page'); running = [bool](Of $window 'Running'); code = [int](Of $window 'Code')
       rows = (Rows $window); buttons = (Buttons $window); steps = @((Field $window 'under') | ForEach-Object { $_ })
       bar = [double](Of (Field $window 'bar') 'Shown') }
}
# The window's own messages, taken until its run has ended: its handle is made, and it is never shown.
function Settle($window, $out) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $notes = 0
    while ((Of $window 'Running') -and $clock.ElapsedMilliseconds -lt 30000) {
        [System.Windows.Forms.Application]::DoEvents()
        if ((Of $window 'Page') -eq 'notes') { $notes++; $null = CallOn $window 'Forward' @() }
        Start-Sleep -Milliseconds 5
    }
    $out.notes += $notes
    State $window
}
function Scenario($mode, $asks, $heldRuns) {
    $run = New-Object HeldRun
    $run.Asks = $asks
    $run.HeldRuns = $heldRuns
    $runner = [Delegate]::CreateDelegate($RunnerType, $run, [HeldRun].GetMethod('Run'))
    $window = Window (NewFlow $mode '9.9.8') $english $runner
    $run.Window = $window
    $null = $window.Handle
    $out = @{ notes = 0; ends = @(); pressed = @() }
    $null = CallOn $window 'Start' @()
    $out.ends += Settle $window $out
    for ($i = 0; $i -lt $heldRuns; $i++) {
        $null = CallOn $window 'Forward' @()
        $out.pressed += State $window
        $out.ends += Settle $window $out
    }
    $out.runs = $run.Runs
    $out.answers = @($run.Answers)
    $out.log = [string](Of $window 'Log')
    $area = Field $window 'logArea'
    $out.box = [string]$area.GetType().GetField('Box', $any).GetValue($area).Text
    $out.shown = [bool]$window.Visible
    $window.Dispose()
    $out
}
@{ install = (Scenario 'install' $false 2); update = (Scenario 'update' $true 1) } | ConvertTo-Json -Depth 8 -Compress
"""


class SourceTests(unittest.TestCase):
    def test_the_line_is_the_one_install_ps1_stops_with_before_it_changes_anything(self):
        line = constant("HeldLine")
        self.assertTrue(line.startswith("[x]  "), "Fail's own mark")
        self.assertIn("Write-Host ('  [x]  ' + $m)", INSTALL)
        text = "Fail '" + line[len("[x]  "):]
        self.assertEqual(INSTALL.count(text), 1)
        at = INSTALL.index(text)
        after = INSTALL[at:at + 300]
        self.assertIn("exit 1", after)
        self.assertLess(at, INSTALL.index("$claimedAside = Restore-InterruptedCopy"), "before the first step that moves a file")
        self.assertTrue(HELD.strip().startswith(line))
        self.assertIn(HELD.splitlines()[1].strip(), after, "what this test says it prints is what it prints")

    def test_the_uninstalls_line_is_its_blockers_own_and_no_later_steps(self):
        line = constant("HeldUninstallLine")
        self.assertEqual(INSTALL.count("$blockers += '" + line), 1)
        self.assertEqual(INSTALL.count(line), 1)
        for path in ROOT.glob("**/plugin_setup.py"):
            if "scratch" in path.parts or "reference" in path.parts:
                continue
            with self.subTest(path=path.name):
                self.assertNotIn(line, path.read_text(encoding="utf-8"), "said once work is done")

    def test_the_windows_words_are_the_english_catalogs(self):
        english = catalog("en")
        for key in (KEY, BUTTON):
            self.assertIn('Say("%s", "%s")' % (key, english[key]), WINDOW)


class CatalogTests(unittest.TestCase):
    def test_every_catalog_says_both_and_names_the_button_by_its_own_words(self):
        english = catalog("en")
        for locale in l10n.LOCALES:
            with self.subTest(locale=locale):
                own = catalog(locale)
                self.assertIn(own[BUTTON], own[KEY], "the button the sentence names is the one on the page")
                self.assertEqual(own[KEY].count("Antigravity"), 2)
                self.assertNotIn("Antigravity Auto Resume", own[KEY])
                if locale != "en":
                    self.assertNotEqual(own[KEY], english[KEY])
                    self.assertNotEqual(own[BUTTON], english[BUTTON])


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class FinishPageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.work = Path(tempfile.mkdtemp(prefix="installer-antigravity-open-"))
        cls.addClassCleanup(shutil.rmtree, cls.work, ignore_errors=True)
        exe = _build(cls.work)
        said = {"held": HELD, "held_uninstall": HELD_UNINSTALL}
        cls.result = _powershell(FINISHES, cls.work, 600, CAR_EXE=str(exe), CAR_SAID=json.dumps(said), CAR_LOCALES=str(LOCALES))
        cls.answer = json.loads(cls.result.stdout) if cls.result.returncode == 0 and cls.result.stdout.strip() else {}

    def setUp(self):
        if not self.answer:
            self.fail("the probe did not run: " + (self.result.stderr or self.result.stdout)[-3000:])
        self.sentence = catalog("en")[KEY]

    def test_a_run_antigravity_stopped_says_so_and_offers_try_again(self):
        for mode in ("install", "update", "uninstall"):
            with self.subTest(mode=mode):
                page = self.answer[mode]
                self.assertIn(self.sentence, page["rows"])
                self.assertEqual(buttons(page), ["Try again", "Close"])
                self.assertEqual(page["rows"][0], "It did not finish (exit code 1).", "the code is still said")

    def test_no_other_end_offers_it(self):
        for name in ("install_other", "update_other", "install_uninstall_line", "update_uninstall_line", "uninstall_other",
                     "install_done", "update_done", "still_running"):
            with self.subTest(name):
                page = self.answer[name]
                self.assertNotIn(self.sentence, page["rows"])
                self.assertEqual(buttons(page), ["Open the Dashboard" if name == "update_done" else "Finish"])

    def test_every_language_says_it_with_its_own_button(self):
        self.assertEqual(sorted(self.answer["locale"]), sorted(l10n.LOCALES))
        for locale, page in self.answer["locale"].items():
            with self.subTest(locale=locale):
                own = catalog(locale)
                self.assertIn(own[KEY], page["rows"])
                self.assertEqual(buttons(page), [own[BUTTON], own["action.close"]])


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class TryAgainTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.work = Path(tempfile.mkdtemp(prefix="installer-try-again-"))
        cls.addClassCleanup(shutil.rmtree, cls.work, ignore_errors=True)
        exe = _build(cls.work)
        cls.result = _powershell(AGAIN, cls.work, 600, CAR_EXE=str(exe), CAR_LOCALES=str(LOCALES))
        cls.answer = json.loads(cls.result.stdout) if cls.result.returncode == 0 and cls.result.stdout.strip() else {}

    def setUp(self):
        if not self.answer:
            self.fail("the probe did not run: " + (self.result.stderr or self.result.stdout)[-3000:])
        self.sentence = catalog("en")[KEY]

    def test_pressed_the_same_run_starts_over_from_its_beginning(self):
        for pressed in self.answer["install"]["pressed"]:
            self.assertEqual(pressed["page"], "progress")
            self.assertTrue(pressed["running"])
            self.assertEqual(pressed["code"], -2 ** 31, "no end of its own yet")
            self.assertEqual(pressed["bar"], 0, "the bar is this run's")
            self.assertLessEqual(len(pressed["steps"]), 1, pressed["steps"])

    def test_it_may_be_pressed_as_often_as_antigravity_is_still_open(self):
        found = self.answer["install"]
        self.assertEqual(found["runs"], 3)
        first, second, last = found["ends"]
        for held in (first, second):
            self.assertEqual((held["page"], held["code"], buttons(held)), ("finish", 1, ["Try again", "Close"]))
            self.assertIn(self.sentence, held["rows"])
        self.assertEqual((last["page"], last["code"], buttons(last)), ("finish", 0, ["Finish"]))
        self.assertNotIn(self.sentence, last["rows"])
        self.assertEqual(last["bar"], 1)
        self.assertFalse(found["shown"], "never shown")

    def test_the_log_keeps_every_run_in_order(self):
        for text in (self.answer["install"]["log"], self.answer["install"]["box"]):
            self.assertEqual(text.count("Antigravity is holding the plugin files"), 2)
            self.assertLess(text.index("run 1"), text.index("run 2"))
            self.assertLess(text.index("run 2"), text.index("run 3"))
            self.assertLess(text.index("run 3"), text.index("Checking the installation"))

    def test_an_update_asks_what_is_new_once(self):
        found = self.answer["update"]
        self.assertEqual(found["runs"], 2)
        self.assertEqual(found["notes"], 1, "the person pressed Update already")
        self.assertEqual(found["answers"], ["True", "True"])
        self.assertEqual([end["code"] for end in found["ends"]], [1, 0])


if __name__ == "__main__":
    unittest.main()
