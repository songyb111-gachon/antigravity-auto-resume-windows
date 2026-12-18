r"""The window's own message box (v0.6.6).

Windows' message box was the last native control this window used: a square grey sheet in the system
font, a title bar that ignores the theme - in dark, a white card in the middle of a dark window - and
buttons that say "Yes" and "No", which name nothing. Fifteen calls raised it. Fourteen are now the
window's own dialog, in the material the rest of the window is made of, and the fifteenth is kept
deliberately (Program.Main, before there is a window, a theme or a catalog).

The dialog is opened for real here: the compiled window is loaded, a dialog is asked for, and while it
is up a timer reads it and presses one of its buttons. So what is checked is what a person would see
and get - where the buttons are, which one Enter and Escape press, and what the answer was - rather
than the shape of the code that builds it.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import tempfile
import guiscan
import unittest

ROOT = Path(__file__).resolve().parents[1]
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")
CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
STRINGS = ROOT / "src" / "antigravity_auto_resume" / "locales" / "en.json"


_BUILT = {}


def built_exe():
    """The window these sources make, compiled once into a folder of its own and removed when the module ends.

    This used to load build/AntigravityAutoResumeSettings.exe, which is not tracked: a checkout keeps whichever one
    was built last, so the tests skipped wherever nobody had run build/make_gui.ps1 (every CI lane), and read an
    old window where somebody had. Every other window test compiles gui/window.sources itself with the in-box
    compiler, and so does this one - the same list, into a temporary folder, nothing in build/."""
    if "exe" not in _BUILT:
        folder = tempfile.TemporaryDirectory()
        exe = Path(folder.name) / "AntigravityAutoResumeSettings.exe"
        subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(exe),
                        "/reference:System.dll", "/reference:System.Drawing.dll",
                        "/reference:System.Windows.Forms.dll",
                        *[str(path) for path in guiscan.sources()]],
                       check=True, capture_output=True, timeout=300)
        _BUILT["folder"], _BUILT["exe"] = folder, exe
    return _BUILT["exe"]


def tearDownModule():
    folder = _BUILT.pop("folder", None)
    _BUILT.pop("exe", None)
    if folder is not None:
        folder.cleanup()


QUESTION = 'Stop recovering "Refactor the payment retries"? A continuation already running is not stopped.'
NOTICE = "Diagnostics saved."
# What a refusal can carry under its translated sentence: whatever the local service raised.
LONG = "That could not be done." + "\r\n\r\n" + "\r\n".join(
    "  at AntigravityAutoResume.Bridge.Call(String command, String argument) line %d" % line
    for line in range(1, 61))

LOOK = r"""
# v0.6.24-beta.2 (the owner's layout A): a dialog is its title row and one card holding its words and its buttons
# (SoftDialog.Gather), so what it shows is looked for through the whole of it - never in the title row - and placed in
# the dialog's own coordinates. Shared by both probes (LOOK).
function All($c) { foreach ($k in $c.Controls) { $k; if ($k.GetType().Name -ne 'SoftTextArea') { All $k } } }
function Within($k, $a) { for ($u = $k; $u -ne $null; $u = $u.Parent) { if ([object]::ReferenceEquals($u, $a)) { return $true } }; return $false }
function AtX($k, $d) { $x = 0; for ($u = $k; $u -ne $null -and -not [object]::ReferenceEquals($u, $d); $u = $u.Parent) { $x += $u.Left }; return $x }
function AtY($k, $d) { $y = 0; for ($u = $k; $u -ne $null -and -not [object]::ReferenceEquals($u, $d); $u = $u.Parent) { $y += $u.Top }; return $y }
# The words (a Label, or the well's text box), the button row (a flow holding buttons) and the well, outside the title.
function Parts($dialog) {
    $script:partWords = $null; $script:partWell = $null; $script:partRow = $null
    $strip = $dialog.GetType().GetProperty('TitleGround', $instance).GetValue($dialog, $null)
    foreach ($k in @(All $dialog)) {
        if ($strip -ne $null -and (Within $k $strip)) { continue }
        if ($script:partRow -eq $null -and $k -is [Windows.Forms.FlowLayoutPanel] -and
            @($k.Controls | Where-Object { $_ -is [Windows.Forms.Button] }).Count -gt 0) { $script:partRow = $k }
        if ($script:partWords -eq $null -and $script:partWell -eq $null -and $k -is [Windows.Forms.Label]) { $script:partWords = $k }
        if ($script:partWell -eq $null -and $k.GetType().Name -eq 'SoftTextArea') { $script:partWell = $k }
    }
}
"""

# Both probes print what the dialog showed, in every language, so they speak UTF-8 and are read
# as UTF-8: left to the console, the child wrote in whatever code page the parent console had,
# and the test decoded that with this machine's locale - which failed on a Korean machine whose
# console was UTF-8, and passed everywhere else by luck.
PROBE = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
[Windows.Forms.Application]::SetCompatibleTextRenderingDefault($false)
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
# What a person sees of a window: DWM's frame bounds, Windows' invisible resize border not counted.
Add-Type -Namespace DialogPlace -Name Native -MemberDefinition '[DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(System.IntPtr h, int a, int[] r, int s);'
$static = [Reflection.BindingFlags]'Static,NonPublic,Public'
$instance = [Reflection.BindingFlags]'Instance,NonPublic,Public'
$formType = $assembly.GetType('AntigravityAutoResume.SettingsForm', $true)
$bridgeType = $assembly.GetType('AntigravityAutoResume.Bridge', $true)
$persistentType = $assembly.GetType('AntigravityAutoResume.PersistentBridge', $true)
$assembly.GetType('AntigravityAutoResume.Tokens', $true).GetMethod('Adopt', $static).Invoke($null, [object[]]@($false))
$utf8 = New-Object Text.UTF8Encoding $false
$parse = $assembly.GetType('AntigravityAutoResume.Json', $true).GetMethod('Parse', $static)
$catalog = $parse.Invoke($null, [object[]]@([string][IO.File]::ReadAllText($env:CAR_STRINGS, $utf8)))
$nowhere = [string](Join-Path $env:CAR_WORK 'nowhere')
$once = $bridgeType.GetConstructors($instance)[0].Invoke([object[]]@($nowhere))
$bridge = $persistentType.GetConstructors($instance)[0].Invoke([object[]]@($nowhere, $once))
$three = @($formType.GetConstructors($instance) | Where-Object { $_.GetParameters().Count -eq 3 })[0]
$window = $three.Invoke([object[]]@($bridge, $catalog, [Drawing.SystemFonts]::MessageBoxFont))
$window.StartPosition = 'Manual'
$window.Location = New-Object Drawing.Point -4000, -4000
$window.Show()
[Windows.Forms.Application]::DoEvents()
$say = @($formType.GetMethods($instance) | Where-Object { $_.Name -eq 'Say' })[0]
# Dialog(text, affirm, away): one of several overloads, so picked by its count - GetMethods keeps no declaration order.
$careful = @($formType.GetMethods($instance) | Where-Object { $_.Name -eq 'Dialog' -and $_.GetParameters().Count -eq 3 })[0]

""" + LOOK + r"""
# The dialog holds the thread in ShowDialog, so a timer looks at it and presses a button for us.
$script:seen = $null
function Ask([string]$text, $affirm, [string]$press, $away = $null) {
    $script:seen = $null
    $timer = New-Object Windows.Forms.Timer
    $timer.Interval = 400
    $timer.Add_Tick({
        $timer.Stop()
        $dialog = [Windows.Forms.Form]::ActiveForm
        if ($dialog -eq $null -or [object]::ReferenceEquals($dialog, $window)) {
            $dialog = @([Windows.Forms.Application]::OpenForms | Where-Object { $_.Modal -and -not [object]::ReferenceEquals($_, $window) })[0]
        }
        if ($dialog -eq $null) { return }
        try {
        $look = @{ words = ''; buttons = @(); client = @($dialog.ClientSize.Width, $dialog.ClientSize.Height)
                   title = [string]$dialog.Text; box = [bool]$dialog.ShowInTaskbar }
        Parts $dialog
        $row = $script:partRow
        $box = $null
        if ($script:partWords -ne $null) {
            $x = AtX $script:partWords $dialog
            $look.words = [string]$script:partWords.Text
            $look.wordsAt = @($x, ($x + $script:partWords.Width))
        }
        if ($script:partWell -ne $null) {
            # v0.6.23: a well is the card's body (DialogBodyCard): the card is what is inset and ends with the buttons.
            $box = $script:partWell.GetType().GetField('Box', $instance).GetValue($script:partWell)
            $x = AtX $script:partWell $dialog
            $look.words = [string]$box.Text
            $look.wordsAt = @($x, ($x + $script:partWell.Width))
            $look.well = $true
            $look.readonly = [bool]$box.ReadOnly
        }
        if ($row -ne $null) {
            foreach ($k in $row.Controls) {
                $x = AtX $k $dialog
                $look.buttons += ,@([string]$k.Text, [int]$x, [int]($x + $k.Width),
                                    [bool]$k.GetType().GetProperty('Primary', $instance).GetValue($k, $null))
            }
        }
        $look.accept = [string]$dialog.AcceptButton.Text
        $look.cancel = [string]$dialog.CancelButton.Text
        $look.at = @($dialog.Bounds.Left, $dialog.Bounds.Top, $dialog.Bounds.Width, $dialog.Bounds.Height)
        $frame = New-Object 'int[]' 4
        if ([DialogPlace.Native]::DwmGetWindowAttribute($dialog.Handle, 9, $frame, 16) -eq 0) {
            $look.visible = @($frame[0], $frame[1], ($frame[2] - $frame[0]), ($frame[3] - $frame[1]))
        } else { $look.visible = $look.at }
        $look.owner = @($window.Bounds.Left, $window.Bounds.Top, $window.Bounds.Width, $window.Bounds.Height)
        $look.start = [string]$dialog.StartPosition
        $work = [Windows.Forms.Screen]::FromControl($dialog).WorkingArea
        $look.work = @($work.Left, $work.Top, $work.Width, $work.Height)
        $look.owned = [bool]($dialog.Owner -ne $null -and [object]::ReferenceEquals($dialog.Owner, $window))
        $look.modal = [bool]$dialog.Modal
        $focused = $dialog.ActiveControl
        $look.focus = if ($focused -eq $null) { '' } else { [string]$focused.Text }
        $look.selected = if ($look.well) { [int]$box.SelectionLength } else { -1 }
        $script:seen = $look
        $target = if ($press -eq 'accept') { $dialog.AcceptButton } else { $dialog.CancelButton }
        if ($press -eq 'act') { $target = @($row.Controls | Where-Object { $_.Text -eq $affirm })[0] }
        # A notice has no button of its own (v0.6.24-beta.2): Escape closes it, as SoftDialog answers it.
        if ($target -eq $null) {
            $escape = $dialog.GetType().GetMethod('ProcessDialogKey', $instance)
            $look.escaped = [bool]$escape.Invoke($dialog, [object[]]@([Windows.Forms.Keys]::Escape))
        } else { $target.PerformClick() }
        } catch { $script:seen = @{ failed = [string]$_ } }
        if (-not $dialog.IsDisposed) { $dialog.Close() }
    })
    $timer.Start()
    $answered = if ($away) { $careful.Invoke($window, [object[]]@($text, $affirm, $away)) }
                else { $say.Invoke($window, [object[]]@($text, $affirm)) }
    $out = $script:seen
    if ($out -eq $null) { throw "the dialog was never seen" }
    if ($out.ContainsKey('failed')) { throw $out.failed }
    $out.answer = [bool]$answered
    return $out
}

$result = @{}
$result.taken = Ask $env:CAR_QUESTION 'Cancel' 'accept'
$result.left = Ask $env:CAR_QUESTION 'Cancel' 'cancel'
$result.named = Ask $env:CAR_QUESTION 'Clear history' 'accept'
# v0.6.11: the question whose safe answer is the default - the update check's offer of a pre-release.
$result.careful = Ask $env:CAR_QUESTION 'Install pre-release' 'accept' 'Not now'
$result.careful_act = Ask $env:CAR_QUESTION 'Install pre-release' 'act' 'Not now'
$result.notice = Ask $env:CAR_NOTICE $null 'accept'
$result.long = Ask $env:CAR_LONG $null 'accept'
$result.work = @([Windows.Forms.Screen]::PrimaryScreen.WorkingArea.Width,
                 [Windows.Forms.Screen]::PrimaryScreen.WorkingArea.Height)
$window.Close()
$result | ConvertTo-Json -Depth 8 -Compress
"""


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class DialogTests(unittest.TestCase):
    answer = None

    @classmethod
    def setUpClass(cls):
        exe = built_exe()
        with tempfile.TemporaryDirectory() as work:
            environment = dict(os.environ)
            environment.update({"CAR_EXE": str(exe), "CAR_STRINGS": str(STRINGS), "CAR_WORK": work,
                                "CAR_QUESTION": QUESTION, "CAR_NOTICE": NOTICE, "CAR_LONG": LONG})
            done = subprocess.run([str(POWERSHELL), "-NoProfile", "-ExecutionPolicy", "Bypass",
                                   "-Command", PROBE],
                                  capture_output=True, text=True, encoding="utf-8",
                                  errors="replace", timeout=300, env=environment)
        if done.returncode != 0:
            raise AssertionError(done.stdout + done.stderr)
        cls.answer = json.loads(done.stdout.strip().splitlines()[-1])
        cls.window = guiscan.window()

    def test_a_question_is_answered_by_the_button_that_names_the_action(self):
        taken, left = self.answer["taken"], self.answer["left"]
        self.assertTrue(taken["answer"], "the action's own button says yes")
        self.assertFalse(left["answer"], "the other one says no, and so does Escape")
        self.assertEqual(taken["accept"], "Cancel", "the words the caller already had")
        self.assertEqual(self.answer["named"]["accept"], "Clear history")

    def test_the_other_button_says_cancel_unless_that_is_the_action(self):
        """"Yes" and "No" name nothing, so the affirming button says what will happen and the other one
        says Cancel. Where the action itself is called Cancel - the Pending page's own button - the two
        would be the same word, and the dismissal becomes Close instead."""
        self.assertEqual(self.answer["named"]["cancel"], "Cancel")
        self.assertEqual(self.answer["taken"]["cancel"], "Close", "Cancel beside Cancel names nothing either")

    def test_a_notice_has_no_button_and_escape_closes_it(self):
        """v0.6.24-beta.2 (the owner, 2026-11-16): a dialog with nothing to answer has no Close of its own - the title
        row's X closes it, and Escape does (SoftDialog.ProcessDialogKey)."""
        for name in ("notice", "long"):
            look = self.answer[name]
            with self.subTest(name):
                self.assertEqual(look["buttons"], [])
                self.assertEqual((look["accept"], look["cancel"]), ("", ""), "no button for Enter or Escape to press")
                self.assertTrue(look["escaped"], "Escape closes it")
                self.assertFalse(look["answer"], "a notice answers nothing")

    def test_the_action_is_the_rightmost_button_and_the_only_accent_one(self):
        buttons = self.answer["named"]["buttons"]
        self.assertEqual([button[0] for button in buttons], ["Clear history", "Cancel"])
        self.assertGreater(buttons[0][1], buttons[1][2], "the action is to the right of the dismissal")
        self.assertEqual([button[3] for button in buttons], [True, False], "one accent button, and it acts")

    def test_where_the_safe_answer_is_the_default_enter_gives_it(self):
        """v0.6.11: the offer of a pre-release asks with Not now as the default. The keyboard starts on
        it, Enter and Escape both press it, and it wears the accent; the button that installs keeps
        the action's place on the right and says yes only when it is pressed itself."""
        careful, act = self.answer["careful"], self.answer["careful_act"]
        self.assertFalse(careful["answer"], "Enter keeps what is installed")
        self.assertEqual(careful["accept"], "Not now")
        self.assertEqual(careful["cancel"], "Not now")
        self.assertEqual(careful["focus"], "Not now")
        buttons = careful["buttons"]
        self.assertEqual([button[0] for button in buttons], ["Install pre-release", "Not now"])
        self.assertGreater(buttons[0][1], buttons[1][2], "the action is still to the right of the dismissal")
        self.assertEqual([button[3] for button in buttons], [False, True], "the accent marks what Enter presses")
        self.assertTrue(act["answer"], "the action's own button says yes")

    def test_the_sentence_and_the_buttons_keep_the_same_inset(self):
        """A right-to-left flow lays out from its width less both sides of its padding, so a row padded
        evenly sits a padding further in than the text above it. All of the row's horizontal padding is
        on the right for that reason, and this is what says so."""
        for name in ("taken", "named", "notice", "long"):
            look = self.answer[name]
            with self.subTest(name):
                left, right = look["wordsAt"]
                self.assertEqual(left, look["client"][0] - right, "the sentence is evenly inset")
                if look["buttons"]:
                    self.assertEqual(max(button[2] for button in look["buttons"]), right,
                                     "and the action's button ends where the sentence does")

    def test_a_sentence_too_tall_for_a_dialog_goes_in_a_well_and_scrolls_there(self):
        """A refusal carries the local service's own sentence under the translated one, and that is
        whatever was raised - a path, a stack, a page of it. Sixty lines of it would make a dialog
        taller than the screen, so past a bound the words go into the window's own well, read-only,
        and scroll there on the window's own bar."""
        short, long = self.answer["notice"], self.answer["long"]
        self.assertNotIn("well", short, "a sentence that fits is simply drawn")
        self.assertTrue(long.get("well"), "sixty lines are not")
        self.assertTrue(long["readonly"], "and they cannot be edited")
        self.assertEqual(long["selected"], 0,
                         "a text box answers the focus by selecting everything it holds; this one does not")
        self.assertNotIn("Close", [button[0] for button in long["buttons"]],
                         "nothing to answer: no Close of its own (v0.6.24-beta.2), Escape closes it")
        self.assertEqual(long["words"].count("\n"), LONG.count("\n"),
                         "all of them are there")
        self.assertLessEqual(long["at"][3], self.answer["work"][1], "and the dialog fits the screen")

    def test_it_is_a_dialog_of_this_window_rather_than_a_second_window(self):
        for name in ("taken", "notice"):
            with self.subTest(name):
                self.assertEqual(self.answer[name]["title"], "Antigravity Auto Resume")
                self.assertFalse(self.answer[name]["box"], "it is not a second button on the taskbar")
                self.assertTrue(self.answer[name]["owned"], "it belongs to the window that asked")
                self.assertTrue(self.answer[name]["modal"], "and nothing else in the window can be touched")

    def test_it_opens_in_the_middle_of_the_window_that_asked(self):
        """Where a dialog opens is part of what it says. It is centred on the window it belongs to -
        where the person is already looking, and where every modal dialog on this system opens -
        rather than beside the button that raised it, which is what a flyout does and which would
        make the same question appear in three places depending on which page asked it.

        The window this probe builds is held off the desktop so nothing flashes past while the suite
        runs, and Windows will not place a dialog off the desktop: it brings it back onto the screen,
        which is the right thing and is checked here as well. So what is held is that the dialog asks
        for its owner's middle and lands somewhere a person can see."""
        for name in ("taken", "named", "notice"):
            look = self.answer[name]
            with self.subTest(name):
                self.assertEqual(look["start"], "CenterParent")
                # Its visible box (DWM's frame bounds), not its window: a dialog keeps Windows' frame, whose invisible
                # resize border lies past what a person sees, and SoftDialog holds what is seen inside the work area -
                # its window may reach that border's width past it (CI 43895825113: left -7 against a work area at 0).
                left, top, width, height = look["visible"]
                work = look["work"]
                self.assertGreaterEqual(left, work[0] - 1)
                self.assertGreaterEqual(top, work[1] - 1)
                self.assertLessEqual(left + width, work[0] + work[2] + 1, "not past the screen's edge")
                self.assertLessEqual(top + height, work[1] + work[3] + 1, "and never under the taskbar")

    def test_no_message_box_is_left_in_the_window(self):
        # One in the whole window, and on purpose: it is raised before there is a window, a
        # theme or a catalog to ask the question with. Counted over both halves of the window
        # rather than over the two files this was written for, so a MessageBox added to any
        # of the nine others is this test failing rather than this test not looking.
        self.assertEqual(self.window.count("MessageBox.Show"), 1,
                         "every other question the window asks is drawn by the window")
        at = self.window.index("MessageBox.Show")
        self.assertIn("not installed in this location", self.window[at:at + 200])
        self.assertIn("no window yet", self.window[at - 400:at], "and it says why it is still Windows'")


# Every label the window can put on the button that acts. `action.failed` is a sentence, not a
# button, and is deliberately not among them.
AFFIRMS = ("action.cancel", "action.cancel_all", "action.reset_budget", "action.thread_off", "action.install_prerelease",
           "action.thread_on", "action.resume", "action.clear_history", "action.stop_watcher",
           "action.repair", "action.install", "action.restore",
           # v0.6.16 (issue #39): Pending's Rescan and reconcile, the longest of them in several languages.
           "action.rescan")

FIT_PROBE = r"""
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
[Windows.Forms.Application]::SetCompatibleTextRenderingDefault($false)
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$static = [Reflection.BindingFlags]'Static,NonPublic,Public'
$instance = [Reflection.BindingFlags]'Instance,NonPublic,Public'
$formType = $assembly.GetType('AntigravityAutoResume.SettingsForm', $true)
$bridgeType = $assembly.GetType('AntigravityAutoResume.Bridge', $true)
$persistentType = $assembly.GetType('AntigravityAutoResume.PersistentBridge', $true)
$assembly.GetType('AntigravityAutoResume.Tokens', $true).GetMethod('Adopt', $static).Invoke($null, [object[]]@($false))
$utf8 = New-Object Text.UTF8Encoding $false
$parse = $assembly.GetType('AntigravityAutoResume.Json', $true).GetMethod('Parse', $static)
$cases = $parse.Invoke($null, [object[]]@([string][IO.File]::ReadAllText($env:CAR_CASES, $utf8)))
$nowhere = [string](Join-Path $env:CAR_WORK 'nowhere')
$once = $bridgeType.GetConstructors($instance)[0].Invoke([object[]]@($nowhere))
$bridge = $persistentType.GetConstructors($instance)[0].Invoke([object[]]@($nowhere, $once))
$three = @($formType.GetConstructors($instance) | Where-Object { $_.GetParameters().Count -eq 3 })[0]
""" + LOOK + r"""
# A dialog is held inside the work area of the monitor nearest its owner, which would bring it onto the desk: here that
# area is off every screen, as the window is.
$assembly.GetType('AntigravityAutoResume.SoftDialog', $true).GetField('WorkAreaOf', [Reflection.BindingFlags]'Static,NonPublic,Public').SetValue(
    $null, [Func[IntPtr, Drawing.Rectangle]]{ param($owner) New-Object Drawing.Rectangle -4000, -4000, 3000, 2000 })
$result = @{}
foreach ($tag in $cases.Keys) {
    $case = $cases[$tag]
    # The window takes a strings *reply*, not a bare catalog: handed the catalog itself it finds
    # no key and falls back to the English written beside each call, which would have made this a
    # nine-language test of English.
    $words = [string][IO.File]::ReadAllText([string]$case['catalog'], $utf8)
    $catalog = $parse.Invoke($null, [object[]]@('{"ok":true,"strings":' + $words + '}'))
    $window = $three.Invoke([object[]]@($bridge, $catalog, [Drawing.SystemFonts]::MessageBoxFont))
    $window.StartPosition = 'Manual'
    $window.Location = New-Object Drawing.Point -4000, -4000
    $window.Show()
    [Windows.Forms.Application]::DoEvents()
    $say = @($formType.GetMethods($instance) | Where-Object { $_.Name -eq 'Say' })[0]
    $script:look = $null
    $timer = New-Object Windows.Forms.Timer
    $timer.Interval = 350
    $timer.Add_Tick({
        $timer.Stop()
        $dialog = [Windows.Forms.Form]::ActiveForm
        if ($dialog -eq $null -or [object]::ReferenceEquals($dialog, $window)) {
            $dialog = @([Windows.Forms.Application]::OpenForms | Where-Object { $_.Modal -and -not [object]::ReferenceEquals($_, $window) })[0]
        }
        if ($dialog -eq $null) { return }
        try {
            $seen = @{ client = @($dialog.ClientSize.Width, $dialog.ClientSize.Height); buttons = @() }
            Parts $dialog
            $k = $script:partWords
            if ($k -ne $null) {
                $flags = [Windows.Forms.TextFormatFlags]::WordBreak -bor [Windows.Forms.TextFormatFlags]::NoPrefix
                $needs = [Windows.Forms.TextRenderer]::MeasureText($k.Text, $k.Font, (New-Object Drawing.Size $k.Width, 0), $flags)
                $seen.words = @((AtX $k $dialog), (AtY $k $dialog), $k.Width, $k.Height)
                $seen.needs = @($needs.Width, $needs.Height)
            }
            if ($script:partWell -ne $null) { $seen.well = $true }
            $c = $script:partRow
            if ($c -ne $null) {
                $x = AtX $c $dialog
                foreach ($k in $c.Controls) {
                    # Across: in the dialog's coordinates; up and down: in the row's, which the row's height holds.
                    $seen.buttons += ,@([string]$k.Text, [int]($x + $k.Bounds.Left), [int]($x + $k.Bounds.Right),
                                        [int]$k.Bounds.Top, [int]$k.Bounds.Bottom)
                }
                $seen.row = @($x, (AtY $c $dialog), $c.Width, $c.Height)
            }
            $script:look = $seen
        } catch { $script:look = @{ failed = [string]$_ } }
        if (-not $dialog.IsDisposed) { $dialog.Close() }
    })
    $timer.Start()
    $null = $say.Invoke($window, [object[]]@([string]$case['text'], [string]$case['affirm']))
    if ($script:look -eq $null) { throw "no dialog for $tag" }
    if ($script:look.ContainsKey('failed')) { throw $script:look.failed }
    $result[$tag] = $script:look
    $window.Close()
}
$result | ConvertTo-Json -Depth 8 -Compress
"""


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class DialogFitTests(unittest.TestCase):
    """The dialog holds the longest thing every language can put in it.

    The window's own pages are audited in nine languages at five scalings; the dialog is a form of
    its own and was in none of that. What it is handed is not a fixed string either - it is whatever
    the catalog says, and German's update question is 279 characters where Simplified Chinese's is
    82. So this raises it, in each language, with the longest question that language has and the
    longest label the window can put on the button that acts, and looks at whether the words fit and
    whether the buttons are still on one line.
    """

    answer = None
    cases = None

    @classmethod
    def setUpClass(cls):
        exe = built_exe()
        catalogs = ROOT / "src" / "antigravity_auto_resume" / "locales"
        cases = {}
        for path in sorted(catalogs.glob("*.json")):
            catalog = json.loads(path.read_text(encoding="utf-8"))
            questions = [value for key, value in catalog.items()
                         if key.startswith("confirm.") or key == "settings.confirm_restore"]
            labels = [catalog[key] for key in AFFIRMS if key in catalog]
            if not questions or not labels:
                continue
            cases[path.stem] = {"catalog": str(path),
                                "text": max(questions, key=len).replace("{name}", "example-project")
                                                              .replace("{latest}", "0.6.7"),
                                "affirm": max(labels, key=len)}
        cls.cases = cases
        with tempfile.TemporaryDirectory() as work:
            written = Path(work) / "cases.json"
            written.write_text(json.dumps(cases, ensure_ascii=False), encoding="utf-8")
            environment = dict(os.environ)
            environment.update({"CAR_EXE": str(exe), "CAR_CASES": str(written), "CAR_WORK": work})
            done = subprocess.run([str(POWERSHELL), "-NoProfile", "-ExecutionPolicy", "Bypass",
                                   "-Command", FIT_PROBE],
                                  capture_output=True, text=True, encoding="utf-8",
                                  errors="replace", timeout=600, env=environment)
        if done.returncode != 0:
            raise AssertionError(done.stdout + done.stderr)
        cls.answer = json.loads(done.stdout.strip().splitlines()[-1])

    def test_every_language_gets_a_dialog_for_its_longest_question(self):
        self.assertEqual(sorted(self.answer), sorted(self.cases), "a language raised no dialog")

    def test_the_words_are_never_cut_off(self):
        for tag, look in sorted(self.answer.items()):
            with self.subTest(tag):
                if look.get("well"):
                    continue                    # too tall to draw, so it scrolls instead: covered above
                width, height = look["words"][2], look["words"][3]
                needs = look["needs"]
                self.assertLessEqual(needs[0], width, "%s: the words are wider than the room" % tag)
                self.assertLessEqual(needs[1], height, "%s: the words are taller than the room" % tag)

    def test_the_buttons_stay_on_one_line_inside_the_dialog(self):
        """The row wraps when what it holds will not fit, which is the right thing for it to do and
        the wrong thing to see: two buttons above one another, with the dialog sized for one row."""
        for tag, look in sorted(self.answer.items()):
            buttons = look["buttons"]
            with self.subTest(tag):
                self.assertEqual(len(buttons), 2, "%s: a question has two buttons" % tag)
                self.assertEqual(buttons[0][3], buttons[1][3], "%s: the buttons are on two lines" % tag)
                self.assertLessEqual(max(b[2] for b in buttons), look["client"][0],
                                     "%s: a button runs past the dialog's edge" % tag)
                self.assertGreaterEqual(min(b[1] for b in buttons), 0,
                                        "%s: a button starts before the dialog's edge" % tag)
                self.assertLessEqual(max(b[4] for b in buttons), look["row"][3],
                                     "%s: a button runs past its row" % tag)


if __name__ == "__main__":
    unittest.main()
