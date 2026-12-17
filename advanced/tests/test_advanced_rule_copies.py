"""The window's copy of a rule the advanced engine holds, compared as text: the window cannot import a Python constant."""
from __future__ import annotations

from pathlib import Path
import re
import unittest

from antigravity_auto_resume import config
from antigravity_auto_resume.notify import UPDATE_VERSION
from antigravity_auto_resume_advanced.engine import anchor
from antigravity_auto_resume_advanced.ownreport.document import PRODUCT_VERSION

ROOT = Path(__file__).resolve().parents[2]
ANCHOR_WINDOW = Path(__file__).resolve().parents[1] / "gui" / "AdvancedAnchor.cs"


class AnchorTimeEncoding(unittest.TestCase):
    """A time of day is held as a whole number shifted from the off choice; both sides must shift it alike."""

    def test_the_window_shifts_a_time_as_the_engine_does(self):
        source = ANCHOR_WINDOW.read_text(encoding="utf-8")
        shift = re.search(r"const int AnchorShift = (\d+);", source)
        self.assertIsNotNone(shift, "the window has no AnchorShift")
        self.assertEqual(int(shift.group(1)), anchor.TIME_SHIFT)

    def test_the_last_minute_of_the_day_is_the_engines_top_of_range(self):
        source = ANCHOR_WINDOW.read_text(encoding="utf-8")
        self.assertIn("1439 + AnchorShift", source)
        self.assertEqual(anchor.TIME_RANGE[1], 1439 + anchor.TIME_SHIFT)


class VersionBoundsDifferOnPurpose(unittest.TestCase):
    """An offered version (no leading zero, six digits) and a community report's (the receiver's four digits) are two
    questions; every version we publish answers both. (Moved here from tests/test_rule_copies.py in runtime step 7b,
    with the report's own rule: the standard edition writes no report.)"""

    def test_each_refuses_what_it_should_and_the_others_do_not(self):
        self.assertIsNone(UPDATE_VERSION.match("00.6.1"))
        self.assertIsNotNone(UPDATE_VERSION.match("12345.0.0"))
        self.assertIsNone(PRODUCT_VERSION.match("12345.0.0"))

    def test_the_report_takes_the_receivers_four_digits(self):
        receiver = (ROOT / "advanced" / "tests" / "codex_community_report.py").read_text(encoding="utf-8")
        self.assertIn(r'PRODUCT = re.compile(r"(\d{1,4})\.(\d{1,4})\.(\d{1,4})', receiver)

    def test_a_version_we_publish_is_every_one_of_them(self):
        for version in ("0.6.22", "0.6.23-alpha", "0.6.23-beta.2", config.version()):
            with self.subTest(version):
                self.assertIsNotNone(UPDATE_VERSION.match(version))
                self.assertIsNotNone(PRODUCT_VERSION.match(version))


if __name__ == "__main__":
    unittest.main()
