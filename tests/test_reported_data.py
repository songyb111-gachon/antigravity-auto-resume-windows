"""The shipped Antigravity Desktop Reported counts file agrees with its format, starts empty, and stays clean.

src/antigravity_auto_resume/data/reported.json carries the per-version community counts that the product shows
under "Reported by others". Until the Antigravity community folder (docs/evidence/community) is opened and
filed by the GitHub automation, the shipped file must carry no reports (`versions: []`), validate cleanly under
compat/reported.py, stay ASCII and small, and remain separate from data/antigravity_compat.json.
"""
from __future__ import annotations

import json
from pathlib import Path
import tempfile
import unittest

import frozen_registry
from antigravity_auto_resume.compat import desktopdata, reported
from antigravity_auto_resume.domain.vocabulary import BundledState, CompatState, ReportedState

ROOT = Path(__file__).resolve().parents[1]
COUNTS = ROOT / "src" / "antigravity_auto_resume" / "data" / "reported.json"
COMPAT = ROOT / "src" / "antigravity_auto_resume" / "data" / "antigravity_compat.json"
COMMUNITY = ROOT / "docs" / "evidence" / "community"


def held(path: Path, *, community: Path | None = None) -> list:
    """Every way a shipped counts file fails its repository invariants; [] when it holds."""
    problems = []
    if not path.is_file():
        return ["data/reported.json is missing"]
    raw = path.read_bytes()
    try:
        raw.decode("ascii")
    except UnicodeDecodeError:
        problems.append("data/reported.json is not ASCII")
    try:
        table = reported.parse(raw)
    except desktopdata.DataRefused as exc:
        return problems + ["data/reported.json is refused: %s" % exc.code]
    document = json.loads(raw.decode("utf-8"))
    versions = [entry["version"] for entry in document["versions"]]
    if versions != sorted(versions):
        problems.append("data/reported.json versions are not sorted")
    if community is not None and not community.exists() and table:
        problems.append("data/reported.json names versions before docs/evidence/community exists")
    return problems


class RepositoryTests(unittest.TestCase):
    def test_the_shipped_counts_file_holds(self):
        self.assertEqual(held(COUNTS, community=COMMUNITY), [])
        standing, table = reported.read(COUNTS)
        self.assertEqual(standing, BundledState.OK)
        self.assertEqual(table, {})

    def test_until_the_folder_exists_the_counts_name_nothing(self):
        if COMMUNITY.exists():
            self.skipTest("the community folder is open")
        document = json.loads(COUNTS.read_text(encoding="utf-8"))
        self.assertEqual(document["format"], reported.FORMAT)
        self.assertEqual(document["versions"], [])
        self.assertNotIn("codex", json.dumps(document).lower())

    def test_the_frozen_stand_in_is_read_instead_of_the_live_file_by_whoever_freezes(self):
        """The pictures and the tests of behaviour read sample counts for the Desktop they describe, so a report
        filed later cannot make one stale (tests/frozen_registry.py); the live file is held by the tests above."""
        self.assertEqual(held(frozen_registry.REPORTED_DESKTOP), [])
        self.assertEqual(reported.BUNDLED, COUNTS)
        with frozen_registry.frozen():
            self.assertEqual(reported.BUNDLED, frozen_registry.REPORTED_DESKTOP)
            found = reported.lookup("2.38.0")
        self.assertEqual((found["state"], found["reports"], found["worked"], found["failed"]),
                         (ReportedState.REPORTED, 5, 3, 1))
        self.assertEqual(reported.BUNDLED, COUNTS)

    def test_counts_and_desktop_compat_never_name_each_other(self):
        counts_text = COUNTS.read_text(encoding="utf-8")
        compat_text = COMPAT.read_text(encoding="utf-8")
        for word in CompatState:
            self.assertNotIn('"%s"' % word, counts_text)
        self.assertNotIn("reported", compat_text.lower())


class ScratchTests(unittest.TestCase):
    """The same invariants exercised on a scratch file, and each way to break one."""

    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.counts = self.root / "reported.json"
        self.community = self.root / "community"

    def write(self, document) -> None:
        self.counts.write_bytes(json.dumps(document, indent=2).encode("utf-8"))

    def test_a_consistent_empty_and_populated_file_hold(self):
        self.write({"format": reported.FORMAT, "versions": []})
        self.assertEqual(held(self.counts, community=self.community), [])
        self.community.mkdir()
        self.write({"format": reported.FORMAT, "versions": [
            {"version": "2.38.0", "reports": 2, "worked": 2, "failed": 1, "neither": 0, "both": 1},
            {"version": "2.39.1.4", "reports": 1, "worked": 0, "failed": 0, "neither": 1, "both": 0},
        ]})
        self.assertEqual(held(self.counts, community=self.community), [])
        self.assertEqual(reported.lookup("2.38.0", path=self.counts),
                         {"state": ReportedState.REPORTED, "reports": 2, "worked": 2,
                          "failed": 1, "neither": 0, "both": 1})

    def test_unsorted_or_premature_or_invalid_files_are_caught(self):
        self.write({"format": reported.FORMAT, "versions": [
            {"version": "2.38.0", "reports": 1, "worked": 1, "failed": 0, "neither": 0, "both": 0},
        ]})
        self.assertIn("data/reported.json names versions before docs/evidence/community exists",
                      held(self.counts, community=self.community))
        self.community.mkdir()
        self.write({"format": reported.FORMAT, "versions": [
            {"version": "2.39.0", "reports": 1, "worked": 1, "failed": 0, "neither": 0, "both": 0},
            {"version": "2.38.0", "reports": 1, "worked": 1, "failed": 0, "neither": 0, "both": 0},
        ]})
        self.assertIn("data/reported.json versions are not sorted",
                      held(self.counts, community=self.community))
        self.write({"format": reported.FORMAT, "versions": [
            {"version": "2.38.0", "reports": 1, "worked": 2, "failed": 0, "neither": 0, "both": 0},
        ]})
        self.assertIn("data/reported.json is refused: invalid_field",
                      held(self.counts, community=self.community))


if __name__ == "__main__":
    unittest.main()
