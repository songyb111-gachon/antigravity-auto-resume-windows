"""The last live quota reading, from `agy usage --json` to the line every surface says (domain/usage.py).

Antigravity has two quotas, one for Gemini and one for Claude and GPT, each with a 5-hour and a weekly window. Only a live
reading makes windows; a stop's recorded reset never does. A reading may have been taken minutes before it is asked for
(antigravity/quota.py keeps one), and is said with the time it was taken.
"""
from __future__ import annotations

import json
from pathlib import Path
import shutil
import sys
import tempfile
import time
import types
import unittest
from unittest import mock

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import test_antigravity_quota as measured  # noqa: E402 (as a module: its own test classes must not run twice)

from antigravity_auto_resume import l10n  # noqa: E402
from antigravity_auto_resume.antigravity import quota, usage  # noqa: E402
from antigravity_auto_resume.antigravity.transport import AntigravityBackend  # noqa: E402
from antigravity_auto_resume.domain import pools, usage as readings  # noqa: E402
from antigravity_auto_resume.engine.freshness import FreshnessMixin  # noqa: E402
from antigravity_auto_resume.ui import words  # noqa: E402

LATER, LATER_EPOCH, RESET_EPOCH = measured.LATER, measured.LATER_EPOCH, measured.RESET_EPOCH
_bucket, _reading = measured._bucket, measured._reading
NOW = RESET_EPOCH - 3600


def both(gemini=None, third=None):
    return quota.parse_usage(_reading(
        gemini or [_bucket("gemini-weekly", 0.56, reset=LATER), _bucket("gemini-5h", 0.45, window="5h")],
        third or [_bucket("3p-weekly", 0.5, reset=LATER), _bucket("3p-5h", 1, window="5h")]))


class WindowTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)

    def probe(self, reading, **more):
        return usage.probe_usage(self.home, now=NOW, live=lambda: reading, **more)

    def named(self, reading):
        return [(entry["bucket"], entry["window_minutes"]) for entry in self.probe(reading).get("windows") or ()]

    def test_both_pools_windows_in_the_shape_every_surface_reads(self):
        found = self.probe(both())
        self.assertEqual([(w["bucket"], w["window"], round(w["used_percent"]), w["window_minutes"], w["reset_at"])
                          for w in found["windows"]],
                         [("gemini", "primary", 55, 300, int(RESET_EPOCH)), ("gemini", "secondary", 44, 10080, int(LATER_EPOCH)),
                          ("claude_gpt", "primary", 0, 300, int(RESET_EPOCH)),
                          ("claude_gpt", "secondary", 50, 10080, int(LATER_EPOCH))])
        self.assertEqual(readings.decode(readings.encode(found["windows"])), found["windows"])

    def test_what_does_not_bind_or_is_no_share_is_left_out(self):
        weekly = _bucket("gemini-weekly", 0.5)
        for case, other in (("disabled", _bucket("gemini-5h", 0.4, window="5h", disabled=True)),
                            ("an amount", _bucket("gemini-5h", 12, window="5h", amount=True)),
                            ("an amount below 1", _bucket("gemini-5h", 0.5, window="5h", amount=True)),
                            ("more than all of it", _bucket("gemini-5h", 1.5, window="5h")),
                            ("a window this version does not know", _bucket("gemini-5h", 0.4, window="monthly"))):
            with self.subTest(case):
                self.assertEqual(self.named(both(gemini=[weekly, other]))[0:2], [("gemini", 10080), ("claude_gpt", 300)])

    def test_without_a_readable_live_reading_there_are_no_windows(self):
        self.assertNotIn("windows", self.probe(quota.unread(quota.AGY_FAILED)))
        self.assertNotIn("windows", self.probe(quota.parse_usage(b"not json")))
        self.assertNotIn("windows", usage.probe_usage(self.home, now=NOW))

    def test_a_little_left_is_never_said_as_used_up(self):
        found = self.probe(both(gemini=[_bucket("gemini-weekly", 1e-12)]))["windows"][0]
        self.assertLess(found["used_percent"], 100)
        self.assertEqual(words.left(found), 1)


class TimeTests(unittest.TestCase):
    setUp, runner = measured.QuotaReaderTests.setUp, measured.QuotaReaderTests.runner
    reader, finish = measured.QuotaReaderTests.reader, measured.QuotaReaderTests.finish

    def test_the_reader_says_how_old_its_reading_is(self):
        reader = self.reader()
        self.assertIsNone(reader.age())
        reader.read()
        self.finish()
        self.now[0] += 700
        self.assertEqual(reader.age(), 700)
        self.now[0] += quota.STALE_SECONDS
        self.assertIsNone(reader.age(), "read() would not return it either")

    def test_a_kept_reading_is_said_with_the_time_it_was_taken(self):
        reader = self.reader()
        reader.read()
        self.finish()
        self.now[0] += 700
        backend = types.SimpleNamespace(home=self.root, quota=reader, extra_usage_sources=())
        before = time.time()
        found = AntigravityBackend.usage(backend)
        self.assertAlmostEqual(found["windows_at"], before - 700, delta=5)

    def test_the_engine_hands_on_that_time_and_no_later_one(self):
        windows = [{"bucket": "gemini", "window": "primary", "used_percent": 40, "window_minutes": 300, "reset_at": None}]
        for said, kept in ((NOW - 700, NOW - 700), (None, NOW), (NOW + 60, NOW), ("soon", NOW), (True, NOW)):
            with self.subTest(said):
                engine = types.SimpleNamespace(_usage_cache=(NOW, {"windows": windows, "windows_at": said}))
                self.assertEqual(FreshnessMixin.last_usage(engine), (kept, windows))
        # One with no windows is no reading, so the heartbeat keeps the last one that had some.
        self.assertIsNone(FreshnessMixin.last_usage(types.SimpleNamespace(_usage_cache=(NOW, {"pools": {}}))))


class WordTests(unittest.TestCase):
    def test_a_reading_stored_with_codexs_buckets_is_no_reading(self):
        # What the standard edition knows: in the advanced lane this process has loaded that edition, which
        # registers Codex's buckets for its own readings (domain/usage.register_buckets).
        with mock.patch.object(readings, "BUCKETS", readings.CORE_BUCKETS):
            self.assertIsNone(readings.decode('[{"bucket":"codex","window":"primary","used_percent":40,"window_minutes":300,'
                                              '"reset_at":null}]'))

    def test_every_language_names_each_pool_once_gemini_first(self):
        self.assertEqual(words.POOLS, pools.KNOWN_POOLS)
        windows = [{"bucket": bucket, "window": slot, "used_percent": 40, "window_minutes": minutes, "reset_at": None}
                   for bucket in reversed(pools.KNOWN_POOLS) for slot, minutes in (("primary", 300), ("secondary", 10080))]
        for locale in l10n.OFFERED:
            with self.subTest(locale):
                catalog = l10n.catalog(locale)

                def say(key, **fields):
                    text = catalog[key]
                    for name, value in fields.items():
                        text = text.replace("{%s}" % name, str(value))
                    return text
                line = words.usage_line({"read_at": NOW - 180, "windows": windows}, say, NOW)
                gemini, third = catalog["usage.pool.gemini"] + ": ", catalog["usage.pool.claude_gpt"] + ": "
                self.assertEqual((line.count(gemini), line.count(third)), (1, 1), line)
                self.assertLess(line.index(gemini), line.index(third))

    @unittest.skipUnless(shutil.which("node"), "needs Node to run the panel's own code")
    def test_the_panel_says_the_popups_line(self):
        from test_mcpui_v063 import run_javascript
        windows = [{"bucket": bucket, "window": slot, "used_percent": used, "window_minutes": minutes, "reset_at": None}
                   for bucket, slot, minutes, used in (("claude_gpt", "secondary", 10080, 29), ("gemini", "primary", 300, 100),
                                                       ("gemini", "secondary", 10080, 62))]
        reading = {"read_at": NOW - 180, "windows": windows}
        said = run_javascript(["age", "windowName", "clockTime", "usageLine", "fill", "t"],
                              "process.stdout.write(JSON.stringify(usageLine(%s, %r)));" % (json.dumps(reading), NOW))
        self.assertEqual(said, "Antigravity usage, read 3m ago: Gemini: 5-hour 0% left \u00b7 weekly 38% left \u00b7 "
                               "Claude and GPT: weekly 71% left")
        self.assertEqual(said, words.usage_line(reading, lambda key, **fields: l10n.text(key, "en", **fields), NOW))


if __name__ == "__main__":
    unittest.main()
