"""The Desktop health check distinguishes a stopped relay from unreadable history."""
from __future__ import annotations

import contextlib
import io
import logging
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
for entry in (str(Path(_HERE).parent / "src"), _HERE):
    if entry not in sys.path:
        sys.path.insert(0, entry)

from antigravity_auto_resume import cli, startup
from antigravity_auto_resume.antigravity import paths  # noqa: E402
from antigravity_auto_resume.commands import status  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent


def _reset_logging():
    for handler in list(logging.getLogger().handlers) + list(logging.getLogger("antigravity_auto_resume").handlers):
        handler.close()


class DoctorCase(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.addCleanup(_reset_logging)
        self.home = Path(temp.name)
        self.desktop = self.home / "desktop"
        self.desktop.mkdir()
        scratch = patch.dict(os.environ, {"ANTIGRAVITY_HOME": str(self.desktop)})
        scratch.start()
        self.addCleanup(scratch.stop)
        self.launcher = self.home / "watcher-launcher.py"
        self.launcher.write_text("# launcher\n", encoding="utf-8")
        self.interpreter = self.home / "pythonw.exe"
        self.interpreter.write_bytes(b"")

    def doctor(self, *, relay=("off", None), run_value=None):
        args = cli.build_parser().parse_args(["--home", str(self.home), "--quiet", "doctor"])
        out = io.StringIO()
        with patch.object(cli.App, "relay_status", return_value=relay), \
             patch.object(cli.App, "watcher_running", return_value=False), \
             patch.object(startup, "protocol_value", return_value=None), \
             patch.object(startup, "current_value", return_value=run_value), \
             contextlib.redirect_stdout(out):
            code = cli.cmd_doctor(args)
        return code, out.getvalue()


class DesktopHealthTests(DoctorCase):
    def test_a_stopped_relay_is_no_problem(self):
        code, said = self.doctor()
        self.assertEqual(code, status.EXIT_OK, said)
        self.assertIn("Desktop relay    : off", said)
        self.assertNotIn(status.PROBLEM, said)

    def test_a_stale_relay_has_no_identity_and_the_other_checks_still_run(self):
        code, said = self.doctor(relay=("stale", None))
        self.assertEqual(code, status.EXIT_OK, said)
        self.assertIn("Desktop relay    : stale", said)
        self.assertIn("relay identity   : unavailable", said)
        self.assertIn("autostart        : not registered", said)

    def test_an_active_relay_names_its_identity(self):
        code, said = self.doctor(relay=("on", (1234, 1800000000)))
        self.assertEqual(code, status.EXIT_OK, said)
        self.assertIn("relay identity   : pid 1234,", said)

    def test_an_unreadable_summary_is_the_problem_named_last(self):
        paths.summaries_db(self.desktop).write_bytes(b"not a database")
        code, said = self.doctor(relay=("on", (1234, 1800000000)))
        self.assertEqual(code, status.EXIT_ERROR)
        self.assertEqual(said.splitlines()[-1], status.PROBLEM + "local history : FAIL (DatabaseError)")


class RefusalTests(DoctorCase):
    def test_multiple_failures_name_the_checks_and_only_the_first_in_the_summary(self):
        paths.summaries_db(self.desktop).write_bytes(b"not a database")
        missing = self.home / "missing.exe"
        value = startup.quote_argument(str(missing)) + " " + startup.quote_argument(str(self.launcher))
        code, output = self.doctor(run_value=value)
        self.assertEqual(code, status.EXIT_ERROR)
        self.assertIn("local history    : FAIL (DatabaseError)", output)
        self.assertIn("its interpreter is missing", output)
        self.assertEqual(output.splitlines()[-1], status.PROBLEM + "local history : FAIL (DatabaseError)")
        self.assertNotIn("missing.exe", output)
        self.assertNotIn("codex-cli", output)


class AutostartTests(DoctorCase):
    def value(self, interpreter, launcher):
        return startup.quote_argument(str(interpreter)) + " " + startup.quote_argument(str(launcher)) + " --home x"

    def test_a_run_value_whose_launcher_is_gone_fails(self):
        code, said = self.doctor(run_value=self.value(self.interpreter, self.home / "gone" / "watcher-launcher.py"))
        self.assertEqual(code, status.EXIT_ERROR)
        self.assertIn("autostart        : registered, but its launcher is missing", said)

    def test_a_run_value_whose_interpreter_is_gone_fails(self):
        code, said = self.doctor(run_value=self.value(self.home / "gone" / "pythonw.exe", self.launcher))
        self.assertIn("its interpreter is missing", said)
        self.assertEqual(code, status.EXIT_ERROR)

    def test_a_run_value_that_starts_something_and_none_at_all_are_both_fine(self):
        self.assertEqual(self.doctor(run_value=self.value(self.interpreter, self.launcher))[0], status.EXIT_OK)
        code, said = self.doctor(run_value=None)
        self.assertEqual(code, status.EXIT_OK)
        self.assertIn("autostart        : not registered", said)


class InstallerTests(unittest.TestCase):
    def test_the_last_word_repeats_the_health_checks_problem_line(self):
        script = (ROOT / "build" / "install" / "install.ps1").read_text(encoding="utf-8")
        self.assertIn("'%s*'" % status.PROBLEM, script)
        self.assertIn("'%s'.Length" % status.PROBLEM, script)
        self.assertIn("The health check found a problem: ' + $doctorProblem", script)
        # Both successes that said "Nothing else to do." now say what the check found, where it found something.
        self.assertEqual(script.count("Write-Host $nothingElse"), 2)
        self.assertEqual(script.count("Nothing else to do.'"), 1)


if __name__ == "__main__":
    unittest.main()
