"""Setup recognizes a running Antigravity relay without discovering or launching an app."""
from __future__ import annotations

from pathlib import Path
import sys
import tempfile
import unittest

from test_installer_uninstall_retry import STRICT, VOICE, block, ps_literal, run_probe


@unittest.skipUnless(sys.platform == "win32", "the installer is Windows PowerShell")
class RelayHolderTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.home = self.folder / "installation [one]"
        self.pythonw = self.home / "runtime" / "pythonw.exe"
        self.pythonw.parent.mkdir(parents=True)
        self.pythonw.write_bytes(b"inert fixture")

    def probe(self, mode, command=None, other=False):
        source = STRICT + VOICE + block("function Test-AntigravityRelayHolder", "function Invoke-AntigravityPlugin")
        source += "$OwnedHome = %s\n$RunDir = Join-Path $OwnedHome runtime\n" % ps_literal(self.home)
        exe = self.folder / "other installation" / "runtime" / "pythonw.exe" if other else self.pythonw
        source += "$script:Fixtures = @(%s)\n" % (
            "[pscustomobject]@{Name = 'pythonw.exe'; ProcessId = 222; ExecutablePath = %s; CommandLine = %s}"
            % (ps_literal(exe), ps_literal(command)) if command else "")
        source += (
            "function Get-CimInstance { [CmdletBinding()] param($Class, $Filter) $script:Fixtures }\n"
            "function Get-InstallationHolder { return ,$script:Fixtures }\n"
            "function Get-OwnedDashboardProcess { return ,@() }\n"
            "function Restore-InterruptedCopy { Write-Host 'reached copy' }\n"
            "function Stop-Process { throw 'Setup tried to kill a process' }\n"
            "$Journal = 'fixture'\n"
        )
        if mode == "upgrade":
            source += block("if (Test-Path -LiteralPath (Join-Path $RunDir 'pythonw.exe')", "function Open-ClosedDashboard")
        else:
            source += block("    $blockers = Get-UninstallBlocker", "    if (Test-Path -LiteralPath $Python)")
            source += "Write-Host 'reached removal'\n"
        return run_probe(self.folder, source)

    def test_upgrade_and_uninstall_wait_for_the_relay_then_can_be_retried(self):
        relay = '"%s" -I -B run_relay.py "app src"' % self.pythonw
        # The server of the plugin's tools and panel, with its script's path quoted as Windows needs and without.
        server = '"%s" -I -B -X disable-remote-debug "C:\\a b\\mcp\\run_mcp.py" "app src" --home "C:\\a b"' % self.pythonw
        plain = '%s -I -B -X disable-remote-debug C:\\ab\\mcp\\run_mcp.py C:\\src --home C:\\ab' % "pythonw.exe"
        for mode, next_step, command in (("upgrade", "copy", relay), ("uninstall", "removal", relay),
                                         ("upgrade", "copy", server), ("uninstall", "removal", plain)):
            with self.subTest(mode=mode, command=command):
                held = self.probe(mode, command)
                self.assertEqual(held.returncode, 1, held.stdout + held.stderr)
                self.assertIn("Close Antigravity", held.stdout)
                self.assertNotIn("reached " + next_step, held.stdout)
                self.assertEqual(self.pythonw.read_bytes(), b"inert fixture")
                free = self.probe(mode)
                self.assertEqual(free.returncode, 0, free.stdout + free.stderr)
                self.assertIn("reached " + next_step, free.stdout)

    def test_upgrade_spares_a_watcher_and_a_relay_from_another_installation(self):
        for command, other in (("pythonw.exe -I -B watcher_launcher.py", False),
                               ("pythonw.exe -I -B -X disable-remote-debug C:\\x\\run_mcp.py", False),
                               ("pythonw.exe -I -B run_relay.py", True)):
            with self.subTest(command=command):
                done = self.probe("upgrade", command, other)
                self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
                self.assertIn("reached copy", done.stdout)


if __name__ == "__main__":
    unittest.main()
