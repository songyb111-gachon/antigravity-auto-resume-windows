"""Only the refusal boundary and offline comparisons. Never run an installer here."""
from contextlib import ExitStack, closing, redirect_stdout
import io
import json
import os
from pathlib import Path
import sqlite3
import sys
import tempfile
import unittest
from unittest.mock import patch

import live_setup as live


class GuardTests(unittest.TestCase):
    account = {"GITHUB_ACTIONS": "true", "RUNNER_ENVIRONMENT": "github-hosted",
               "USERPROFILE": "Example User", "LOCALAPPDATA": "local", "APPDATA": "roaming"}

    def refuse(self, *, missing=None, existing=None, key=None, overrides=None, error=False):
        env = {**self.account, **(overrides or {})}
        if missing:
            del env[missing]

        def path(p):
            if error:
                raise PermissionError
            return p == existing

        with ExitStack() as stack:
            enter = stack.enter_context
            enter(patch.dict(os.environ, env, clear=True))
            enter(patch.object(sys, "platform", "win32"))
            enter(patch.object(Path, "is_absolute", return_value=True))
            enter(patch.object(Path, "is_dir", return_value=True))
            enter(patch.object(live, "present", side_effect=path))
            enter(patch.object(live, "registry", side_effect=lambda k, v=None: "" if (k, v) == key else None))
            enter(redirect_stdout(io.StringIO()))
            forbidden = [enter(patch(name, side_effect=AssertionError(name))) for name in
                         ("live_setup.Road", "argparse.ArgumentParser", "subprocess.Popen", "os.mkdir",
                          "builtins.open", "io.open")]
            self.assertEqual(live.main(), 1)
            for operation in forbidden:
                operation.assert_not_called()

    def test_each_required_variable(self):
        for key in self.account:
            with self.subTest(key=key):
                self.refuse(missing=key)
        for key, value in (("GITHUB_ACTIONS", "false"), ("RUNNER_ENVIRONMENT", "self-hosted"),
                           ("ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME", "elsewhere")):
            with self.subTest(key=key):
                self.refuse(overrides={key: value})

    def test_each_folder_alone_including_unreadable(self):
        self.refuse(error=True)
        user = Path("Example User")
        for path in (user / ".antigravity-auto-resume", user / ".gemini", user / ".codex",
                     Path("local/Programs/Antigravity"), user / ".codex-auto-resume",
                     user / "Desktop" / live.LINK, Path("roaming") / live.MENU):
            with self.subTest(folder=path):
                self.refuse(existing=path)

    def test_each_registration_alone_even_when_empty(self):
        for key in ((live.APPS, None), (live.APPS + "Advanced", None), (live.PROTOCOL, None),
                    (live.RUN, live.NAME)):
            with self.subTest(key=key):
                self.refuse(key=key)

    def test_clean_snapshot_only(self):
        with patch.dict(os.environ, self.account, clear=True), patch.object(sys, "platform", "win32"), \
                patch.object(Path, "is_absolute", return_value=True), patch.object(Path, "is_dir", return_value=True), \
                patch.object(live, "present", return_value=False), patch.object(live, "registry", return_value=None):
            self.assertEqual(live.guard(), tuple(map(Path, ("Example User", "local", "roaming"))))


class Comparisons(unittest.TestCase):
    def setUp(self):
        scratch = Path(__file__).resolve().parents[1] / "target/scratch"
        scratch.mkdir(parents=True, exist_ok=True)
        tmp = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)

    def test_publication_needs_the_standard_pin_and_matching_bytes(self):
        archive = self.folder / "fixture.zip"
        archive.write_bytes(b"test")
        pin = live.digest(archive)
        self.assertFalse(live.pinned(archive, {"sha256": {}, "advanced": {"sha256": {"0.1.4": pin}}}))
        release = {"sha256": {"0.1.4": pin}}
        self.assertTrue(live.pinned(archive, release))
        archive.write_bytes(b"changed")
        self.assertFalse(live.pinned(archive, release))

    def test_distinct_ticks_of_one_watcher(self):
        previous = (42, "fake", 100)
        self.assertFalse(live.next_tick(previous, previous))
        self.assertFalse(live.next_tick(previous, (42, "new", 101)))
        self.assertFalse(live.next_tick(previous, (43, "fake", 101)))
        self.assertTrue(live.next_tick(previous, (42, "fake", 101)))

    def test_only_after_the_swap(self):
        journal = self.folder / "journal.json"
        for copied, moved, expected in ((True, [], False), (False, [{}], False), ("true", [{}], False),
                                        (True, [{}], True)):
            journal.write_bytes(json.dumps(dict(copied=copied, moved=moved)).encode("utf-8-sig"))
            self.assertEqual(live.swapped(journal), expected)

    def test_new_watcher_mark_and_records(self):
        file = self.folder / "state.sqlite"
        with closing(sqlite3.connect(file)) as db:
            db.executescript("""
                CREATE TABLE interruptions(interruption_id, state);
                INSERT INTO interruptions VALUES('made-up', 'recovered');
                CREATE TABLE events(event_id, code);
                INSERT INTO events VALUES(1, 'test');
                CREATE TABLE watcher_status(singleton, pid, session_id, last_tick_at);
                INSERT INTO watcher_status VALUES(1, 42, 'fake', 100);
                PRAGMA user_version=7;
                PRAGMA application_id=0x43410706;
            """)
            self.assertEqual(live.layout(file), live.LAYOUT)
            self.assertEqual(live.records(file), [("made-up", "recovered")])
            self.assertEqual(live.events(file), {(1, "test")})
            self.assertEqual(live.heartbeat(file), (42, "fake", 100))
            db.execute("PRAGMA application_id=0")
            self.assertNotEqual(live.layout(file), live.LAYOUT)

    def test_plugin_and_inventory(self):
        source, plugin = self.folder / "archive", self.folder / "plugin"
        sidecar = plugin / "sidecars/relay/sidecar.json"
        sidecar.parent.mkdir(parents=True)
        sidecar.write_bytes(b'{"env":{"ANTIGRAVITY_AUTO_RESUME_RELAY_HOME":"fake"}}')
        for name in ("plugin.json", "scripts/on_stop.py", "sidecars/relay/run_relay.py", "mcp/run_mcp.py",
                     "scripts/on_stop.exe", "mcp/run_mcp.exe", "sidecars/relay/relay.exe"):
            for directory in (source, plugin):
                (directory / name).parent.mkdir(parents=True, exist_ok=True)
                (directory / name).write_bytes(name.encode())
            if name == "mcp/run_mcp.py":
                self.assertTrue(live.matches(plugin, source, False, Path("fake")))
        self.assertFalse(live.matches(plugin, source, False, Path("fake")))
        self.assertTrue(live.matches(plugin, source, True, Path("fake")))
        self.assertFalse(live.matches(plugin, source, True, Path("other")))
        before = live.inventory(plugin)
        (plugin / "mcp/run_mcp.exe").write_bytes(b"other")
        self.assertNotEqual(before, live.inventory(plugin))
        self.assertFalse(live.matches(plugin, source, True, Path("fake")))

    def test_all_results_print_before_failure(self):
        checks = live.Checks(self.folder / "logs")
        with redirect_stdout(io.StringIO()) as output:
            checks.check("one", lambda: 1 / 0)
            checks.check("two", lambda: False)
            checks.finish()
            checks.check("three", lambda: True, must=True)
            checks.finish()
            self.assertTrue(checks.failed)
            checks.check("four", lambda: False, must=True)
            with self.assertRaises(RuntimeError):
                checks.finish()
        self.assertEqual(output.getvalue().splitlines(),
                         ["FAIL one (ZeroDivisionError)", "FAIL two", "PASS three", "FAIL four"])


if __name__ == "__main__":
    unittest.main()
