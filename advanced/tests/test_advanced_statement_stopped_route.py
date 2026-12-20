"""What a person's own message meets while Stop near a limit holds, in every catalog's own words.

v0.6.26's statement of reset_message named the route of a conversation the forced stop had paused: the stop's own turn
carried the message (audit4 B5, review4 V1-V5). In Antigravity nothing stops a turn (v0.1.2): the stop holds what this
product sends by itself, and a message a person wrote goes all the same. Both messages' statements say so by the stop's
name, reset_message's says what a limit that lifts early does to it, and none tells of the old route.

    ANTIGRAVITY_AR_EDITION=advanced PYTHONPATH="src;advanced/src;tests" python -m unittest test_advanced_statement_stopped_route
"""
from __future__ import annotations

import json
import unittest

from antigravity_auto_resume_advanced import statement

CATALOGS = sorted(statement.DIRECTORY.glob("*.json"))


def catalog(path):
    return json.loads(path.read_text(encoding="utf-8"))


class StoppedRouteTests(unittest.TestCase):
    def test_there_are_twenty_two(self):
        self.assertEqual(len(CATALOGS), 22)

    def test_every_catalog_says_a_message_goes_past_stop_near_a_limit(self):
        for path in CATALOGS:
            table = catalog(path)
            for key in ("statement.reset_message.risks", "statement.prompt_queue.risks", "page.pair.send_now_pause"):
                with self.subTest(path.name, key=key):
                    self.assertIn(table["name.usage_pause"], table[key])

    def test_every_catalog_names_the_early_look_in_what_reset_message_does(self):
        for path in CATALOGS:
            with self.subTest(path.name):
                table = catalog(path)
                self.assertIn(table["name.early_reset"], table["statement.reset_message.does"])

    def test_no_catalog_tells_of_the_stop_carrying_a_message(self):
        """Nothing stops a turn here, so no choice to go on after the reset stands in what either message does."""
        for path in CATALOGS:
            with self.subTest(path.name):
                table = catalog(path)
                for key in ("statement.reset_message.does", "statement.prompt_queue.does"):
                    self.assertNotIn(table["page.option.wrap_after_reset"], table[key])


if __name__ == "__main__":
    unittest.main()
