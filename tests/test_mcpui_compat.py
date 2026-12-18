"""The settings panel draws current Desktop facts from the MCP status, with the Desktop compatibility data's word for
the Desktop version and the data in force (the maintainer, 2026-12-14). It shows them; it never refreshes them."""
from __future__ import annotations

import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))
sys.path.insert(0, str(ROOT / "tests"))

from antigravity_auto_resume import control, l10n, mcpserver      # noqa: E402
from antigravity_auto_resume.mcp import panel as mcpui                        # noqa: E402
from test_mcpui_v063 import declared                                          # noqa: E402
from test_mcpui_v064 import run_page, say, snapshot                          # noqa: E402

NODE = shutil.which("node")
ENGLISH = l10n.catalog("en")
# Node is started through subprocess.run, which the registry's fixture replaces with its fake Codex.
REAL_RUN = subprocess.run

# What the page shows of the card, read back out of the stand-in document.
LOOK = r"""
function compatCard() {
  return ROOT_NODE.all(function (n) { return n.tagName === 'details' && n.classList.contains('compat'); })[0] || null;
}
function look() {
  var card = compatCard();
  if (!card) return null;
  var summary = card.children[0];
  var chip = summary.all(function (n) { return n.classList.contains('chip'); })[0];
  var rows = card.all(function (n) { return n.tagName === 'li'; }).map(function (li) {
    var label = li.all(function (n) { return n.classList.contains('setting-label'); })[0];
    var state = li.all(function (n) { return n.classList.contains('chip'); })[0];
    return [label.textContent, state.textContent, state.className];
  });
  return {open: card.open, title: summary.children[0].textContent, chip: chip.textContent, tone: chip.className,
          meta: (card.all(function (n) { return n.classList.contains('compat-meta'); })[0] || {}).textContent,
          callout: card.all(function (n) { return n.classList.contains('callout'); }).map(function (n) { return n.textContent; }),
          rows: rows,
          legend: card.all(function (n) { return n.parentNode && n.parentNode.classList.contains('compat-legend'); })
                      .map(function (n) { return n.textContent; }),
          hint: card.all(function (n) { return n.classList.contains('compat-data'); }).map(function (n) { return n.textContent; }),
          pointer: card.all(function (n) { return n.classList.contains('compat-reported'); })
                       .map(function (n) { return [n.tagName, n.className, n.textContent]; }),
          buttons: card.all(function (n) { return n.tagName === 'button' || n.tagName === 'input'; }).length,
          place: ROOT_NODE.children[0].children.map(function (n) { return n.className; })};
}
"""


def with_desktop(**facts):
    data = snapshot()
    data["status"]["watcher"] = {"running": True, "ticking": True,
                                 "compatibility": dict({"home_found": True, "version": "2.38.0", "relay": "on",
                                                        "relay_reachable": True, "agy_found": False}, **facts)}
    return data


def page(data, locale="en", body=""):
    return run_page(LOOK + body + say("look()"), data=data, locale=locale)


@unittest.skipUnless(NODE, "needs Node to run the panel's own code")
class CardTests(unittest.TestCase):
    def test_a_status_without_a_view_draws_no_card(self):
        """An older watcher, or a summary the server could not make: nothing is said rather than a guess."""
        self.assertIsNone(page(snapshot()))
        data = snapshot()
        data["status"]["watcher"] = {"running": True, "compatibility": None}
        self.assertIsNone(page(data))

    def test_the_folded_card_names_the_relay_state_and_stays_open_after_a_redraw(self):
        seen = page(with_desktop())
        self.assertFalse(seen["open"])
        self.assertEqual(seen["title"], ENGLISH["desktop.title"])
        self.assertEqual(seen["chip"], ENGLISH["desktop.relay.on"])
        reopened = page(with_desktop(), body="compatCard().open = true; compatCard().fire('toggle'); render();")
        self.assertTrue(reopened["open"])

    def test_unavailable_facts_are_drawn_in_the_current_language(self):
        words = l10n.catalog("ko")
        data = with_desktop(relay="stale", relay_reachable=False, version=None, home_found=False)
        data["settings"]["interface_language"] = "ko"
        seen = page(data, locale="ko")
        self.assertEqual(seen["chip"], words["desktop.relay.stale"])
        self.assertEqual([row[:2] for row in seen["rows"]], [
            [words["desktop.home"], words["check.not_found"]],
            [words["desktop.version"], words["diag.unknown"]],
            [words["desktop.relay"], words["desktop.relay.stale"]],
            [words["desktop.agy"], words["check.not_found"]],
        ])
        self.assertEqual(seen["buttons"], 0)

    def test_the_compatibility_word_and_the_data_in_force_are_drawn_beside_the_version(self):
        words = l10n.catalog("ko")
        data = with_desktop(compatibility="INCOMPATIBLE", compatibility_data={"source": "cache", "sequence": 4})
        data["settings"]["interface_language"] = "ko"
        seen = page(data, locale="ko")
        self.assertEqual([row[:2] for row in seen["rows"]][1:4], [
            [words["desktop.version"], "2.38.0"],
            [words["desktop.compat"], words["compat.state.INCOMPATIBLE"]],
            [words["compat.data"], words["compat.source_sequence"].replace("{source}", words["compat.source.cache"])
             .replace("{sequence}", "4")],
        ])

    def test_the_version_says_where_it_was_read(self):
        """The running app's executable, the default folder's, or none (compat/probes.py find_desktop); a word the
        panel does not know is none, and a server that sends no source is drawn as before."""
        words = l10n.catalog("ko")
        for version, source, said in (("2.38.0", "running", "desktop.found.running"),
                                      ("2.38.0", "default_folder", "desktop.found.default_folder"),
                                      (None, "none", "desktop.found.none"),
                                      ("2.38.0", "somewhere_new", "desktop.found.none")):
            with self.subTest(source=source):
                data = with_desktop(version=version, version_source=source)
                data["settings"]["interface_language"] = "ko"
                rows = [row[:2] for row in page(data, locale="ko")["rows"]]
                self.assertEqual(rows[1], [words["desktop.version"], words["desktop.version_from"].replace(
                    "{version}", version or words["diag.unknown"]).replace("{source}", words[said])])
        self.assertEqual(words["desktop.version_from"].replace("{version}", "2.38.0").replace(
            "{source}", words["desktop.found.running"]), "2.38.0 (실행 중인 앱)")

    def test_a_relay_that_is_not_on_says_whether_the_app_is_closed_or_the_plugin_does_not_answer(self):
        from antigravity_auto_resume.compat.views import relay_word

        for state, source, word in (("off", "running", "no_answer"), ("stale", "running", "no_answer"),
                                    ("off", "default_folder", "app_closed"), ("stale", "none", "app_closed"),
                                    ("on", "running", "on"), ("unknown", "running", "unknown"), ("off", None, "off")):
            with self.subTest(state=state, source=source):
                facts = {"relay": state, "relay_reachable": state == "on"}
                facts.update({"version_source": source} if source else {})
                seen = page(with_desktop(**facts))
                self.assertEqual(seen["chip"], ENGLISH["desktop.relay." + word])
                self.assertIn([ENGLISH["desktop.relay"], ENGLISH["desktop.relay." + word]],
                              [row[:2] for row in seen["rows"]])
                # The command line's health check says the same word.
                self.assertEqual(relay_word(facts), word)

    def test_a_word_the_panel_does_not_know_is_unknown_never_compatible(self):
        for word, data in (("SOMETHING_NEW", {"source": "bundled", "sequence": 1}), ("COMPATIBLE", None)):
            with self.subTest(word):
                seen = page(with_desktop(compatibility=word, compatibility_data=data))
                rows = [row[:2] for row in seen["rows"]]
                if word == "COMPATIBLE":
                    self.assertEqual(rows[3], [ENGLISH["compat.data"], ENGLISH["compat.source.none"]])
                else:
                    self.assertEqual(rows[2], [ENGLISH["desktop.compat"], ENGLISH["compat.state.UNKNOWN"]])


@unittest.skipUnless(NODE, "needs Node to run the panel's own code")
class FromTheServerTests(unittest.TestCase):
    """What the MCP server really sends, drawn: the summary `open_settings` carries, of a scratch installation and a
    scratch Desktop home no Antigravity ever wrote."""

    def test_the_card_draws_the_summary_open_settings_sends(self):
        import os
        import tempfile
        from antigravity_auto_resume import config
        from antigravity_auto_resume.compat import probes

        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        paths = config.Paths(Path(folder.name) / "home")
        paths.ensure()
        guard = patch.dict(os.environ, {"ANTIGRAVITY_HOME": str(Path(folder.name) / "desktop"),
                                        config.ENV_AGY_EXE: str(Path(folder.name) / "absent-agy.exe")})
        guard.start()
        self.addCleanup(guard.stop)
        ctl = control.Control(paths)
        with patch.object(control.Control, "watcher_running", return_value=True), \
             patch.object(control.Control, "startup_enabled", return_value=False), \
             patch.object(probes, "find_desktop", return_value=probes.DesktopFound(
                 Path(folder.name) / "Antigravity.exe", probes.RUNNING)), \
             patch.object(probes, "desktop_version", return_value="2.38.0"):
            data = mcpserver.Server(ctl)._snapshot()
        view = data["status"]["watcher"]["compatibility"]
        self.assertEqual((view["version"], view["version_source"]), ("2.38.0", "running"))
        self.assertFalse(view["relay_reachable"])
        data["system_language"] = "en"
        with patch.object(subprocess, "run", REAL_RUN):
            seen = page(json.loads(json.dumps(data, default=str)))
        self.assertEqual(seen["title"], ENGLISH["desktop.title"])
        # The app runs and no relay of this product's plugin answers.
        self.assertEqual(seen["chip"], ENGLISH["desktop.relay.no_answer"])
        self.assertEqual([row[:2] for row in seen["rows"]], [
            [ENGLISH["desktop.home"], ENGLISH["check.found" if view["home_found"] else "check.not_found"]],
            # The version and where it was read (compat/probes.py find_desktop): the running app's executable.
            [ENGLISH["desktop.version"], ENGLISH["desktop.version_from"].replace("{version}", "2.38.0").replace(
                "{source}", ENGLISH["desktop.found.running"])],
            # Every readable version is compatible by the bundled data (the maintainer, 2026-12-14).
            [ENGLISH["desktop.compat"], ENGLISH["compat.state.COMPATIBLE"]],
            [ENGLISH["compat.data"], ENGLISH["compat.source_sequence"].replace(
                "{source}", ENGLISH["compat.source.bundled"]).replace("{sequence}",
                                                                     str(view["compatibility_data"]["sequence"]))],
            [ENGLISH["desktop.relay"], ENGLISH["desktop.relay.no_answer"]],
            [ENGLISH["desktop.agy"], ENGLISH["check.not_found"]],
        ])
        self.assertEqual(view["compatibility_data"]["source"], "bundled")
        self.assertNotIn("reported", view)
        self.assertEqual(seen["pointer"], [["p", "help compat-reported", ENGLISH["panel.compat_reported"]]])
        # And when the data changes, as v0.6.26's card said it, after the pointer.
        self.assertEqual(seen["hint"], [ENGLISH["panel.compat_refresh"]])
        self.assertEqual(seen["buttons"], 0)

class ReadOnlyTests(unittest.TestCase):
    def test_the_card_reads_status_and_cannot_call_a_tool(self):
        script = (ROOT / "src" / "antigravity_auto_resume" / "mcp" / "assets" / "panel.js").read_text(encoding="utf-8")
        body = script.split("function renderCompatibility(", 1)[1].split("function renderGeneral(", 1)[0]
        self.assertIn("status.watcher.compatibility", body)
        for action in ("callTool(", "fetch(", "compat-refresh", "compat-import"):
            self.assertNotIn(action, body)
        self.assertFalse({"compat-refresh", "compat-import"} & {tool["name"] for tool in mcpserver.TOOLS})

    def test_the_card_never_reads_a_count_of_reports(self):
        """What others report never reaches the panel (the MCP summary leaves it out), and the card does not look for
        it either - it points to the Dashboard instead."""
        card = mcpui._SCRIPT[mcpui._SCRIPT.index("function renderCompatibility("):]
        card = card[:card.index("\nfunction ", 1)]
        self.assertIsNone(re.search(r"\bview\s*(?:\.\s*reported\b|\[\s*['\"]reported)", card))
        self.assertIsNone(re.search(r"\.\s*(?:worked|failed|neither|both)\b(?!\s*=)", card))
        self.assertIn("t('panel.compat_reported'", card)

    def test_the_pointer_is_muted_help_text_with_a_style_of_its_own(self):
        self.assertEqual(declared(".compat-reported", "margin-top"), "var(--space-m)")
        self.assertEqual(declared(".compat-data", "margin-top"), "var(--space-m)")


class PointerWordingTests(unittest.TestCase):
    def test_the_pointer_names_the_row_in_the_words_the_dashboard_uses(self):
        """One wording: the sentence carries the row's own label, compat.reported, word for word in every language,
        so a person looking for it on the Dashboard finds the name they were given."""
        for locale in l10n.LOCALES:
            words = l10n._read(locale)
            with self.subTest(locale):
                self.assertIn(words["compat.reported"], words["panel.compat_reported"])

    def test_the_sentence_on_the_data_is_the_panels_own_english(self):
        self.assertIn('"%s")' % ENGLISH["panel.compat_refresh"], mcpui._SCRIPT)
