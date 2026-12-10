"""The Dashboard an update or a pick opens comes up on the page the old one stood on.

Taken from Codex Auto Resume's v0.6.27 line, whose live acceptance saw the old Dashboard stand on Pending while its update
ran and the new version's Dashboard come up on the Overview. v0.6.26 passes no page, so an update started by v0.6.26 still
opens on the Overview. From this version on, the Dashboard that starts an update or *Install another version...* passes its
page on, as the word its own reopen writes (`--page=<name>`, PageArgument), to the new window it opens itself once the
bootstrap installed it (OpenNewDashboard, through HandOver.OpenOnce). The other windows of the installation were closed by
the installer and open again where they were from their own records (install.ps1, Open-ClosedDashboard); the setup
program's Finish opens the Dashboard with no page, as it always did.

Read from gui/*.cs through guiscan; nothing is built or started (tests/test_dashboard_not_opened_twice.py starts a
stand-in on the page).
"""
from __future__ import annotations

from pathlib import Path
import re
import unittest

import guiscan

ROOT = Path(__file__).resolve().parents[1]
FORM = "SettingsForm"


def squeeze(text: str) -> str:
    return re.sub(r"\s+", " ", text)


class UpdateReopensOnPageTests(unittest.TestCase):
    def test_the_page_word_is_the_one_the_window_s_own_reopen_writes(self):
        body = squeeze(guiscan.member_body(FORM, "PageArgument"))
        # The reopen's own arguments for the page the window stands on, read for their page word: the standard pages
        # (PageOrder) and, through the reopen's one call of ReopenArgumentsWritten, the advanced edition's.
        self.assertIn("ReopenArguments(currentPage ?? firstPage, null,", body)
        self.assertIn('if (word.StartsWith("--page=", StringComparison.Ordinal)) return word;', body)
        self.assertIn("return null", body)
        reopen = squeeze(guiscan.member_body(FORM, "ReopenArguments"))
        self.assertIn('if (page != null && Array.IndexOf(PageOrder, page) >= 0) arguments.Add("--page=" + page);', reopen)
        self.assertIn("ReopenArgumentsWritten(page, focus, arguments);", reopen)
        # No second way to the word: the point is called by the reopen alone (test_edition_window counts its calls).
        self.assertNotIn("ReopenArgumentsWritten", body)
        self.assertNotIn('Add("--page="', body)

    def test_the_new_dashboard_this_window_opens_is_started_on_the_page(self):
        body = squeeze(guiscan.member_body(FORM, "OpenNewDashboard"))
        self.assertRegex(guiscan.whole(), r"static bool OpenNewDashboard\(string root, string page\)")
        # Asked, looked, then started (HandOver.OpenOnce, gui/HostApp.cs) - with the page.
        self.assertIn("return HandOver.OpenOnce(exe, root, page);", body)
        once = squeeze(guiscan.member_body("HandOver", "OpenOnce"))
        self.assertIn("OpenOnce(string exe, string directory, string arguments)", guiscan.whole())
        self.assertIn("HostApp.StartInFront(exe, arguments, directory)", once)
        self.assertIn("HandOver.OpenOnce(exe, home, null);",
                      (ROOT / "build" / "setup" / "SetupWindow.cs").read_text(encoding="utf-8"))
        for member in ("InstallUpdate", "InstallPick"):
            with self.subTest(member=member):
                self.assertIn("OpenNewDashboard(root, PageArgument())", squeeze(guiscan.member_body(FORM, member)))
        self.assertNotRegex(guiscan.whole(), r"OpenNewDashboard\(root\)")


if __name__ == "__main__":
    unittest.main()
