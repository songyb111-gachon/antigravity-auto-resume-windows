"""v0.6.11: a message for one conversation, the Careful style folded into Detailed - and the texts as they were.

A conversation may have a message of its own (`custom_message_by_thread`, at most 50): a Custom
message in every way - checked by `continuation.validate_custom`, sent exactly as typed, only for a
category that is continued - which wins over every style for that conversation alone. It is written
from the conversation's row in the Dashboard (Control.set_conversation_message) and nowhere else: no
settings editor draws it, update_settings over MCP refuses it, and the diagnostics bundle records only
that it is set. v0.6.11-beta's Careful style asked what Detailed already asks, so the final has four
styles again - Minimal, Standard, Detailed, Custom last - and a stored "careful" is Detailed, on load and
in the migration (FoldedStyleTests). The Standard text stays byte for byte what v0.6.10 sent, in every
language (StandardTextTests, against the tagged v0.6.10), and every style's words stay byte for byte
what they were at 9678fd68, where Careful was folded (StyleTextTests).
"""
from __future__ import annotations

import hashlib
import inspect
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

from antigravity_auto_resume import continuation, control, controlcli, diagnostics, l10n, mcpserver, reasons, settings  # noqa: E402
from test_control import KEY, THREAD, ControlTestCase  # noqa: E402
from test_mcp import McpTestCase  # noqa: E402

import released  # noqa: E402

OTHER = "0a1b2c3d-0001-7000-8000-000000000009"
ROOT = Path(__file__).resolve().parents[1]


def values(**extra):
    """The defaults, speaking English whatever this machine's Windows speaks."""
    return dict(settings.defaults(), **dict({"continuation_language": "en"}, **extra))


def row(thread=THREAD, category="usage_limit"):
    return {"thread_id": thread, "category": category, "recovery_attempts": 0, "reset_at": None}


class FoldedStyleTests(unittest.TestCase):
    """Careful is gone: four styles, Custom last, and a stored "careful" reads as Detailed."""

    def test_the_styles_are_minimal_standard_detailed_and_custom_last(self):
        self.assertEqual(tuple(continuation.STYLES), ("minimal", "standard", "detailed", "custom"))
        self.assertEqual(settings.defaults()["continuation_style"], "standard")
        style = next(entry for entry in settings.describe() if entry["name"] == "continuation_style")
        self.assertEqual(style["choices"], ["minimal", "standard", "detailed", "custom"])

    def test_a_stored_careful_is_detailed_on_load_and_in_the_migration(self):
        self.assertEqual(continuation.FOLDED_STYLES, {"careful": "detailed"})
        for stored in ({"config_version": 2, "continuation_style": "careful"},
                       {"continuation_style": "careful"}):
            with self.subTest(marked="config_version" in stored):
                self.assertEqual(settings._migrate(stored)["continuation_style"], "detailed")
                with tempfile.TemporaryDirectory() as scratch:
                    path = Path(scratch) / "settings.json"
                    path.write_text(json.dumps(stored), encoding="utf-8")
                    self.assertEqual(settings.load(path)["continuation_style"], "detailed")
                    # The next save writes the style it became, which every earlier version reads.
                    settings.update(path, {"max_recovery_attempts": 5})
                    self.assertEqual(json.loads(path.read_text(encoding="utf-8"))["continuation_style"], "detailed")
        self.assertEqual(settings.coerce({"continuation_style": "careful"})["continuation_style"], "detailed")
        self.assertEqual(continuation.style_from({"continuation_style": "careful"}), "detailed")
        # Anything else that is not a style is still the default, and folds nothing on the way.
        for other in (["careful"], {"careful": 1}, 5, None, "Careful"):
            with self.subTest(other=other):
                self.assertEqual(settings.coerce(settings._migrate({"continuation_style": other}))
                                 ["continuation_style"], "standard")

    def test_it_sends_the_detailed_message_wherever_it_is_read(self):
        for locale in l10n.LOCALES:
            for category in reasons.RECOVERABLE:
                with self.subTest(locale=locale, category=category):
                    detailed = continuation.build(category, locale=locale, style="detailed")
                    self.assertEqual(continuation.build(category, locale=locale, style="careful"), detailed)
                    chosen = values(continuation_language=locale, continuation_style="careful")
                    self.assertEqual(continuation.for_settings(category, chosen, row=row(category=category)),
                                     continuation.for_settings(category, dict(chosen, continuation_style="detailed"),
                                                               row=row(category=category)))

    def test_a_write_that_names_it_is_refused_with_the_styles_there_are(self):
        with self.assertRaises(settings.SettingsError) as caught:
            settings.validate_update({"continuation_style": "careful"})
        self.assertEqual(str(caught.exception),
                         "invalid value for continuation_style: expected one of minimal, standard, detailed, custom")

    def test_no_catalog_has_its_words(self):
        for locale in l10n.LOCALES:
            with self.subTest(locale):
                table = l10n.catalog(locale)
                for key in ("continuation.careful", "choice.style.careful", "help.style.careful"):
                    self.assertNotIn(key, table)


class StyleTextTests(unittest.TestCase):
    """Every style's words, in every catalog, are byte for byte what they were at 9678fd68 - the commit
    Careful was folded from - and so is every message `build` makes of them.

    Pinned as digests, since a shallow checkout has no 9678fd68 to read. They are `digest()` of each
    catalog as `git show 9678fd68:src/antigravity_auto_resume/locales/<locale>.json` has it, and `built()` as
    9678fd68's own code made it. New catalogs are tested separately; these historical digests
    continue to cover exactly the languages that existed at that revision.

    The port (2026-12-15) rewrote three style help lines that named Codex (PORTED): they say what the style asks
    of Antigravity now and are held to that below. The digests cover every other style key, the messages
    included, and those are still 9678fd68's: the 21-key digests of the base held at 36cdb57, whose other keys
    are these (17 since Custom's help line was corrected, 2026-12-24; not one message changed)."""

    STYLES = ("minimal", "standard", "detailed", "custom")
    # The help lines the port rewrote, since they named the agent tool the message is sent to.
    PORTED = frozenset({"help.style.minimal", "help.style.standard", "help.style.detailed"})
    # The help line of Custom said "sent exactly as you type them"; its placeholders are filled in, and it says so now.
    REVIEWED = frozenset({"help.style.custom"})
    # locale -> (how many keys, SHA-256 of them as sorted JSON), at 9678fd68, PORTED and REVIEWED left out.
    PINNED = {
        "en": (17, "3d9767dca56da9b95bc245e31e09f5709a504a010313d753da49c25dfcc915a9"),
        "ko": (17, "25508068262bfec23b8b8de77122eb31034701ab3ee16127e1ad6b4f8fc4ddd0"),
        "ja": (17, "6281adb86c5a25012b037a4bd829f9f42b47cd2de0c55fe8229f7ef0472f9e6e"),
        "zh-CN": (17, "ebdc034f77466181e84fd0585f9875a3b99c02f4529ab1d4e6fb49f98546b62e"),
        "zh-TW": (17, "1c8df1a6723fe196090f523295ae5190e23bad07498816685c3bebabfc364dff"),
        "es": (17, "b0d41af8d1f98f4bfc18c315173d9a113f37f9335e0194cfdd70b2ea661431dc"),
        "de": (17, "99361c781c0e0f5f0d5b328bfdd6411f1b8d205dafd344e1a05f8e11042318a9"),
        "fr": (17, "5832c949d639fa5b71b823b91c4adefecdc2962026adcf3fdf16d47096562fd5"),
        "pt-BR": (17, "989bd36618ea6dee14acfc0f477f68b747fb6a38ee7ed0b792dbe22a0eb362b8"),
        "ru": (17, "8d18921de944db56327e18da7b9dd1735268c685827f0a0fd9121b904a69f7f0"),
        "it": (17, "cae2296afb123c8fe91c9db5b8cfbf51c5d49908fd727a415fb258d837cdc3be"),
        "tr": (17, "a2ba1c53085cbc46f544e5bf53d5fc4271ac21043fb33066c3752fab479b408c"),
        "pl": (17, "0dfb1c4eba04824e9f6598efacf20767e6a5ed0c9053fb1927517bc806f2bb9c"),
        "uk": (17, "ce9b42140d835aed4bceacc238a45cfb3267b62a5be86393ac453eab460289ea"),
        "vi": (17, "33a81714a80064d3f05cbd0ca87b957d9800127092dacce5af3418ba8c4f211c"),
        "id": (17, "bd298e33a40282564de0bfdadf2b2692a683f2dfd3ac98cbee8667da21981a1b"),
        "ar": (17, "9fbf58ab84e97293d23cb24920d4485d8a88a80b4f7b05e7825fcfb263d61974"),
        "he": (17, "3f9fc78a36c8b6206dbc910db91579090fe9abe8873dada9aa3e61867fd2f7ed"),
    }
    # Every locale x recoverable category x style `build` makes, in that order, at 9678fd68.
    BUILT = (432, "6128c4b647ba0664c7310534da60142549738eddccef11a9d2960790680f003f")

    @classmethod
    def keys(cls, table):
        """The style keys a catalog has: the messages, and each style's name and help."""
        named = {"%s.style.%s" % (kind, style) for kind in ("choice", "help") for style in cls.STYLES}
        return sorted(key for key in table if (key == "continuation.minimal" or key in named
                      or key.startswith(("continuation.standard.", "continuation.detailed.")))
                      and key not in cls.PORTED | cls.REVIEWED)

    @classmethod
    def digest(cls, table):
        chosen = {key: table[key] for key in cls.keys(table)}
        return len(chosen), hashlib.sha256(json.dumps(chosen, ensure_ascii=False, sort_keys=True)
                                           .encode("utf-8")).hexdigest()

    @classmethod
    def built(cls):
        made, count = hashlib.sha256(), 0
        for locale in cls.PINNED:
            for category in sorted(reasons.RECOVERABLE):
                for style in cls.STYLES:
                    made.update(("%s|%s|%s|" % (locale, category, style)).encode())
                    made.update(continuation.build(category, locale=locale, style=style).encode("utf-8"))
                    made.update(b"\n")
                    count += 1
        return count, made.hexdigest()

    def test_every_catalogs_style_words_are_9678fd68s(self):
        self.assertLessEqual(set(self.PINNED), set(l10n.LOCALES))
        folder = ROOT / "src" / "antigravity_auto_resume" / "locales"
        for locale in self.PINNED:
            with self.subTest(locale):
                table = json.loads((folder / ("%s.json" % locale)).read_text(encoding="utf-8"))
                self.assertEqual(self.digest(table), self.PINNED[locale])

    def test_the_ported_help_lines_name_antigravity_and_never_codex(self):
        folder = ROOT / "src" / "antigravity_auto_resume" / "locales"
        for locale in l10n.LOCALES:
            table = json.loads((folder / ("%s.json" % locale)).read_text(encoding="utf-8"))
            for key in sorted(self.PORTED):
                with self.subTest(locale=locale, key=key):
                    self.assertNotIn("codex", table[key].lower())
                    if locale == "en":
                        self.assertIn("Antigravity", table[key])

    def test_every_message_the_styles_build_is_9678fd68s(self):
        self.assertEqual(self.built(), self.BUILT)


class StandardTextTests(unittest.TestCase):
    """The default style's text in every language is what the tagged v0.6.10 builds, byte for byte."""

    SCRIPT = r"""
import json
from antigravity_auto_resume import continuation, l10n, reasons, settings
print(json.dumps({locale: {category: continuation.for_settings(category, dict(settings.defaults(),
                                                                              continuation_language=locale))
                           for category in sorted(reasons.RECOVERABLE)}
                  for locale in l10n.LOCALES}))
"""

    def test_the_standard_message_is_v0_6_10s_in_every_language(self):
        before = released.run(released.V0610, self.SCRIPT)
        for locale, texts in before.items():
            for category, text in texts.items():
                with self.subTest(locale=locale, category=category):
                    now = continuation.for_settings(category, values(continuation_language=locale),
                                                    row=row())
                    self.assertEqual(now, text)


class ConversationTextTests(unittest.TestCase):
    def test_it_wins_over_every_style_for_its_conversation_alone(self):
        own = {THREAD: "Carry on with the plan, please."}
        for style in continuation.STYLES:
            with self.subTest(style):
                chosen = values(continuation_style=style, custom_message="Everyone's words",
                                custom_message_by_thread=own)
                self.assertEqual(continuation.for_settings("usage_limit", chosen, row=row()), own[THREAD])
                self.assertEqual(continuation.source_for("usage_limit", chosen, row=row()), "conversation")
                other = continuation.for_settings("usage_limit", chosen, row=row(OTHER))
                self.assertNotEqual(other, own[THREAD])
        self.assertEqual(continuation.for_settings("usage_limit", values(custom_message_by_thread=own)),
                         continuation.build("usage_limit"), "no record, no conversation: its style's text")

    def test_the_fallback_is_this_conversation_this_kind_every_interruption_then_standard(self):
        chosen = values(continuation_style="custom", custom_message_mode="per_reason",
                        custom_message="every", custom_message_usage_limit="this kind",
                        custom_message_by_thread={THREAD: "this conversation"})
        self.assertEqual(continuation.for_settings("usage_limit", chosen, row=row()), "this conversation")
        self.assertEqual(continuation.for_settings("usage_limit", chosen, row=row(OTHER)), "this kind")
        self.assertEqual(continuation.for_settings("timeout", chosen, row=row(OTHER, "timeout")), "every")
        bare = values(continuation_style="custom", custom_message_by_thread={THREAD: "this conversation"})
        self.assertEqual(continuation.for_settings("timeout", bare, row=row(OTHER, "timeout")),
                         continuation.build("timeout"))

    def test_its_placeholders_are_filled_and_one_that_fills_to_nothing_is_not_used(self):
        chosen = values(custom_message_by_thread={THREAD: "Resume after {reason}."})
        self.assertEqual(continuation.for_settings("timeout", chosen, row=row(category="timeout")),
                         "Resume after %s." % l10n.text("reason.timeout", "en"))
        empty = values(custom_message_by_thread={THREAD: "{reset_time}"})
        self.assertEqual(continuation.for_settings("timeout", empty, row=row(category="timeout")),
                         continuation.build("timeout"))

    def test_it_is_never_attached_to_a_failure_that_is_not_recovered(self):
        chosen = values(custom_message_by_thread={THREAD: "go"})
        for category in ("unknown", "terminal_user", "terminal_policy"):
            with self.subTest(category):
                self.assertNotEqual(continuation.build(category, custom={"conversation": "go"}), "go")

    def test_the_setting_takes_only_checked_text_for_real_conversations_and_at_most_fifty(self):
        good = {THREAD: "go on"}
        self.assertEqual(settings.validate_update({"custom_message_by_thread": good}),
                         {"custom_message_by_thread": good})
        for bad in ({THREAD: "{prompt}"}, {"not-a-thread": "go"}, {THREAD: ""}, {THREAD: 5}, "go", [THREAD],
                    {"%08d-0000-4000-8000-000000000000" % n: "go" for n in range(51)}):
            with self.subTest(bad=str(bad)[:40]), self.assertRaises(settings.SettingsError):
                settings.validate_update({"custom_message_by_thread": bad})
        # Read back, an entry that fails its check is not set; the rest stay.
        read = settings.coerce({"custom_message_by_thread": {THREAD: "go on", OTHER: "{prompt}"}})
        self.assertEqual(read["custom_message_by_thread"], {THREAD: "go on"})
        self.assertIsNone(settings.coerce({"custom_message_by_thread": {OTHER: "{prompt}"}})["custom_message_by_thread"])

    def test_no_settings_editor_draws_it_and_it_is_custom_text(self):
        self.assertTrue(settings.is_custom_text("custom_message_by_thread"))
        self.assertNotIn("custom_message_by_thread", {entry["name"] for entry in settings.describe()})
        self.assertIsNone(settings.defaults()["custom_message_by_thread"])


class ControlTests(ControlTestCase):
    def test_it_is_set_changed_and_taken_away_for_one_conversation(self):
        reply = self.control.set_conversation_message(THREAD, "Go on, please.")
        self.assertEqual(reply, {"thread_id": THREAD, "set": True, "count": 1})
        self.control.set_conversation_message(OTHER, "Other words")
        self.assertEqual(self.control.get_settings()["custom_message_by_thread"],
                         {THREAD: "Go on, please.", OTHER: "Other words"})
        self.assertEqual(self.control.set_conversation_message(THREAD, "   ")["set"], False)
        self.assertEqual(self.control.set_conversation_message(OTHER, None), {"thread_id": OTHER, "set": False, "count": 0})
        self.assertIsNone(self.control.get_settings()["custom_message_by_thread"])

    def test_it_refuses_text_a_custom_message_may_not_hold_and_a_fifty_first(self):
        for text in ("{prompt}", "x" * 2001, 5):
            with self.subTest(text=str(text)[:20]), self.assertRaises(control.ControlError):
                self.control.set_conversation_message(THREAD, text)
        with self.assertRaises(control.ControlError) as caught:
            self.control.set_conversation_message("latest", "go")
        self.assertEqual(caught.exception.code, "invalid_thread_id")
        many = {"%08d-0000-4000-8000-000000000000" % n: "go" for n in range(50)}
        self.control.update_settings({"custom_message_by_thread": many})
        with self.assertRaises(control.ControlError) as caught:
            self.control.set_conversation_message(THREAD, "one more")
        self.assertEqual(caught.exception.code, "too_many_messages")
        self.assertIsNone(self.control.get_settings()["custom_message_by_thread"].get(THREAD))

    def test_the_bridge_names_the_text_even_to_take_it_away(self):
        refused = controlcli.dispatch(self.control, "conversation-message", {"thread_id": THREAD})
        self.assertIs(refused["ok"], False)
        self.assertTrue(controlcli.dispatch(self.control, "conversation-message",
                                            {"thread_id": THREAD, "text": "go"})["ok"])
        self.assertTrue(controlcli.dispatch(self.control, "conversation-message",
                                            {"thread_id": THREAD, "text": None})["ok"])

    def test_the_preview_shows_it_for_its_conversation_and_says_where_it_came_from(self):
        preview = self.control.preview_continuation("usage_limit", {"custom_message_by_thread": {THREAD: "Mine"}},
                                                    thread_id=THREAD)
        self.assertEqual((preview["text"], preview["source"]), ("Mine", "conversation"))
        refused = self.control.preview_continuation("usage_limit", {"custom_message_by_thread": {THREAD: "{prompt}"}},
                                                    thread_id=THREAD)
        self.assertEqual(refused["refusal_code"], "forbidden_placeholder")
        self.assertEqual(refused["source"], None, "what would be sent: the Standard message")
        plain = self.control.preview_continuation("usage_limit")
        self.assertIsNone(plain["source"])

    def test_diagnostics_record_only_that_it_is_set(self):
        self.control.set_conversation_message(THREAD, "private words")
        target = self.home / "diagnostics.json"
        diagnostics.write(self.control, target)
        bundle = json.loads(target.read_text(encoding="utf-8"))
        self.assertNotIn("private words", target.read_text(encoding="utf-8"))
        self.assertEqual(bundle["settings"]["custom_message_by_thread"], "<set>")


class NeverFromAModelTests(McpTestCase):
    def test_update_settings_refuses_it_and_the_schema_does_not_offer_it(self):
        from antigravity_auto_resume.mcp.tools import settings_schema
        self.assertNotIn("custom_message_by_thread", settings_schema()["properties"])
        reply = self.call("update_settings", {"custom_message_by_thread": {THREAD: "Injected words"}})
        self.assertTrue(reply.get("error") or reply.get("result", {}).get("isError"))
        self.assertIsNone(self.control.get_settings()["custom_message_by_thread"])

    def test_no_tool_writes_one_conversations_message(self):
        source = (Path(mcpserver.__file__).parent / "mcp")
        for path in list(source.glob("*.py")) + [source / "assets" / "panel.js"]:
            with self.subTest(path.name):
                self.assertNotIn("set_conversation_message", path.read_text(encoding="utf-8"))
                self.assertNotIn("conversation-message", path.read_text(encoding="utf-8"))


class PluggedWordsTests(unittest.TestCase):
    def test_a_plugs_words_are_still_taken_over_a_conversations_message(self):
        """P4 (advanced): the words a plug gives are taken as a Custom message is; a conversation's own
        message does not change which wins, so the standard edition's null plug changes nothing either.
        Read from the method that takes them, wherever it lives (engine/delivery.py since v0.6.14)."""
        from antigravity_auto_resume.engine import Engine
        self.assertIn("custom_message_by_thread=None", inspect.getsource(Engine._plugged_text))


if __name__ == "__main__":
    unittest.main()
