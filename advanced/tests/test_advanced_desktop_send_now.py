"""Send now through the production runtime and the real engine's claim path."""
from __future__ import annotations

from unittest import TestCase
from unittest.mock import patch

from antigravity_auto_resume import config
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.store import Store
from antigravity_auto_resume.domain.plug import Surface, guard
from antigravity_auto_resume_advanced import runtime
from antigravity_auto_resume_advanced.control import sendnow
from antigravity_auto_resume_advanced.plug import AdvancedPlug
from antigravity_auto_resume_advanced.registry import offered_registry
from tests import test_antigravity_engine as simulated


class DesktopSendNowTests(TestCase):
    def setup_engine(self, classifier):
        fixture = simulated.AntigravityEngineIntegrationTests()
        self.addCleanup(fixture.doCleanups)
        self.sim, _, source, self.backend, engine, self.now, _ = fixture._make_harness(
            classifier=classifier, sim_backend=simulated.LiveUsageBackend)
        paths = config.Paths(self.sim.home.parent / "product")
        paths.ensure()
        self.store = Store(paths.state_dir, migrate=False)
        self.addCleanup(self.store.close)
        self.store.set_enabled(True, self.now[0])
        self.engine = Engine(self.store, source, self.backend, clock=lambda: self.now[0], options=engine.options)
        with patch.object(runtime, "REGISTRY", offered_registry(paths.home)):
            self.plug = AdvancedPlug(paths, desktop=True, clock=lambda: self.now[0])
            self.rt = self.plug.runtime
        self.addCleanup(self.rt.state.close)
        self.engine.plug = guard(self.plug)
        definition = self.rt.registry.get("send_now")
        result = self.rt.arming.arm(definition.id, state="armed", revision=definition.revision,
                                    generation=self.rt.state.meta()["generation"], acknowledged_version=None,
                                    actor="dashboard")
        self.assertTrue(result["done"], result)
        self.sim.add_conversation(simulated.CONV_GEMINI, steps=[
            {"type": "USER_INPUT", "step_index": 1, "created_at": simulated._iso(simulated.BASE_TIME - 5),
             "model": "gemini-example", "status": "DONE"},
            {"type": "ERROR_MESSAGE", "step_index": 2, "created_at": simulated._iso(simulated.BASE_TIME),
             "error": "busy", "status": "ERROR"},
        ])
        self.engine.tick()
        self.row, = self.store.all_records()

    def request(self):
        with patch.object(sendnow, "wake", return_value=True):
            return self.plug.surface(Surface.BRIDGE, {"command": "advanced-send-now",
                "argument": {"interruption_id": self.row["interruption_id"]}})

    def test_meter_and_send_now_share_one_live_read(self):
        self.setup_engine(simulated._server_classifier)
        definition = self.rt.registry.get("usage_meter")
        result = self.rt.arming.arm(definition.id, state="armed", revision=definition.revision,
                                    generation=self.rt.state.meta()["generation"], acknowledged_version=None,
                                    actor="dashboard")
        self.assertTrue(result["done"], result)
        self.backend.answer = simulated._usage_json(0.1, self.now[0] + 3600)
        self.backend.usage()
        self.assertTrue(self.request()["done"])
        self.now[0] += 1
        self.engine.tick()
        self.assertEqual(len(self.backend.sent), 1)
        self.assertEqual(len(self.backend.runs), 1)
        meter = self.plug.surface(Surface.TRAY, {})["meter"]
        self.assertEqual(meter["notices"][0]["bucket"], "gemini")

    def test_persons_request_moves_one_wait_forward_and_spends_once(self):
        self.setup_engine(simulated._server_classifier)
        self.backend.answer = simulated._usage_json(0.9, self.now[0] + 3600)
        self.backend.usage()  # complete the synthetic async reading
        self.assertTrue(self.request()["done"])
        self.now[0] += 1
        self.engine.tick()
        self.assertLess(self.now[0], self.row["next_retry_at"])
        self.assertEqual(len(self.backend.sent), 1)
        self.engine.tick()
        self.assertEqual(len(self.backend.sent), 1)
        spent = self.rt.state.override(self.row["interruption_id"], "send_now")
        self.assertIsNotNone(spent["used_at"])

    def test_a_request_waits_for_the_reading_it_asks_for(self):
        """A reading from before the failure opens nothing; the request is kept, and goes with the next one."""
        self.setup_engine(simulated._server_classifier)
        self.backend.answer = simulated._usage_json(0.9, self.now[0] + 3600)
        self.now[0] -= 60
        self.backend.usage()
        self.now[0] += 60
        self.assertTrue(self.request()["done"])
        self.now[0] += 1
        self.engine.tick()
        self.assertEqual(self.backend.sent, [])
        for _ in range(4):
            self.now[0] += 5
            self.engine.tick()
        self.assertLess(self.now[0], self.row["next_retry_at"])
        self.assertEqual(len(self.backend.sent), 1)
        self.assertEqual(len(self.backend.runs), 2)

    def test_requests_cannot_pass_a_reset_and_missing_window_holds(self):
        self.setup_engine(simulated._sim_classifier)
        self.assertEqual(self.request()["refusal"], "waiting_reset")
        self.assertIsNone(self.rt.state.override(self.row["interruption_id"], "send_now"))
        self.now[0] = self.row["reset_at"] + 1
        self.assertTrue(self.request()["done"])
        self.backend.answer = b'{"command":{"data":{"groups":[{"buckets":[{"id":"gemini-weekly","window":"weekly","remaining_fraction":1}]}]}}}'
        self.backend.usage()
        self.engine.tick()
        self.assertEqual(self.backend.sent, [])

    def test_another_pool_cannot_open_the_wait(self):
        self.setup_engine(simulated._server_classifier)
        self.backend.answer = simulated._usage_json(0.9, self.now[0] + 3600).replace(b"gemini-", b"3p-")
        self.backend.usage()
        self.assertTrue(self.request()["done"])
        self.now[0] += 1
        self.engine.tick()
        self.assertEqual(self.backend.sent, [])
