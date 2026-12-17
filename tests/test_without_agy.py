"""What is not continued without Antigravity's `agy` command line, and that the product says so.

`agy usage --json` is the only live quota reading there is, and a stop for a temporary error (a rate limit, a server error,
a timeout) is continued only on a live reading that shows quota left (the maintainer, 2026-12-13: an unreadable reading
sends nothing). A usage limit's stop is continued after its own recorded reset, with `agy` or without. An earlier limit's
reset having passed used to open the pool for a temporary stop too; it is no word on the quota now.

Said in one sentence of the catalogs (desktop.agy_missing): by the health check, at the end of setup, on the setup window's
Finish page, and on the Dashboard's Diagnostics card (tests/test_gui_compat.py).
"""
from __future__ import annotations

from contextlib import closing
import json
import os
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
for entry in (str(Path(_HERE).parent / "src"), _HERE):
    if entry not in sys.path:
        sys.path.insert(0, entry)

from antigravity_auto_resume import config, l10n  # noqa: E402
from antigravity_auto_resume.antigravity import quota, usage  # noqa: E402
from antigravity_auto_resume.domain import pools  # noqa: E402
from codexsim import RESET  # noqa: E402
from test_engine import EngineCase, T1, TURN_A  # noqa: E402
import test_doctor_closed_app as doctor_cases  # noqa: E402  the module: its TestCase named here would run again
from test_installer import block  # noqa: E402
import test_installer_left_stopped as left_stopped  # noqa: E402
from test_installer_left_stopped import INSTALL  # noqa: E402
from test_installer_started_again import FLOW, LOCALES, PROBE, SETUP_WINDOW, WINDOW, catalog  # noqa: E402
from test_installer_window import CSC, POWERSHELL, _build, _powershell  # noqa: E402

KEY = "desktop.agy_missing"
ENGLISH = l10n.catalog("en")[KEY]
GEMINI = pools.POOL_GEMINI


def reading(now, *, live, reset=None):
    """usage.probe_usage's answer for one pool with a passed (or no) quota stop and `live`'s reading, or none."""
    entry = usage._combined(reset, quota.unread(quota.AGY_MISSING)[GEMINI] if live is None else live, now)
    return {"pools": {GEMINI: entry, pools.POOL_CLAUDE_GPT: {"available": None, "reason": "quota_stop_unknown"}},
            "ai_credits_safe": True}


class PoolTests(unittest.TestCase):
    """domain/pools.py, over what antigravity/usage.py answers."""

    def test_a_passed_reset_opens_the_pool_for_the_limits_own_stop_alone(self):
        snapshot = reading(RESET + 60, live=None, reset=RESET)
        self.assertIs(pools.pool_usage(snapshot, GEMINI)["available"], True)
        self.assertEqual(pools.pool_usage(snapshot, GEMINI, live_only=True),
                         {"available": None, "reset_at": None, "pool": GEMINI, "reason": quota.AGY_MISSING})

    def test_a_live_reading_opens_it_for_both_and_a_limit_still_ahead_for_neither(self):
        found = {"available": True, "reset_at": None}
        for live_only in (False, True):
            with self.subTest(live_only=live_only):
                open_ = pools.pool_usage(reading(RESET + 60, live=found, reset=RESET), GEMINI, live_only=live_only)
                self.assertIs(open_["available"], True)
                held = pools.pool_usage(reading(RESET - 60, live=found, reset=RESET), GEMINI, live_only=live_only)
                self.assertEqual((held["available"], held["reset_at"]), (False, RESET))


class EngineTests(EngineCase):
    def waiting(self, stop):
        stop(T1, TURN_A)
        self.h.backend.loaded_map[T1] = "loaded"
        self.h.tick()
        with closing(sqlite3.connect(self.h.store.path)) as db:
            db.execute("UPDATE interruptions SET conversation_pool=?, blocked_pool=?", (GEMINI, GEMINI))
            db.commit()

    def sent(self):
        return [thread for thread, _ in self.h.backend.send_calls]

    def test_without_agy_a_temporary_stop_waits_and_goes_on_once_a_reading_shows_quota(self):
        self.waiting(self.h.home.fail_transient)
        self.h.backend.usage = lambda: reading(self.h.now, live=None, reset=self.h.now - 60)
        for _ in range(3):
            self.h.tick(advance=7200.0)
        row = self.h.record(T1)
        self.assertEqual((row["state"], row["last_error"]), ("waiting_for_usage", "usage_unknown"))
        self.assertEqual(self.sent(), [])
        self.h.backend.usage = lambda: reading(self.h.now, live={"available": True, "reset_at": None},
                                               reset=self.h.now - 60)
        self.h.tick(advance=7200.0)
        self.assertEqual(self.sent(), [T1])

    def test_without_agy_a_usage_limits_stop_is_continued_after_its_reset(self):
        self.waiting(self.h.home.fail_usage)
        self.h.backend.usage = lambda: reading(self.h.now, live=None, reset=RESET)
        self.h.tick(advance=RESET - self.h.now + 600.0)
        self.assertEqual(self.sent(), [T1])


class HealthCheckTests(doctor_cases.DoctorCase):
    def test_the_health_check_says_it_where_agy_is_not_found_and_calls_it_no_problem(self):
        agy = self.home / "agy.exe"
        with patch.dict(os.environ, {config.ENV_AGY_EXE: str(agy)}):
            code, said = self.doctor()
            self.assertIn("Quota CLI (agy)  : not found\n                   " + ENGLISH, said)
            self.assertEqual(code, 0, said)
            agy.write_bytes(b"")
            self.assertNotIn(ENGLISH, self.doctor()[1])


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class SetupTests(unittest.TestCase):
    """install.ps1's last word, run with its setup stubbed, and the Finish page that reads it, in every catalog."""

    run_script = left_stopped.LastWordTests.run_script

    def last_word(self, agy, *, upgrade=False):
        line = "Quota CLI (agy)  : " + ("found" if agy else "not found")
        # The look at the watcher after the health check replaces the lines setup last said, as it really does.
        stubs = ("function Invoke-Setup { param([string[]]$Arguments)\n"
                 "    $script:SetupLines = @(if ($Arguments[0] -eq 'doctor') { '%s' })\n"
                 "    $global:LASTEXITCODE = 0; return 0 }\n"
                 "function Open-ClosedDashboard { param([switch]$Updated) }\n" % line)
        done = self.run_script("$script:Failed = $false\n$upgrade = $%s\n$repair = $false\n$watcherUnconfirmed = $true\n"
                               "$previousWatcherStillRunning = $false\n$watcherLeftStopped = $false\n"
                               "$watcherStartedAgain = $false\n" % ("true" if upgrade else "false") + stubs
                               + block(INSTALL.read_text(encoding="utf-8"), "    Step 'Checking the installation'",
                                       "    exit 0\n} finally {"))
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        return done.stdout

    def test_setup_says_it_at_the_end_only_where_agy_is_not_found(self):
        said = self.last_word(False).splitlines()
        self.assertIn(ENGLISH, said)
        self.assertGreater(said.index(ENGLISH), said.index("Recommended settings are already on. Nothing else to do."))
        self.assertNotIn(ENGLISH, self.last_word(True))
        self.assertEqual(said[-2:], ['To change anything: ask in Antigravity "open auto resume settings",',
                                     "or use Start Menu > Antigravity Auto Resume."])

    def test_the_finish_page_shows_it_in_every_language(self):
        marker = 'internal const string NoAgyLine = "'
        start = FLOW.index(marker) + len(marker)
        line = FLOW[start:FLOW.index('";', start)]
        self.assertTrue(ENGLISH.startswith(line))
        self.assertIn('Say("%s", "%s")' % (KEY, ENGLISH), WINDOW, "the fallback is the English catalog's")
        self.assertIn("InstallerFlow.NoAgyLine", SETUP_WINDOW, "the layout audit lays it out")
        work = Path(tempfile.mkdtemp(prefix="installer-without-agy-"))
        self.addCleanup(shutil.rmtree, work, True)
        said = {"again": self.last_word(False), "plain": self.last_word(True), "left": ""}
        said.update(again_repair="", left_repair="")
        result = _powershell(PROBE, work, 900, CAR_EXE=str(_build(work)), CAR_SAID=json.dumps(said),
                             CAR_EN=str(LOCALES / "en.json"), CAR_LOCALES=str(LOCALES))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        found = json.loads(result.stdout)["locale"]
        self.assertEqual(sorted(found), sorted(l10n.LOCALES))
        for locale, pages in found.items():
            with self.subTest(locale=locale):
                self.assertIn(catalog(locale)[KEY], pages["again"]["rows"])
                self.assertNotIn(catalog(locale)[KEY], pages["plain"]["rows"])


if __name__ == "__main__":
    unittest.main()
