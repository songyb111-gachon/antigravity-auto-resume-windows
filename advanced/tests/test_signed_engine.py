"""Legacy compatibility readers bind reports to the original signed binary."""
from __future__ import annotations

from pathlib import Path
import shutil
import sys
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

from test_engine_moved import TwoBuildsCase, key  # noqa: E402
from antigravity_auto_resume import config  # noqa: E402
from antigravity_auto_resume_advanced.codex.legacy import pairing, transport  # noqa: E402
from antigravity_auto_resume_advanced.codex.legacy.compat import files, probes, views  # noqa: E402
from antigravity_auto_resume.domain.errors import AdapterError  # noqa: E402
from antigravity_auto_resume.win import authenticode  # noqa: E402
from antigravity_auto_resume_advanced.codex.legacy import discovery  # noqa: E402


def package_engine(root, version):
    path = Path(root) / "WindowsApps" / ("OpenAI.Codex_%s_x64__2p2nqsd0c76g0" % version) / "app" / "resources" / "codex.exe"
    path.parent.mkdir(parents=True)
    path.write_bytes(b"MZ-package-" + version.encode())
    return path.resolve()


class SignedEngineCase(TwoBuildsCase):
    """A watcher holding the one build in bin, which passes every check, and the app's package engine beside it,
    signed by OpenAI; every other file is unsigned, and `refused` maps a path to the refusal Windows gives it."""

    def setUp(self):
        super().setUp()
        shutil.rmtree(self.other.parent)
        self.package = package_engine(self.fixture.root, "26.1027.3384.0")
        self.signed, self.refused, self.signatures_read = {key(self.package)}, {}, []
        stub = patch.object(authenticode, "signer", side_effect=self.signer)
        stub.start()
        self.addCleanup(stub.stop)
        pairing._OFFICIAL.clear()
        self.addCleanup(pairing._OFFICIAL.clear)

    def compatible(self, path):
        transport.Backend(self.fixture.home.root, path)._compatible()

    def signer(self, path):
        self.signatures_read.append(key(path))
        if key(path) in self.refused:
            raise AdapterError(self.refused[key(path)])
        if key(path) in self.signed:
            return pairing.OPENAI_SIGNER
        raise AdapterError("unsigned")


class EmptyBinTests(SignedEngineCase):
    def test_a_reader_with_no_watcher_and_nothing_in_bin_starts_no_process(self):
        self.serve(self.package)
        self.first.codex_exe.unlink()
        listed = self.listings
        backend, record = probes.discover(self.fixture.home.root)
        self.assertIsNone(backend, "a per-call reader asks the app nothing where bin is empty, as it never did")
        self.assertEqual(record, {})
        self.assertEqual(self.listings, listed)
        self.assertEqual(self.signatures_read, [])
        with self.assertRaises(config.ConfigError):
            discovery.discover_codex_exe(None, self.compatible, running=pairing.app_engines)
        self.assertEqual(self.listings, listed)
        self.assertEqual(discovery.discover_codex_exe(None, self.compatible, running=pairing.app_engines,
                                                   ask_app_if_none=True), self.package)

    def test_with_the_app_closed_and_nothing_in_bin_nothing_is_found_as_before(self):
        self.first.codex_exe.unlink()
        for rows in ([], AdapterError("process_inventory_unavailable")):
            with self.subTest(rows=rows):
                self.rows = rows
                with self.assertRaisesRegex(config.ConfigError, "No official Codex desktop engine found"):
                    discovery.discover_codex_exe(None, lambda path: None, running=pairing.app_engines)


class NothingChangesTests(SignedEngineCase):
    def test_a_build_in_bin_that_passes_asks_nothing_more_when_nothing_was_seen(self):
        asked = []

        def running():
            asked.append(True)
            return [str(self.package)]
        self.assertEqual(discovery.discover_codex_exe(None, lambda path: None, running=running), self.first.codex_exe)
        self.assertEqual(asked, [])
        self.assertEqual(discovery.discover_codex_exe(None, lambda path: None, running=running, ask_app=True),
                         self.package)
        self.assertEqual(asked, [True], "one process list, not a second")


class NeverDrivenTests(SignedEngineCase):
    def test_a_named_engine_passes_by_its_signature_and_is_refused_without_it(self):
        self.assertEqual(discovery.discover_codex_exe(str(self.package), self.compatible), self.package)
        unsigned = self.fixture.root / "named" / "codex.exe"
        unsigned.parent.mkdir()
        unsigned.write_bytes(b"MZ")
        with self.assertRaisesRegex(AdapterError, "unsupported_codex_location"):
            discovery.discover_codex_exe(str(unsigned), self.compatible)


class ReaderTests(SignedEngineCase):
    """The watcher's report names the engine it drives by a digest of its path: a reader binds it to the app's
    signed engine too, so compatibility reads as it did in bin rather than "engine changed"."""

    def report_on(self, path):
        return {"engine": {"found": True, "path_digest": files.path_digest(path), "signature": files._signature(path)}}

    def test_a_report_on_the_apps_signed_engine_still_binds(self):
        self.serve(self.package)
        self.assertTrue(views._binding_holds(self.report_on(self.package)))
        self.rows = []
        self.assertFalse(views._binding_holds(self.report_on(self.package)), "bound with no app to say so")
        self.serve(self.package)
        unsigned = self.fixture.root / "unsigned" / "codex.exe"
        unsigned.parent.mkdir()
        unsigned.write_bytes(b"MZ")
        self.serve(unsigned)
        self.assertFalse(views._binding_holds(self.report_on(unsigned)))

    def test_a_report_on_a_build_in_bin_reads_no_process_list(self):
        self.serve(self.package)
        listed = self.listings
        self.assertTrue(views._binding_holds(self.report_on(self.first.codex_exe)))
        self.assertEqual(self.listings, listed)
        self.assertEqual(self.signatures_read, [])


if __name__ == "__main__":
    unittest.main()
