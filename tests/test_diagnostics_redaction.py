"""Synthetic diagnostics redaction cases, including escaped paths and addresses."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path
import time
import unittest

from antigravity_auto_resume import diagnostics

TABLE = json.loads((Path(__file__).resolve().parent / "data" / "redaction_table.json")
                   .read_text(encoding="utf-8").replace("{users-dir}", "Users").replace("{home-dir}", "home"))


def redactor(user):
    redact = diagnostics.Redactor()
    redact._key, redact._user = bytes(16), user
    return redact


def made_lines(made):
    """Deterministically generated lines: (user, line)."""
    seed = made["seed"]

    def pick(count):
        nonlocal seed
        seed = (seed * 1664525 + 1013904223) % 2 ** 32
        return (seed >> 8) % count
    for _ in range(made["count"]):
        user = made["users"][pick(len(made["users"]))]
        yield user, "".join(made["pieces"][pick(len(made["pieces"]))] for _ in range(1 + pick(9)))


class RedactionTableTests(unittest.TestCase):
    def test_every_line_of_the_table(self):
        self.assertGreaterEqual(len(TABLE["lines"]), 80)
        for user, line, hidden in TABLE["lines"]:
            with self.subTest(line):
                self.assertEqual(redactor(user).text(line), hidden)

    def test_json_stays_json(self):
        """Hiding never takes the backslash of an escape and leaves the rest of it."""
        read = 0
        for user, line, _hidden in TABLE["lines"]:
            try:
                json.loads(line)
            except ValueError:
                continue
            with self.subTest(line):
                json.loads(redactor(user).text(line))
                read += 1
        self.assertGreater(read, 8)

    def test_the_made_lines_are_hidden_as_the_reference_hides_them(self):
        digest = hashlib.sha256()
        for user, line in made_lines(TABLE["made"]):
            digest.update((redactor(user).text(line) + "\n").encode("utf-8"))
        self.assertEqual(digest.hexdigest(), TABLE["made"]["sha256"])

    def test_two_keys_hidden_alike_keep_their_values(self):
        hidden = diagnostics._redacted({"C:\\A": 1, "D:\\B": 2, "<path> (2)": 3, "/home/c": 4}, redactor("ana"))
        self.assertEqual(hidden, {"<path>": 1, "<path> (2)": 2, "<path> (2) (2)": 3, "<path> (3)": 4})

    def test_a_long_line_is_read_in_one_pass(self):
        """Ten times the line takes about ten times as long, never a hundred."""
        for piece in ("\\", "\\\"", "a@", "%40", "=%40", "' ", "'C:\\a b", "/a", " a\\n", "\"\\n\" ", "https://a@", "a=b."):
            def seconds(length):
                line = "\"C:\\" + piece * (length // len(piece)) + "@example.org"
                redact, best = redactor("Li"), 1e9
                for _ in range(3):
                    began = time.process_time()
                    redact.text(line)
                    best = min(best, time.process_time() - began)
                return best
            with self.subTest(piece):
                self.assertLess(seconds(200_000), 40 * seconds(20_000) + 0.5)


if __name__ == "__main__":
    unittest.main()
