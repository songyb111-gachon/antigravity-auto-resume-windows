"""The offered meter shares the real Antigravity backend's quota cache."""
from __future__ import annotations

import json
from datetime import datetime, timezone
from unittest import TestCase
from unittest.mock import patch

from antigravity_auto_resume import config, notify
from antigravity_auto_resume.domain.plug import Surface, guard
from antigravity_auto_resume.antigravity import quota
from antigravity_auto_resume_advanced import runtime
from antigravity_auto_resume_advanced.plug import AdvancedPlug
from antigravity_auto_resume_advanced.registry import offered_registry
from tests import test_antigravity_engine as engine_tests


class DesktopMeterTests(TestCase):
    def setUp(self):
        fixture = engine_tests.AntigravityEngineIntegrationTests()
        self.addCleanup(fixture.doCleanups)
        sim, self.store, _, self.backend, self.engine, self.now, _ = fixture._make_harness(
            sim_backend=engine_tests.LiveUsageBackend)
        root = sim.home.parent / "product"
        with patch.object(runtime, "REGISTRY", offered_registry(root)):
            self.plug = AdvancedPlug(config.Paths(root), desktop=True, clock=lambda: self.now[0])
            self.rt = self.plug.runtime
        self.addCleanup(self.rt.state.close)
        self.engine.plug = guard(self.plug)

    def arm(self):
        definition = self.rt.registry.get("usage_meter")
        result = self.rt.arming.arm(definition.id, state="armed", revision=definition.revision,
                                    generation=self.rt.state.meta()["generation"], acknowledged_version=None,
                                    actor="dashboard", keep_on=True)
        self.assertTrue(result["done"], result)
        result = self.rt.arming.set_option(definition.id, "poll_minutes", 5,
                                           generation=self.rt.state.meta()["generation"], actor="dashboard")
        self.assertTrue(result["done"], result)

    def answer(self, missing=False):
        reset = datetime.fromtimestamp(self.now[0] + 3600, timezone.utc).isoformat()
        buckets = []
        for prefix, remaining in (("gemini", 0.1), ("3p", 0.6)):
            for window in ("5h", "weekly"):
                if missing and prefix == "gemini" and window == "5h":
                    continue
                buckets.append(dict(id=prefix + "-" + window, window=window, remaining_fraction=remaining,
                                    reset_time=reset))
        self.backend.answer = json.dumps({"command": {"data": {"groups": [{"buckets": buckets}]}}}).encode()

    def tick(self):
        self.engine.tick()
        self.engine.tick()  # the fake synchronous refresh is visible on the next look

    def shown(self):
        return self.plug.surface(Surface.TRAY, {}).get("meter", {})

    def test_its_reading_is_the_one_the_shared_file_and_the_status_server_say(self):
        """Both said no usage at all with the meter on and read: the watcher itself reads only for a recovery that is due."""
        from antigravity_auto_resume.control import Control
        from antigravity_auto_resume_advanced.control import remote
        from antigravity_auto_resume_advanced.engine import fleet
        self.answer()
        layer = Control(self.rt.paths, plug=self.plug)
        self.rt.paths.ensure()
        code = fleet.make(self.rt.paths)
        code.bind(self.rt._code_of(self.rt.registry.get("usage_meter"))._scoped)
        self.assertIsNone(remote.status_document(layer, self.now[0])["usage"])
        self.assertIsNone(code._status(self.now[0])["usage"])
        self.arm()
        self.tick()
        for document in (remote.status_document(layer, self.now[0]), code._status(self.now[0])):
            self.assertEqual({(window["bucket"], window["window_minutes"], round(window["used_percent"]))
                              for window in document["usage"]["windows"]},
                             {("gemini", 300, 90), ("gemini", 10080, 90), ("claude_gpt", 300, 40), ("claude_gpt", 10080, 40)})

    def test_off_does_not_read_and_on_reuses_the_engines_reader(self):
        self.answer()
        self.tick()
        self.assertEqual(self.backend.runs, [])
        self.arm()
        self.backend.usage()
        self.tick()
        self.assertEqual(len(self.backend.runs), 1)
        self.assertEqual({(w["bucket"], w["window_minutes"]) for w in self.shown()["windows"]},
                         {("gemini", 300), ("gemini", 10080), ("claude_gpt", 300), ("claude_gpt", 10080)})
        self.assertEqual({n["bucket"] for n in self.shown()["notices"]}, {"gemini"})
        self.assertEqual(len(self.shown()["notices"]), 2)
        self.now[0] += 299
        self.tick()
        self.assertEqual(len(self.backend.runs), 1)
        self.now[0] += 1
        self.tick()
        self.assertEqual(len(self.backend.runs), 2)

    def test_warning_is_per_pool_and_window_and_missing_reader_hides_values(self):
        self.arm()
        self.answer()
        self.tick()
        first = self.rt.state.meter()[("gemini", 300)]["warned_at"]
        self.now[0] += 300
        self.backend.answer = quota.QuotaUnavailable(quota.AGY_MISSING)
        self.tick()
        self.assertEqual(self.shown(), {})
        self.assertEqual(self.rt.state.meter()[("gemini", 300)]["warned_at"], first)
        self.assertFalse(self.backend.sent)

    def test_the_window_switch_leaves_both_pools_visible(self):
        self.arm()
        result = self.rt.arming.set_option("usage_meter", "window_five_hour", 2,
                                           generation=self.rt.state.meta()["generation"], actor="dashboard")
        self.assertTrue(result["done"], result)
        self.answer()
        self.tick()
        self.assertEqual(len(self.shown()["windows"]), 4)
        self.assertEqual([n["window_minutes"] for n in self.shown()["notices"]], [10080])
        self.assertIn("Gemini", repr(notify.near_limit_content(300, 90, None, bucket="gemini")))
