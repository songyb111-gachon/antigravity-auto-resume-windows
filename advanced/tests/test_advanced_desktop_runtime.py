"""Desktop production routing cannot use a persisted legacy send capability."""
from __future__ import annotations

from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import patch

from antigravity_auto_resume import config, controlcli
from antigravity_auto_resume.antigravity import relay
from antigravity_auto_resume.control import Control
from antigravity_auto_resume.domain.plug import DEFER
from antigravity_auto_resume_advanced import plug
from antigravity_auto_resume_advanced.codex.legacy import discovery
from antigravity_auto_resume_advanced.runtime import Runtime


class DesktopRoutesTests(unittest.TestCase):
    def test_a_live_relay_does_not_open_legacy_send_commands_or_records(self):
        with tempfile.TemporaryDirectory() as folder:
            paths = config.Paths(Path(folder) / "product")
            paths.ensure()
            root = relay.relay_directory(relay.relay_root(paths.home), create=True)
            now = time.time()
            relay.atomic_json(root / "heartbeat.json", {
                "format": relay.BEAT_FORMAT, "pid": 1234, "started_at": now, "last_beat_at": now,
            })
            self.assertEqual(relay.relay_state(home=paths.home), "on")
            made = plug.create(paths)
            control = Control(paths, plug=made)
            with patch.object(discovery, "codex_home", side_effect=AssertionError) as lookup, \
                    patch("subprocess.Popen", side_effect=AssertionError) as process, \
                    patch.object(relay, "request_send", side_effect=AssertionError) as send, \
                    patch.object(Runtime, "_desktop_flying", side_effect=AssertionError) as flying:
                request = {"thread_id": "11111111-1111-4111-8111-111111111111", "text": "Synthetic request"}
                self.assertFalse(controlcli.dispatch(control, "advanced-prompt-add", request)["ok"])
                self.assertIsNone(made.runtime.registry.get("prompt_queue"))
                self.assertIsNotNone(made.runtime.registry.get("send_now"))
                self.assertIs(made.records(None), DEFER)
            # P2 is the runtime's: with no record capability offered it stands aside before it looks at any row.
            for call in (lookup, process, send, flying):
                call.assert_not_called()
