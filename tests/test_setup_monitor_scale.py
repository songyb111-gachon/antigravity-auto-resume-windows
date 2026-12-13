"""The setup window is drawn at the scale of the monitor it opens on.

Taken from Codex Auto Resume's v0.6.27 line. The setup program's stand-in for the settings window's scale
(build/setup/SetupWindow.cs, SettingsForm) took GetDpiForSystem, the scale Windows had at sign-in. The program's
manifest says per-monitor v2, so Windows never stretches its window for a monitor: on a 100% external monitor beside a
200% laptop the window came out twice too big, and half size the other way. Now it measures the monitor it opens on -
the pointer's, which CenterScreen centres it on (or the primary's while a picture is taken) - with MonitorFromRect and
GetDpiForMonitor, as the Dashboard and its uninstall window do (gui/SettingsApp.cs, gui/SettingsRemove.cs), and falls
back to the sign-in scale where Windows cannot say. Its fonts follow at the monitor's scale over the sign-in's
(FontFactor), since Windows turns points into pixels at the sign-in scale whatever monitor the window is on.

* ScaleTests - the setup program built around a TEST archive (tests/test_installer_window.py's) and called through
  reflection, with no window shown: a monitor's scale adopted is the scale the window is drawn at, with the text size on
  top and the fonts at its factor; a scale Windows could not say falls back to the sign-in's; the monitor under a point
  is measured.
* SourceTests - the window adopts that scale before it measures the text size and before the window is made.

GUI test module: compiles the setup program, runs on its own.
"""
from __future__ import annotations

import json
from pathlib import Path
import re
import shutil
import tempfile
import unittest

import test_installer_window as setup

ROOT = Path(__file__).resolve().parents[1]
SETUP_WINDOW = (ROOT / "build" / "setup" / "SetupWindow.cs").read_text(encoding="utf-8")
MANIFEST = (ROOT / "build" / "setup" / "setup.manifest").read_text(encoding="utf-8")

PROBE = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$any = [Reflection.BindingFlags]'Static,NonPublic,Public'
$form = $assembly.GetType('AntigravityAutoResume.SettingsForm', $true)
function Member($name) {
    $found = $form.GetMember($name, $any)
    if (-not $found) { throw ('the setup program has no SettingsForm.' + $name) }
    return $found[0]
}
function Value($name) { $m = Member $name; if ($m -is [Reflection.FieldInfo]) { $m.GetValue($null) } else { $m.GetValue($null, $null) } }
function Call($name, $arguments) { (Member $name).Invoke($null, [object[]]$arguments) }
$system = [double](Value 'SystemScale')
$out = [ordered]@{ system = $system; adopted = @(); fallback = $null }
# Monitors of the sign-in's scale, of twice and half of it, and of 100% and 175% whatever the sign-in's was.
foreach ($monitor in @($system, (2 * $system), ($system / 2), 1.0, 1.75)) {
    Call 'AdoptDisplayScale' @([double]$monitor) | Out-Null
    Call 'AdoptTextSize' @([double]1.0) | Out-Null
    $plain = [double](Value 'DpiScale')
    $display = [double](Value 'DisplayScale')
    $factor = [double](Value 'FontFactor')
    # ::new, not New-Object, whose object reflection would be handed wrapped (and refuse).
    $font = [System.Drawing.Font]::new('Segoe UI', [single]9, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Point)
    $scaled = Call 'AtDisplayScale' @($font)
    Call 'AdoptTextSize' @([double]1.5) | Out-Null
    $larger = [double](Value 'DpiScale')
    $out.adopted += ,@($monitor, $plain, $display, $factor, [double]$scaled.SizeInPoints, $larger)
}
# A scale Windows could not say: the sign-in's.
Call 'AdoptTextSize' @([double]1.0) | Out-Null
Call 'AdoptDisplayScale' @([double]0) | Out-Null
$out.fallback = @([double](Value 'DisplayScale'), [double](Value 'DpiScale'), [double](Value 'FontFactor'))
# The monitor under the primary screen's middle, and under a point on no monitor at all (the nearest one's).
$primary = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$middle = [System.Drawing.Rectangle]::new(($primary.Left + [int]($primary.Width / 2)), ($primary.Top + [int]($primary.Height / 2)), 1, 1)
$nowhere = [System.Drawing.Rectangle]::new(-30000, -30000, 1, 1)
$out.measured = @([double](Call 'ScaleOfMonitor' @($middle)), [double](Call 'ScaleOfMonitor' @($nowhere)))
$out | ConvertTo-Json -Depth 5 -Compress
"""


class ScaleTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.work = Path(tempfile.mkdtemp(prefix="setup-scale-"))
        exe = setup._build(cls.work)
        cls.result = setup._powershell(PROBE, cls.work, 300, CAR_EXE=str(exe))
        out = cls.result.stdout.strip()
        cls.answer = json.loads(out.splitlines()[-1]) if cls.result.returncode == 0 and out else {}

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.work, ignore_errors=True)

    def setUp(self):
        if not self.answer:
            self.fail("the probe did not run: " + (self.result.stderr or self.result.stdout)[-3000:])

    def test_the_window_is_drawn_at_the_monitors_scale_not_the_sign_ins(self):
        system = self.answer["system"]
        for monitor, plain, display, factor, points, larger in self.answer["adopted"]:
            with self.subTest(monitor=monitor, system=system):
                self.assertAlmostEqual(plain, monitor, places=6, msg="the controls at the monitor's scale")
                self.assertAlmostEqual(display, monitor, places=6)
                self.assertAlmostEqual(larger, monitor * 1.5, places=6, msg="the text size on top of the monitor's scale")
                self.assertAlmostEqual(factor, monitor / system, places=5, msg="the fonts at the monitor's over the sign-in's")
                self.assertAlmostEqual(points, 9 * monitor / system, places=2)

    def test_a_scale_windows_could_not_say_is_the_sign_ins(self):
        system = self.answer["system"]
        self.assertEqual(self.answer["fallback"][0], system)
        self.assertEqual(self.answer["fallback"][1], system)
        self.assertAlmostEqual(self.answer["fallback"][2], 1.0, places=6)

    def test_the_monitor_under_a_point_is_measured(self):
        for measured in self.answer["measured"]:
            with self.subTest(measured=measured):
                self.assertGreaterEqual(measured, 0.5)
                self.assertLessEqual(measured, 5.0)


class SourceTests(unittest.TestCase):
    def run_body(self) -> str:
        start = SETUP_WINDOW.index("internal static int Run(byte[] archive, string[] arguments, Installing install)")
        return SETUP_WINDOW[start:SETUP_WINDOW.index("Application.Run(window);", start)]

    def test_the_monitors_scale_comes_first_then_the_text_size_then_the_window(self):
        run = self.run_body()
        adopted = run.index("SettingsForm.AdoptDisplayScale(SettingsForm.ScaleOfMonitor(opening));")
        self.assertLess(run.index("Rectangle opening = OpeningPlace();"), adopted)
        self.assertLess(adopted, run.index("SettingsForm.ScaleDefaultFont();"))
        self.assertLess(run.index("SettingsForm.ScaleDefaultFont();"), run.index("SettingsForm.AdoptTextSize("))
        self.assertIn("TextScale.Fitting(read, Screen.FromRectangle(opening).WorkingArea.Size,\n"
                      "                                                         SettingsForm.DisplayScale)",
                      run.replace("\r\n", "\n"), "the text size as far as the monitor it opens on holds it")
        self.assertIn("Font font = SettingsForm.AtDisplayScale(TextScale.Apply(SystemFonts.MessageBoxFont, read, "
                      "SettingsForm.TextSize));", run)
        self.assertLess(run.index("SettingsForm.AdoptTextSize("), run.index("new InstallerWindow("))
        self.assertNotIn("SettingsForm.SystemScale", run, "the sign-in's scale is no longer what it is drawn at")

    def test_the_monitor_is_the_pointers_or_the_primarys_for_a_picture(self):
        place = SETUP_WINDOW[SETUP_WINDOW.index("internal static Rectangle OpeningPlace()"):]
        place = place[:place.index("\n        }") + 10]
        self.assertIn("if (Soft.StillReady == null) return new Rectangle(Cursor.Position, new Size(1, 1));", place)
        self.assertIn("Rectangle primary = Screen.PrimaryScreen.WorkingArea;", place)

    def test_it_asks_windows_for_the_monitors_dpi_and_keeps_the_sign_ins_as_the_fallback(self):
        self.assertIn('[DllImport("shcore.dll")]', SETUP_WINDOW)
        self.assertIn("GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, out x, out y) == 0 && x >= 48", SETUP_WINDOW)
        self.assertIn("MonitorFromRect(ref rect, MONITOR_DEFAULTTONEAREST)", SETUP_WINDOW)
        self.assertIn("catch (Exception) { /* no shcore.dll: the sign-in scale */ }", SETUP_WINDOW)
        adopt = SETUP_WINDOW[SETUP_WINDOW.index("internal static void AdoptTextSize(double drawn)"):]
        adopt = adopt[:adopt.index("}") + 1]
        self.assertIn("scale = displayScale * TextSize;", adopt)
        self.assertEqual(len(re.findall(r"GetDpiForSystem\(\)", SETUP_WINDOW)), 2, "its declaration and SystemScale's")
        self.assertIn("permonitorv2", MANIFEST, "per-monitor v2: Windows never stretches the window, so it draws itself")


if __name__ == "__main__":
    unittest.main()
