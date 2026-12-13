"""The shared control surface and the JSON bridge the front ends drive it through.

Two things are being protected here.

The first is that every interface means the same thing. The command line, the Codex
skill, the MCP server and the standalone settings window all call this layer, so a
value written by one has to be exactly what the others read back.

The second is that control stays control. Nothing in this layer may recover: no action
here sends a continuation, resolves a thread by anything but its exact id, or hands a
record a shortcut past the watcher's gates. "Retry now" in particular only moves a
schedule forward - the tests assert on the state it leaves behind, because a version
that quietly submitted would still look like it worked from the outside.
"""
from __future__ import annotations

import ast
from contextlib import contextmanager
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import call, patch

from antigravity_auto_resume import (config, control, controlcli, settings,
                               startup, store as store_module, windows)
from antigravity_auto_resume.control import watcher  # where the waits and the stop event are read
from antigravity_auto_resume.store import Store, StoreError
from antigravity_auto_resume.windows import AdapterError, Mutex

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)        # srcscan lives next to this file

import srcscan  # noqa: E402

SRC = str(Path(__file__).resolve().parents[1] / "src")
THREAD = "0a1b2c3d-0001-7000-8000-000000000001"
TURN = "0a1b2c3d-0002-7000-8000-000000000002"
KEY = "a" * 64
OTHER_KEY = "b" * 64


def detection(key=KEY, thread_id=THREAD, category="usage_limit"):
    return {"thread_id": thread_id, "turn_id": TURN, "completed_at": 110.0,
            "started_at": 105.0, "ordinal": 2, "interruption_id": key,
            "reset_at": 150.0, "limit_type": "codex.primary", "uncertain": False,
            "category": category}


class ControlTestCase(unittest.TestCase):
    """Every test runs against an isolated home; nothing touches the real install."""

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.home = Path(self.temporary.name)
        self.paths = config.Paths(self.home)
        self.paths.ensure()
        self.control = control.Control(self.paths)
        # The watcher probe and the registry are the only Codex/Windows dependencies in
        # this layer; both are patched so the tests describe the layer, not the machine.
        self.running = patch.object(control.Control, "watcher_running", return_value=False)
        self.startup = patch.object(control.Control, "startup_enabled", return_value=False)
        # The reader alone was not enough: the writer stayed live, so a bridge that ever
        # read a flag with bool() again - or the old bridge, run to see a fix fail first -
        # wrote this checkout into the real Run key (RegistryIsolationTests). Every registry
        # call the startup layer makes, read or write, goes to a key-tree fake instead.
        from test_cli import FakeWinreg
        self.registry = FakeWinreg()
        self.winreg = patch.object(startup, "_winreg", return_value=self.registry)
        self.winreg.start()
        self.running.start()
        self.startup.start()
        # The installer's lock under a name of the test's own, where install_in_progress reads it
        # (win/homelock.py): a real installation on this PC, or another test that holds the real
        # name, refuses no start here, and nothing here ever holds the real one.
        self.install_lock = patch("antigravity_auto_resume.win.homelock.INSTALL_LOCK",
                                  "Local\\AntigravityAutoResume.Install.test-%d" % os.getpid())
        self.install_lock.start()

    def tearDown(self):
        self.install_lock.stop()
        self.startup.stop()
        self.running.stop()
        self.winreg.stop()
        self.temporary.cleanup()

    def register(self, **kwargs):
        with Store(self.paths.state_dir) as store:
            store.register(detection(**kwargs), 100.0)


class SettingsSurfaceTests(ControlTestCase):
    def test_reads_defaults_before_anything_is_written(self):
        self.assertEqual(self.control.get_settings(), settings.defaults())

    def test_settings_file_is_not_created_by_reading(self):
        self.control.get_settings()
        self.assertFalse(self.paths.settings_file.exists())

    def test_update_persists_and_reads_back(self):
        self.control.update_settings({"max_recovery_attempts": 9})
        self.assertEqual(self.control.get_settings()["max_recovery_attempts"], 9)

    def test_invalid_update_is_refused_with_a_showable_message(self):
        with self.assertRaises(control.ControlError) as caught:
            self.control.update_settings({"max_recovery_attempts": 999})
        self.assertIn("max_recovery_attempts", str(caught.exception))

    def test_unknown_setting_is_refused(self):
        with self.assertRaises(control.ControlError):
            self.control.update_settings({"retry_unknown_failures": True})

    def test_restore_defaults_writes_a_complete_file(self):
        self.control.update_settings({"max_recovery_attempts": 9})
        self.control.restore_defaults()
        self.assertEqual(self.control.get_settings(), settings.defaults())

    def test_describe_matches_what_update_accepts(self):
        for entry in self.control.describe_settings():
            if entry["type"] == "boolean":
                self.control.update_settings({entry["name"]: False})
                self.assertIs(self.control.get_settings()[entry["name"]], False)
            for choice in entry.get("choices", ()):
                with self.subTest(name=entry["name"], choice=choice):
                    self.control.update_settings({entry["name"]: choice})
                    self.assertEqual(self.control.get_settings()[entry["name"]], choice)

    def test_the_theme_round_trips_and_a_bad_one_is_refused_by_name(self):
        self.assertEqual(self.control.get_settings()["theme"], "system")
        for choice in ("dark", "light", "system"):
            with self.subTest(choice):
                self.assertEqual(self.control.update_settings({"theme": choice})["theme"], choice)
                self.assertEqual(self.control.get_settings()["theme"], choice)
        self.control.update_settings({"theme": "dark"})
        with self.assertRaises(control.ControlError) as caught:
            self.control.update_settings({"theme": "midnight"})
        self.assertIn("theme", str(caught.exception))
        self.assertEqual(self.control.get_settings()["theme"], "dark")
        self.control.restore_defaults()
        self.assertEqual(self.control.get_settings()["theme"], "system")

    def test_settings_work_with_no_state_database(self):
        # Configuration must never depend on the store, Codex or the watcher: a user
        # changes policy exactly when the thing it governs is unavailable.
        for path in sorted(self.paths.state_dir.glob("state.sqlite*")):
            path.unlink()
        self.control.update_settings({"notifications": False})
        self.assertIs(self.control.get_settings()["notifications"], False)


class StatusTests(ControlTestCase):
    def test_status_reports_the_shared_settings(self):
        self.control.update_settings({"max_no_progress": 6})
        self.assertEqual(self.control.get_status()["settings"]["max_no_progress"], 6)

    def test_status_counts_pending(self):
        self.register()
        self.assertEqual(self.control.get_status()["pending"], 1)

    def test_status_reports_the_global_switch(self):
        self.control.set_enabled(False)
        self.assertIs(self.control.get_status()["enabled"], False)
        self.control.set_enabled(True)
        self.assertIs(self.control.get_status()["enabled"], True)

    def test_pause_preserves_pending_records(self):
        self.register()
        self.control.set_enabled(False)
        self.assertEqual(len(self.control.list_pending()), 1)

    def test_enabled_must_be_a_boolean(self):
        for value in ("true", 1, None):
            with self.assertRaises(control.ControlError):
                self.control.set_enabled(value)


class PendingTests(ControlTestCase):
    def test_pending_excludes_terminal_records_by_default(self):
        self.register()
        with Store(self.paths.state_dir) as store:
            store.update(KEY, state="superseded")
        self.assertEqual(self.control.list_pending(), [])
        self.assertEqual(len(self.control.list_pending(include_terminal=True)), 1)

    def test_listing_never_needs_codex(self):
        self.register()
        listed = self.control.list_pending()
        self.assertIsNone(listed[0]["name"])
        self.assertEqual(listed[0]["interruption_id"], KEY)
        # A record that was never reset has every reset still available.
        self.assertEqual(listed[0]["budget_resets_left"], store_module.MAX_BUDGET_RESETS)

    def test_a_failing_identity_lookup_does_not_break_the_listing(self):
        # Labels are decoration. A source that raises must cost a name, not the list.
        class Broken:
            def identity(self, _thread_id):
                raise RuntimeError("codex is not running")

        self.register()
        listed = self.control.list_pending(source=Broken())
        self.assertEqual(len(listed), 1)
        self.assertIsNone(listed[0]["name"])


class IdentifierTests(ControlTestCase):
    def test_actions_reject_anything_but_an_exact_interruption_id(self):
        self.register()
        for bad in ("", None, "latest", KEY[:-1], KEY + "0", "g" * 64, "../" + KEY[3:]):
            for action in (self.control.cancel_interruption,
                           self.control.reset_recovery_budget,
                           self.control.request_retry_now):
                with self.assertRaises(control.ControlError):
                    action(bad)

    def test_thread_actions_require_canonical_lowercase_uuid_text(self):
        for bad in ("", None, "last", THREAD.upper(), THREAD.replace("-", ""), THREAD + " "):
            with self.assertRaises(control.ControlError):
                self.control.cancel_thread(bad)

    def test_unknown_interruption_is_reported_not_invented(self):
        with self.assertRaises(control.ControlError):
            self.control.cancel_interruption(OTHER_KEY)


class CancelTests(ControlTestCase):
    def test_cancel_marks_the_record_cancelled(self):
        self.register()
        result = self.control.cancel_interruption(KEY)
        self.assertEqual(result["thread_id"], THREAD)
        with Store(self.paths.state_dir) as store:
            self.assertEqual(store.get(KEY)["state"], "cancelled")

    def test_cancel_disables_the_thread(self):
        self.register()
        self.control.cancel_thread(THREAD)
        with Store(self.paths.state_dir) as store:
            self.assertFalse(store.thread_enabled(THREAD))

    def test_the_plug_is_told_each_time_a_conversation_is_switched_off_and_never_when_one_is_switched_on(self):
        """So what the edition's plug holds there of its own ends at the switch, as core's own does (H5)."""
        from antigravity_auto_resume.domain.plug import Plug
        told = []

        class Told(Plug):
            def conversation_off(self, thread_id):
                told.append(thread_id)
        self.register()
        plugged = control.Control(self.paths, plug=Told())
        plugged.set_thread_enabled(THREAD, True)
        plugged.set_interruption_recovery(KEY, THREAD, True)
        self.assertEqual(told, [])
        plugged.set_thread_enabled(THREAD, False)
        plugged.set_interruption_recovery(KEY, THREAD, False)
        plugged.cancel_thread(THREAD)
        self.assertEqual(told, [THREAD] * 3)

    def test_a_plug_that_raises_when_told_leaves_the_switch_as_the_person_set_it(self):
        from antigravity_auto_resume.domain.plug import Plug

        class Broken(Plug):
            def conversation_off(self, thread_id):
                raise RuntimeError("its state could not be written")
        self.register()
        plugged = control.Control(self.paths, plug=Broken())
        self.assertEqual(plugged.cancel_thread(THREAD), {"thread_id": THREAD})
        self.assertEqual(plugged.set_thread_enabled(THREAD, False), {"thread_id": THREAD, "enabled": False})
        self.assertEqual(plugged.plug.failures, 2)
        with Store(self.paths.state_dir) as store:
            self.assertFalse(store.thread_enabled(THREAD))
            self.assertEqual(store.get(KEY)["state"], "cancelled")


class BudgetTests(ControlTestCase):
    def exhaust(self, state="retry_budget_exhausted", category="usage_limit"):
        self.register(category=category)
        with Store(self.paths.state_dir) as store:
            store.update(KEY, state=state, recovery_attempts=4, no_progress_count=3)
            store.set_thread_enabled(THREAD, False)

    def test_reset_returns_a_record_to_the_wait_its_kind_of_failure_needs(self):
        # A usage limit whose reset has passed polls for usage; a temporary failure
        # waits out its backoff. Neither is sent by the reset itself.
        self.exhaust()
        self.control.reset_recovery_budget(KEY)
        with Store(self.paths.state_dir) as store:
            record = store.get(KEY)
        self.assertEqual(record["state"], "waiting_poll")
        self.assertEqual(record["recovery_attempts"], 0)
        self.assertEqual(record["no_progress_count"], 0)

    def test_a_transient_record_returns_to_its_backoff(self):
        self.exhaust(category="server_5xx")
        self.control.reset_recovery_budget(KEY)
        with Store(self.paths.state_dir) as store:
            self.assertEqual(store.get(KEY)["state"], "waiting_backoff")

    def test_reset_leaves_a_switched_off_conversation_off(self):
        # Switching recovery back on for a conversation is its own decision; a reset
        # that did it too would undo a cancel the user never took back.
        self.exhaust()
        result = self.control.reset_recovery_budget(KEY)
        with Store(self.paths.state_dir) as store:
            self.assertFalse(store.thread_enabled(THREAD))
        self.assertIn("switch it on", result["note"])

    def test_reset_also_covers_the_no_progress_budget(self):
        self.exhaust(state="no_progress_exhausted", category="timeout")
        self.control.reset_recovery_budget(KEY)
        with Store(self.paths.state_dir) as store:
            self.assertEqual(store.get(KEY)["state"], "waiting_backoff")

    def test_reset_is_bounded_per_task(self):
        self.exhaust(category="timeout")
        for _ in range(3):
            self.control.reset_recovery_budget(KEY)
            with Store(self.paths.state_dir) as store:
                store.update(KEY, state="retry_budget_exhausted")
        with self.assertRaises(control.ControlError) as caught:
            self.control.reset_recovery_budget(KEY)
        self.assertIn("yourself", str(caught.exception))
        # The listing says so in advance, so a front end can disable the button rather
        # than offer one whose only answer is this refusal.
        listed = self.control.list_pending(include_terminal=True)
        self.assertEqual(listed[0]["budget_resets_left"], 0)

    def test_reset_refuses_a_record_that_is_not_exhausted(self):
        self.register()
        with self.assertRaises(control.ControlError):
            self.control.reset_recovery_budget(KEY)

    def test_reset_does_not_submit(self):
        # It restores a budget; the watcher still has to earn the send.
        self.exhaust()
        self.control.reset_recovery_budget(KEY)
        with Store(self.paths.state_dir) as store:
            record = store.get(KEY)
        self.assertIsNone(record["submitted_at"])
        self.assertIsNone(record["queue_id"])
        self.assertEqual(record["attempt_count"], 0)


class RetryNowTests(ControlTestCase):
    def test_retry_now_only_moves_the_schedule(self):
        self.register()
        with Store(self.paths.state_dir) as store:
            before = store.get(KEY)
        self.control.request_retry_now(KEY)
        with Store(self.paths.state_dir) as store:
            after = store.get(KEY)
        self.assertLessEqual(after["next_retry_at"], time.time())
        # Everything that would constitute a send is untouched.
        for field in ("state", "attempt_count", "submitted_at", "queue_id",
                      "recovery_attempts", "resumed_at"):
            self.assertEqual(after[field], before[field], field)

    def test_retry_now_refuses_a_finished_recovery(self):
        self.register()
        with Store(self.paths.state_dir) as store:
            store.update(KEY, state="superseded")
        with self.assertRaises(control.ControlError):
            self.control.request_retry_now(KEY)

    def test_retry_now_refuses_a_cancelled_recovery(self):
        self.register()
        self.control.cancel_thread(THREAD)
        with Store(self.paths.state_dir) as store:
            store.update(KEY, cancel_requested=True)
        with self.assertRaises(control.ControlError):
            self.control.request_retry_now(KEY)

    def test_retry_now_says_the_checks_still_apply(self):
        self.register()
        self.assertIn("safety check", self.control.request_retry_now(KEY)["note"])


class NotARecoveryEngineTests(ControlTestCase):
    def test_the_control_layer_exposes_no_send(self):
        # A second path to submission is the failure mode this whole layer is designed
        # to avoid, so the absence is asserted rather than assumed.
        forbidden = ("submit", "send", "resume", "reserve", "continue")
        for name in dir(control.Control):
            if name.startswith("_"):
                continue
            self.assertFalse(any(word in name for word in forbidden), name)

    def test_the_module_never_imports_the_engine_or_the_source(self):
        # Every file of the control layer, however many it becomes.
        control_files = srcscan.files_of("antigravity_auto_resume.control")
        for path in control_files:
            text = srcscan.read(path)
            for module in ("engine", "codex"):
                with self.subTest(file=srcscan.relative(path), module=module):
                    self.assertEqual(re.findall(r"(?m)^[ \t]*from \.+%s\b.*" % module, text), [])
                    self.assertEqual(re.findall(r"(?m)^[ \t]*from \.+ import .*\b%s\b.*" % module, text), [])
            # The plugin's own sentences, which a `messages` module served until it was folded
            # into l10n, are the front ends' words and never the control layer's.
            with self.subTest(file=srcscan.relative(path), module="l10n.message"):
                self.assertEqual(re.findall(r"\bl10n\.messages?\(", text), [])
                self.assertEqual(re.findall(r"(?m)^[ \t]*from \.+l10n import .*\bmessages?\b.*", text), [])
        # And the whole package, however the import is spelled and wherever a control function
        # has moved to: the modules that import either - or anything inside one of
        # them, once it is a package (`engine.dispatch`) - are exactly the ones that always
        # have, and control is not one of them. A package's own modules importing each other
        # are not counted.
        guarded = {name: "antigravity_auto_resume." + name for name in ("engine", "codex")}

        def within(name, root):
            return name == root or name.startswith(root + ".")

        importers = {}
        for module, path in srcscan.modules().items():
            for entry in srcscan.imports(path):
                for name, root in guarded.items():
                    if within(entry.target, root) and not within(module, root):
                        importers.setdefault(name, set()).add(srcscan.relative(path))
        control = {srcscan.relative(path) for path in control_files}
        # Every file of the layer, not the one it used to be: since v0.6.10-alpha the
        # rule has ten files to hold rather than one, and a new one joins by being there.
        self.assertIn("antigravity_auto_resume/control/__init__.py", control)
        self.assertIn("antigravity_auto_resume/control/watcher.py", control)
        self.assertGreaterEqual(len(control), 10)
        for name, found in sorted(importers.items()):
            with self.subTest(guarded=name):
                self.assertEqual(sorted(found & control), [], "control imports the %s" % name)
        package = "antigravity_auto_resume/%s.py"
        self.assertEqual(importers, {
            # The watcher's composition root, which is runtime/app.py since v0.6.10-alpha.
            "engine": {"antigravity_auto_resume/runtime/app.py",
                       # v0.6.16-beta.3: Diagnostics' check asks the engine's own decisions, read only, and
                       # builds an engine that is never ticked (checkup.py, the watcher's item, not control).
                       "antigravity_auto_resume/checkup.py",
                       # v0.6.16: and so does Rescan and reconcile, with no backend and no store (rescan.py, the
                       # watcher's item too): control only applies what it is handed (issue #39).
                       "antigravity_auto_resume/rescan.py",
                       # v0.6.26: the watch loop's judge of its own looks (engine/impossible.py), pure.
                       "antigravity_auto_resume/runtime/loop.py"},
            # The engine's detection reads the shared contract and has no Codex imports.
            # `windows` is the front of the Codex adapter since v0.6.10-alpha and imports the
            # package it re-exports; it holds no logic of its own.
            # The registry's io half reads Codex's databases for its local checks: compat/cache.py,
            # evaluator.py and views.py since v0.6.10-alpha, which compatio.py was.
            "codex": {package % name for name in ("controlcli", "windows")}
                      | {"antigravity_auto_resume/runtime/app.py",
                         "antigravity_auto_resume/compat/cache.py", "antigravity_auto_resume/compat/evaluator.py",
                         "antigravity_auto_resume/compat/views.py",
                         # v0.6.16-beta.3: and the check reads each Codex home it knows (checkup.py).
                         "antigravity_auto_resume/checkup.py",
                         # v0.6.16: and Rescan and reconcile reads each Codex home it knows (rescan.py).
                         "antigravity_auto_resume/rescan.py",
                         # v0.6.26: and the watch loop's self-check asks who holds the newest databases and whether the
                         # app runs (runtime/loop.py); the health check asks the latter where no engine is found
                         # (commands/status.py); the protocol checks read what Codex's helper last met (compat/probes.py).
                         "antigravity_auto_resume/runtime/loop.py", "antigravity_auto_resume/commands/status.py",
                         "antigravity_auto_resume/compat/probes.py"},
        }, "the set of modules that reach the engine or the source has changed")


class BridgeTests(ControlTestCase):
    """The JSON bridge: one object out, no tracebacks, no paths in error text."""

    def run_bridge(self, *argv):
        stream = io.StringIO()
        with patch("sys.stdout", stream):
            code = controlcli.main(["--home", str(self.home), *argv])
        return code, json.loads(stream.getvalue())

    def test_status_is_a_single_json_object(self):
        code, payload = self.run_bridge("status")
        self.assertEqual(code, 0)
        self.assertIs(payload["ok"], True)
        self.assertIn("version", payload["status"])

    def test_describe_matches_the_shared_schema(self):
        _code, payload = self.run_bridge("describe")
        self.assertEqual([entry["name"] for entry in payload["schema"]],
                         [entry["name"] for entry in settings.describe()])

    def test_update_round_trips_through_the_bridge(self):
        code, payload = self.run_bridge("update", json.dumps({"max_no_progress": 8}))
        self.assertEqual(code, 0)
        self.assertEqual(payload["settings"]["max_no_progress"], 8)
        self.assertEqual(self.control.get_settings()["max_no_progress"], 8)

    def test_a_value_written_by_the_bridge_is_what_the_control_layer_reads(self):
        # The cross-interface guarantee, stated as a test: one authoritative layer.
        self.control.update_settings({"retry_timing": "conservative"})
        _code, payload = self.run_bridge("settings")
        self.assertEqual(payload["settings"]["retry_timing"], "conservative")

    def test_the_theme_round_trips_through_the_bridge_the_window_uses(self):
        code, payload = self.run_bridge("update", json.dumps({"theme": "dark"}))
        self.assertEqual(code, 0)
        self.assertEqual(payload["settings"]["theme"], "dark")
        self.assertEqual(self.control.get_settings()["theme"], "dark")
        _code, payload = self.run_bridge("describe")
        entry = next(entry for entry in payload["schema"] if entry["name"] == "theme")
        self.assertEqual((entry["group"], entry["choices"], entry["default"]),
                         ("appearance", ["system", "light", "dark"], "system"))
        code, payload = self.run_bridge("update", json.dumps({"theme": "sepia"}))
        self.assertEqual(code, 1)
        self.assertIs(payload["ok"], False)
        self.assertEqual(self.control.get_settings()["theme"], "dark")

    def test_rejected_update_reports_a_clean_failure(self):
        code, payload = self.run_bridge("update", json.dumps({"max_no_progress": 99}))
        self.assertEqual(code, 1)
        self.assertIs(payload["ok"], False)
        self.assertNotIn("Traceback", payload["error"])

    def test_malformed_json_argument_is_refused(self):
        code, payload = self.run_bridge("update", "{not json")
        self.assertEqual(code, 1)
        self.assertIn("JSON", payload["error"])

    def run_bridge_with_stdin(self, text, *argv):
        stream = io.StringIO()
        with patch("sys.stdout", stream), patch("sys.stdin", io.StringIO(text)):
            code = controlcli.main(["--home", str(self.home), *argv])
        return code, json.loads(stream.getvalue())

    def test_an_argument_of_a_dash_is_read_from_stdin(self):
        # How the window's one-shot bridge sends every argument. A command line can be read by
        # any process of the same user and is kept by process auditing, and a Custom message
        # has no business in either; past 32767 characters a command line cannot carry it.
        message = "계속해 주세요 🧩\n두 번째 줄"
        argument = " " * 40000 + json.dumps({"max_no_progress": 8, "custom_message": message},
                                            ensure_ascii=False)
        code, payload = self.run_bridge_with_stdin(argument, "update", "-")
        self.assertEqual(code, 0, payload)
        stored = self.control.get_settings()
        self.assertEqual(stored["max_no_progress"], 8)
        self.assertEqual(stored["custom_message"], message)

    def test_stdin_is_read_only_when_the_argument_is_a_dash(self):
        code, _payload = self.run_bridge_with_stdin(json.dumps({"max_no_progress": 3}),
                                                    "update", json.dumps({"max_no_progress": 8}))
        self.assertEqual(code, 0)
        self.assertEqual(self.control.get_settings()["max_no_progress"], 8)

    def test_a_dash_argument_that_is_not_json_is_refused_like_any_other(self):
        code, payload = self.run_bridge_with_stdin("{not json", "update", "-")
        self.assertEqual(code, 1)
        self.assertEqual(payload["error"], "argument must be JSON")

    def test_internal_failure_leaks_neither_traceback_nor_path(self):
        with patch.object(control.Control, "get_status", side_effect=RuntimeError(str(self.home))):
            code, payload = self.run_bridge("status")
        self.assertEqual(code, 1)
        self.assertNotIn(str(self.home), payload["error"])
        self.assertNotIn("Traceback", payload["error"])

    def test_pending_listing_is_available_through_the_bridge(self):
        self.register()
        _code, payload = self.run_bridge("pending")
        self.assertEqual(payload["pending"][0]["interruption_id"], KEY)

    def test_bridge_rejects_a_bad_interruption_id(self):
        code, payload = self.run_bridge("cancel", json.dumps({"interruption_id": "latest"}))
        self.assertEqual(code, 1)
        self.assertIs(payload["ok"], False)

    def test_bridge_exposes_no_command_that_sends(self):
        parser = controlcli.build_parser()
        actions = [action for action in parser._actions if action.dest == "command"]
        names = sorted(actions[0].choices)
        self.assertEqual(names, sorted([
            "cancel", "defaults", "describe", "enabled", "pending", "pending-all",
            "reset-budget", "retry-now", "settings", "start-watcher", "startup",
            # Stopping asks the watcher to finish the tick it is in and kills nothing, so
            # like the switches above it can only ever reduce what runs.
            "stop-watcher",
            # `strings` is a read like `describe`: it returns the interface vocabulary
            # for the resolved language and touches nothing.
            "status", "strings", "update",
            # Reads, and switches that only reduce automation or hide history. Turning a
            # conversation back on sends nothing; the watcher's gates still decide.
            "history", "timeline", "statistics", "clear-history", "thread-enabled",
            "cancel-thread",
            # v0.6.3. A preview builds text and sends none of it; the per-task switch is
            # the conversation switch above, checked against one exact record; Cancel all
            # is `cancel` applied to each pending id in turn.
            "preview-continuation", "interruption-recovery", "cancel-all",
            # Writes a redacted local file the user chose; it sends nothing anywhere.
            "diagnostics",
            # v0.6.5, the Compatibility Registry. A read of the report (or a live check that
            # runs `codex --version` and `codex queue --help`, as `doctor` does); an import
            # that validates one registry document into the local cache; and the Diagnostics
            # refresh, which runs this installation's own bootstrap to fetch that document.
            # None of them sends anything to a conversation, and registry data can only ever
            # restrict what the watcher does - never widen it.
            "compatibility", "compat-import", "compat-refresh",
            # A read of several of the above at once, and the long-lived form of this
            # same command table - not a command of its own.
            "dashboard", "serve",
            # v0.6.8: the Dashboard in front has seen a failure. It writes one time into
            # config/failure-seen.json and changes only whether the icon is red.
            "failure-seen",
            # v0.6.11: a task's row menu. A postponement only makes one record later; letting a
            # held one continue sends nothing and skips no gate; a tier only chooses how much a
            # conversation asks first. Each names its exact record or conversation.
            "postpone", "release-hold", "thread-tier",
        # and Always or Never for the project of a row's conversation, bound to that row.
        "project-rule",
            # v0.6.11: Diagnostics reads which edition Codex's copy of the plugin is; it changes nothing.
            "plugin-copy",
            # v0.6.11: Diagnostics' reads - who may open the state folder, the log searched - and Show me
            # what happens, whose rows are made up and whose card only draws; Don't postpone, which
            # takes a person's own postponement away and skips no gate; and one conversation's own
            # message, which is text the watcher sends later, under every check, as a Custom message.
            "state-access", "logs", "demo", "unpostpone", "conversation-message",
            # v0.6.11: whether a setting takes a value of the person's own - the validator asked, nothing written.
            "check-setting",
            # v0.6.12: the power action after usage-limit recoveries - what Windows offers, armed from the
            # Dashboard, turned off. A file write each, and nothing sent.
            "power-action", "power-arm", "power-disarm",
            # v0.6.16-beta.3: Diagnostics' check of why a failure was not taken up - read only, nothing sent.
            "detection-check",
            # v0.6.16-beta.3: one waiting recovery's words for this time - a file write, sent later
            # by the watcher once, under every check, as a Custom message is.
            "once-words",
            # v0.6.16: Rescan and reconcile (issue #39) - a waiting recovery retired only on proof of newer work,
            # every other one left to wait as it was. It can only reduce what runs; nothing is sent.
            "rescan",
            # v0.6.17: Diagnostics' read of whether the watcher and the bridge run inside another app - nothing sent.
            "host-app",
            # v0.6.18: the Codex home Settings > Advanced offers to watch too - read only - and Not now, a settings
            # write that sets that folder aside. Nothing is added or sent.
            "home-suggestion", "home-dismiss",
            # v0.6.19: Diagnostics' compatibility report from this PC's own records - read only, sent nowhere.
            "own-report"]))

    def test_serve_answers_every_line_with_exactly_one_line(self):
        requests = "\n".join([
            json.dumps({"id": 1, "command": "settings"}),
            "not json",
            json.dumps({"id": 3, "command": "no-such-command"}),
            json.dumps({"id": 4, "command": "retry-now", "argument": {"interruption_id": "latest"}}),
            json.dumps({"id": 5, "command": "dashboard"}),
        ]) + "\n"
        out = io.StringIO()
        controlcli.serve(self.control, io.StringIO(requests), out)
        replies = [json.loads(line) for line in out.getvalue().splitlines()]
        self.assertEqual([reply["id"] for reply in replies], [1, None, 3, 4, 5])
        self.assertTrue(replies[0]["reply"]["ok"])
        self.assertEqual(replies[0]["reply"]["settings"], self.control.get_settings())
        self.assertFalse(replies[1]["reply"]["ok"])
        self.assertEqual(replies[2]["reply"]["error"], "unknown command")
        self.assertIn("invalid interruption id", replies[3]["reply"]["error"])
        self.assertTrue(replies[4]["reply"]["ok"])
        for key in ("status", "pending", "history", "week"):
            self.assertIn(key, replies[4]["reply"])

    def serve_lines(self, lines):
        out = io.StringIO()
        self.assertEqual(controlcli.serve(self.control, io.StringIO("\n".join(lines) + "\n"), out), 0)
        return [json.loads(line) for line in out.getvalue().splitlines()]

    def test_a_dashboard_part_that_fails_costs_only_that_part(self):
        # Not a ControlError: a store failure used to escape the per-part handler and
        # take the whole Overview down with it, status included.
        with patch.object(Store, "history", side_effect=StoreError(str(self.home))):
            code, payload = self.run_bridge("dashboard")
        self.assertEqual(code, 0)
        self.assertIs(payload["ok"], True)
        for key in ("status", "pending", "week"):
            self.assertIn(key, payload)
        self.assertNotIn("history", payload)
        self.assertEqual(payload["history_error"], "the request could not be completed")
        self.assertNotIn(str(self.home), json.dumps(payload))

    def test_serve_answers_an_argument_of_the_wrong_type_and_keeps_going(self):
        # Each of these reached `json.loads` as a non-string and raised TypeError, which
        # ended the loop and left the window waiting for a reply that never came.
        lines = []
        for number, argument in ((1, [1]), (3, 5), (5, True)):
            lines.append(json.dumps({"id": number, "command": "statistics", "argument": argument}))
            lines.append(json.dumps({"id": number + 1, "command": "settings"}))
        replies = self.serve_lines(lines)
        self.assertEqual([reply["id"] for reply in replies], [1, 2, 3, 4, 5, 6])
        for reply in replies[0::2]:
            self.assertEqual(reply["reply"], {"ok": False, "error": "argument must be a JSON object",
                                              "error_code": control.FALLBACK_CODE})
        for reply in replies[1::2]:
            self.assertIs(reply["reply"]["ok"], True)

    def test_serve_framing_edge_cases_each_get_the_answer_they_should(self):
        replies = self.serve_lines([
            # A byte-order mark in front of the first request is not part of it.
            "\ufeff" + json.dumps({"id": 1, "command": "settings"}),
            # Blank and whitespace-only lines are not requests, so they get no reply.
            "",
            "   \t ",
            json.dumps({"id": True, "command": "settings"}),
            "x" * (controlcli.MAX_LINE + 1),
            # Nested past the parser's recursion limit while still under MAX_LINE: this
            # raises RecursionError, not ValueError, and used to end the loop.
            "[" * 50000,
            json.dumps({"id": 7, "command": "settings"}),
        ])
        self.assertEqual([(reply["reply"]["ok"], reply["reply"].get("error")) for reply in replies], [
            (True, None),
            (False, "id must be an integer"),
            (False, "request too large"),
            (False, "request must be JSON"),
            (True, None),
        ])
        self.assertEqual([replies[index]["id"] for index in (0, 2, 3, 4)], [1, None, None, 7])

    def test_serve_takes_the_largest_save_the_settings_accept(self):
        # Eight Custom messages at the length limit, mostly line breaks, written the way the
        # window's JSON writer writes them: a control character as \u00XX, six characters.
        from antigravity_auto_resume import continuation, reasons
        text = "x" + "\n" * (continuation.MAX_CUSTOM_LENGTH - 1)
        names = ["custom_message"] + ["custom_message_" + category for category in reasons.RECOVERABLE]
        fields = ",".join('"%s":%s' % (name, json.dumps(text).replace("\\n", "\\u000a")) for name in names)
        line = '{"id":1,"command":"update","argument":{%s}}' % fields
        self.assertGreater(len(line), 64 * 1024)
        replies = self.serve_lines([line])
        self.assertIs(replies[0]["reply"]["ok"], True, replies[0])
        stored = self.control.get_settings()
        for name in names:
            self.assertEqual(stored[name], text, name)

    def test_serve_cannot_reach_anything_the_one_shot_form_cannot(self):
        # The same table: a command the parser does not offer is not reachable over
        # the long-lived pipe either.
        parser = controlcli.build_parser()
        offered = set([action for action in parser._actions if action.dest == "command"][0].choices)
        self.assertEqual(set(controlcli.PLAIN + controlcli.WITH_ARGUMENT) | {"serve"}, offered)


class SwitchFlagTests(ControlTestCase):
    """The two switches the bridge carries, and the one word that governs both.

    `enabled` was read as `bool(payload.get("enabled"))`, and `bool` says yes to every
    non-empty string. `{"enabled": "false"}` - what a front end sends the moment it
    stringifies a boolean, and what a hand-written request looks like - therefore turned
    automatic recovery *on*. The same line governed `startup`, where on means writing this
    product's entry into the Run key, so a request that meant "off" registered a watcher
    at sign-in instead; that is how a real machine's autostart entry was overwritten
    during v0.6.5's design pass. A missing flag was the same accident pointing the other
    way: `bool(None)` is False, so a request that said nothing switched recovery off.

    The wire carries JSON. JSON has `true` and `false`, and nothing here has any business
    guessing what a string meant, so the four commands that take a flag take a boolean or
    a refusal - by name, with the code every front end already has words for.
    """

    # Every command whose argument carries `enabled`. The two that write a switch, and
    # the two per-record ones that already refused a non-boolean, so the rule is one rule.
    FLAG_COMMANDS = ("enabled", "startup", "thread-enabled", "interruption-recovery")
    # Values a caller might send instead of a boolean. The first four are the ones that
    # `bool()` turned into True, and "false" is the one that meant the opposite.
    NOT_BOOLEANS = ("false", "true", "0", "no", "", 0, 1, 0.0, 1.0, None, [], {}, "False")

    def dispatch(self, command, payload=None):
        return controlcli.dispatch(self.control, command, payload or {})

    def test_every_flag_command_refuses_a_value_that_is_not_a_boolean(self):
        for command in self.FLAG_COMMANDS:
            for value in self.NOT_BOOLEANS:
                with self.subTest(command=command, value=repr(value)):
                    reply = self.dispatch(command, {"enabled": value, "thread_id": THREAD,
                                                    "interruption_id": KEY})
                    self.assertIs(reply["ok"], False, reply)
                    self.assertEqual(reply["error"], "enabled must be true or false")
                    self.assertEqual(reply["error_code"], "invalid_enabled")

    def test_a_missing_flag_is_refused_rather_than_read_as_off(self):
        for command in self.FLAG_COMMANDS:
            with self.subTest(command=command):
                reply = self.dispatch(command, {"thread_id": THREAD, "interruption_id": KEY})
                self.assertIs(reply["ok"], False, reply)
                self.assertEqual(reply["error_code"], "invalid_enabled")

    def test_the_string_false_does_not_turn_automation_on(self):
        # The defect, stated as the thing a user would have seen: they paused recovery,
        # something sent the word rather than the value, and the product resumed.
        self.assertIs(self.dispatch("enabled", {"enabled": False})["ok"], True)
        self.assertIs(self.control.get_status()["enabled"], False)
        self.assertIs(self.dispatch("enabled", {"enabled": "false"})["ok"], False)
        self.assertIs(self.control.get_status()["enabled"], False)
        self.assertIs(self.dispatch("enabled", {"enabled": "true"})["ok"], False)
        self.assertIs(self.control.get_status()["enabled"], False)

    def test_a_string_never_reaches_the_autostart_writer(self):
        # `startup` is the one command in this table that writes outside our own home.
        # The refusal has to happen in the bridge, before the registry layer is asked for
        # anything at all - so this asserts on the call that was never made.
        with patch.object(control.Control, "set_startup_enabled", return_value=True) as writer:
            for value in self.NOT_BOOLEANS:
                with self.subTest(value=repr(value)):
                    reply = self.dispatch("startup", {"enabled": value})
                    self.assertIs(reply["ok"], False, reply)
            self.assertEqual(writer.call_args_list, [])

    def test_a_real_boolean_still_reaches_the_control_layer(self):
        for wanted in (True, False):
            with self.subTest(enabled=wanted):
                with patch.object(control.Control, "set_startup_enabled",
                                  return_value=wanted) as writer:
                    reply = self.dispatch("startup", {"enabled": wanted})
                self.assertIs(reply["ok"], True, reply)
                self.assertIs(reply["startup_enabled"], wanted)
                self.assertEqual(writer.call_args_list, [call(wanted)])
                reply = self.dispatch("enabled", {"enabled": wanted})
                self.assertIs(reply["ok"], True, reply)
                self.assertIs(self.control.get_status()["enabled"], wanted)

    def test_what_the_window_actually_sends_is_accepted_verbatim(self):
        # The exact argument bytes the two windows build: `DashboardActions.cs` for the pause
        # switch, `SettingsPage.cs` for run at sign-in. Parsed the way the bridge parses
        # them, so the test fails if either the wire or this rule moves.
        for raw, wanted in (('{"enabled":true}', True), ('{"enabled":false}', False)):
            with self.subTest(raw=raw):
                payload = controlcli._payload(raw)
                self.assertIs(payload["enabled"], wanted)
                reply = self.dispatch("enabled", payload)
                self.assertIs(reply["ok"], True, reply)
                self.assertIs(self.control.get_status()["enabled"], wanted)


class RegistryIsolationTests(ControlTestCase):
    """No test built on ControlTestCase can reach the real Run key, whatever it calls.

    SwitchFlagTests send `startup` through the bridge with every value `bool()` used to say
    yes to. On today's bridge the refusal comes first, so the writer is never asked. On a
    bridge that regressed - or on the old one, which is exactly what a reviewer runs to see
    those tests fail first - each of those values becomes `set_startup_enabled(True)`, and
    that wrote this checkout's entry into the real HKCU Run key, pointing at a temporary
    home deleted a moment later: the 2026-09-18 incident again. Patching the reader alone
    left the writer live, so the whole class now talks to a key-tree fake instead.
    """

    def test_the_registry_every_control_test_reaches_is_a_fake(self):
        # Asked, not used: nothing is written, so this is safe to run before the guard exists.
        from test_cli import FakeWinreg
        self.assertIsInstance(startup._winreg(), FakeWinreg)

    def test_a_bridge_that_regressed_to_bool_writes_only_into_the_fake(self):
        from test_cli import FakeWinreg
        # The guard first: without it, what follows would be the incident, so stop here.
        self.assertIsInstance(startup._winreg(), FakeWinreg)
        regressed = lambda payload: bool(payload.get("enabled"))  # noqa: E731 - the old line
        with patch.object(controlcli, "_flag", regressed):
            reply = controlcli.dispatch(self.control, "startup", {"enabled": "false"})
        # The old defect, reproduced on purpose: "false" turned autostart on - in the fake.
        self.assertIs(reply["ok"], True, reply)
        value, _kind = self.registry.values[startup.VALUE_NAME]
        self.assertTrue(startup.belongs_to(value, self.home), value)


class ErrorCodeTests(ControlTestCase):
    """A refusal says the same thing twice: in English, and as a code.

    Every other string the window and the panel show comes from `interface.py`, in the
    language the machine asked for. The reason a request was refused did not: it arrived
    from this layer as English prose, so a Korean user who cancelled a recovery that had
    already finished read a Korean lead sentence over an English explanation. The code is
    what closes that gap, and it closes it only if the vocabulary is closed and complete -
    every refusal carries one, every code has a sentence in every language (asserted in
    tests/test_locale.py), and the same refusal carries the same code every time.
    """

    def reject(self, command, payload=None):
        """One rejected reply from the bridge, in the shape a front end receives it."""
        reply = controlcli.dispatch(self.control, command, payload or {})
        self.assertIs(reply["ok"], False, reply)
        return reply

    def test_every_refusal_in_the_control_layer_carries_a_code_from_the_set(self):
        """Read from the source rather than from the raises a test happens to reach.

        Some of these fire only for a store a version ahead, or for a record that vanished
        between two statements. They are still refusals a Korean window has to have words
        for, and walking the source is the only way to be sure of every one of them. The
        walk covers the whole package, so a refusal that moves out of control.py is still
        read wherever it lands.
        """
        raises = []
        for path, tree in srcscan.package_asts().items():
            raises += [(srcscan.relative(path), node) for node in ast.walk(tree)
                       if isinstance(node, ast.Call) and "ControlError" in (getattr(node.func, "id", None),
                                                                            getattr(node.func, "attr", None))]
        coded = [(where, node) for where, node in raises if any(keyword.arg == "code" for keyword in node.keywords)]
        self.assertGreaterEqual(len(coded), 20, "the walk found no refusals; the shape changed")
        # The bridge's and the MCP server's own framing refusals - a malformed request, turned
        # away before any control call - take the fallback code by leaving it out. Nothing else
        # may: every other refusal names its code, and these are the only files that do not.
        self.assertEqual({where for where, node in raises if (where, node) not in coded},
                         {"antigravity_auto_resume/controlcli.py", "antigravity_auto_resume/mcp/server.py"},
                         "a refusal outside the two front ends' framing carries no code")
        named = set()
        for where, node in coded:
            with self.subTest(file=where, line=node.lineno):
                keywords = {keyword.arg: keyword.value for keyword in node.keywords}
                value = keywords["code"]
                if isinstance(value, ast.Constant):
                    self.assertIn(value.value, control.ERROR_CODES, "not in the closed set")
                    named.add(value.value)
                else:
                    # The two table-driven refusals. Their whole vocabulary is the tables'
                    # own, checked in the next test and driven through a real store in
                    # tests/test_control_v3.py.
                    self.assertEqual(getattr(value, "id", None), "code")
        # And the closed set is exactly what the package raises: every code a refusal names,
        # every code the refusal tables hold, and the fallback - nothing unused, nothing extra.
        tables = {code for name, table in vars(control).items() if name.startswith("_REFUSALS_")
                  for _, code in table.values()}
        self.assertEqual(named | tables | {control.FALLBACK_CODE}, set(control.ERROR_CODES))

    def test_the_refusal_tables_invent_no_code_of_their_own(self):
        tables = {name: table for name, table in vars(control).items()
                  if name.startswith("_REFUSALS_")}
        self.assertTrue(tables, "the store's refusals are mapped somewhere this cannot see")
        for name, table in tables.items():
            self.assertIn(None, table, "%s has no last resort, so a detail it has never "
                                       "heard of would raise without a code" % name)
            for detail, (message, code) in table.items():
                with self.subTest(table=name, detail=detail):
                    self.assertIn(code, control.ERROR_CODES)
                    self.assertTrue(message.strip())

    def test_the_fallback_is_a_real_code_and_never_none(self):
        # A rejection with no code at all would leave a front end holding the English
        # sentence and no way to say it, which is the whole bug.
        self.assertIn(control.FALLBACK_CODE, control.ERROR_CODES)
        self.assertEqual(control.ControlError("x").code, control.FALLBACK_CODE)
        self.assertEqual(control.ControlError("x", code=None).code, control.FALLBACK_CODE)

    def test_the_sentence_is_untouched_by_the_code(self):
        # The command line prints this and the logs keep it, so the code beside it must
        # not have cost a single word of it.
        with self.assertRaises(control.ControlError) as caught:
            self.control.request_retry_now(KEY)
        self.assertEqual(str(caught.exception), "no such interruption")
        self.assertEqual(caught.exception.code, "no_such_interruption")

    def test_a_rejection_carries_the_code_beside_the_sentence(self):
        reply = self.reject("cancel", {"interruption_id": "latest"})
        self.assertEqual(reply["error"], "invalid interruption id")
        self.assertEqual(reply["error_code"], "invalid_id")

    def test_the_same_rejection_carries_the_same_code_every_time(self):
        # A front end keys its own wording off this, so it has to be stable across calls
        # in a way English prose never promised to be.
        codes = {self.reject("retry-now", {"interruption_id": KEY})["error_code"]
                 for _ in range(5)}
        self.assertEqual(codes, {"no_such_interruption"})

    def test_every_rejection_the_bridge_can_make_carries_a_code_from_the_set(self):
        self.register()
        for command, payload in (("cancel", {"interruption_id": "latest"}),
                                 ("retry-now", {"interruption_id": OTHER_KEY}),
                                 ("reset-budget", {"interruption_id": KEY}),
                                 ("thread-enabled", {"thread_id": THREAD, "enabled": "yes"}),
                                 ("cancel-thread", {"thread_id": "everything"}),
                                 ("update", {"max_no_progress": 99}),
                                 ("statistics", {"days": 9999}),
                                 ("diagnostics", {"path": "notes.txt"}),
                                 ("no-such-command", {})):
            with self.subTest(command):
                reply = self.reject(command, payload)
                self.assertIn(reply["error_code"], control.ERROR_CODES)

    def test_the_generic_catch_all_carries_the_fallback_code(self):
        with patch.object(control.Control, "get_status", side_effect=RuntimeError(str(self.home))):
            reply = self.reject("status")
        self.assertEqual(reply, {"ok": False, "error": "the request could not be completed",
                                 "error_code": control.FALLBACK_CODE})

    def test_a_rejection_reply_carries_nothing_but_the_sentence_and_the_code(self):
        # Three keys, and none of them a path, an identifier or the text of an exception.
        # The code is the machine-readable part, so nothing else has to be.
        self.register()
        reply = self.reject("reset-budget", {"interruption_id": KEY})
        self.assertEqual(set(reply), {"ok", "error", "error_code"})
        self.assertEqual(reply["error_code"], "not_exhausted")
        text = json.dumps(reply)
        for leak in (KEY, THREAD, str(self.home), "Traceback", "control.py"):
            self.assertNotIn(leak, text, leak)

    def test_serve_answers_a_rejection_with_the_code_too(self):
        # The window drives the long-lived form, so it must not be the one front end that
        # cannot say a refusal in the user's language.
        out = io.StringIO()
        request = json.dumps({"id": 1, "command": "cancel", "argument": {"interruption_id": "x"}})
        controlcli.serve(self.control, io.StringIO(request + "\n"), out)
        self.assertEqual(json.loads(out.getvalue())["reply"]["error_code"], "invalid_id")

    def test_a_framing_failure_is_coded_too(self):
        out = io.StringIO()
        controlcli.serve(self.control, io.StringIO("not json\n"), out)
        self.assertEqual(json.loads(out.getvalue())["reply"],
                         {"ok": False, "error": "request must be JSON",
                          "error_code": control.FALLBACK_CODE})


class StartWatcherTests(ControlTestCase):
    """Starting the watcher is control, not recovery.

    It launches the same process the installer launches and then has nothing more to do
    with it. The tests below pin that down: it decides nothing about any interruption,
    and it never runs a second watcher alongside a live one.
    """

    def test_it_launches_the_stable_launcher_when_one_is_installed(self):
        (self.home / "watcher-launcher.py").write_text("# launcher" + chr(10), encoding="utf-8")
        with patch("subprocess.Popen") as popen:
            result = self.control.start_watcher()
        self.assertIs(result["started"], True)
        argv = popen.call_args.args[0]
        # Remote debugging off right after the interpreter (v0.6.19-beta.3, tests/test_remote_debug_off.py).
        self.assertEqual(argv[1:3], ["-X", "disable-remote-debug"])
        self.assertEqual(Path(argv[3]).name, "watcher-launcher.py")
        self.assertEqual(argv[-1], "run")

    def test_it_refuses_to_start_a_second_watcher(self):
        # Two watchers with the same state could each resume the same interruption.
        with patch.object(control.Control, "watcher_running", return_value=True),              patch("subprocess.Popen") as popen:
            result = self.control.start_watcher()
        self.assertIs(result["started"], False)
        popen.assert_not_called()

    def test_an_unknown_probe_result_still_allows_a_start(self):
        # None means the probe failed, not that a watcher is running; the single-instance
        # mutex is what actually prevents a second one, and it is checked by the watcher.
        (self.home / "watcher-launcher.py").write_text("# launcher" + chr(10), encoding="utf-8")
        with patch.object(control.Control, "watcher_running", return_value=None),              patch("subprocess.Popen") as popen:
            self.assertIs(self.control.start_watcher()["started"], True)
        popen.assert_called_once()

    def test_it_reports_a_missing_installation_rather_than_failing_silently(self):
        self.paths.entry_script = self.home / "nowhere.py"
        with patch.object(control.Control, "watcher_running", return_value=False):
            with self.assertRaises(control.ControlError):
                self.control.start_watcher()

    def test_starting_touches_no_interruption(self):
        self.register()
        (self.home / "watcher-launcher.py").write_text("# launcher" + chr(10), encoding="utf-8")
        with Store(self.paths.state_dir) as store:
            before = store.get(KEY)
        with patch("subprocess.Popen"):
            self.control.start_watcher()
        with Store(self.paths.state_dir) as store:
            self.assertEqual(store.get(KEY), before)

    def run_bridge(self, *argv):
        stream = io.StringIO()
        with patch("sys.stdout", stream):
            code = controlcli.main(["--home", str(self.home), *argv])
        return code, json.loads(stream.getvalue())

    def test_the_bridge_exposes_it(self):
        (self.home / "watcher-launcher.py").write_text("# launcher" + chr(10), encoding="utf-8")
        with patch("subprocess.Popen"):
            code, payload = self.run_bridge("start-watcher")
        self.assertEqual(code, 0)
        self.assertIs(payload["result"]["started"], True)


class FakeProcess:
    """A `Popen` stand-in whose exit is scheduled rather than raced.

    `poll()` returns None until it has been asked `exits_after` times. Nothing here
    sleeps or depends on wall-clock ordering, so these tests cannot flake.
    """

    def __init__(self, exits_after=None, code=0):
        self.polls = 0
        self.exits_after = exits_after
        self.code = code

    def poll(self):
        self.polls += 1
        if self.exits_after is None:
            return None
        return self.code if self.polls > self.exits_after else None


def scripted(*answers):
    """A `watcher_running` that gives each answer in turn, then repeats the last."""
    remaining = list(answers)

    def probe():
        return remaining.pop(0) if len(remaining) > 1 else remaining[0]
    return probe


class WatcherConfirmationTests(unittest.TestCase):
    """`await_watcher` is the whole difference between launching and running.

    `Popen` returning proves Windows made a process. Every one of these cases is a way
    for that process not to be a working watcher, and before v0.5.5 all of them were
    reported to the user as "The watcher is running."
    """

    def wait(self, probe, process, timeout=0.05):
        return control.await_watcher(probe, process, timeout=timeout, interval=0)

    def test_a_watcher_that_comes_up_is_confirmed(self):
        result = self.wait(scripted(True), FakeProcess())
        self.assertEqual(result["state"], "running")
        self.assertIs(result["confirmed"], True)

    def test_a_watcher_that_takes_a_moment_is_still_confirmed(self):
        # The ordinary case: the mutex is taken after an interpreter has started.
        result = self.wait(scripted(False, False, False, True), FakeProcess())
        self.assertEqual(result["state"], "running")

    def test_a_watcher_that_never_appears_is_not_reported_as_running(self):
        result = self.wait(scripted(False), FakeProcess())
        self.assertEqual(result["state"], "unconfirmed")
        self.assertIs(result["confirmed"], False)

    def test_a_probe_that_stops_working_is_unknown_rather_than_success(self):
        # None means the probe failed, which is not evidence either way - and must
        # never be rounded up to running.
        result = self.wait(scripted(None), FakeProcess())
        self.assertEqual(result["state"], "unconfirmed")
        self.assertIs(result["confirmed"], False)

    def test_a_child_that_exits_is_reported_as_exited(self):
        result = self.wait(scripted(False), FakeProcess(exits_after=1))
        self.assertEqual(result["state"], "exited")
        self.assertIs(result["confirmed"], False)

    def test_a_watcher_seen_running_wins_over_a_child_that_exited(self):
        # A second watcher may already hold the mutex, in which case ours exits and
        # the correct answer is still "a watcher is running".
        result = self.wait(scripted(True), FakeProcess(exits_after=0))
        self.assertEqual(result["state"], "running")

    def test_it_gives_up_rather_than_waiting_for_ever(self):
        started = time.monotonic()
        self.wait(scripted(False), FakeProcess(), timeout=0.05)
        self.assertLess(time.monotonic() - started, 5.0)

    def test_it_works_without_a_process_handle(self):
        # `plugin_setup` has a handle; a future caller might not.
        self.assertEqual(self.wait(scripted(True), None)["state"], "running")


class StartWatcherReportingTests(ControlTestCase):
    """What `start_watcher` tells its four front ends."""

    def setUp(self):
        super().setUp()
        (self.home / "watcher-launcher.py").write_text("# launcher" + chr(10), encoding="utf-8")
        patcher = patch.object(watcher, "WATCHER_START_TIMEOUT", 0.05)
        patcher.start()
        self.addCleanup(patcher.stop)
        interval = patch.object(watcher, "WATCHER_START_INTERVAL", 0)
        interval.start()
        self.addCleanup(interval.stop)

    def start(self, *answers, exits_after=None):
        with patch.object(control.Control, "watcher_running", side_effect=scripted(*answers)),              patch("subprocess.Popen", return_value=FakeProcess(exits_after=exits_after)):
            return self.control.start_watcher()

    def test_a_confirmed_start_says_so(self):
        result = self.start(False, True)
        self.assertEqual(result["state"], "running")
        self.assertIs(result["started"], True)
        self.assertIs(result["confirmed"], True)

    def test_an_unconfirmed_start_does_not_claim_running(self):
        result = self.start(False)
        self.assertEqual(result["state"], "unconfirmed")
        self.assertIs(result["confirmed"], False)

    def test_a_watcher_that_exits_is_not_a_started_watcher(self):
        result = self.start(False, exits_after=0)
        self.assertEqual(result["state"], "exited")
        self.assertIs(result["confirmed"], False)

    def test_an_already_running_watcher_is_confirmed_without_launching(self):
        with patch.object(control.Control, "watcher_running", return_value=True),              patch("subprocess.Popen") as popen:
            result = self.control.start_watcher()
        popen.assert_not_called()
        self.assertEqual(result["state"], "already-running")
        self.assertIs(result["confirmed"], True)

    def test_a_launch_that_cannot_happen_raises_rather_than_reporting_success(self):
        with patch.object(control.Control, "watcher_running", return_value=False),              patch("subprocess.Popen", side_effect=OSError("no")):
            with self.assertRaises(control.ControlError):
                self.control.start_watcher()

    def test_every_outcome_has_wording_that_does_not_overclaim(self):
        """The MCP tool must have a sentence for each state, and only one may say running."""
        from antigravity_auto_resume.mcpserver import Server
        wording = Server.START_WORDING
        for state in ("running", "already-running", "exited", "unconfirmed"):
            self.assertIn(state, wording, state)
        claims = [state for state, text in wording.items()
                  if "is running" in text and state not in ("running", "already-running")]
        self.assertEqual(claims, [], "a state that is not running must not say it is")
        for state in ("exited", "unconfirmed"):
            self.assertNotIn("is running", wording[state])


class StartUnderTheInstallLockTests(ControlTestCase):
    """v0.6.12 (the version picker's Q7): while an installation holds its lock, the control
    layer makes no start of the watcher - not for Codex's start_watcher, the window's Start watcher
    or any other caller of the bridge - as the start with Codex has always waited for it. A pick
    holds the lock from before it converts the state for an older version until that version's
    installer has run, and this version's watcher started in between would upgrade the state back,
    which the older watcher then refuses (tests/test_downgrade.py holds the converted state)."""

    def setUp(self):
        super().setUp()
        (self.home / "watcher-launcher.py").write_text("# launcher" + chr(10), encoding="utf-8")
        for name, value in (("WATCHER_START_TIMEOUT", 0.05), ("WATCHER_START_INTERVAL", 0)):
            patcher = patch.object(watcher, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def hold_install_lock(self):
        """The test's own install lock (ControlTestCase names it), held by a thread as an installer
        holds it - a real named mutex - until the returned function is called."""
        import ctypes
        import threading
        from antigravity_auto_resume.win import homelock
        name, held, release = homelock.INSTALL_LOCK, threading.Event(), threading.Event()
        self.assertNotEqual(name, "Local\\AntigravityAutoResume.Install", "never the real installer's lock")

        def hold():
            kernel = ctypes.WinDLL("kernel32", use_last_error=True)
            kernel.CreateMutexW.restype = ctypes.c_void_p
            handle = kernel.CreateMutexW(None, True, name)
            held.set()
            release.wait(60)
            kernel.ReleaseMutex(ctypes.c_void_p(handle))
            kernel.CloseHandle(ctypes.c_void_p(handle))

        holder = threading.Thread(target=hold)
        holder.start()

        def let_go():
            release.set()
            holder.join(30)
        self.addCleanup(let_go)
        self.assertTrue(held.wait(30))
        self.assertIs(windows.install_in_progress(), True)
        return let_go

    def test_no_start_is_made_while_an_installation_holds_its_lock(self):
        let_go = self.hold_install_lock()
        with patch("subprocess.Popen") as popen:
            with self.assertRaises(control.ControlError) as refused:
                self.control.start_watcher()
        popen.assert_not_called()
        self.assertEqual(refused.exception.code, "start_failed")
        self.assertEqual(str(refused.exception), watcher.INSTALLING)
        # Once the installation has finished, the same start is made.
        let_go()
        self.assertIs(windows.install_in_progress(), False)
        with patch("subprocess.Popen", return_value=FakeProcess()) as popen:
            self.assertIs(self.control.start_watcher()["started"], True)
        popen.assert_called_once()

    def test_a_lock_that_cannot_be_looked_at_holds_the_start_too(self):
        # As it holds the reads (openstate's hold_while_installing) and the start with Codex.
        with patch.object(windows, "install_in_progress", return_value=None), \
                patch("subprocess.Popen") as popen:
            with self.assertRaises(control.ControlError) as refused:
                self.control.start_watcher()
        popen.assert_not_called()
        self.assertEqual(refused.exception.code, "start_failed")

    def test_a_watcher_already_running_is_still_said_to_run(self):
        self.hold_install_lock()
        with patch.object(control.Control, "watcher_running", return_value=True), \
                patch("subprocess.Popen") as popen:
            self.assertEqual(self.control.start_watcher()["state"], "already-running")
        popen.assert_not_called()

    def test_the_bridge_and_codexs_tool_answer_it_with_the_start_failed_code(self):
        from antigravity_auto_resume import mcpserver
        self.hold_install_lock()
        server = mcpserver.Server(self.control, io.StringIO(), io.StringIO())
        with patch("subprocess.Popen") as popen:
            bridge = controlcli.dispatch(self.control, "start-watcher", None)
            tool = server.handle({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                                  "params": {"name": "start_watcher", "arguments": {}}})
        popen.assert_not_called()
        self.assertEqual(bridge, {"ok": False, "error": watcher.INSTALLING, "error_code": "start_failed"})
        self.assertEqual(tool, {"jsonrpc": "2.0", "id": 1, "result": {
            "isError": True, "content": [{"type": "text", "text": watcher.INSTALLING}],
            "structuredContent": {"error_code": "start_failed"}}})


class StopWatcherTests(ControlTestCase):
    """Stopping the watcher is a request, and the reply is only ever what the mutex said.

    The upgrade-pending message tells people to use Stop watcher and then Start watcher, so
    the first half has to exist somewhere a front end can reach. What these tests pin down
    is the honesty of the reply: a watcher stopped mid-submission cannot prove whether it
    sent, so the stop is only ever the named event the watcher already waits on, and
    "stopped" is only ever what the single-instance mutex answered.
    """

    def setUp(self):
        super().setUp()
        for name, value in (("WATCHER_STOP_TIMEOUT", 0.05), ("WATCHER_STOP_INTERVAL", 0)):
            guard = patch.object(watcher, name, value)
            guard.start()
            self.addCleanup(guard.stop)
        # The event stands in for the real one: these tests describe this layer, not a
        # Windows named object, and no watcher is ever started to be stopped.
        events = patch.object(watcher, "StopEvent")
        self.event = events.start()
        self.addCleanup(events.stop)
        self.event.return_value.signal.return_value = True

    def stop(self, *answers):
        with patch.object(control.Control, "watcher_running", side_effect=scripted(*answers)):
            return self.control.stop_watcher()

    def test_nothing_holding_the_mutex_is_not_a_stop(self):
        result = self.stop(False)
        self.assertEqual(result["state"], "not-running")
        self.assertIs(result["stopped"], False)
        # Nothing is listening, so nothing is asked.
        self.event.assert_not_called()

    def test_a_watcher_that_lets_the_mutex_go_is_stopped(self):
        result = self.stop(True, True, False)
        self.assertEqual(result["state"], "stopped")
        self.assertIs(result["stopped"], True)
        self.assertIs(result["signalled"], True)

    def test_a_watcher_that_still_holds_the_mutex_is_still_finishing(self):
        # The ordinary answer for a tick that is in the middle of a submission. It is not
        # a failure, and it is not a stop either.
        result = self.stop(True)
        self.assertEqual(result["state"], "still-finishing")
        self.assertIs(result["stopped"], False)

    def test_a_probe_that_cannot_tell_is_unknown_and_never_stopped(self):
        # None means the probe was unavailable, not that the mutex was free; an upgrade
        # invited on the strength of that would run over a watcher that never stopped.
        result = self.stop(None)
        self.assertEqual(result["state"], "unknown")
        self.assertIs(result["stopped"], False)

    def test_a_probe_that_raises_is_unknown_rather_than_stopped(self):
        with patch.object(control.Control, "watcher_running", side_effect=RuntimeError("probe")):
            result = self.control.stop_watcher()
        self.assertEqual(result["state"], "unknown")
        self.assertIs(result["stopped"], False)

    def test_the_stop_is_asked_once_and_nothing_is_ever_killed(self):
        # A watcher stopped mid-submission cannot prove whether it sent the continuation,
        # and a continuation that may have been sent is never sent again - so the only
        # stop is the one the watcher performs itself, and every way of ending a process
        # is watched here rather than assumed absent.
        killers = {}
        for name in ("os.kill", "subprocess.Popen", "subprocess.run"):
            guard = patch(name)
            killers[name] = guard.start()
            self.addCleanup(guard.stop)
        result = self.stop(True, False)
        self.assertEqual(result["state"], "stopped")
        self.assertEqual(self.event.return_value.signal.call_count, 1)
        for name, killer in killers.items():
            self.assertEqual(killer.call_count, 0, name)

    def test_the_layer_holds_no_way_to_end_a_process(self):
        # Asked of every file in the package: the one place anything is ended is the Codex
        # adapter stopping its own finite helper (a `codex queue` that outlived its timeout,
        # an App Server it started), so a way to end a process appearing in any other file -
        # a control function moved there included - fails here.
        # One holder each, named: the App Server the adapter started, and the `codex queue`
        # that outlived its timeout. Two files since v0.6.10-alpha split windows.py. The
        # Antigravity adapter adds one of the same kind: the `agy usage --json` it started
        # for a quota reading, ended by its own handle when it outlives its timeout.
        for call, holders in (("os.kill", set()), ("taskkill", set()), ("TerminateProcess", set()),
                              (".terminate(", {"antigravity_auto_resume/codex/appserver.py"}),
                              (".kill(", {"antigravity_auto_resume/codex/transport.py",
                                          "antigravity_auto_resume/antigravity/quota.py"})):
            with self.subTest(call):
                self.assertEqual(srcscan.holders(call), holders, call)
        for path in srcscan.files_of("antigravity_auto_resume.control"):
            text = srcscan.read(path)
            for call in ("os.kill", "taskkill", "TerminateProcess", ".terminate(", ".kill("):
                self.assertNotIn(call, text, call)

    def test_every_reply_is_content_free(self):
        # Four words and two flags. No path, no interruption id, no exception text, in any
        # of the four outcomes.
        vocabulary = {"stopped", "still-finishing", "not-running", "unknown"}
        for answers in ((False,), (True,), (None,), (True, False)):
            result = self.stop(*answers)
            self.assertEqual(set(result), {"stopped", "signalled", "state", "reason"})
            for value in result.values():
                self.assertIn(value, vocabulary | {True, False, None})

    def run_bridge(self, *argv):
        stream = io.StringIO()
        with patch("sys.stdout", stream):
            code = controlcli.main(["--home", str(self.home), *argv])
        return code, json.loads(stream.getvalue())

    def test_the_bridge_answers_with_ok_and_the_same_result(self):
        # The window and the command line have to mean the same thing by a stop, because
        # the instruction that sends people here does not say which one to use.
        with patch.object(control.Control, "watcher_running", return_value=True):
            direct = self.control.stop_watcher()
            code, payload = self.run_bridge("stop-watcher")
        self.assertEqual(code, 0)
        self.assertIs(payload["ok"], True)
        self.assertEqual(payload["result"], direct)
        self.assertEqual(payload["result"]["state"], "still-finishing")


@unittest.skipUnless(sys.platform == "win32", "Windows named objects")
class WatcherProbeTests(unittest.TestCase):
    """The bridge's probe and the watcher's own give one answer.

    `Control.watcher_running` used to build an `App` and ask it; it now takes the mutex
    itself, so that a bridge never imports the watcher. A copy can drift from what it
    copies, and these tests are what stops it: whatever the mutex says, both say it.
    """

    def setUp(self):
        from antigravity_auto_resume.app import App
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.paths = config.Paths(Path(self.temporary.name) / "home")
        self.control = control.Control(self.paths)
        self.app = App(self.paths, console=False, enable_logging=False)

    def answers(self):
        return self.control.watcher_running(), self.app.watcher_running()

    @contextmanager
    def another_watcher(self):
        code = ("import sys, time\n"
                "sys.path.insert(0, %r)\n"
                "from antigravity_auto_resume.windows import Mutex\n"
                "with Mutex(%r, timeout=0):\n"
                "    print('held', flush=True)\n"
                "    time.sleep(60)\n" % (SRC, str(self.paths.state_dir)))
        process = subprocess.Popen([sys.executable, "-c", code], stdout=subprocess.PIPE, encoding="utf-8", errors="replace")
        try:
            self.assertEqual(process.stdout.readline().strip(), "held")
            yield
        finally:
            process.kill()
            process.wait(timeout=10)
            process.stdout.close()

    def test_both_say_not_running_while_the_mutex_is_free(self):
        self.assertEqual(self.answers(), (False, False))

    def test_both_say_running_while_another_process_holds_it(self):
        with self.another_watcher():
            self.assertEqual(self.answers(), (True, True))
        # Killed, the holder abandons the mutex, and an abandoned mutex is free to the next probe.
        self.assertEqual(self.answers(), (False, False))

    def test_both_say_unknown_when_the_probe_cannot_ask(self):
        for reason in ("named_object_squatted", "mutex_creation_failed", "mutex_wait_failed"):
            with patch.object(Mutex, "__enter__", side_effect=AdapterError(reason)):
                self.assertEqual(self.answers(), (None, None), reason)


@unittest.skipUnless(sys.platform == "win32", "Windows named objects")
class BridgeImportTests(unittest.TestCase):
    """A bridge answers `status` without importing the watcher.

    The window's first header status and the MCP server's first answer both waited while
    the bridge imported `app` for a mutex probe, holding its lock: `app` brought the engine,
    the icon's popup and `notify`, and `notify` brought `xml.sax`, which brings
    `urllib.request`, `http.client`, `email` and `ssl`. None of it is needed to take a
    mutex and read a database.
    """

    NOT_LOADED = ("antigravity_auto_resume.app", "antigravity_auto_resume.notify",
                  "antigravity_auto_resume.ui.popup", "xml.sax")
    PROGRAM = ("import json, sys\n"
               "sys.path.insert(0, sys.argv[1])\n"
               "from antigravity_auto_resume.controlcli import main\n"
               "code = main(sys.argv[2:])\n"
               "sys.stdout.write('MODULES ' + json.dumps(sorted(sys.modules)) + chr(10))\n"
               "sys.exit(code)\n")

    def run_bridge(self, *argv, stdin=""):
        with tempfile.TemporaryDirectory() as temporary:
            # An empty Codex home, so nothing here can read the real one.
            environment = dict(os.environ, CODEX_HOME=str(Path(temporary) / "codex"))
            result = subprocess.run([sys.executable, "-c", self.PROGRAM, SRC,
                                     "--home", str(Path(temporary) / "home")] + list(argv),
                                    input=stdin, capture_output=True, text=True, encoding="utf-8",
                                    env=environment, timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr)
        lines = result.stdout.splitlines()
        self.assertTrue(lines and lines[-1].startswith("MODULES "), result.stdout)
        return json.loads(lines[0]), set(json.loads(lines[-1][len("MODULES "):]))

    def assert_watcher_not_loaded(self, loaded):
        for name in self.NOT_LOADED:
            self.assertEqual(sorted(module for module in loaded
                                    if module == name or module.startswith(name + ".")), [], name)

    def test_a_one_shot_status_loads_none_of_the_watcher(self):
        reply, loaded = self.run_bridge("status")
        self.assertIs(reply["ok"], True)
        # The probe really ran: a fresh home has no watcher, and the mutex says so.
        self.assertIs(reply["status"]["watcher_running"], False)
        self.assert_watcher_not_loaded(loaded)

    def test_a_serving_bridge_answers_status_without_loading_it_either(self):
        reply, loaded = self.run_bridge("serve", stdin=json.dumps({"id": 1, "command": "status"}) + "\n")
        self.assertEqual(reply["id"], 1)
        self.assertIs(reply["reply"]["status"]["watcher_running"], False)
        self.assert_watcher_not_loaded(loaded)


if __name__ == "__main__":
    unittest.main()
