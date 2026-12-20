"""Capacity retry in the offered desktop runtime, alongside the meter and Send now."""
from __future__ import annotations

from unittest import TestCase
from unittest.mock import patch

from antigravity_auto_resume import config
from antigravity_auto_resume.domain.plug import Surface, guard, DEFER
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.store import Store
from antigravity_auto_resume_advanced import runtime
from antigravity_auto_resume_advanced.control import sendnow
from antigravity_auto_resume_advanced.plug import AdvancedPlug
from antigravity_auto_resume_advanced.registry import offered_registry
from tests import test_antigravity_engine as sim


class DesktopCapacityTests(TestCase):
    def setup_engine(self, reason, retry=420, others=()):
        fixture = sim.AntigravityEngineIntegrationTests()
        self.addCleanup(fixture.doCleanups)
        self.sim, _, source, self.backend, engine, self.now, _ = fixture._make_harness(
            sim_backend=sim.LiveUsageBackend)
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
        for capability in ("capacity_retry",) + others:
            definition = self.rt.registry.get(capability)
            result = self.rt.arming.arm(capability, state="armed", revision=definition.revision,
                                        generation=self.rt.state.meta()["generation"], acknowledged_version=None,
                                        actor="dashboard")
            self.assertTrue(result["done"], result)
        self.now[0] += 2
        self.sim.add_conversation(sim.CONV_GEMINI, steps=[
            {"type": "USER_INPUT", "step_index": 1, "created_at": sim._iso(self.now[0]-1),
             "model": "gemini-example", "status": "DONE"},
            {"type": "ERROR_MESSAGE", "step_index": 2, "created_at": sim._iso(self.now[0]),
             "error": "busy", "status": "ERROR"},
        ])
        fixture._real_stop(self.sim, 2, self.now[0], sim._step(step=2, code=503, reason=reason, retry=(retry, 0)))
        self.engine.tick()
        rows = self.store.all_records()
        self.row = rows[0] if rows else None

    def test_retry_info_and_confirmed_reasons(self):
        for reason in ("MODEL_CAPACITY_EXHAUSTED", "PREFILL_QUEUE_OVERLOADED"):
            with self.subTest(reason=reason):
                self.setup_engine(reason)
                admission = self.rt.state.admission(self.row["interruption_id"])
                self.assertEqual(admission["capability"], "capacity_retry")
                self.assertGreaterEqual(self.row["next_retry_at"]-self.row["detected_at"], 420)
                self.assertEqual(self.backend.sent, [])

    def test_other_error_is_not_admitted(self):
        self.setup_engine("OTHER")
        self.assertIsNone(self.row)  # This unclassified stop is never taken up.
        self.assertEqual(self.backend.sent, [])

    def test_meter_and_capacity_share_read_when_due(self):
        self.setup_engine("MODEL_CAPACITY_EXHAUSTED", others=("usage_meter",))
        self.now[0] = self.row["next_retry_at"]
        self.backend.answer = sim._usage_json(0.1, self.now[0]+3600)
        runs_before = len(self.backend.runs)
        self.backend.usage()
        self.engine.tick()
        self.assertEqual(len(self.backend.sent), 1)
        self.assertEqual(self.plug.surface(Surface.TRAY, {})["meter"]["notices"][0]["bucket"], "gemini")
        self.assertEqual(len(self.backend.runs)-runs_before, 1)

    def test_persons_request_and_capacity_pay_one_claim(self):
        self.setup_engine("MODEL_CAPACITY_EXHAUSTED", others=("send_now",))
        self.backend.answer = sim._usage_json(0.8, self.now[0]+3600)
        self.backend.usage()
        key = self.row["interruption_id"]
        with patch.object(sendnow, "wake", return_value=True):
            self.assertTrue(self.plug.surface(Surface.BRIDGE, {"command": "advanced-send-now",
                "argument": {"interruption_id": key}})["done"])
        self.now[0] += 1
        self.engine.tick()
        self.assertEqual(len(self.backend.sent), 1)
        self.assertIsNotNone(self.rt.state.override(key, "send_now")["used_at"])
        self.assertEqual(set(self.rt.state.payers(key, self.store.get(key)["last_claim_at"])),
                         {"capacity_retry", "send_now"})
        listing = {row["id"]: row for row in self.rt.arming.listing()["capabilities"]}
        for capability in ("capacity_retry", "send_now"):
            self.assertEqual(listing[capability]["interaction_keys"], ["page.pair.send_now_capacity"])
