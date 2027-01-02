"""Exercise the product script through MCP Apps. Run via run.py to install the asset loader."""
import json
from pathlib import Path
import re
import unittest

from antigravity_auto_resume.mcp import panel
from test_mcp_app_host import ENGLISH, page, say
from test_mcpui_v063 import declared


READY = "handOver(SERVED); await settle();"
HOLD = """
var greeting = ANSWERS['ui/initialize']();
delete ANSWERS['ui/initialize'];
function answer() { hear({jsonrpc: '2.0', id: POSTED[0].id, result: greeting}); }
"""
BUTTONS = """ROOT_NODE.all(function(n) { return n.tagName === 'button'; }).length"""
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[4]
ASSETS = HERE.parents[1] / "assets/panel"


class Handshake(unittest.TestCase):
    def test_late_and_duplicate_answers_release_one_call(self):
        observed = page("""
            var request = HOST.callTool('get_status', {});
            await settle();
            var early = methods();
            answer(); answer(); await settle();
            var result = await request;
            handOver(SERVED); await settle();
            handOver(Object.assign({}, SERVED, {pending: []})); await settle();
            """ + say("[early, methods(), DATA.pending.length]"), HOLD)
        self.assertEqual(observed, [["ui/initialize"], ["ui/initialize", "ui/notifications/initialized",
                                                       "tools/call", "tools/call"], 1])

    def test_a_host_that_answers_after_the_page_gave_up_still_gets_its_result_drawn(self):
        observed = page("""
            var timeout = TIMERS.map(function (t) { return t.ms; });
            runTimers(); await settle();
            var silent = ROOT_NODE.textContent;
            answer(); await settle();
            handOver(SERVED); await settle();
            """ + say("[timeout, silent, methods(), drawn(), !!HOST]"), HOLD)
        self.assertEqual(observed, [[10000], ENGLISH["panel.unavailable"],
                                    ["ui/initialize", "ui/notifications/initialized"], True, False])

    def test_a_result_before_a_slow_answer_keeps_its_host(self):
        observed = page("""
            handOver(SERVED); await settle();
            runTimers(); await settle();
            var kept = !!HOST;
            answer(); await settle();
            """ + say("[kept, drawn(), !!HOST, methods().slice(0, 2)]"), HOLD)
        self.assertEqual(observed, [True, True, True, ["ui/initialize", "ui/notifications/initialized"]])

    def test_an_app_that_never_answers_or_refuses_leaves_a_page_that_says_so(self):
        for extra in ("delete ANSWERS['ui/initialize'];",
                      "ANSWERS['ui/initialize'] = function () { return {error: {code: -32000, message: 'no'}}; };",
                      "ANSWERS['tools/call'] = function () { return {isError: true, content: [], structuredContent: {}}; };"):
            with self.subTest(extra=extra):
                observed = page("runTimers(); await settle();" + say("[ROOT_NODE.textContent, !!HOST]"), extra)
                self.assertEqual(observed, [ENGLISH["panel.unavailable"], False])

    def test_late_notification_beats_the_outstanding_fallback(self):
        observed = page("""
            runTimers(); await settle();
            handOver(SERVED); await settle();
            hear({jsonrpc:'2.0', id: POSTED[2].id, result: {structuredContent:
                 Object.assign({}, SERVED, {pending: []})}});
            await settle();
            """ + say("[DATA.pending.length, called().map(c => c.name)]"),
                        "delete ANSWERS['tools/call'];")
        self.assertEqual(observed, [1, ["open_settings", "preview_recovery_message"]])

    def test_malformed_status_keeps_the_fallback_armed(self):
        observed = page("""
            handOver(Object.assign({}, SERVED, {status: []}));
            await settle(); runTimers(); await settle();
            """ + say("[drawn(), called().map(c => c.name)]"))
        self.assertEqual(observed, [True, ["open_settings", "preview_recovery_message"]])

    def test_terminal_refusal_names_the_reason_and_has_no_controls(self):
        observed = page("runTimers(); await settle();" + say("[ROOT_NODE.textContent," + BUTTONS + "]"),
                        """ANSWERS['tools/call'] = () => ({isError: true,
                           structuredContent: {error_code: 'state_busy'}});""")
        self.assertEqual(observed, [ENGLISH["panel.unavailable"] + ENGLISH["error.state_busy"], 0])

    def test_121_seconds_refreshes_once_even_while_preview_is_out(self):
        for age, count in [(120, 0), (121, 1)]:
            with self.subTest(age=age):
                observed = page("""
                    Date.now = () => 1800000000000;
                    SERVED.status.watcher = {last_tick_at: 1800000000 - %d};
                    """ % age + READY + """
                    fire('window','focus'); await settle();
                    """ + say("[called().filter(c => c.name === 'open_settings').length,DATA.pending.length]"),
                                """ANSWERS['tools/call'] = p => p.name === 'open_settings'
                                  ? {structuredContent: Object.assign({}, SERVED, {pending: []})} : undefined;""")
                self.assertEqual(observed, [count, 1 - count])


class Snapshot(unittest.TestCase):
    def test_exhaustion_is_local_to_one_pool(self):
        text = page("""
            SERVED.status.watcher = {usage: {read_at: Date.now()/1000, windows: [
                {bucket:'claude_gpt', window_minutes:60, used_percent:15},
                {bucket:'gemini', window_minutes:300, used_percent:100},
                {bucket:'claude_gpt', window_minutes:10080, used_percent:31}
            ]}};
            """ + READY + say("HERO.node.textContent"))
        self.assertIn("Gemini: 5-hour 0% left \u00b7 Claude and GPT: 1-hour 85% left \u00b7 weekly 69% left", text)

    def test_product_offers_only_its_recoverable_categories(self):
        from antigravity_auto_resume import reasons
        observed = page("SERVED.reasons = %s;" % json.dumps(reasons.OFFERED) + READY +
                        say("""[byId('car-preview-reason').options.map(o => o.value),
                            !!byId('car-allow_agent_created_threads'), !!byId('car-recover_network_transient'),
                            !!byId('car-recover_stream_interrupted')]"""))
        self.assertEqual(observed, [["usage_limit", "rate_limit_transient", "timeout", "server_5xx"],
                                    False, False, False])

    def test_unread_is_distinct_from_no_rows(self):
        observed = page("""
            SERVED.pending = [];
            SERVED.pending_error = 'placeholder';
            SERVED.pending_error_code = 'upgrade_pending';
            """ + READY + """
            var unread = ROOT_NODE.all(n => n.className === 'card pending').map(n => n.textContent);
            delete DATA.pending_error; render();
            """ + say("[unread, ROOT_NODE.all(n => n.className === 'card pending').length]"))
        self.assertEqual(observed, [[ENGLISH["panel.pending_title"] + ENGLISH["error.upgrade_pending"]], 0])

    def test_row_question_cancel_and_confirm_restore_focus(self):
        observed = page(READY + """
            var id = 'car-row-' + DATA.pending[0].interruption_id;
            var ask = () => { byId(id).focus(); byId(id).fire('change'); };
            ask();
            var group = byId(id+'-cancel').parentNode.parentNode;
            var question = [document.activeElement.id, group.getAttribute('role'),
                group.getAttribute('aria-labelledby') === group.children[0].getAttribute('id')];
            byId(id+'-cancel').onclick();
            var cancelled = document.activeElement === byId(id);
            ask(); byId(id+'-off').focus(); byId(id+'-off').onclick(); await settle();
            """ + say("[question, cancelled, document.activeElement === byId(id), DATA.pending[0].thread_enabled]"),
                        """TOOLS = (name, args) => name === 'disable_conversation_recovery'
                           ? {thread_id:args.thread_id} : {};""")
        self.assertEqual(observed, [["car-row-" + "a"*64 + "-cancel", "group", True], True, True, False])


class Actions(unittest.TestCase):
    def test_start_pause_resume_read_rows_and_keep_focus_draft_and_notice(self):
        for action, tool in [("start", "start_watcher"), ("pause", "pause_auto_recovery"),
                             ("resume", "resume_auto_recovery")]:
            with self.subTest(action=action):
                observed = page(READY + """
                    var button = byId(action === 'start' ? 'car-start' : 'car-pause');
                    var box = byId('car-observe_only');
                    box.checked = true; box.fire('change');
                    POSTED = [];
                    button.focus(); button.onclick(); await settle();
                    """ + say("""[called().filter(c => c.name !== 'preview_recovery_message').map(c => c.name),
                            DATA.pending[0].name, byId('car-observe_only').checked,
                            ROOT_NODE.textContent.includes(S['panel.start_ends_with_antigravity']),
                            document.activeElement === byId(document.activeElement.id)]"""),
                                "var action = '%s';" % action + """
                    SERVED.status.enabled = action !== 'resume';
                    SERVED.status.watcher_running = action !== 'start';
                    TOOLS = function(name) {
                      if (name === 'open_settings') {
                        var fresh = JSON.parse(JSON.stringify(SERVED));
                        fresh.pending[0].name = 'fresh';
                        return fresh;
                      }
                      if (name === 'start_watcher') return {state:'running', ends_with_antigravity:true};
                      return {enabled: action === 'resume'};
                    };""")
                self.assertEqual(observed, [[tool, "open_settings"], "fresh", True, action == "start", True])

    def test_an_unconfirmed_start_does_not_claim_a_watcher_or_read_again(self):
        observed = page(READY + """
            byId('car-start').onclick(); await settle();
            """ + say("[DATA.status.watcher_running, called().map(c => c.name).filter(n => n !== 'preview_recovery_message')]"),
                        "SERVED.status.watcher_running = false;")
        self.assertEqual(observed, [False, ["start_watcher"]])

    def test_save_only_changed_settings_and_keep_edits_made_in_flight(self):
        observed = page(READY + """
            function flip(id) {
              var box = byId('car-' + id);
              box.checked = !box.checked;
              box.fire('change');
            }
            flip('observe_only'); flip('observe_only');
            saveButton().focus(); saveButton().onclick(); await settle();
            var synced = byId('car-observe_only').checked;
            flip('observe_only');
            saveButton().focus(); saveButton().onclick();
            flip('notify_result');
            byId('car-pause').focus(); await settle();
            var stayed = document.activeElement === byId('car-pause');
            saveButton().focus(); saveButton().onclick(); await settle();
            """ + say("""[synced, stayed, document.activeElement === saveButton(),
                            called().filter(c => ['get_status','update_settings'].includes(c.name)),
                            Object.keys(DRAFT)]"""),
                        """var current = Object.assign({}, SERVED.settings, {observe_only:true, notify_result:true});
                           TOOLS = (name, args) => {
                             if (name === 'update_settings') Object.assign(current, args);
                             return {settings:Object.assign({}, current)};
                           };""", observe_only=False, notify_result=True)
        self.assertEqual(observed, [True, True, True, [
            {"name": "get_status", "arguments": {}},
            {"name": "update_settings", "arguments": {"observe_only": False}},
            {"name": "update_settings", "arguments": {"notify_result": False}}], []])

    def test_pause_does_not_steal_focus_on_a_late_reply(self):
        observed = page(READY + """
            var pause = byId('car-pause');
            pause.focus(); pause.onclick(); await settle();
            saveButton().focus();
            hear({jsonrpc:'2.0', id:held.id, result:{structuredContent:{enabled:false}}});
            await settle();
            """ + say("[DATA.status.enabled, document.activeElement === saveButton()]"),
                        """var held, normal = ANSWERS['tools/call'];
                           ANSWERS['tools/call'] = function(p) {
                             if (p.name === 'pause_auto_recovery') { held = POSTED[POSTED.length-1]; return; }
                             return normal(p);
                           };""")
        self.assertEqual(observed, [False, True])

    def test_refused_save_keeps_draft_and_gives_back_focus(self):
        observed = page(READY + """
            var box = byId('car-observe_only');
            box.checked = true; box.fire('change');
            saveButton().focus(); saveButton().onclick();
            document.activeElement = null; await settle();
            """ + say("""[document.activeElement === saveButton(), Object.keys(DRAFT),
                            footerNote().textContent.includes(S['error.state_busy'])]"""),
                        "TOOLS = () => ({error_code:'state_busy'});", observe_only=False)
        self.assertEqual(observed, [True, ["observe_only"], True])


class Assets(unittest.TestCase):
    def test_thumb_follows_light_and_dark_with_a_fallback(self):
        thumb = "::-webkit-scrollbar-thumb"
        self.assertEqual(declared(thumb, "background"), "var(--raised)")
        self.assertEqual(declared(thumb, "background-color"), "light-dark(var(--card-ground), var(--raised))")

    def test_the_script_names_its_own_global_and_tools(self):
        product = (ASSETS / "panel.js").read_text(encoding="utf8")
        # run.py redirects Path.read_text for the page under test. Read the reference independently.
        with (ROOT / "src/antigravity_auto_resume/mcp/assets/panel.js").open(encoding="utf8") as source:
            published = source.read()
        for pattern in [r"__ANTIGRAVITY_AUTO_RESUME\w+", r"'(?:open_settings|get_status|list_pending|update_settings|"
                        r"preview_recovery_message|start_watcher|(?:pause|resume)_auto_recovery|"
                        r"(?:enable|disable)_conversation_recovery)'"]:
            self.assertEqual(set(re.findall(pattern, product)), set(re.findall(pattern, published)))
        self.assertNotIn("__CODEX_AUTO_RESUME", product)
        self.assertEqual(product, panel._SCRIPT)

    def test_every_panel_word_is_in_each_product_catalog(self):
        names, prefixes = panel.panel_keys()
        own = ROOT / "rust/product/words"
        core = ROOT / "rust/base/src/rust/crates/car-words/locales"
        excluded = set((own / "left-out.txt").read_text(encoding="utf8").splitlines())
        self.assertEqual(len(list(own.glob("*.json"))), 22)
        for source in own.glob("*.json"):
            with self.subTest(locale=source.stem):
                published = ROOT / "src/antigravity_auto_resume/locales" / source.name
                expected = json.loads(published.read_text(encoding="utf8"))
                needed = set(names) | {key for key in expected if key.startswith(prefixes)}
                self.assertFalse(needed & excluded)
                # The page gets the core's catalog with ours laid over it and the left-out keys gone
                # (car-words/build_support.rs). A key missing there would show the page's built-in English.
                words = json.loads((core / source.name).read_text(encoding="utf8"))
                words.update(json.loads(source.read_text(encoding="utf8")))
                self.assertEqual(sorted(key for key in needed if not words.get(key)), [])