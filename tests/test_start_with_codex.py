"""v0.6.9: the watcher starts when Codex starts this plugin's MCP server, if a person asked for that.

What is pinned here is what the switch may and may not do. It is off by default and offered only in
the Dashboard. It starts exactly what Start watcher starts, only while no watcher runs and no
installation holds its lock, and it never raises: a failure in it must never cost Codex the panel.
Every test runs against a scratch home with the launch itself patched out, so nothing here starts a
real watcher or touches the installer's real lock.
"""
from __future__ import annotations

import io
import json
import os
from pathlib import Path
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

from antigravity_auto_resume import config, control, l10n, mcpserver, settings, windows


class FakeProcess:
    pid = 4242


class StartForCodexTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.paths = config.Paths(Path(self.temporary.name))
        self.paths.ensure()
        self.control = control.Control(self.paths)
        (self.paths.home / "watcher-launcher.py").write_text("# launcher\n", encoding="utf-8")
        self.launches = []

        def launch(_self, extra_flags=0, *, launcher_only=False, on_its_own=False):
            self.assertTrue(launcher_only, "a start for Codex goes through the stable launcher only")
            self.launches.append(extra_flags)
            return FakeProcess()

        for target, value in ((control.Control, ("watcher_running", False)),
                              (windows, ("install_in_progress", False)),
                              (windows, ("process_context", {"in_job": False}))):
            patcher = patch.object(target, value[0], return_value=value[1])
            patcher.start()
            self.addCleanup(patcher.stop)
        patcher = patch.object(control.Control, "_launch_watcher", launch)
        patcher.start()
        self.addCleanup(patcher.stop)

    def turn_on(self):
        self.control.update_settings({"start_with_codex": True})

    def logged(self):
        return self.paths.codex_start_log.read_text(encoding="utf-8").splitlines()

    def test_it_is_off_by_default_and_then_starts_nothing(self):
        self.assertIs(settings.FIELDS["start_with_codex"][0], False)
        self.assertTrue(self.control.start_for_codex().endswith("; off"))
        self.assertEqual(self.launches, [])

    def test_on_it_starts_the_watcher_once(self):
        self.turn_on()
        self.assertIn("started pid 4242", self.control.start_for_codex())
        self.assertEqual(self.launches, [0])

    def test_it_never_starts_a_second_watcher(self):
        self.turn_on()
        with patch.object(control.Control, "watcher_running", return_value=True):
            self.assertTrue(self.control.start_for_codex().endswith("already running"))
        self.assertEqual(self.launches, [])

    def test_a_probe_that_cannot_say_starts_nothing(self):
        # Start watcher, pressed by a person, starts on an unknown probe; an automatic start
        # does not guess.
        self.turn_on()
        with patch.object(control.Control, "watcher_running", return_value=None):
            self.assertIn("not started", self.control.start_for_codex())
        self.assertEqual(self.launches, [])

    def test_it_waits_for_an_installation_to_finish(self):
        self.turn_on()
        for busy in (True, None):
            with self.subTest(busy=busy), patch.object(windows, "install_in_progress", return_value=busy):
                self.assertIn("not started", self.control.start_for_codex())
        self.assertEqual(self.launches, [])

    def test_a_job_that_would_end_the_watcher_starts_nothing(self):
        """What Codex 26.915 does, measured: KILL_ON_JOB_CLOSE and no breakaway. Starting a watcher
        there means starting one that is killed when Codex cancels the server a few seconds later, and
        a watcher killed mid-tick cannot say whether it sent anything. So nothing is started."""
        self.turn_on()
        context = {"in_job": True, "kill_on_close": True, "breakaway_ok": False, "silent_breakaway_ok": False}
        with patch.object(windows, "process_context", return_value=context):
            line = self.control.start_for_codex()
        self.assertIn("in a job (kill on close)", line)
        self.assertTrue(line.endswith("not started: this Antigravity ends what its plugins start"))
        self.assertEqual(self.launches, [])

    def test_it_leaves_a_job_that_lets_it(self):
        self.turn_on()
        cases = (({"in_job": True, "kill_on_close": True, "breakaway_ok": True, "silent_breakaway_ok": False},
                  windows.CREATE_BREAKAWAY_FROM_JOB),
                 # A job whose children leave anyway needs no request, and one that keeps them but does
                 # not end them is a job a watcher can live in.
                 ({"in_job": True, "kill_on_close": True, "breakaway_ok": True, "silent_breakaway_ok": True}, 0),
                 ({"in_job": True, "kill_on_close": False, "breakaway_ok": False, "silent_breakaway_ok": False}, 0),
                 ({"in_job": False}, 0))
        for context, flags in cases:
            with self.subTest(context=context):
                self.launches.clear()
                with patch.object(windows, "process_context", return_value=context):
                    self.control.start_for_codex()
                self.assertEqual(self.launches, [flags])

    def test_without_the_stable_launcher_it_starts_nothing(self):
        # Uninstalling from Codex removes the launcher and keeps the program files: nothing may
        # bring back a watcher through them.
        self.turn_on()
        (self.paths.home / "watcher-launcher.py").unlink()
        self.assertTrue(self.control.start_for_codex().endswith("not started: not installed"))
        self.assertEqual(self.launches, [])

    def test_the_real_launch_refuses_to_fall_back_to_the_entry_script(self):
        (self.paths.home / "watcher-launcher.py").unlink()
        patch.stopall()
        with patch("subprocess.Popen") as popen:
            with self.assertRaises(control.ControlError):
                control.Control._launch_watcher(self.control, launcher_only=True)
        popen.assert_not_called()

    def test_a_refused_breakaway_is_retried_inside_the_job(self):
        self.turn_on()
        attempts = []

        def launch(_self, extra_flags=0, *, launcher_only=False, on_its_own=False):
            attempts.append(extra_flags)
            if extra_flags:
                raise PermissionError(5, "Access is denied")
            return FakeProcess()

        context = {"in_job": True, "kill_on_close": True, "breakaway_ok": True, "silent_breakaway_ok": False}
        with patch.object(windows, "process_context", return_value=context), \
                patch.object(control.Control, "_launch_watcher", launch):
            line = self.control.start_for_codex()
        self.assertEqual(attempts, [windows.CREATE_BREAKAWAY_FROM_JOB, 0])
        self.assertIn("inside the job", line)

    def test_it_never_raises(self):
        self.turn_on()
        with patch.object(control.Control, "_launch_watcher", side_effect=OSError("no")):
            self.assertTrue(self.control.start_for_codex().endswith("failed: OSError"))
        with patch.object(windows, "process_context", side_effect=RuntimeError("no")):
            self.assertIn("failed: RuntimeError", self.control.start_for_codex())

    def test_each_start_leaves_one_content_free_line_and_the_log_stays_short(self):
        for _ in range(control.CODEX_START_LOG_LINES + 7):
            self.control.start_for_codex()
        lines = self.logged()
        self.assertEqual(len(lines), control.CODEX_START_LOG_LINES)
        self.assertRegex(lines[-1], r"^\[\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\] pid \d+; not in a job; off$")
        self.assertNotIn(str(self.paths.home), "\n".join(lines))

    def test_a_missing_logs_directory_is_not_created_for_it(self):
        self.paths.codex_start_log.parent.joinpath(config.OWNER_MARKER).unlink(missing_ok=True)
        for child in self.paths.logs_dir.iterdir():
            child.unlink()
        self.paths.logs_dir.rmdir()
        self.control.start_for_codex()
        self.assertFalse(self.paths.logs_dir.exists())


class PlugReasonTests(unittest.TestCase):
    """v0.6.16-beta.3, issue #31: an edition's start with Codex that was on and started nothing left
    "off" in antigravity-start.log, as if nobody had turned it on. Core now asks the plug why (Plug.start_held)
    and writes it; tells a route it named what became of it (`told`); and, asked to, looks once more a
    few seconds after a start, so a watcher that ended at once is said too."""

    setUp = StartForCodexTests.setUp
    turn_on = StartForCodexTests.turn_on
    logged = StartForCodexTests.logged

    class Route:
        def __init__(self):
            self.words = []

        def start(self, command):
            return {"pid": 5150}

        def told(self, word):
            self.words.append(word)

    def plug(self, *, route=None, held=None):
        from antigravity_auto_resume.domain.plug import DEFER, Plug

        class Fake(Plug):
            def start_route(self, request):
                return DEFER if route is None else route

            def start_held(self):
                return held
        return Fake()

    def layer(self, **kwargs):
        return control.Control(self.paths, plug=self.plug(**kwargs))

    def test_a_held_start_says_why(self):
        self.assertTrue(self.layer(held="compat_unknown").start_for_codex().endswith("; off (held: compat_unknown)"))
        self.assertEqual(self.launches, [])

    def test_nothing_on_is_still_a_bare_off(self):
        self.assertTrue(self.layer(held=None).start_for_codex().endswith("; off"))

    def test_only_a_short_closed_word_is_written(self):
        for held in ("C:\\Users\\x", "x" * 33, "Compat", "", 7):
            with self.subTest(held=held):
                self.assertTrue(self.layer(held=held).start_for_codex().endswith("; off"))

    def test_a_route_is_told_what_core_made_of_it(self):
        route = self.Route()
        self.assertIn("started pid 4242", self.layer(route=route).start_for_codex())
        with patch.object(control.Control, "watcher_running", return_value=True):
            self.assertTrue(self.layer(route=route).start_for_codex().endswith("already running"))
        self.assertEqual(route.words, ["started", "running"])

    def test_a_route_whose_told_raises_costs_nothing(self):
        route = self.Route()
        route.told = lambda word: 1 / 0
        self.assertIn("started pid 4242", self.layer(route=route).start_for_codex())

    def test_a_watcher_that_ended_at_once_gets_a_second_line(self):
        self.turn_on()
        from antigravity_auto_resume.control import codexstart
        with patch.object(codexstart, "_process_there", return_value=False),                 patch.object(codexstart, "HANDOVER_LOOKS", (0, 0)):
            self.control.start_for_codex(confirm_seconds=1)
        self.assertIn("the watcher started as pid 4242 ended within 1 s", self.logged()[-1])

    def test_a_launcher_that_handed_over_is_not_called_ended(self):
        """The launcher hands over to a fresh copy of itself where the state is newer than its engine, and the
        copy sleeps 2 s before it starts the watcher (watcher_launcher._relaunch_once): the pid the start made is
        gone at once, and the watcher is there seconds later. It is looked for more than once, the first look
        later than the copy's sleep, so that is not said to have ended."""
        self.turn_on()
        from antigravity_auto_resume.control import codexstart
        slept = []
        answers = iter([False, False, True])        # the start's own ask, then the first look, then the second
        with patch.object(codexstart, "_process_there", return_value=False),                 patch.object(codexstart.time, "sleep", side_effect=slept.append),                 patch.object(control.Control, "watcher_running", side_effect=lambda *a: next(answers)):
            self.control.start_for_codex(confirm_seconds=8)
        self.assertEqual([line for line in self.logged() if "ended within" in line], [])
        self.assertEqual(slept, list(codexstart.HANDOVER_LOOKS))
        self.assertGreater(codexstart.HANDOVER_LOOKS[0], 2)
        self.assertGreater(sum(codexstart.HANDOVER_LOOKS), 4)

    def test_a_watcher_still_there_or_no_start_adds_no_line(self):
        self.turn_on()
        from antigravity_auto_resume.control import codexstart
        with patch.object(codexstart, "_process_there", return_value=True), \
                patch.object(codexstart, "CONFIRM_POLL_SECONDS", 0.01):
            self.control.start_for_codex(confirm_seconds=0.05)
        with patch.object(control.Control, "watcher_running", return_value=True), \
                patch.object(codexstart, "_process_there", side_effect=AssertionError("no start, no look")):
            self.control.start_for_codex(confirm_seconds=1)
        self.assertEqual([line for line in self.logged() if "ended within" in line], [])

    def test_the_mcp_server_asks_for_the_look(self):
        from antigravity_auto_resume.control import codexstart
        from antigravity_auto_resume.mcp import server as mcp_server
        made = {}
        real = threading.Thread

        def capture(*args, **kwargs):
            made.update(kwargs)
            return real(target=lambda **_kw: None)

        with tempfile.TemporaryDirectory() as home, \
                patch("threading.Thread", capture), \
                patch.object(mcp_server, "Control"), patch.object(mcp_server, "Server"):
            mcpserver.main(["--home", home])
        self.assertEqual(made.get("kwargs"), {"confirm_seconds": codexstart.CONFIRM_SECONDS})


class StartWatcherFromCodexTests(unittest.TestCase):
    """v0.6.10: Start watcher, asked of the MCP server, says how long the watcher it starts lasts.

    The server runs in the job Codex puts it in, and Start watcher asks nothing of that job. Codex
    26.915 (measured, v0.6.9-alpha) gives it KILL_ON_JOB_CLOSE and no breakaway, so a watcher started
    from the panel or the tool stops when Antigravity ends that server; the reply may not report that as a
    lasting start. It reads the job as the start with Codex does (control.ends_with_job)."""

    KILL = {"in_job": True, "kill_on_close": True, "breakaway_ok": False, "silent_breakaway_ok": False}
    STARTS = {"running": {"started": True, "confirmed": True, "state": "running", "reason": None},
              "unconfirmed": {"started": True, "confirmed": False, "state": "unconfirmed",
                              "reason": "unconfirmed"},
              "exited": {"started": True, "confirmed": False, "state": "exited", "reason": "exited"},
              "already-running": {"started": False, "confirmed": True, "state": "already-running",
                                  "reason": "already running"}}

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.control = control.Control(config.Paths(Path(self.temporary.name)))
        self.server = mcpserver.Server(self.control, io.StringIO(), io.StringIO())

    def call(self, context, state="running"):
        """(the reply's text, its structured half, how often the job was asked about), with the start
        itself patched out: what is pinned here is the reply, not the launch."""
        asked = []

        def context_of_this_process():
            asked.append(1)
            if isinstance(context, BaseException):
                raise context
            return dict(context)

        with patch.object(control.Control, "start_watcher", return_value=dict(self.STARTS[state])),                 patch.object(windows, "process_context", side_effect=context_of_this_process):
            reply = self.server._tool_start_watcher({})
        return reply["content"][0]["text"], reply["structuredContent"], len(asked)

    def test_a_start_inside_a_job_that_ends_it_is_not_a_lasting_start(self):
        text, data, _asked = self.call(self.KILL)
        self.assertTrue(text.startswith(mcpserver.Server.START_WORDING["running"] + " "), text)
        self.assertIn("it stops when Antigravity closes, if not sooner", text)
        # The way out has to be one a person can take. "Start it from the Dashboard" was not: the
        # Dashboard starts a watcher in its own job, and one opened from this watcher's icon is in
        # Codex's; while this watcher runs it has nothing to start. The Start menu's entry, once Codex
        # has closed, and the sign-in start are launched by Windows.
        self.assertIn("Once Antigravity has closed, open Antigravity Auto Resume from the Start menu and start it "
                      "there", text)
        self.assertIn("Run at Windows sign-in", text)
        self.assertNotIn("start it from the Dashboard", text)
        self.assertEqual((data["state"], data["ends_with_antigravity"]), ("running", True))

    def test_the_job_is_read_as_the_start_with_codex_reads_it(self):
        """Start watcher asks nothing of the job, so a job that ends what it holds ends it even where
        the job would have let it leave on request; only a job whose children leave anyway, one
        that ends nobody, or no job at all lets it outlive Codex."""
        cases = ((self.KILL, True),
                 (dict(self.KILL, breakaway_ok=True), True),
                 (dict(self.KILL, silent_breakaway_ok=True), False),
                 (dict(self.KILL, kill_on_close=False), False),
                 ({"in_job": False}, False),
                 (dict(self.KILL, kill_on_close=None), None),
                 ({"in_job": None}, None),
                 ({}, None))
        for context, ends in cases:
            with self.subTest(context=context):
                self.assertIs(control.ends_with_job(context), ends)
                self.assertIs(self.call(context)[1]["ends_with_antigravity"], ends)
        # The refusal of the start with Codex is the same reading, asked for a start that does ask
        # to leave where the job lets it.
        self.assertIs(control.ends_with_job(dict(self.KILL, breakaway_ok=True), leaving=True), False)

    def test_a_start_that_outlives_codex_is_reported_as_it_always_was(self):
        text, data, _asked = self.call({"in_job": False})
        self.assertEqual(text, mcpserver.Server.START_WORDING["running"])
        self.assertIs(data["ends_with_antigravity"], False)

    def test_where_windows_would_not_say_it_may_stop(self):
        for context in ({"in_job": None}, RuntimeError("no")):
            with self.subTest(context=repr(context)):
                text, data, _asked = self.call(context)
                self.assertIn("it may stop when Antigravity closes", text)
                self.assertNotIn("it stops when Antigravity closes", text)
                self.assertIsNone(data["ends_with_antigravity"])

    def test_an_unconfirmed_start_says_it_too_and_still_does_not_say_running(self):
        text, data, _asked = self.call(self.KILL, "unconfirmed")
        self.assertEqual(text, mcpserver.Server.START_WORDING["unconfirmed"] + " "
                         + mcpserver.Server.ENDS_WITH_ANTIGRAVITY[True])
        self.assertNotIn("is running", text)
        self.assertIs(data["ends_with_antigravity"], True)

    def test_nothing_is_said_of_a_watcher_this_start_did_not_leave_running(self):
        # Already running: started elsewhere, and the job is not even asked about.
        text, data, asked = self.call(self.KILL, "already-running")
        self.assertEqual(text, mcpserver.Server.START_WORDING["already-running"])
        self.assertNotIn("ends_with_antigravity", data)
        self.assertEqual(asked, 0)
        # Exited: nothing is running to stop with Codex; the fact is still carried.
        text, data, _asked = self.call(self.KILL, "exited")
        self.assertEqual(text, mcpserver.Server.START_WORDING["exited"])
        self.assertIs(data["ends_with_antigravity"], True)

    def test_the_sentences_never_claim_a_running_watcher_and_the_panel_says_them_in_every_language(self):
        english = l10n._read("en")
        sentences = {("server", ends): sentence for ends, sentence in mcpserver.Server.ENDS_WITH_ANTIGRAVITY.items()}
        sentences.update({("panel", key): english[key]
                          for key in ("panel.start_ends_with_antigravity", "panel.start_may_end_with_antigravity")})
        for where, sentence in sentences.items():
            with self.subTest(where=where):
                self.assertNotIn("is running", sentence)
                # Nor a start that would not last: every one names the Start menu's entry.
                self.assertIn("Antigravity Auto Resume from the Start menu", sentence)
                self.assertNotIn("keep it running", sentence)
        script = (Path(__file__).resolve().parents[1] / "src" / "antigravity_auto_resume" / "mcp" / "assets"
                  / "panel.js").read_text(encoding="utf-8")
        self.assertIn("payload.ends_with_antigravity", script)
        for key in ("panel.start_ends_with_antigravity", "panel.start_may_end_with_antigravity"):
            self.assertIn("'%s'" % key, script)
            for locale in l10n.LOCALES:
                with self.subTest(key=key, locale=locale):
                    self.assertTrue(l10n._read(locale).get(key, "").strip())
                    # The entry keeps its name in every language: it is what the Start menu shows.
                    self.assertIn("Antigravity Auto Resume", l10n._read(locale)[key])

    def test_the_panel_says_it_after_a_start_running_or_not_yet_confirmed(self):
        """The panel's Start watcher says what the server's reply says, driven through the panel's
        own code: after a start that is running or not yet confirmed, where the job ends it or
        Windows would not say - an unconfirmed start used to say nothing of it - and after nothing
        else."""
        import shutil
        if not shutil.which("node"):
            self.skipTest("needs Node to run the panel's own code")
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        from test_mcpui_v064 import run_page, say, snapshot

        def notice(state, ends, locale="en"):
            reply = {"state": state, "started": state != "already-running"}
            if ends != "absent":
                reply["ends_with_antigravity"] = ends
            # The panel speaks the chosen language, which the snapshot's settings carry.
            data = snapshot(interface_language=locale)
            data["status"]["watcher_running"] = False
            return run_page("""
              window.autoResumeHost.callTool = HOST.callTool = function (name) {
                if (name === 'start_watcher') return Promise.resolve({structuredContent: %s});
                return new Promise(function () {});
              };
              HERO.start.onclick();
              await settle();
              """ % json.dumps(reply) + say("HERO.message.textContent"), data=data, locale=locale)

        ends, may = "panel.start_ends_with_antigravity", "panel.start_may_end_with_antigravity"
        unconfirmed, exited = "panel.start_unconfirmed", "panel.start_exited"
        for locale in ("en", "ko"):
            words = l10n.catalog(locale)
            cases = ((("running", True), words[ends]),
                     (("running", None), words[may]),
                     (("running", False), ""),
                     (("unconfirmed", True), words[unconfirmed] + " " + words[ends]),
                     (("unconfirmed", None), words[unconfirmed] + " " + words[may]),
                     (("unconfirmed", False), words[unconfirmed]),
                     (("exited", True), words[exited]),
                     (("already-running", "absent"), ""))
            for (state, told), expected in cases:
                with self.subTest(locale=locale, state=state, ends=told):
                    self.assertEqual(notice(state, told, locale), expected)


class StarterThreadTests(unittest.TestCase):
    def test_the_start_for_codex_thread_is_a_daemon(self):
        """A finished server waits STARTER_GRACE_SECONDS for the start and never more: the thread
        is a daemon, so the interpreter does not wait for it - nor for the advanced route's 30 s
        PowerShell on it - at exit, and the process does not linger past the grace."""
        from antigravity_auto_resume.mcp import server as mcp_server
        made = {}
        real = threading.Thread

        def capture(*args, **kwargs):
            made["thread"] = real(*args, **kwargs)
            return made["thread"]

        with tempfile.TemporaryDirectory() as home, \
                patch("threading.Thread", capture), \
                patch.object(mcp_server, "Control"), patch.object(mcp_server, "Server"):
            mcpserver.main(["--home", home])
        self.assertEqual(made["thread"].name, "start-for-codex")
        self.assertTrue(made["thread"].daemon)


class ContextWordsTests(unittest.TestCase):
    def test_the_words_say_only_fixed_things(self):
        words = control._context_words
        self.assertEqual(words({}), "job unknown")
        self.assertEqual(words({"in_job": False, "packaged": False}), "not in a job")
        self.assertEqual(words({"in_job": True, "kill_on_close": True, "breakaway_ok": True,
                                "silent_breakaway_ok": False, "packaged": True}),
                         "in a job (kill on close, may leave), packaged")
        self.assertEqual(words({"in_job": True, "kill_on_close": None}), "in a job (limits unknown)")
        self.assertEqual(words({"in_job": True, "kill_on_close": False, "breakaway_ok": False,
                                "silent_breakaway_ok": False}), "in a job (no limits read)")


class ProcessContextTests(unittest.TestCase):
    def test_it_answers_with_booleans_or_nothing(self):
        facts = windows.process_context()
        self.assertEqual(set(facts), {"in_job", "kill_on_close", "breakaway_ok",
                                      "silent_breakaway_ok", "packaged"})
        for value in facts.values():
            self.assertIn(value, (True, False, None))
        if os.name == "nt":
            self.assertIsNotNone(facts["in_job"])

    def test_the_installer_lock_is_the_installers(self):
        root = Path(__file__).resolve().parents[1]
        for script in ("build/install/install.ps1", "scripts/bootstrap.ps1"):
            self.assertIn("'%s'" % windows.INSTALL_LOCK, (root / script).read_text(encoding="utf-8"), script)

    @unittest.skipUnless(os.name == "nt", "a Windows named mutex")
    def test_the_installer_lock_is_only_ever_opened(self):
        # A name of the test's own: the real installer lock is never touched. Opened and never
        # created, a name nobody holds stays a name nobody holds.
        name = "Local\\AntigravityAutoResume.Install.test-%d" % os.getpid()
        # Where install_in_progress reads it: win/homelock.py. On the windows front the name
        # would be replaced and the real installer lock looked at instead.
        with patch("antigravity_auto_resume.win.homelock.INSTALL_LOCK", name):
            self.assertIs(windows.install_in_progress(), False)
            self.assertIs(windows.install_in_progress(), False, "the first look created it")
            held, release = threading.Event(), threading.Event()

            def hold():
                import ctypes
                kernel = ctypes.WinDLL("kernel32", use_last_error=True)
                kernel.CreateMutexW.restype = ctypes.c_void_p
                handle = kernel.CreateMutexW(None, True, name)
                held.set()
                release.wait(10)
                kernel.ReleaseMutex(ctypes.c_void_p(handle))
                kernel.CloseHandle(ctypes.c_void_p(handle))

            holder = threading.Thread(target=hold)
            holder.start()
            try:
                held.wait(10)
                self.assertIs(windows.install_in_progress(), True)
            finally:
                release.set()
                holder.join(10)


class SurfaceTests(unittest.TestCase):
    def test_no_surface_offers_it(self):
        """Measured on Codex 26.915 (v0.6.9-alpha): a watcher started from the MCP server is killed with
        that server, seconds later, because Codex runs it in a job with KILL_ON_JOB_CLOSE and no
        breakaway. A switch that never leaves a watcher running is not shown, so `describe()` - which
        the Dashboard, the panel and the MCP schema are all drawn from - does not carry it."""
        self.assertIn("start_with_codex", settings.NOT_YET_OFFERED)
        self.assertEqual([entry for entry in settings.describe() if entry["name"] == "start_with_codex"], [])
        self.assertNotIn("start_with_codex", mcpserver.settings_schema()["properties"])
        self.assertIs(settings.DEFAULTS["start_with_codex"], False)

    def test_the_mcp_server_starts_it_only_for_an_installation(self):
        calls = []
        with patch.object(control.Control, "start_for_codex", lambda self, **_kw: calls.append(self.paths.home)), \
                patch.object(mcpserver.Server, "serve", return_value=0), \
                tempfile.TemporaryDirectory() as home:
            self.assertEqual(mcpserver.main(["--home", home]), 0)
            self.assertEqual(calls, [Path(home).resolve()])
            calls.clear()
            # A source checkout: PROJECT_ROOT is not an installation's app folder.
            with patch.object(config, "PROJECT_ROOT", Path(home) / "checkout"):
                self.assertEqual(mcpserver.main([]), 0)
            self.assertEqual(calls, [])


class PanelOffTests(unittest.TestCase):
    """v0.6.16-beta.3, issue #31 item 4: Codex started its plugin, no watcher runs and nothing starts it. The panel
    said "Watcher not running" and offered Start watcher, whose start is made inside Antigravity and may end with it;
    what lasts was said only after a start. Now, under Start watcher, it says how the watcher starts for good -
    and that nothing will start it where Run at Windows sign-in is off. The standard edition starts nothing
    itself for it; it only says so."""

    KEYS = ("panel.off_no_sign_in", "panel.off_sign_in")

    def shown(self, **status):
        import shutil
        if not shutil.which("node"):
            self.skipTest("needs Node to run the panel's own code")
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        from test_mcpui_v064 import run_page, say, snapshot
        data = snapshot()
        data["status"] = dict(data["status"], **status)
        return run_page(say("ROOT_NODE.textContent"), data=data)

    def test_with_sign_in_off_it_says_nothing_starts_it_and_how(self):
        text = self.shown(watcher_running=False, startup_enabled=False)
        self.assertIn(l10n.catalog("en")["panel.off_no_sign_in"], text)
        self.assertNotIn(l10n.catalog("en")["panel.off_sign_in"], text)

    def test_with_sign_in_on_it_says_the_start_that_lasts(self):
        text = self.shown(watcher_running=False, startup_enabled=True)
        self.assertIn(l10n.catalog("en")["panel.off_sign_in"], text)

    def test_a_running_watcher_or_a_status_that_does_not_say_shows_neither(self):
        for status in ({"watcher_running": True, "startup_enabled": False}, {"watcher_running": False}):
            with self.subTest(status=status):
                text = self.shown(**status)
                for key in self.KEYS:
                    self.assertNotIn(l10n.catalog("en")[key], text)

    def test_every_language_says_it_and_the_fallback_is_the_english(self):
        from antigravity_auto_resume.mcp import panel as mcpui
        for key in self.KEYS:
            self.assertIn("t('%s', '%s')" % (key, l10n.catalog("en")[key]), mcpui._SCRIPT)
            for locale in l10n.LOCALES:
                with self.subTest(key=key, locale=locale):
                    self.assertTrue(l10n._read(locale).get(key))


if __name__ == "__main__":
    unittest.main()
