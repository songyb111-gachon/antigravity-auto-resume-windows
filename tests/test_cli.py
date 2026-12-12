"""CLI, configuration, logging and autostart behaviour in an isolated owned home."""
from __future__ import annotations

import contextlib
import io
import logging
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch

from antigravity_auto_resume import cli, config, logbook, settings, shortcut, startup
from antigravity_auto_resume.app import DEFAULT_POLL, App
from antigravity_auto_resume.store import Store, StoreError
from antigravity_auto_resume.windows import AdapterError

THREAD = "0a1b2c3d-0001-7000-8000-000000000001"


def _split_command(command: str) -> list[str]:
    """Parse a Windows command line exactly as CreateProcess/CommandLineToArgvW would."""
    if sys.platform == "win32":
        import ctypes
        from ctypes import wintypes
        shell32 = ctypes.WinDLL("shell32", use_last_error=True)
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        shell32.CommandLineToArgvW.restype = ctypes.POINTER(wintypes.LPWSTR)
        shell32.CommandLineToArgvW.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(ctypes.c_int)]
        count = ctypes.c_int()
        pointer = shell32.CommandLineToArgvW(command, ctypes.byref(count))
        if not pointer:
            raise OSError("CommandLineToArgvW failed")
        try:
            return [pointer[i] for i in range(count.value)]
        finally:
            kernel32.LocalFree(pointer)
    import shlex
    return shlex.split(command)


def _reset_logging():
    logger = logging.getLogger(logbook.LOGGER_NAME)
    for handler in list(logger.handlers):
        logger.removeHandler(handler)
        handler.close()




class FakeWinreg:
    """A small key tree, not a single flat namespace.

    The tool now writes under two different roots (the Run key and the user's class
    registration for the notification button), so a fake that models only one of them
    would hide a mistake in the other.
    """

    HKEY_CURRENT_USER = object()
    KEY_READ = 1
    KEY_SET_VALUE = 2
    REG_SZ = 1

    def __init__(self):
        self.keys: dict[str, dict[str, tuple[str, int]]] = {}

        class Key:
            def __init__(self_inner, path):
                self_inner.path = path

            def __enter__(self_inner):
                return self_inner

            def __exit__(self_inner, *args):
                return False

        self.Key = Key

    # Convenience for tests that only care about the Run key.
    @property
    def values(self) -> dict[str, tuple[str, int]]:
        return self.keys.get(startup.RUN_KEY, {})

    def OpenKey(self, root, path, reserved, access):
        if path not in self.keys:
            raise FileNotFoundError(path)
        return self.Key(path)

    def CreateKeyEx(self, root, path, reserved, access):
        self.keys.setdefault(path, {})
        return self.Key(path)

    def QueryValueEx(self, key, name):
        values = self.keys.get(key.path, {})
        if name not in values:
            raise FileNotFoundError(name)
        return values[name]

    def SetValueEx(self, key, name, reserved, kind, value):
        self.keys.setdefault(key.path, {})[name] = (value, kind)

    def DeleteValue(self, key, name):
        values = self.keys.get(key.path, {})
        if name not in values:
            raise FileNotFoundError(name)
        del values[name]

    def DeleteKey(self, root, path):
        if path not in self.keys:
            raise FileNotFoundError(path)
        if any(other.startswith(path + "\\") for other in self.keys):
            raise OSError("key has subkeys")    # real winreg refuses this too
        del self.keys[path]


# Module-wide, not per class: `install` writes a real Start Menu entry and `uninstall`
# deletes one, so a single unguarded test class would edit the user's actual Start Menu.
# A per-class guard was missed once already; this cannot be missed.
_SHORTCUT_GUARDS = []


def setUpModule():
    # v0.6.21 (#58): the watcher asks the running app for its engine where bin has none. These tests mean "no engine",
    # and on a PC with the Codex app open the real answer would make them drive its real engine.
    asked = patch("antigravity_auto_resume.runtime.app.app_engines", return_value=frozenset())
    asked.start()
    unittest.addModuleCleanup(asked.stop)
    for name, result in (("install", True), ("uninstall", False)):
        guard = patch.object(shortcut, name, return_value=result)
        guard.start()
        _SHORTCUT_GUARDS.append(guard)


def tearDownModule():
    while _SHORTCUT_GUARDS:
        _SHORTCUT_GUARDS.pop().stop()


def run_cli(*argv):
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = cli.main(list(argv))
    return code, out.getvalue(), err.getvalue()


class CliTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.home = Path(self.temp.name) / "home"
        self.addCleanup(self.temp.cleanup)
        self.addCleanup(_reset_logging)
        # Point official-binary discovery at an empty directory so no Codex process is ever
        # spawned - and name this test's own Codex home, because `run --once` reaches the
        # Compatibility Registry's evaluator, which reads the home's schema even with no
        # engine. Unset, CODEX_HOME is %USERPROFILE%\.codex: the real one.
        self.env = patch.dict(os.environ, {"LOCALAPPDATA": str(Path(self.temp.name) / "no-codex"),
                                           "CODEX_HOME": str(Path(self.temp.name) / "codex"),
                                           config.ENV_HOME: str(self.home)})
        self.env.start()
        self.addCleanup(self.env.stop)
        # Safety net: no CLI test may ever reach the real HKCU Run key. cmd_uninstall
        # deletes that value, so an unpatched call would wipe the user's autostart.
        self._winreg_guard = patch.object(startup, "_winreg", return_value=FakeWinreg())
        self._winreg_guard.start()
        self.addCleanup(self._winreg_guard.stop)
        # Same reason as the registry guard: `install` writes a real Start Menu entry
        # and `uninstall` deletes one, so an unguarded CLI test would edit the user's
        # actual Start Menu - and would shell out to PowerShell on every run.
        for name, result in (("install", True), ("uninstall", False)):
            guard = patch.object(shortcut, name, return_value=result)
            guard.start()
            self.addCleanup(guard.stop)

    def cli(self, *argv):
        return run_cli("--quiet", *argv)

    def test_install_enable_status_disable_cycle(self):
        code, out, _ = self.cli("install")
        self.assertEqual(code, 0)
        self.assertTrue((self.home / "config" / "state.sqlite").is_file())
        self.assertIn("not requested", out)
        code, out, _ = self.cli("enable")
        self.assertEqual(code, 0)
        self.assertIn("enabled", out)
        with Store(self.home / "config") as store:
            self.assertTrue(store.settings()["enabled"])
        code, out, _ = self.cli("status")
        self.assertEqual(code, 0)
        self.assertIn("ENABLED", out)
        self.assertIn("codex engine     : unavailable", out)
        code, out, _ = self.cli("disable")
        self.assertEqual(code, 0)
        with Store(self.home / "config") as store:
            self.assertFalse(store.settings()["enabled"])
        code, out, _ = self.cli("status")
        self.assertIn("auto-resume      : disabled", out)

    def test_thread_enable_disable_and_cancel(self):
        self.cli("enable", THREAD)
        with Store(self.home / "config") as store:
            self.assertTrue(store.thread_enabled(THREAD))
        self.cli("disable", THREAD)
        with Store(self.home / "config") as store:
            self.assertFalse(store.thread_enabled(THREAD))
        code, out, _ = self.cli("cancel", THREAD)
        self.assertEqual(code, 0)
        self.assertIn("cancelled", out)
        for bad in ("--last", THREAD.upper(), "not-a-uuid", THREAD + " & calc"):
            code, _, err = self.cli("cancel", "--", bad) if bad.startswith("-") else self.cli("cancel", bad)
            self.assertEqual(code, 1, bad)
            self.assertIn("canonical UUID", err)

    def test_switching_a_conversation_off_tells_the_editions_plug_and_switching_it_on_does_not(self):
        """As the Dashboard's switch tells it (control/actions.py): so what the plug holds there ends too (H5)."""
        from antigravity_auto_resume import edition
        from antigravity_auto_resume.domain.plug import Plug
        told = []

        class Told(Plug):
            def conversation_off(self, thread_id):
                told.append(thread_id)
        with patch.object(edition, "plug", lambda paths: Told()):
            self.cli("enable", THREAD)
            self.assertEqual(told, [])
            self.cli("disable", THREAD)
            self.cli("cancel", THREAD)
        self.assertEqual(told, [THREAD, THREAD])

    def test_pending_lists_records_and_json(self):
        code, out, _ = self.cli("pending")
        self.assertEqual(code, 0)
        self.assertIn("no pending", out)
        with Store(self.home / "config") as store:
            store.register({"thread_id": THREAD, "turn_id": "0a1b2c3d-0002-7000-8000-000000000002",
                            "completed_at": 1788628349.0, "started_at": 1788627820.0, "ordinal": 1,
                            "interruption_id": "a" * 64, "reset_at": 1788645827.0,
                            "limit_type": "codex:primary_hint", "uncertain": True}, 1788628400.0)
        code, out, _ = self.cli("pending")
        self.assertIn(THREAD, out)
        self.assertIn("waiting_reset", out)
        self.assertIn(logbook.format_local(1788645827), out)
        code, out, _ = self.cli("pending", "--json")
        self.assertIn('"state": "waiting_reset"', out)
        self.assertNotIn("marker", out)

    def test_lookback_setting_persisted_and_validated(self):
        code, _, _ = self.cli("enable", "--lookback-hours", "2")
        self.assertEqual(code, 0)
        self.assertEqual(config.load_settings(config.Paths(self.home))["detection_lookback_hours"], 2.0)
        code, _, err = self.cli("enable", "--lookback-hours", "99999")
        self.assertEqual(code, 1)
        self.assertEqual(config.load_settings(config.Paths(self.home))["detection_lookback_hours"], 2.0)
        (self.home / "config" / "settings.json").write_text("{not json", encoding="utf-8")
        self.assertEqual(config.load_settings(config.Paths(self.home))["detection_lookback_hours"],
                         settings.DEFAULTS["detection_lookback_hours"])

    def test_command_line_edit_leaves_the_other_settings_alone(self):
        # The command line, the settings window and the Codex skill share one file. A
        # front end that names one field and rewrites the rest silently discards
        # whatever the others saved, which is invisible until recovery stops happening.
        paths = config.Paths(self.home)
        config.update_settings(paths, {"recover_timeout": False, "notify_starting": False,
                                       "max_recovery_attempts": 9})
        self.cli("enable", "--lookback-hours", "3")
        stored = config.load_settings(paths)
        self.assertEqual(stored["detection_lookback_hours"], 3.0)
        self.assertIs(stored["recover_timeout"], False)
        self.assertIs(stored["notify_starting"], False)
        self.assertEqual(stored["max_recovery_attempts"], 9)

    def test_logs_command_and_rotation_setup(self):
        self.cli("enable")
        self.cli("disable")
        code, out, _ = self.cli("logs", "-n", "5")
        self.assertEqual(code, 0)
        self.assertIn("kill switch", out)
        handler_types = {type(h).__name__ for h in logging.getLogger(logbook.LOGGER_NAME).handlers}
        self.assertIn("RotatingFileHandler", handler_types)

    def test_run_once_without_engine_fails_closed(self):
        self.cli("enable")
        code, _, _ = self.cli("run", "--once")
        self.assertEqual(code, 1)
        text = (self.home / "logs" / "auto-resume.log").read_text(encoding="utf-8")
        self.assertIn("initialising Codex adapter failed", text)
        self.assertIn("no submission was made", text)
        self.assertTrue((self.home / "logs" / "errors.log").is_file())

    def test_the_watcher_loop_reads_only_this_tests_codex_home(self):
        """`run --once` reaches the Compatibility Registry's evaluator even with no engine,
        and it reads the Codex home's schema. With CODEX_HOME unset that home is the real
        %USERPROFILE%\\.codex, so this class names its own - and the read is replaced by a
        recorder here, so even a mistake in the environment opens nothing."""
        from antigravity_auto_resume.compat import probes as compat_probes
        homes = []

        def record(source):
            homes.append(os.path.normcase(str(source.home)))
            return {name: "UNAVAILABLE" for name in ("state_schema", "history_schema", "queue_schema",
                                                     "projection_table", "sessions_directory",
                                                     "lock_directory")}
        self.cli("enable")
        # Where the loop's evaluator calls it: compat/probes.py, through the module.
        with patch.object(compat_probes, "source_checks", side_effect=record):
            code, _, _ = self.cli("run", "--once")
        self.assertEqual(code, 1)
        self.assertTrue(homes, "the loop evaluated compatibility")
        scratch = os.path.normcase(str(Path(self.temp.name).resolve()))
        for home in homes:
            self.assertTrue(home.startswith(scratch + os.sep), home)

    def test_uninstall_removes_only_owned_files(self):
        self.cli("install")
        self.cli("enable")
        keep = self.home / "config" / "user-note.txt"
        keep.write_text("keep me", encoding="utf-8")
        # Both calls must stay inside the registry patch: cmd_uninstall deletes the
        # HKCU Run value, so an unpatched call would wipe the real user's autostart.
        with patch.object(startup, "_winreg", return_value=FakeWinreg()):
            code, out, _ = self.cli("uninstall")
            self.assertEqual(code, 0)
            self.assertFalse((self.home / "config" / "state.sqlite").exists())
            self.assertFalse((self.home / "logs" / "auto-resume.log").exists())
            self.assertTrue(keep.exists(), "unknown files are never deleted")
            code, out, _ = self.cli("uninstall")
        self.assertEqual(code, 0)
        self.assertIn("nothing", out)

    def test_a_power_stop_from_a_toast_writes_the_stop_and_raises_the_stopped_toast(self):
        """v0.6.12: Windows starts `activate` with the countdown toast's stop URI. It reaches
        stop_power_countdown with the toast's actor through notifier.activate - the card's branch - so the
        stop is written for the watcher to end that batch skipped, and the notice that the PC stays on is
        raised as a toast. A nonce of a batch that is over, or one that is not a nonce, changes nothing."""
        import json
        import time as clock
        from antigravity_auto_resume import notify, poweraction
        paths = config.Paths(self.home)
        paths.ensure()
        now = clock.time()
        nonce = "0123456789abcdef"
        armed = {"nonce": nonce, "action": "shut_down", "after": "any_end", "repeat": "always",
                 "grace_seconds": 300, "armed_at": now - 60, "since": now - 60, "carried": [], "stop_at": None}
        paths.power_action_file.write_text(json.dumps(
            {"format": poweraction.FORMAT, "armed": armed, "shown": None, "last": None}), encoding="utf-8")
        raised = []
        with patch.object(notify, "show", lambda title, body, **options: raised.append(title) or True),                 patch.object(Store, "cancel_interruption") as cancel:
            for uri in (notify.power_stop_uri("f" * 16), "antigravity-auto-resume:power-stop?n=" + nonce.upper()):
                with self.subTest(uri=uri):
                    code, _, _ = self.cli("activate", uri)
                    self.assertEqual(code, 1)
                    self.assertIsNone(json.loads(paths.power_action_file.read_text(encoding="utf-8"))["armed"]["stop_at"])
            self.assertEqual(raised, [])
            code, _, _ = self.cli("activate", notify.power_stop_uri(nonce))
        self.assertEqual(code, 0)
        stop = json.loads(paths.power_action_file.read_text(encoding="utf-8"))["armed"]["stop_at"]
        self.assertIsInstance(stop, float)
        self.assertEqual(raised, [notify.l10n.message("toast_power_stopped")])
        cancel.assert_not_called()
        text = (self.home / "logs" / "auto-resume.log").read_text(encoding="utf-8")
        self.assertIn("power action stopped from a notification", text)
        self.assertIn("named a batch that is over", text)
        self.assertNotIn(nonce, text)

    def test_stop_without_watcher(self):
        code, out, _ = self.cli("stop")
        self.assertEqual(code, 0)
        self.assertIn("no running watcher", out)


class ConfinementTests(unittest.TestCase):
    """Owned directories/files must never escape the home via a link or NTFS junction."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.home = self.root / "home"
        self.outside = self.root / "outside"
        self.outside.mkdir()
        self.home.mkdir()
        self.addCleanup(self.temp.cleanup)

    def _make_junction(self, link: Path, target: Path) -> bool:
        # mklink /J needs no administrator rights; skip if it is unavailable.
        if sys.platform != "win32":
            return False
        result = subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(target)],
                                capture_output=True, encoding="locale", errors="replace")
        return result.returncode == 0 and link.exists()

    def test_confined_detects_junction_escape(self):
        paths = config.Paths(self.home)
        self.assertTrue(paths.confined(self.home / "config"))
        junction = self.home / "config"
        if not self._make_junction(junction, self.outside):
            self.skipTest("could not create a junction on this platform")
        self.assertFalse(paths.confined(junction))
        with self.assertRaises(config.ConfigError):
            paths.ensure()

    def test_owned_log_files_ignores_junctioned_logs_dir(self):
        # A logs dir that is a junction to an outside folder must yield NO deletable files,
        # so uninstall can never remove an unrelated user file that happens to match.
        (self.outside / "errors.log").write_text("someone else's file", encoding="utf-8")
        logs = self.home / "logs"
        if not self._make_junction(logs, self.outside):
            self.skipTest("could not create a junction on this platform")
        paths = config.Paths(self.home)
        self.assertEqual(paths.owned_log_files(), [])

    def test_settings_temp_is_unique_and_errors_are_wrapped(self):
        paths = config.Paths(self.home)
        paths.ensure()
        config.save_settings(paths, {"detection_lookback_hours": 3.0})
        self.assertEqual(config.load_settings(paths)["detection_lookback_hours"], 3.0)
        # No fixed-name temp is left behind, and an atomic-replace failure raises ConfigError.
        self.assertEqual(list(paths.state_dir.glob("settings.*.tmp")), [])
        with patch.object(config.os, "replace", side_effect=OSError("boom")):
            with self.assertRaises(config.ConfigError):
                config.save_settings(paths, {"detection_lookback_hours": 4.0})
        self.assertEqual(list(paths.state_dir.glob("settings.*.tmp")), [], "temp cleaned up on failure")


class UninstallSafetyTests(unittest.TestCase):
    """Uninstall must delete ONLY files this tool created, and never while a watcher runs."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.home = Path(self.temp.name) / "home"
        self.addCleanup(self.temp.cleanup)
        self.addCleanup(_reset_logging)
        self.env = patch.dict(os.environ, {"LOCALAPPDATA": str(Path(self.temp.name) / "no-codex"),
                                           config.ENV_HOME: str(self.home)})
        self.env.start()
        self.addCleanup(self.env.stop)
        # Safety net: no CLI test may ever reach the real HKCU Run key. cmd_uninstall
        # deletes that value, so an unpatched call would wipe the user's autostart.
        self._winreg_guard = patch.object(startup, "_winreg", return_value=FakeWinreg())
        self._winreg_guard.start()
        self.addCleanup(self._winreg_guard.stop)
        # Same reason as the registry guard: `install` writes a real Start Menu entry
        # and `uninstall` deletes one, so an unguarded CLI test would edit the user's
        # actual Start Menu - and would shell out to PowerShell on every run.
        for name, result in (("install", True), ("uninstall", False)):
            guard = patch.object(shortcut, name, return_value=result)
            guard.start()
            self.addCleanup(guard.stop)

    def cli(self, *argv):
        return run_cli("--quiet", *argv)

    def test_uninstall_refuses_directories_it_did_not_create(self):
        # A pre-existing config/ and logs/ that this tool never made: user files with
        # matching names must survive untouched.
        (self.home / "config").mkdir(parents=True)
        (self.home / "logs").mkdir(parents=True)
        victim_state = self.home / "config" / "state.sqlite"
        victim_log = self.home / "logs" / "errors.log"
        victim_state.write_text("someone else's database", encoding="utf-8")
        victim_log.write_text("someone else's log", encoding="utf-8")
        paths = config.Paths(self.home)
        self.assertFalse(paths.owns(paths.state_dir))
        self.assertEqual(paths.owned_state_files(), [])
        self.assertEqual(paths.owned_log_files(), [])
        with patch.object(startup, "_winreg", return_value=FakeWinreg()):
            code, out, _ = self.cli("uninstall")
        self.assertEqual(code, 0)
        self.assertTrue(victim_state.exists(), "a file we never created must never be deleted")
        self.assertTrue(victim_log.exists())
        self.assertIn("no provenance marker", out)

    def test_a_purge_takes_the_advanced_editions_directory_only_while_it_carries_the_marker(self):
        """v0.6.11: config/advanced/ is the advanced edition's own, and core knows none of its
        files, so the marker in it vouches for them all (config.owned_advanced_files). A purge
        takes it whole; --keep-state keeps it; without the marker nothing in it is touched.
        No advanced package is needed for any of it: a standard installation that was once
        advanced purges it too."""
        for marked, flags, kept in ((True, (), False), (True, ("--keep-state",), True),
                                    (False, (), True)):
            with self.subTest(marked=marked, flags=flags):
                shutil.rmtree(self.home, ignore_errors=True)
                self.cli("install")
                paths = config.Paths(self.home)
                paths.advanced_dir.mkdir()
                left = paths.advanced_dir / "anything-it-wrote.sqlite"
                left.write_bytes(b"x")
                if marked:
                    (paths.advanced_dir / config.OWNER_MARKER).write_text(config.OWNER_TEXT, encoding="utf-8")
                code, out, _ = self.cli("uninstall", *flags)
                self.assertEqual(code, 0)
                self.assertEqual(left.exists(), kept)
                self.assertEqual(paths.advanced_dir.exists(), kept)
                if not marked:
                    self.assertIn("skipped %s" % paths.advanced_dir, out)

    def test_a_junction_in_place_of_the_advanced_directory_is_not_followed_even_inside_the_home(self):
        """A junction is no symbolic link to `is_symlink`, and one whose target is in the home
        is confined: to the home root, which claim_home marks, a purge took every file there,
        the root's own marker included. Any reparse point is a link here (config.is_link)."""
        self.cli("install")
        paths = config.Paths(self.home)
        self.assertTrue(paths.claim_home())
        notes = self.home / "users-notes.txt"
        notes.write_text("the person's own", encoding="utf-8")
        made = (subprocess.run(["cmd", "/c", "mklink", "/J", str(paths.advanced_dir), str(self.home)],
                               capture_output=True, encoding="locale", errors="replace") if sys.platform == "win32" else None)
        if made is None or made.returncode != 0:
            self.skipTest("could not create a junction here")
        self.assertEqual(paths.owned_advanced_files(), [])
        code, _, _ = self.cli("uninstall")
        self.assertEqual(code, 0)
        self.assertTrue(notes.exists(), "a file beside the home's marker is not the advanced state's")
        self.assertTrue((self.home / config.OWNER_MARKER).exists())
        self.assertTrue(config.is_link(paths.advanced_dir))

    def test_a_junction_in_place_of_config_or_logs_is_not_followed_even_inside_the_home(self):
        """The same, one level up. owns() - the gate on purging config/ and logs/ - still asked
        is_symlink(), so either as a junction to the home root was owned by the root's own
        marker, and the purge listed the root's marker and any file at the root named like a
        log or like settings.json. None of it is ours."""
        paths = config.Paths(self.home)
        self.assertTrue(paths.claim_home())
        victims = [self.home / "auto-resume.log", self.home / "settings.json",
                   self.home / config.OWNER_MARKER]
        for victim in victims[:2]:
            victim.write_text("the person's own", encoding="utf-8")
        for directory in (paths.logs_dir, paths.state_dir):
            made = (subprocess.run(["cmd", "/c", "mklink", "/J", str(directory), str(self.home)],
                                   capture_output=True, encoding="locale", errors="replace") if sys.platform == "win32" else None)
            if made is None or made.returncode != 0:
                self.skipTest("could not create a junction here")
        for directory in (paths.logs_dir, paths.state_dir):
            self.assertTrue(config.is_link(directory))
            self.assertFalse(paths.owns(directory))
        self.assertEqual((paths.owned_log_files(), paths.owned_state_files()), ([], []))
        code, _, _ = self.cli("uninstall")
        self.assertEqual(code, 0)
        for victim in victims:
            self.assertTrue(victim.exists(), victim.name)

    def test_uninstall_removes_only_marked_directories_contents(self):
        self.cli("install")
        paths = config.Paths(self.home)
        self.assertTrue(paths.owns(paths.state_dir), "install must leave a provenance marker")
        stranger = self.home / "logs" / "not-ours.txt"
        stranger.write_text("keep me", encoding="utf-8")
        with patch.object(startup, "_winreg", return_value=FakeWinreg()):
            code, _, _ = self.cli("uninstall")
        self.assertEqual(code, 0)
        self.assertFalse((self.home / "config" / "state.sqlite").exists())
        self.assertTrue(stranger.exists(), "unmatched names in our own dir are still left alone")

    def test_a_purge_takes_the_power_action_s_file_and_keep_state_keeps_it(self):
        """v0.6.12: config/power-action.json is owned state (D10) - kept by the installer's ordinary
        uninstall, which keeps state, and taken with the rest by a purge."""
        for flags, kept in (((), False), (("--keep-state",), True)):
            with self.subTest(flags=flags):
                shutil.rmtree(self.home, ignore_errors=True)
                self.cli("install")
                paths = config.Paths(self.home)
                paths.power_action_file.write_text(
                    '{"format": "antigravity-auto-resume/power-action/1", "armed": null, "shown": null, "last": null}',
                    encoding="utf-8")
                left = paths.state_dir / "power-action.4242.tmp"
                left.write_text("{}", encoding="utf-8")
                with patch.object(startup, "_winreg", return_value=FakeWinreg()):
                    code, _, _ = self.cli("uninstall", *flags)
                self.assertEqual(code, 0)
                self.assertEqual(paths.power_action_file.exists(), kept)
                self.assertEqual(left.exists(), kept)

    def test_an_uninstall_that_keeps_the_state_says_which_edition_it_took_away(self):
        """v0.6.16 (K2, as the owner amended it on 2026-10-18): the program goes and config/ stays, so the uninstall
        notes which edition it removed, for the installer to tell the same edition coming back from an entry into the
        advanced edition. A purge leaves no note, and the next install takes the note away once it is read."""
        from antigravity_auto_resume import edition
        from antigravity_auto_resume.domain.plug import Edition
        paths = config.Paths(self.home)
        for which in Edition:
            with self.subTest(which):
                shutil.rmtree(self.home, ignore_errors=True)
                self.cli("install")
                with patch.object(edition, "name", return_value=which):
                    code, _, _ = self.cli("uninstall", "--keep-state")
                self.assertEqual(code, 0)
                self.assertEqual(paths.edition_left_file.read_text(encoding="ascii"), which.value + "\n")
                self.assertEqual(list(paths.state_dir.glob("edition-left.*.tmp")), [])
                self.cli("install")
                self.assertFalse(paths.edition_left_file.exists(), "a later install took an old note for the last word")
        self.cli("uninstall", "--keep-state")
        self.assertTrue(paths.edition_left_file.exists())
        code, _, _ = self.cli("uninstall")
        self.assertEqual(code, 0)
        self.assertFalse(paths.edition_left_file.exists(), "a purge left the note behind")

    def test_uninstall_aborts_when_watcher_state_is_unknown(self):
        self.cli("install")
        app = App(config.Paths(self.home), console=False, enable_logging=False)
        for probe, label in ((None, "unknown"), (True, "running")):
            with patch.object(App, "watcher_running", return_value=probe), \
                 patch.object(startup, "_winreg", return_value=FakeWinreg()):
                code, out, _ = self.cli("uninstall")
            self.assertEqual(code, 1, label)
            self.assertIn("uninstall aborted", out)
            self.assertTrue((self.home / "config" / "state.sqlite").exists(),
                            "state must survive an aborted uninstall (%s)" % label)
        del app

    def test_an_aborted_uninstall_removes_no_registration_either(self):
        """"Aborted before removing anything" has to mean anything.

        The check used to run *after* the autostart value, the notification identity,
        the Start Menu entry and the toast handler had already been deleted. State did
        survive, so the message was true of state and of nothing else - and what the
        user was left with was an installation that still ran, still had pending
        recoveries, and could no longer start at sign-in or draw a notification.
        """
        self.cli("install")
        app = App(config.Paths(self.home), console=False, enable_logging=False)
        for probe, label in ((None, "unknown"), (True, "running")):
            with patch.object(App, "watcher_running", return_value=probe), \
                 patch.object(startup, "_winreg", return_value=FakeWinreg()), \
                 patch.object(startup, "uninstall") as run_key, \
                 patch.object(startup, "unregister_aumid") as aumid, \
                 patch.object(startup, "uninstall_protocol") as protocol, \
                 patch.object(shortcut, "uninstall") as start_menu:
                code, out, _ = self.cli("uninstall")
            self.assertEqual(code, 1, label)
            for name, spy in (("autostart", run_key), ("notification identity", aumid),
                              ("protocol handler", protocol), ("start menu entry", start_menu)):
                spy.assert_not_called()
        del app

    def test_uninstall_keeps_a_notification_identity_that_is_not_ours(self):
        """The AUMID and the Start Menu shortcut are per-user singletons.

        Both live at fixed locations, so a second copy of this tool overwrites them
        rather than adding its own. The autostart and the protocol handler have always
        been ownership-checked for exactly that reason; these two were not, so
        uninstalling a checkout silenced the released installation's notifications while
        leaving it running - measured, by doing it.
        """
        self.cli("install")
        elsewhere = str(Path(self.temp.name) / "other-install" / "antigravity-auto-resume.ico")
        with patch.object(App, "watcher_running", return_value=False), \
             patch.object(startup, "_winreg", return_value=FakeWinreg()), \
             patch.object(startup, "aumid_registration",
                          return_value={"DisplayName": "Antigravity Auto Resume", "IconUri": elsewhere}), \
             patch.object(startup, "unregister_aumid") as aumid, \
             patch.object(shortcut, "uninstall") as start_menu:
            code, out, _ = self.cli("uninstall")
        self.assertEqual(code, 0)
        aumid.assert_not_called()
        start_menu.assert_not_called()
        self.assertIn("different installation", out)

    def test_uninstall_removes_a_notification_identity_that_is_ours(self):
        self.cli("install")
        ours = str(self.home / "antigravity-auto-resume.ico")
        with patch.object(App, "watcher_running", return_value=False), \
             patch.object(startup, "_winreg", return_value=FakeWinreg()), \
             patch.object(startup, "aumid_registration",
                          return_value={"DisplayName": "Antigravity Auto Resume", "IconUri": ours}), \
             patch.object(startup, "unregister_aumid", return_value=True) as aumid, \
             patch.object(shortcut, "uninstall", return_value=True) as start_menu:
            code, _, _ = self.cli("uninstall")
        self.assertEqual(code, 0)
        aumid.assert_called_once()
        start_menu.assert_called_once()


class WatcherLoopTests(unittest.TestCase):
    def test_transient_adapter_failure_does_not_end_the_watcher(self):
        # A codex.exe probe failure at logon (antivirus scan, in-progress update) must
        # defer the tick and retry, not terminate the watcher for the whole session.
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.addCleanup(_reset_logging)
        home = Path(temp.name)
        # The Codex home and the engine directory are the test's own: the compatibility
        # check that runs every tick reads Codex's schema, and it must read this one.
        scratch = {"LOCALAPPDATA": str(home / "none"), "CODEX_HOME": str(home / "codex")}
        with patch.dict(os.environ, scratch):
            app = App(config.Paths(home), console=False)
        ticks = []
        attempts = {"n": 0}

        class OneTickEngine:
            def tick(self_inner):
                ticks.append(1)

        def flaky_engine(store, **kwargs):
            attempts["n"] += 1
            if attempts["n"] < 3:
                raise config.ConfigError("codex binary temporarily unavailable")
            return OneTickEngine()

        stops = iter([False, False, False, True])
        # Without a wake event the loop waits on the stop event alone, which is what
        # this test drives. No notification-area icon is started inside a test run.
        with patch.dict(os.environ, scratch), \
             patch.object(App, "engine", side_effect=flaky_engine), \
             patch.object(App, "wake_event", side_effect=AdapterError("unavailable")), \
             patch.object(App, "_start_tray", return_value=None), \
             patch.object(App, "mutex"), patch.object(App, "stop_event") as stop_event:
            stop_event.return_value.__enter__.return_value.wait.side_effect = lambda s: next(stops)
            code = app.run(once=False, poll=5)
        self.assertEqual(code, 0, "the watcher survived the transient failures")
        self.assertGreaterEqual(attempts["n"], 3, "engine construction was retried")
        self.assertTrue(ticks, "it eventually ticked once the adapter recovered")
        # With no engine the watcher still says why, and says it without guessing.
        self.assertTrue(app.paths.compat_report_file.is_file())
        self.assertEqual(app.engine_state(), "unknown")

    def test_a_row_from_a_newer_version_hands_the_watcher_over(self):
        """A newer version that changed the state under a running watcher leaves rows this
        one cannot read. The watcher exits with EXIT_SCHEMA_NEWER, so the launcher starts
        the installed version, and only for that: any other store failure in a tick is
        recorded and the watcher carries on.

        What decides is the error's type. A plain StoreError that merely says "record schema"
        is an ordinary failure: the watcher used to match those words in the message, which a
        reworded message, or another error that happened to contain them, would have
        changed."""
        from antigravity_auto_resume.app import EXIT_OK, EXIT_SCHEMA_NEWER
        from antigravity_auto_resume.store import StateFromNewerVersion
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.addCleanup(_reset_logging)
        home = Path(temp.name)
        scratch = {"LOCALAPPDATA": str(home / "none"), "CODEX_HOME": str(home / "codex")}
        with patch.dict(os.environ, scratch):
            app = App(config.Paths(home), console=False)

        def newer_rows(store):
            store.register({"thread_id": THREAD, "turn_id": "0a1b2c3d-0002-7000-8000-000000000002",
                            "completed_at": 110.0, "started_at": 105.0, "ordinal": 2,
                            "interruption_id": "a" * 64, "reset_at": 150.0,
                            "limit_type": "codex.primary", "uncertain": True}, 111.0)
            with contextlib.closing(sqlite3.connect(app.paths.state_dir / "state.sqlite")) as db:
                db.execute("ALTER TABLE interruptions ADD COLUMN from_a_newer_version TEXT")
                db.commit()
            store.all_records()

        def other_failure(store):
            raise StoreError("State transaction failed")

        def newer_state(store):
            raise StateFromNewerVersion("newer schema")

        def the_words_alone(store):
            raise StoreError("Invalid record schema")

        for tick, expected in ((newer_rows, EXIT_SCHEMA_NEWER), (other_failure, EXIT_OK),
                               (newer_state, EXIT_SCHEMA_NEWER), (the_words_alone, EXIT_OK)):
            with self.subTest(tick=tick.__name__):
                for leftover in app.paths.state_dir.glob("state.sqlite*"):
                    leftover.unlink()

                def engine(store, **kwargs):
                    return type("Engine", (), {"tick": lambda self_inner: tick(store)})()

                with patch.dict(os.environ, scratch), \
                     patch.object(App, "engine", side_effect=engine), \
                     patch.object(App, "wake_event", side_effect=AdapterError("unavailable")), \
                     patch.object(App, "_start_tray", return_value=None), \
                     patch.object(App, "mutex"), patch.object(App, "stop_event"):
                    self.assertEqual(app.run(once=True), expected)

    def test_poll_interval_survives_store_read_failure(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)       # runs AFTER _reset_logging (LIFO): file handle freed first
        self.addCleanup(_reset_logging)
        with patch.dict(os.environ, {"LOCALAPPDATA": str(Path(temp.name) / "none")}):
            app = App(config.Paths(temp.name), console=False)

        class BadStore:
            def settings(self):
                raise StoreError("database is locked")

        # A transient store failure must fall back to a safe default, never propagate.
        self.assertEqual(app._poll_interval(BadStore(), None), DEFAULT_POLL)
        # An explicit --poll bypasses the store entirely and is clamped.
        self.assertEqual(app._poll_interval(BadStore(), 7), 7)
        self.assertEqual(app._poll_interval(BadStore(), 999999), 3600)


class StartupTests(unittest.TestCase):
    def test_install_is_idempotent_and_uninstall_clean(self):
        fake = FakeWinreg()
        with patch.object(startup, "_winreg", return_value=fake):
            command = startup.command_line(Path("C:/x/src/auto_resume.py"), Path("C:/x"), Path("C:/py/pythonw.exe"))
            # Assert the parsed argv, not the exact quoting: quotes are added only where needed.
            self.assertEqual(_split_command(command),
                             ["C:\\py\\pythonw.exe", "C:\\x\\src\\auto_resume.py", "--home", "C:\\x", "run"])
            self.assertTrue(startup.install(command))
            self.assertFalse(startup.install(command))
            self.assertEqual(len(fake.values), 1)
            self.assertEqual(startup.current_value(), command)
            self.assertTrue(startup.uninstall())
            self.assertFalse(startup.uninstall())
            self.assertIsNone(startup.current_value())

    def test_registered_command_always_pins_the_effective_home(self):
        # With ANTIGRAVITY_AUTO_RESUME_HOME set and no --home, the Run value must still carry
        # the home; otherwise the login watcher uses a different state DB and mutex.
        fake = FakeWinreg()
        with tempfile.TemporaryDirectory() as temp:
            home = Path(temp) / "envhome"
            with patch.dict(os.environ, {"LOCALAPPDATA": str(Path(temp) / "none"),
                                         config.ENV_HOME: str(home)}), \
                    patch.object(startup, "_winreg", return_value=fake):
                code, out, _ = run_cli("--quiet", "install", "--startup")
                self.assertEqual(code, 0)
                registered = fake.values[startup.VALUE_NAME][0]
            self.assertIn("--home", registered)
            self.assertIn(str(home.resolve()), registered)
            _reset_logging()

    def test_command_line_survives_a_trailing_backslash_home(self):
        # A drive-root home must not let the closing quote be escaped, which would
        # swallow the `run` subcommand.
        command = startup.command_line(Path("C:/x/src/auto_resume.py"), Path("D:/"), Path("C:/py/pythonw.exe"))
        parsed = _split_command(command)
        self.assertEqual(parsed[-1], "run")
        self.assertIn("--home", parsed)
        self.assertEqual(parsed[parsed.index("--home") + 1].rstrip("\\"), "D:")

    def test_cli_install_startup_registers_once(self):
        fake = FakeWinreg()
        with tempfile.TemporaryDirectory() as temp, \
                patch.dict(os.environ, {"LOCALAPPDATA": str(Path(temp) / "none")}), \
                patch.object(startup, "_winreg", return_value=fake):
            code, out, _ = run_cli("--quiet", "--home", temp, "install", "--startup")
            self.assertEqual(code, 0)
            self.assertIn("registered", out)
            code, out, _ = run_cli("--quiet", "--home", temp, "install", "--startup")
            self.assertIn("already registered", out)
            self.assertEqual(len(fake.values), 1)
            self.assertIn("run", fake.values[startup.VALUE_NAME][0])
            _reset_logging()


class LogbookTests(unittest.TestCase):
    def test_render_messages_are_static_and_safe(self):
        self.assertEqual(logbook.render(THREAD, "loaded", None), "thread %s: loaded" % THREAD)
        text = logbook.render(THREAD, "waiting_for_loaded_thread", "notLoaded")
        self.assertIn("notLoaded", text)
        self.assertIn("waiting until user opens this thread in ChatGPT app", text)
        # The engine passes untrusted values as the `detail` argument; it must never leak.
        self.assertNotIn("secret", logbook.render(THREAD, "usageLimitExceeded_detected", None, "secret prompt text"))
        self.assertIn("unknown-time", logbook.render(THREAD, "reset_expected", None, "not-a-number"))
        self.assertNotIn("evil", logbook.render("evil\nthread", "loaded", None))
        stamp = logbook.render(THREAD, "reset_expected", None, "1788645827")
        self.assertIn(logbook.format_local(1788645827), stamp)

    def test_format_local_uses_windows_local_timezone(self):
        text = logbook.format_local(1788645827)
        self.assertRegex(text, r"\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2} [+-]\d{2}:\d{2}")
        import datetime as dt
        expected = dt.datetime.fromtimestamp(1788645827).strftime("%Y-%m-%d %H:%M:%S")
        self.assertTrue(text.startswith(expected))


class DiscoveryTests(unittest.TestCase):
    def test_discovery_requires_single_compatible_binary(self):
        # The folder's empty codex.exe files are fresh programs: something that looks at those as they appear (an
        # antivirus scan, busiest while an install runs on the PC) can still hold one as the folder goes, and a cleanup
        # that raises is an ERROR here, of a test whose checks all passed. The variable that names a build would be this
        # machine's, read before LOCALAPPDATA is.
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
            bin_dir = Path(temp) / "OpenAI" / "Codex" / "bin"
            with patch.dict(os.environ, {"LOCALAPPDATA": temp}, clear=False):
                os.environ.pop(config.ENV_CODEX_EXE, None)
                with self.assertRaises(config.ConfigError):
                    config.discover_codex_exe(None, lambda p: None)
                for name in ("aaaa", "bbbb"):
                    (bin_dir / name).mkdir(parents=True)
                    (bin_dir / name / "codex.exe").write_bytes(b"")

                def only_a(path):
                    if "aaaa" not in str(path):
                        raise RuntimeError("unsupported")

                self.assertEqual(config.discover_codex_exe(None, only_a).name, "codex.exe")
                self.assertIn("aaaa", str(config.discover_codex_exe(None, only_a)))
                with self.assertRaises(config.ConfigError):
                    config.discover_codex_exe(None, lambda p: None)  # two compatible -> ambiguous
                explicit = bin_dir / "bbbb" / "codex.exe"
                self.assertEqual(config.discover_codex_exe(str(explicit), lambda p: None), explicit.resolve())
                with self.assertRaises(config.ConfigError):
                    config.discover_codex_exe(str(bin_dir / "missing.exe"), lambda p: None)

    def test_a_refusal_names_the_checks_that_failed_and_no_version(self):
        """When no build passes, the message says which engine check refused each one, by
        its reason code, and repeats nothing else an exception said. It names no version:
        none has been required to match since v0.2.0, and the Compatibility Registry that
        replaced the pin never requires one either. A build named explicitly is refused by
        its check's own error, which is the check's code."""
        refusals = {"aaaa": AdapterError("unsupported_codex_location"),
                    "bbbb": AdapterError("codex_binary_unavailable"),
                    "cccc": RuntimeError("C:\\Users\\someone\\codex.exe could not be read")}

        def refuse(path):
            raise refusals[path.parent.name]

        with tempfile.TemporaryDirectory() as temp:
            bin_dir = Path(temp) / "OpenAI" / "Codex" / "bin"
            for name in refusals:
                (bin_dir / name).mkdir(parents=True)
                (bin_dir / name / "codex.exe").write_bytes(b"")
            with patch.dict(os.environ, {"LOCALAPPDATA": temp}, clear=False):
                with self.assertRaises(config.ConfigError) as caught:
                    config.discover_codex_exe(None, refuse)
                with self.assertRaises(AdapterError) as named:
                    config.discover_codex_exe(str(bin_dir / "bbbb" / "codex.exe"), refuse)
        message = str(caught.exception)
        self.assertIn("(check_failed, codex_binary_unavailable, unsupported_codex_location)", message)
        self.assertIn("`codex --version`", message)
        self.assertNotIn("someone", message)
        self.assertNotRegex(message, r"\d+\.\d+", "a version pin in the refusal")
        self.assertEqual(str(named.exception), "codex_binary_unavailable")


class EntryPointTests(unittest.TestCase):
    """The documented command has to work with the interpreter that actually ships.

    The embeddable Python in the release replaces sys.path from its own `._pth` file,
    which turns off the usual "the script's directory is importable" rule. So the entry
    point sets the path itself, and this runs it the way the README tells a person to -
    from an unrelated working directory, with nothing on PYTHONPATH.
    """

    ENTRY = Path(__file__).resolve().parents[1] / "src" / "auto_resume.py"

    def test_it_runs_with_no_pythonpath_from_an_unrelated_directory(self):
        environment = dict(os.environ)
        environment.pop("PYTHONPATH", None)
        with tempfile.TemporaryDirectory() as elsewhere:
            completed = subprocess.run(
                [sys.executable, str(self.ENTRY), "--help"],
                capture_output=True, encoding="utf-8", errors="replace", timeout=120,
                cwd=elsewhere, env=environment)
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertIn("usage", completed.stdout.lower())

    def test_it_puts_its_own_package_first(self):
        # Prepended, not appended: an unrelated `antigravity_auto_resume` earlier on the path
        # would otherwise decide which engine runs.
        text = self.ENTRY.read_text(encoding="utf-8")
        self.assertIn("sys.path.insert(0,", text)


class CommandQuotingTests(unittest.TestCase):
    r"""Every command written to the registry, checked against the real parser.

    These exist because the previous tests only round-tripped: they parsed a command
    back and compared the arguments, which passes whether or not anything is quoted.
    The defect they missed is that `subprocess.list2cmdline` quotes only tokens that
    contain a space, so an installation under a path without one produced a completely
    unquoted Run value - and the same command under `C:\Users\Example User\...` is read
    as the program `C:\Users\Example`, so the watcher never starts at sign-in.

    `_split_command` is CommandLineToArgvW itself on Windows, which is what actually
    parses these, so agreement with it is the property worth asserting.
    """

    AWKWARD = [
        r"C:\Users\Example User\.antigravity-auto-resume\runtime\pythonw.exe",
        r"D:\ ",
        "D:\\",
        r"C:\a\b",
        'has"quote',
        r"trailing\\",
        "plain",
        "",
    ]

    def test_quoting_agrees_with_the_windows_parser(self):
        # Never in first position: CommandLineToArgvW parses argv[0] by different rules
        # - it is the program name, so backslashes there are not escape characters and a
        # round trip through that slot proves nothing about the quoting of the rest.
        for value in self.AWKWARD:
            with self.subTest(value=value):
                command = " ".join([startup.quote_argument("prog.exe"),
                                    startup.quote_argument(value),
                                    startup.quote_argument("run")])
                self.assertEqual(_split_command(command), ["prog.exe", value, "run"])

    def test_every_argument_is_quoted(self):
        command = startup.command_line(Path(r"C:\home\watcher-launcher.py"), Path(r"C:\home"),
                                       launcher=Path(r"C:\py\pythonw.exe"))
        for token in command.split(" "):
            self.assertTrue(token.startswith('"') and token.endswith('"'), command)

    def test_a_home_with_a_space_still_names_the_right_program(self):
        # The failure this whole class exists for.
        launcher = Path(r"C:\Users\Example User\.antigravity-auto-resume\runtime\pythonw.exe")
        script = Path(r"C:\Users\Example User\.antigravity-auto-resume\watcher-launcher.py")
        argv = _split_command(startup.command_line(script, None, launcher=launcher))
        self.assertEqual(argv[0], str(launcher))
        self.assertEqual(argv[1], str(script))
        self.assertEqual(argv[-1], "run")

    def test_a_trailing_backslash_does_not_swallow_the_next_argument(self):
        # The original reason list2cmdline was used; the replacement must keep it.
        argv = _split_command(startup.command_line(Path(r"C:\a\entry.py"), Path("D:\\"),
                                                   launcher=Path(r"C:\py\pythonw.exe")))
        self.assertIn("--home", argv)
        self.assertEqual(argv[argv.index("--home") + 1], "D:\\")
        self.assertEqual(argv[-1], "run")

    def test_the_protocol_handler_is_quoted_and_keeps_its_placeholder(self):
        command = startup.protocol_command_line(Path(r"C:\Users\Example User\a\entry.py"),
                                                Path(r"C:\Users\Example User\a"),
                                                launcher=Path(r"C:\py\pythonw.exe"))
        self.assertTrue(command.endswith(' "%1"'))
        argv = _split_command(command)
        self.assertEqual(argv[0], r"C:\py\pythonw.exe")
        self.assertEqual(argv[-1], "%1")
        self.assertIn("activate", argv)

    def test_ownership_still_recognises_a_quoted_command(self):
        home = Path(r"C:\Users\Example User\.antigravity-auto-resume")
        command = startup.command_line(home / "watcher-launcher.py", None,
                                       launcher=home / "runtime" / "pythonw.exe")
        self.assertTrue(startup.belongs_to(command, home))


class DoctorProtocolCheckTests(unittest.TestCase):
    """`doctor` notices when the notification button has nowhere to go.

    The button is a registered URL protocol. If its target has moved or was a temporary
    directory that no longer exists, pressing it silently does nothing, and until now
    nothing in the product would have mentioned it.
    """

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        # Registered after the directory, so it runs before it: doctor opens a log file,
        # and Windows will not delete a directory while a handle is still open in it.
        self.addCleanup(_reset_logging)
        self.home = Path(self.temp.name)
        # doctor looks at the Codex home (its writer-lock directory, and the compatibility
        # check) and lists the engine directory: both are this test's own, never the real ones.
        scratch = patch.dict(os.environ, {"LOCALAPPDATA": str(self.home / "no-codex"),
                                          "CODEX_HOME": str(self.home / "codex")})
        scratch.start()
        self.addCleanup(scratch.stop)

    def doctor(self, registered):
        from antigravity_auto_resume import cli
        args = cli.build_parser().parse_args(["--home", str(self.home), "--quiet", "doctor"])
        out = io.StringIO()
        backend = MagicMock()
        backend.codex_exe = "codex.exe"
        backend.engine_version = "0.0.0"
        backend.engine_verified = True
        backend.app_identity.return_value = None
        with patch.object(cli.App, "backend", return_value=backend), \
             patch.object(cli.App, "watcher_running", return_value=False), \
             patch.object(cli.App, "source", return_value=MagicMock()), \
             patch.object(cli.startup, "protocol_value", return_value=registered), \
             contextlib.redirect_stdout(out):
            cli.cmd_doctor(args)
        return out.getvalue()

    def test_a_missing_target_is_reported(self):
        gone = self.home / "gone" / "watcher-launcher.py"
        command = startup.protocol_command_line(gone, self.home,
                                                launcher=Path(r"C:\py\pythonw.exe"))
        report = self.doctor(command)
        self.assertIn("its target is missing", report)
        self.assertIn("re-run install", report)

    def test_a_present_target_is_reported_as_registered(self):
        script = self.home / "watcher-launcher.py"
        script.write_text("# launcher" + chr(10), encoding="utf-8")
        command = startup.protocol_command_line(script, self.home,
                                                launcher=Path(r"C:\py\pythonw.exe"))
        report = self.doctor(command)
        self.assertIn("notification action: registered", report)
        self.assertNotIn("target is missing", report)

    def test_no_registration_is_reported_too(self):
        self.assertIn("not registered", self.doctor(None))


if __name__ == "__main__":
    unittest.main()
