"""The installer's closing summary reports the Desktop health check's result."""
from __future__ import annotations

import unittest

from test_doctor_closed_app import DoctorCase
from antigravity_auto_resume.antigravity.paths import summaries_db


PROBLEM = "The health check reported a problem"


class SetupsLastWordTests(DoctorCase):
    """install.ps1's closing block, lifted from the health check to the last word, with its setup answering the
    doctor's exit code from the doctor just run here."""

    def last_words(self):
        from test_installer import VOICE, block
        from test_setup_words import INSTALL, RepairIsToldFromUpdateTests, run_powershell
        code, out = self.doctor()
        problem = next((line for line in out.splitlines() if line.startswith("health check     : problem - ")), "")
        stubs = ("function Invoke-Setup { param([string[]]$Arguments)\n"
                 "    $code = if ($Arguments[0] -eq 'doctor') { %d } else { 0 }\n"
                 "    $script:SetupLines = @('%s')\n"
                 "    $global:LASTEXITCODE = $code; return $code }\n" % (code, problem.replace("'", "''"))
                 + "function Open-ClosedDashboard { param([switch]$Updated) }\n")
        script = ("$script:Failed = $false\n$upgrade = $true\n$repair = $true\n$watcherUnconfirmed = $false\n"
                  "$previousWatcherStillRunning = $false\n"
                  + block(INSTALL.read_text(encoding="utf-8"), RepairIsToldFromUpdateTests.START,
                          RepairIsToldFromUpdateTests.END))
        return run_powershell(VOICE + stubs + script), out

    def test_an_available_desktop_home_ends_on_the_ok_line(self):
        said, out = self.last_words()
        self.assertNotIn(PROBLEM, said, out)
        lines = [line for line in said.splitlines() if line.strip()]
        self.assertEqual(lines[1:3], ["Repaired. Your settings and pending recoveries were kept.",
                                      "Recommended settings are already on. Nothing else to do."], said)

    def test_unreadable_desktop_history_warns(self):
        summaries_db(self.desktop).write_bytes(b"not a database")
        said, _out = self.last_words()
        self.assertIn("[!]  " + PROBLEM, said)
        self.assertIn("local history : FAIL (DatabaseError)", said)



if __name__ == "__main__":
    unittest.main()
