"""Turn on's confirmation says of its Keep it on box what the box shows (taken from Codex Auto Resume's v0.6.27 line).

The dialog opened with Keep it on ticked and its sentence said "Keep it on, below, is ticked" - and went on saying so after
the person unticked it. The sentence is two now: `page.confirm.keep_choice` (for the box ticked) and
`page.confirm.keep_choice_off` (for it unticked), in every language the product ships; the dialog asks for the one that
matches the box when it opens and again whenever the box changes (Dialog's `follow`), and is made as tall and as wide as the
larger of the two so switching never resizes it. Where the box cannot be ticked (its own check failed here) there is one
sentence, which says so. Whether the box starts ticked is the design's and is unchanged.

Held here: in the window a test drives, the words written down are those for the box as the test leaves it - the ticked
sentence with the box ticked, the unticked one with it unticked, in English and in Korean, for what it needs as well; every
catalog carries the new sentence, apart from the ticked one, naming the box in the words that language gives the box
elsewhere (its label and the "failed here" sentence); the new key is in the page's words and the translation basis of every
language; and the dialog's source follows the box and measures both readings.

GUI test module: compiles a real executable, so it runs on its own (gui_lock.sh).

    ANTIGRAVITY_AR_EDITION=advanced PYTHONPATH="src;advanced/src;advanced/tests;tests" python -m unittest test_advanced_arming_keep_choice_follows
"""
from __future__ import annotations

import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

from antigravity_auto_resume import l10n  # noqa: E402
from antigravity_auto_resume_advanced import statement  # noqa: E402
from pagecase import CSC, MARKER_FREE, POWERSHELL, PageCase, sent, snapshot  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
KEY = "page.confirm.keep_choice_off"
TICKED = "page.confirm.keep_choice"
FAILED = "page.confirm.keep_failed_here"
LABEL = "page.keep_on"


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class FollowsTheBoxTests(PageCase):
    @classmethod
    def turn_on(cls, bridge, locale, capability, switches):
        bridge.measured = {}
        script = cls.opening(bridge, locale)
        steps = [{"do": "snapshot", "reply": snapshot()}, {"do": "show"}, {"do": "choose", "id": capability},
                 {"do": "reply", "key": "advanced-arm", "with": [{"ok": True, "result": {"done": True}}]},
                 {"do": "press", "button": "on"}]
        scenario = {"answers": [True], "script": script, "steps": steps}
        if switches is not None:
            scenario["switches"] = switches
        return locale, scenario, {"words": script["advanced-words"][0]["result"]["words"]}

    @classmethod
    def scenario_ticked(cls, bridge):
        return cls.turn_on(bridge, "en", MARKER_FREE, None)

    @classmethod
    def scenario_unticked(cls, bridge):
        return cls.turn_on(bridge, "en", MARKER_FREE, [False])

    @classmethod
    def scenario_unticked_korean(cls, bridge):
        return cls.turn_on(bridge, "ko", MARKER_FREE, [False])

    @classmethod
    def scenario_ticked_korean(cls, bridge):
        return cls.turn_on(bridge, "ko", MARKER_FREE, [True])

    @classmethod
    def scenario_needs_unticked(cls, bridge):
        return cls.turn_on(bridge, "en", "usage_wrap_up", [False])

    @classmethod
    def scenario_needs_ticked(cls, bridge):
        return cls.turn_on(bridge, "en", "usage_wrap_up", None)

    def asked(self, name):
        result, expected = self.of(name)
        (question,) = result["asked"]
        return question, expected["words"], result

    def test_with_the_box_ticked_the_dialog_says_it_is_ticked_and_not_that_it_is_unticked(self):
        question, words, result = self.asked("scenario_ticked")
        self.assertIn(words[TICKED], question)
        self.assertNotIn(words[KEY], question)
        self.assertEqual(result["choices"], ["Keep it on [box] ticked"])
        (arm,) = sent(result, "advanced-arm")
        self.assertIs(arm["keep_on"], True)

    def test_with_the_box_unticked_the_dialog_says_it_is_unticked_and_not_that_it_is_ticked(self):
        """Fails with the dialog's one sentence back: it said "is ticked" after the person had unticked the box."""
        question, words, result = self.asked("scenario_unticked")
        self.assertIn(words[KEY], question)
        self.assertNotIn(words[TICKED], question)
        self.assertNotIn("is ticked", question)
        self.assertIn("Keep it on, below, is unticked", question)
        self.assertNotIn("keep_on", sent(result, "advanced-arm")[0], "unticked: turned on plainly, as before")

    def test_the_sentence_sits_where_the_ticked_one_did_before_the_statement(self):
        question, words, _ = self.asked("scenario_unticked")
        ticked, _, _ = self.asked("scenario_ticked")
        self.assertEqual(question.index(words[KEY]), ticked.index(words[TICKED]))
        self.assertEqual(question.replace(words[KEY], "@"), ticked.replace(words[TICKED], "@"),
                         "nothing else of the question differs")

    def test_in_korean_too(self):
        question, words, _ = self.asked("scenario_unticked_korean")
        self.assertIn(words[KEY], question)
        self.assertNotIn(words[TICKED], question)
        self.assertIn("선택 해제되어 있습니다", question)
        question, words, _ = self.asked("scenario_ticked_korean")
        self.assertIn(words[TICKED], question)
        self.assertNotIn(words[KEY], question)

    def test_what_it_needs_is_said_with_either_sentence(self):
        needs = "What it needs is kept on with it, or not, as this one is."
        for name, own, other in (("scenario_needs_ticked", TICKED, KEY), ("scenario_needs_unticked", KEY, TICKED)):
            with self.subTest(name):
                question, words, _ = self.asked(name)
                self.assertIn(words[own] + " " + needs, question)
                self.assertNotIn(words[other], question)


class CatalogTests(unittest.TestCase):
    def tables(self) -> dict:
        return {locale: l10n.read_catalog(statement.DIRECTORY / ("%s.json" % locale)) for locale in l10n.LOCALES}

    def test_every_language_has_the_unticked_sentence_and_it_is_its_own(self):
        tables = self.tables()
        self.assertEqual(len(tables), 22)
        for locale, table in tables.items():
            with self.subTest(locale):
                self.assertIn(KEY, table)
                self.assertTrue(table[KEY].strip())
                self.assertNotEqual(table[KEY], table[TICKED])
                self.assertNotEqual(table[KEY], table[FAILED])
                # About as long as the ticked sentence it mirrors: a sentence that dropped half its reasons is not one.
                self.assertGreater(len(table[KEY]), len(table[TICKED]) * 0.6, locale)
                if locale != "en":
                    self.assertNotEqual(table[KEY], tables["en"][KEY])

    def test_each_names_the_box_as_its_language_does_elsewhere(self):
        """The label is the box's own words: the ticked sentence, the failed-here sentence and the label name it alike."""
        for locale, table in self.tables().items():
            with self.subTest(locale):
                label = table[LABEL]
                # Korean writes the label inside quotation marks; the rest name it as the ticked sentence does, so the
                # words of the label (without a trailing mark) are what every sentence has in common.
                self.assertIn(label, table[TICKED], "the ticked sentence names the box")
                self.assertIn(label, table[FAILED], "the failed-here sentence names the box")
                self.assertIn(label, table[KEY], "the unticked sentence names the box")

    def test_the_hungarian_tick_sentence_says_tick_once(self):
        """'Ha bejeloli a Bekapcsolva tartas jeloleset' ticks the box's tick: the sentence ticks the box itself, as its pair
        clears the box's tick ('Ha torli a Bekapcsolva tartas jeloleset')."""
        table = self.tables()["hu"]
        self.assertIn("Ha bejelöli a Bekapcsolva tartást,", table[KEY])
        self.assertNotIn("jelölését", table[KEY])
        self.assertIn("Ha törli a Bekapcsolva tartás jelölését,", table[TICKED])

    def test_the_key_is_in_the_page_s_words_and_every_translation_basis(self):
        for locale in l10n.LOCALES:
            with self.subTest(locale):
                self.assertEqual(statement.CATALOGS.words(locale)[KEY], self.tables()[locale][KEY])
        english = self.tables()["en"]
        import hashlib
        digest = hashlib.sha256(english[KEY].encode("utf-8")).hexdigest()[:16]
        for locale in l10n.LOCALES:
            if locale == "en":
                continue
            with self.subTest(locale):
                basis = json.loads((ROOT / "build" / "l10n" / "advanced" / (locale + ".basis.json")).read_text(encoding="utf-8"))
                self.assertEqual(basis[KEY], digest)


class DialogSourceTests(unittest.TestCase):
    """What the window's dialog does with the sentence, read from the source (a modal dialog is never shown by a test)."""

    @classmethod
    def setUpClass(cls):
        cls.page = (ROOT / "advanced" / "gui" / "AdvancedPage.cs").read_text(encoding="utf-8")
        cls.dialog = (ROOT / "gui" / "DashboardActions.cs").read_text(encoding="utf-8")

    def test_the_arming_dialog_asks_for_the_sentence_that_matches_the_box(self):
        self.assertIn('Word("%s"' % KEY, self.page)
        self.assertIn("follow = delegate(bool on) { return KeepChoiceQuestion(asked, on ? ticked : unticked); };", self.page)
        self.assertIn("AskAdvanced(question, affirm, choice, follow)", self.page)
        # In a test's window the words written down are the box's as the test leaves it.
        self.assertIn("if (choice != null && follow != null) question = follow(choice.Checked);", self.page)

    def test_the_dialog_switches_the_words_when_the_box_changes_and_measures_both(self):
        body = self.dialog[self.dialog.index("Func<bool, string> follow)"):]
        body = body[:body.index("// A confirmation that names the conversation")]
        self.assertIn("choice.CheckedChanged += followed;", body)
        self.assertIn("words.Text = now;", body)
        self.assertIn("if (well != null) well.Box.Text = now;", body)
        self.assertIn("follow(!choice.Checked)", body, "the other reading is measured too")
        self.assertIn("Math.Max(measured.Height, other.Height)", body)
        self.assertIn("Math.Max(measured.Width, other.Width)", body)
        # A dialog without a choice never follows anything.
        self.assertIn("if (choice == null) follow = null;", body)

    def test_the_box_lets_go_of_the_words_as_the_dialog_closes(self):
        """The caller reads the box after the dialog is gone; it keeps no handler that writes into the dialog's words."""
        body = self.dialog[self.dialog.index("Func<bool, string> follow)"):]
        body = body[:body.index("// A confirmation that names the conversation")]
        self.assertIn("dialog.FormClosed += delegate { choice.CheckedChanged -= followed; };", body)
        self.assertLess(body.index("choice.CheckedChanged += followed;"), body.index("choice.CheckedChanged -= followed;"))
        self.assertLess(body.index("choice.CheckedChanged -= followed;"), body.index("dialog.ShowDialog(this);"))


if __name__ == "__main__":
    unittest.main()
