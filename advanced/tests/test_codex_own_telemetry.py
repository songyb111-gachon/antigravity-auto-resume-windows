"""The advanced edition switches Codex's own telemetry off on every invocation of `codex` it makes.

Moved from tests/test_privacy_claims.py (CodePropertyTests) when the only code that starts `codex` moved from the
standard edition to the advanced edition's codex/legacy/transport.py; the standard edition starts no `codex` at all
(tests/test_structural_invariants.py, NoCodexTests, and tests/test_no_console_windows.py, NoCodexStartTests).
"""
from __future__ import annotations

from pathlib import Path
import unittest

import antigravity_auto_resume_advanced
from antigravity_auto_resume_advanced.codex.legacy import transport

PACKAGE = Path(antigravity_auto_resume_advanced.__file__).resolve().parent


class CodexOwnTelemetryTests(unittest.TestCase):
    def test_the_runtime_disables_codex_own_telemetry_when_it_drives_it(self):
        """Not our telemetry - Codex's, on the invocations we make.

        Every `codex` subprocess is started with analytics and every OpenTelemetry
        exporter switched off, user-prompt logging off, and the ChatGPT base URL pinned
        to the official one so a local config cannot point our queue call somewhere
        else. It is a small thing that would be easy to drop in a refactor and hard to
        notice missing.
        """
        # Read from the module that builds the invocation, wherever it sits in the package: the transport's one front
        # (windows.py) holds no code, so reading the whole package is what keeps this from passing on imports alone.
        self.assertTrue(Path(transport.__file__).resolve().is_relative_to(PACKAGE))
        text = "\n".join(path.read_text(encoding="utf-8") for path in sorted(PACKAGE.rglob("*.py")))
        for required in ('OTEL_SDK_DISABLED', 'analytics.enabled=false',
                         'otel.exporter="none"', 'otel.log_user_prompt=false',
                         'chatgpt_base_url="https://chatgpt.com/backend-api/"'):
            self.assertIn(required, text, required)


if __name__ == "__main__":
    unittest.main()
