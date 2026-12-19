"""Both editions refresh only Antigravity Desktop compatibility data.

The former advanced compatibility download was for the previous target.
Neither the explicit refresh nor the weekly check may invoke it.
"""
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
TEXT = (ROOT / "scripts" / "bootstrap.ps1").read_text(encoding="utf-8")


class WiringTests(unittest.TestCase):
    def test_the_compatibility_refresh_has_one_validator(self):
        body = TEXT[TEXT.index("if ($Compatibility) {"):]
        body = body[:body.index("exit (Get-CompatibilityExit $answer)")]
        self.assertEqual(body.count("Update-CompatibilityData -Home_ $installHome"), 1)
        self.assertNotIn("Update-AdvancedCompatibilityData", body)

    def test_the_weekly_check_has_one_validator(self):
        start = TEXT.index("Write-Host ('compatibility: ' + (Update-CompatibilityData -Home_ $installHome")
        body = TEXT[start:TEXT.index("# The check's own second question", start)]
        self.assertEqual(body.count("Update-CompatibilityData"), 1)
        self.assertNotIn("Update-AdvancedCompatibilityData", body)

    def test_there_is_no_advanced_compatibility_fetch(self):
        self.assertNotIn("function Update-AdvancedCompatibilityData", TEXT)
        self.assertNotIn("$AdvancedCompatibilityUrl", TEXT)

    def test_there_is_no_advanced_compatibility_state_write(self):
        self.assertNotIn("compat-advanced.download.json", TEXT)

    def test_the_address_is_one_constant_on_main_at_the_allowed_host(self):
        found = re.findall(r"https://raw\.githubusercontent\.com/[^\s'\"]+", TEXT)
        self.assertEqual(found, [
            "https://raw.githubusercontent.com/songyb111-gachon/antigravity-auto-resume-windows/"
            "main/src/antigravity_auto_resume/data/antigravity_compat.json"
        ])
