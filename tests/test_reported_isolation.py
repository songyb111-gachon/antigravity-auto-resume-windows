"""Reported informs and decides nothing: it never raises a tier and never changes behaviour.

Held two ways, because a rule only tested once is a rule the next change forgets:

1. By structure. The counts are read by one module, compat/reported.py, and only the view may
   import it - the view shows them. The modules that decide - the engine, the watcher's loop,
   compat/desktopdata.py, compat/probes.py, the control layer's policy, the gates, the Antigravity
   adapters, the popup and the tray - never import it and never spell its file, its format or its key.
2. By behaviour. Across counts files that are absent, claim 1,000 reports that worked, claim
   1,000 that failed, or are broken, and across every Desktop version and compatibility data source,
   the verdict, the gate's word and what the watcher logs are the same. A version with no entry stays
   COMPATIBLE with 1,000 reports that it worked; INCOMPATIBLE stays blocked; VERIFIED stays VERIFIED
   with 1,000 that it failed; an unreadable version stays UNKNOWN.
"""
from __future__ import annotations

import ast
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)        # srcscan lives next to this file

import srcscan  # noqa: E402
from antigravity_auto_resume import config  # noqa: E402
from antigravity_auto_resume.compat import desktopdata, probes, reported  # noqa: E402

PACKAGE = srcscan.PACKAGE
READER = PACKAGE + ".compat.reported"
# The one module that may read the counts: the view, which shows them.
MAY_IMPORT = {PACKAGE + ".compat.views"}
# The modules that decide, and must never name Reported at all.
DECIDING = ("engine/", "runtime/", "ui/", "compat/desktopdata.py", "compat/probes.py",
            "control/policy.py", "domain/gates.py", "antigravity/")
WORDS = ("reported", "reported.json", reported.FORMAT)

VERIFIED_HERE = "2.38.0"          # marked VERIFIED in the refreshed fixture
CHECKED_HERE = "2.39.0"           # marked CHECKED in the refreshed fixture
NOTHING_SAID = "99.0.0"           # covered only by default
MARKED = "99.1.0"                 # marked INCOMPATIBLE in the refreshed fixture
VERSIONS = (VERIFIED_HERE, CHECKED_HERE, NOTHING_SAID, MARKED, None)


def counts(**by_version) -> bytes:
    return json.dumps({"format": reported.FORMAT, "versions": [
        dict(version=version, **entry) for version, entry in sorted(by_version.items())]}).encode("ascii")


def claim(worked=0, failed=0):
    reports = max(worked, failed)
    both = worked + failed - reports
    return {"reports": reports, "worked": worked, "failed": failed, "neither": 0, "both": both}


EVERY = {version: None for version in VERSIONS if version}
VARIANTS = {
    "absent": None,
    "worked": counts(**{version: claim(worked=1000) for version in EVERY}),
    "failed": counts(**{version: claim(failed=1000) for version in EVERY}),
    "broken": b'{"format": "' + reported.FORMAT.encode() + b'", "versions": [{"version": 7}]}',
}


def refreshed_data():
    return {"format": desktopdata.DESKTOP_DATA_FORMAT, "sequence": 99, "published": "2026-12-15",
            "default": "COMPATIBLE",
            "versions": {VERIFIED_HERE: "VERIFIED", CHECKED_HERE: "CHECKED", MARKED: "INCOMPATIBLE"}}


class StructureTests(unittest.TestCase):
    def test_only_the_view_imports_the_reader(self):
        importers = {module for module, targets in srcscan.import_graph(lazy=True).items() if READER in targets}
        self.assertLessEqual(importers, MAY_IMPORT)
        self.assertIn(READER, srcscan.modules(), "the reader is tracked, or this scan proves nothing")

    def test_the_package_does_not_hand_it_on(self):
        """compat/__init__.py does not re-export it, so `compat.X` never reaches it by accident."""
        source = (srcscan.SRC / PACKAGE / "compat" / "__init__.py").read_text(encoding="utf-8")
        self.assertNotIn("reported", source)

    def deciding_files(self):
        found = []
        for path in srcscan.package_files():
            name = srcscan.relative(path)
            inner = name[len(PACKAGE) + 1:] if name.startswith(PACKAGE + "/") else name
            if any(inner == rule or (rule.endswith("/") and inner.startswith(rule)) for rule in DECIDING):
                found.append(path)
        return found

    def test_the_modules_that_decide_never_name_it(self):
        found = self.deciding_files()
        self.assertGreater(len(found), 30, "the scan found too few modules to mean anything")
        for path in found:
            tree = ast.parse(srcscan.read(path))
            with self.subTest(srcscan.relative(path)):
                for _node, value in srcscan.string_constants(tree):
                    self.assertNotIn(value, WORDS)
                    self.assertNotIn(reported.FORMAT, value)
                    self.assertNotIn("reported.json", value)
                for entry in srcscan.imports(path):
                    self.assertNotEqual(entry.target, READER)
                for node in ast.walk(tree):
                    if isinstance(node, (ast.Import, ast.ImportFrom)):
                        self.assertNotIn("reported", [alias.name for alias in node.names])


class BehaviourTests(unittest.TestCase):
    """The grid: every compatibility verdict and watcher gate word, under every counts file."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.bundled = desktopdata.read_desktop_data(desktopdata.BUNDLED_DESKTOP_DATA)
        self.refreshed_file = self.root / "refreshed.json"
        self.refreshed_file.write_text(json.dumps(refreshed_data()), encoding="utf-8")

    def use(self, variant):
        """Put a counts file where the product reads it, or none."""
        path = self.root / variant / "reported.json"
        path.parent.mkdir(parents=True, exist_ok=True)
        if VARIANTS[variant] is not None:
            path.write_bytes(VARIANTS[variant])
        reported._held.clear()
        return patch.object(reported, "BUNDLED", path)

    def decisions(self, variant):
        said = {}
        for mode in ("bundled", "refreshed", "none"):
            paths = config.Paths(self.root / ("dec-%s-%s" % (variant, mode)))
            paths.ensure()
            bundled_path = self.root / "missing-bundled.json" if mode == "none" else desktopdata.BUNDLED_DESKTOP_DATA
            if mode == "refreshed":
                res = desktopdata.import_desktop_data(paths, self.refreshed_file)
                self.assertTrue(res["imported"])
            for version in VERSIONS:
                compat_view = desktopdata.desktop_compatibility(paths, version, bundled_path=bundled_path)
                logs = []
                exe = paths.home / "Antigravity.exe"
                exe.write_bytes(b"MZ")
                found_desktop = probes.DesktopFound(exe, probes.RUNNING) if version else probes.DesktopFound(None, probes.NONE)
                verdict = desktopdata.DesktopVerdict(paths, log=logs.append,
                                                     version=lambda v=version: v,
                                                     executable=lambda f=found_desktop: f,
                                                     bundled_path=bundled_path)
                said[(mode, version)] = (
                    compat_view["compatibility"],
                    compat_view["compatibility_data"]["source"],
                    compat_view["compatibility_data"]["sequence"],
                    verdict.word(),
                    verdict.gate_word(),
                    tuple(logs),
                )
        return said

    def test_the_variants_do_say_different_things(self):
        """So the grid below compares something: what Reported itself says moves with the file."""
        answers = set()
        for variant in VARIANTS:
            with self.use(variant):
                answers.add(json.dumps(reported.lookup(NOTHING_SAID), sort_keys=True))
        self.assertEqual(len(answers), len(VARIANTS))

    def test_no_decision_moves_whatever_the_counts_say(self):
        found = {}
        for variant in VARIANTS:
            with self.use(variant):
                found[variant] = self.decisions(variant)
        for variant in VARIANTS:
            with self.subTest(variant):
                self.assertEqual(found[variant], found["absent"])
        for entry in found["worked"].values():
            for line in entry[-1]:
                self.assertNotIn("reported", line.lower())

    def test_the_named_cases(self):
        paths = config.Paths(self.root / "named")
        paths.ensure()
        self.assertTrue(desktopdata.import_desktop_data(paths, self.refreshed_file)["imported"])
        with self.use("worked"):
            self.assertEqual(reported.lookup(NOTHING_SAID)["worked"], 1000)
            self.assertEqual(desktopdata.desktop_compatibility(paths, NOTHING_SAID)["compatibility"], "COMPATIBLE")
            self.assertEqual(desktopdata.desktop_compatibility(paths, MARKED)["compatibility"], "INCOMPATIBLE")
            self.assertEqual(desktopdata.desktop_compatibility(paths, None)["compatibility"], "UNKNOWN")
        with self.use("failed"):
            self.assertEqual(reported.lookup(VERIFIED_HERE)["failed"], 1000)
            self.assertEqual(desktopdata.desktop_compatibility(paths, VERIFIED_HERE)["compatibility"], "VERIFIED")


if __name__ == "__main__":
    unittest.main()
