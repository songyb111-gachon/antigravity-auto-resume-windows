# ADVANCED-EDITION-CODE: in the advanced edition's tree, never the standard one's.
"""Every command the Dashboard's advanced pages send is one the installed product answers, or belongs to a capability it does
not offer.

Find a conversation was offered with Queue messages for later while its command did not pass (surfaces.DESKTOP_COMMANDS): the
window said that the list could not be read, every time (the acceptance of 0.1.2, 2026-12-26)."""
from __future__ import annotations

from pathlib import Path
import re
import unittest

from antigravity_auto_resume_advanced import registry, surfaces
from antigravity_auto_resume_advanced.vocabulary import BridgeCommand

GUI = Path(__file__).resolve().parents[1] / "gui"
# Whose cards alone send them.
OF = {"advanced-account": "account_switch", "advanced-accounts": "account_auto_switch", "advanced-chat": "codex_chat",
      "advanced-credit-now": "reset_credit", "advanced-feed": "status_feed", "advanced-keep-going": "keep_going",
      "advanced-rule": "structured_rules", "advanced-samples": "unknown_failure_budget", "advanced-steer": "steer_send",
      "advanced-wording": "usage_wrap_up"}


class WindowCommandTests(unittest.TestCase):
    def sent(self) -> set:
        known = {str(command) for command in BridgeCommand}
        found = set()
        for source in GUI.glob("*.cs"):
            found |= set(re.findall(r'"(advanced-[a-z-]+)"', source.read_text(encoding="utf-8"))) & known
        return found

    def owner(self, command) -> str | None:
        fits = [prefix for prefix in OF if command == prefix or command.startswith((prefix + "-", prefix + "s"))]
        return OF[max(fits, key=len)] if fits else None

    def test_a_command_that_does_not_pass_is_a_capabilitys_that_is_not_offered(self):
        offered, sent = registry.offered_registry().ids, self.sent()
        self.assertGreater(len(sent), 40, "the window's commands were found")
        for command in sorted(sent - surfaces.DESKTOP_COMMANDS):
            with self.subTest(command=command):
                self.assertIsNotNone(self.owner(command), "the installed product answers nothing to it")
                self.assertNotIn(self.owner(command), offered)

    def test_what_passes_is_a_command_of_the_bridge(self):
        self.assertLessEqual(surfaces.DESKTOP_COMMANDS, {str(command) for command in BridgeCommand})


if __name__ == "__main__":
    unittest.main()
