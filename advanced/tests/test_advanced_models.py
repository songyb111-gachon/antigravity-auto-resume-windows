# ADVANCED-EDITION-CODE: in the advanced edition's tree, never the standard one's.
"""The models pool_switch goes on with, as the Dashboard's page reads and picks them (control/models.py)."""
from __future__ import annotations

from pathlib import Path
import tempfile
from unittest import TestCase
from unittest.mock import patch

from antigravity_auto_resume import config
from antigravity_auto_resume.antigravity import quota
from antigravity_auto_resume.domain.plug import DEFER, Point, Surface
from antigravity_auto_resume_advanced import pairs, policy, runtime
from antigravity_auto_resume_advanced.plug import AdvancedPlug
from antigravity_auto_resume_advanced.registry import offered_registry
from antigravity_auto_resume_advanced.vocabulary import OptionKey, WordingKey

CAP = "pool_switch"
LISTED = (b"gemini-4-neon-high\tGemini Neon (High)\r\ngemini-4-neon-low\tGemini Neon (Low)\r\n"
          b"claude-opus-5-5-high\tClaude Opus 5.5 (High)\r\n")


class ModelsPageTests(TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.paths = config.Paths(Path(folder.name).resolve() / "product")
        self.paths.ensure()
        for each in (patch.object(policy, "read", return_value=policy.NONE),
                     patch.object(runtime, "REGISTRY", offered_registry(self.paths.home))):
            each.start()
            self.addCleanup(each.stop)
        self.plug = AdvancedPlug(self.paths, desktop=True, clock=lambda: 1000.0)
        self.rt = self.plug.runtime
        self.addCleanup(self.rt.state.close)

    def ask(self, command, **argument):
        return self.plug.surface(Surface.BRIDGE, {"command": command, "argument": argument})

    def pick(self, pool, model, generation=None):
        generation = self.ask("advanced-models")["generation"] if generation is None else generation
        return self.ask("advanced-model-pick", pool=pool, model=model, generation=generation)

    def arm(self):
        definition = self.rt.registry.get(CAP)
        done = self.rt.arming.arm(CAP, state="armed", revision=definition.revision, generation=self.rt.state.meta()["generation"],
                                  acknowledged_version=None, warnings=[str(w) for w in self.rt.arming.warnings(definition)],
                                  actor="dashboard")
        self.assertTrue(done["done"], done)
        self.rt.states(fresh=True)

    def test_the_picks_are_read_without_starting_agy(self):
        with patch.object(quota, "run_agy", side_effect=AssertionError("agy was started")):
            shown = self.ask("advanced-models", list=False)
        self.assertEqual((shown["done"], shown["read"], shown["models"], shown["picked"]),
                         (True, False, None, {"claude_gpt": None, "gemini": None}))

    def test_the_models_are_offered_in_agys_order_each_in_its_own_quota(self):
        with patch.object(quota, "agy_path", return_value=Path(self.paths.home) / "agy.exe"), \
             patch.object(quota, "run_agy", return_value=LISTED) as run:
            shown = self.ask("advanced-models", list=True)
        self.assertEqual(run.call_args.kwargs["command"], ("models",))
        self.assertEqual(shown["models"], {
            "claude_gpt": [{"id": "claude-opus-5-5-high", "name": "Claude Opus 5.5 (High)"}],
            "gemini": [{"id": "gemini-4-neon-high", "name": "Gemini Neon (High)"},
                       {"id": "gemini-4-neon-low", "name": "Gemini Neon (Low)"}]})

    def test_orchestrator_aliases_are_excluded_from_listing_and_refused_on_pick(self):
        listed_with_orchestrators = (
            LISTED
            + b"gemini-pro-orchestrator-neon\tOrchestrator (Neon)\r\n"
            + b"gemini-pro-orchestrator\tOrchestrator (Carbon)\r\n"
        )
        with patch.object(quota, "agy_path", return_value=Path(self.paths.home) / "agy.exe"), \
             patch.object(quota, "run_agy", return_value=listed_with_orchestrators):
            shown = self.ask("advanced-models", list=True)
        offered = {item["id"] for items in shown["models"].values() for item in items}
        self.assertNotIn("gemini-pro-orchestrator-neon", offered)
        self.assertNotIn("gemini-pro-orchestrator", offered)
        self.assertIn("gemini-4-neon-high", offered)
        self.assertIn("claude-opus-5-5-high", offered)
        for alias in ("gemini-pro-orchestrator-neon", "gemini-pro-orchestrator"):
            for pool in ("gemini", "claude_gpt"):
                with self.subTest(pool=pool, alias=alias):
                    answer = self.pick(pool, alias)
                    self.assertEqual((answer["done"], answer["refusal"]), (False, "option_invalid"))

    def test_a_list_that_cannot_be_read_leaves_the_picks_as_they_are(self):
        self.assertTrue(self.pick("gemini", "gemini-4-neon-low")["done"])
        with patch.object(quota, "agy_path", return_value=None):
            shown = self.ask("advanced-models", list=True)
        self.assertEqual((shown["done"], shown["read"], shown["models"], shown["picked"]["gemini"]),
                         (True, True, None, "gemini-4-neon-low"))

    def test_a_pick_is_kept_for_its_own_quota_and_taken_away(self):
        self.assertTrue(self.pick("claude_gpt", "claude-opus-5-5-high")["done"])
        self.assertEqual(self.rt.state.wordings(CAP), {str(WordingKey.POOL_SWITCH_TO_CLAUDE): "claude-opus-5-5-high"})
        self.assertTrue(self.pick("claude_gpt", None)["done"])
        self.assertEqual(self.rt.state.wordings(CAP), {})

    def test_a_model_of_the_other_quota_a_strange_id_and_an_old_page_are_refused(self):
        for pool, model, why in (("claude_gpt", "gemini-4-neon-high", "option_invalid"), ("gemini", "--help", "option_invalid"),
                                 ("gemini", "gemini-4 neon", "option_invalid"), ("other", "gemini-4-neon-high", "option_invalid")):
            with self.subTest(pool=pool, model=model):
                answer = self.pick(pool, model)
                self.assertEqual((answer["done"], answer["refusal"]), (False, why))
        old = self.ask("advanced-models")["generation"]
        self.assertTrue(self.pick("gemini", "gemini-4-neon-high", old)["done"])
        answer = self.pick("gemini", "gemini-4-neon-low", old)
        self.assertEqual((answer["done"], answer["refusal"]), (False, "stale_generation"))
        self.assertEqual(self.rt.arming.set_wording(CAP, WordingKey.POOL_SWITCH_TO_GEMINI, "Continue, please.",
                                                    generation=self.rt.state.meta()["generation"], actor="dashboard")["refusal"],
                         "wording_invalid")

    def test_with_no_model_picked_core_is_told_there_is_nothing_to_ask(self):
        """Each question costs a reading of the quota and of the transcript."""
        self.assertFalse(self.plug.wants(Point.MODEL))
        self.arm()
        self.assertFalse(self.plug.wants(Point.MODEL))
        self.assertTrue(self.pick("gemini", "gemini-4-neon-high")["done"])
        self.assertTrue(self.plug.wants(Point.MODEL))

    def test_a_conversation_on_its_way_back_is_still_asked_for_once_the_picks_are_gone(self):
        self.arm()
        self.rt.state.record_pool_switch("a" * 64, "0a1b2c3d-0000-4000-8000-000000000001", from_model="gemini-4-neon-high",
                                         from_pool="gemini", to_model="claude-opus-5-5-high", to_pool="claude_gpt", at=900.0)
        self.rt.state.update_pool_switch("a" * 64, state="verified")
        self.assertTrue(self.plug.wants(Point.MODEL))
        self.rt.state.mark_thread_returned("0a1b2c3d-0000-4000-8000-000000000001", at=950.0)
        self.assertFalse(self.plug.wants(Point.MODEL))

    def test_an_order_of_one_step_is_not_shown_as_a_choice(self):
        shown = next(item for item in self.ask("advanced-list")["capabilities"] if item["id"] == CAP)
        self.assertEqual([option["key"] for option in shown["options"]],
                         [str(OptionKey.POOL_MIN_PERCENT), str(OptionKey.POOL_RETURN_MODE)])
        self.assertFalse(pairs.order_is_a_choice(("early_reset", "pool_switch")))
        self.assertTrue(pairs.order_is_a_choice(("early_reset", "pool_switch", "account_auto_switch")))

    def test_the_commands_are_the_pages_alone(self):
        self.assertIs(self.plug.surface(Surface.BRIDGE, {"command": "advanced-model", "argument": {}}), DEFER)
        self.assertEqual(self.ask("advanced-models", everything=True)["refusal"], "invalid_request")
