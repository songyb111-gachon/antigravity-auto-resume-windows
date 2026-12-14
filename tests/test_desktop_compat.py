"""The Antigravity Desktop compatibility data (compat/desktopdata.py): its reader, the copy in force, the verdict and
the import and refresh that keep it current.

The maintainer, 2026-12-14: a compatibility feature, with no measurement records, every version compatible for now,
and an update path for later. The gate's side is in tests/test_desktop_runtime.py (a planted INCOMPATIBLE holds every
send with engine_incompatible; an unreadable version is unknown and sends nothing), the bootstrap's in
tests/test_compat_bootstrap.py and the window's in tests/test_gui_compat.py.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from antigravity_auto_resume import config
from antigravity_auto_resume.compat import desktopdata
from antigravity_auto_resume.domain.compat_vocabulary import CompatState, ImportReason, RefreshAnswer

BUNDLED = desktopdata.BUNDLED_DESKTOP_DATA
BUNDLED_SEQUENCE = json.loads(BUNDLED.read_text(encoding="utf-8"))["sequence"]


def document(**changes):
    value = {"format": desktopdata.DESKTOP_DATA_FORMAT, "sequence": BUNDLED_SEQUENCE + 1, "published": "2026-12-14",
             "default": "COMPATIBLE", "versions": {"2.38.0": "INCOMPATIBLE"}}
    value.update(changes)
    return value


def encoded(value) -> bytes:
    return json.dumps(value).encode("utf-8")


class BundledDataTests(unittest.TestCase):
    def test_the_bundled_data_is_every_version_compatible_and_nothing_else(self):
        """Today's data (the maintainer, 2026-12-14: "측정 기록은 넣지 말고 우선은 호환됨만 뜨게"): one closed shape,
        the default compatible, no version named, no record or evidence of any kind."""
        raw = json.loads(BUNDLED.read_text(encoding="utf-8"))
        self.assertEqual(set(raw), set(desktopdata.FIELDS))
        data = desktopdata.read_desktop_data(BUNDLED)
        self.assertEqual((data["default"], data["versions"]), ("COMPATIBLE", {}))
        self.assertGreaterEqual(data["sequence"], 1)
        self.assertIn(b"\r\n", BUNDLED.read_bytes(), "kept with the repository's line endings")

    def test_the_words_are_the_registry_vocabulary_and_each_has_a_gate_word(self):
        self.assertEqual(set(desktopdata.WORDS), set(CompatState))
        self.assertEqual(set(desktopdata.GATE_WORDS), set(CompatState))
        self.assertEqual({word: desktopdata.GATE_WORDS[word].value for word in CompatState}, {
            "VERIFIED": "verified", "CHECKED": "checked", "COMPATIBLE": "structurally_compatible",
            "FAILED_HERE": "failed_here", "INCOMPATIBLE": "incompatible", "UNKNOWN": "unknown"})
        self.assertLessEqual(set(desktopdata.REFUSALS), set(ImportReason))


class ReaderTests(unittest.TestCase):
    def refused(self, raw):
        with self.assertRaises(desktopdata.DataRefused) as caught:
            desktopdata.parse_desktop_data(raw)
        return caught.exception.code

    def test_a_valid_document_is_read_whole(self):
        data = desktopdata.parse_desktop_data(encoded(document(versions={"2.38.0": "INCOMPATIBLE",
                                                                         "2.39.1.4": "VERIFIED"})))
        self.assertEqual(data, {"sequence": BUNDLED_SEQUENCE + 1, "published": "2026-12-14", "default": "COMPATIBLE",
                                "versions": {"2.38.0": "INCOMPATIBLE", "2.39.1.4": "VERIFIED"}})

    def test_each_rule_refuses_with_its_own_code(self):
        too_many = {"2.%d.0" % n: "COMPATIBLE" for n in range(desktopdata.MAX_VERSIONS + 1)}
        cases = {
            "not bytes": ("text", "not_json"),
            "over the cap": (b" " * (desktopdata.DESKTOP_DATA_MAX_BYTES + 1), "too_large"),
            "not utf-8": (b'{"format": "\xff"}', "not_json"),
            "a byte order mark": (b"\xef\xbb\xbf" + encoded(document()), "not_json"),
            "not json": (b"{", "not_json"),
            "a duplicate key": (b'{"sequence": 1, "sequence": 2}', "duplicate_key"),
            "NaN": (b'{"a": NaN}', "not_finite"),
            "a huge float": (b'{"a": 1e999}', "not_finite"),
            "too deep": (b"[" * 100000 + b"]" * 100000, "too_deep"),
            "a list": (b"[]", "not_an_object"),
            "another format": (encoded(document(format="antigravity-auto-resume-desktop-compat/2")), "unknown_format"),
            "the Codex registry's format": (encoded(document(format="codex-auto-resume-compat/1")), "unknown_format"),
            "a field more": (encoded(document(evidence=[])), "invalid_field"),
            "a field less": (encoded({k: v for k, v in document().items() if k != "published"}), "invalid_field"),
            "sequence zero": (encoded(document(sequence=0)), "invalid_field"),
            "sequence true": (encoded(document(sequence=True)), "invalid_field"),
            "sequence text": (encoded(document(sequence="2")), "invalid_field"),
            "sequence float": (encoded(document(sequence=2.0)), "invalid_field"),
            "sequence too big": (encoded(document(sequence=2 ** 31)), "invalid_field"),
            "a time, not a day": (encoded(document(published="2026-12-14T00:00:00Z")), "invalid_field"),
            "no such day": (encoded(document(published="2026-02-30")), "invalid_field"),
            "a lower-case word": (encoded(document(default="compatible")), "invalid_field"),
            "a word of no vocabulary": (encoded(document(default="WORKS")), "invalid_field"),
            "versions a list": (encoded(document(versions=[])), "invalid_field"),
            "a version with a prefix": (encoded(document(versions={"v2.38.0": "COMPATIBLE"})), "invalid_field"),
            "a version of two parts": (encoded(document(versions={"2.38": "COMPATIBLE"})), "invalid_field"),
            "a leading zero": (encoded(document(versions={"2.038.0": "COMPATIBLE"})), "invalid_field"),
            "a zero fourth part": (encoded(document(versions={"2.38.0.0": "COMPATIBLE"})), "invalid_field"),
            "a record, not a word": (encoded(document(versions={"2.38.0": {"state": "VERIFIED"}})), "invalid_field"),
            "too many versions": (encoded(document(versions=too_many)), "too_many"),
        }
        for name, (raw, code) in cases.items():
            with self.subTest(name):
                self.assertEqual(self.refused(raw), code)
                self.assertIn(code, desktopdata.REFUSALS)

    def test_a_refusal_carries_only_its_code(self):
        refused = desktopdata.DataRefused("something the caller made up")
        self.assertEqual(refused.code, "invalid_field")

    def test_a_link_a_folder_and_an_oversized_file_are_refused_before_reading(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            self.assertEqual(self.code_of(root), "unreadable")
            self.assertEqual(self.code_of(root / "missing.json"), "unreadable")
            big = root / "big.json"
            big.write_bytes(b" " * (desktopdata.DESKTOP_DATA_MAX_BYTES + 1))
            with patch.object(Path, "read_bytes", side_effect=AssertionError("read")):
                self.assertEqual(self.code_of(big), "too_large")

    @staticmethod
    def code_of(path):
        try:
            desktopdata.read_desktop_data(path)
        except desktopdata.DataRefused as refused:
            return refused.code
        return None


class Installation(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.paths = config.Paths(self.root / "home")
        self.paths.ensure()

    def write(self, name, value) -> Path:
        path = self.root / name
        path.write_bytes(encoded(value) if isinstance(value, dict) else value)
        return path

    def imported(self, value, name="download.json"):
        return desktopdata.import_desktop_data(self.paths, self.write(name, value))


class InForceTests(Installation):
    def test_with_no_refreshed_copy_the_bundled_data_is_in_force(self):
        found = desktopdata.desktop_data(self.paths)
        self.assertEqual((found["source"], found["sequence"], found["refreshed"]),
                         ("bundled", BUNDLED_SEQUENCE, "absent"))

    def test_a_newer_refreshed_copy_is_in_force_and_an_older_or_equal_one_is_not(self):
        self.assertTrue(self.imported(document())["imported"])
        found = desktopdata.desktop_data(self.paths)
        self.assertEqual((found["source"], found["sequence"]), ("cache", BUNDLED_SEQUENCE + 1))
        self.assertEqual(found["data"]["versions"], {"2.38.0": "INCOMPATIBLE"})
        # A copy no newer than the bundled data - left by an older installation - is superseded by it.
        bundled = json.loads(BUNDLED.read_text(encoding="utf-8"))
        later = self.write("later.json", dict(bundled, sequence=BUNDLED_SEQUENCE + 5))
        found = desktopdata.desktop_data(self.paths, bundled_path=later)
        self.assertEqual((found["source"], found["sequence"], found["refreshed"]),
                         ("bundled", BUNDLED_SEQUENCE + 5, "superseded"))

    def test_a_damaged_refreshed_copy_is_ignored_and_said(self):
        self.paths.desktop_compat_file.write_bytes(b'{"format": broken')
        found = desktopdata.desktop_data(self.paths)
        self.assertEqual((found["source"], found["refreshed"]), ("bundled", "not_json"))
        said = []
        verdict = desktopdata.DesktopVerdict(self.paths, log=said.append, version=lambda: "2.38.0",
                                             executable=lambda: None)
        self.assertEqual(verdict.word(), "COMPATIBLE")
        self.assertEqual(said[0], "compatibility: the refreshed data could not be used (not_json); it is ignored")
        self.assertEqual(said[1], "compatibility: COMPATIBLE for Desktop 2.38.0 (not found; data bundled #%d)"
                         % BUNDLED_SEQUENCE)
        verdict.word()
        self.assertEqual(len(said), 2, "said once, not every tick")

    def test_no_readable_data_at_all_is_what_the_relay_alone_decided(self):
        """G10: with no data the gate decides what it decided before there was any - a readable version sends."""
        missing = self.root / "no-bundled.json"
        found = desktopdata.desktop_data(self.paths, bundled_path=missing)
        self.assertEqual((found["source"], found["sequence"]), ("none", None))
        self.assertEqual(desktopdata.verdict_for("2.38.0", None), "COMPATIBLE")


class VerdictTests(Installation):
    def test_todays_data_says_compatible_for_every_readable_version(self):
        for version in ("2.38.0", "0.0.1", "65535.65535.65535.65535"):
            with self.subTest(version):
                self.assertEqual(desktopdata.desktop_compatibility(self.paths, version)["compatibility"],
                                 "COMPATIBLE")

    def test_a_version_that_cannot_be_read_is_unknown_never_compatible(self):
        for version in (None, "", "2.38", "v2.38.0", 2, "2.38.0 "):
            with self.subTest(version=version):
                view = desktopdata.desktop_compatibility(self.paths, version)
                self.assertEqual(view["compatibility"], "UNKNOWN")
                self.assertEqual(desktopdata.verdict_for(version, None), "UNKNOWN")

    def test_the_data_names_a_version_and_its_default_covers_the_rest(self):
        self.imported(document(default="CHECKED", versions={"2.38.0": "INCOMPATIBLE"}))
        view = desktopdata.desktop_compatibility(self.paths, "2.38.0")
        self.assertEqual(view, {"compatibility": "INCOMPATIBLE",
                                "compatibility_data": {"source": "cache", "sequence": BUNDLED_SEQUENCE + 1}})
        self.assertEqual(desktopdata.desktop_compatibility(self.paths, "2.39.0")["compatibility"], "CHECKED")

    def test_the_watcher_reads_again_only_when_a_file_it_rests_on_changes(self):
        version = {"now": "2.38.0"}
        calls = []

        def read():
            calls.append(1)
            return version["now"]
        exe = self.write("Antigravity.exe", b"MZ")
        verdict = desktopdata.DesktopVerdict(self.paths, version=read, executable=lambda: exe)
        self.assertEqual(verdict.gate_word(), "structurally_compatible")
        verdict.gate_word()
        self.assertEqual(len(calls), 1)
        self.imported(document())
        self.assertEqual(verdict.gate_word(), "incompatible")
        exe.write_bytes(b"MZ, updated")
        version["now"] = "2.39.0"
        self.assertEqual(verdict.gate_word(), "structurally_compatible")
        self.assertEqual(len(calls), 3, "once at first, once for the data, once for the Desktop")

    def test_the_probes_are_looked_up_when_called(self):
        from antigravity_auto_resume.compat import probes

        verdict = desktopdata.DesktopVerdict(self.paths)
        with patch.object(probes, "find_desktop", return_value=probes.DesktopFound(None, probes.NONE)):
            self.assertEqual(verdict.gate_word(), "unknown")


class ImportTests(Installation):
    def test_a_valid_newer_file_is_kept_canonical(self):
        answer = self.imported(document())
        self.assertEqual(answer, {"imported": True, "reason": None, "sequence": BUNDLED_SEQUENCE + 1})
        kept = json.loads(self.paths.desktop_compat_file.read_text(encoding="utf-8"))
        self.assertEqual(kept, document())
        self.assertEqual([p.name for p in self.paths.desktop_compat_file.parent.glob("desktop-compat.*.tmp")], [])

    def test_the_bundled_sequence_itself_is_accepted_as_a_refresh_that_changed_nothing(self):
        """What a refresh fetches today is the bundled file itself: `refreshed <sequence>`, as v0.6.26 answered."""
        answer = desktopdata.import_desktop_data(self.paths, BUNDLED)
        self.assertEqual(answer, {"imported": True, "reason": None, "sequence": BUNDLED_SEQUENCE})
        self.assertEqual(desktopdata.desktop_data(self.paths)["source"], "bundled")

    def test_refusals_leave_the_copy_there_was(self):
        self.assertTrue(self.imported(document(sequence=BUNDLED_SEQUENCE + 3))["imported"])
        before = self.paths.desktop_compat_file.read_bytes()
        cases = {
            "rollback below the copy": (document(sequence=BUNDLED_SEQUENCE + 2), "rollback"),
            "too far ahead": (document(sequence=BUNDLED_SEQUENCE + desktopdata.MAX_SEQUENCE_LEAD + 1),
                              "invalid_field"),
            "invalid": (document(default="SURE"), "invalid_field"),
            "not json": (b"{", "not_json"),
        }
        for name, (value, reason) in cases.items():
            with self.subTest(name):
                answer = self.imported(value)
                self.assertEqual((answer["imported"], answer["reason"]), (False, reason))
                self.assertEqual(self.paths.desktop_compat_file.read_bytes(), before)
        if BUNDLED_SEQUENCE > 1:
            self.assertEqual(self.imported(document(sequence=BUNDLED_SEQUENCE - 1))["reason"], "rollback")

    def test_only_a_json_file_is_read(self):
        for name in ("download.txt", "download"):
            with self.subTest(name):
                self.assertEqual(self.imported(document(), name=name)["reason"], "not_a_json_file")
        self.assertEqual(desktopdata.import_desktop_data(self.paths, None)["reason"], "not_a_json_file")

    def test_a_write_that_fails_is_its_own_answer(self):
        with patch.object(desktopdata, "write_json_atomic", side_effect=OSError("disk full")):
            answer = self.imported(document())
        self.assertEqual((answer["imported"], answer["reason"]), (False, "write_failed"))
        self.assertFalse(self.paths.desktop_compat_file.exists())


class RefreshTests(Installation):
    def run_refresh(self, stdout="", code=0, raises=None):
        seen = {}

        def runner(argv, **kwargs):
            seen.update(argv=argv, **kwargs)
            if raises:
                raise raises
            return subprocess.CompletedProcess(argv, code, stdout=stdout)
        script = self.write("bootstrap.ps1", b"# stand-in")
        answer = desktopdata.refresh_from_main(self.paths.home, script=script, runner=runner)
        return answer, seen

    def test_each_answer_with_the_exit_code_it_must_come_with(self):
        cases = {("Asking...\ncompatibility: refreshed 4\n", 0): ("refreshed", 4, None),
                 ("compatibility: refused rollback\n", 13): ("refused", None, "rollback"),
                 ("compatibility: refused made_up\n", 13): ("refused", None, None),
                 ("compatibility: unavailable\n", 12): ("unavailable", None, None),
                 ("compatibility: refreshed 4\n", 13): ("failed", None, None),
                 ("compatibility: unavailable\n", 0): ("failed", None, None),
                 ("compatibility: whatever\n", 0): ("failed", None, None),
                 ("nothing said\n", 0): ("failed", None, None)}
        for (stdout, code), expected in cases.items():
            with self.subTest(stdout=stdout, code=code):
                answer, _ = self.run_refresh(stdout, code)
                self.assertEqual((answer["answer"], answer["sequence"], answer["reason"]), expected)
                self.assertIn(answer["answer"], desktopdata.ANSWERS)

    def test_it_starts_this_installations_bootstrap_hidden_for_this_home(self):
        _answer, seen = self.run_refresh("compatibility: unavailable\n", 12)
        self.assertEqual(seen["argv"][-3:], ["-File", str(self.root / "bootstrap.ps1"), "-Compatibility"])
        self.assertEqual(seen["creationflags"], getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.assertIs(seen["shell"], False)
        self.assertEqual(seen["env"]["ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME"], str(self.paths.home))
        self.assertEqual(seen["timeout"], desktopdata.REFRESH_SECONDS)

    def test_a_refresh_that_could_not_run_says_so(self):
        answer, _ = self.run_refresh(raises=subprocess.TimeoutExpired("powershell", 1))
        self.assertEqual(answer["answer"], RefreshAnswer.UNAVAILABLE)
        answer, _ = self.run_refresh(raises=OSError("gone"))
        self.assertEqual(answer["answer"], RefreshAnswer.FAILED)
        missing = desktopdata.refresh_from_main(self.paths.home, script=self.root / "absent.ps1",
                                                runner=lambda *a, **k: self.fail("started"))
        self.assertEqual(missing["answer"], RefreshAnswer.INCOMPLETE)

    def test_the_exit_codes_are_the_bootstraps(self):
        text = (config.PROJECT_ROOT / "scripts" / "bootstrap.ps1").read_text(encoding="utf-8")
        self.assertIn("$ExitCompatibilityRefused = %d" % desktopdata.ANSWER_EXITS["refused"], text)
        self.assertIn("$ExitUnavailable = %d" % desktopdata.ANSWER_EXITS["unavailable"], text)
        self.assertIn("$CompatibilityMaxBytes = %d" % desktopdata.DESKTOP_DATA_MAX_BYTES, text)


class ReleaseTests(unittest.TestCase):
    """Both archives carry the data, and a build cannot ship data the product would refuse (build/make_release.py)."""

    @classmethod
    def setUpClass(cls):
        import importlib.util

        spec = importlib.util.spec_from_file_location("make_release_desktop_compat",
                                                      config.PROJECT_ROOT / "build" / "make_release.py")
        cls.builder = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.builder)

    def stage(self, data):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        stage = Path(folder.name)
        for name in self.builder.REQUIRED_APP_FILES:
            target = stage / "payload" / "app" / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(b"/* stand-in */")
        target = stage / "payload" / "app" / "src" / "antigravity_auto_resume" / "data" / "antigravity_compat.json"
        if data is None:
            target.unlink()
        else:
            target.write_bytes(data)
        return stage

    def test_the_data_is_required_and_validated_in_the_standard_build(self):
        self.assertIn("src/antigravity_auto_resume/data/antigravity_compat.json", self.builder.REQUIRED_APP_FILES)
        self.builder.check_app_files(self.stage(BUNDLED.read_bytes()), "standard")
        for data, said in ((None, "missing"), (encoded(document(evidence=[])), "invalid_field"),
                           (b"{", "not_json")):
            with self.subTest(said):
                with self.assertRaises(SystemExit) as caught:
                    self.builder.check_app_files(self.stage(data), "standard")
                self.assertIn(said, str(caught.exception))


if __name__ == "__main__":
    unittest.main()
