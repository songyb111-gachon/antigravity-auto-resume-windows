"""The legacy meter keeps its interval after a skipped look and reuses its checked backend.

The adapter receives a scratch engine and fake App Server replies. Desktop production
routing keeps the Codex meter disconnected.
"""
from __future__ import annotations

from pathlib import Path
import sys
import unittest
from unittest.mock import patch

for _entry in (Path(__file__).resolve().parents[2] / "tests", Path(__file__).resolve().parent):
    if str(_entry) not in sys.path:
        sys.path.insert(0, str(_entry))

from test_signed_engine import SignedEngineCase  # noqa: E402
from antigravity_auto_resume_advanced import plug as advanced  # noqa: E402
from antigravity_auto_resume_advanced.codex.legacy import pairing  # noqa: E402
from antigravity_auto_resume.domain.plug import DEFER  # noqa: E402
from antigravity_auto_resume_advanced.codex import inuse, protocol  # noqa: E402
from antigravity_auto_resume_advanced.engine import usage  # noqa: E402

from antigravity_auto_resume.domain import usage as readings
from antigravity_auto_resume_advanced.state.schema import BUCKETS
readings.register_buckets(BUCKETS)


NOW = 1_700_000_000


def reply():
    """An account/rateLimits/read answer as Codex gives one: a five-hour and a weekly window."""
    return {"rateLimitsByLimitId": {"codex": {
        "primary": {"usedPercent": 40.0, "windowDurationMins": 300, "resetsAt": NOW + 3600},
        "secondary": {"usedPercent": 20.0, "windowDurationMins": 10080, "resetsAt": NOW + 86400}}}}


class Handle:
    def __init__(self):
        self.saved = []

    def on(self):
        return True

    def rows(self):
        return {}

    def save(self, found):
        self.saved.append(found)


class Scoped:
    def __init__(self):
        self.counted, self.meter = [], Handle()

    def now(self):
        return float(NOW)

    def options(self):
        return {}

    def armed(self, _name):
        return False

    def count(self, code):
        self.counted.append(code)


class MeterCase(SignedEngineCase):
    """Exercise the legacy meter on an explicitly provided scratch backend."""

    def setUp(self):
        super().setUp()
        paths = self.fixture.paths
        inuse.tell(paths, self.first.codex_exe, self.first.codex_home)
        self.addCleanup(inuse.forget, paths)
        holders = patch.object(pairing, "resource_users", return_value=[])
        holders.start()
        self.addCleanup(holders.stop)
        self.meter = usage.UsageMeter(paths)
        self.scoped = Scoped()
        self.meter.bind(self.scoped)
        self.opened = []
        case = self

        class Session:
            def __init__(self, backend, capability=None, **_kwargs):
                case.opened.append(Path(backend.codex_exe))

            def __enter__(self):
                return self

            def __exit__(self, *_exc):
                return False

            def call(self, _method, _params):
                return reply()
        stub = patch.object(protocol, "Session", Session)
        stub.start()
        self.addCleanup(stub.stop)


class SpacedCase(MeterCase):
    def setUp(self):
        super().setUp()
        self.at = 0
        self.scoped.now = lambda: float(NOW + self.at)

    def meter_tick(self, at):
        """The meter's P8 answer `at` seconds in, its errand run where it gives one; whether it looked."""
        self.at = at
        answer = self.meter.tick(None)
        if answer is DEFER:
            return False
        answer.run(None)
        return True

    def probes(self):
        return self.codex.calls.count(("--version",))


class SkipWaitTests(SpacedCase):
    def test_skipped_looks_are_spaced(self):
        """Fails with the fix reverted: every tick looks again."""
        self.rows = []
        self.assertTrue(self.meter_tick(0))
        listed = self.listings
        for at in (5, 30, usage.SKIP_WAIT - 1):
            self.assertFalse(self.meter_tick(at), "looked again %d s after a skip" % at)
        self.assertEqual(self.listings, listed, "a process list read between looks")
        self.assertTrue(self.meter_tick(usage.SKIP_WAIT))
        self.assertEqual(self.scoped.counted, ["app_closed"])

    def test_a_skipped_look_runs_no_engine_check_of_its_own_again(self):
        """Fails with the fix reverted: each look's new backend runs `codex --version` again."""
        self.rows = []
        self.meter_tick(0)
        probed = self.probes()
        self.meter_tick(usage.SKIP_WAIT)
        self.meter_tick(2 * usage.SKIP_WAIT)
        self.assertEqual(self.probes(), probed)
        self.fixture.exe.write_bytes(b"MZ-a-longer-replaced-build")       # another file there now
        self.meter_tick(3 * usage.SKIP_WAIT)
        self.assertGreater(self.probes(), probed, "a replaced engine was not checked again")

    def test_a_read_comes_within_a_wait_of_the_app_opening_then_the_spacing_holds(self):
        self.rows = []
        self.meter_tick(0)
        self.serve(self.first.codex_exe)
        self.assertFalse(self.meter_tick(30))
        self.assertTrue(self.meter_tick(usage.SKIP_WAIT))
        self.assertEqual(self.scoped.counted, ["app_closed", "read"])
        self.assertEqual(self.opened, [self.first.codex_exe])
        self.assertFalse(self.meter_tick(usage.SKIP_WAIT + 2 * usage.SKIP_WAIT), "a read did not keep its spacing")



if __name__ == "__main__":
    unittest.main()
