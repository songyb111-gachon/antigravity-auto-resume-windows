r"""After an update or another version it installed, the Dashboard opens no second one beside an open one.

Taken from Codex Auto Resume's v0.6.27 line: during Install another version... a Dashboard of the version being put in place
was opened from the Start menu while the Finish page still stood. Moments later the Finish page closed, and the old window
(OpenNewDashboard) started one more Dashboard of that version: two stood exactly on top of each other. The started process
asks an open window to take its start (HandOverTo in Main), but only one already on screen - the Start menu's was still
starting.

Now the old window asks first itself, and where nothing answers, a process running the new installation's very program -
one still starting, or one from before v0.6.20 that answers no open request - is left to show itself: nothing is started.

The stand-in is a program of the test's own, copied in as a scratch installation's AntigravityAutoResumeSettings.exe:
started with no arguments, as OpenNewDashboard starts the Dashboard, it only writes a mark beside itself and ends; started by
the test it is the Dashboard that is open - a window off every screen, never activated, answering the open request as the
window does and writing down each one, or (`silent`) a process with no window at all. The compiled window's OpenNewDashboard
is called through reflection from a PowerShell process. No real Dashboard is started or asked.
"""
from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import unittest

import guiscan

CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)

STAND_IN = r"""
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

static class StandInProgram
{
    [STAThread]
    static int Main(string[] args)
    {
        string here = AppDomain.CurrentDomain.BaseDirectory;
        // Started as a Dashboard is opened: with no arguments, or with the page an update's window stood on.
        if (args.Length == 0 || args[0].StartsWith("--page=", StringComparison.Ordinal))
        {
            File.WriteAllText(Path.Combine(here, "started-" + Process.GetCurrentProcess().Id + ".txt"),
                              args.Length == 0 ? "started" : string.Join(" ", args));
            return 0;
        }
        if (args[0] == "silent") { Thread.Sleep(120000); return 0; }
        Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException);
        try { Application.Run(new StandIn(args[1], args[2])); return 0; }
        catch (Exception) { return 3; }
    }
}

sealed class StandIn : Form
{
    [StructLayout(LayoutKind.Sequential)]
    struct CopyData { public IntPtr Data; public int Size; public IntPtr Bytes; }

    readonly string record, ready;
    readonly System.Windows.Forms.Timer life = new System.Windows.Forms.Timer();

    internal StandIn(string record, string ready)
    {
        this.record = record;
        this.ready = ready;
        FormBorderStyle = FormBorderStyle.None;
        // No ShowInTaskbar = false: WinForms gives such a form a hidden owner, and only unowned windows are asked. The
        // tool-window style keeps it off the taskbar.
        StartPosition = FormStartPosition.Manual;
        Location = new System.Drawing.Point(-32000, -32000);
        Size = new System.Drawing.Size(1, 1);
        life.Interval = 120000;
        life.Tick += delegate { try { Close(); } catch (Exception) { Environment.Exit(4); } };
        life.Start();
    }

    protected override bool ShowWithoutActivation { get { return true; } }

    protected override CreateParams CreateParams
    {
        get { CreateParams made = base.CreateParams; made.ExStyle |= 0x80 | 0x08000000; return made; }
    }

    protected override void OnShown(EventArgs e)
    {
        base.OnShown(e);
        try { File.WriteAllText(ready, "shown"); } catch (Exception) { Environment.Exit(5); }
    }

    protected override void WndProc(ref Message m)
    {
        try
        {
            if (m.Msg == 0x004A && m.LParam != IntPtr.Zero)
            {
                var copy = (CopyData)Marshal.PtrToStructure(m.LParam, typeof(CopyData));
                if (copy.Data.ToInt64() == 0x41415250)
                {
                    string text = copy.Size > 0 ? Marshal.PtrToStringUni(copy.Bytes, copy.Size / 2) : "";
                    File.AppendAllText(record, "<" + text + ">\n");
                    m.Result = (IntPtr)0x4F50454E;
                    return;
                }
            }
        }
        catch (Exception) { Environment.Exit(6); }
        base.WndProc(ref m);
    }
}
"""

OPEN = r"""
$ErrorActionPreference = 'Stop'
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$any = [Reflection.BindingFlags]'Static,NonPublic,Public'
$form = $assembly.GetType('AntigravityAutoResume.SettingsForm', $true)
$call = [object[]]::new(2); $call[0] = [string]$env:CAR_ROOT; $call[1] = $null
if ($env:CAR_PAGE) { $call[1] = [string]$env:CAR_PAGE }
[bool]$form.GetMethod('OpenNewDashboard', $any).Invoke($null, $call)
"""


@unittest.skipUnless(os.name == "nt" and CSC.is_file() and POWERSHELL.is_file(), "needs Windows, its compiler and PowerShell")
class NotOpenedTwiceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        work = Path(cls.folder.name)
        cls.exe = work / "window" / "AntigravityAutoResumeSettings.exe"
        cls.exe.parent.mkdir()
        references = ["/reference:System.dll", "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll"]
        subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(cls.exe), *references,
                        *[str(path) for path in guiscan.sources()]],
                       check=True, capture_output=True, timeout=300, creationflags=NO_WINDOW)
        source = work / "standin.cs"
        source.write_text(STAND_IN, encoding="utf-8")
        built = work / "standin.exe"
        subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(built), *references,
                        str(source)], check=True, capture_output=True, timeout=300, creationflags=NO_WINDOW)
        # A scratch installation whose Dashboard is the stand-in.
        cls.root = work / "home"
        cls.root.mkdir()
        cls.dashboard = cls.root / "AntigravityAutoResumeSettings.exe"
        shutil.copyfile(built, cls.dashboard)
        cls.script = work / "open.ps1"
        cls.script.write_text(OPEN, encoding="utf-8")

    @classmethod
    def tearDownClass(cls):
        # A stand-in OpenNewDashboard started writes its mark and ends, but the last test can end while it is still
        # ending, and Windows refuses to delete a program that runs (a CI runner, 2026-12-11). It ends on its own;
        # the folder is removed once it has.
        deadline = time.monotonic() + 30
        while True:
            try:
                cls.folder.cleanup()
                return
            except PermissionError:
                if time.monotonic() >= deadline:
                    raise
                time.sleep(0.25)

    def setUp(self):
        for mark in self.root.glob("started-*.txt"):
            mark.unlink()
        self.running = None

    def tearDown(self):
        if self.running is not None and self.running.poll() is None:
            self.running.kill()
            self.running.wait(10)

    def open_new_dashboard(self, page=None):
        result = subprocess.run([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                                 "-File", str(self.script)], capture_output=True, text=True, encoding="utf-8",
                                errors="replace", timeout=120,
                                env=dict(self.environment(), CAR_EXE=str(self.exe), CAR_ROOT=str(self.root),
                                         **({"CAR_PAGE": page} if page else {})),
                                creationflags=NO_WINDOW)
        self.assertEqual(result.returncode, 0, result.stderr[-2000:])
        return result.stdout.strip() == "True"

    @staticmethod
    def environment():
        return {name: value for name, value in os.environ.items() if name.upper() != "CAR_PAGE"}

    def started(self, wait):
        deadline = time.monotonic() + wait
        while True:
            marks = list(self.root.glob("started-*.txt"))
            if marks or time.monotonic() >= deadline:
                return len(marks)
            time.sleep(0.1)

    def run_open_one(self, *args):
        """The Dashboard that is open: the stand-in, started by this test and left running until the test ends."""
        self.running = subprocess.Popen([str(self.dashboard), *args], creationflags=NO_WINDOW)

    def test_with_none_open_it_starts_the_new_dashboard(self):
        self.assertTrue(self.open_new_dashboard())
        self.assertEqual(self.started(10), 1)
        self.assertEqual([mark.read_text(encoding="utf-8") for mark in self.root.glob("started-*.txt")], ["started"])

    def test_the_new_dashboard_is_started_on_the_page_the_old_one_stood_on(self):
        # Taken from Codex Auto Resume's v0.6.27 line: an update or a pick the window ran itself opens the new
        # Dashboard on its page (PageArgument, tests/test_update_reopens_on_page.py).
        self.assertTrue(self.open_new_dashboard("--page=pending"))
        self.assertEqual(self.started(10), 1)
        self.assertEqual([mark.read_text(encoding="utf-8") for mark in self.root.glob("started-*.txt")],
                         ["--page=pending"])

    def test_an_open_window_comes_forward_and_none_is_started(self):
        record = Path(self.folder.name) / "asked.txt"
        ready = Path(self.folder.name) / "ready.txt"
        for path in (record, ready):
            if path.exists():
                path.unlink()
        self.run_open_one("window", str(record), str(ready))
        deadline = time.monotonic() + 20
        while not ready.exists() and time.monotonic() < deadline:
            time.sleep(0.1)
        self.assertTrue(ready.exists(), "the stand-in's window was not shown")
        self.assertTrue(self.open_new_dashboard())
        self.assertEqual(self.started(2), 0, "a second Dashboard was started beside the open one")
        self.assertEqual(record.read_text(encoding="utf-8").splitlines(), ["<>"])

    def test_one_still_starting_or_older_without_an_answer_starts_none(self):
        # Running the installation's program with no window to ask: still starting, or a version from
        # before v0.6.20, which answers no open request.
        self.run_open_one("silent")
        time.sleep(0.5)
        self.assertIsNone(self.running.poll())
        self.assertTrue(self.open_new_dashboard())
        self.assertEqual(self.started(2), 0, "a second Dashboard was started beside the one running")


class NotOpenedTwiceSourceTests(unittest.TestCase):
    def test_it_asks_and_looks_before_it_starts_one(self):
        # The ask-then-look-then-start lives in gui/HostApp.cs (HandOver.OpenOnce), which the setup program's Finish
        # compiles too (tests/test_setup_finish_opens_once.py).
        self.assertIn("return HandOver.OpenOnce(exe, root, page);", guiscan.member_body("SettingsForm", "OpenNewDashboard"))
        body = guiscan.member_body("HandOver", "OpenOnce")
        start = body.index("HostApp.StartInFront(exe, arguments, directory)")
        self.assertLess(body.index('To(exe, "")'), start)
        self.assertLess(body.index("RunsAlready(exe)"), start)

    def test_it_looks_for_that_very_program_in_other_processes(self):
        body = guiscan.member_body("HandOver", "RunsAlready")
        self.assertIn("process.Id != own", body)
        self.assertIn("SameFile(ProgramOf(process.Id)), target, StringComparison.OrdinalIgnoreCase", body)


if __name__ == "__main__":
    unittest.main()
