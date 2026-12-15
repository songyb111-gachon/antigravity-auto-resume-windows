"""Legacy multi-home settings (`codex_homes`, `home_suggestions`, `home_suggestions_dismissed`) are dropped on read
and refused as unknown on write.

Antigravity has one data folder per Windows user and no way to choose another, so the "Several homes" setting
and its suggestions were retired. A settings file written by an older version that still holds those three keys
must load cleanly with the keys dropped (never an error), while any write of them through `settings`, `Control`,
the bridge (`controlcli`), or MCP is refused as an unknown setting.
"""
from __future__ import annotations

import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
for entry in (str(Path(_HERE).parent / "src"), _HERE):
    if entry not in sys.path:
        sys.path.insert(0, entry)

from antigravity_auto_resume import config, control, controlcli, settings  # noqa: E402
from antigravity_auto_resume.control import ControlError  # noqa: E402
from antigravity_auto_resume.mcp import server as mcp_server  # noqa: E402

RETIRED_KEYS = ("codex_homes", "home_suggestions", "home_suggestions_dismissed")


class LegacyHomeSettingsTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.paths = config.Paths(self.root / "product")
        self.paths.ensure()
        self.control = control.Control(self.paths)
        for name, value in (("watcher_running", True), ("startup_enabled", False)):
            patcher = patch.object(control.Control, name, return_value=value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def test_retired_keys_are_absent_from_defaults_fields_and_schema(self):
        defaults = settings.defaults()
        described = {entry["name"] for entry in settings.describe()}
        for key in RETIRED_KEYS:
            with self.subTest(key=key):
                self.assertNotIn(key, settings.FIELDS)
                self.assertNotIn(key, defaults)
                self.assertNotIn(key, described)

    def test_settings_file_holding_retired_keys_loads_cleanly_and_drops_them(self):
        stored = {
            "config_version": settings.CONFIG_VERSION,
            "max_no_progress": 5,
            "codex_homes": [{"path": r"C:\Users\ExampleUser\.codex-work", "alias": "Work"}],
            "home_suggestions": False,
            "home_suggestions_dismissed": [r"C:\Users\ExampleUser\.codex-other"],
        }
        self.paths.settings_file.write_text(json.dumps(stored), encoding="utf-8")
        loaded = settings.load(self.paths.settings_file)
        self.assertEqual(loaded["max_no_progress"], 5)
        for key in RETIRED_KEYS:
            self.assertNotIn(key, loaded)
        # Also via Control.get_settings() and settings.kept() (strict read).
        kept = settings.kept(self.paths.settings_file)
        shown = self.control.get_settings()
        for key in RETIRED_KEYS:
            self.assertNotIn(key, kept)
            self.assertNotIn(key, shown)

    def test_settings_file_holding_malformed_retired_keys_still_loads_cleanly(self):
        stored = {
            "config_version": settings.CONFIG_VERSION,
            "codex_homes": "not-a-list",
            "home_suggestions": 42,
            "home_suggestions_dismissed": {"bad": True},
        }
        self.paths.settings_file.write_text(json.dumps(stored), encoding="utf-8")
        loaded = settings.load(self.paths.settings_file)
        for key in RETIRED_KEYS:
            self.assertNotIn(key, loaded)

    def test_writing_any_retired_key_is_refused_as_unknown_setting(self):
        payloads = {
            "codex_homes": [{"path": r"C:\Users\ExampleUser\.codex-work", "alias": "Work"}],
            "home_suggestions": False,
            "home_suggestions_dismissed": [r"C:\Users\ExampleUser\.codex-other"],
        }
        for key, value in payloads.items():
            with self.subTest(key=key):
                with self.assertRaises(settings.SettingsError) as err:
                    settings.validate_update({key: value})
                self.assertIn("unknown setting: " + key, str(err.exception))

                with self.assertRaises(ControlError) as ctrl_err:
                    self.control.update_settings({key: value})
                self.assertEqual(ctrl_err.exception.code, "request_failed")
                self.assertIn("unknown setting: " + key, str(ctrl_err.exception))

                reply = controlcli.dispatch(self.control, "update", {key: value})
                self.assertFalse(reply["ok"])
                self.assertIn("unknown setting: " + key, reply["error"])

                with self.assertRaises(ControlError) as mcp_err:
                    mcp_server.Server(self.control)._tool_update_settings({key: value})
                self.assertIn(key, str(mcp_err.exception))

    def test_restore_defaults_works_without_retired_home_keys(self):
        self.control.update_settings({"max_no_progress": 5})
        restored = self.control.restore_defaults()
        self.assertEqual(restored["max_no_progress"], settings.DEFAULTS["max_no_progress"])
        for key in RETIRED_KEYS:
            self.assertNotIn(key, restored)


if __name__ == "__main__":
    unittest.main()
