r"""A failed Install another version... puts back the state copy its own conversion made (taken from Codex Auto
Resume's v0.6.27 line, 2026-12-11).

Restore-AfterFailedPick (scripts/bootstrap.ps1) put back the newest state copy written since the pick began: with
the clock set back, an earlier pick's copy passed that test and sorted first by its later name, so the wrong state
came back. The pick route now lists the copies before its conversion (Get-StateBackupKeys), names the one the
conversion added (Find-NewStateBackup) and hands only that one to the restore (-Backup).

Everything runs the bootstrap's own text against scratch folders and stand-ins: no real installation, no registry,
no running watcher.
"""
from __future__ import annotations

from pathlib import Path
import shutil
import sys
import tempfile
import unittest

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import test_bootstrap_pick_restore as pick_restore  # noqa: E402
import test_installer_v0623_audit as audit  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
BOOTSTRAP = ROOT / "scripts" / "bootstrap.ps1"
BOOTSTRAP_PS1 = BOOTSTRAP.read_text(encoding="utf-8")
ON_WINDOWS = audit.WINDOWS and audit.POWERSHELL.is_file()


def ps(value) -> str:
    return "'" + str(value).replace("'", "''") + "'"


@unittest.skipUnless(ON_WINDOWS, "the bootstrap is PowerShell on Windows")
class ThisRunsCopyIsPutBack(unittest.TestCase):
    """An earlier pick's copy that a clock set back makes look newer is never the one put back."""

    def setUp(self):
        self.root = Path(tempfile.mkdtemp(prefix="aar-pickcopy-"))
        self.addCleanup(shutil.rmtree, self.root, True)
        self.home = self.root / "home"
        (self.home / "app" / "plugin").mkdir(parents=True)
        (self.home / "app" / "plugin" / "plugin.json").write_text('{"version": "0.1.0"}', encoding="utf-8")
        (self.home / "runtime").mkdir()
        (self.home / "runtime" / "python.exe").write_text("synthetic runtime fixture", encoding="utf-8")
        self.config = self.home / "config"
        self.config.mkdir()
        self.state = self.config / "state.sqlite"
        self.state.write_text("the state as it was", encoding="utf-8")
        # An earlier pick's copy, stamped later than this run's clock now reads, and written after this run "began".
        (self.config / "state.v5-backup-20991231T235959Z.sqlite").write_text("an earlier pick's state",
                                                                             encoding="utf-8")

    def restore(self, converts: bool):
        convert = ""
        if converts:
            convert = ("Set-Content -LiteralPath (Join-Path $config 'state.v5-backup-20261211T120000Z.sqlite') "
                       "-Value 'the state as it was' -NoNewline\n")
        body = (pick_restore.STAND_IN +
                "$calls = %s\n$watcherCode = 1\n$config = %s\n"
                "$since = (Get-Date).AddSeconds(-5)\n"
                "$before = Get-StateBackupKeys -Home_ %s\n"
                "%s"
                "Set-Content -LiteralPath (Join-Path $config 'state.sqlite') -Value 'the state converted' -NoNewline\n"
                "$backup = Find-NewStateBackup -Home_ %s -Before $before\n"
                "$answer = Restore-AfterFailedPick -Home_ %s -Installed '0.1.0' -Converted 'converted 3 0 0 0 0' "
                "-Since $since -KeptCopy '' -Backup $backup\n"
                "Write-Output (ConvertTo-Json @{ answer = $answer; backup = $backup; said = @($script:Said) } -Compress)\n"
                % (ps(self.root / "calls.txt"), ps(self.config), ps(self.home), convert, ps(self.home), ps(self.home)))
        code, output = audit.run_ps(body, script=BOOTSTRAP, timeout=180)
        self.assertEqual(code, 0, output)
        return audit.last_json(output)

    def test_the_copy_this_run_made_is_put_back(self):
        answer = self.restore(converts=True)
        self.assertEqual(answer["answer"], "restored")
        self.assertTrue(answer["backup"].endswith("state.v5-backup-20261211T120000Z.sqlite"), answer)
        self.assertEqual(self.state.read_text(encoding="utf-8"), "the state as it was", answer)

    def test_no_copy_of_this_run_puts_nothing_back(self):
        answer = self.restore(converts=False)
        self.assertEqual(answer["backup"], "")
        self.assertEqual(self.state.read_text(encoding="utf-8"), "the state converted", answer)
        self.assertTrue(any("copy taken before the conversion was not found" in line for line in answer["said"]),
                        answer)


class ThePickRouteNamesItsCopy(unittest.TestCase):
    def test_the_pick_route_lists_before_converting_and_names_the_new_copy(self):
        before = BOOTSTRAP_PS1.index("$pickBackupsBefore = Get-StateBackupKeys -Home_ $installHome")
        converted = BOOTSTRAP_PS1.index("$converted = Convert-StateForOlder -Home_ $installHome -To $pickSchema")
        found = BOOTSTRAP_PS1.index("$pickBackup = Find-NewStateBackup -Home_ $installHome -Before $pickBackupsBefore")
        self.assertLess(before, converted)
        self.assertLess(converted, found)
        self.assertIn("-WasStopped:($pickWatcherStopped -eq $true) -Backup $pickBackup", BOOTSTRAP_PS1)


if __name__ == "__main__":
    unittest.main()
