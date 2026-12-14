"""The advanced edition's registry reads this product's version by the one rule every check of it applies.

Moved from tests/test_version_rule.py (PythonTests) when product_version moved from the standard edition's
compat/files.py to the advanced edition's codex/legacy/compat/files.py with the registry; the cases and the rule stay
in that module, which holds every other copy of the rule.
"""
from __future__ import annotations

import unittest
from unittest.mock import patch

from antigravity_auto_resume_advanced.codex.legacy.compat import files
from test_version_rule import CASES


class RegistryReadsTheRuleTests(unittest.TestCase):
    def test_the_product_reads_exactly_the_rule(self):
        for version, accepted in CASES:
            with self.subTest(ascii(version)), patch.object(files.config, "version", return_value=version):
                expected = version.split("-")[0] if accepted else "unknown"
                self.assertEqual(files.product_version(), expected)


if __name__ == "__main__":
    unittest.main()
