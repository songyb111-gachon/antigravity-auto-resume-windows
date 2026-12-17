"""Where the Desktop's compatibility facts show, and what must never reach them.

Until the runtime switch this module held the Codex Compatibility Registry's surfaces: the bridge's
`compat-import` and `compat-refresh`, the counts others report, the refresh the bootstrap makes
and the bundled data the release carries. The registry left the standard edition with the Codex adapters (it is
the advanced edition's alone, advanced/tests/test_compat.py and its neighbours), and what is held here is what the
standard edition shows: the bridge's `compatibility` and the command line's `compat` read the Antigravity
Desktop's home and relay, and - since the maintainer's word of 2026-12-14 - the Desktop compatibility data's word for
its version (compat/desktopdata.py); MCP's `get_status` carries them without a local path. The data is refreshed
only through the bridge's `compat-refresh` and `compat-import` (the Diagnostics page's button, and the update check's
second request) and a person's `compat --import FILE`, as v0.6.26's was: no MCP tool and no setting a model may change can refresh, import or fetch it.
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
BUNDLED_SEQUENCE = json.loads((ROOT / "src" / "antigravity_auto_resume" / "data" / "antigravity_compat.json")
                              .read_text(encoding="utf-8"))["sequence"]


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
        # No Desktop found here, so no version to look up: unknown, never compatible (J13), by the bundled data.
        self.assertEqual(view["compatibility"], "UNKNOWN")
        self.assertEqual(view["compatibility_data"]["source"], "bundled")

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

    def test_the_commands_are_reachable_the_same_two_ways(self):
        parser = controlcli.build_parser()
        for command in ("compatibility", "compat-import", "compat-refresh"):
            with self.subTest(command):
                self.assertIn(command, controlcli.WITH_ARGUMENT)
                parser.parse_args([command])
        self.assertEqual(parser.parse_args(["compat-import", "--file", "x.json"]).file, "x.json")

    def test_an_import_names_a_file_or_is_refused(self):
        for payload in ({}, {"path": 3}, {"path": ""}):
            with self.subTest(payload=payload):
                self.assertIs(self.dispatch("compat-import", payload)["ok"], False)
        missing = self.dispatch("compat-import", {"path": str(self.root / "missing.json")})
        self.assertEqual(missing["result"]["imported"], False)
        self.assertEqual(missing["result"]["reason"], "unreadable")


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
                                           "app": None, "version": None, "version_source": "none",
                                           "agy_found": False,
                                           "compatibility": "UNKNOWN",
                                           "compatibility_data": {"source": "bundled", "sequence": BUNDLED_SEQUENCE},
                                           "reported": {"state": "unavailable", "reports": 0, "worked": 0,
                                                        "failed": 0, "neither": 0, "both": 0}})
        code, out = self.cli("compat")
        self.assertIn("compatibility    : UNKNOWN (data bundled #%d)" % BUNDLED_SEQUENCE, out)
        self.assertIn("reported         : -", out)
        # No Desktop executable running or in the default folder here: the version is unread, and says so.
        self.assertIn("Antigravity app  : unavailable (not found)", out)

    def test_compat_import(self):
        """`--import FILE`, v0.6.26's offline way to do what the Diagnostics refresh does: kept only if it passes, and
        a refusal names why and leaves the copy there was."""
        download = self.root / "data.json"
        data = {"format": "antigravity-auto-resume-desktop-compat/1", "sequence": BUNDLED_SEQUENCE + 1,
                "published": "2026-12-15", "default": "COMPATIBLE", "versions": {}}
        download.write_text(json.dumps(data), encoding="utf-8")
        code, out = self.cli("compat", "--import", str(download))
        self.assertEqual(code, 0)
        self.assertIn("imported compatibility data #%d" % (BUNDLED_SEQUENCE + 1), out)
        self.assertEqual(json.loads(self.paths.desktop_compat_file.read_text(encoding="utf-8")), data)
        self.assertIn("(data cache #%d)" % (BUNDLED_SEQUENCE + 1), self.cli("compat")[1])
        for content, reason in (("{", "not_json"), (json.dumps(dict(data, sequence=BUNDLED_SEQUENCE)), "rollback"),
                                (json.dumps(dict(data, evidence=[])), "invalid_field")):
            with self.subTest(reason):
                download.write_text(content, encoding="utf-8")
                code, out = self.cli("compat", "--import", str(download))
                self.assertEqual(code, 1)
                self.assertIn("refused: %s;" % reason, out)
                self.assertEqual(json.loads(self.paths.desktop_compat_file.read_text(encoding="utf-8")), data)
        code, out = self.cli("compat", "--import", str(self.root / "missing.json"))
        self.assertEqual((code, "refused: unreadable;" in out), (1, True))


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
        self.assertEqual(set(summary), {"home_found", "relay", "relay_reachable", "app", "version", "version_source",
                                        "agy_found", "compatibility", "compatibility_data"})
        self.assertEqual(set(summary["compatibility_data"]), {"source", "sequence"})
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
        # ...and the whole package: the Desktop data's refresh and import live in the bridge and the data's own
        # module and nowhere else, so a refresh or an import brought into any other module is seen.
        for forbidden in ("compat-import", "bootstrap.ps1"):
            with self.subTest(forbidden):
                self.assertLessEqual(srcscan.holders(forbidden),
                                     {"antigravity_auto_resume/controlcli.py", "antigravity_auto_resume/config.py",
                                      "antigravity_auto_resume/compat/desktopdata.py",
                                      # the reply shapes written as types, which no installation ships
                                      "antigravity_auto_resume/control/wire.py"})
        for forbidden in ("run_refresh", "import_document"):
            with self.subTest(forbidden):
                self.assertEqual(srcscan.holders(forbidden), set())
        # `compat-refresh` is the bridge's command (and its reply's type, control/wire.py), and the CSS class of a
        # help paragraph in the panel's assets.
        self.assertLessEqual({holder.split("/")[1] for holder in srcscan.holders("compat-refresh")},
                             {"mcp", "controlcli.py", "control"})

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

def counts_file(folder, *entries) -> Path:
    """A counts file of Reported's own format, in `folder`, holding `entries` (version, worked, failed, neither,
    both); the reports each adds up to follow from the counting rule."""
    from antigravity_auto_resume.compat import reported
    versions = [{"version": version, "reports": worked + failed - both + neither, "worked": worked,
                 "failed": failed, "neither": neither, "both": both}
                for version, worked, failed, neither, both in entries]
    path = Path(folder) / ("reported-%d.json" % len(list(Path(folder).glob("reported-*.json"))))
    path.write_text(json.dumps({"format": reported.FORMAT, "versions": versions}), encoding="utf-8")
    return path


def keys_anywhere(value) -> set:
    """Every key of every object in a parsed JSON value."""
    if isinstance(value, dict):
        return set(value).union(*(keys_anywhere(item) for item in value.values()))
    if isinstance(value, list):
        return set().union(*(keys_anywhere(item) for item in value))
    return set()


def leaves_anywhere(value) -> list:
    """Every value in a parsed JSON value that is neither an object nor a list."""
    if isinstance(value, dict):
        return [leaf for item in value.values() for leaf in leaves_anywhere(item)]
    if isinstance(value, list):
        return [leaf for item in value for leaf in leaves_anywhere(item)]
    return [value]


class ReportedTests(Home):
    """What others report, beside the Desktop version: on every view a person reads - the bridge's, the command
    line's, the diagnostics bundle's - and never in what a model reads. The Desktop's version is pinned the way a
    picture's capture pins it (compat/views.py STILL_DESKTOP), so no Desktop on this PC is asked."""

    VERSION = "2.38.0"

    def setUp(self):
        super().setUp()
        from antigravity_auto_resume.compat import reported, views
        self.reported = reported
        self.control = control.Control(self.paths)
        for name, value in (("watcher_running", True), ("startup_enabled", False)):
            guard = patch.object(control.Control, name, return_value=value)
            guard.start()
            self.addCleanup(guard.stop)
        pin = patch.dict(os.environ, {views.STILL_DESKTOP: self.VERSION})
        pin.start()
        self.addCleanup(pin.stop)
        self.folder = self.root / "counts"
        self.folder.mkdir()
        self.addCleanup(CommandLineTests._reset_logging)

    def counts(self, *entries):
        """Reported's counts are `entries` for as long as the test runs."""
        guard = patch.object(self.reported, "BUNDLED", counts_file(self.folder, *entries))
        guard.start()
        self.addCleanup(guard.stop)

    def view(self, **payload):
        return controlcli.dispatch(self.control, "compatibility", payload)["compatibility"]

    def cli(self, *argv):
        from antigravity_auto_resume import cli
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = cli.main(["--home", str(self.paths.home), "--quiet", *argv])
        return code, out.getvalue()

    def test_a_view_carries_the_counts_of_its_exact_version(self):
        self.counts((self.VERSION, 2, 1, 0, 1), ("2.37.0", 9, 9, 9, 0))
        view = self.view()
        self.assertEqual(view["version"], self.VERSION)
        self.assertEqual(view["reported"], {"state": "reported", "reports": 2, "worked": 2, "failed": 1,
                                            "neither": 0, "both": 1})
        self.assertEqual(self.view(live=True)["reported"], view["reported"], "a live request says the same")

    def test_each_state_it_can_be_in(self):
        self.counts(("2.37.0", 1, 0, 0, 0))
        self.assertEqual(self.view()["reported"]["state"], "none_yet", "counts, but none for this version")
        broken = self.folder / "broken.json"
        broken.write_bytes(b'{"format": "antigravity-auto-resume-reported/1", "versions": [{"version": 7}]}')
        with patch.object(self.reported, "BUNDLED", broken):
            self.assertEqual(self.view()["reported"]["state"], "rejected")
        with patch.object(self.reported, "BUNDLED", self.folder / "absent.json"):
            self.assertEqual(self.view()["reported"]["state"], "unavailable")

    def test_a_view_that_names_no_version_is_unavailable_whatever_is_filed(self):
        """No Desktop found: no version to look up, so `unavailable` with no counts - as the window says "-" for the
        version then - however many reports name some other version."""
        from antigravity_auto_resume.compat import probes, views
        self.counts((self.VERSION, 5, 5, 0, 5))
        with patch.dict(os.environ, {views.STILL_DESKTOP: ""}), \
             patch.object(probes, "find_desktop", return_value=probes.DesktopFound(None, probes.NONE)):
            view = self.view()
        self.assertIsNone(view["version"])
        self.assertEqual(view["reported"], dict.fromkeys(view["reported"], 0) | {"state": "unavailable"})

    def test_a_model_is_never_handed_it(self):
        """get_status carries the summary, codes only, with the same keys as before: no key anywhere in the reply is
        `reported`, and no count of anyone's reports is in it. The counts are looked for as values and inside every
        string, never as digits of the whole reply (a clock reading holds "333" by chance)."""
        self.counts((self.VERSION, 777, 555, 333, 111))
        line = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                           "params": {"name": "get_status", "arguments": {}}}) + "\n"
        out = io.StringIO()
        mcpserver.Server(self.control, io.StringIO(line), out).serve()
        status = json.loads(out.getvalue())["result"]["structuredContent"]
        self.assertNotIn("reported", keys_anywhere(status))
        self.assertEqual(set(status["watcher"]["compatibility"]), {
            "home_found", "relay", "relay_reachable", "app", "version", "version_source", "agy_found",
            "compatibility", "compatibility_data"})
        for leaf in leaves_anywhere(status):
            if isinstance(leaf, (int, float)) and not isinstance(leaf, bool):
                self.assertNotIn(leaf, (777, 555, 333, 111))
            elif isinstance(leaf, str):
                for count in ("777", "555", "333", "111"):
                    self.assertNotIn(count, leaf)

    def test_the_diagnostics_bundle_carries_it_with_no_binding(self):
        self.counts((self.VERSION, 2, 0, 1, 0))
        with patch.object(diagnostics, "_installation", return_value={}):
            bundle = diagnostics.collect(self.control)
        self.assertEqual(bundle["compatibility"]["reported"]["state"], "reported")
        self.assertNotIn("home", bundle["compatibility"])

    def test_compat_and_doctor_say_what_others_report_and_decide_nothing_by_it(self):
        """One line beside the version, saying it is others' reports and changes nothing - and it does not: every
        other line, and the exit code, are the same whatever the counts claim."""
        from antigravity_auto_resume.commands import status
        said = {}
        for name, entries in (("none_yet", ()), ("worked", ((self.VERSION, 1000, 0, 0, 0),)),
                              ("failed", ((self.VERSION, 0, 1000, 0, 0),)), ("both", ((self.VERSION, 3, 2, 1, 1),))):
            # The pinned Desktop is a running one with no relay, whose relay the check would wait for.
            with patch.object(self.reported, "BUNDLED", counts_file(self.folder, *entries)), \
                    patch.object(status, "RELAY_WAIT", 0.0):
                said[name] = (self.cli("doctor"), self.cli("compat"))
        lines = {name: [line for line in doctor[1].splitlines() + compat_[1].splitlines()
                        if line.startswith("reported ")] for name, (doctor, compat_) in said.items()}
        self.assertEqual(lines["none_yet"], ["reported         : none yet (others' reports; changes nothing)"] * 2)
        self.assertEqual(lines["failed"], ["reported         : worked 0, failed 1000, neither 0 "
                                           "(others' reports; changes nothing)"] * 2)
        self.assertEqual(lines["both"], ["reported         : worked 3, failed 2, neither 1, counted in both 1 "
                                         "(others' reports; changes nothing)"] * 2)
        rest = {name: ([line for line in doctor[1].splitlines() if not line.startswith("reported ")], doctor[0],
                       [line for line in compat_[1].splitlines() if not line.startswith("reported ")], compat_[0])
                for name, (doctor, compat_) in said.items()}
        for name in ("worked", "failed", "both"):
            self.assertEqual(rest[name], rest["none_yet"], name)

    def test_the_reported_line_says_the_dashboards_words_in_every_state(self):
        """One wording: the command line says what the Dashboard's row says - "could not be read" for counts that
        could not be read, with the same qualifier as the counts, and "-" where there is no version - never words
        of its own."""
        from antigravity_auto_resume.compat import probes, views

        def reported_lines(out):
            return [line for line in out.splitlines() if line.startswith("reported ")]

        with patch.dict(os.environ, {views.STILL_DESKTOP: ""}), \
             patch.object(probes, "find_desktop", return_value=probes.DesktopFound(None, probes.NONE)), \
             patch.object(self.reported, "BUNDLED", counts_file(self.folder, (self.VERSION, 1, 0, 0, 0))):
            self.assertEqual(reported_lines(self.cli("compat")[1]), ["reported         : -"])
        unreadable = self.folder / "reported-unreadable.json"
        unreadable.write_text("{}", encoding="utf-8")
        with patch.object(self.reported, "BUNDLED", unreadable):
            self.assertEqual(reported_lines(self.cli("compat")[1]),
                             ["reported         : could not be read (others' reports; changes nothing)"])
        english = json.loads((ROOT / "src" / "antigravity_auto_resume" / "locales" / "en.json")
                             .read_text(encoding="utf-8"))
        self.assertEqual((english["compat.reported.rejected"], english["compat.reported.none_yet"]),
                         ("could not be read", "none yet"))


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
