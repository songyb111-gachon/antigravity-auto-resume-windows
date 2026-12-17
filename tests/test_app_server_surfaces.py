"""The Desktop relay facts and rendering of historical App Server waits.

The CLI and MCP card show the current relay. Records with the old unmatched-server reason still
identify their wait in the popup, tray and panel header.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
for entry in (str(Path(_HERE).parent / "src"), _HERE):
    if entry not in sys.path:
        sys.path.insert(0, entry)

from test_cli import _reset_logging, run_cli  # noqa: E402
from test_mcpui_compat import NODE, page, with_desktop  # noqa: E402
from test_mcpui_v063 import run_javascript  # noqa: E402
from antigravity_auto_resume import l10n, machine, startup  # noqa: E402
from antigravity_auto_resume.antigravity import relay  # noqa: E402
from antigravity_auto_resume.compat import probes  # noqa: E402
from antigravity_auto_resume.runtime.app import App  # noqa: E402
from antigravity_auto_resume.ui import popup, tray  # noqa: E402
from antigravity_auto_resume.ui.popup import model as popup_model  # noqa: E402

ENGLISH = l10n.catalog("en")
NOW = 1_800_000_000.0
RUNNING = {"watcher_running": True, "enabled": True, "watcher": {"running": True, "ticking": True, "engine_state": "verified"},
           "upgrade_pending": False, "pending": 1, "codes": {"waiting_thread": 1}}
OVERLAY = "app_server_unmatched"


class CommandLineTests(unittest.TestCase):
    """Status and doctor report the same relay availability."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.addCleanup(_reset_logging)
        self.home = Path(temp.name) / "home"
        desktop = Path(temp.name) / "desktop"
        desktop.mkdir()
        scratch = {"ANTIGRAVITY_HOME": str(desktop)}
        for stub in (patch.dict(os.environ, scratch), patch.object(App, "watcher_running", return_value=False),
                     patch.object(startup, "current_value", return_value=None),
                     # The Desktop this PC may have running is never looked at: a closed app's relay is no failure.
                     patch.object(probes, "find_desktop", return_value=probes.DesktopFound(None, probes.NONE)),
                     patch.object(startup, "protocol_value", return_value=None)):
            stub.start()
            self.addCleanup(stub.stop)

    def test_a_live_relay_reports_its_identity_in_both_commands(self):
        with patch.object(relay, "relay_status", return_value=("on", (1234, NOW))):
            for command in ("status", "doctor"):
                with self.subTest(command=command):
                    code, out, _err = run_cli("--home", str(self.home), command)
                    self.assertEqual(code, 0, out)
                    self.assertIn("Desktop relay    : on", out)
                    self.assertIn("relay identity   : pid 1234,", out)

    def test_an_off_or_stale_relay_has_no_identity_and_is_no_health_check_failure(self):
        for state in ("off", "stale"):
            with patch.object(relay, "relay_status", return_value=(state, None)):
                for command in ("status", "doctor"):
                    with self.subTest(command=command, state=state):
                        code, out, _err = run_cli("--home", str(self.home), command)
                        self.assertEqual(code, 0, out)
                        self.assertIn("Desktop relay    : " + state, out)
                        self.assertIn("relay identity   : unavailable", out)


class OverlayTests(unittest.TestCase):
    RECORD = {"state": "waiting_for_app", "last_error": OVERLAY}

    def test_a_record_waiting_for_it_carries_it(self):
        self.assertEqual(machine.overlays(self.RECORD), [OVERLAY])
        self.assertEqual(machine.overlays(dict(self.RECORD, last_error="desktop_app_unavailable")), [])

    def test_only_while_the_watcher_would_act_on_it(self):
        self.assertEqual(machine.overlays(self.RECORD, enabled=False), ["paused"])
        self.assertEqual(machine.overlays(self.RECORD, thread_enabled=False), ["thread_disabled"])
        self.assertEqual(machine.overlays(dict(self.RECORD, hold="ask")), ["held"])
        self.assertEqual(machine.overlays(dict(self.RECORD, state="turn_started")), [])


class PopupTests(unittest.TestCase):
    def row(self, *overlays):
        return {"state": "waiting_for_app", "code": "waiting_thread", "category": "usage_limit", "eligible_at": NOW + 60,
                "overlays": list(overlays) or [OVERLAY], "reason": OVERLAY, "interruption_id": "k", "thread_id": "t"}

    def test_the_header_asks_for_a_person_with_the_amber_light(self):
        """The reverse-applied product says Waiting in cyan, as if the watcher were about to act."""
        rows = [self.row()]
        self.assertEqual(popup.activity(RUNNING, rows, NOW), "attention")
        self.assertEqual(popup.light_for(RUNNING, "attention", rows), "attention")
        self.assertTrue(popup_model.icon_attention(RUNNING, rows))

    def test_a_stopped_watcher_keeps_its_grey(self):
        rows = [self.row(OVERLAY, "engine_unavailable")]
        self.assertEqual(popup.light_for(RUNNING, "attention", rows), "idle")

    def test_the_row_says_what_it_waits_for_instead_of_a_countdown(self):
        item = popup.task_item(self.row(), ENGLISH, NOW)
        self.assertEqual(item["status"], ENGLISH["overlay." + OVERLAY])
        self.assertEqual(item["tone"], "warning")
        self.assertFalse(item["at_zero"])


class IconTests(unittest.TestCase):
    class Store:
        def __init__(self, *rows, disabled=()):
            self.rows, self.disabled = rows, disabled

        def pending(self):
            return list(self.rows)

        def settings(self):
            return {"enabled": True}

        def failure_marks(self):
            return {"failed_at": None, "started_at": None, "unconfirmed_at": None}

        def disabled_threads(self):
            return set(self.disabled)

    RECORD = {"state": "waiting_for_app", "last_error": OVERLAY, "hold": None, "thread_id": "t", "next_retry_at": NOW + 60,
              "reset_at": None, "not_before": None}

    def test_the_icon_asks_for_attention_as_the_headers_do(self):
        snapshot = tray.snapshot_from(self.Store(self.RECORD), NOW)
        self.assertEqual(snapshot["unmatched"], 1)
        self.assertEqual(popup.snapshot_activity(snapshot, NOW), "attention")
        self.assertEqual(tray.icon_state(snapshot), "attention")

    def test_under_a_pause_and_for_a_conversation_switched_off_it_does_not(self):
        snapshot = tray.snapshot_from(self.Store(self.RECORD), NOW)
        self.assertEqual(popup.snapshot_activity(dict(snapshot, enabled=False), NOW), "paused")
        off = tray.snapshot_from(self.Store(self.RECORD, disabled=("t",)), NOW)
        self.assertEqual(off["unmatched"], 0)
        self.assertEqual(popup.snapshot_activity(off, NOW), "waiting")

    def test_any_other_waiting_record_is_as_it_was(self):
        snapshot = tray.snapshot_from(self.Store(dict(self.RECORD, last_error="desktop_app_unavailable")), NOW)
        self.assertEqual((snapshot["unmatched"], popup.snapshot_activity(snapshot, NOW)), (0, "waiting"))


class CatalogTests(unittest.TestCase):
    def test_the_historical_wait_overlay_still_has_words_in_every_language(self):
        for locale in l10n.LOCALES:
            self.assertTrue(l10n.catalog(locale)["overlay." + OVERLAY].strip(), locale)


@unittest.skipUnless(NODE, "needs Node to run the panel's own code")
class PanelCardTests(unittest.TestCase):
    ROW = {"interruption_id": "a" * 64, "thread_id": "0a1b2c3d-0001-7000-8000-000000000001", "state": "waiting_for_app",
           "code": "waiting_thread", "category": "usage_limit", "eligible_at": None, "overlays": [OVERLAY]}

    def test_the_desktop_relay_card_reports_live_facts_even_with_a_historical_wait(self):
        for state, reachable in (("on", True), ("off", False), ("stale", False)):
            with self.subTest(state=state):
                data = with_desktop(relay=state, relay_reachable=reachable)
                data["pending"] = [self.ROW]
                seen = page(data)
                self.assertEqual(seen["chip"], ENGLISH["desktop.relay." + state])
                self.assertEqual(seen["callout"], [])


@unittest.skipUnless(NODE, "needs Node to run the panel's own code")
class PanelHeaderTests(unittest.TestCase):
    def test_the_header_names_the_cause_and_never_says_the_watcher_is_not_responding(self):
        rows = [{"state": "waiting_for_app", "code": "waiting_thread", "eligible_at": NOW + 60, "overlays": [OVERLAY]}]
        word, light, cause, facts, chip = run_javascript(
            ["t", "fill", "activity", "due", "checkingRow", "attentionCause", "lightFor", "clockTime", "stoppedFact",
             "heroFacts", "tone"], """
          S = %s;
          var now = %s, status = %s, rows = %s;
          var word = activity(status, rows, now, now);
          process.stdout.write(JSON.stringify([word, lightFor(status, word, rows), attentionCause(status, rows),
                                               heroFacts(status, word, rows), tone('app_server_unmatched')]));
        """ % (json.dumps(ENGLISH), json.dumps(NOW), json.dumps(RUNNING), json.dumps(rows)))
        self.assertEqual((word, light, cause), ("attention", "attention", OVERLAY))
        self.assertEqual(facts[0], ENGLISH["overlay." + OVERLAY])
        self.assertEqual(chip, "warning")


if __name__ == "__main__":
    unittest.main()
