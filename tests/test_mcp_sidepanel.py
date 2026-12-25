"""The settings panel as an MCP App: where Antigravity opens it, and what its page does there.

Antigravity's desktop app draws an MCP tool's page (2.34.0 and later) from a `ui://` resource of type
`text/html;profile=mcp-app`, named in the tool's `_meta.ui.resourceUri`. A tool that declares entry points is opened
by hand - `aux_pane`, the side panel beside a conversation, and `global`, a full page from the left sidebar - and is
called with no arguments and no model turn; it is never drawn in the conversation itself. So the panel's tool
declares those two and nothing else, and its arguments are ones an empty call satisfies.

Whether the app does what its documentation says is measured on a real machine (plans' Check 10); these hold what
this product declares. How the page speaks to the app is tests/test_mcp_app_host.py's.
"""
from __future__ import annotations

import io
import json
from pathlib import Path
import shutil
import sys
import types
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))
sys.path.insert(0, str(ROOT / "tests"))

from antigravity_auto_resume import l10n  # noqa: E402
from antigravity_auto_resume.mcp import panel as mcpui, server as mcp_server, tools  # noqa: E402
import test_mcpui_v064 as panelpage  # noqa: E402
from test_mcpui_v063 import RULES  # noqa: E402

ENTRYPOINT_TYPES = ("aux_pane", "global", "file")
PLACES = [{"type": "aux_pane", "title": "Auto Resume"}, {"type": "global", "title": "Auto Resume"}]
ANTIGRAVITY_UI = "com.google.antigravity/ui"
NODE = shutil.which("node")
ENGLISH = l10n.catalog("en")
say = panelpage.say


class StubControl:
    """Just what the server asks of a control to list its tools and serve its page: no installation,
    no Antigravity home, no registry - nothing is read or started."""
    plug = types.SimpleNamespace(null=True)

    def get_settings(self):
        return {}


def converse(*messages) -> list:
    lines = "".join(json.dumps(message) + "\n" for message in messages)
    out = io.StringIO()
    mcp_server.Server(StubControl(), io.StringIO(lines), out).serve()
    return [json.loads(line) for line in out.getvalue().splitlines() if line.strip()]


def listed() -> dict:
    (reply,) = converse({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})
    return {tool["name"]: tool for tool in reply["result"]["tools"]}


def entrypoints(tool) -> list:
    ui = (tool.get("_meta") or {}).get(ANTIGRAVITY_UI)
    return list(ui.get("entrypoints", [])) if isinstance(ui, dict) else []


class EntrypointTests(unittest.TestCase):
    def test_open_settings_opens_beside_a_conversation_and_as_a_full_page(self):
        self.assertEqual(listed()["open_settings"]["_meta"][ANTIGRAVITY_UI], {"entrypoints": PLACES})
        self.assertEqual([dict(entry) for entry in tools.PANEL_ENTRYPOINTS], PLACES)

    def test_its_meta_names_the_page_and_where_it_opens_and_nothing_of_another_host(self):
        self.assertEqual(listed()["open_settings"]["_meta"],
                         {"ui": {"resourceUri": tools.SETTINGS_UI}, ANTIGRAVITY_UI: {"entrypoints": PLACES}})
        self.assertNotIn("openai", json.dumps([listed(), converse({"jsonrpc": "2.0", "id": 1,
                                                                   "method": "resources/list"})]))

    def test_its_page_is_a_ui_resource_the_server_lists(self):
        tools_listed = listed()
        offered = [name for name, tool in tools_listed.items() if entrypoints(tool)]
        self.assertEqual(offered, ["open_settings"])
        (reply,) = converse({"jsonrpc": "2.0", "id": 4, "method": "resources/list"})
        uri = tools_listed["open_settings"]["_meta"]["ui"]["resourceUri"]
        self.assertTrue(uri.startswith("ui://"))
        self.assertIn(uri, [resource["uri"] for resource in reply["result"]["resources"]])

    def test_the_app_can_call_it_with_nothing_and_it_only_reads(self):
        """Opened by hand, the app calls the tool itself, with {}: open_settings takes no argument, needs none and
        changes nothing."""
        (tool,) = [tool for tool in listed().values() if entrypoints(tool)]
        self.assertEqual(tool["name"], "open_settings")
        self.assertEqual(tool["inputSchema"], {"type": "object", "properties": {}, "additionalProperties": False})
        self.assertNotIn("required", tool["inputSchema"])
        self.assertIs(tool["annotations"]["readOnlyHint"], True)
        self.assertIs(tool["annotations"]["destructiveHint"], False)
        answered = {"content": [], "structuredContent": {}}
        with patch.object(mcp_server.Server, "_tool_open_settings", return_value=answered) as opened:
            (reply,) = converse({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                                 "params": {"name": "open_settings", "arguments": {}}})
        self.assertEqual(reply["result"], answered)
        opened.assert_called_once_with({})

    def test_no_other_tool_has_an_entrypoint_and_none_opens_files(self):
        """Only the panel's tool, beside a conversation and as a full page: it is no viewer of a file type."""
        offered = {name: entrypoints(tool) for name, tool in listed().items() if entrypoints(tool)}
        self.assertEqual(offered, {"open_settings": PLACES})
        for entry in PLACES:
            self.assertIn(entry["type"], ENTRYPOINT_TYPES)
            self.assertNotEqual(entry["type"], "file")

    def test_the_declaration_is_a_copy_a_reply_cannot_change(self):
        tool = next(tool for tool in tools.TOOLS if tool["name"] == "open_settings")
        entry = tool["_meta"][ANTIGRAVITY_UI]["entrypoints"][0]
        entry["type"] = "changed"
        try:
            self.assertEqual([dict(entry) for entry in tools.PANEL_ENTRYPOINTS], PLACES)
        finally:
            entry["type"] = "aux_pane"


def read_page() -> dict:
    """resources/read of the panel's page, the page itself stood in for: only its envelope is asked."""
    with patch("antigravity_auto_resume.mcp.panel.settings_page", return_value="<!doctype html>"):
        (reply,) = converse({"jsonrpc": "2.0", "id": 3, "method": "resources/read",
                             "params": {"uri": tools.SETTINGS_UI}})
    (item,) = reply["result"]["contents"]
    return item


class PageResourceTests(unittest.TestCase):
    """The page as the app fetches it: one document of the MCP Apps type, asking for nothing more."""

    def test_it_is_one_mcp_app_document_that_asks_for_no_domain_and_no_permission(self):
        item = read_page()
        self.assertEqual(item, {"uri": tools.SETTINGS_UI, "mimeType": "text/html;profile=mcp-app",
                                "text": "<!doctype html>"})
        (reply,) = converse({"jsonrpc": "2.0", "id": 4, "method": "resources/list"})
        self.assertEqual(reply["result"]["resources"], [{
            "uri": tools.SETTINGS_UI, "name": "Antigravity Auto Resume settings",
            "description": "The settings panel shown by open_settings.", "mimeType": "text/html;profile=mcp-app"}])

    def test_the_page_carries_everything_it_needs(self):
        """The app refuses every connection a page did not ask for: the page must not need one."""
        served = mcpui.settings_page()
        self.assertLess(len(served.encode("utf-8")), 10 * 1024 * 1024, "the app's limit for one document")
        self.assertNotRegex(served, r"""(?:src|href)=["']?https?:""")
        self.assertNotRegex(served, r"""url\(["']?https?:""")


# ------------------------------------------------------------------------------ the page in Node
# The panel's own script in the stand-in document of test_mcpui_v064. Its host is the one `stored()` makes
# there, given what a host that can move the page adds to it - requestDisplayMode, displayMode - after `stored()` has made it
# (run_page's `host`), and listeners the test can fire: the stand-in's window and document have none.
LISTENERS = r"""
var LISTENED = {};
window.addEventListener = function (type, fn) { (LISTENED['window:' + type] = LISTENED['window:' + type] || []).push(fn); };
document.addEventListener = function (type, fn) { (LISTENED['document:' + type] = LISTENED['document:' + type] || []).push(fn); };
document.visibilityState = 'visible';
function fire(where, type, detail) {
  (LISTENED[where + ':' + type] || []).forEach(function (fn) { fn({type: type, detail: detail}); });
}
"""


def host(mode="inline", request=True, answer="{mode: 'fullscreen'}"):
    """What a host that can move the page adds: the mode it says the page is shown in, and a
    requestDisplayMode that records each request and answers `answer` (a JavaScript expression; a
    rejection is `Promise.reject(new Error('no'))`)."""
    lines = ["var MODES = [];"]
    if mode is not None:
        lines.append("window.autoResumeHost.displayMode = %s;" % json.dumps(mode))
    if request:
        lines.append("window.autoResumeHost.requestDisplayMode = function (args) { MODES.push(args); return Promise.resolve(%s); };"
                     % answer)
    return "\n".join(lines)


def page(body, mode="inline", request=True, answer="{mode: 'fullscreen'}", data=None, extra=""):
    if not NODE:
        raise unittest.SkipTest("needs Node to run the panel's own code")
    return panelpage.run_page(body, data=data, prelude=LISTENERS,
                              host=host(mode, request, answer) + "\n" + extra)


SAVEBAR = r"""
function savebar() { return ROOT_NODE.all(function (n) { return n.tagName === 'footer' && n.className === 'savebar'; })[0]; }
function beside() { var bar = savebar(); return bar ? bar.children.filter(function (n) { return n.className === 'beside'; })[0] : undefined; }
function shown() { var b = beside(); return b ? (b.hidden ? 'hidden' : 'shown') : 'absent'; }
"""


@unittest.skipUnless(NODE, "needs Node to run the panel's own code")
class BesideButtonTests(unittest.TestCase):
    """Open beside the chat: offered only where the host can move the page and says it is inline, at
    the save bar's leading edge, asking only from its click, and gone for good once the host keeps it."""

    def test_it_is_offered_where_the_host_can_move_an_inline_page_first_in_the_save_bar(self):
        seen = page(SAVEBAR + say("""{shown: shown(), first: savebar().children[0] === beside(),
            last: savebar().children[savebar().children.length - 1].textContent, text: beside().textContent,
            modes: MODES}"""))
        self.assertEqual(seen, {"shown": "shown", "first": True, "last": ENGLISH["action.save"],
                                "text": ENGLISH["action.open_beside"], "modes": []})
        self.assertEqual(ENGLISH["action.open_beside"], "Open beside the chat")

    def test_it_is_not_offered_beside_the_chat_nor_where_the_host_cannot_say_or_move(self):
        for mode, request, expected in (("fullscreen", True, "hidden"), (None, True, "hidden"),
                                        ("pip", True, "hidden"), ("inline", False, "absent")):
            with self.subTest(mode=mode, request=request):
                self.assertEqual(page(SAVEBAR + say("shown()"), mode=mode, request=request), expected)

    def test_without_a_host_there_is_nothing_to_offer(self):
        """A host that can move the page and says it is inline, but cannot be called, is no host: no button - where
        the same host with callTool offers it."""
        seen = page(SAVEBAR + say("shown()"), extra="window.autoResumeHost = {requestDisplayMode: function () {}, "
                                                     "displayMode: 'inline'};")
        self.assertEqual(seen, "absent")
        seen = page(SAVEBAR + say("shown()"), extra="window.autoResumeHost = {requestDisplayMode: function () {}, "
                                                     "displayMode: 'inline', callTool: function () {"
                                                     " return new Promise(function () {}); }};")
        self.assertEqual(seen, "shown")

    def test_its_click_asks_once_for_beside_the_chat_and_calls_no_tool(self):
        seen = page(SAVEBAR + """var before = CALLS.length; beside().onclick(); await settle();"""
                    + say("{modes: MODES, calls: CALLS.slice(before), shown: shown(), note: footerNote().textContent}"))
        self.assertEqual(seen, {"modes": [{"mode": "fullscreen"}], "calls": [], "shown": "hidden", "note": ""})

    def test_an_answer_that_keeps_the_page_here_or_a_refusal_hides_it_for_good_and_says_so(self):
        for answer in ("{mode: 'inline'}", "Promise.reject(new Error('no'))", "undefined"):
            with self.subTest(answer=answer):
                seen = page(SAVEBAR + """beside().onclick(); await settle(); var note = footerNote().textContent;
                    var after = shown(); render(); fire('window', 'auto-resume:host-changed', {globals: {displayMode: 'inline'}});"""
                            + say("{note: note, after: after, redrawn: shown(), modes: MODES.length}"), answer=answer)
                self.assertEqual(seen, {"note": ENGLISH["panel.beside_refused"], "after": "hidden",
                                        "redrawn": "absent", "modes": 1})
        self.assertEqual(ENGLISH["panel.beside_refused"], "Antigravity kept the panel here.")

    def test_the_page_never_asks_by_itself(self):
        """Offered, the button asks only when pressed: drawing, the host's changes and coming back ask nothing -
        and the press that follows is the one request."""
        seen = page(SAVEBAR + """var offered = shown(); render(); fire('window', 'auto-resume:host-changed', {globals: {}});
            window.autoResumeHost.displayMode = 'fullscreen'; fire('window', 'auto-resume:host-changed', {globals: {}});
            window.autoResumeHost.displayMode = 'inline'; fire('window', 'auto-resume:host-changed', {globals: {}});
            fire('window', 'focus'); fire('document', 'visibilitychange'); await settle();
            var asked = MODES.slice(); beside().onclick(); await settle();"""
                    + say("{offered: offered, asked: asked, pressed: MODES}"))
        self.assertEqual(seen, {"offered": "shown", "asked": [], "pressed": [{"mode": "fullscreen"}]})

    def test_a_change_of_mode_shows_or_hides_it_in_place(self):
        seen = page(SAVEBAR + """var drawn = ROOT_NODE.children[0], button = beside(), seen = [shown()];
            window.autoResumeHost.displayMode = 'fullscreen'; fire('window', 'auto-resume:host-changed', {globals: {displayMode: 'fullscreen'}});
            seen.push(shown());
            window.autoResumeHost.displayMode = 'inline'; fire('window', 'auto-resume:host-changed', {globals: {displayMode: 'inline'}});
            seen.push(shown());"""
                    + say("{seen: seen, same: ROOT_NODE.children[0] === drawn && beside() === button}"))
        self.assertEqual(seen, {"seen": ["shown", "hidden", "shown"], "same": True})

    def test_the_bar_keeps_it_at_its_leading_edge_when_it_wraps(self):
        """Every button in the bar takes an automatic start margin, which would push this one to the end
        of a wrapped line; its own rule puts it back at the start."""
        rules = [(selectors, declarations) for context, selectors, declarations in RULES if context == ""]
        own = [declarations for selectors, declarations in rules if ".savebar .beside" in selectors]
        self.assertEqual([declarations.get("margin-inline-start") for declarations in own], ["0"])
        shared = [declarations for selectors, declarations in rules if ".savebar button" in selectors]
        self.assertEqual([declarations.get("margin-inline-start") for declarations in shared], ["auto"])

    def test_every_language_has_its_words(self):
        names, _prefixes = mcpui.panel_keys()
        self.assertLessEqual({"action.open_beside", "panel.beside_refused"}, names)
        for locale in l10n.OFFERED:
            catalog = mcpui.panel_catalogs()[locale]
            with self.subTest(locale):
                for key in ("action.open_beside", "panel.beside_refused"):
                    self.assertTrue(catalog[key].strip())
                    if locale != "en":
                        self.assertNotEqual(catalog[key], ENGLISH[key])
        self.assertEqual(mcpui.panel_catalogs()["ko"]["action.open_beside"], "채팅 옆에 열기")


@unittest.skipUnless(NODE, "needs Node to run the panel's own code")
class LateResultTests(unittest.TestCase):
    """The side panel's tab calls the tool itself, and the app may hand the page its result after the page
    has started: a page with nothing to draw from takes it when the host says it changed."""

    EMPTY = "window.__ANTIGRAVITY_AUTO_RESUME__ = undefined;"

    def test_a_result_that_arrives_after_the_page_started_is_drawn(self):
        for given in ("window.autoResumeHost.toolOutput = window.LATE; fire('window', 'auto-resume:host-changed', {globals: {}});",
                      "fire('window', 'auto-resume:host-changed', {globals: {toolOutput: window.LATE}});",
                      "window.autoResumeHost.toolOutput = JSON.stringify(window.LATE); fire('window', 'auto-resume:host-changed', {globals: {}});"):
            with self.subTest(given=given):
                seen = page(SAVEBAR + "var before = ROOT_NODE.textContent; " + given + " await settle();"
                            + say("{before: before, drawn: !!savebar(), offered: shown()}"),
                            extra=self.EMPTY + " window.LATE = %s;" % json.dumps(panelpage.snapshot()))
                self.assertEqual(seen, {"before": ENGLISH["panel.unavailable"], "drawn": True, "offered": "shown"})

    def test_nothing_that_is_not_a_result_is_drawn_and_a_drawn_page_is_not_replaced(self):
        """Text that is not JSON and a list are not a result: the empty page stays empty - and draws the result
        handed to it after them."""
        seen = page(SAVEBAR + """fire('window', 'auto-resume:host-changed', {globals: {toolOutput: 'not json'}});
            fire('window', 'auto-resume:host-changed', {globals: {toolOutput: [1, 2]}}); var empty = ROOT_NODE.textContent;
            fire('window', 'auto-resume:host-changed', {globals: {toolOutput: window.LATE}}); await settle();"""
                    + say("{empty: empty, drawn: !!savebar()}"),
                    extra=self.EMPTY + " window.LATE = %s;" % json.dumps(panelpage.snapshot()))
        self.assertEqual(seen, {"empty": ENGLISH["panel.unavailable"], "drawn": True})
        seen = page(SAVEBAR + """var drawn = ROOT_NODE.children[0];
            fire('window', 'auto-resume:host-changed', {globals: {toolOutput: {status: {}, settings: {}, pending: []}}});"""
                    + say("ROOT_NODE.children[0] === drawn"))
        self.assertIs(seen, True)


# The page's clock, the test's own: Date.now() is NOW, which a test moves. And open_settings answered by the
# test: READS holds each request; ANSWER() makes the reply - by default, the state with a second row
# waiting - and a test may hold it back (HELD) to let something happen before it lands.
READS = r"""
var NOW = 1800000000000;
Date.now = function () { return NOW; };
var READS = [], HELD = [];
var SECOND = {thread_id: '22222222-2222-7222-8222-222222222222', interruption_id: 'b'.repeat(64),
              code: 'waiting_reset', category: 'usage_limit', thread_enabled: true, overlays: [],
              name: 'another-project', eligible_at: null, recovery_attempts: 0};
function ANSWER() {
  var fresh = JSON.parse(JSON.stringify(window.__SERVED__));
  fresh.pending.push(SECOND);
  fresh.status.pending = 2;
  return Promise.resolve({structuredContent: fresh, content: []});
}
var HOLD = false;
var served = window.autoResumeHost.callTool;
window.autoResumeHost.callTool = function (name, args) {
  if (name !== 'open_settings') return served(name, args);
  READS.push(args);
  if (!HOLD) return ANSWER();
  return new Promise(function (resolve) { HELD.push(function () { resolve(ANSWER()); }); });
};
function commit() {
  var bar = ROOT_NODE.all(function (n) { return n.tagName === 'footer' && n.className === 'savebar'; })[0];
  return bar.children[bar.children.length - 1];
}
function rows() { return ROOT_NODE.all(function (n) { return n.textContent === 'another-project' && !n.children.length; }).length; }
async function back(seconds) { NOW += seconds * 1000; fire('window', 'focus'); await settle(); }
"""


# The controls the keyboard can reach on the page, as a browser would let it: a button, a box, a fold's title or
# the drop-down standing for a select - shown, usable and not in a folded section's body. And every fold opened,
# so that each is drawn where it can be reached.
CONTROLS = r"""
function isControl(n) {
  return n.tagName === 'button' || n.tagName === 'input' || n.tagName === 'summary'
         || (!!n.getAttribute && n.getAttribute('role') === 'combobox');
}
function canReach(n) {
  if (n.hidden || n.disabled || (n.getAttribute && n.getAttribute('aria-disabled') === 'true')) return false;
  for (var at = n.parentNode; at && at !== ROOT_NODE; at = at.parentNode) {
    if (at.hidden || (at.tagName === 'details' && !at.open && n.parentNode !== at)) return false;
  }
  return true;
}
function reachableControls() { return ROOT_NODE.all(function (n) { return isControl(n) && canReach(n); }); }
function unfoldAll() {
  ROOT_NODE.all(function (n) { return n.tagName === 'details'; }).forEach(function (d) { d.open = true; d.fire('toggle'); });
  render();
}
function attached(node) { return ROOT_NODE.all(function (n) { return n === node; }).length === 1; }
"""


def beside_page(body, mode="fullscreen", extra="", data=None):
    served = "window.__SERVED__ = JSON.parse(JSON.stringify(window.__ANTIGRAVITY_AUTO_RESUME__));"
    return page(SAVEBAR + body, mode=mode, data=data, extra=served + "\n" + READS + "\n" + extra)


@unittest.skipUnless(NODE, "needs Node to run the panel's own code")
class ReadAgainTests(unittest.TestCase):
    """Beside the chat, the panel reads its state again when the person comes back to it: at most once
    every 15 seconds of its own asking, only beside the chat, and never drawn under their hands."""

    def test_pausing_keeps_focus_on_the_replacement_button(self):
        seen = beside_page(CONTROLS + """
            HOST.callTool = function () { return Promise.resolve({structuredContent: {enabled: false}}); };
            byId('car-pause').focus();
            byId('car-pause').onclick();
            await settle();
            """ + say("{on: document.activeElement.id, attached: attached(document.activeElement)}"))
        self.assertEqual(seen, {"on": "car-pause", "attached": True})

    def test_row_confirmation_and_unread_pending_and_refused_state(self):
        row_id = "car-row-" + "a" * 64
        seen = beside_page(CONTROLS + """
            var sw = byId('%s');
            sw.focus();
            sw.checked = false;
            sw.fire('change');
            var asked = {on: document.activeElement.id,
                         role: byId('%s-off').parentNode.parentNode.getAttribute('role')};
            byId('%s-cancel').onclick();
            var back = document.activeElement.id;
            """ % (row_id, row_id, row_id) + say("{asked: asked, back: back}"))
        self.assertEqual(seen, {"asked": {"on": row_id + "-cancel", "role": "group"}, "back": row_id})
        data = panelpage.snapshot()
        data["status"].update(upgrade_pending=True, pending=2)
        data.update(pending=[], pending_error="Upgrade pending: ...", pending_error_code="upgrade_pending")
        seen = panelpage.run_page(say("ROOT_NODE.all(function (n) { return n.className === 'card pending'; })"
                                      ".map(function (n) { return n.textContent; })"), data=data)
        self.assertEqual(seen, [ENGLISH["panel.pending_title"] + ENGLISH["error.upgrade_pending"]])
        refused = page(SAVEBAR + say("{said: ROOT_NODE.textContent, buttons: ROOT_NODE.all(function (n) {"
                                     " return n.tagName === 'button'; }).length}"),
                       extra="window.__ANTIGRAVITY_AUTO_RESUME__ = {error_code: 'store_unavailable'};")
        self.assertEqual(refused, {"said": ENGLISH["panel.unavailable"] + ENGLISH["error.store_unavailable"],
                                   "buttons": 0})

    def test_a_return_after_15_seconds_reads_once_with_nothing_and_draws_what_it_read(self):
        seen = beside_page("""var before = rows(); await back(16);"""
                           + say("{before: before, reads: READS, after: rows(), modes: MODES}"))
        self.assertEqual(seen, {"before": 0, "reads": [{}], "after": 1, "modes": []})

    def test_the_page_shown_again_reads_too_and_hidden_it_does_not(self):
        seen = beside_page("""NOW += 16000; document.visibilityState = 'hidden'; fire('document', 'visibilitychange');
            await settle(); var hidden = READS.length; document.visibilityState = 'visible';
            fire('document', 'visibilitychange'); await settle();"""
                           + say("{hidden: hidden, shown: READS.length, after: rows()}"))
        self.assertEqual(seen, {"hidden": 0, "shown": 1, "after": 1})

    def test_within_15_seconds_of_its_last_asking_nothing_is_read(self):
        seen = beside_page("""await back(10); var early = READS.length; await back(6); var first = READS.length;
            await back(1); await back(13); var soon = READS.length; await back(2);"""
                           + say("[early, first, soon, READS.length]"))
        self.assertEqual(seen, [0, 1, 1, 2])

    def test_a_stopped_watchers_page_still_reads_at_most_once_every_15_seconds(self):
        """READ_AT is held to one pass after the watcher's last, which a stopped watcher left long ago:
        the page counts from its own asking instead, so returning again and again asks once."""
        data = panelpage.snapshot()
        data["status"]["watcher"] = {"last_tick_at": 1_800_000_000 - 86_400}
        seen = beside_page("""await back(16); await back(1); await back(1); await back(1);""" + say("READS.length"),
                           data=data)
        self.assertEqual(seen, 1)

    def test_in_the_conversation_it_does_not_read_again(self):
        """Inline, the conversation's own item is the page the host keeps; only beside the chat is it read again - the
        same return there reads once."""
        for mode, reads in (("inline", 0), (None, 0), ("fullscreen", 1)):
            with self.subTest(mode=mode):
                self.assertEqual(beside_page("await back(60);" + say("READS.length"), mode=mode), reads)

    def test_one_read_at_a_time(self):
        seen = beside_page("""HOLD = true; await back(16); await back(16); var out = READS.length;
            HELD.forEach(function (go) { go(); }); await settle();"""
                           + say("{out: out, after: rows()}"))
        self.assertEqual(seen, {"out": 1, "after": 1})

    def test_an_unsaved_draft_an_open_confirmation_or_an_open_list_drops_what_it_read(self):
        for setup in ("DRAFT.max_recovery_attempts = 2;",
                      "CONFIRM_ROW = 'a'.repeat(64); render();",
                      "ROOT_NODE.all(function (n) { return n.getAttribute && n.getAttribute('role') === 'combobox'; })[0]"
                      ".setAttribute('aria-expanded', 'true');"):
            with self.subTest(setup=setup):
                seen = beside_page(setup + """ var drawn = ROOT_NODE.children[0]; await back(16);"""
                                   + say("{reads: READS.length, after: rows(), same: ROOT_NODE.children[0] === drawn,"
                                         " draft: DRAFT}"))
                self.assertEqual((seen["reads"], seen["after"], seen["same"]), (1, 0, True))
                if setup.startswith("DRAFT"):
                    self.assertEqual(seen["draft"], {"max_recovery_attempts": 2})

    def test_a_call_of_the_pages_own_made_while_it_read_drops_what_it_read(self):
        """A save sent and answered after the read went out is newer than the read: the read is dropped,
        not drawn over what the save changed - though nothing is still out when it lands."""
        seen = beside_page("""HOLD = true; await back(16); await callTool('update_settings', {max_recovery_attempts: 2});
            var out = OWN_CALLS.out; HELD.forEach(function (go) { go(); }); await settle();"""
                           + say("{out: out, drawn: rows()}"))
        self.assertEqual(seen, {"out": 0, "drawn": 0})

    def test_a_call_of_the_pages_own_still_out_drops_what_it_read_and_holds_the_next_read_back(self):
        """A Pause still unanswered when the read lands drops the read; while it is out, a return asks nothing."""
        seen = beside_page("""HOLD = true; await back(16); callTool('pause_auto_recovery', {});
            HELD.forEach(function (go) { go(); }); await settle(); var dropped = rows();
            await back(16); var held = READS.length;"""
                           + say("{reads: held, dropped: dropped}"))
        self.assertEqual(seen, {"reads": 1, "dropped": 0})

    def test_the_keyboard_in_a_field_drops_what_it_read_and_save_keeps_the_keyboard(self):
        seen = beside_page("""var field = ROOT_NODE.all(function (n) { return n.tagName === 'input' && n.type === 'number'; })[0];
            field.focus(); await back(16); var typing = rows();
            var save = commit(); save.focus(); await back(16);"""
                           + say("{typing: typing, drawn: rows(), focused: document.activeElement === commit(),"
                                 " redrawn: commit() !== save}"))
        self.assertEqual(seen, {"typing": 0, "drawn": 1, "focused": True, "redrawn": True})

    def test_the_keyboard_on_any_control_is_on_that_control_again_in_what_it_read(self):
        """Every control the page draws has an id of its own, naming what it changes: so the page drawn from what it
        read puts the keyboard back on the very control it was on - a setting's switch, a row's Auto-resume switch,
        a button, a fold's title - though each read here takes a waiting row in or out above most of them. On a
        field the read is dropped instead, and the keyboard stays where it was."""
        seen = beside_page(CONTROLS + """unfoldAll();
            ANSWER = function () {
              var fresh = JSON.parse(JSON.stringify(window.__SERVED__));
              if (!rows()) { fresh.pending.push(SECOND); fresh.status.pending = 2; }
              return Promise.resolve({structuredContent: fresh, content: []});
            };
            var ids = reachableControls().map(function (n) { return n.id; }), seen = [];
            for (var i = 0; i < ids.length; i++) {
              var node = byId(ids[i]), before = rows(), reads = READS.length;
              node.focus(); await back(16);
              seen.push({id: ids[i], on: document.activeElement.id, attached: attached(document.activeElement),
                         redrawn: document.activeElement !== node, moved: rows() !== before, reads: READS.length - reads,
                         field: (node.tagName === 'input' && node.type === 'number') || node.getAttribute('role') === 'combobox'});
            }""" + say("seen"))
        ids = [one["id"] for one in seen]
        self.assertGreater(len(ids), 20)
        self.assertLessEqual({"car-row-" + "a" * 64, "car-pause", "car-save", "car-fold-limits", "car-notifications",
                              "car-retry_jitter", "car-recover_usage_limit"}, set(ids))
        for one in seen:
            with self.subTest(control=one["id"]):
                drawn = not one["field"]
                self.assertEqual((one["on"], one["attached"], one["reads"], one["redrawn"], one["moved"]),
                                 (one["id"], True, 1, drawn, drawn))
        self.assertTrue(any(one["field"] for one in seen))

    def test_where_what_it_read_has_no_such_control_the_keyboard_goes_on_to_the_next(self):
        """Started meanwhile, the watcher's page has no Start watcher: the keyboard goes where Tab would have taken
        it from there, the next control the page still has - not off the page."""
        data = panelpage.snapshot()
        data["status"]["watcher_running"] = False
        seen = beside_page(CONTROLS + """var order = reachableControls().map(function (n) { return n.id; });
            ANSWER = function () {
              var fresh = JSON.parse(JSON.stringify(window.__SERVED__));
              fresh.status.watcher_running = true;
              return Promise.resolve({structuredContent: fresh, content: []});
            };
            byId('car-start').focus(); await back(16);"""
                           + say("{next: order[order.indexOf('car-start') + 1], on: document.activeElement.id,"
                                 " attached: attached(document.activeElement), start: !!byId('car-start')}"), data=data)
        self.assertEqual(seen, {"next": "car-row-" + "a" * 64, "on": "car-row-" + "a" * 64, "attached": True,
                                "start": False})

    def test_every_control_the_page_draws_has_an_id_no_other_node_has(self):
        """What keyboardBack finds the keyboard's control by: in every state, each control - a waiting row's
        confirmation, Start watcher and every Custom... box included - has an id, and no two nodes share one."""
        stopped = panelpage.snapshot()
        stopped["status"]["watcher_running"] = False
        for setup, data in (("", None), ("CONFIRM_ROW = 'a'.repeat(64); render();", None), ("", stopped)):
            with self.subTest(setup=setup, stopped=data is not None):
                seen = beside_page(CONTROLS + setup + say(
                    "{unnamed: ROOT_NODE.all(isControl).filter(function (n) { return !n.id; }).map(function (n) {"
                    " return n.tagName + ':' + n.textContent; }), controls: ROOT_NODE.all(isControl).length,"
                    " confirm: !!byId('car-row-' + 'a'.repeat(64) + '-off'), start: !!byId('car-start'),"
                    " own: ROOT_NODE.all(function (n) { return isControl(n) && /-own(-|$)/.test(n.id); }).length,"
                    " ids: ROOT_NODE.all(function (n) { return !!n.id; }).map(function (n) { return n.id; })}"), data=data)
                self.assertEqual(seen["unnamed"], [])
                self.assertGreater(seen["controls"], 20)
                self.assertGreater(seen["own"], 0)
                self.assertEqual((seen["confirm"], seen["start"]), (bool(setup), data is not None))
                self.assertEqual(sorted(seen["ids"]), sorted(set(seen["ids"])))

    def test_the_keyboard_on_a_control_with_no_id_keeps_the_page_as_it_is(self):
        """A control drawn some day without an id could not be found again in the page read: the read is dropped,
        and the keyboard stays on it."""
        seen = beside_page("""var node = ROOT_NODE.all(function (n) { return n.tagName === 'button'
                && n.textContent === S['action.pause']; })[0]; node.id = ''; node.focus();
            var drawn = ROOT_NODE.children[0]; await back(16);"""
                           + say("{reads: READS.length, after: rows(), same: ROOT_NODE.children[0] === drawn,"
                                 " on: document.activeElement === node"
                                 " && ROOT_NODE.all(function (n) { return n === node; }).length === 1}"))
        self.assertEqual(seen, {"reads": 1, "after": 0, "same": True, "on": True})

    def test_a_refused_or_malformed_answer_changes_nothing(self):
        for answer in ("{isError: true, content: [{type: 'text', text: 'no'}], structuredContent: {error_code: 'request_failed'}}",
                       "{structuredContent: {status: {}, settings: {}, pending: 'none'}}",
                       "{structuredContent: {settings: {}, pending: []}}"):
            with self.subTest(answer=answer):
                seen = beside_page("""ANSWER = function () { return Promise.resolve(%s); };
                    var drawn = ROOT_NODE.children[0]; await back(16);""" % answer
                                   + say("{reads: READS.length, same: ROOT_NODE.children[0] === drawn}"))
                self.assertEqual((seen["reads"], seen["same"]), (1, True))
        seen = beside_page("""ANSWER = function () { return Promise.reject(new Error('gone')); };
            var drawn = ROOT_NODE.children[0]; await back(16); await back(16);"""
                           + say("{reads: READS.length, same: ROOT_NODE.children[0] === drawn}"))
        self.assertEqual(seen, {"reads": 2, "same": True})

    def test_without_a_host_nothing_is_read(self):
        """A host with no callTool is no host: the page is read-only there, and a return asks nothing - it does not
        even start to ask, which would mark when it last asked (ASKED_AT) - though the same returns beside the chat
        with a host ask once."""
        seen = page("""var asked = ASKED_AT; Date.now = function () { return 4102444800000; }; fire('window', 'focus');
            fire('document', 'visibilitychange'); await settle();"""
                    + say("{modes: MODES, asked: ASKED_AT !== asked, reading: READING,"
                          " readonly: ROOT_NODE.textContent.indexOf(S['panel.readonly']) >= 0}"),
                    mode="fullscreen", extra="window.autoResumeHost = {requestDisplayMode: function (a) { MODES.push(a); },"
                                             " displayMode: 'fullscreen'};")
        self.assertEqual(seen, {"modes": [], "asked": False, "reading": False, "readonly": True})
        seen = beside_page("""var asked = ASKED_AT; NOW = 4102444800000; fire('window', 'focus');
            fire('document', 'visibilitychange'); await settle();"""
                           + say("{asked: ASKED_AT !== asked, reads: READS}"))
        self.assertEqual(seen, {"asked": True, "reads": [{}]})


if __name__ == "__main__":
    unittest.main()
