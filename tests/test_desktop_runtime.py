"""Run the Desktop watcher over scratch homes and an in-process relay."""
from __future__ import annotations

from contextlib import ExitStack, closing, redirect_stdout
import io
import json
import logging
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import MagicMock, patch

from antigravity_auto_resume import cli, config, controlcli, homes, settings, startup
from antigravity_auto_resume.antigravity import paths, relay, usage
from antigravity_auto_resume.compat import desktopdata
from antigravity_auto_resume.compat.desktopdata import DesktopVerdict
from antigravity_auto_resume.control import Control
from antigravity_auto_resume.domain.ids import interruption_id, record_markers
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
        # codex.exe discovery left the standard edition with the Codex adapters (config.discover_codex_exe is no
        # more; test_structural_invariants holds that no standard module names codex.exe): the process guard below
        # still fails any child started.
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
        # The Desktop version the compatibility data's word is for (compat/desktopdata.py): readable here, as a
        # Desktop installed where the probe looks is; None when a test makes it unreadable.
        self.desktop_version = "2.38.0"
        stack.enter_context(patch.object(App, "desktop_verdict", property(
            lambda app: DesktopVerdict(app.paths, version=lambda: self.desktop_version,
                                       executable=lambda: None))))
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
        for call in (self.lookup, self.process):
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

        with patch.object(checkup, "desktop_home", return_value=None):
            result = checkup.run(Control(self.product), locale="en")
        self.assertEqual(result["summary"], "unknown")
        self.assertEqual(result["lines"][0], l10n.text("check.unknown", "en"))
        self.assertNotIn(l10n.text("check.none_recent", "en", hours=str(checkup.HOURS)), "\n".join(result["lines"]))
        self.assert_no_codex()

    def test_detection_check_reports_the_desktop_stop_and_record(self):
        self.desktop_record()
        reply = controlcli.dispatch(Control(self.product), "detection-check", {})
        result = reply["result"]
        self.assertEqual(result["summary"], "taken")
        row, = result["conversations"]
        self.assertTrue(row["brought"])
        self.assertEqual(row["category"], "usage_limit")
        self.assertEqual(row["records"], ["waiting_reset"])
        self.assertNotIn(UUID_TOP_A, json.dumps(result))

    def test_detection_check_does_not_treat_an_unreadable_index_as_empty(self):
        missing = self.home / "unused"
        with patch.dict("os.environ", {paths.ENV_ANTIGRAVITY_HOME: str(missing)}):
            reply = controlcli.dispatch(Control(self.product), "detection-check", {})
        self.assertEqual(reply["result"]["summary"], "unknown")
        self.assertEqual(reply["result"]["conversations"], [])
        home, = reply["result"]["homes"]
        self.assertFalse(home["readable"])

    def desktop_record(self, *, reset_at=None):
        with self.app.open_store() as store:
            old = store.get(self.old)
            record = {name: old[name] for name in ("thread_id", "turn_id", "ordinal", "started_at", "completed_at",
                                                  "reset_at", "limit_type", "uncertain", "category")}
            if reset_at is not None:
                record["reset_at"] = reset_at
            key = paths.record_home_key(self.home)
            record["interruption_id"] = interruption_id(
                record["thread_id"], record["turn_id"], record["completed_at"], record["ordinal"], home_key=key)
            self.assertTrue(store.register(record, self.now, home_key=key, next_retry_at=self.now + 3600))
        return record["interruption_id"]

    def test_rescan_wakes_after_rechecking_without_changing_the_schedule(self):
        key = self.desktop_record()
        with patch("antigravity_auto_resume.control.actions.WakeEvent") as wake:
            result = controlcli.dispatch(Control(self.product), "rescan", {})["result"]
        found = next(row for row in result["records"] if row["interruption_id"] == key)
        self.assertEqual(found["outcome"], "rechecked")
        wake.return_value.signal.assert_called_once_with()
        self.assertTrue(result["woke"])
        self.assertEqual((result["usage_check"], result["usage_asked"]), (None, 0))
        with self.app.open_store() as store:
            self.assertEqual(store.get(key)["next_retry_at"], self.now + 3600)
        self.send.assert_not_called()

    def test_rescan_requests_quota_for_the_waiting_desktop_stop(self):
        key = self.desktop_record(reset_at=RESET_EPOCH)
        with patch("antigravity_auto_resume.control.actions.WakeEvent") as wake, \
                patch("antigravity_auto_resume.control.actions.network.internet", return_value=True):
            wake.return_value.signal.return_value = True
            result = controlcli.dispatch(Control(self.product), "rescan", {})["result"]
        self.assertEqual((result["usage_check"], result["usage_asked"], result["woke"]), ("asked", 1, True))
        wake.return_value.signal.assert_called_once_with()
        with self.app.open_store() as store:
            self.assertEqual(set(store.usage_checks_asked(self.now)), {key})
            self.assertEqual(store.get(key)["next_retry_at"], self.now + 3600)
        self.assert_no_codex()
        self.send.assert_not_called()

    def seed_newer_step(self, step_type, content=None, *, transcript_type="USER_INPUT", truncated=False):
        with closing(sqlite3.connect(paths.conversation_db(self.home, UUID_TOP_A))) as db:
            db.execute("INSERT INTO steps (idx, step_type, status) VALUES (36, ?, 3)", (step_type,))
            db.commit()
        if content is not None:
            with paths.transcript_full_path(self.home, UUID_TOP_A).open("a", encoding="utf-8") as log:
                log.write(json.dumps({"type": transcript_type, "step_index": 36, "status": "DONE",
                                      "source": "USER_EXPLICIT", "content": content,
                                      "truncated_fields": ["content"] if truncated else []}) + "\n")

    def assert_rescan(self, key, outcome, reason, state):
        control = Control(self.product)
        result = controlcli.dispatch(control, "rescan", {})["result"]
        found = next(row for row in result["records"] if row["interruption_id"] == key)
        self.assertEqual((found["outcome"], found["reason"]), (outcome, reason))
        with self.app.open_store() as store:
            self.assertEqual(store.get(key)["state"], state)
            self.assertEqual(store.usage_checks_asked(self.now), {})
        self.send.assert_not_called()

    def test_rescan_retires_only_a_proven_newer_user_turn(self):
        key = self.desktop_record()
        self.seed_newer_step(14)
        self.assert_rescan(key, "unresolved", "message_not_projected", "waiting_reset")
        with paths.transcript_full_path(self.home, UUID_TOP_A).open("a", encoding="utf-8") as log:
            log.write(json.dumps({"type": "USER_INPUT", "step_index": 36, "status": "DONE",
                                  "source": "USER_EXPLICIT", "content": "new work"}) + "\n")
        self.assert_rescan(key, "retired", "later_turn_exists", "superseded_by_user")

    def test_rescan_retires_a_marker_as_delivery_and_never_as_user_work(self):
        key = self.desktop_record()
        marker = record_markers(key)[0]
        self.seed_newer_step(14, "Continue " + marker)
        self.assert_rescan(key, "retired", "marker_in_transcript", "superseded")

    def test_rescan_ignores_a_marker_in_a_model_row(self):
        key = self.desktop_record()
        self.seed_newer_step(15, record_markers(key)[0], transcript_type="PLANNER_RESPONSE")
        self.assert_rescan(key, "unresolved", "later_user_unproven", "waiting_reset")

    def test_rescan_cannot_infer_a_person_from_truncated_content(self):
        key = self.desktop_record()
        self.seed_newer_step(14, record_markers(key)[0], truncated=True)
        self.assert_rescan(key, "unresolved", "message_not_projected", "waiting_reset")

    def test_detection_check_reports_the_measured_refusals(self):
        from antigravity_auto_resume import checkup

        for flag, value, reason in ((21, 1, "not_fully_idle"), (29, 2, "background_tasks"),
                                    (25, 1, "interrupted_app_resumes")):
            with self.subTest(reason=reason):
                self.summaries.clear()
                quota.QuotaHistoryTests._seed(self, UUID_TOP_A, stop=_stop(),
                                              raw_summary=quota.MEASURED_SUMMARY + quota._field(flag, value))
                result = checkup.run(Control(self.product), now=self.now, locale="en")
                self.assertEqual(result["summary"], reason)
                row, = result["conversations"]
                self.assertEqual((row["status"], row["brought"], row["reason"]), ("failed", False, reason))

    def test_plugin_copy_reads_the_rendered_edition_and_installation(self):
        from antigravity_auto_resume import edition

        folder = paths.plugins_root() / "antigravity-auto-resume"
        templates = Path(__file__).resolve().parents[1] / "antigravity-plugin"
        sidecar = folder / "sidecars" / "relay" / "sidecar.json"
        sidecar.parent.mkdir(parents=True)
        (folder / "plugin.json").write_bytes((templates / "plugin.json").read_bytes())
        control = Control(self.product)

        def check(rendered_edition, matches):
            with patch.object(edition, "name", return_value=rendered_edition):
                made = relay.render_plugin_commands(templates, folder, home=self.product.home)
            sidecar.write_text(json.dumps(made["sidecars/relay/sidecar.json"]), encoding="utf-8")
            reply = controlcli.dispatch(control, "plugin-copy", {})["result"]
            self.assertEqual((reply["copy"], reply["matches"], reply["state"]),
                             (rendered_edition.value, matches, "present"))

        current = edition.name()
        check(current, True)
        other = next(value for value in type(current) if value != current)
        check(other, False)
        sidecar.write_text("{}", encoding="utf-8")
        self.assertEqual(control.plugin_copy()["state"], "unreadable")

    def test_missing_desktop_plugin_is_not_a_match(self):
        reply = controlcli.dispatch(Control(self.product), "plugin-copy", {})
        from antigravity_auto_resume import edition

        self.assertEqual(reply["result"], {"installed": edition.name().value, "copy": None,
                                          "matches": False, "state": "missing"})

    def test_bridge_and_cli_report_current_desktop_facts(self):
        control = Control(self.product)
        view = controlcli.dispatch(control, "compatibility", {"live": True})["compatibility"]
        self.assertEqual(Path(view["home"]), self.home)
        self.assertEqual(view["relay"], "on")
        self.assertTrue(view["relay_reachable"])
        self.assertEqual(tuple(view["identity"]), (1234, self.now))
        self.assertIsNone(view["version"])
        self.assertFalse(view["agy_found"])
        self.assertEqual(json.loads(self.command("compat", "--json"))["relay_reachable"], True)
        self.assertIn("Antigravity app  :", self.command("status"))
        self.assertIn("Quota CLI (agy)  :", self.command("doctor"))
        self.assert_no_codex()

    def test_desktop_facts_use_the_current_version_and_executable_presence(self):
        from antigravity_auto_resume.compat import probes
        from antigravity_auto_resume.mcp.server import Server

        agy = self.home / "bin" / "agy.exe"
        agy.parent.mkdir()
        agy.touch()
        with patch.object(probes, "desktop_version", return_value="2.38.0"), \
                patch.dict("os.environ", {config.ENV_AGY_EXE: str(agy)}):
            control = Control(self.product)
            facts = controlcli.dispatch(control, "status", {})["status"]["desktop"]
            self.assertEqual((facts["app"], facts["version"], facts["agy_found"]), ("Antigravity", "2.38.0", True))
            self.assertIn("Antigravity 2.38.0", self.command("status"))
            self.assertIn("Quota CLI (agy)  : found", self.command("doctor"))
            public = Server(control)._status()
            self.assertEqual(public["desktop"], public["watcher"]["compatibility"])
            self.assertNotIn("home", public["desktop"])
            self.assertNotIn("identity", public["desktop"])
            self.assertEqual(public["desktop"]["version"], "2.38.0")
        self.now += 30
        view = control.desktop_view()
        self.assertEqual((view["relay"], view["relay_reachable"], view["identity"]), ("stale", False, None))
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

    def test_windows_version_resource_is_read_without_a_process(self):
        import sys
        from antigravity_auto_resume.compat import probes

        if sys.platform != "win32":
            self.skipTest("Windows version resources")
        version = probes._file_version(Path(sys.executable))
        self.assertIsNotNone(version)
        self.assertEqual(version.split(".")[:2], [str(sys.version_info.major), str(sys.version_info.minor)])
        self.process.assert_not_called()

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

    def due_and_tick(self):
        """One tick past the stop's reset with the relay on, in a store and engine the test then looks into."""
        store = self.enterContext(self.app.open_store())
        self.app._home_lock = self.enterContext(self.app.home_lock())
        engine = self.app.engine(store)
        engine.tick()
        self.now = RESET_EPOCH + 61
        self.relay_on()
        engine.tick()
        return store, engine

    def plant_data(self, sequence, versions):
        """A refreshed data file on this installation, as `compat-import` keeps it."""
        bundled = json.loads(desktopdata.BUNDLED_DESKTOP_DATA.read_text(encoding="utf-8"))
        source = self.product.home / "planted.json"
        source.write_text(json.dumps(dict(bundled, sequence=bundled["sequence"] + sequence, versions=versions)),
                          encoding="utf-8")
        self.assertTrue(desktopdata.import_desktop_data(self.product, source)["imported"])

    def test_a_readable_version_is_compatible_by_todays_data_and_is_sent(self):
        self.assertEqual(self.app.engine_state(), "structurally_compatible")
        _store, _engine = self.due_and_tick()
        self.send.assert_called_once()
        self.assert_no_codex()

    def test_a_version_the_data_names_incompatible_holds_every_send_with_its_own_reason(self):
        for word in ("INCOMPATIBLE", "FAILED_HERE"):
            with self.subTest(word):
                self.plant_data(1 if word == "INCOMPATIBLE" else 2, {"2.38.0": word})
                self.assertEqual(self.app.engine_state(), word.lower())
        self.plant_data(3, {"2.38.0": "INCOMPATIBLE"})
        store, engine = self.due_and_tick()
        waiting, = store.records_in(("waiting_for_app",), home_key=engine.home_key)
        self.assertEqual(waiting["last_error"], "engine_incompatible")
        self.send.assert_not_called()
        # Another version the same data does not name is its default's, and is sent.
        self.desktop_version = "2.39.0"
        self.now = waiting["next_retry_at"] + 1
        self.relay_on()
        engine.tick()
        self.send.assert_called_once()
        self.assert_no_codex()

    def test_a_version_that_cannot_be_read_is_unknown_and_sends_nothing(self):
        """J13: an unknown version is never treated as compatible. v0.6.26's gate held an engine it could not vouch
        for (`unknown`, engine_unknown) until it could."""
        self.desktop_version = None
        self.assertEqual(self.app.engine_state(), "unknown")
        store, engine = self.due_and_tick()
        waiting, = store.records_in(("waiting_for_app",), home_key=engine.home_key)
        self.assertEqual(waiting["last_error"], "engine_unknown")
        self.send.assert_not_called()
        self.assertEqual(controlcli.dispatch(Control(self.product), "compatibility", {})["compatibility"]
                         ["compatibility"], "UNKNOWN")
        self.assert_no_codex()

    def discovered(self, running, signed, default=None):
        """The verdict over the real discovery (compat/probes.py find_desktop) with a made-up process list, signature
        check and default folder - no real process is listed and no real signature read - and each executable's
        version read from a map."""
        from antigravity_auto_resume.compat import probes

        versions = {}
        root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        for name, version in running.items():
            exe = root / name / "Antigravity.exe"
            exe.parent.mkdir()
            exe.write_bytes(b"MZ")
            versions[exe] = version
        files = {name: root / name / "Antigravity.exe" for name in running}
        self.enterContext(patch.object(probes, "running_desktops",
                                       return_value=[str(files[name]) for name in running if name != default]))
        self.enterContext(patch.object(probes, "signed_desktop", side_effect=lambda path: Path(path) in
                                       {files[name] for name in signed}))
        self.enterContext(patch.object(probes, "default_executable",
                                       return_value=files[default] if default else None))
        self.enterContext(patch.object(probes, "_file_version", side_effect=lambda path: versions[Path(path)]))
        self.enterContext(patch.object(App, "desktop_verdict", property(lambda app: DesktopVerdict(app.paths))))

    def test_the_running_apps_executable_is_read_wherever_it_is_and_the_send_goes(self):
        """The maintainer, 2026-12-14: the Desktop installed outside the default folder is found where it runs."""
        self.discovered({"elsewhere": "2.38.0", "folder": "1.0.0"}, signed=("elsewhere", "folder"), default="folder")
        self.plant_data(1, {"1.0.0": "INCOMPATIBLE"})
        self.assertEqual(self.app.engine_state(), "structurally_compatible")
        view = controlcli.dispatch(Control(self.product), "compatibility", {})["compatibility"]
        self.assertEqual((view["version"], view["version_source"]), ("2.38.0", "running"))
        self.due_and_tick()
        self.send.assert_called_once()
        self.assert_no_codex()

    def test_with_no_signed_executable_running_or_installed_the_send_waits_as_unknown(self):
        self.discovered({"elsewhere": "2.38.0", "folder": "2.38.0"}, signed=(), default="folder")
        self.assertEqual(self.app.engine_state(), "unknown")
        store, engine = self.due_and_tick()
        waiting, = store.records_in(("waiting_for_app",), home_key=engine.home_key)
        self.assertEqual(waiting["last_error"], "engine_unknown")
        self.send.assert_not_called()
        view = controlcli.dispatch(Control(self.product), "compatibility", {})["compatibility"]
        self.assertEqual((view["version"], view["version_source"], view["compatibility"]), (None, "none", "UNKNOWN"))
        self.assert_no_codex()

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
