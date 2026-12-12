"""The engine accepts the source's classified records through a shared contract."""
from __future__ import annotations

import unittest

from antigravity_auto_resume.codex import detect as detect_codex
from antigravity_auto_resume.codex.errors import AdapterError, HistoryNotYet, SourceError
from antigravity_auto_resume.domain import errors
from antigravity_auto_resume.windows import AdapterError as WindowsAdapterError


ROW = {
    "thread_id": "11111111-1111-4111-8111-111111111111",
    "turn_id": "22222222-2222-4222-8222-222222222222",
    "ordinal": 1, "status": "failed", "category": "usage_limit",
    "started_at": 1796724000.0, "completed_at": 1796724001.0,
}


class TurnContractTests(unittest.TestCase):
    def test_only_the_source_can_classify_a_raw_failure(self):
        raw = dict(ROW, codexErrorInfo="usageLimitExceeded")
        raw.pop("category")
        self.assertIsNone(errors.detect(raw))
        detected = errors.detect(ROW)
        self.assertIsNotNone(detected)
        self.assertEqual(detected, detect_codex(raw))

    def test_invalid_categories_cannot_be_reclassified_or_forwarded(self):
        self.assertIsNone(errors.detect(dict(ROW, category=[], codexErrorInfo="usageLimitExceeded")))

    def test_legacy_error_imports_are_the_shared_types(self):
        self.assertIs(AdapterError, errors.AdapterError)
        self.assertIs(WindowsAdapterError, errors.AdapterError)
        self.assertIs(HistoryNotYet, errors.HistoryNotYet)
        self.assertIs(SourceError, errors.SourceError)
