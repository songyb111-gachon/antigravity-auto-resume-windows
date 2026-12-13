"""Scratch Codex fixture for reading historical compatibility reports."""
from __future__ import annotations

import ctypes
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import MagicMock, patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)
from codexsim import CodexHome  # noqa: E402
import frozen_registry  # noqa: E402
from antigravity_auto_resume import config  # noqa: E402
from antigravity_auto_resume_advanced.codex.legacy import compatio  # noqa: E402
from antigravity_auto_resume_advanced.codex.legacy import discovery  # noqa: E402


def setUpModule():
    frozen_registry.hold()


def tearDownModule():
    frozen_registry.release()

T1 = "11111111-1111-7111-8111-111111111111"
TURN_A = "aaaaaaaa-aaaa-7aaa-8aaa-aaaaaaaaaaaa"
HELP_OK = "Usage: codex queue [OPTIONS] --thread <THREAD> --message <TEXT>\n"
HELP_CHANGED = "Usage: codex queue [OPTIONS] --session <SESSION>\n"


class FakeCodex:
    """`codex --version` and `codex queue --help`, answered from a script."""

    def __init__(self, version="codex-cli 0.153.4", help_text=HELP_OK, help_rc=0):
        self.version, self.help_text, self.help_rc = version, help_text, help_rc
        self.calls = []

    def run(self, argv, **kwargs):
        tail = tuple(argv[1:])
        self.calls.append(tail)
        if tail == ("--version",):
            return MagicMock(returncode=0, stdout=self.version + "\n")
        if tail == ("queue", "--help"):
            return MagicMock(returncode=self.help_rc, stdout=self.help_text)
        raise AssertionError("an unexpected Codex command was run: %r" % (tail,))



class Fixture:
    def __init__(self, case: unittest.TestCase, *, binary=True, codex=None):
        self.case = case
        self.folder = tempfile.TemporaryDirectory()
        case.addCleanup(self.folder.cleanup)
        # The folder's final path, never the spelling TEMP gave it. The product's location
        # check (E1) accepts a binary only if its path - resolved, by discovery and by the
        # Backend - sits under %LOCALAPPDATA% exactly as the variable is written. GitHub's
        # runner spells TEMP with an 8.3 short name (its account folder as RUNNER~1),
        # which resolve() expands, so a fake %LOCALAPPDATA% spelt the TEMP way put the fake
        # engine outside its own official location: unsupported_codex_location there, a
        # pass on any machine whose TEMP happens to be spelt canonically. The rule stays as
        # it is; the fixture meets it.
        root = self.root = Path(self.folder.name).resolve()
        self.local = root / "local"
        self.exe = self.local / "OpenAI" / "Codex" / "bin" / "abcdef0123456789" / "codex.exe"
        if binary:
            self.exe.parent.mkdir(parents=True)
            self.exe.write_bytes(b"MZ-first-build")
        self.codex = codex or FakeCodex()
        self.home = CodexHome(root / "codex-home")
        self.paths = config.Paths(root / "car-home")
        self.paths.ensure()
        # Every per-user root the product resolves - all of them from the environment - is
        # redirected into this folder, so nothing can fall back to the machine's own Codex
        # (%LOCALAPPDATA%\OpenAI, %USERPROFILE%\.codex) or this tool's own installation,
        # whatever is installed on the machine running the tests.
        self.profile = root / "profile"
        roaming = self.profile / "AppData" / "Roaming"
        roaming.mkdir(parents=True)
        environment = {"LOCALAPPDATA": str(self.local), "CODEX_HOME": str(self.home.root),
                       "USERPROFILE": str(self.profile), "APPDATA": str(roaming)}
        guard = patch.dict(os.environ, environment)
        guard.start()
        case.addCleanup(guard.stop)
        for name in (discovery.ENV_CODEX_EXE, config.ENV_HOME):
            os.environ.pop(name, None)
        runner = patch.object(subprocess, "run", side_effect=self.codex.run)
        runner.start()
        case.addCleanup(runner.stop)
        self.evaluator = compatio.Evaluator(self.paths, self.home.root)

    def backend(self):
        from antigravity_auto_resume_advanced.codex.legacy.compat import probes

        backend, discovery = probes.discover(self.home.root)
        assert backend is not None, discovery
        self.evaluator.tick(backend)
        return backend


class FixtureHermeticityTests(unittest.TestCase):
    """The fixture decides the same on every machine: it never sees the machine's own Codex
    or this tool's own installation, and its fake engine meets the product's location rule
    however TEMP happens to be spelt."""

    def test_discovery_sees_only_the_fixtures_own_engine(self):
        fixture = Fixture(self)
        self.assertEqual(discovery.candidate_codex_exes(), [fixture.exe])
        for path in (discovery.codex_bin_dir(), discovery.codex_home(), Path.home(),
                     Path(os.environ["APPDATA"]), fixture.paths.home):
            self.assertTrue(path.resolve().is_relative_to(fixture.root), path)

    def other_spellings(self) -> dict:
        """Second spellings of one scratch folder: its 8.3 short name - how GitHub's runner
        spells TEMP, with its account folder as RUNNER~1 - and a junction to it."""
        base = tempfile.TemporaryDirectory()
        self.addCleanup(base.cleanup)
        real = Path(base.name).resolve() / "a-folder-with-a-long-name"
        real.mkdir()
        found = {}
        kernel32 = getattr(getattr(ctypes, "windll", None), "kernel32", None)
        if kernel32 is not None:
            buffer = ctypes.create_unicode_buffer(32768)
            if (kernel32.GetShortPathNameW(str(real), buffer, len(buffer))
                    and os.path.normcase(buffer.value) != os.path.normcase(str(real))):
                found["short name"] = buffer.value
        try:
            import _winapi
            alias = real.parent / "junction"
            _winapi.CreateJunction(str(real), str(alias))
        except (ImportError, AttributeError, OSError):
            pass
        else:
            self.addCleanup(os.rmdir, alias)          # the junction itself, never its target
            found["junction"] = str(alias)
        return found

    def test_the_fake_engine_is_official_however_temp_is_spelt(self):
        spellings = self.other_spellings()
        if not spellings:
            self.skipTest("this volume offers no second spelling of a folder")
        for kind, spelt in spellings.items():
            with self.subTest(kind):
                with patch.object(tempfile, "tempdir", spelt):
                    fixture = Fixture(self)
                self.assertEqual(Path(os.environ["LOCALAPPDATA"]), fixture.local)
                backend = fixture.backend()
                self.assertEqual(backend.codex_exe, fixture.exe)
                self.assertEqual(backend.engine_version, "codex-cli 0.153.4")
                self.assertEqual(fixture.evaluator.acting, "structurally_compatible")


if __name__ == "__main__":
    unittest.main()
