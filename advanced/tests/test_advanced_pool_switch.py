# ADVANCED-EDITION-CODE: in the advanced edition's tree, never the standard one's.
"""Continue with another model when a limit is reached (pool_switch): core promises and every pair.

Exercised against the real Engine, Store, AntigravitySource, CliSource, CliBackend, run_relay.py
and QuotaReader with fake `agy` and fake `agentapi`. Nothing real is started.
"""
from __future__ import annotations

from contextlib import closing, nullcontext
import importlib.util
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from unittest import TestCase
from unittest.mock import MagicMock, patch

from antigravity_auto_resume import config, managed, notifier
from antigravity_auto_resume.antigravity import paths, quota, relay, usage
from antigravity_auto_resume.antigravity.transport import AntigravityBackend
from antigravity_auto_resume.control import Control
from antigravity_auto_resume.domain import pools
from antigravity_auto_resume.domain.plug import DEFER, NULL, Point, Surface, guard
from antigravity_auto_resume.domain.power_vocabulary import PowerTasks
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.runtime.app import App
from antigravity_auto_resume.store import Store
from antigravity_auto_resume_advanced import pairs, policy, runtime
from antigravity_auto_resume_advanced.control import remote, sendnow
from antigravity_auto_resume_advanced.courier import telegram
from antigravity_auto_resume_advanced.engine import models as model_mod, poolswitch
from antigravity_auto_resume_advanced.engine.cli_sessions import home_key
from antigravity_auto_resume_advanced.engine.earlyreset import SPACING
from antigravity_auto_resume_advanced.plug import AdvancedPlug
from antigravity_auto_resume_advanced.registry import offered_registry
from antigravity_auto_resume_advanced.vocabulary import (
    CourierChannel, CourierEvent, OffReason, OptionKey, WordingKey,
)
from tests import test_antigravity_engine as sim, test_antigravity_quota as qfix
from tests.test_antigravity_adapter import UUID_TOP_A, _seed_summaries_db

WEEK = 7 * 86400
CAP = "pool_switch"
GEMINI_MODEL = "gemini-4-neon-medium"
CLAUDE_MODEL = "claude-opus-5-5-high"
OTHER_MODEL = "claude-sonnet-4-5-medium"
DEFAULT_MODELS_OUT = b"gemini-4-neon-medium\ngemini-4-neon-high\nclaude-opus-5-5-high\nclaude-sonnet-4-5-medium\n"
ROOT = Path(__file__).resolve().parents[2]
SIDECAR = ROOT / "antigravity-plugin" / "sidecars" / "relay" / "run_relay.py"


def _load_relay_worker():
    spec = importlib.util.spec_from_file_location("run_relay_pool_switch_test", SIDECAR)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class ModelAwareBackend(sim.LiveUsageBackend):
    """Simulated live-quota backend that records `model` and supports launch-guard hooks and relay takes."""

    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.relay_supports_model = True
        self.sent_models: list[tuple[str, str, str | None]] = []
        self.before_launch_guard = None

    def takes_model(self) -> bool:
        return self.relay_supports_model

    def usage(self):
        return usage.probe_usage(self.home, now=self.clock(), live=self.quota.read, age=self.quota.age)

    def send(self, thread_id, message, *, launch_guard=None, app_identity=None, model=None, **extra):
        if model is not None:
            if not pools.valid_model_id(model) or not self.takes_model():
                return {"outcome": "not_started", "error_code": "queue_consent_refused"}
        if self.before_launch_guard is not None:
            self.before_launch_guard()
        if launch_guard is not None:
            with launch_guard as permitted:
                if permitted is not True:
                    return {"outcome": "not_started", "error_code": "queue_consent_refused"}
                result = super().send(thread_id, message, launch_guard=None, app_identity=app_identity)
        else:
            result = super().send(thread_id, message, launch_guard=None, app_identity=app_identity)
        if result.get("outcome") == "accepted":
            self.sent_models.append((thread_id, message, model))
        return result


class PoolSwitchCase(TestCase):
    def build(self, *on, gemini=0.0, claude=0.8, claude_reset=None, gemini_reset=None,
              windows=("5h", "weekly"), idle_5h=False, to_claude=CLAUDE_MODEL, to_gemini=GEMINI_MODEL,
              models_out=DEFAULT_MODELS_OUT, relay_model=True):
        fixture = sim.AntigravityEngineIntegrationTests()
        self.addCleanup(fixture.doCleanups)
        self.sim, _, self.source, self.backend, engine, self.now, _ = fixture._make_harness(
            sim_backend=ModelAwareBackend)
        self.backend.relay_supports_model = relay_model
        self.errors, self.summaries, self.steps_by_conv = {}, {}, {}
        self._keep_errors()
        self.product = config.Paths(self.sim.home.parent / "product")
        self.product.ensure()
        self.store = Store(self.product.state_dir, migrate=False)
        self.addCleanup(self.store.close)
        self.store.set_enabled(True, self.now[0])
        self.engine = Engine(self.store, self.source, self.backend, clock=lambda: self.now[0], options=engine.options)
        self.policy_patch = patch.object(policy, "read", return_value=policy.NONE)
        self.policy_patch.start()
        self.addCleanup(self.policy_patch.stop)
        self.reg_patch = patch.object(runtime, "REGISTRY", offered_registry(self.product.home))
        self.reg_patch.start()
        self.addCleanup(self.reg_patch.stop)
        self.plug = AdvancedPlug(self.product, desktop=True, clock=lambda: self.now[0])
        self.rt = self.plug.runtime
        self.addCleanup(self.rt.state.close)
        self.engine.plug = guard(self.plug)
        self.models_out = models_out
        self.models_calls = 0
        self._wire_lister()
        for cap in on:
            self.arm(cap)
        if CAP in on:
            if to_claude is not None:
                self.set_wording(WordingKey.POOL_SWITCH_TO_CLAUDE, to_claude)
            if to_gemini is not None:
                self.set_wording(WordingKey.POOL_SWITCH_TO_GEMINI, to_gemini)
        self.now[0] += 2
        self.says(gemini=gemini, claude=claude, gemini_reset=gemini_reset, claude_reset=claude_reset,
                  windows=windows, idle_5h=idle_5h)

    def _wire_lister(self):
        fake_exe = self.product.home / "agy.cmd"
        fake_exe.write_text("@echo off\r\n", encoding="utf-8")

        def run_models(_exe, _cwd):
            self.models_calls += 1
            if isinstance(self.models_out, Exception):
                raise self.models_out
            return self.models_out

        code = self.rt._code_of(self.rt.registry.get(CAP))
        code.lister = model_mod.ModelLister(
            cwd=self.product.home, runner=run_models, locate=lambda: fake_exe, clock=lambda: self.now[0],
        )
        self.ps_code = code

    def arm(self, capability):
        definition = self.rt.registry.get(capability)
        result = self.rt.arming.arm(
            capability, state="armed", revision=definition.revision,
            generation=self.rt.state.meta()["generation"], acknowledged_version=None,
            warnings=[str(w) for w in self.rt.arming.warnings(definition)], actor="dashboard",
        )
        self.assertTrue(result["done"], result)
        self.rt.states(fresh=True)

    def set_wording(self, key, value):
        gen = self.rt.state.meta()["generation"]
        self.rt.state.set_wording(CAP, key, value, generation=gen, actor="dashboard")

    def set_option(self, key, value, cap=CAP):
        gen = self.rt.state.meta()["generation"]
        self.rt.state.set_option(cap, key, value, generation=gen, actor="dashboard")

    def _keep_errors(self):
        flush, project = self.sim._flush_conversation, self.sim._project_steps

        def record():
            for conversation, (at, payload, *step) in self.errors.items():
                database = paths.conversation_db(self.sim.home, conversation)
                if not database.exists():
                    continue
                with closing(sqlite3.connect(database)) as conn:
                    held = {row[1] for row in conn.execute("PRAGMA table_info(steps)")}
                    for column in {"metadata", "step_payload"} - held:
                        conn.execute(f"ALTER TABLE steps ADD COLUMN {column} BLOB")
                    conn.execute("UPDATE steps SET metadata=?, step_payload=? WHERE idx=?",
                                 (sim._step_metadata(created=at), payload, step[0] if step else 2))
                    conn.commit()
            with closing(sqlite3.connect(paths.summaries_db(self.sim.home))) as conn:
                if "raw_summary" not in {row[1] for row in conn.execute("PRAGMA table_info(conversation_summaries)")}:
                    conn.execute("ALTER TABLE conversation_summaries ADD COLUMN raw_summary BLOB")
                for conversation, (at, *_) in self.errors.items():
                    says = self.summaries.get(conversation) or sim._raw_summary(modified=at, termination_reason=1)
                    conn.execute("UPDATE conversation_summaries SET raw_summary=? WHERE conversation_id=?",
                                 (says, conversation))
                conn.commit()

        self.sim._flush_conversation = lambda conversation: (flush(conversation), record())
        self.sim._project_steps = lambda conversation: (project(conversation), record())

    def says(self, gemini=0.0, claude=0.8, *, gemini_reset=None, claude_reset=None,
             windows=("5h", "weekly"), idle_5h=False, gemini_5h=None, claude_5h=None):
        g_reset = self.now[0] + WEEK if gemini_reset is None else gemini_reset
        c_reset = self.now[0] + WEEK if claude_reset is None else claude_reset
        buckets = []
        for prefix, left, left_5h, reset in (
            ("gemini", gemini, gemini_5h, g_reset),
            ("3p", claude, claude_5h, c_reset),
        ):
            for window in windows:
                val = left_5h if (window == "5h" and left_5h is not None) else left
                bucket = {"id": f"{prefix}-{window}", "window": window, "remaining_fraction": val}
                if not (idle_5h and prefix == "3p" and window == "5h"):
                    bucket["reset_time"] = sim._iso(reset)
                buckets.append(bucket)
        self.backend.answer = json.dumps({"command": {"data": {"groups": [{"buckets": buckets}]}}}).encode()

    def stop(self, conversation=sim.CONV_GEMINI, model=GEMINI_MODEL, *, reset_in=WEEK, capacity=False, step_base=1):
        at = self.now[0]
        err_idx = step_base + 1
        payload = (sim._step(step=err_idx, reason="MODEL_CAPACITY_EXHAUSTED", retry=(30, 0)) if capacity
                   else sim._stop(step=err_idx, model=model, reset=sim._iso(at + reset_in), delay=None))
        self.errors[conversation] = (at, payload, err_idx)
        existing = list(self.steps_by_conv.get(conversation, []))
        existing.extend([
            {"type": "USER_INPUT", "step_index": step_base, "created_at": sim._iso(at - 1),
             "model": model, "status": "DONE"},
            {"type": "ERROR_MESSAGE", "step_index": err_idx, "created_at": sim._iso(at),
             "error": "stopped", "status": "ERROR"},
        ])
        self.steps_by_conv[conversation] = existing
        self.sim.add_conversation(conversation, steps=existing)
        self.engine.tick()
        rows = [row for row in self.store.all_records() if row["thread_id"] == conversation]
        return rows[-1] if rows else None

    def deliver_with_answer(self, conversation, marker, answer_model, *, step_base=3):
        at = self.now[0] + 5
        self.now[0] = at
        existing = list(self.steps_by_conv[conversation])
        existing.extend([
            {"type": "USER_INPUT", "step_index": step_base, "created_at": sim._iso(at),
             "source": "USER_EXPLICIT", "content": f"Continue\n\n{marker}", "status": "DONE"},
            {"type": "PLANNER_RESPONSE", "step_index": step_base + 1, "created_at": sim._iso(at + 1),
             "model": answer_model, "status": "DONE"},
        ])
        self.steps_by_conv[conversation] = existing
        self.sim.add_conversation(conversation, steps=existing)
        self.now[0] += 15
        self.engine.tick()

    def pass_time(self, seconds, every=15):
        until = self.now[0] + seconds
        while self.now[0] < until:
            self.now[0] = min(until, self.now[0] + every)
            self.engine.tick()


class PoolSwitchCoreTests(PoolSwitchCase):
    # ------------------------------------------------------------------ Point 1
    def test_switches_at_once_on_other_pool_and_reset_brings_no_second_send(self):
        self.build(CAP, gemini=0.0, claude=0.8, idle_5h=True)
        row = self.stop()
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        thread_id, message, model = self.backend.sent_models[0]
        self.assertEqual(thread_id, sim.CONV_GEMINI)
        self.assertEqual(model, CLAUDE_MODEL)
        self.assertIn(row["marker"], message)
        self.deliver_with_answer(sim.CONV_GEMINI, row["marker"], CLAUDE_MODEL)
        self.pass_time(30)
        self.assertIn(self.store.get(row["interruption_id"])["state"], ("turn_completed", "recovered"))
        self.assertEqual(self.rt.state.samples(CAP).get("switched"), 1)
        # Pool A's reset brings no second continuation.
        self.says(gemini=1.0, claude=0.8)
        self.now[0] += WEEK + 120
        self.engine.tick()
        self.assertEqual(len(self.backend.sent_models), 1)

    def test_other_gates_still_hold_when_pool_switch_is_on(self):
        # Observe-only, conversation off, and quiet hours all prevent sending.
        self.build(CAP, gemini=0.0, claude=0.8)
        self.store.set_observe_only(True)
        self.stop()
        self.pass_time(30)
        self.assertEqual(self.backend.sent_models, [])
        self.store.set_observe_only(False)
        self.store.set_thread_enabled(sim.CONV_GEMINI, False)
        self.pass_time(30)
        self.assertEqual(self.backend.sent_models, [])
        self.store.set_thread_enabled(sim.CONV_GEMINI, True)
        self.engine.apply_policy({"quiet_hours_enabled": True, "quiet_hours_start": "00:00", "quiet_hours_end": "23:59"})
        self.pass_time(30)
        self.assertEqual(self.backend.sent_models, [])

    # ------------------------------------------------------------------ Point 2
    def test_missing_prerequisite_waits_as_off_and_journals_closed_reason_once(self):
        cases = (
            ("no_model_picked", {"to_claude": None}),
            ("wrong_pool_prefix", {"to_claude": GEMINI_MODEL}),
            ("listing_unavailable", {"models_out": RuntimeError("no agy")}),
            ("model_not_listed", {"models_out": b"gemini-4-neon-medium\nclaude-sonnet-4-5-medium\n"}),
            ("below_threshold", {"claude": 0.05}),
            ("both_pools_spent", {"claude": 0.0}),
            ("relay_unsupported", {"relay_model": False}),
        )
        for expected_code, kwargs in cases:
            with self.subTest(expected_code):
                self.build(CAP, **kwargs)
                row = self.stop()
                self.pass_time(90)
                self.assertEqual(self.backend.sent_models, [])
                self.assertEqual(self.store.get(row["interruption_id"])["state"], "waiting_reset")
                codes = [e["code"] for e in self.rt.state.journal(capability=CAP)
                         if e["code"] == f"pswitch.{expected_code}"]
                self.assertEqual(len(codes), 1, f"expected {expected_code} once, got {codes}")

    def test_reading_before_stop_and_stale_listing_stand_aside_once(self):
        # Reading from before the stop stands aside when no fresh reading lands after it.
        self.build(CAP, gemini=0.0, claude=0.8)
        self.backend.quota._cached = (self.now[0] - 10, quota.parse_usage(self.backend.answer))
        self.backend.quota._spawn = lambda _job: None  # refresh never lands
        row = self.stop()
        self.pass_time(30)
        self.assertEqual(self.backend.sent_models, [])
        self.assertEqual(self.store.get(row["interruption_id"])["state"], "waiting_reset")
        codes = [e["code"] for e in self.rt.state.journal(capability=CAP) if e["code"] == "pswitch.reading_before_stop"]
        self.assertEqual(len(codes), 1)
        # Listing older than 10 minutes with refresh failing stands aside with listing_stale.
        self.build(CAP, gemini=0.0, claude=0.8)
        self.ps_code.lister.list_models(self.now[0], refresh=True)
        self.models_out = RuntimeError("agy models gone")
        self.now[0] += 605
        row = self.stop()
        self.pass_time(30)
        self.assertEqual(self.backend.sent_models, [])
        codes = [e["code"] for e in self.rt.state.journal(capability=CAP) if e["code"] == "pswitch.listing_stale"]
        self.assertEqual(len(codes), 1)

    # ------------------------------------------------------------------ Point 3
    def test_launch_guard_rechecks_model_pool_listing_and_reading_before_first_byte(self):
        for case in ("stale_listing", "below_threshold", "disarmed", "relay_lost"):
            with self.subTest(case):
                self.build(CAP, gemini=0.0, claude=0.8)
                fired = []

                def sabotage():
                    if fired:
                        return
                    fired.append(True)
                    if case == "stale_listing":
                        self.ps_code.lister._cached = (self.now[0] - 700, {CLAUDE_MODEL: CLAUDE_MODEL})
                    elif case == "below_threshold":
                        self.says(gemini=0.0, claude=0.05)
                        self.backend.quota._cached = (self.now[0], quota.parse_usage(self.backend.answer))
                    elif case == "disarmed":
                        self.rt.arming.disarm(CAP, actor="dashboard")
                    elif case == "relay_lost":
                        self.backend.relay_supports_model = False

                self.backend.before_launch_guard = sabotage
                row = self.stop()
                self.pass_time(30)
                self.assertTrue(fired, "launch guard hook never reached")
                self.assertEqual(self.backend.sent_models, [])
                self.assertEqual(self.store.get(row["interruption_id"])["state"], "waiting_reset")

    # ------------------------------------------------------------------ Point 4
    def test_wrong_answer_model_trips_capability_with_own_reason_one_notice_no_resend(self):
        self.build(CAP, gemini=0.0, claude=0.8)
        row = self.stop()
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        # Answer came back on the wrong model!
        self.deliver_with_answer(sim.CONV_GEMINI, row["marker"], "gemini-4-neon-high")
        arming = self.rt.state.arming()[CAP]
        self.assertEqual(arming["state"], "off")
        self.assertEqual(arming["reason"], str(OffReason.WRONG_MODEL_ANSWERED))
        self.assertEqual(self.rt.state.samples(CAP).get("wrong_model"), 1)
        tray = self.plug.surface(Surface.TRAY, {})
        notices = tray.get("model", {}).get("notices", [])
        self.assertEqual(len(notices), 1)
        self.assertEqual(notices[0]["kind"], "model_mismatch")
        built = notifier.build("model_mismatch", {"content": notices[0]["content"]})
        self.assertIsNotNone(built)
        self.assertEqual(len(self.backend.sent_models), 1, "nothing sent again")

    # ------------------------------------------------------------------ Point 5
    def test_going_back_default_stay_and_user_pick_in_app_wins(self):
        # (a) Default "back": next continuation carries first model once pool A has room.
        self.build(CAP, gemini=0.0, claude=0.8)
        first = self.stop()
        self.pass_time(30)
        self.assertEqual(self.backend.sent_models[-1][2], CLAUDE_MODEL)
        self.deliver_with_answer(sim.CONV_GEMINI, first["marker"], CLAUDE_MODEL)
        # Pool A has room again; a new usage-limit stop in Claude pool (or due transient) goes back to Gemini model.
        self.now[0] += 1000
        self.says(gemini=0.9, claude=0.0)
        second = self.stop(sim.CONV_GEMINI, CLAUDE_MODEL, step_base=5)
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 2)
        self.assertEqual(self.backend.sent_models[-1][2], GEMINI_MODEL)
        self.deliver_with_answer(sim.CONV_GEMINI, second["marker"], GEMINI_MODEL, step_base=7)
        self.assertEqual(self.rt.state.samples(CAP).get("returned"), 1)

        # (b) "stay": next due continuation carries no model.
        self.build(CAP, gemini=0.0, claude=0.8, to_gemini=None)
        self.set_option(OptionKey.POOL_RETURN_MODE, poolswitch.RETURN_STAY)
        first = self.stop()
        self.pass_time(30)
        self.deliver_with_answer(sim.CONV_GEMINI, first["marker"], CLAUDE_MODEL)
        self.now[0] += 1000
        self.says(gemini=0.9, claude=0.9)
        self.stop(sim.CONV_GEMINI, CLAUDE_MODEL, reset_in=-120, step_base=5)
        self.pass_time(60)
        self.assertEqual(len(self.backend.sent_models), 2)
        self.assertIsNone(self.backend.sent_models[-1][2])

        # (c) User picked a third model in the app: user wins, nothing carried.
        self.build(CAP, gemini=0.0, claude=0.8, to_gemini=None)
        first = self.stop()
        self.pass_time(30)
        self.deliver_with_answer(sim.CONV_GEMINI, first["marker"], CLAUDE_MODEL)
        self.now[0] += 1000
        self.says(gemini=0.9, claude=0.9)
        self.stop(sim.CONV_GEMINI, OTHER_MODEL, reset_in=-120, step_base=5)
        self.pass_time(60)
        self.assertEqual(len(self.backend.sent_models), 2)
        self.assertIsNone(self.backend.sent_models[-1][2])
        self.assertEqual(self.rt.state.samples(CAP).get("user_picked_other"), 1)

    # ------------------------------------------------------------------ Point 6
    def test_both_pools_spent_waits_for_earlier_reset_and_uses_its_model(self):
        # (a) Pool B resets earlier than Pool A.
        self.build(CAP, gemini=0.0, claude=0.0)
        t_b = self.now[0] + 600
        t_a = self.now[0] + 3600
        self.says(gemini=0.0, claude=0.0, gemini_reset=t_a, claude_reset=t_b)
        self.stop(sim.CONV_GEMINI, GEMINI_MODEL, reset_in=3600)
        self.pass_time(300)
        self.assertEqual(self.backend.sent_models, [])
        # Now Pool B resets while Pool A is still spent.
        self.now[0] = t_b + 5
        self.says(gemini=0.0, claude=0.9, gemini_reset=t_a, claude_reset=t_b + WEEK)
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertEqual(self.backend.sent_models[0][2], CLAUDE_MODEL)

        # (b) Pool A resets earlier than Pool B.
        self.build(CAP, gemini=0.0, claude=0.0)
        t_a = self.now[0] + 300
        t_b = self.now[0] + 3600
        self.says(gemini=0.0, claude=0.0, gemini_reset=t_a, claude_reset=t_b)
        self.stop(sim.CONV_GEMINI, GEMINI_MODEL, reset_in=300)
        self.pass_time(120)
        self.assertEqual(self.backend.sent_models, [])
        self.now[0] = t_a + 70
        self.says(gemini=0.9, claude=0.0, gemini_reset=t_a + WEEK, claude_reset=t_b)
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertIsNone(self.backend.sent_models[0][2], "goes on Pool A original model")

    # ------------------------------------------------------------------ Point 7
    def test_old_relay_refuses_model_and_new_relay_validates_and_passes_single_arg(self):
        worker = _load_relay_worker()
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            desktop = home / "desktop"
            conv = "00000000-0000-4000-8000-000000000012"
            _seed_summaries_db(desktop, [(conv, None, 0, "IDLE", 0, 0, 0, 0)])
            events = home / "events.jsonl"
            fake = home / "fake_agentapi.py"
            fake.write_text(
                'import json, sys\nfrom pathlib import Path\n'
                'ev, *args = sys.argv[1:]\n'
                'Path(ev).open("a", encoding="utf-8").write(json.dumps(args) + "\\n")\n',
                encoding="utf-8",
            )
            root = relay.relay_root(home)
            with patch.dict(os.environ, {config.ENV_HOME: str(home), paths.ENV_ANTIGRAVITY_HOME: str(desktop)}):
                with patch.object(worker, "desktop_liveness", return_value=lambda: True, create=True):
                    sidecar = worker.Relay(
                        relay, root, (sys.executable, "-I", "-B", str(fake), str(events)), threading.Event(),
                    )
                sidecar._permit = lambda _req: nullcontext(None)
                sidecar._plugin_enabled = lambda: True
                sidecar.beat(config.version())
                app_id = (os.getpid(), sidecar.started)
                self.assertTrue(relay.relay_takes(relay.TAKES_MODEL, home=home))

                # Valid model id passed as one --model=<id> argument before conversation id.
                body = "Continue\n\n[antigravity-auto-resume:0000000000000012]"
                from concurrent.futures import ThreadPoolExecutor
                with ThreadPoolExecutor(max_workers=1) as pool:
                    live = pool.submit(sidecar.serve, config.version())
                    try:
                        resp = relay.request_send(conv, body, timeout=5, home=home, app_identity=app_id,
                                                  target_home=desktop, model=CLAUDE_MODEL)
                        resp2 = relay.request_send(conv, body, timeout=5, home=home, app_identity=app_id,
                                                   target_home=desktop)
                    finally:
                        sidecar.stop.set()
                    live.result(timeout=5)
                self.assertEqual(resp, "sent")
                self.assertEqual(resp2, "sent")

                calls = [json.loads(line) for line in events.read_text(encoding="utf-8").splitlines()]
                self.assertEqual(calls[0], ["send-message", "--as-user", f"--model={CLAUDE_MODEL}", conv, body])
                self.assertEqual(calls[1], ["send-message", "--as-user", conv, body])

                # Invalid model ids refused by relay without spawning agentapi.
                for idx_bad, bad in enumerate(("-evil", "bad space", "bad;cmd", "a" * 65, "bad_underscore")):
                    req_id = f"{idx_bad:032x}"
                    created = time.time()
                    req_path = root / "requests" / f"{req_id}.json"
                    req_path.write_text(json.dumps({
                        "format": relay.REQUEST_FORMAT, "request_id": req_id, "conversation_id": conv,
                        "text": body, "model": bad, "created_at": created,
                        "expires_at": created + relay.MAX_REQUEST_AGE, "relay_identity": list(app_id),
                        "target_home_key": relay._home_key(desktop),
                    }), encoding="utf-8")
                    sidecar.handle(req_path)
                    res = json.loads((root / "results" / f"{req_id}.json").read_text(encoding="utf-8"))
                    self.assertEqual(res["outcome"], "refused:model")
                self.assertEqual(len(events.read_text(encoding="utf-8").splitlines()), 2)

                # Old relay without "model" in takes: transport refuses model send as not_started.
                hb = json.loads((root / "heartbeat.json").read_text(encoding="utf-8"))
                hb["takes"] = [relay.TAKES_RECORDS]
                (root / "heartbeat.json").write_text(json.dumps(hb), encoding="utf-8")
                backend = AntigravityBackend(desktop, product_home=home)
                self.assertFalse(backend.takes_model())
                refused = backend.send(conv, body, app_identity=app_id, model=CLAUDE_MODEL)
                self.assertEqual(refused["outcome"], "not_started")

    # ------------------------------------------------------------------ Point 8
    def test_limit_order_single_source_and_user_reordering_skips_unoffered(self):
        self.assertEqual(pairs.LIMIT_ORDER, ("early_reset", "pool_switch", "account_auto_switch", "reset_credit"))
        # Default order with only early_reset and pool_switch offered skips unoffered steps.
        self.assertEqual(pairs.limit_order(offered={"early_reset", "pool_switch"}), ("early_reset", "pool_switch"))
        # User reordering of steps 2 to 4 keeps step 1 first and applies stored permutation.
        code = pairs.limit_order_code(("reset_credit", "pool_switch", "account_auto_switch"))
        self.assertEqual(code, 5)
        self.assertEqual(
            pairs.limit_order(stored=code),
            ("early_reset", "reset_credit", "pool_switch", "account_auto_switch"),
        )
        self.assertEqual(
            pairs.limit_order(offered={"early_reset", "reset_credit", "pool_switch"}, stored=code),
            ("early_reset", "reset_credit", "pool_switch"),
        )
        # Runtime stores the option and passes it to pairs.schedule_order.
        self.build(CAP, "early_reset")
        self.set_option(OptionKey.LIMIT_STEP_ORDER, code)
        self.assertEqual(self.rt.state.options(CAP)[OptionKey.LIMIT_STEP_ORDER], code)

    # ------------------------------------------------------------------ Point 9
    def test_cli_other_sessions_switches_with_agy_model(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        if True:
            root = Path(tmp.name).resolve()
            desktop = root / "antigravity"
            cli_home = root / "antigravity-cli"
            product = config.Paths(root / "product")
            product.ensure()
            now = [qfix.USER_EPOCH + 60]
            self.home = cli_home
            self.summaries = []
            qfix.QuotaHistoryTests._seed(self, UUID_TOP_A, stop=qfix._stop(model=GEMINI_MODEL))
            ws = root / "workspace"
            ws.mkdir()
            with closing(sqlite3.connect(paths.summaries_db(cli_home))) as db:
                cols = {row[1] for row in db.execute("PRAGMA table_info(conversation_summaries)")}
                for col in ("app_data_dir", "workspace_uris"):
                    if col not in cols:
                        db.execute(f"ALTER TABLE conversation_summaries ADD COLUMN {col} TEXT")
                db.execute(
                    "UPDATE conversation_summaries SET app_data_dir=?, workspace_uris=? WHERE conversation_id=?",
                    ("antigravity-cli", json.dumps([ws.as_uri()]), UUID_TOP_A),
                )
                db.commit()
            lock_file = paths.presence_lock(cli_home, UUID_TOP_A)
            lock_file.parent.mkdir(parents=True, exist_ok=True)
            lock_file.write_text("", encoding="utf-8")
            fake_agy = root / "agy.cmd"
            fake_agy.write_text("@echo off\r\n", encoding="utf-8")

            captured_argv = []

            class FakeChild:
                def __init__(self, argv, cwd, version=False):
                    captured_argv.append(list(argv))
                    self.argv = list(argv)
                    self.stdin_lines = []
                    self._model = argv[argv.index("--model") + 1] if "--model" in argv else GEMINI_MODEL

                def read_line(self, deadline):
                    return json.dumps({
                        "type": "system", "subtype": "init", "session_id": UUID_TOP_A,
                        "cwd": str(ws), "model": self._model, "permissionMode": "request-review",
                    }).encode("utf-8")

                def write_line(self, line):
                    self.stdin_lines.append(line)
                    return True

                def wait(self, timeout=None):
                    return 0

                def stop(self):
                    pass

            with (
                patch.dict(os.environ, {paths.ENV_ANTIGRAVITY_HOME: str(desktop)}),
                patch.object(App, "_read_managed", return_value=managed.NONE),
                patch.object(policy, "read", return_value=policy.NONE),
                patch.object(runtime, "REGISTRY", offered_registry(product.home)),
            ):
                app = App(product, desktop_home=desktop, enable_logging=False)
                app._notifier = lambda _src: lambda *_: False
                self.addCleanup(app._finish_notices)
                app._home_lock = MagicMock(identity="desktop", held=True)
                store = app.open_store()
                self.addCleanup(store.close)
                store.set_enabled(True, now[0])
                plug = AdvancedPlug(product, desktop=True, clock=lambda: now[0])
                self.addCleanup(plug.runtime.state.close)
                app._plug = guard(plug)
                rt = plug.runtime
                for cap in ("other_sessions", CAP):
                    defn = rt.registry.get(cap)
                    res = rt.arming.arm(cap, state="armed", revision=defn.revision,
                                        generation=rt.state.meta()["generation"], acknowledged_version=None,
                                        warnings=[str(w) for w in rt.arming.warnings(defn)], actor="dashboard")
                    self.assertTrue(res["done"], res)
                rt.state.set_wording(CAP, WordingKey.POOL_SWITCH_TO_CLAUDE, CLAUDE_MODEL,
                                     generation=rt.state.meta()["generation"], actor="dashboard")
                ps = rt._code_of(rt.registry.get(CAP))
                ps.lister = model_mod.ModelLister(
                    cwd=product.home, runner=lambda _e, _c: DEFAULT_MODELS_OUT,
                    locate=lambda: fake_agy, clock=lambda: now[0],
                )
                primary = app.engine(store)
                primary.clock = lambda: now[0]
                raw_usage = json.dumps({"command": {"data": {"groups": [{"buckets": [
                    {"id": "gemini-5h", "window": "5h", "remaining_fraction": 0.0,
                     "reset_time": sim._iso(qfix.RESET_EPOCH)},
                    {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.0,
                     "reset_time": sim._iso(qfix.RESET_EPOCH)},
                    {"id": "3p-5h", "window": "5h", "remaining_fraction": 0.8,
                     "reset_time": sim._iso(now[0] + WEEK)},
                    {"id": "3p-weekly", "window": "weekly", "remaining_fraction": 0.8,
                     "reset_time": sim._iso(now[0] + WEEK)},
                ]}]}}}).encode("utf-8")
                primary.backend.quota = quota.QuotaReader(
                    cwd=product.home, runner=lambda _e, _c: raw_usage, locate=lambda: fake_agy,
                    clock=lambda: now[0], spawn=lambda job: job(),
                )
                primary.backend.quota.read()
                lock = MagicMock(identity="cli", held=True)
                lock.__enter__.return_value = lock
                homes = app.extra_homes()
                self.addCleanup(homes.close)
                with (
                    patch("antigravity_auto_resume.runtime.homes.HomeLock", return_value=lock),
                    patch("antigravity_auto_resume.win.folderid.identity", return_value="cli"),
                ):
                    homes.sync(store, primary)
                    run = homes.runs[home_key(cli_home)]
                    run.engine.clock = lambda: now[0]
                    run.backend.clock = lambda: now[0]
                    run.backend._version = lambda _p, _c: (1, 6, 4)
                    run.backend._launch = FakeChild
                    run.backend._inventory = lambda _p: []
                    homes.tick()
                    now[0] += 15
                    homes.tick()
            self.assertEqual(len(captured_argv), 1)
            idx = captured_argv[0].index("--model")
            self.assertEqual(captured_argv[0][idx + 1], CLAUDE_MODEL)

    # ------------------------------------------------------------------ Point 10
    def test_off_and_standard_edition_zero_behaviour_change(self):
        # Advanced edition with pool_switch OFF: no listing read, no P23 call, waits for reset.
        self.build(gemini=0.0, claude=0.9)
        self.assertFalse(self.engine.plug.wants(Point.MODEL))
        self.stop()
        self.pass_time(120)
        self.assertEqual(self.models_calls, 0)
        self.assertEqual(self.backend.sent_models, [])
        # Standard edition (NULL plug): identical.
        self.engine.plug = guard(NULL)
        self.assertFalse(self.engine.plug.wants(Point.MODEL))
        self.pass_time(120)
        self.assertEqual(self.models_calls, 0)
        self.assertEqual(self.backend.sent_models, [])

    def test_pre_stored_orchestrator_alias_stands_aside_without_tripping(self):
        for alias in ("gemini-pro-orchestrator", "gemini-pro-orchestrator-neon"):
            with self.subTest(alias=alias):
                self.build(CAP, gemini=0.8, claude=0.0, to_gemini=alias,
                           models_out=DEFAULT_MODELS_OUT + f"{alias}\tOrchestrator\n".encode())
                row = self.stop(sim.CONV_CLAUDE, CLAUDE_MODEL)
                self.pass_time(30)
                self.assertEqual(self.backend.sent_models, [])
                self.assertEqual(self.store.get(row["interruption_id"])["state"], "waiting_reset")
                self.assertEqual(self.rt.state.arming()[CAP]["state"], "armed")
                codes = [e["code"] for e in self.rt.state.journal(capability=CAP)
                         if e["code"] == "pswitch.wrong_pool_prefix"]
                self.assertEqual(len(codes), 1, f"expected wrong_pool_prefix once, got {codes}")

    def test_first_turn_and_cross_pool_orchestrator_stops_switch_return_and_allow_capacity_and_send_now(self):
        # 1. Cross-pool Orchestrator stop: prior PLANNER_RESPONSE was Gemini Helium, USER_INPUT has no `model`,
        #    and type-17 QUOTA_EXHAUSTED failed on Claude Opus 5.5. Switch to Gemini, then RETURN_BACK to Claude Opus.
        self.build(CAP, gemini=0.9, claude=0.0, to_gemini=GEMINI_MODEL)
        at = self.now[0]
        self.errors[sim.CONV_CLAUDE] = (
            at, sim._stop(step=4, model=CLAUDE_MODEL, reset=sim._iso(at + WEEK), delay=None), 4,
        )
        steps = [
            {"type": "USER_INPUT", "step_index": 1, "created_at": sim._iso(at - 10), "status": "DONE"},
            {"type": "PLANNER_RESPONSE", "step_index": 2, "created_at": sim._iso(at - 5),
             "model": "gemini-helium-high", "status": "DONE"},
            {"type": "USER_INPUT", "step_index": 3, "created_at": sim._iso(at - 1), "status": "DONE"},
            {"type": "ERROR_MESSAGE", "step_index": 4, "created_at": sim._iso(at),
             "error": "stopped", "status": "ERROR"},
        ]
        self.steps_by_conv[sim.CONV_CLAUDE] = list(steps)
        self.sim.add_conversation(sim.CONV_CLAUDE, steps=steps)
        self.engine.tick()
        first = self.store.all_records()[-1]
        self.assertEqual((first["conversation_pool"], first["blocked_pool"]), ("claude_gpt", "claude_gpt"))
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertEqual(self.backend.sent_models[0][2], GEMINI_MODEL)
        self.deliver_with_answer(sim.CONV_CLAUDE, first["marker"], GEMINI_MODEL, step_base=5)
        self.assertEqual(self.rt.state.samples(CAP).get("switched"), 1)
        # Now Gemini hits quota while Claude/GPT has room: RETURN_BACK restores Claude Opus 5.5.
        self.now[0] += 1000
        self.says(gemini=0.0, claude=0.9)
        at2 = self.now[0]
        self.errors[sim.CONV_CLAUDE] = (
            at2, sim._stop(step=8, model=GEMINI_MODEL, reset=sim._iso(at2 + WEEK), delay=None), 8,
        )
        steps2 = list(self.steps_by_conv[sim.CONV_CLAUDE]) + [
            {"type": "USER_INPUT", "step_index": 7, "created_at": sim._iso(at2 - 1), "status": "DONE"},
            {"type": "ERROR_MESSAGE", "step_index": 8, "created_at": sim._iso(at2),
             "error": "stopped", "status": "ERROR"},
        ]
        self.steps_by_conv[sim.CONV_CLAUDE] = steps2
        self.sim.add_conversation(sim.CONV_CLAUDE, steps=steps2)
        self.engine.tick()
        second = self.store.all_records()[-1]
        self.assertEqual((second["conversation_pool"], second["blocked_pool"]), ("gemini", "gemini"))
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 2)
        self.assertEqual(self.backend.sent_models[1][2], CLAUDE_MODEL)
        self.deliver_with_answer(sim.CONV_CLAUDE, second["marker"], CLAUDE_MODEL, step_base=9)
        self.assertEqual(self.rt.state.samples(CAP).get("returned"), 1)

        # 2. First-turn capacity stop (USER_INPUT without `model`) is admitted by capacity_retry and allowed by send_now.
        self.build("capacity_retry", "send_now", gemini=0.9, claude=0.9)
        at3 = self.now[0]
        self.errors[sim.CONV_GEMINI] = (
            at3, sim._step(step=2, code=503, reason="MODEL_CAPACITY_EXHAUSTED",
                           metadata={"model": GEMINI_MODEL}, retry=(420, 0)), 2,
        )
        steps3 = [
            {"type": "USER_INPUT", "step_index": 1, "created_at": sim._iso(at3 - 1), "status": "DONE"},
            {"type": "ERROR_MESSAGE", "step_index": 2, "created_at": sim._iso(at3),
             "error": "busy", "status": "ERROR"},
        ]
        self.steps_by_conv[sim.CONV_GEMINI] = steps3
        self.sim.add_conversation(sim.CONV_GEMINI, steps=steps3)
        self.engine.tick()
        cap_row = self.store.all_records()[-1]
        self.assertEqual((cap_row["conversation_pool"], cap_row["blocked_pool"]), ("gemini", "gemini"))
        self.assertEqual(self.rt.state.admission(cap_row["interruption_id"])["capability"], "capacity_retry")
        with patch.object(sendnow, "wake", return_value=True):
            asked = sendnow.request(self.rt, cap_row["interruption_id"])
        self.assertTrue(asked["done"], asked)


class ListingTests(PoolSwitchCase):
    """`agy models` as agy 1.6.4 answers it: an id, a tab and the name Antigravity shows."""

    def test_an_id_is_the_first_column_of_a_line_and_its_name_the_rest(self):
        raw = ("gemini-4-neon-high\tGemini Neon (High)\r\nclaude-opus-5-5-high\tClaude Opus 5.5 (High), was claude-opus-4\r\n"
               "gpt-6-low\r\nother-1\tgemini-looking\r\n\r\n").encode("utf-8")
        self.assertEqual(model_mod.parse_models(raw), {
            "gemini-4-neon-high": "Gemini Neon (High)", "claude-opus-5-5-high": "Claude Opus 5.5 (High), was claude-opus-4",
            "gpt-6-low": "gpt-6-low"})
        for unreadable in (b"", b"\xff\xfe", b"Sign in first\n", None):
            self.assertIsNone(model_mod.parse_models(unreadable))

    def test_a_listing_that_failed_is_not_asked_for_again_at_every_look(self):
        """Each try holds the watcher's pass for seconds."""
        asked, answer = [], [b""]
        lister = model_mod.ModelLister(cwd=ROOT, locate=lambda: SIDECAR,
                                       runner=lambda exe, cwd: asked.append(1) or answer[0])
        self.assertEqual(lister.list_models(1000.0), ("listing_unavailable", None))
        answer[0] = b"gemini-4-neon-high\tGemini Neon (High)\n"
        self.assertEqual(lister.list_models(1000.0 + model_mod.RETRY_SECONDS - 1), ("listing_unavailable", None))
        self.assertEqual(len(asked), 1)
        self.assertEqual(lister.list_models(1000.0 + model_mod.RETRY_SECONDS)[0], "ok")
        self.assertEqual((lister.name("gemini-4-neon-high"), lister.name("gpt-6-low")), ("Gemini Neon (High)", "gpt-6-low"))

    def test_models_are_listed_only_once_the_other_pool_has_room(self):
        self.build(CAP, gemini=0.0, claude=0.05)
        listed, real = [], self.ps_code.lister.list_models
        with patch.object(model_mod.ModelLister, "list_models",
                          lambda lister, *args, **kwargs: listed.append(1) or real(*args, **kwargs)):
            self.stop()
            self.pass_time(600)
            self.assertEqual((listed, self.backend.sent_models), ([], []))
            self.says(gemini=0.0, claude=0.8)
            self.pass_time(400)
        self.assertTrue(listed)
        self.assertEqual(len(self.backend.sent_models), 1)

    def test_an_answer_never_seen_is_looked_for_one_day(self):
        self.build(CAP, gemini=0.0, claude=0.8)
        self.stop()
        self.pass_time(30)
        state = self.rt.state
        self.assertEqual(len(state.unverified_pool_switches()), 1)
        self.now[0] += 86401
        self.assertEqual(state.unverified_pool_switches(), [])


class PoolSwitchPairsTests(PoolSwitchCase):
    """Every offered capability sharing a moment with pool_switch, tested against the real engine with both armed."""

    def test_pair_usage_meter(self):
        self.build(CAP, "usage_meter", gemini=0.0, claude=0.8)
        self.stop()
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertEqual(self.backend.sent_models[0][2], CLAUDE_MODEL)
        tray = self.plug.surface(Surface.TRAY, {})
        self.assertEqual({w["bucket"] for w in tray["meter"]["windows"]}, {"gemini", "claude_gpt"})

    def test_pair_usage_pause(self):
        # Hold on pool A (Gemini 98% used) never holds a pool B switch; hold on pool B DOES hold it.
        self.build(CAP, "usage_meter", "usage_pause", gemini=0.0, claude=0.8)
        self.set_option(OptionKey.PAUSE_FIVE_HOUR, 90, cap="usage_pause")
        self.set_option(OptionKey.PAUSE_WEEKLY, 90, cap="usage_pause")
        self.stop()
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertEqual(self.backend.sent_models[0][2], CLAUDE_MODEL)

        # Now pool B itself is at 95% used (>= 90% pause threshold, still >= 5% min_percent): usage_pause holds it!
        self.build(CAP, "usage_meter", "usage_pause", gemini=0.0, claude=0.05)
        self.set_option(OptionKey.POOL_MIN_PERCENT, 5, cap=CAP)
        self.set_option(OptionKey.PAUSE_FIVE_HOUR, 90, cap="usage_pause")
        self.set_option(OptionKey.PAUSE_WEEKLY, 90, cap="usage_pause")
        self.pass_time(30)
        self.stop()
        self.pass_time(30)
        self.assertEqual(self.backend.sent_models, [])

    def test_pair_early_reset(self):
        # Pool A still spent: early_reset probes Pool A (False) and falls through to pool_switch in the same look.
        self.build(CAP, "early_reset", gemini=0.0, claude=0.8)
        self.stop()
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertEqual(self.backend.sent_models[0][2], CLAUDE_MODEL)

        # Pool A lifts on two probes (when pool B is below threshold): early_reset wins on Pool A with no --model.
        self.build(CAP, "early_reset", gemini=1.0, claude=0.05)
        self.stop()
        self.pass_time(SPACING + 120)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertIsNone(self.backend.sent_models[0][2])

    def test_pair_send_now(self):
        # Send now on a waiting usage-limit record passes the retry wait and falls through to pool_switch when Pool A is spent.
        self.build(CAP, "send_now", gemini=0.0, claude=0.0)
        self.says(gemini=0.0, claude=0.0, gemini_reset=self.now[0] - 120, claude_reset=self.now[0] + WEEK)
        row = self.stop(sim.CONV_GEMINI, GEMINI_MODEL, reset_in=-120)
        self.pass_time(30)
        self.assertEqual(self.backend.sent_models, [])
        self.says(gemini=0.0, claude=0.8, gemini_reset=self.now[0] - 120, claude_reset=self.now[0] + WEEK)
        self.backend.quota._cached = (self.now[0], quota.parse_usage(self.backend.answer))
        asked = sendnow.request(self.rt, row["interruption_id"])
        self.assertTrue(asked["done"], asked)
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertEqual(self.backend.sent_models[0][2], CLAUDE_MODEL)

    def test_pair_capacity_retry(self):
        # SPLIT: capacity error is retried on its own model by capacity_retry (no pool switch).
        self.build(CAP, "capacity_retry", gemini=0.9, claude=0.9)
        self.stop(sim.CONV_GEMINI, GEMINI_MODEL, capacity=True)
        self.pass_time(120)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertIsNone(self.backend.sent_models[0][2])

    def test_pair_prompt_queue(self):
        # Continuation goes first on pool B; queued prompt waits behind it.
        self.build(CAP, "prompt_queue", gemini=0.0, claude=0.8)
        self.rt.state.add_prompt(sim.CONV_GEMINI, "Queued follow-up", trigger="after_turn")
        self.stop()
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertEqual(self.backend.sent_models[0][2], CLAUDE_MODEL)
        self.assertNotIn("Queued follow-up", self.backend.sent_models[0][1])

    def test_pair_reset_message(self):
        # Counting reset message for Pool A's reset does not hold Pool B switch now.
        self.build(CAP, "reset_message", gemini=0.0, claude=0.8)
        self.rt.state.add_reset_rule("reset_message", "gemini", 10080, 1, thread_id=sim.CONV_GEMINI,
                                     words="After Gemini resets", record_id="a" * 64)
        self.engine.tick()
        self.stop()
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertEqual(self.backend.sent_models[0][2], CLAUDE_MODEL)
        rules = self.rt.state.reset_rules(capability="reset_message")
        self.assertEqual(rules[0]["state"], "counting")

    def test_pair_wake_for_reset(self):
        class FakeTimer:
            def __init__(self):
                self.due = None
                self.cancelled = 0

            def allowed(self):
                return True

            def set(self, at):
                self.due = at
                return True

            def cancel(self):
                if self.due is None:
                    return False
                self.due = None
                self.cancelled += 1
                return True

        # Both pools spent with T_B < T_A: wake timer uses T_B - lead (the earlier reset).
        self.build(CAP, "wake_for_reset", gemini=0.0, claude=0.0)
        timer = FakeTimer()
        wake_code = self.rt._code_of(self.rt.registry.get("wake_for_reset"))
        wake_code._timer = timer
        wake_code._start = lambda _fn: None
        t_b = self.now[0] + 1800
        t_a = self.now[0] + 7200
        self.says(gemini=0.0, claude=0.0, gemini_reset=t_a, claude_reset=t_b)
        self.stop(sim.CONV_GEMINI, GEMINI_MODEL, reset_in=7200)
        self.pass_time(30)
        self.assertIsNotNone(timer.due)
        self.assertAlmostEqual(timer.due, t_b - 120, delta=2)

        # Once Pool B opens and switch goes, nothing waits -> timer cancelled.
        self.now[0] = t_b + 5
        self.says(gemini=0.0, claude=0.9, gemini_reset=t_a, claude_reset=t_b + WEEK)
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertIsNone(timer.due)

    def test_pair_power_after_tasks(self):
        # A task continued on pool B is still running until its turn settles.
        self.build(CAP, "power_after_tasks", gemini=0.0, claude=0.8)
        row = self.stop()
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        answer = self.plug.power({"nonce": "fedcba9876543210", "armed_at": self.now[0] - 60, "now": self.now[0]})
        self.assertEqual(answer["tasks"], PowerTasks.UNKNOWN)
        self.assertIn(self.store.get(row["interruption_id"])["state"], ("queued", "turn_started"))

    def test_pair_other_sessions(self):
        # Both armed: desktop continues switching beside other_sessions.
        self.build(CAP, "other_sessions", gemini=0.0, claude=0.8)
        self.stop()
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertEqual(self.backend.sent_models[0][2], CLAUDE_MODEL)

    def test_pair_push_notices(self):
        # Verified switch notice maps to CourierEvent.RECOVERED in push_notices outbox with no conversation name.
        self.build(CAP, "push_notices", gemini=0.0, claude=0.8)
        self.set_option(OptionKey.NTFY, 1, cap="push_notices")
        pushed = self.rt._code_of(self.rt.registry.get("push_notices"))
        pushed._paused = lambda _p: False
        pushed._launch = lambda _p, _n: None
        row = self.stop()
        self.pass_time(30)
        self.deliver_with_answer(sim.CONV_GEMINI, row["marker"], CLAUDE_MODEL)
        tray = self.plug.surface(Surface.TRAY, {})
        notices = tray["model"]["notices"]
        self.assertEqual(len(notices), 1)
        built = notifier.build("model_switched", {"content": notices[0]["content"]})
        self.assertIsNotNone(built)
        from antigravity_auto_resume_advanced.courier import outbox
        self.plug.notice(notifier.told(built, {}, at=self.now[0]))
        items = outbox.due(self.rt.state, self.now[0])
        self.assertEqual(len(items), 1)
        self.assertEqual(items[0]["channel"], str(CourierChannel.NTFY))
        self.assertEqual(items[0]["event"], str(CourierEvent.RECOVERED))

    def test_pair_local_api_actions(self):
        # Cancelling via local_api_actions prevents pool_switch from sending.
        self.build(CAP, "local_api", "local_api_actions", gemini=0.0, claude=0.0)
        self.stop()
        self.pass_time(30)
        layer = Control(self.product, plug=self.plug)
        listed = remote.pending(layer)
        remote.cancel(layer, "task 1", listed["snapshot"])
        self.says(gemini=0.0, claude=0.9)
        self.pass_time(60)
        self.assertEqual(self.backend.sent_models, [])

    def test_pair_telegram_remote_and_continue(self):
        # Held record released via Telegram /continue task 1 then switches on next tick; /cancel stops it.
        from advanced.tests.test_advanced_telegram import BOT_INK, CHAT, Bot, Secrets
        self.build(CAP, "push_notices", "telegram_remote", "telegram_continue", gemini=0.0, claude=0.8)
        row = self.stop()
        with self.store._transaction() as db:
            db.execute("UPDATE interruptions SET hold='ask' WHERE interruption_id=?", (row["interruption_id"],))
        self.pass_time(30)
        self.assertEqual(self.backend.sent_models, [])
        layer = Control(self.product, plug=self.plug)
        listed = remote.pending(layer)
        bot = Bot([{"update_id": 1, "message": {"chat": {"id": CHAT}, "date": int(self.now[0]),
                                                "text": "/continue task 1"}}])
        poller = telegram.Poller(self.rt, secrets=Secrets(telegram_token=BOT_INK, telegram_chat=str(CHAT)),
                                 opener=bot, layer=layer, clock=lambda: self.now[0], locale="en")
        poller.identity = ((BOT_INK, CHAT), None)
        poller.listed = listed["snapshot"]
        poller.once()
        self.pass_time(30)
        self.assertEqual(len(self.backend.sent_models), 1)
        self.assertEqual(self.backend.sent_models[0][2], CLAUDE_MODEL)
