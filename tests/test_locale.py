"""One language decision, and every surface obeying it.

Until v0.5.6 the product spoke two languages at once. The plugin layer resolved a locale
and used it for notifications and setup output; the settings window and the Codex panel
carried their own English literals, so a machine whose Windows is Korean got Korean toasts
and an English settings window. The rule that fixes it is not "translate more strings" -
it is that the decision is made once and handed to everything.

So there are two kinds of test here:

* **The decision.** Korean when, and only when, the *most preferred* UI language is
  Korean. A locale that merely lists Korean after another language is not a request for
  Korean, and nothing infers a language from an IP address, a time zone, a user name or a
  keyboard layout - the tags below are the whole input.
* **The reach.** The same decision arriving at the toast, the setup output, the standalone
  window's bridge and the Codex panel's markup. Asserted by resolving each surface for the
  same environment and comparing, because "they all call the same function" is a property
  that survives exactly until someone adds a fourth surface.
"""
from __future__ import annotations

import json
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))
_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)        # srcscan lives next to this file

import srcscan  # noqa: E402
from antigravity_auto_resume import control, controlcli, interface, l10n   # noqa: E402
from antigravity_auto_resume.mcp import panel as mcpui


def env(*tags, override=None):
    """An environment with no Windows probe and no override unless one is given."""
    environ = {}
    if override is not None:
        environ[l10n.ENV_LANG] = override
    if tags:
        environ["LANG"] = tags[0].replace("-", "_")
    return environ


class DecisionTests(unittest.TestCase):
    """What language, for a given machine."""

    def resolve(self, tags, override=None):
        # `preferred_languages` reads the Windows API first; on a developer machine that
        # would answer for the developer rather than for the case under test, so the tag
        # list is injected directly.
        original = l10n._windows_preferred
        l10n._windows_preferred = lambda: list(tags)
        try:
            environ = {} if override is None else {l10n.ENV_LANG: override}
            return l10n.current(environ)
        finally:
            l10n._windows_preferred = original

    def test_korean_when_korean_is_the_primary_preference(self):
        for tags in (["ko-KR"], ["ko"], ["ko-KR", "en-US"], ["ko-Kore-KR"]):
            with self.subTest(tags):
                self.assertEqual(self.resolve(tags), "ko")

    def test_a_shipped_language_is_answered_in_that_language(self):
        """Nine languages, and the tag shapes Windows actually produces.

        Until v0.6.3 every one of these except Korean resolved to English, because
        English and Korean were all there was. The rule did not change - the most
        preferred tag decides - only the number of catalogs it can decide between.
        """
        for tags, expected in ((["en-US"], "en"), (["en-GB"], "en"),
                               (["ja-JP"], "ja"), (["ja"], "ja"),
                               (["zh-CN"], "zh-CN"), (["zh-Hans-CN"], "zh-CN"),
                               (["zh-Hant-TW"], "zh-TW"), (["zh-TW"], "zh-TW"),
                               (["zh-HK"], "zh-TW"),
                               (["fr-FR"], "fr"), (["fr-CA"], "fr"),
                               (["de-DE"], "de"), (["de-AT"], "de"),
                               (["es-ES"], "es"), (["es-419"], "es"),
                               (["pt-BR"], "pt-BR"), (["pt-PT"], "pt-BR"),
                               # v0.6.11: seven more languages, in any region.
                               (["ru-RU"], "ru"), (["it-IT"], "it"), (["tr-TR"], "tr"),
                               (["pl-PL"], "pl"), (["uk-UA"], "uk"), (["vi-VN"], "vi"),
                               (["id-ID"], "id"),
                               # v0.6.23: Czech, Hungarian and Thai.
                               (["cs-CZ"], "cs"), (["hu-HU"], "hu"), (["th-TH"], "th")):
            with self.subTest(tags):
                self.assertEqual(self.resolve(tags), expected)

    def test_english_for_a_language_this_product_does_not_have(self):
        for tags in (["nl-NL"], ["fi-FI"], ["hi-IN"], ["sv-SE"], ["el-GR"]):
            with self.subTest(tags):
                self.assertEqual(self.resolve(tags), "en")

    def test_a_second_preference_is_not_a_request_for_that_language(self):
        """The case the rule exists for.

        Windows lists every language a user has added. Someone whose interface is English
        and who also reads Korean has both, in that order, and would be surprised by a
        Korean settings window.
        """
        for tags, expected in ((["en-US", "ko-KR"], "en"),
                               (["ja-JP", "ko"], "ja"),
                               (["fr-FR", "ko-KR", "en-US"], "fr"),
                               # A first preference this product does not ship is an
                               # answer too: English, not a search down the list for
                               # something it does.
                               (["nl-NL", "ko-KR"], "en"),
                               (["sv-SE", "de-DE"], "en")):
            with self.subTest(tags):
                self.assertEqual(self.resolve(tags), expected)

    def test_no_preference_at_all_is_english(self):
        self.assertEqual(self.resolve([]), "en")

    def test_the_explicit_override_wins_in_both_directions(self):
        self.assertEqual(self.resolve(["en-US"], override="ko"), "ko")
        self.assertEqual(self.resolve(["ko-KR"], override="en"), "en")

    def test_the_override_wins_over_what_windows_prefers(self):
        """`ANTIGRAVITY_AUTO_RESUME_LANG` is an instruction, not a hint."""
        self.assertEqual(self.resolve(["ko-KR"], override="ja"), "ja")
        self.assertEqual(self.resolve(["en-US"], override="zh-Hant-TW"), "zh-TW")

    def test_an_unsupported_override_is_english_rather_than_an_error(self):
        self.assertEqual(self.resolve(["ko-KR"], override="sv"), "en")
        self.assertEqual(self.resolve(["ko-KR"], override="nonsense"), "en")


class CatalogTests(unittest.TestCase):
    """The strings themselves."""

    def test_every_key_exists_in_every_language(self):
        english = set(interface.STRINGS["en"])
        for language, table in interface.STRINGS.items():
            with self.subTest(language):
                self.assertEqual(set(table), english,
                                 "a key missing here reaches a user as a blank label or "
                                 "as an English word inside a Korean sentence")

    def test_every_code_says_in_english_what_the_layer_raises(self):
        """The catalog is what a front end shows; the raise is what the log and the
        command line show. They are one sentence about one refusal, and nothing but a
        test keeps them that way - the first version of this catalog had already drifted
        from one of them by the time it was read.
        """
        import ast
        import importlib
        from antigravity_auto_resume import control
        # Every file that raises, wherever it is: the control layer, the bridge's and the MCP
        # server's own framing refusals, and any module a refusal is moved to.
        trees = srcscan.package_asts()
        self.assertGreaterEqual(sum(1 for tree in trees.values() for node in ast.walk(tree)
                                    if isinstance(node, ast.Call) and any(keyword.arg == "code" for keyword in node.keywords)
                                    and "ControlError" in (getattr(node.func, "id", None), getattr(node.func, "attr", None))),
                                20, "the walk found no coded refusals; the shape changed")
        english = interface.STRINGS["en"]
        raised = set()
        wordings = {}
        # The refusal tables, which the raises read rather than spell out: every one of them, so
        # a table added later is held to its sentences as the first two were.
        for table in (value for name, value in sorted(vars(control).items())
                      if name.startswith("_REFUSALS_")):
            for message, code in table.values():
                raised.add(code)
                # `reset_limit` is the one sentence with a number in it. A catalog string
                # cannot carry the count, so the words the History page already uses for
                # that fact stand here instead; everything else must match.
                if code == "reset_limit":
                    continue
                self.assertEqual(english["error." + code], message)
        for path, tree in trees.items():
            for node in ast.walk(tree):
                if not (isinstance(node, ast.Call) and "ControlError" in (getattr(node.func, "id", None),
                                                                          getattr(node.func, "attr", None))):
                    continue
                code = None
                for keyword in node.keywords:
                    if keyword.arg == "code" and isinstance(keyword.value, ast.Constant):
                        code = keyword.value.value
                if code is None:
                    continue          # the coded-by-default raises; test_control checks those
                raised.add(code)
                argument = node.args[0] if node.args else None
                if isinstance(argument, ast.BinOp) and isinstance(argument.left, ast.Constant):
                    argument = argument.left          # "invalid %s" % name
                fixed = None
                if isinstance(argument, ast.Constant) and isinstance(argument.value, str):
                    fixed = argument.value
                elif isinstance(argument, ast.Name):
                    # The sentence a name holds, looked up in the module that raises it.
                    fixed = getattr(importlib.import_module(srcscan.module_name(path)), argument.id, None)
                if not isinstance(fixed, str):
                    continue          # str(exc) and friends carry a lower layer's own words
                # Up to where the sentence stops being fixed, without the punctuation that
                # was only there to introduce the part that varies.
                wordings.setdefault(code, set()).add(fixed.split("%")[0].strip().rstrip(":;,- "))
        for code, sentences in wordings.items():
            # Compared as sentences rather than as bytes: the catalog writes what a dialog
            # shows, so it capitalises and ends with a stop, while a raise is a fragment
            # that gets embedded in a log line. The words have to be the same; the shape
            # of the sentence is each surface's own business.
            shown = english["error." + code].rstrip(".").casefold()
            sentences = {sentence.rstrip(".").casefold() for sentence in sentences}
            self.assertTrue(any(shown.startswith(sentence) for sentence in sentences),
                            "error.%s says %r; the layer raises %s"
                            % (code, shown, " or ".join(sorted(repr(s) for s in sentences))))
        # And the set is exactly what is raised, rather than a list somebody keeps by hand.
        self.assertEqual(set(control.ERROR_CODES) - {"request_failed"}, raised - {"request_failed"})

    def test_no_key_is_defined_twice(self):
        """A dict literal keeps the last of two equal keys without a word.

        The Dashboard's strings repeated two keys the Codex panel already had, and the
        Korean label of the panel's button changed with nobody deciding it should. The
        catalogs above are the merged dictionaries, so only the source can show this. Read
        across the whole package, so a table moved out of interface.py is still read.
        """
        import ast
        for path, tree in srcscan.package_asts().items():
            for node in ast.walk(tree):
                if not isinstance(node, ast.Dict):
                    continue
                seen = {}
                for key in node.keys:
                    if isinstance(key, ast.Constant) and isinstance(key.value, str):
                        with self.subTest(file=srcscan.relative(path), key=key.value):
                            self.assertNotIn(key.value, seen, "defined at line %s and again at line %d"
                                             % (seen.get(key.value), key.lineno))
                        seen[key.value] = key.lineno

    def test_no_string_is_empty(self):
        for language, table in interface.STRINGS.items():
            for key, value in table.items():
                with self.subTest(language + ":" + key):
                    self.assertTrue(value.strip(), "empty string")

    def test_the_languages_match_the_message_catalog(self):
        self.assertEqual(set(interface.STRINGS), {code for code in l10n.LOCALES if l10n.messages(code)},
                         "a language the product speaks in one catalog and not the other")

    def test_placeholders_survive_translation(self):
        """`{n}` and `{reason}` are substituted, so losing one loses the number."""
        for key, english in interface.STRINGS["en"].items():
            wanted = {piece.split("}")[0] for piece in english.split("{")[1:]}
            for language, table in interface.STRINGS.items():
                got = {piece.split("}")[0] for piece in table[key].split("{")[1:]}
                with self.subTest(language + ":" + key):
                    self.assertEqual(got, wanted)

    def test_every_refusal_code_has_a_sentence_in_every_language(self):
        """The regression guard the error codes rest on.

        A code added to the control layer without a Korean sentence is exactly the bug
        the codes were added to end: a window whose own lead sentence is Korean and whose
        explanation is English. Adding one has to fail here until both catalogs can say it.
        """
        for code in sorted(control.ERROR_CODES):
            for language, table in interface.STRINGS.items():
                with self.subTest(code=code, language=language):
                    self.assertIn("error." + code, table,
                                  "a refusal no %s user can read" % language)

    def test_no_catalog_carries_a_refusal_that_can_no_longer_happen(self):
        """The other direction, because the vocabulary is closed: a string for a code
        nothing raises is dead weight that every translator keeps carrying."""
        for language, table in interface.STRINGS.items():
            stale = sorted(key for key in table if key.startswith("error.")
                           and key[len("error."):] not in control.ERROR_CODES)
            self.assertEqual(stale, [], language)

    def test_every_setting_the_panels_show_has_a_label(self):
        from antigravity_auto_resume import settings as policy
        shown = {entry["name"] for entry in policy.describe()
                 if entry.get("group") in ("recovery", "limits", "notifications")}
        missing = sorted(name for name in shown
                         if "field." + name not in interface.STRINGS["en"])
        self.assertEqual(missing, [],
                         "a setting with no label falls back to a humanised English name, "
                         "in the middle of a Korean card")


class ReachTests(unittest.TestCase):
    """The same decision, at every surface."""

    def surfaces(self, language):
        """What each surface resolves to, for one environment."""
        environ = {l10n.ENV_LANG: language}
        window = json.loads(_capture(["--home", "x", "strings"], environ))
        panel = mcpui.settings_page(theme="light")
        return {
            "toast": l10n.message("setup_done", environ),
            "catalog": interface.catalog(environ),
            "window_language": window["language"],
            "window_strings": window["strings"],
            "panel": panel,
        }

    def test_one_language_reaches_all_four(self):
        for language in ("en", "ko"):
            with self.subTest(language):
                import os
                original = os.environ.get(l10n.ENV_LANG)
                os.environ[l10n.ENV_LANG] = language
                try:
                    surfaces = self.surfaces(language)
                finally:
                    if original is None:
                        os.environ.pop(l10n.ENV_LANG, None)
                    else:
                        os.environ[l10n.ENV_LANG] = original

                expected = interface.STRINGS[language]
                self.assertEqual(surfaces["window_language"], language)
                self.assertEqual(surfaces["window_strings"], expected,
                                 "the standalone window is served a different catalog")
                self.assertEqual(surfaces["catalog"], expected)
                # The panel carries its strings in the page, so the page must contain a
                # word only that language uses.
                marker = expected["status.watching"]
                self.assertIn(marker, surfaces["panel"],
                              "the panel's embedded catalog is in the wrong language")
                self.assertEqual(surfaces["toast"], l10n.messages(language)["setup_done"])

    def test_the_two_languages_actually_differ(self):
        """A guard against the catalogs being accidentally identical."""
        english = interface.STRINGS["en"]
        korean = interface.STRINGS["ko"]
        same = [key for key in english
                if key in korean and english[key] == korean[key]]
        # `Windows` and the product's own name are names and stay. Anything else matching
        # is a missed string.
        # (usage.window, only placeholders and a percent sign from v0.6.11, says "left" in each language since v0.6.24 final.)
        # Nor check.held, a conversation's alias and a reason (v0.6.16-beta.3).
        # Nor installer.update.heading, two version numbers and an arrow between them (v0.6.16).
        # Antigravity Desktop is the app's name, including in the card title.
        # Nor desktop.version_from, a version and where it was read, in parentheses.
        # Nor ownreport.sha, a digest's name and the digest.
        # Gemini is a product name, the same in every language.
        self.assertEqual(sorted(same), ["check.held", "desktop.title", "desktop.version_from", "group.windows",
                                        "installer.update.heading", "ownreport.sha", "tray.title",
                                        "usage.pool.gemini"],
                         "these are identical in both languages")


    def test_desktop_diagnostics_and_rescan_are_localized_in_every_catalog(self):
        english = interface.STRINGS["en"]
        keys = {name for name in english if name.startswith(("desktop.", "check.desktop"))}
        keys.remove("desktop.title")  # The name of the app is the title in every language.
        keys.remove("desktop.version_from")  # Two placeholders in parentheses; its words are desktop.found.*.
        keys.update("check.reason." + reason for reason in (
            "background_tasks", "conversation_not_idle", "interrupted_app_resumes",
            "not_fully_idle", "projection_stale", "termination_not_error",
        ))
        for locale in l10n.LOCALES:
            if locale == "en":
                continue
            with self.subTest(locale=locale):
                words = interface.STRINGS[locale]
                self.assertEqual([key for key in sorted(keys) if words[key] == english[key]], [])


def _capture(argv, environ):
    """Run the bridge command and return its single line of JSON."""
    import io
    import os
    from unittest.mock import patch
    stream = io.StringIO()
    merged = dict(os.environ)
    merged.update(environ)
    with patch("sys.stdout", stream), patch.dict(os.environ, merged, clear=True):
        controlcli.main(argv)
    return stream.getvalue()


if __name__ == "__main__":
    unittest.main()
