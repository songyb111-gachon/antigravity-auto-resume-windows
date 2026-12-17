"""`--antigravity-home` and `--agy-exe`: what `--codex-home` and `--codex-exe` were in Codex Auto Resume.

A path named for one command wins, then the environment variable, then the place it is looked for; a named agy.exe that is
not there is refused, never replaced by another one; and what was named reaches everything that command reads with.
"""
from __future__ import annotations

import contextlib
import io
import json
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

from antigravity_auto_resume import cli, config  # noqa: E402
from antigravity_auto_resume.antigravity import quota  # noqa: E402
from antigravity_auto_resume.antigravity.paths import ENV_ANTIGRAVITY_HOME  # noqa: E402
from antigravity_auto_resume.commands import base  # noqa: E402
from antigravity_auto_resume.compat import probes  # noqa: E402
from test_cli import _reset_logging  # noqa: E402


class NamedPathTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.addCleanup(_reset_logging)
        self.root = Path(folder.name).resolve()
        for name in ("named", "by variable", "profile/.gemini/antigravity"):
            (self.root / name).mkdir(parents=True)
        self.agy = {}
        for name in ("named", "variable", "default"):
            path = self.root / name / "agy" / "bin" / "agy.exe"
            path.parent.mkdir(parents=True)
            path.write_bytes(b"")
            self.agy[name] = path

    def environment(self, **values):
        base_ = {"USERPROFILE": str(self.root / "profile"), "LOCALAPPDATA": str(self.root / "default"), "PATH": ""}
        guard = patch.dict(os.environ, dict(base_, **values))
        guard.start()
        self.addCleanup(guard.stop)
        for name in (ENV_ANTIGRAVITY_HOME, config.ENV_AGY_EXE):
            if name not in values:
                os.environ.pop(name, None)

    def args(self, *named):
        return cli.build_parser().parse_args(["--home", str(self.root / "product"), "--quiet", *named, "compat", "--json"])

    def app(self, *named):
        return base._app(self.args(*named))

    def test_a_named_home_wins_then_the_variable_then_the_profile(self):
        self.environment(**{ENV_ANTIGRAVITY_HOME: str(self.root / "by variable")})
        app = self.app("--antigravity-home", str(self.root / "named"))
        self.assertEqual(app.desktop_home, self.root / "named")
        self.assertEqual((app.source().home, app.backend().home), (self.root / "named",) * 2)
        self.assertEqual(self.app().desktop_home, self.root / "by variable")
        self.environment()
        self.assertEqual(self.app().desktop_home, self.root / "profile" / ".gemini" / "antigravity")

    def test_a_named_home_is_checked_as_every_home_is(self):
        self.environment()
        self.assertIsNone(self.app("--antigravity-home", r"\\server\share\antigravity").desktop_home)

    def test_a_named_agy_wins_then_the_variable_then_the_default_place(self):
        self.environment(**{config.ENV_AGY_EXE: str(self.agy["variable"])})
        app = self.app("--agy-exe", str(self.agy["named"]))
        self.assertEqual(app.agy_exe, self.agy["named"])
        self.assertEqual(app.backend().quota._locate(), self.agy["named"], "the quota is read with it")
        self.assertEqual(self.app().backend().quota._locate(), self.agy["variable"])
        self.environment()
        self.assertEqual(self.app().backend().quota._locate(), self.agy["default"])
        self.assertEqual(quota.agy_path(), self.agy["default"])

    def test_a_named_agy_that_is_not_there_is_refused_and_no_other_is_used(self):
        self.environment()
        said = io.StringIO()
        with contextlib.redirect_stderr(said):
            code = cli.main(["--home", str(self.root / "product"), "--quiet", "--agy-exe",
                             str(self.root / "gone" / "agy.exe"), "status"])
        self.assertEqual((code, said.getvalue()), (1, "error: Configured agy.exe does not exist\n"))

    def test_the_desktop_facts_are_those_of_the_named_home_and_agy(self):
        self.environment(**{config.ENV_AGY_EXE: str(self.root / "gone.exe")})
        found = probes.DesktopFound(None, probes.NONE)
        for named, home, agy in (((), self.root / "profile" / ".gemini" / "antigravity", False),
                                 (("--antigravity-home", str(self.root / "named"), "--agy-exe", str(self.agy["named"])),
                                  self.root / "named", True)):
            with self.subTest(named=bool(named)), patch.object(probes, "find_desktop", return_value=found):
                out = io.StringIO()
                with contextlib.redirect_stdout(out):
                    self.assertEqual(cli.cmd_compat(self.args(*named)), 0)
                view = json.loads(out.getvalue())
                self.assertEqual((view["home"], view["agy_found"]), (str(home), agy))


if __name__ == "__main__":
    unittest.main()
