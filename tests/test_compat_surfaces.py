"""Where the Desktop's compatibility facts show, and what must never reach them.

Until the runtime switch this module held the Codex Compatibility Registry's surfaces: the bridge's
`compat-import` and `compat-refresh`, `compat --import`, the counts others report, the refresh the bootstrap makes
and the bundled data the release carries. The registry left the standard edition with the Codex adapters (it is
the advanced edition's alone, advanced/tests/test_compat.py and its neighbours), and what is held here is what the
standard edition still shows: the bridge's `compatibility` and the command line's `compat` read the Antigravity
Desktop's home and relay, MCP's `get_status` carries them without a local path, and no MCP tool, no command and
no setting a model may change can refresh, import or fetch anything.
"""
from __future__ import annotations

import contextlib
import io
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)
import srcscan  # noqa: E402
from antigravity_auto_resume import config, control, controlcli, diagnostics, mcpserver, settings  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]


class Home(unittest.TestCase):
    """A scratch installation home and a scratch Desktop home no Antigravity ever wrote."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        self.paths = config.Paths(self.root / "home")
        self.paths.ensure()
        self.desktop = self.root / "desktop"
        guard = patch.dict(os.environ, {"ANTIGRAVITY_HOME": str(self.desktop)})
        guard.start()
        self.addCleanup(guard.stop)


class BridgeTests(Home):
    def setUp(self):
        super().setUp()
        self.control = control.Control(self.paths)
        for name, value in (("watcher_running", False), ("startup_enabled", False)):
            guard = patch.object(control.Control, name, return_value=value)
            guard.start()
            self.addCleanup(guard.stop)

    def dispatch(self, command, payload=None):
        return controlcli.dispatch(self.control, command, payload or {})

    def test_the_desktop_view_before_any_watcher_ran(self):
        reply = self.dispatch("compatibility")
        self.assertIs(reply["ok"], True)
        view = reply["compatibility"]
        self.assertEqual((view["relay"], view["relay_reachable"], view["identity"]), ("off", False, None))
        self.assertNotIn("capabilities", view)

    def test_the_desktop_view_ignores_a_saved_codex_report(self):
        """A `compatibility.json` an older installation's watcher left is never read into the view."""
        report = {"format": "codex-auto-resume-compat-report/1", "capabilities": {"engine_present": {
            "state": "VERIFIED"}}, "engine": {"version": "codex-cli 0.155.0"}}
        self.paths.compat_report_file.write_text(json.dumps(report), encoding="utf-8")
        view = self.dispatch("compatibility")["compatibility"]
        self.assertFalse(view["relay_reachable"])
        self.assertNotIn("capabilities", view)
        self.assertNotIn("codex-cli", json.dumps(view))

    def test_a_live_request_is_validated(self):
        plain = self.dispatch("compatibility")["compatibility"]
        self.assertEqual(self.dispatch("compatibility", {"live": True})["compatibility"], plain)
        for bad in ("true", 1, None, []):
            self.assertIs(self.dispatch("compatibility", {"live": bad})["ok"], False, bad)

    def test_the_command_is_reachable_the_same_two_ways_and_the_registry_ones_are_gone(self):
        parser = controlcli.build_parser()
        self.assertIn("compatibility", controlcli.WITH_ARGUMENT)
        parser.parse_args(["compatibility"])
        for gone in ("compat-import", "compat-refresh"):
            with self.subTest(gone):
                self.assertNotIn(gone, controlcli.WITH_ARGUMENT)
                self.assertIs(self.dispatch(gone)["ok"], False)


class CommandLineTests(Home):
    def setUp(self):
        super().setUp()
        self.addCleanup(self._reset_logging)

    @staticmethod
    def _reset_logging():
        import logging
        logger = logging.getLogger("antigravity_auto_resume")
        for handler in list(logger.handlers):
            logger.removeHandler(handler)
            handler.close()

    def cli(self, *argv):
        from antigravity_auto_resume import cli
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = cli.main(["--home", str(self.paths.home), "--quiet", *argv])
        return code, out.getvalue()

    def test_compat_reads_the_desktop_home_and_relay(self):
        code, out = self.cli("compat")
        self.assertEqual(code, 0)
        self.assertIn("Antigravity home : " + str(self.desktop), out)
        self.assertIn("Desktop relay    : off", out)

    def test_compat_live_and_json(self):
        code, out = self.cli("compat", "--live", "--json")
        self.assertEqual(code, 0)
        self.assertEqual(json.loads(out), {"home": str(self.desktop), "relay": "off", "identity": None,
                                           "home_found": self.desktop.is_dir(), "relay_reachable": False,
                                           "app": None, "version": None, "agy_found": False})

    def test_compat_takes_no_registry_document(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            self.cli("compat", "--import", str(self.root / "d.json"))


class McpTests(Home):
    def setUp(self):
        super().setUp()
        self.control = control.Control(self.paths)
        for name, value in (("watcher_running", True), ("startup_enabled", False)):
            guard = patch.object(control.Control, name, return_value=value)
            guard.start()
            self.addCleanup(guard.stop)

    def call(self, name):
        line = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                           "params": {"name": name, "arguments": {}}}) + "\n"
        out = io.StringIO()
        mcpserver.Server(self.control, io.StringIO(line), out).serve()
        return json.loads(out.getvalue())["result"]

    def test_get_status_carries_desktop_facts_without_local_paths(self):
        status = self.call("get_status")["structuredContent"]
        summary = status["watcher"]["compatibility"]
        self.assertEqual(summary, status["desktop"])
        self.assertEqual(set(summary), {"home_found", "relay", "relay_reachable", "app", "version", "agy_found"})
        self.assertEqual((summary["relay"], summary["relay_reachable"]), ("off", False))
        for leak in ("codex-cli", str(self.paths.home), str(self.desktop)):
            self.assertNotIn(leak, json.dumps(status))

    def test_no_tool_can_refresh_or_import_registry_data(self):
        names = [tool["name"] for tool in mcpserver.TOOLS]
        self.assertFalse([name for name in names if re.search(r"compat|registry|refresh|import|fetch", name)])
        # Every file of the MCP server, however it is split...
        for path in srcscan.files_of("antigravity_auto_resume.mcpserver", "antigravity_auto_resume.mcp"):
            source = srcscan.read(path)
            for forbidden in ("compat-import", "compat-refresh", "run_refresh", "import_document",
                              "bootstrap.ps1"):
                self.assertNotIn(forbidden, source)
        # ...and the whole package: since the registry left, none of these words is anywhere in it, so
        # a refresh or an import brought back into any module is seen.
        for forbidden in ("compat-import", "run_refresh", "import_document", "bootstrap.ps1"):
            with self.subTest(forbidden):
                self.assertEqual(srcscan.holders(forbidden), set())
        # `compat-refresh` is still the CSS class of a help paragraph in the panel's assets, and nothing else.
        self.assertLessEqual({holder.split("/")[1] for holder in srcscan.holders("compat-refresh")}, {"mcp"})

    def test_no_experimental_setting_can_ever_be_offered_to_a_model(self):
        """M9, for v0.6.11's opt-ins. The schema is generated from the settings module, so a
        field in a user group would be exposed with no further review; this is the rule that
        stops that, written before any such field exists."""
        properties = mcpserver.settings_schema()["properties"]
        self.assertFalse([name for name in properties if name.startswith("experimental")])
        for entry in settings.describe():
            if entry["name"].startswith("experimental"):
                self.assertNotIn(entry.get("group"), mcpserver.USER_GROUPS, entry["name"])
                self.assertNotIn(entry["name"], mcpserver.PANEL_APPEARANCE)
        self.assertNotIn("windows", mcpserver.USER_GROUPS)
        self.assertNotIn("advanced", mcpserver.USER_GROUPS)

    def test_the_negative_rule_would_catch_a_leak(self):
        leaked = list(settings.describe()) + [{"name": "experimental_not_loaded_recovery",
                                               "group": "recovery", "type": "boolean"}]
        with patch.object(settings, "describe", return_value=leaked):
            properties = mcpserver.settings_schema()["properties"]
        self.assertIn("experimental_not_loaded_recovery", properties,
                      "the schema is generated, so the guard has to be the test above")



class DiagnosticsTests(Home):
    def test_the_bundle_carries_the_view_and_no_binding(self):
        ctl = control.Control(self.paths)
        with patch.object(control.Control, "watcher_running", return_value=False), \
             patch.object(control.Control, "startup_enabled", return_value=False), \
             patch.object(diagnostics, "_installation", return_value={}):
            bundle = diagnostics.collect(ctl)
        view = bundle["compatibility"]
        self.assertFalse(view["relay_reachable"])
        self.assertNotIn("identity", view)
        self.assertNotIn("home", view)
        text = json.dumps(view)
        self.assertNotIn(str(self.paths.home), text)
        self.assertNotIn(str(self.desktop), text)


class NetworkTests(unittest.TestCase):
    def test_the_compatibility_modules_import_no_networking_module(self):
        pattern = re.compile(r"^\s*(?:import|from)\s+(socket|ssl|http|urllib\.request|requests|"
                             r"httpx|aiohttp|ftplib|webbrowser)\b", re.M)
        # What is left of the compatibility modules - the Desktop's version and view - and every module of this
        # product they reach, lazily or not.
        reached = srcscan.closure("antigravity_auto_resume.compat", "antigravity_auto_resume.compatio")
        self.assertGreater(len(reached), 2, "the closure looks wrong")
        for module in sorted(reached):
            text = srcscan.read(srcscan.modules()[module])
            with self.subTest(module):
                self.assertIsNone(pattern.search(text), module)
                self.assertNotIn("Invoke-WebRequest", text)


if __name__ == "__main__":
    unittest.main()
