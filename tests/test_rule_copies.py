r"""A rule the window has to hold in C#, held equal to the one Python holds.

The window is compiled on its own and cannot import a Python constant, so where it states a rule Python states too the
two are compared as text here. (The behaviour of each copy has its own tests: tests/test_gui_versions.py and
tests/test_gui_update.py run the window's patterns over the version table of tests/test_version_rule.py.)
"""
from __future__ import annotations

from pathlib import Path
import re
import unittest

from antigravity_auto_resume import config
from antigravity_auto_resume.domain.ids import PRODUCT_RELEASE, PRODUCT_STAGE
from antigravity_auto_resume.notify import UPDATE_VERSION

ROOT = Path(__file__).resolve().parents[1]
GUI = ROOT / "gui"


def regex_of(source: str, field: str) -> str:
    """The verbatim pattern the `field` Regex of a C# source is made from."""
    found = re.search(r"Regex\s+%s\s*=\s*new\s+[\w.]*Regex\(\s*@\"([^\"]+)\"" % field, source)
    if found is None:
        raise AssertionError("no Regex field named %s" % field)
    return found.group(1)


class VersionRuleCopies(unittest.TestCase):
    def test_any_version_the_window_reads_is_the_one_the_notice_names(self):
        window = regex_of((GUI / "DashboardVersions.cs").read_text(encoding="utf-8"), "VersionRule")
        self.assertEqual(window, "^" + PRODUCT_RELEASE + "(" + PRODUCT_STAGE + r")?\z")

    def test_a_prerelease_the_window_offers_is_the_same_rule_with_the_stage_required(self):
        window = regex_of((GUI / "DashboardMaintenance.cs").read_text(encoding="utf-8"), "PrereleaseRule")
        self.assertEqual(window, "^" + PRODUCT_RELEASE + PRODUCT_STAGE + r"\z")

    def test_the_notice_is_built_from_the_one_source(self):
        self.assertEqual(UPDATE_VERSION.pattern, PRODUCT_RELEASE + "(" + PRODUCT_STAGE + r")?\Z")


class UpdateVersionBounds(unittest.TestCase):
    """An offered version has no leading zero and up to six digits; every version we publish is one. (A community
    report's version, the receiver's four digits, is the advanced edition's own question: its report is the only
    one left, advanced/tests/test_advanced_rule_copies.py. This installation's own version as the Codex Compatibility
    Registry cut it out of plugin.json was a third, which left the standard edition with the registry.)"""

    def test_it_refuses_a_leading_zero_and_takes_six_digits(self):
        self.assertIsNone(UPDATE_VERSION.match("00.6.1"))
        self.assertIsNotNone(UPDATE_VERSION.match("12345.0.0"))

    def test_a_version_we_publish_is_one(self):
        for version in ("0.6.22", "0.6.23-alpha", "0.6.23-beta.2", config.version()):
            with self.subTest(version):
                self.assertIsNotNone(UPDATE_VERSION.match(version))


if __name__ == "__main__":
    unittest.main()
