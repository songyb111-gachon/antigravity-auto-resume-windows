"""A failed turn carries the time it stopped (v0.6.26: the turn's own completion), never the time of the person's
message - and its identity stays the one every record of 0.1.0-beta was made from, which is that message's time."""
from __future__ import annotations

from contextlib import closing
from pathlib import Path
import sqlite3
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

from antigravity_auto_resume import needsyou, settings  # noqa: E402
from antigravity_auto_resume.antigravity import AntigravitySource, history, paths, step_turn_id, transport  # noqa: E402
from antigravity_auto_resume.domain import errors as domain_errors, ids, skips  # noqa: E402
from antigravity_auto_resume.engine import Engine  # noqa: E402
from antigravity_auto_resume.store import Store  # noqa: E402
from test_antigravity_errors import _step  # noqa: E402
from test_antigravity_passed_over import PassedOverHome, _cid, _iso  # noqa: E402
from test_antigravity_quota import USER_EPOCH, _field, _stop  # noqa: E402
from test_antigravity_source import _step_metadata  # noqa: E402

HOUR = 3600.0
CID = _cid(1)
TURN = step_turn_id(CID, 35)
STOPPED = USER_EPOCH + 8 * HOUR          # a turn that worked for eight hours before it stopped


class StopTimeCase(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.sim = PassedOverHome(self.root / "desktop")
        self.source = AntigravitySource(self.sim.home)

    def seed(self, metadata=None, *, payload=None, **kwargs):
        self.sim.seed(CID, stop=_stop() if payload is None else payload, modified_time=_iso(STOPPED), **kwargs)
        if metadata is not None:
            self.write_metadata(metadata)

    def write_metadata(self, metadata):
        with closing(sqlite3.connect(paths.conversation_db(self.sim.home, CID))) as db, db:
            if "metadata" not in {row[1] for row in db.execute("PRAGMA table_info(steps)")}:
                db.execute("ALTER TABLE steps ADD COLUMN metadata BLOB")
            db.execute("UPDATE steps SET metadata = ? WHERE idx = 35", (metadata,))

    def times(self):
        """The stop's time as each path says it: detection, the recheck, the watcher's skip reasons, the check."""
        since, before = USER_EPOCH - 60, USER_EPOCH - 60
        [found] = self.source.latest_failures(since)
        [passed] = self.source.passed_over(since, before, every_status=True)["passed"]
        [checked] = self.source.diagnostic_turns(since, before, newest=5, deadline=None)["passed"]
        return [found["completed_at"], self.source.latest(CID)["completed_at"],
                passed["completed_at"], checked["completed_at"]]


class StepTimeTests(StopTimeCase):
    def test_every_path_says_the_time_the_turn_stopped(self):
        # Check 4's quota stops carried created_at alone; completed_at is taken where a step has one.
        cases = (
            ("created_at alone", _step_metadata(created=STOPPED), STOPPED),
            ("completed_at first", _step_metadata(created=STOPPED - 9, started=STOPPED - 8, completed=STOPPED), STOPPED),
        )
        for label, metadata, expected in cases:
            with self.subTest(label):
                self.seed(metadata)
                self.assertEqual(self.times(), [expected] * 4)

    def test_the_time_is_read_from_the_payload_where_the_table_has_no_metadata_column(self):
        self.seed(payload=_stop() + _field(5, _step_metadata(created=STOPPED)))
        self.assertEqual(self.times(), [STOPPED] * 4)

    def test_a_missing_or_impossible_time_leaves_the_time_of_the_message(self):
        cases = (
            ("no metadata", None),
            ("no time in it", _step_metadata()),
            ("damaged", b"\x80" * 11),
            ("before the message", _step_metadata(created=USER_EPOCH - 1)),
            ("past the clock", _step_metadata(created=time.time() + 2 * 86400)),
            ("not a time", _field(1, _field(1, 12))),
        )
        for label, metadata in cases:
            with self.subTest(label):
                self.seed(metadata)
                self.assertEqual(self.times(), [USER_EPOCH] * 4)

    def test_after_an_edit_a_stop_older_than_its_message_is_of_the_replaced_turns(self):
        # The new turns take the replaced ones' step numbers again. A row left above them would bring an old stop, and
        # its reset time of the past, under a message sent after it.
        edited = {"type": "USER_INPUT", "step_index": 34, "status": "DONE", "source": "USER_EXPLICIT",
                  "created_at": _iso(STOPPED - HOUR), "model": "gemini-2.5-pro", "content": "edited"}
        self.seed(_step_metadata(created=STOPPED), extra_transcript=[edited])
        self.assertEqual(self.times(), [STOPPED] * 4)
        self.write_metadata(_step_metadata(created=STOPPED - 2 * HOUR))
        since = USER_EPOCH - 60
        self.assertEqual(self.source.latest_failures(since), [])
        [passed] = self.source.passed_over(since, since)["passed"]
        [checked] = self.source.diagnostic_turns(since, since, newest=5, deadline=None)["passed"]
        self.assertEqual([passed["reason"], checked["reason"]], [skips.PROJECTION_STALE] * 2)

    def test_the_look_back_asks_when_the_turn_stopped(self):
        self.seed(_step_metadata(created=STOPPED))
        inside, outside, before = STOPPED - HOUR, STOPPED + HOUR, USER_EPOCH - 86400
        # It began seven hours before the window opened and stopped inside it: taken up.
        self.assertEqual([row["turn_id"] for row in self.source.latest_failures(inside)], [TURN])
        self.assertEqual(self.source.passed_over(inside, before), {"seen": 1, "passed": [], "more": 0, "unchecked": 0})
        [checked] = self.source.diagnostic_turns(inside, before, newest=5, deadline=None)["passed"]
        self.assertIsNone(checked["reason"])
        # Stopped before the window opened: passed over, and every path says why.
        self.assertEqual(self.source.latest_failures(outside), [])
        [passed] = self.source.passed_over(outside, before)["passed"]
        [checked] = self.source.diagnostic_turns(outside, before, newest=5, deadline=None)["passed"]
        self.assertEqual([passed["reason"], checked["reason"]], [skips.BEFORE_WINDOW] * 2)


class IdentityTests(StopTimeCase):
    """Never a second record, and never a second send, for a stop a record of 0.1.0-beta already holds."""

    def setUp(self):
        super().setUp()
        self.home_key = paths.record_home_key(self.sim.home)
        # What 0.1.0-beta computed: the id of the person's message time.
        self.beta_key = ids.interruption_id(CID, TURN, USER_EPOCH, 35, home_key=self.home_key)
        self.now = STOPPED + 60

    def engine(self, store, **options):
        return Engine(store, self.source, transport.AntigravityBackend(self.sim.home, product_home=self.root / "p"),
                      clock=lambda: self.now, home_key=self.home_key, **options)

    def store(self):
        store = Store(self.root / "state", migrate=False)
        self.addCleanup(store.close)
        store.set_enabled(True, self.now)
        return store

    def register_as_beta(self, store):
        self.assertTrue(store.register(
            {"thread_id": CID, "turn_id": TURN, "completed_at": USER_EPOCH, "started_at": USER_EPOCH, "ordinal": 35,
             "interruption_id": self.beta_key, "reset_at": self.now + 60, "limit_type": "unknown", "uncertain": False,
             "category": "usage_limit"}, USER_EPOCH + 30, next_retry_at=self.now + 90, home_key=self.home_key))

    def test_a_new_record_has_the_id_the_beta_gave_and_the_time_it_stopped(self):
        self.seed(_step_metadata(created=STOPPED))
        store = self.store()
        self.engine(store).collect()
        [record] = store.all_records()
        self.assertEqual((record["interruption_id"], record["completed_at"], record["started_at"]),
                         (self.beta_key, STOPPED, USER_EPOCH))

    def test_a_waiting_record_of_the_beta_stays_the_one_and_goes_on(self):
        self.seed(_step_metadata(created=STOPPED))
        store = self.store()
        self.register_as_beta(store)
        engine = self.engine(store)
        engine.collect()
        engine.collect()
        [record] = store.all_records()
        self.assertEqual((record["interruption_id"], record["state"], record["completed_at"]),
                         (self.beta_key, "waiting_reset", USER_EPOCH))
        self.assertTrue(engine.valid_interruption(record))
        self.assertTrue(self.source.failure_matches(record))
        self.assertNotIn("identity_drift", [event["code"] for event in store.events()])

    def test_a_stop_the_beta_already_finished_is_never_registered_again(self):
        self.seed(_step_metadata(created=STOPPED))
        store = self.store()
        self.register_as_beta(store)
        self.assertTrue(store.cancel_interruption(self.beta_key, self.now)["changed"])
        engine = self.engine(store)
        engine.collect()
        engine.collect()
        self.assertEqual([row["state"] for row in store.all_records()], ["cancelled"])
        self.assertNotIn("identity_drift", [event["code"] for event in store.events()])

    def test_a_time_the_step_gets_later_changes_nothing_of_its_record(self):
        self.seed(_step_metadata())
        store = self.store()
        engine = self.engine(store, options={"detection_lookback_seconds": 86400})
        engine.collect()
        [record] = store.all_records()
        for metadata in (_step_metadata(created=STOPPED - 5), _step_metadata(created=STOPPED - 5, completed=STOPPED)):
            self.write_metadata(metadata)
            self.assertTrue(engine.valid_interruption(record))
            self.assertTrue(self.source.failure_matches(record))
            engine.collect()
            self.assertEqual(store.all_records(), [record])

    def test_the_relay_still_refuses_a_claim_of_another_turn_or_time(self):
        self.seed(_step_metadata(created=STOPPED))
        claim = {"thread_id": CID, "turn_id": TURN, "ordinal": 35, "home_key": self.home_key,
                 "interruption_id": self.beta_key, "marker": ids.short_marker(self.beta_key)}
        self.assertTrue(self.source.failure_matches(claim))
        for field, other in (("turn_id", step_turn_id(CID, 36)), ("ordinal", 36), ("home_key", "a" * 64),
                             ("interruption_id", ids.interruption_id(CID, TURN, STOPPED, 35, home_key=self.home_key))):
            with self.subTest(field):
                self.assertFalse(self.source.failure_matches({**claim, field: other}))

    def test_a_needs_you_notice_the_beta_raised_is_not_raised_again(self):
        self.seed(_step_metadata(created=STOPPED), payload=_step(code=401))
        store = self.store()
        self.assertTrue(store.raise_notice(
            domain_errors.identify({"thread_id": CID, "turn_id": TURN, "completed_at": USER_EPOCH, "ordinal": 35}),
            CID, "terminal_auth", USER_EPOCH + 30))
        told = []
        engine = self.engine(store, notify=lambda event, detail: told.append(event))
        engine.apply_policy(dict(settings.defaults(), notifications=True, notify_needs_you=True,
                                 notify_needs_you_auth=True))
        engine.collect()
        self.assertNotIn(needsyou.EVENT, told)
        self.assertEqual(store.all_records(), [])


class ReadTests(StopTimeCase):
    def test_both_reads_of_the_error_steps_say_the_same(self):
        self.seed(_step_metadata(created=STOPPED))
        steps, latest = history.read_error_steps_with_latest(self.sim.home, CID)
        self.assertEqual((history.read_error_steps(self.sim.home, CID), latest), (steps, 35))
        self.assertEqual(steps[0]["stop_epoch"], STOPPED)

    def test_the_skew_allowed_is_small(self):
        self.seed(_step_metadata(created=STOPPED))
        from antigravity_auto_resume.antigravity import passed
        for clock, expected in ((STOPPED - passed.STOP_SKEW_SECONDS, STOPPED),
                                (STOPPED - passed.STOP_SKEW_SECONDS - 1, USER_EPOCH)):
            with self.subTest(clock=clock), patch.object(passed.time, "time", return_value=clock):
                self.assertEqual(self.source.latest(CID)["completed_at"], expected)


if __name__ == "__main__":
    unittest.main()
