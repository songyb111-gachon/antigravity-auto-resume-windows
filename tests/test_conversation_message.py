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
    included, and those are still 9678fd68's: the 21-key digests of the base held at 36cdb57, whose other 18
    keys are these."""

    STYLES = ("minimal", "standard", "detailed", "custom")
    # The help lines the port rewrote, since they named the agent tool the message is sent to.
    PORTED = frozenset({"help.style.minimal", "help.style.standard", "help.style.detailed"})
    # locale -> (how many keys, SHA-256 of them as sorted JSON), at 9678fd68, PORTED left out.
    PINNED = {
        "en": (18, "9e465b04a67c50691511397976772729a9c2b5f519adf539c282183023fbe305"),
        "ko": (18, "653d9fc13f44fd63f8b387be65cd2b411aedb29cabdc3bfe7cdbdaf25da3ac8e"),
        "ja": (18, "a7f150446de3011953657e3106c46e479448013d4f88338465e13a63122f16ca"),
        "zh-CN": (18, "ba16578814b946a970e6c1e511849df85315d6979ce09b53affa09cfc6d1252a"),
        "zh-TW": (18, "d914c5dd901c577d809692ed20f312011e8f95762b338706716ea7d305f9ba24"),
        "es": (18, "9c706e474c70a88c81a46debab2675479d418c054a2165f276a5d90646bb29ed"),
        "de": (18, "bbf0b9f21fb8861ad116adb109b5c7d977fe06947d4b8d6d3787132022f1e892"),
        "fr": (18, "ddb8039acd51788b12c98e89e019eda4063d8fd4e4bf97a116535197a5c3ea83"),
        "pt-BR": (18, "af0eb5ae42150edf349ab5e2fabb38d697bdad9a83ad8081431d52af04ddac85"),
        "ru": (18, "90aaf3c2a3f3047a4fbcf1836fb03bad735481786cd5f9fbbed36f5b2af152f8"),
        "it": (18, "2f689bd6464f76b078b7faf4227b011b655c8560d0bfbe0d931be3fb5627c6f6"),
        "tr": (18, "5240acdb1b64945ddefc07b110c3bd428d41fca0c570b0c2245e2cd40fdcb39c"),
        "pl": (18, "74a009931f087a48f5721351d1a6e1559a898b97c289da70860fa1a3cba3e66b"),
        "uk": (18, "a673616508f13a2cbae375c2ec8fe9da81bd416e80ca3206a13bffa321ac7b74"),
        "vi": (18, "3947ad41db175abd972f36965ff7ff520af0b02eda67fa85f83522a1223690e8"),
        "id": (18, "bd59075c1f87e2835d0dfd40af1a4fcc4da8c5460e16c7cc6343ff0502b132cd"),
        "ar": (18, "e63b571eed752f97f5e0c20d22f71e0b93b60348e20ca46ed8680d2da38a5752"),
        "he": (18, "915f6ade5f319d3245dec96b1a1979354e25ea43a2723158f04c706a5ec45ec4"),
    }
    # Every locale x recoverable category x style `build` makes, in that order, at 9678fd68.
    BUILT = (432, "6128c4b647ba0664c7310534da60142549738eddccef11a9d2960790680f003f")

    @classmethod
    def keys(cls, table):
        """The style keys a catalog has: the messages, and each style's name and help."""
        named = {"%s.style.%s" % (kind, style) for kind in ("choice", "help") for style in cls.STYLES}
        return sorted(key for key in table if (key == "continuation.minimal" or key in named
                      or key.startswith(("continuation.standard.", "continuation.detailed.")))
                      and key not in cls.PORTED)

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
