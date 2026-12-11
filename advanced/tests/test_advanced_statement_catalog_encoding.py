"""A catalog of the advanced edition that is not UTF-8 is one that cannot be read.

Taken from Codex Auto Resume's v0.6.27 line: such a file is read as a catalog that cannot be
read (English stands in), never a UnicodeDecodeError out of arming, the statement or the
account switch.

Run from the repository root:

    PYTHONPATH=src python -m unittest discover -s advanced/tests
"""
from __future__ import annotations

from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

from antigravity_auto_resume import l10n  # noqa: E402
from antigravity_auto_resume_advanced import statement  # noqa: E402


class NotUtf8CatalogTests(unittest.TestCase):
    def folder(self, where):
        (Path(where) / "en.json").write_text('{"greeting": "hello"}', encoding="utf-8")
        (Path(where) / "ko.json").write_bytes(b'{"greeting": "\xff\xfe"}')
        return statement.Catalogs(where)

    def test_a_file_that_is_not_utf8_is_a_catalog_error_not_a_decoding_error(self):
        with tempfile.TemporaryDirectory() as where:
            with self.assertRaises(l10n.CatalogError):
                self.folder(where).own("ko")

    def test_english_stands_in_for_the_language_whose_file_is_not_utf8(self):
        with tempfile.TemporaryDirectory() as where:
            table = self.folder(where).catalog("ko")
            self.assertEqual(table.get("greeting"), "hello")

    def test_a_missing_check_counts_the_unreadable_language_as_having_nothing(self):
        with tempfile.TemporaryDirectory() as where:
            catalogs = self.folder(where)
            Path(where, "ko.json").write_bytes(b"\xff\xfe\x00")

            class Definition:
                id = "some_capability"

            found = catalogs.missing(Definition)
            self.assertIn(("ko", str(statement.FIELDS[0])), found)


if __name__ == "__main__":
    unittest.main()
