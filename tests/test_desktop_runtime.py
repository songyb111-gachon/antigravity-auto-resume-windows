"""Run the Desktop watcher over scratch homes and an in-process relay."""
from __future__ import annotations

from contextlib import ExitStack, redirect_stdout
import io
import logging
from pathlib import Path
import tempfile
import unittest
from unittest.mock import MagicMock, patch

from antigravity_auto_resume import cli, config, controlcli, homes, settings, startup
from antigravity_auto_resume.antigravity import paths, relay, usage
from antigravity_auto_resume.control import Control
from antigravity_auto_resume.domain.ids import interruption_id
from antigravity_auto_resume.runtime.app import App
from antigravity_auto_resume.runtime.homes import desktop_home
from test_antigravity_adapter import UUID_TOP_A
import test_antigravity_quota as quota
from test_antigravity_quota import RESET_EPOCH, USER_EPOCH, _stop


class DesktopRuntimeTests(unittest.TestCase):
    def setUp(self):
        stack = ExitStack()
        self.addCleanup(stack.close)
        root = Path(stack.enter_context(tempfile.TemporaryDirectory())).resolve()
        self.product = config.Paths(root / "product")
        self.product.ensure()
        self.home, self.summaries = root / "desktop", []
        quota.QuotaHistoryTests._seed(self, UUID_TOP_A, stop=_stop())
        self.now = USER_EPOCH + 60
        self.relay_dir = relay.relay_directory(relay.relay_root(self.product.home), create=True)
        self.relay_on()
        stack.enter_context(patch.dict("os.environ", {paths.ENV_ANTIGRAVITY_HOME: str(self.home)}))
        stack.enter_context(patch.object(usage.time, "time", side_effect=lambda: self.now))
        self.lookup = stack.enter_context(patch.object(config, "codex_home", side_effect=AssertionError))
        self.discovery = stack.enter_context(patch.object(config, "discover_codex_exe", side_effect=AssertionError))
        self.process = stack.enter_context(patch("subprocess.Popen", side_effect=AssertionError))
        self.send = stack.enter_context(patch.object(relay, "request_send", return_value="sent"))
        for name in ("current_value", "protocol_value"):
            stack.enter_context(patch.object(startup, name, return_value=None))
        stack.enter_context(patch("antigravity_auto_resume.runtime.app.setup_logging",
                                  return_value=logging.Logger("desktop-runtime-test")))
        stack.enter_context(patch("antigravity_auto_resume.runtime.app.folderid.identity", return_value="scratch"))
        stack.enter_context(patch.object(App, "watcher_running", return_value=False))
        for name in ("mutex", "stop_event", "wake_event", "home_lock"):
            lock = MagicMock(abandoned=False, held=True, identity="scratch")
            lock.__enter__.return_value = lock
            stack.enter_context(patch.object(App, name, return_value=lock))
        stack.enter_context(patch.object(App, "_notifier", return_value=lambda *_args: False))
        stack.enter_context(patch.object(App, "_start_tray", return_value=None))
        stack.enter_context(patch.object(App, "_wait_for", return_value="stop"))
        build_engine = App.engine

        def with_clock(app, store, **kwargs):
            engine = build_engine(app, store, **kwargs)
            engine.clock = lambda: self.now
            return engine

        stack.enter_context(patch.object(App, "engine", with_clock))
        self.app = App(self.product, enable_logging=False)
        with self.app.open_store() as store:
            store.set_enabled(True, self.now)
            measured = self.app.source().latest(UUID_TOP_A)
            turn, end, ordinal = (measured[name] for name in ("turn_id", "completed_at", "ordinal"))
            self.old = interruption_id(UUID_TOP_A, turn, end, ordinal)
            record = {"thread_id": UUID_TOP_A, "turn_id": turn, "ordinal": ordinal,
                      "interruption_id": self.old, "started_at": end, "completed_at": end,
                      "category": "usage_limit", "reset_at": end, "limit_type": "unknown", "uncertain": False}
            self.assertTrue(store.register(record, self.now, next_retry_at=self.now - 10))

    def relay_on(self, pid=1234):
        relay.atomic_json(self.relay_dir / "heartbeat.json", {
            "format": relay.BEAT_FORMAT, "pid": pid, "started_at": self.now, "last_beat_at": self.now,
        })

    def command(self, *args):
        out = io.StringIO()
        with redirect_stdout(out):
            self.assertEqual(cli.main(["--home", str(self.product.home), "--quiet", *args]), 0)
        return out.getvalue()

    def assert_no_codex(self):
        for call in (self.lookup, self.discovery, self.process):
            call.assert_not_called()

    def test_normal_entry_points_use_the_desktop(self):
        self.command("run", "--once")
        self.command("run")
        self.assertIn("Desktop relay    : on", self.command("status"))
        self.assertIn("local history    : readable", self.command("doctor"))
        control = Control(self.product)
        for command in ("status", "dashboard", "history", "plugin-copy", "home-suggestion",
                        "compatibility", "detection-check", "rescan"):
            with self.subTest(command=command):
                payload = {"live": True} if command == "compatibility" else {}
                self.assertTrue(controlcli.dispatch(control, command, payload)["ok"])
        self.assert_no_codex()
        self.send.assert_not_called()

    def test_diagnostics_without_a_reader_do_not_claim_there_were_no_failures(self):
        from antigravity_auto_resume import checkup, l10n

        with patch.object(checkup, "_compatibility", side_effect=AssertionError) as inspected:
            result = checkup.run(Control(self.product), locale="en")
        self.assertEqual(result["summary"], "unknown")
        self.assertEqual(result["lines"][0], l10n.text("check.unknown", "en"))
        self.assertNotIn(l10n.text("check.none_recent", "en", hours=str(checkup.HOURS)), "\n".join(result["lines"]))
        inspected.assert_not_called()
        self.assert_no_codex()

    def test_bridge_status_ignores_an_old_configured_home(self):
        values = settings.defaults()
        values[homes.FIELD] = [{"alias": "Old home", "path": r"C:\Users\Example User\.codex"}]
        settings.save(self.product.settings_file, values)
        with patch.object(homes, "key", side_effect=AssertionError) as looked:
            reply = controlcli.dispatch(Control(self.product), "status", {})
        self.assertTrue(reply["ok"])
        self.assertEqual(len(reply["status"]["codex_homes"]["homes"]), 1)
        self.assert_no_codex()
        looked.assert_not_called()

    def test_rescan_leaves_the_legacy_record_unresolved(self):
        result = controlcli.dispatch(Control(self.product), "rescan", {})
        self.assertTrue(result["ok"])
        self.assertEqual(result["result"]["unresolved"], 1)
        self.assertEqual(result["result"]["rechecked"], 0)
        self.assertEqual(result["result"]["retired"], 0)
        with self.app.open_store() as store:
            self.assertEqual(store.get(self.old)["state"], "waiting_reset")
        self.assert_no_codex()
        self.send.assert_not_called()

    def test_legacy_and_remote_paths_are_refused_before_the_lookup(self):
        for name in (r"C:\Users\Example User\.codex", r"C:\Users\Example User\.codex-auto-resume",
                     r"\\server\share\desktop"):
            with self.subTest(name=name), patch.object(Path, "resolve", side_effect=AssertionError) as resolve:
                self.assertIsNone(desktop_home(name))
                resolve.assert_not_called()
        self.assert_no_codex()

    def test_retry_now_keeps_a_legacy_record_outside_the_desktop_engine(self):
        control = Control(self.product)
        reply = controlcli.dispatch(control, "retry-now", {"interruption_id": self.old})
        self.assertTrue(reply["ok"])
        self.command("run", "--once")
        with self.app.open_store() as store:
            row = store.get(self.old)
            measured, = store.records_in(("waiting_reset",), home_key=paths.record_home_key(self.home))
            self.assertEqual(measured["reset_at"], RESET_EPOCH)
            self.assertEqual(row["state"], "waiting_reset")
            self.assertIsNone(row["submitted_at"])
        self.assert_no_codex()
        self.send.assert_not_called()

    def test_relay_replacement_is_seen_without_rebuilding_the_backend(self):
        backend = self.app.backend()
        old = backend.app_identity()
        self.assertEqual(self.app.engine_state(), "structurally_compatible")
        self.now += relay.STALE_AFTER + 1
        self.assertEqual(self.app.engine_state(), "unknown")
        self.relay_on(pid=2048)
        self.assertEqual(self.app.engine_state(), "structurally_compatible")
        self.assertIs(self.app.backend(), backend)
        self.assertNotEqual(backend.app_identity(), old)
        self.assertEqual(backend.loaded(UUID_TOP_A, old), "unknown")
        self.assert_no_codex()

    def test_due_stop_waits_with_no_relay_and_sends_only_after_it_returns(self):
        with self.app.open_store() as store, self.app.home_lock() as lock:
            self.app._home_lock = lock
            engine = self.app.engine(store)
            engine.tick()
            self.now = RESET_EPOCH + 61
            engine.tick()
            waiting, = store.records_in(("waiting_for_app",), home_key=engine.home_key)
            self.send.assert_not_called()
            self.now = waiting["next_retry_at"] + 1
            self.relay_on()
            engine.tick()
            self.send.assert_called_once()
            self.assertEqual(self.send.call_args.args[0], UUID_TOP_A)
            self.assertEqual(self.send.call_args.kwargs["target_home"], self.home)
            engine.tick()
            self.send.assert_called_once()
        self.assert_no_codex()

    def test_due_stop_requires_the_relay_identity_and_the_home_identity_lock(self):
        with self.app.open_store() as store, self.app.home_lock() as lock:
            self.app._home_lock = lock
            engine = self.app.engine(store)
            engine.tick()
            self.now = RESET_EPOCH + 61
            self.relay_on()
            with patch.object(self.app, "relay_status", return_value=("on", None)):
                engine.tick()
            waiting, = store.records_in(("waiting_for_app",), home_key=engine.home_key)
            self.assertEqual(waiting["last_error"], "engine_unknown")
            self.send.assert_not_called()

            self.now = waiting["next_retry_at"] + 1
            self.relay_on()
            with patch("antigravity_auto_resume.runtime.app.folderid.identity", return_value=None):
                engine.tick()
            self.assertEqual(store.get(waiting["interruption_id"])["last_error"], "home_lock_unavailable")
            self.send.assert_not_called()
        self.assert_no_codex()

    def test_retry_now_on_a_measured_stop_stays_behind_its_reset(self):
        self.command("run", "--once")
        key = paths.record_home_key(self.home)
        with self.app.open_store() as store:
            measured, = store.records_in(("waiting_reset",), home_key=key)
        reply = controlcli.dispatch(Control(self.product), "retry-now",
                                    {"interruption_id": measured["interruption_id"]})
        self.assertTrue(reply["ok"])
        self.send.assert_not_called()
        self.command("run", "--once")
        with self.app.open_store() as store:
            retry = store.get(measured["interruption_id"])
            self.assertEqual(retry["state"], "waiting_reset")
            self.assertEqual(retry["reset_at"], RESET_EPOCH)
        self.assert_no_codex()
        self.send.assert_not_called()
