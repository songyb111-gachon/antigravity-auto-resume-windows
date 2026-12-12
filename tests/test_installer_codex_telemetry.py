"""The installer runs the bundled plugin helper with narrowly scoped arguments and environment."""
from __future__ import annotations

import ctypes
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
INSTALL_PS1 = (ROOT / "build" / "install" / "install.ps1").read_text(encoding="utf-8")
POWERSHELL = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)

STAND_IN = """
function Start-Process {
    param($FilePath, $ArgumentList, [switch]$NoNewWindow, [switch]$Wait, [switch]$PassThru,
          $RedirectStandardOutput, $RedirectStandardError)
    [IO.File]::WriteAllText($seen, (@($FilePath, $ArgumentList, [string]$NoNewWindow,
        [string]$env:ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES, [string]$env:OTEL_SDK_DISABLED) -join "`n"))
    return [pscustomobject]@{ ExitCode = 0 }
}
"""


def function_text(name: str) -> str:
    found = re.search(r"^function %s \{.*?^\}\r?$" % re.escape(name), INSTALL_PS1, re.M | re.S)
    if found is None:
        raise AssertionError("install.ps1 has no function %s" % name)
    return found.group(0)


def split_command_line(line: str) -> list[str]:
    """The arguments a program gets from `line`, as Windows' CommandLineToArgvW reads them."""
    count = ctypes.c_int()
    parse = ctypes.windll.shell32.CommandLineToArgvW
    parse.restype = ctypes.POINTER(ctypes.c_wchar_p)
    parse.argtypes = [ctypes.c_wchar_p, ctypes.POINTER(ctypes.c_int)]
    found = parse("program.exe " + line, ctypes.byref(count))
    try:
        return [found[i] for i in range(1, count.value)]
    finally:
        ctypes.windll.kernel32.LocalFree(found)


@unittest.skipUnless(sys.platform == "win32", "the installer is Windows PowerShell")
class InstallerPluginProcessTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.folder = Path(self.temp.name)
        self.seen = self.folder / "seen.txt"

    def invoke(self, action) -> tuple[list[str], list[str], str]:
        source = ("Set-StrictMode -Version 2.0\n$ErrorActionPreference = 'Stop'\n" +
                  function_text("Quote-Argument") + "\n" + function_text("Invoke-AntigravityPlugin") + "\n" +
                  STAND_IN + "\n$script:ProgressLines = $true\n"
                  "$seen = '%s'\n$env:OTEL_SDK_DISABLED = 'kept'\n" % str(self.seen).replace("'", "''") +
                  "$done = Invoke-AntigravityPlugin 'bundled python.exe' 'path with spaces\\plugin_setup.py' '%s' -Force\n"
                  % action +
                  "Write-Host ('code=' + $done)\n"
                  "Write-Host ('after=[' + [string]$env:ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES + ']')\n")
        path = self.folder / "probe.ps1"
        path.write_text(source, encoding="utf-8-sig")
        done = subprocess.run([POWERSHELL, "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
                               "-File", str(path)], capture_output=True, encoding="locale", errors="replace",
                              timeout=120, creationflags=NO_WINDOW)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertIn("code=0", done.stdout)
        executable, line, *environment = self.seen.read_text(encoding="utf-8").split("\n")
        self.assertEqual(executable, "bundled python.exe")
        return split_command_line(line), environment, done.stdout

    def test_plugin_setup_uses_the_bundled_runtime_with_remote_debugging_disabled(self):
        arguments, options, _ = self.invoke("install")
        self.assertEqual(arguments, ["-X", "disable-remote-debug", "-I", "-B",
                                     "path with spaces\\plugin_setup.py", "antigravity-plugin", "install", "--force"])
        self.assertEqual(options[0], "True", "must not open a console window")

    def test_progress_is_scoped_to_plugin_install_and_telemetry_is_untouched(self):
        for action, progress in (("install", "1"), ("check", ""), ("remove", "")):
            with self.subTest(action=action):
                _, options, said = self.invoke(action)
                self.assertEqual(options[1:], [progress, "kept"])
                self.assertIn("after=[]", said)


if __name__ == "__main__":
    unittest.main()
