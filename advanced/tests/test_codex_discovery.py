"""Finding codex.exe: one compatible build is found, two are ambiguous, a named one is taken as named.

Moved from tests/test_cli.py when the discovery moved from the standard edition's config.py to the advanced
edition's codex/legacy/discovery.py with the rest of the Codex adapters.
"""
from __future__ import annotations

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from antigravity_auto_resume import config
from antigravity_auto_resume_advanced.codex.legacy import discovery


class DiscoveryTests(unittest.TestCase):
    def test_discovery_requires_single_compatible_binary(self):
        # The folder's empty codex.exe files are fresh programs: something that looks at those as they appear (an
        # antivirus scan, busiest while an install runs on the PC) can still hold one as the folder goes, and a cleanup
        # that raises is an ERROR here, of a test whose checks all passed. The variable that names a build would be this
        # machine's, read before LOCALAPPDATA is.
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
            bin_dir = Path(temp) / "OpenAI" / "Codex" / "bin"
            with patch.dict(os.environ, {"LOCALAPPDATA": temp}, clear=False):
                os.environ.pop(discovery.ENV_CODEX_EXE, None)
                with self.assertRaises(config.ConfigError):
                    discovery.discover_codex_exe(None, lambda p: None)
                for name in ("aaaa", "bbbb"):
                    (bin_dir / name).mkdir(parents=True)
                    (bin_dir / name / "codex.exe").write_bytes(b"")

                def only_a(path):
                    if "aaaa" not in str(path):
                        raise RuntimeError("unsupported")

                self.assertEqual(discovery.discover_codex_exe(None, only_a).name, "codex.exe")
                self.assertIn("aaaa", str(discovery.discover_codex_exe(None, only_a)))
                with self.assertRaises(config.ConfigError):
                    discovery.discover_codex_exe(None, lambda p: None)  # two compatible -> ambiguous
                explicit = bin_dir / "bbbb" / "codex.exe"
                self.assertEqual(discovery.discover_codex_exe(str(explicit), lambda p: None), explicit.resolve())
                with self.assertRaises(config.ConfigError):
                    discovery.discover_codex_exe(str(bin_dir / "missing.exe"), lambda p: None)


if __name__ == "__main__":
    unittest.main()
