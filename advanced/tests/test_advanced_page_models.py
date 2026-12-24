"""The Models card on the Advanced features page (advanced/gui/AdvancedModels.cs).

pool_switch's column has a drop-down for each quota, in every state: what the bridge says is picked, the models Antigravity
offers once agy has listed them, and one that is not offered now, marked. A model chosen is sent at once. The window is
driven as the other page modules drive it (pagecase.py) and every answer is scripted, so nothing here starts agy.

GUI test module: compiles real executables, so it runs on its own (gui_lock.sh).

    ANTIGRAVITY_AR_EDITION=advanced PYTHONPATH="src;advanced/src;tests" python -m unittest discover -s advanced/tests -p test_advanced_page_models.py
"""
from __future__ import annotations

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

from pagecase import CSC, POWERSHELL, PageCase, sent, snapshot  # noqa: E402

CAP = "pool_switch"
OFFERED = {"claude_gpt": [{"id": "claude-opus-5-5-high", "name": "Claude Opus 5.5 (High)"},
                          {"id": "claude-sonnet-5-5-low", "name": "Claude Sonnet 5.5 (Low)"}],
           "gemini": [{"id": "gemini-4-neon-high", "name": "Gemini Neon (High)"}]}


def answer(models=None, *, read=True, **picked):
    return {"ok": True, "result": {"done": True, "refusal": None, "generation": 1, "read": read, "models": models,
                                   "picked": dict({"claude_gpt": None, "gemini": None}, **picked)}}


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class PageTests(PageCase):
    @classmethod
    def script(cls, bridge, *answers, steps=()):
        script = cls.opening(bridge, "en")
        script["advanced-models"] = list(answers)
        opened = [{"do": "snapshot", "reply": snapshot()}, {"do": "show"}, {"do": "choose", "id": CAP}, {"do": "look"}]
        return "en", {"script": script, "steps": opened + list(steps)}, {"words": script["advanced-words"][0]["result"]["words"]}

    @classmethod
    def scenario_off(cls, bridge):
        """Off, with one picked that Antigravity no longer offers."""
        return cls.script(bridge, answer(read=False, gemini="gemini-3-old"), answer(OFFERED, gemini="gemini-3-old"))

    @classmethod
    def scenario_unread(cls, bridge):
        """On, nothing picked, and agy gives no answer; read again, it does."""
        cls.watched(bridge, CAP, state="armed")
        return cls.script(bridge, answer(read=False), answer(None), answer(OFFERED),
                          steps=[{"do": "press", "button": "models_again"}, {"do": "look"}])

    @classmethod
    def scenario_pick(cls, bridge):
        """A model chosen is sent with the generation the page read, and what holds then is shown."""
        return cls.script(bridge, answer(read=False), answer(OFFERED), answer(read=False, claude_gpt="claude-sonnet-5-5-low"),
                          steps=[{"do": "reply", "key": "advanced-model-pick",
                                  "with": [{"ok": True, "result": {"done": True, "refusal": None, "generation": 2}}]},
                                 {"do": "pick_model", "pool": "claude_gpt", "model": "claude-sonnet-5-5-low"}, {"do": "look"}])

    @staticmethod
    def card(look, title):
        return next((card for card in look["cards"] if card and card[0] == title), None)

    def test_off_both_quotas_are_offered_and_a_model_that_went_away_is_marked(self):
        result, expected = self.of("scenario_off")
        words, look = expected["words"], result["looks"][0]
        self.assertIsNotNone(self.card(look, words["page.models"]))
        none = words["page.models.none"]
        self.assertEqual(look["models"]["claude_gpt"],
                         {"names": [none, "Claude Opus 5.5 (High)", "Claude Sonnet 5.5 (Low)"], "shown": none, "enabled": True})
        gone = words["page.models.gone"].replace("{name}", "gemini-3-old")
        self.assertEqual(look["models"]["gemini"], {"names": [none, "Gemini Neon (High)", gone], "shown": gone, "enabled": True})
        self.assertNotIn(words["page.models.nothing"], self.card(look, words["page.models"]))
        self.assertEqual([call for call in sent(result, "advanced-models")], [{"list": False}, {"list": True}])

    def test_a_list_not_read_says_so_and_can_be_read_again(self):
        result, expected = self.of("scenario_unread")
        words = expected["words"]
        first, second = (self.card(look, words["page.models"]) for look in result["looks"])
        self.assertIn(words["page.models.unread"], first)
        self.assertIn(words["page.models.nothing"], first)
        self.assertNotIn(words["page.models.unread"], second)
        self.assertIn("Gemini Neon (High)", result["looks"][1]["models"]["gemini"]["names"])

    def test_a_model_chosen_is_sent_and_then_shown(self):
        result, _expected = self.of("scenario_pick")
        (picked,) = sent(result, "advanced-model-pick")
        self.assertEqual((picked["pool"], picked["model"]), ("claude_gpt", "claude-sonnet-5-5-low"))
        self.assertIsInstance(picked["generation"], int)
        self.assertEqual(result["looks"][1]["models"]["claude_gpt"]["shown"], "Claude Sonnet 5.5 (Low)")


if __name__ == "__main__":
    unittest.main()
