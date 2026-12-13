"""A scratch process inventory with two Codex builds for the legacy adapter."""
from __future__ import annotations

import os
from pathlib import Path
import sys
import unittest
from unittest.mock import MagicMock, patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

from test_compat_characterization import FakeCodex, Fixture  # noqa: E402
from antigravity_auto_resume_advanced.codex.legacy import pairing, transport  # noqa: E402
from antigravity_auto_resume.domain.errors import AdapterError  # noqa: E402

NATIVE = r"C:\Program Files"
STORE_APP = NATIVE + r"\WindowsApps\OpenAI.Codex_26.930.2377.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe"


def key(path) -> str:
    return os.path.normcase(str(path))


class PerBuildCodex(FakeCodex):
    """FakeCodex, which also writes down the build each command ran, and fails `codex --version`
    for the builds in `failing`."""

    def __init__(self, **kwargs):
        super().__init__(**kwargs)
        self.failing, self.builds = set(), []

    def run(self, argv, **kwargs):
        build = key(argv[0])
        self.builds.append(build)
        if build in self.failing and tuple(argv[1:]) == ("--version",):
            return MagicMock(returncode=1, stdout="")
        return super().run(argv, **kwargs)


class TwoBuildsCase(unittest.TestCase):
    """A legacy backend with two candidate builds and its own process inventory."""

    def setUp(self):
        self.codex = PerBuildCodex(version="codex-cli 0.155.0")
        self.fixture = Fixture(self, codex=self.codex)
        self.first = self.fixture.backend()
        other = self.fixture.exe.parent.parent / "fedcba9876543210" / "codex.exe"
        other.parent.mkdir()
        other.write_bytes(b"MZ-second-build")
        self.other = other.resolve()
        self.rows, self.listings = [], 0
        for stub in (patch.dict(os.environ, {"ProgramW6432": NATIVE}),
                     patch.object(transport, "inventory", side_effect=self.listed),
                     patch.object(pairing, "inventory", side_effect=self.listed),
                     patch.object(pairing, "process_identity", side_effect=self.identity)):
            stub.start()
            self.addCleanup(stub.stop)

    def listed(self):
        self.listings += 1
        if isinstance(self.rows, BaseException):
            raise self.rows
        return [dict(row) for row in self.rows]

    def identity(self, pid):
        row = next(row for row in self.rows if row["pid"] == pid)
        return {"pid": pid, "created": 100 + pid, "path": row["path"].lower()}

    def serve(self, *engines):
        """The app main, running a child of each engine."""
        self.rows = [{"pid": 10, "parent": 1, "path": STORE_APP}]
        self.rows += [{"pid": 20 + n, "parent": 10, "path": str(engine)} for n, engine in enumerate(engines)]

if __name__ == "__main__":
    unittest.main()
