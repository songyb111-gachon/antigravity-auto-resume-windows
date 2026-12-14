"""The advanced edition's Codex adapter reads a thread id exactly as the shared vectors say.

Moved from tests/test_domain_vectors.py (ThreadIdTests.test_the_codex_adapter) when the adapter's transport moved from
the standard edition to the advanced edition's codex/legacy package; the vectors stay with the standard tests.
"""
from __future__ import annotations

import unittest

from antigravity_auto_resume_advanced.codex.legacy import windows
from test_domain_vectors import UUIDS, answer


class CodexAdapterThreadIdTests(unittest.TestCase):
    def test_the_codex_adapter(self):
        # Every caller in the adapter turns the ValueError into its own fixed answer, so only
        # its type is part of the contract.
        for name, value in UUIDS.items():
            with self.subTest(name):
                self.assertEqual(answer(lambda: windows.canonical_uuid(value))[0],
                                 "ok" if name == "canonical" else ValueError)


if __name__ == "__main__":
    unittest.main()
