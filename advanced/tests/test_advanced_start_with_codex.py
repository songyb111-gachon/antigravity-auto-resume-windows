"""start-with-Codex: the first advanced capability, at P9 (control/codexstart.py).

Held here against the shipped definition and the shipped statement, not a test's own: that it is
off until armed, that armed it names a route and watched it only journals, that the route starts
the watcher through a windowless WMI create and reports the created pid, that it spends no
ceiling unit (it starts, it does not send), that a hook that raises trips it off, that MCP cannot
arm it, that arming touches only the advanced state, and that core carries the route out end to
end. Nothing here starts a real process or reaches WMI: `pwsh` is faked.

    PYTHONPATH=src python -m unittest discover -s advanced/tests
"""
from __future__ import annotations

from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

import advancedcase as ac  # noqa: E402
from advancedcase import ENGINE, THREAD, AdvancedCase  # noqa: E402
from antigravity_auto_resume import config, control, pwsh, startup  # noqa: E402
from antigravity_auto_resume.domain.plug import DEFER, Point  # noqa: E402
from antigravity_auto_resume_advanced import statement  # noqa: E402
from antigravity_auto_resume_advanced.control.codexstart import StartWithCodex  # noqa: E402
from antigravity_auto_resume_advanced.registry import Registry, REGISTRY
from antigravity_auto_resume_advanced.runtime import create_runtime
START_WITH_CODEX = REGISTRY.get("start_with_codex")  # noqa: E402
from antigravity_auto_resume_advanced.runtime import SENDING  # noqa: E402
from antigravity_auto_resume_advanced.vocabulary import (ArmingState, JournalCode, Measurement,  # noqa: E402
                                                   OffReason, Verdict)

CAP = "start_with_codex"
JOB_ENDS = {"in_job": True, "kill_on_close": True, "breakaway_ok": False, "silent_breakaway_ok": False}


class StartWithCodexCase(AdvancedCase):
    """A home whose only capability is the shipped start-with-Codex, its shipped statement, and a
    view and measurements on which it arms with no warning: engine_present COMPATIBLE on ENGINE,
    MW passed on ENGINE."""

    def setUp(self):
        super().setUp()
        self.catalogs = statement.CATALOGS
        self.compat = ac.view(state="COMPATIBLE", capability="engine_present", version=ENGINE)
        self.measured = {}

    def runtime(self, *definitions):
        if definitions == (START_WITH_CODEX,):
            made = create_runtime(self.paths, policy=lambda: self.policy, clock=lambda: self.now)
            self.addCleanup(made.state.close)
            return made
        return super().runtime(*definitions)

    def arm(self, runtime, capability=CAP, **changes):
        changes.setdefault("acknowledged_version", None)
        return super().arm(runtime, capability, **changes)

    def armed_runtime(self):
        runtime = self.runtime(START_WITH_CODEX)
        result = self.arm(runtime, CAP)
        self.assertTrue(result["done"], result)
        runtime.states(fresh=True)
        return runtime


class ArmingTests(StartWithCodexCase):
    def test_off_by_default_offers_no_route(self):
        runtime = self.runtime(START_WITH_CODEX)
        self.assertEqual(runtime.states()[CAP], ArmingState.OFF)
        self.assertIs(runtime.ask(Point.START_ROUTE, dict(JOB_ENDS)), DEFER)

    def test_armed_it_names_a_route_and_journals_that_it_acted(self):
        runtime = self.armed_runtime()
        route = runtime.ask(Point.START_ROUTE, dict(JOB_ENDS))
        self.assertIsInstance(route, StartWithCodex)
        self.assertTrue(callable(getattr(route, "start", None)))
        route.told("started")
        codes = [line["code"] for line in runtime.state.journal(capability=CAP)]
        self.assertIn(JournalCode.ACTED, codes)

    def test_watched_it_only_journals_would_have_and_offers_no_route(self):
        """ShadowNeverActs: watched, it is asked and its answer is written as what it would have
        done, but no route is handed back for core to carry out."""
        runtime = self.runtime(START_WITH_CODEX)
        self.assertTrue(self.arm(runtime, CAP, state="shadow")["done"])
        runtime.states(fresh=True)
        self.assertIs(runtime.ask(Point.START_ROUTE, dict(JOB_ENDS)), DEFER)
        codes = [line["code"] for line in runtime.state.journal(capability=CAP)]
        self.assertIn(JournalCode.WOULD_HAVE, codes)
        self.assertNotIn(JournalCode.ACTED, codes)


class RouteTests(StartWithCodexCase):
    def test_a_kill_on_close_job_has_no_escape_route(self):
        self.assertEqual(StartWithCodex(self.paths).start("unused"), {"code": "job_ends"})


class NoSpendTests(StartWithCodexCase):
    def test_it_spends_no_ceiling_unit_it_starts_it_does_not_send(self):
        """SpendBeforeSend has no hold on it: START_ROUTE is not a sending point, so asking the
        route acts without paying a unit, and no capability-day, conversation or global count moves."""
        runtime = self.armed_runtime()
        self.assertNotIn(Point.START_ROUTE, SENDING)     # the start route spends no unit
        runtime.ask(Point.START_ROUTE, dict(JOB_ENDS))
        self.assertEqual(runtime._acted, {})
        counts = runtime.state.spent(CAP, THREAD)
        self.assertEqual(set(counts.values()), {0})


class TripwireTests(StartWithCodexCase):
    def test_a_hook_that_raises_trips_it_off(self):
        runtime = self.armed_runtime()
        with patch.object(StartWithCodex, "start_route", side_effect=RuntimeError("boom")):
            self.assertIs(runtime.ask(Point.START_ROUTE, dict(JOB_ENDS)), DEFER)
        self.assertEqual(runtime.state.arming()[CAP]["state"], ArmingState.OFF)
        self.assertEqual(runtime.state.arming()[CAP]["reason"], OffReason.HOOK_EXCEPTION)


class McpTests(StartWithCodexCase):
    def test_mcp_cannot_arm_it_and_may_only_read_or_turn_it_off(self):
        """McpCannotArm: a model reaches list and disarm and nothing that turns it on; there is no
        arm tool at all, and a call that names one is not recognized."""
        from antigravity_auto_resume_advanced import surfaces
        from antigravity_auto_resume_advanced.vocabulary import McpTool
        runtime = self.armed_runtime()
        tools = {tool["name"] for tool in surfaces.mcp(runtime, {"request": "tools"})["tools"]}
        self.assertNotIn("arm_advanced_capability", tools)
        self.assertLessEqual(tools, set(McpTool))
        # The disarm tool turns it off from a model; nothing turns it on.
        reply = surfaces.mcp(runtime, {"request": "call", "tool": McpTool.DISARM_ADVANCED_CAPABILITY,
                                       "arguments": {"capability": CAP}})
        self.assertIn("data", reply)
        self.assertEqual(runtime.state.arming()[CAP]["state"], ArmingState.OFF)


class RegistryMetadataTests(StartWithCodexCase):
    def test_its_codes_are_every_outcome_core_tells_and_held(self):
        """v0.6.16-beta.3 (issue #31): what core made of a route it named is journalled in the
        capability's own codes, so each word core tells (control/codexstart.OUTCOMES, and "ended"
        for a watcher gone at once) is one of them, and so is `held`, for a start it did not name."""
        from antigravity_auto_resume.control import codexstart as core_start
        told = {word for _opening, word in core_start.OUTCOMES} | {"ended"}
        self.assertLessEqual(told, set(START_WITH_CODEX.codes))
        self.assertIn("held", START_WITH_CODEX.codes)
        self.assertEqual(START_WITH_CODEX.code("started"), "swc.started")

    def test_the_listing_marks_whether_a_capability_sends(self):
        """START_ROUTE is not a sending point, so start-with-Codex spends no unit and its ceilings
        never bind; a surface is told it does not send rather than shown a limit it will never
        meet. A capability that gates or sends is marked the other way."""
        swc = next(row for row in self.runtime(START_WITH_CODEX).arming.listing()["capabilities"] if row["id"] == CAP)
        self.assertIs(swc["sends"], False)
        (wake,) = self.runtime(ac.definition()).arming.listing()["capabilities"]
        self.assertIs(wake["sends"], True)


class EditionRoundTripTests(StartWithCodexCase):
    def test_arming_writes_only_to_the_advanced_state_the_standard_store_is_untouched(self):
        """EditionRoundTrip: start-with-Codex makes no record and sends nothing, so a standard
        installation opening this home's state finds exactly what standard would - here, none of
        it. Arming and asking the route write only advanced.sqlite; state.sqlite is never made."""
        runtime = self.armed_runtime()
        runtime.ask(Point.START_ROUTE, dict(JOB_ENDS))
        self.assertTrue((self.paths.advanced_dir / "advanced.sqlite").exists())
        self.assertFalse((self.paths.state_dir / "state.sqlite").exists(),
                         "the standard store was never opened")


def swc_codes(runtime):
    return [line["code"] for line in runtime.state.journal(capability=CAP)]


class NoWatcherReportTests(StartWithCodexCase):
    def test_no_compatibility_report_is_needed_to_start_the_watcher(self):
        runtime = self.armed_runtime()
        with patch.object(runtime.arming, "live_view", side_effect=AssertionError("legacy check")):
            self.assertIsInstance(runtime.start_route({"in_job": False}), StartWithCodex)
            self.assertIsNone(runtime.start_held())

    def test_nothing_armed_checks_nothing(self):
        runtime = self.runtime(START_WITH_CODEX)
        with patch.object(runtime.arming, "live_view", side_effect=AssertionError("legacy check")):
            self.assertIs(runtime.start_route({"in_job": False}), DEFER)
            self.assertIsNone(runtime.start_held())


class CoreCarryOutTests(StartWithCodexCase):
    def setUp(self):
        super().setUp()
        self.paths.ensure()
        (self.paths.home / "watcher-launcher.py").write_text("# launcher", encoding="utf-8")
        from antigravity_auto_resume_advanced.plug import AdvancedPlug
        self.rt = self.runtime(START_WITH_CODEX)
        plug = AdvancedPlug(self.paths)
        plug._runtime = self.rt
        self.layer = control.Control(self.paths, plug=plug)
        self.running = self.enterContext(patch.object(control.Control, "watcher_running", return_value=False))
        self.installing = self.enterContext(patch("antigravity_auto_resume.windows.install_in_progress", return_value=False))
        self.context = self.enterContext(patch("antigravity_auto_resume.windows.process_context", return_value={"in_job": False}))
        self.launch = self.enterContext(patch.object(control.Control, "_launch_watcher",
                                                   return_value=type("P", (), {"pid": 4242})()))
        self.enterContext(patch.object(pwsh, "run", side_effect=AssertionError("no WMI")))

    def on(self):
        self.assertTrue(self.arm(self.rt, CAP)["done"])

    def test_off_and_shadow_do_not_launch(self):
        self.assertTrue(self.layer.start_for_codex().endswith("; off"))
        self.assertTrue(self.arm(self.rt, CAP, state="shadow")["done"])
        self.layer.start_for_codex()
        self.launch.assert_not_called()

    def test_detached_launch_and_already_running(self):
        self.on()
        self.assertIn("started pid 4242", self.layer.start_for_codex())
        self.launch.assert_called_once_with(0, launcher_only=True, on_its_own=True)
        self.running.return_value = True
        self.assertIn("already running", self.layer.start_for_codex())
        self.launch.assert_called_once()
        self.assertIn("swc.started", swc_codes(self.rt))
        self.assertEqual(self.rt.state.samples(CAP)["running"], 1)

    def test_pause_install_unknown_job_and_policy_refuse(self):
        from antigravity_auto_resume import managed
        self.on()
        self.layer.set_enabled(False)
        self.assertIn("paused", self.layer.start_for_codex())
        self.layer.set_enabled(True)
        self.installing.return_value = True
        self.assertIn("installation", self.layer.start_for_codex())
        self.installing.return_value = False
        for context in (JOB_ENDS, {"in_job": None}):
            self.context.return_value = context
            self.assertIn("held (job)", self.layer.start_for_codex())
        self.context.return_value = {"in_job": False}
        with patch.object(control.Control, "managed", return_value=managed.Managed(disable_auto_resume=True)):
            self.assertIn("held (policy)", self.layer.start_for_codex())
        self.launch.assert_not_called()

    def test_clean_stop_is_respected_until_a_new_desktop_lifetime(self):
        from antigravity_auto_resume.antigravity.source import AntigravitySource
        self.on()
        self.layer.set_enabled(True)
        from antigravity_auto_resume.store import Store
        # Stand in for the core's finished watcher heartbeat.
        with patch.object(Store, "watcher_status", return_value={"end_mark": "clean", "ended_at": 200}), \
                patch.object(AntigravitySource, "_desktop_state", return_value=(True, 100)) as desktop:
            self.assertIn("held (stopped)", self.layer.start_for_codex())
            self.launch.assert_not_called()
            desktop.return_value = (True, 300)
            self.assertIn("started pid 4242", self.layer.start_for_codex())


if __name__ == "__main__":
    unittest.main()
