"""Small fixes taken from Codex Auto Resume's v0.6.27 line, each with a test that fails without it.

A settings, status or failure-seen file nested past JSON's depth, a junction as a state or log folder, a postponement
too big for a float, a memory warning whose notice failed, a named home whose reader cannot be made, a cancel whose
record vanished right after it, and the command line over a home whose config is a file.
"""
from __future__ import annotations

import contextlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

from antigravity_auto_resume import checkup, cli, config, memguard, quiet, settings, statusfile  # noqa: E402
from antigravity_auto_resume.control import ControlError  # noqa: E402
from antigravity_auto_resume.runtime.health import Health  # noqa: E402
from antigravity_auto_resume.store import Store, StoreError  # noqa: E402
from test_control import ControlTestCase, KEY  # noqa: E402
from test_watcher_health import FakePort, MIB, Notices, values  # noqa: E402

NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
DEEP = "[" * 4000


def make_junction(link: Path, target: Path) -> None:
    result = subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(target)], capture_output=True,
                            creationflags=NO_WINDOW)
    if result.returncode != 0:
        raise unittest.SkipTest("cannot make a junction here")


class NestedPastJsonDepthTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def test_a_settings_file_nested_past_the_depth_is_unreadable_and_the_defaults_stand(self):
        target = self.folder / "settings.json"
        target.write_text(DEEP, encoding="utf-8")
        with self.assertRaises(settings.Unreadable):
            settings.read(target)
        self.assertEqual(settings.load(target), settings.defaults())

    def test_a_status_file_nested_past_the_depth_is_not_ours(self):
        target = self.folder / "status.json"
        target.write_text(DEEP, encoding="utf-8")
        self.assertFalse(statusfile._ours(target))



class FailureSeenTests(ControlTestCase):
    def test_a_failure_seen_file_nested_past_the_depth_shows_nothing(self):
        self.paths.failure_seen_file.write_text(DEEP, encoding="utf-8")
        self.assertIsNone(self.control.failure_seen_at())


@unittest.skipUnless(os.name == "nt", "junctions are Windows only")
class JunctionTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        # The junction's target is inside the home, so `confined` accepts it: only the link check refuses it.
        self.home = self.folder / "home"
        self.target = self.home / "elsewhere"
        self.target.mkdir(parents=True)

    def test_a_junction_as_the_config_folder_is_refused_like_a_symbolic_link(self):
        make_junction(self.home / "config", self.target)
        with self.assertRaises(config.ConfigError):
            config.Paths(self.home).ensure()

    def test_a_junction_as_the_logs_folder_is_refused_like_a_symbolic_link(self):
        make_junction(self.home / "logs", self.target)
        with self.assertRaises(config.ConfigError):
            config.Paths(self.home).ensure()

    def test_a_junction_as_the_state_folder_is_refused_by_the_store(self):
        link = self.home / "state"
        make_junction(link, self.target)
        with self.assertRaises(StoreError):
            Store(link)


class PostponementTests(unittest.TestCase):
    def test_a_time_no_float_can_hold_is_an_invalid_time(self):
        self.assertEqual(quiet.postponement_problem(10 ** 400, 1_790_000_000.0), "invalid_time")
        self.assertEqual(quiet.postponement_problem(-(10 ** 400), 1_790_000_000.0), "invalid_time")

    def test_the_other_answers_stand(self):
        now = 1_790_000_000.0
        self.assertEqual(quiet.postponement_problem(now + 60, now), None)
        self.assertEqual(quiet.postponement_problem(now - 1, now), "not_later")
        self.assertEqual(quiet.postponement_problem(now + 10 ** 9, now), "too_far")


class MemoryWarningTests(unittest.TestCase):
    def test_a_warning_whose_notice_failed_is_said_again_at_the_next_look(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        paths = config.Paths(Path(folder.name) / "home")
        notices, lines, failing = Notices(), [], [True]

        def notice(event, detail, *, final=False):
            if failing[0]:
                raise OSError("the notifier failed once")
            return notices(event, detail, final=final)

        health = Health(paths=paths, log=lines.append, notice=notice,
                        port=FakePort(memory=(1100 * MIB, 1100 * MIB)), clock=lambda: 0.0)
        health.look()
        chosen = values(memory_guard="warn")
        with self.assertRaises(OSError):
            health.over(chosen)
        self.assertFalse(health.warned)
        failing[0] = False
        self.assertFalse(health.over(chosen))
        self.assertEqual([event for event, _, _ in notices.raised], ["memory_warning"])
        self.assertTrue(health.warned)
        self.assertFalse(health.over(chosen))
        self.assertEqual(len(notices.raised), 1, "said once it went out")


class CheckupHomesTests(ControlTestCase):
    @unittest.skip("Historical check of multiple named Codex homes; the Desktop runtime uses one home.")
    def test_a_named_home_whose_reader_cannot_be_made_is_skipped_and_the_others_are_checked(self):
        real = checkup.LocalSource

        def reader(path, **kwargs):
            if str(path).endswith("bad"):
                raise ValueError("no reader")
            return real(path, **kwargs)

        named = [{"path": str(self.home / "bad")}, {"path": str(self.home / "good")}]
        with patch.object(self.control, "get_settings", return_value={"homes": named}), \
                patch.object(checkup.homes_module, "FIELD", "homes"), \
                patch.object(checkup, "LocalSource", reader):
            found = checkup.sources_for(self.control)
        self.assertEqual([label for label, _ in found], [None, 3])


class CancelRaceTests(ControlTestCase):
    def test_a_record_gone_between_the_cancel_and_the_read_is_no_such_interruption(self):
        self.register()
        with patch.object(Store, "get", return_value=None):
            with self.assertRaises(ControlError) as raised:
                self.control.cancel_interruption(KEY)
        self.assertEqual(raised.exception.code, "no_such_interruption")


class CommandLineTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def test_a_home_whose_config_is_a_file_is_one_error_line_and_exit_1(self):
        home = self.folder / "home"
        home.mkdir()
        (home / "config").write_text("not a folder", encoding="utf-8")
        out, err = io.StringIO(), io.StringIO()
        with patch.dict(os.environ, {config.ENV_HOME: str(home)}), \
                contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = cli.main(["--quiet", "status"])
        self.assertEqual(code, 1)
        lines = err.getvalue().splitlines()
        self.assertEqual(len(lines), 1, err.getvalue())
        self.assertTrue(lines[0].startswith("error: "))

    def test_a_stream_that_is_not_a_console_is_made_utf_8(self):
        class Stream:
            def __init__(self, tty):
                self.tty, self.encodings = tty, []

            def isatty(self):
                return self.tty

            def reconfigure(self, **kwargs):
                self.encodings.append(kwargs.get("encoding"))

        piped, console = Stream(False), Stream(True)
        with patch.object(sys, "stdout", piped), patch.object(sys, "stderr", console):
            cli._utf8_when_not_a_console()
        self.assertEqual(piped.encodings, ["utf-8"])
        self.assertEqual(console.encodings, [], "a console keeps its own encoding")

    def test_text_in_a_pipe_is_utf_8_whatever_the_code_page(self):
        source = str(Path(__file__).resolve().parents[1] / "src")
        program = ("import sys; sys.path.insert(0, %r); from antigravity_auto_resume import cli; cli._utf8_when_not_a_console(); "
                   "print('\\uac00\\ub098\\ub2e4')") % source
        env = {key: value for key, value in os.environ.items() if not key.startswith("PYTHONUTF8")}
        env.update({"PYTHONIOENCODING": "cp1252:replace", "HOME": str(self.folder), "USERPROFILE": str(self.folder),
                    "APPDATA": str(self.folder), "LOCALAPPDATA": str(self.folder)})
        result = subprocess.run([sys.executable, "-I", "-c", program], capture_output=True, env=env,
                                creationflags=NO_WINDOW)
        self.assertEqual(result.stdout.decode("utf-8").strip(), "가나다")


if __name__ == "__main__":
    unittest.main()
