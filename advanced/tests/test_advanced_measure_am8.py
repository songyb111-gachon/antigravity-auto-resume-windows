"""A-M8 exercises both CLI calls with a fake executable and patched subprocess."""
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import call, patch

from antigravity_auto_resume_advanced import evidence, measure
from antigravity_auto_resume_advanced.vocabulary import Verdict

class AgyProbeTests(unittest.TestCase):
    def setUp(self):
        self.directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.agy = self.directory / "fake agy.exe"
        binary = b"fake agy binary"
        self.agy.write_bytes(binary)
        self.digest = hashlib.sha256(binary).hexdigest()
        self.responses = [subprocess.CompletedProcess([], 0, b"1.5.28\r\n", b""),
                          subprocess.CompletedProcess([], 0, b"", "Usage: agy — help".encode("utf-8"))]

    def run_probe(self, **pins):
        options = dict(agy_path=self.agy, agy_sha256=self.digest)
        options.update(pins)
        with patch("subprocess.run", side_effect=self.responses) as runner, \
                patch.object(measure.Context, "open", side_effect=AssertionError("Codex session opened")):
            summary = measure.run("am8", **options, versions={"product_version": "0.1.0", "windows_build": "10.0.26200"},
                                  clock=lambda: 1_800_000_000.0, directory=self.directory)
        path = self.directory / "measurement-am8.json"
        self.assertEqual(Path(summary["recorded"]), path)
        return json.loads(path.read_bytes()), runner

    def test_the_probe_verifies_stdout_stderr_and_launch_options_and_keeps_no_text(self):
        self.responses[0].stdout = b"1.5.28 (local output)\r\n"
        record, runner = self.run_probe(agy_sha256=self.digest.upper())
        timeout = runner.call_args.kwargs["timeout"]
        self.assertGreater(timeout, 0)
        options = dict(stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, shell=False,
                       creationflags=0x08000000, timeout=timeout)
        self.assertEqual(runner.call_args_list, [call([str(self.agy), "--version"], **options),
                                                 call([str(self.agy), "--help"], **options)])
        self.assertEqual(record, {
            "format": "antigravity-auto-resume-measurement/1", "step": "am8", "verdict": "pass",
            "recorded_at": "2027-01-15T08:00Z", "product_version": "0.1.0", "target": "agy",
            "target_version": "1.5.28", "windows_build": "10.0.26200", "note": None, "completion": None,
            "observed": dict.fromkeys(("version_exit_zero", "version_parsed", "version_on_stdout", "help_exit_zero",
                                       "help_on_stderr", "output_strict_utf8", "no_console_flag_set"), True),
        })
        self.assertEqual(evidence.outcome(record), (Verdict.PASS, "1.5.28"))

    def test_nonzero_exit_on_either_call_fails(self):
        for index, key in enumerate(("version_exit_zero", "help_exit_zero")):
            with self.subTest(key=key):
                self.responses[index].returncode = 2
                record, runner = self.run_probe()
                self.assertEqual(runner.call_count, 2)
                self.assertEqual(record["verdict"], "fail")
                self.assertIs(record["observed"][key], False)
                self.responses[index].returncode = 0

    def test_non_utf8_help_fails_but_the_readable_version_is_kept(self):
        self.responses[1].stderr = b"\xff"
        record, _ = self.run_probe()
        self.assertIs(record["observed"]["output_strict_utf8"], False)
        self.assertEqual(evidence.outcome(record), (Verdict.FAIL, "1.5.28"))

    def test_help_on_stdout_fails(self):
        self.responses[1].stdout = self.responses[1].stderr
        self.responses[1].stderr = b""
        record, _ = self.run_probe()
        self.assertIs(record["observed"]["help_on_stderr"], False)
        self.assertEqual(record["verdict"], "fail")

    def test_an_unparseable_version_is_never_kept(self):
        self.responses[0].stdout = b"version unknown"
        record, _ = self.run_probe()
        self.assertIs(record["observed"]["version_parsed"], False)
        self.assertEqual(record["verdict"], "fail")
        self.assertIsNone(record["target_version"])
        self.assertIsNone(evidence.outcome(record))

    def test_a_timeout_fails_without_a_retry(self):
        self.responses[1] = subprocess.TimeoutExpired(["agy", "--help"], 10)
        record, runner = self.run_probe()
        self.assertEqual(runner.call_count, 2)
        self.assertIs(record["observed"]["help_exit_zero"], False)
        self.assertEqual(evidence.outcome(record), (Verdict.FAIL, "1.5.28"))

    def test_invalid_pins_block_before_any_launch(self):
        for options, reason in (({"agy_path": None}, "path"), ({"agy_sha256": None}, "digest"),
                                ({"agy_sha256": "bad digest"}, "digest"), ({"agy_sha256": "0" * 64}, "match"),
                                ({"agy_path": Path("fake agy.exe")}, "absolute"),
                                ({"agy_path": self.agy.with_name("missing.exe")}, "missing")):
            with self.subTest(reason=reason):
                record, runner = self.run_probe(**options)
                runner.assert_not_called()
                self.assertEqual(record["verdict"], "blocked")
                self.assertIn(reason, record["note"])
                self.assertIsNone(record["target_version"])
                self.assertIsNone(evidence.outcome(record))
                self.assertNotIn(str(self.agy), str(record))
