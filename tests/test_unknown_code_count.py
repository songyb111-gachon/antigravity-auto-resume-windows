"""Historical self-check entries remain readable under the Desktop watcher."""
from __future__ import annotations

import json
import unittest

from antigravity_auto_resume.domain import public


class UnknownCodeCountTests(unittest.TestCase):
    def test_the_stored_shape_is_what_every_reader_reads(self):
        """selfcheck.json keeps {"code", "count"} as v0.6.26-beta wrote it: the reader of either version takes it."""
        found = {"code": "betaFault", "count": 1}
        note = public.self_check_note(500.0, None, found)
        read = public.self_check(json.loads(json.dumps(note)), 500.0)
        self.assertEqual(read["unknown_error"], {"code": "betaFault", "count": 1})


if __name__ == "__main__":
    unittest.main()
