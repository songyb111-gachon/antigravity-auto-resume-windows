"""A list's column headings are never left dark: the header paints its whole place, and the list's paint owes it that paint.

Going to History or Pending while the window was still loading could show the column headings, or an empty scroll bar under
the rows, as a dark strip for a frame or longer. The list's own paint draws its header's place into a buffer with its children
not clipped out until the paint has ended, always asks for that place, and makes the header wait again after it; the header's
own paint fills its whole ground before its columns (HeaderPaint); and the host reads the list's bars again once the list has
its size.

Nothing is put on a screen and nothing is read back from one: the window is built and never shown, and the header is drawn
into a bitmap in memory that starts black. What Windows composes of it on a screen is for a person to look at.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import guiscan
from antigravity_auto_resume import l10n

ROOT = Path(__file__).resolve().parents[1]
CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
PROBE = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
[Windows.Forms.Application]::SetUnhandledExceptionMode([Windows.Forms.UnhandledExceptionMode]::ThrowException)
[Windows.Forms.Application]::EnableVisualStyles()
[Windows.Forms.Application]::SetCompatibleTextRenderingDefault($false)
$assembly = [Reflection.Assembly]::LoadFile($env:ANTIGRAVITY_AR_EXE)
$F = $assembly.GetType('AntigravityAutoResume.SettingsForm', $true)
$PB = $assembly.GetType('AntigravityAutoResume.PersistentBridge', $true)
$BT = $assembly.GetType('AntigravityAutoResume.Bridge', $true)
$J = $assembly.GetType('AntigravityAutoResume.Json', $true)
$flags = [Reflection.BindingFlags]'Instance,Static,NonPublic,Public'
$utf8 = New-Object Text.UTF8Encoding $false
function Parse($name) { return ,$J.GetMethod('Parse', $flags).Invoke($null, [object[]]@([IO.File]::ReadAllText((Join-Path $env:ANTIGRAVITY_AR_WORK $name), $utf8))) }
function Call($name, $target, $arguments) {
  $m = $F.GetMethod($name, $flags)
  if (-not $m) { throw ('no ' + $name) }
  $given = New-Object 'object[]' $arguments.Count
  for ($i = 0; $i -lt $arguments.Count; $i++) {
    $value = $arguments[$i]
    if ($null -ne $value -and $value -is [psobject]) { $value = $value.PSObject.BaseObject }
    $given[$i] = $value
  }
  return $m.Invoke($target, $given)
}
[string]$nowhere = Join-Path $env:ANTIGRAVITY_AR_WORK 'nowhere'
$bridge = $BT.GetConstructor($flags, $null, [type[]]@([string]), $null).Invoke([object[]]@($nowhere))
$persistent = $PB.GetConstructor($flags, $null, [type[]]@([string], $BT), $null).Invoke([object[]]@($nowhere, $bridge))
$out = @{}
$sent = Add-Type -PassThru -Name HeaderSend -Namespace AarTest -MemberDefinition '[DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, int m, IntPtr w, IntPtr l); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);'
$catalog = (Parse 'strings.json')['strings']
$make = $F.GetConstructor($flags, $null, [type[]]@($PB, [Collections.Generic.Dictionary[string,object]], [Drawing.Font]), $null)
$form = $make.Invoke([object[]]@($persistent, $catalog, [Drawing.SystemFonts]::MessageBoxFont))
$F.GetField('auditing', $flags).SetValue($form, $true)
$form.TopLevel = $false
$dialog = Call 'BuildLogs' $form @()
$dialog.TopLevel = $false
Call 'Materialise' $null @($dialog) | Out-Null
$dialog.PerformLayout()
$view = $F.GetField('logsList', $flags).GetValue($form)
# The columns end short of the header's own end, so part of its place is ground alone.
$view.Columns[0].Width = 120; $view.Columns[1].Width = 120
$list = $view.GetType()
while ($list.Name -ne 'SoftList') { $list = $list.BaseType }
$header = $list.GetField('headerPaint', $flags).GetValue($view)
$size = New-Object Drawing.Size 600, 30
$picture = New-Object Drawing.Bitmap $size.Width, $size.Height
$graphics = [Drawing.Graphics]::FromImage($picture)
$graphics.Clear([Drawing.Color]::Black)
$header.GetType().GetMethod('DrawInto', $flags).Invoke($header, [object[]]@($graphics.PSObject.BaseObject, $size.PSObject.BaseObject)) | Out-Null
$graphics.Dispose()
$ground = $view.BackColor.ToArgb(); $black = 0; $inked = 0
for ($y = 0; $y -lt $size.Height; $y++) { for ($x = 0; $x -lt $size.Width; $x++) {
  $pixel = $picture.GetPixel($x, $y).ToArgb()
  if ($pixel -eq [Drawing.Color]::Black.ToArgb()) { $black++ }
  if ($pixel -ne $ground) { $inked++ }
} }
$out.black = $black; $out.inked = $inked
# A paint of the header asked for from inside the list's own is left for after it; one asked for outside it is painted.
$depth = $list.GetField('ownPaintDepth', $flags)
$before = $list.GetProperty('HeaderPainted', $flags).GetValue($view)
$depth.SetValue($view, 1)
$null = $sent::SendMessage($header.Handle, 15, [IntPtr]::Zero, [IntPtr]::Zero)
$out.inside = @{ painted = $list.GetProperty('HeaderPainted', $flags).GetValue($view) - $before
                 deferred = $list.GetProperty('HeaderDeferred', $flags).GetValue($view)
                 owed = [bool]$list.GetField('owedHeader', $flags).GetValue($view) }
$depth.SetValue($view, 0)
$null = $sent::SendMessage($header.Handle, 15, [IntPtr]::Zero, [IntPtr]::Zero)
$out.outside = $list.GetProperty('HeaderPainted', $flags).GetValue($view) - $before
$out.shown = [bool]$sent::IsWindowVisible($view.Handle)
$dialog.Dispose(); $form.Dispose()
$out | ConvertTo-Json -Depth 4 -Compress
"""


def compile_window(exe: Path) -> None:
    subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(exe),
                    "/reference:System.dll", "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll",
                    *[str(path) for path in guiscan.sources()]],
                   check=True, capture_output=True, timeout=300, creationflags=NO_WINDOW)


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class HeaderInMemoryTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(folder.cleanup)
        work = Path(folder.name)
        exe = work / "AntigravityAutoResumeSettings.exe"
        compile_window(exe)
        (work / "strings.json").write_text(json.dumps({"strings": l10n.catalog("en")}, ensure_ascii=False), encoding="utf-8")
        probe, said, errors = work / "probe.ps1", work / "probe.out", work / "probe.err"
        probe.write_text(PROBE, encoding="utf-8")
        with open(said, "wb") as out, open(errors, "wb") as err:
            code = subprocess.run(
                [str(POWERSHELL), "-STA", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", str(probe)],
                stdout=out, stderr=err, timeout=300, creationflags=NO_WINDOW,
                env=dict(os.environ, ANTIGRAVITY_AR_EXE=str(exe), ANTIGRAVITY_AR_WORK=str(work))).returncode
        lines = said.read_text(encoding="utf-8", errors="replace").strip().splitlines()
        cls.answer = json.loads(lines[-1]) if code == 0 and lines else {}
        cls.errors = errors.read_text(encoding="utf-8", errors="replace")

    def setUp(self):
        if not self.answer:
            self.fail("the probe did not run: " + self.errors[-3000:])
        self.assertFalse(self.answer["shown"], "never on a screen")

    def test_the_header_leaves_nothing_of_what_its_place_held(self):
        self.assertEqual(self.answer["black"], 0)
        self.assertGreater(self.answer["inked"], 20, "and its headings are in it")

    def test_a_header_paint_inside_the_lists_own_is_left_for_after_it(self):
        self.assertEqual(self.answer["inside"], {"painted": 0, "deferred": 1, "owed": True})
        self.assertEqual(self.answer["outside"], 1)


class SourceTests(unittest.TestCase):
    def test_the_lists_own_paint_draws_its_headers_place_with_its_children_unclipped_until_it_ends(self):
        own = guiscan.member_body("SoftList", "PaintOwn")
        self.assertLess(own.index("ownPaintDepth++;"), own.index("BeginPaintWithChildren(paint, headerBox, out restore)"))
        self.assertLess(own.index("buffer.Render(screen);"), own.index("finally { EndPaintWithChildren(paint, restore); }"))
        self.assertLess(own.index("finally { EndPaintWithChildren(paint, restore); }"), own.index("ownPaintDepth--;"))
        self.assertLess(own.index("ownPaintDepth--;"), own.index("OweHeader();"))
        begin = guiscan.member_body("SoftList", "BeginPaintWithChildren")
        self.assertLess(begin.index("style & ~WS_CLIPCHILDREN"), begin.index("return BeginPaint(Handle, paint);"))
        self.assertNotIn("new IntPtr(style))", begin, "the style put back only once the paint has ended")
        end = guiscan.member_body("SoftList", "EndPaintWithChildren")
        self.assertLess(end.index("EndPaint(Handle, paint)"), end.index("SetWindowLongPtr(Handle, -16, new IntPtr(restore))"))

    def test_a_header_made_to_wait_no_more_by_the_lists_paint_is_made_to_wait_again_after_it(self):
        own = guiscan.member_body("SoftList", "PaintOwn")
        self.assertLess(own.index("ValidateRect(header, IntPtr.Zero);"), own.index("owedHeader = true;"))
        owe = guiscan.member_body("SoftList", "OweHeader")
        self.assertIn("if (!owedHeader || ownPaintDepth > 0) return;", owe)
        self.assertIn("InvalidateRect(header, IntPtr.Zero, false);", owe)
        body = guiscan.type_body("HeaderPaint")
        proc = body[body.index("protected override void WndProc"):body.index("private void Paint()")]
        refused = proc[proc.index("if (list.ownPaintDepth > 0)"):proc.index("Paint();")]
        self.assertLess(refused.index("ValidateRect(Handle, IntPtr.Zero);"), refused.index("list.owedHeader = true;"))
        self.assertNotIn("BeginPaint", refused)

    def test_the_header_paints_its_ground_then_its_columns(self):
        body = guiscan.type_body("HeaderPaint")
        draw = body[body.index("internal void DrawInto("):body.index("private void Paint()")]
        self.assertLess(draw.index("g.FillRectangle(Soft.Fill(list.BackColor)"),
                        draw.index("SendHeaderMessage(Handle, WM_PRINTCLIENT, into, (IntPtr)PRF_CLIENT)"))
        paint = body[body.index("private void Paint()"):]
        self.assertLess(paint.index("BeginPaint(Handle, paint)"), paint.index("DrawInto(buffer.Graphics, size);"))
        self.assertLess(paint.index("DrawInto(buffer.Graphics, size);"), paint.index("buffer.Render(screen);"))
        self.assertLess(paint.index("buffer.Render(screen);"), paint.index("EndPaint(Handle, paint)"))
        created = guiscan.member_body("SoftList", "OnHandleCreated")
        self.assertLess(created.index("headerPaint = HeaderPaint.Attach(this);"),
                        created.index("pinnedHeader = PinnedHeader.Attach(this);"))

    def test_the_lists_own_paint_asks_for_its_headers_place(self):
        own = guiscan.member_body("SoftList", "PaintOwn")
        self.assertIn("BeginPaintWithChildren(paint, headerBox, out restore)", own)
        begin = guiscan.member_body("SoftList", "BeginPaintWithChildren")
        self.assertLess(begin.index("style & ~WS_CLIPCHILDREN"), begin.index("InvalidateRect(Handle, ref place, false);"))
        self.assertLess(begin.index("InvalidateRect(Handle, ref place, false);"), begin.index("BeginPaint(Handle, paint)"))

    def test_the_host_reads_the_lists_bars_again_once_it_has_its_size(self):
        layout = guiscan.member_body("SoftListHost", "OnLayout")
        self.assertLess(layout.index("List.SetBounds(0, 0, rows + beside, tall + below);"),
                        layout.index("if (NativeBar == native && NativeAcross == nativeAcross) break;"))
        self.assertIn("for (int placed = 0; placed < 2; placed++)", layout)


if __name__ == "__main__":
    unittest.main()
