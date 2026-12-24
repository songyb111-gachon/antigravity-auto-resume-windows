"""Setup refuses where the Antigravity desktop app is not on this PC, as v0.6.26's refused without the ChatGPT/Codex app.

plugin_setup.py find-desktop answers it with the product's own ways of finding the app (compat/probes.py): a running
Antigravity.exe signed by Google, wherever it is installed, else the one in its default folder. install.ps1 asks it right
after it says its edition, before anything is claimed or written, for every route in. This PC's own app and processes are
never looked at here.
"""
from __future__ import annotations

import contextlib
import importlib.util
import io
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

from antigravity_auto_resume import config  # noqa: E402
from antigravity_auto_resume.antigravity.paths import ENV_ANTIGRAVITY_HOME  # noqa: E402
from antigravity_auto_resume.compat import probes  # noqa: E402
from test_installer import block  # noqa: E402
from test_installer_window import POWERSHELL  # noqa: E402
from test_installer_left_stopped import INSTALL, LastWordTests as _LastWord  # noqa: E402

RUN_SCRIPT = _LastWord.run_script
del _LastWord
ROOT = Path(__file__).resolve().parent.parent
SETUP = ROOT / "scripts" / "plugin_setup.py"


def bridge():
    spec = importlib.util.spec_from_file_location("plugin_setup_finds_desktop", SETUP)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class FindDesktopTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        self.product = self.root / "product"
        self.data = self.root / "data"
        guard = patch.dict(os.environ, {"ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME": str(self.product), ENV_ANTIGRAVITY_HOME: str(self.data)})
        guard.start()
        self.addCleanup(guard.stop)

    def find(self, *, running=(), default=None, signed=lambda path: True):
        out = io.StringIO()
        with patch.object(probes, "running_desktops", return_value=list(running)), \
                patch.object(probes, "default_executable", return_value=default), \
                patch.object(probes, "signed_desktop", signed), contextlib.redirect_stdout(out):
            code = bridge().main(["find-desktop"])
        return code, out.getvalue().strip()

    def test_the_default_folder_and_a_running_one_anywhere_are_found(self):
        self.assertEqual(self.find(default=Path(r"C:\x\Antigravity.exe")), (0, "default_folder"))
        self.assertEqual(self.find(running=[r"D:\Apps\Antigravity\Antigravity.exe"]), (0, "running"))
        self.assertEqual(self.find(running=[r"D:\a\Antigravity.exe", r"D:\b\Antigravity.exe"]), (0, "running"),
                         "which of two is run is not setup's question")

    def test_none_and_one_that_is_not_signed_by_google_are_not(self):
        self.assertEqual(self.find(), (1, "none"))
        self.assertEqual(self.find(running=[r"D:\a\Antigravity.exe"], default=Path(r"C:\x\Antigravity.exe"),
                                   signed=lambda path: False), (1, "none"))

    def test_a_data_folder_is_enough_only_over_an_installation_of_ours(self):
        """An update needs Antigravity closed, so one in a folder of its own cannot be asked to run for it."""
        self.data.mkdir()
        self.assertEqual(self.find(), (1, "none"), "a first installation: an app that was removed leaves its data")
        self.assertTrue(config.Paths(self.product).claim_home())
        self.assertEqual(self.find(), (0, "data_folder"))
        self.data.rmdir()
        self.assertEqual(self.find(), (1, "none"))

    def test_nothing_is_written(self):
        self.find()
        self.find(default=Path(r"C:\x\Antigravity.exe"))
        self.assertEqual(list(self.root.iterdir()), [])


@unittest.skipUnless(POWERSHELL.is_file(), "Windows PowerShell")
class InstallerTests(unittest.TestCase):
    """install.ps1's own lines, from the edition to the claim, over a payload whose setup script is a stand-in."""

    run_script = RUN_SCRIPT

    def installer(self, code):
        with tempfile.TemporaryDirectory() as folder:
            payload = Path(folder) / "payload"
            script = payload / "app" / "scripts" / "plugin_setup.py"
            script.parent.mkdir(parents=True)
            log = Path(folder) / "asked.txt"
            script.write_text("import sys\nopen(%r, 'a').write(' '.join(sys.argv[1:]) + '\\n')\n"
                              "print('noise', file=sys.stderr)\n"
                              "sys.exit(%d if sys.argv[1] == 'find-desktop' else 0)\n" % (str(log), code), encoding="utf-8")
            done = self.run_script(
                "$ErrorActionPreference = 'Stop'\n$Payload = '%s'\n$Python = '%s'\n"
                "function Get-Edition { param([string]$Src) return 'standard' }\n"
                "function Get-MissingWatcherFile { param([string]$Root) }\n" % (payload, sys.executable)
                + block(INSTALL.read_text(encoding="utf-8"), "$edition = Get-Edition -Src (Join-Path $Payload",
                        "if ($LASTEXITCODE -ne 0) {\n    Fail 'This directory holds")
                + "Write-Host 'went on'\n")
            return done, log.read_text(encoding="utf-8").split("\n")[:-1]

    def test_without_the_app_setup_stops_before_anything_is_claimed(self):
        done, asked = self.installer(1)
        self.assertEqual(done.returncode, 1, done.stdout + done.stderr)
        self.assertIn("edition: standard", done.stdout)
        self.assertIn("The Antigravity desktop app was not found.", done.stdout)
        self.assertIn("Install it and run it once, then run this installer again.", done.stdout)
        self.assertNotIn("went on", done.stdout)
        self.assertEqual(asked, ["find-desktop"])

    def test_with_it_setup_goes_on_to_the_claim(self):
        done, asked = self.installer(0)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertIn("Found Antigravity", done.stdout)
        self.assertIn("went on", done.stdout)
        self.assertEqual(asked, ["find-desktop", "claim-home"])


if __name__ == "__main__":
    unittest.main()
