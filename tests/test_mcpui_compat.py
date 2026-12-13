"""The settings panel draws current Desktop facts from the MCP status."""
from __future__ import annotations

import json
from pathlib import Path
import shutil
import subprocess
import sys
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))
sys.path.insert(0, str(ROOT / "tests"))

from antigravity_auto_resume import control, l10n, mcpserver      # noqa: E402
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
          hint: card.all(function (n) { return n.classList.contains('compat-refresh'); }).map(function (n) { return n.textContent; }),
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
             patch.object(probes, "desktop_version", return_value="2.38.0"):
            data = mcpserver.Server(ctl)._snapshot()
        view = data["status"]["watcher"]["compatibility"]
        self.assertEqual(view["version"], "2.38.0")
        self.assertFalse(view["relay_reachable"])
        data["system_language"] = "en"
        with patch.object(subprocess, "run", REAL_RUN):
            seen = page(json.loads(json.dumps(data, default=str)))
        self.assertEqual(seen["title"], ENGLISH["desktop.title"])
        self.assertEqual(seen["chip"], ENGLISH["desktop.relay.off"])
        self.assertEqual([row[:2] for row in seen["rows"]], [
            [ENGLISH["desktop.home"], ENGLISH["check.found" if view["home_found"] else "check.not_found"]],
            [ENGLISH["desktop.version"], "2.38.0"],
            [ENGLISH["desktop.relay"], ENGLISH["desktop.relay.off"]],
            [ENGLISH["desktop.agy"], ENGLISH["check.not_found"]],
        ])
        self.assertEqual(seen["buttons"], 0)

class ReadOnlyTests(unittest.TestCase):
    def test_the_card_reads_status_and_cannot_call_a_tool(self):
        script = (ROOT / "src" / "antigravity_auto_resume" / "mcp" / "assets" / "panel.js").read_text(encoding="utf-8")
        body = script.split("function renderCompatibility(", 1)[1].split("function renderGeneral(", 1)[0]
        self.assertIn("status.watcher.compatibility", body)
        for action in ("callTool(", "fetch(", "compat-refresh", "compat-import"):
            self.assertNotIn(action, body)
        self.assertFalse({"compat-refresh", "compat-import"} & {tool["name"] for tool in mcpserver.TOOLS})
