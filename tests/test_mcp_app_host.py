"""How the settings panel speaks to Antigravity's desktop app: MCP Apps' messages between a page and the window that
holds it (io.modelcontextprotocol/ui, 2026-01-26), in the panel's own script run in Node.

The app here is a stand-in that answers by the published protocol: it records what the page posts and says what the
test tells it to. Nothing is started and nothing is read.
"""
from __future__ import annotations

import json
from pathlib import Path
import shutil
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))
sys.path.insert(0, str(ROOT / "tests"))

from antigravity_auto_resume import l10n  # noqa: E402
import test_mcpui_v064 as panelpage  # noqa: E402
from test_mcp_sidepanel import LISTENERS  # noqa: E402

NODE = shutil.which("node")
ENGLISH = l10n.catalog("en")
say = panelpage.say

# The window that holds the page. ANSWERS says what each request gets - a result, or {error: ...} - and a request with
# no entry is left unanswered. POSTED is everything the page said, in order.
APP = r"""
window.autoResumeHost = undefined;
var SERVED = window.__ANTIGRAVITY_AUTO_RESUME__;
window.__ANTIGRAVITY_AUTO_RESUME__ = undefined;
var POSTED = [], TARGETS = [];
var CONTEXT = {theme: 'dark', displayMode: 'inline', availableDisplayModes: ['inline', 'fullscreen']};
var ANSWERS = {
  'ui/initialize': function () {
    return {protocolVersion: '2026-01-26', hostInfo: {name: 'stand-in', version: '1'}, hostCapabilities: {serverTools: {}},
            hostContext: CONTEXT};
  },
  'tools/call': function (params) { return {content: [], structuredContent: TOOLS(params.name, params.arguments)}; }
};
function TOOLS(name) {
  return name === 'open_settings' ? JSON.parse(JSON.stringify(SERVED)) : {};
}
window.parent = {postMessage: function (message, target) {
  POSTED.push(message);
  TARGETS.push(target);
  if (message.id === undefined || typeof message.method !== 'string' || !ANSWERS[message.method]) return;
  var answer = ANSWERS[message.method](message.params);
  Promise.resolve(answer).then(function (result) {
    if (result === undefined) return;
    if (result && result.error) hear({jsonrpc: '2.0', id: message.id, error: result.error});
    else hear({jsonrpc: '2.0', id: message.id, result: result});
  });
}};
function hear(message, source) {
  (LISTENED['window:message'] || []).forEach(function (fn) {
    fn({type: 'message', data: message, source: source || window.parent});
  });
}
function handOver(state) {
  hear({jsonrpc: '2.0', method: 'ui/notifications/tool-result', params: {content: [], structuredContent: state}});
}
function methods() { return POSTED.map(function (m) { return m.method || 'answer'; }); }
function called() {
  return POSTED.filter(function (m) { return m.method === 'tools/call'; }).map(function (m) { return m.params; });
}
function stamp() { return document.documentElement.getAttribute('data-theme') || ''; }
function drawn() { return ROOT_NODE.children.length > 0 && ROOT_NODE.textContent !== S['panel.unavailable']; }
"""


def page(body, extra="", **settings):
    if not NODE:
        raise unittest.SkipTest("needs Node to run the panel's own code")
    return panelpage.run_page(body, data=panelpage.snapshot(**settings), prelude=LISTENERS, host=APP + extra)


@unittest.skipUnless(NODE, "needs Node to run the panel's own code")
class HandshakeTests(unittest.TestCase):
    def test_the_page_introduces_itself_first_and_then_says_it_is_ready(self):
        seen = page(say("{first: POSTED[0], methods: methods(), rpc: POSTED.every(function (m) {"
                        " return m.jsonrpc === '2.0'; }), targets: TARGETS}"))
        self.assertEqual(seen["methods"], ["ui/initialize", "ui/notifications/initialized"])
        self.assertTrue(seen["rpc"])
        self.assertEqual(seen["first"]["params"]["protocolVersion"], "2026-01-26")
        self.assertEqual(seen["first"]["params"]["appInfo"]["name"], "antigravity-auto-resume")

    def test_until_the_result_comes_the_page_is_empty_and_then_it_is_drawn_from_it(self):
        """Opened by hand, the app calls open_settings itself and hands its result over: nothing is asked twice."""
        seen = page("var before = ROOT_NODE.children.length; handOver(SERVED); await settle();"
                    + say("{before: before, drawn: drawn(), calls: called(), enabled: saveButton().disabled}"))
        self.assertEqual(seen, {"before": 0, "drawn": True,
                                "calls": [{"name": "preview_recovery_message", "arguments": seen["calls"][0]["arguments"]}],
                                "enabled": False})

    def test_a_result_with_no_settings_in_it_is_not_drawn_and_the_page_asks_for_them_itself(self):
        for handed in ("undefined", "{}", "{error_code: 'state_busy'}", "[]"):
            with self.subTest(handed=handed):
                seen = page("handOver(%s); await settle(); var early = ROOT_NODE.children.length;"
                            " runTimers(); await settle();" % handed
                            + say("{early: early, drawn: drawn(), asked: called()[0]}"))
                self.assertEqual(seen, {"early": 0, "drawn": True, "asked": {"name": "open_settings", "arguments": {}}})

    def test_an_app_that_never_answers_or_refuses_leaves_a_page_that_says_so(self):
        silent = "delete ANSWERS['ui/initialize'];"
        refused = "ANSWERS['ui/initialize'] = function () { return {error: {code: -32000, message: 'no'}}; };"
        unreadable = "ANSWERS['tools/call'] = function () { return {isError: true, content: [], structuredContent: {error_code: 'state_busy'}}; };"
        for extra in (silent, refused, unreadable):
            with self.subTest(extra=extra):
                seen = page("runTimers(); await settle();" + say("{text: ROOT_NODE.textContent, host: !!HOST}"), extra)
                self.assertEqual(seen, {"text": ENGLISH["panel.unavailable"], "host": False})

    def test_a_page_held_by_no_other_window_has_no_host(self):
        seen = page(say("{host: !!HOST, posted: POSTED.length, text: ROOT_NODE.textContent}"), "window.parent = window;")
        self.assertEqual(seen, {"host": False, "posted": 0, "text": ENGLISH["panel.unavailable"]})


@unittest.skipUnless(NODE, "needs Node to run the panel's own code")
class MessageTests(unittest.TestCase):
    READY = "handOver(SERVED); await settle();"

    def test_only_the_window_that_holds_the_page_is_listened_to(self):
        """Another frame's message - a result, a theme, an answer - changes nothing; the same words from the app do."""
        seen = page("""var other = {postMessage: function () {}};
            hear({jsonrpc: '2.0', method: 'ui/notifications/tool-result', params: {structuredContent: SERVED}}, other);
            await settle(); var stranger = ROOT_NODE.children.length; handOver(SERVED); await settle();
            hear({jsonrpc: '2.0', method: 'ui/notifications/host-context-changed', params: {theme: 'light'}}, other);
            var kept = stamp();
            hear({jsonrpc: '2.0', method: 'ui/notifications/host-context-changed', params: {theme: 'light'}});"""
                    + say("{stranger: stranger, kept: kept, then: stamp()}"), panel_theme="system")
        self.assertEqual(seen, {"stranger": 0, "kept": "dark", "then": "light"})

    def test_a_save_is_a_tools_call_and_its_answer_is_what_the_page_shows(self):
        seen = page(self.READY + """DRAFT = {}; var result = await saveSettings({max_recovery_attempts: 3});"""
                    + say("{asked: called().filter(function (c) { return c.name === 'update_settings'; }),"
                          " stored: DATA.settings.max_recovery_attempts}"),
                    "TOOLS = function (name, args) { return name === 'update_settings'"
                    " ? {settings: Object.assign({}, SERVED.settings, args)} : JSON.parse(JSON.stringify(SERVED)); };")
        self.assertEqual(seen, {"asked": [{"name": "update_settings", "arguments": {"max_recovery_attempts": 3}}],
                                "stored": 3})

    def test_a_call_the_app_refuses_is_a_refusal_in_its_own_words(self):
        seen = page(self.READY + """var said = ''; ANSWERS['tools/call'] = function () { return {error: {code: -1, message: 'not allowed'}}; };
            try { await callTool('pause_auto_recovery', {}); } catch (e) { said = e.message; }""" + say("said"))
        self.assertEqual(seen, "not allowed")

    def test_at_most_four_calls_are_out_at_once_and_the_rest_wait_their_turn(self):
        seen = page(self.READY + """POSTED = []; var held = [];
            ANSWERS['tools/call'] = function (p) { return new Promise(function (r) { held.push(function () { r({structuredContent: {n: p.arguments.n}}); }); }); };
            var answers = []; for (var i = 0; i < 6; i++) HOST.callTool('get_status', {n: i}).then(function (r) { answers.push(r.structuredContent.n); });
            await settle(); var first = called().length; held[0](); await settle(); var second = called().length;
            for (var k = 1; k < held.length; k++) held[k](); await settle();
            for (; k < held.length; k++) held[k](); await settle();"""
                    + say("{first: first, second: second, all: called().length, answers: answers}"))
        self.assertEqual(seen, {"first": 4, "second": 5, "all": 6, "answers": [0, 1, 2, 3, 4, 5]})

    def test_no_tool_is_called_before_the_app_has_answered_the_pages_first_word(self):
        """MCP Apps: nothing is asked of the app until ui/initialize is answered; what the page wants meanwhile waits."""
        seen = page("""HOST.callTool('get_status', {}); await settle(); var early = methods(); answerFirst(); await settle();"""
                    + say("{early: early, then: methods()}"),
                    "var answerFirst; var WORD = ANSWERS['ui/initialize'](); ANSWERS['ui/initialize'] = function () {"
                    " return new Promise(function (r) { answerFirst = function () { r(WORD); }; }); };")
        self.assertEqual(seen, {"early": ["ui/initialize"],
                                "then": ["ui/initialize", "ui/notifications/initialized", "tools/call"]})

    def test_the_hosts_own_questions_are_answered(self):
        seen = page("""hear({jsonrpc: '2.0', id: 'a', method: 'ping'}); hear({jsonrpc: '2.0', id: 'b', method: 'ui/resource-teardown', params: {}});
            hear({jsonrpc: '2.0', id: 'c', method: 'something/else'});"""
                    + say("POSTED.filter(function (m) { return m.method === undefined; })"))
        self.assertEqual([(m["id"], "result" in m, "error" in m) for m in seen],
                         [("a", True, False), ("b", True, False), ("c", False, True)])


@unittest.skipUnless(NODE, "needs Node to run the panel's own code")
class ThemeTests(unittest.TestCase):
    """The panel theme's System follows Antigravity's own theme, which the app says and Windows may contradict."""

    def stamps(self, **settings):
        return page("var before = stamp(); handOver(SERVED); await settle(); var read = stamp();"
                    " hear({jsonrpc: '2.0', method: 'ui/notifications/host-context-changed', params: {theme: 'light'}});"
                    + say("[before, read, stamp()]"), **settings)

    def test_system_follows_the_app_and_its_changes(self):
        self.assertEqual(self.stamps(panel_theme="system"), ["dark", "dark", "light"])
        self.assertEqual(self.stamps(panel_theme="same", theme="system"), ["dark", "dark", "light"])

    def test_a_chosen_theme_is_kept_whatever_the_app_says(self):
        self.assertEqual(self.stamps(panel_theme="dark"), ["dark", "dark", "dark"])
        self.assertEqual(self.stamps(panel_theme="same", theme="light"), ["dark", "light", "light"])

    def test_an_app_that_says_no_theme_leaves_the_frames_own(self):
        seen = page("handOver(SERVED); await settle();" + say("stamp()"), "CONTEXT = {};", panel_theme="system")
        self.assertEqual(seen, "")


@unittest.skipUnless(NODE, "needs Node to run the panel's own code")
class TabTests(unittest.TestCase):
    """The panel is always a tab of its own in the app, so it reads again on a return whatever display mode it is
    told, offers no way to open itself beside a chat, and is never drawn anew under the person."""

    def test_a_return_reads_again_though_the_app_says_inline(self):
        seen = page("""var NOW = 4102444800000; handOver(SERVED); await settle(); POSTED = [];
            Date.now = function () { return NOW; }; fire('window', 'focus'); await settle();"""
                    + say("called().map(function (c) { return c.name; })"))
        self.assertIn("open_settings", seen)

    def test_a_state_the_app_kept_is_read_again_at_once(self):
        """A conversation opened again shows the panel with the result of then (seen in Antigravity 2.42.0): a switch turned
        off elsewhere meanwhile stood on. A state just read is not asked for twice."""
        for age, asked, shown in ((600, 1, 0), (30, 0, 1)):
            with self.subTest(age=age):
                seen = page("""var NOW = 4102444800000; Date.now = function () { return NOW; };
                    SERVED.status.watcher = {last_tick_at: NOW / 1000 - %d};
                    handOver(SERVED); await settle();""" % age
                            + say("{asked: called().filter(function (c) { return c.name === 'open_settings'; }).length,"
                                  " shown: DATA.pending.length}"),
                            "TOOLS = function () { return Object.assign(JSON.parse(JSON.stringify(SERVED)), {pending: []}); };")
                self.assertEqual(seen, {"asked": asked, "shown": shown})

    def test_it_never_offers_to_open_beside_the_chat(self):
        seen = page("handOver(SERVED); await settle();" + say("!!byId('car-beside')"))
        self.assertIs(seen, False)

    def test_a_second_result_does_not_redraw_the_page(self):
        seen = page("handOver(SERVED); await settle(); var first = ROOT_NODE.children[0];"
                    " handOver(Object.assign({}, SERVED, {pending: []})); await settle();"
                    + say("[ROOT_NODE.children[0] === first, DATA.pending.length]"))
        self.assertEqual(seen, [True, 1])


if __name__ == "__main__":
    unittest.main()
