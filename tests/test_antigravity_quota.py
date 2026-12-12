"""Check 4 quota stops encoded from synthetic protobuf and JSON data."""
from __future__ import annotations

from contextlib import closing
from datetime import datetime
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest import mock

from antigravity_auto_resume.antigravity import AntigravitySource, errors, history, paths, pools, transport, usage
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.store import Store
from test_antigravity_adapter import UUID_TOP_A, UUID_TOP_B, _seed_summaries_db


RESET = "2026-12-14T11:41:40Z"
RESET_EPOCH = datetime.fromisoformat(RESET).timestamp()
USER_TIME = "2026-12-12T19:19:44Z"
USER_EPOCH = datetime.fromisoformat(USER_TIME).timestamp()


def _varint(value):
    encoded = bytearray()
    while value >= 128:
        encoded.append((value & 127) | 128)
        value >>= 7
    encoded.append(value)
    return bytes(encoded)


def _field(number, value):
    if isinstance(value, int):
        return _varint(number << 3) + _varint(value)
    if isinstance(value, str):
        value = value.encode("utf-8")
    return _varint((number << 3) | 2) + _varint(len(value)) + value


def _any(name, value):
    return _field(1, "type.googleapis.com/google.rpc." + name) + _field(2, value)


def _stop(*, step=35, reset=RESET, model="gemini-4-hydrogen-low", reason="QUOTA_EXHAUSTED",
          code=429, status="RESOURCE_EXHAUSTED", encoding="protobuf", detail=None,
          delay="40h21m54.626835658s", flattened=False):
    metadata = {"model": model}
    if reset is not None:
        metadata["quotaResetTimeStamp"] = reset
    if delay is not None:
        metadata["quotaResetDelay"] = delay
    domain = "cloudcode-pa.googleapis.com"
    if detail is not None:
        details = _field(10, detail)
    elif encoding == "protobuf":
        error = _field(1, reason) + _field(2, domain)
        error += b"".join(_field(3, _field(1, key) + _field(2, value)) for key, value in metadata.items())
        retry = _field(1, _field(1, 145314))
        details = _field(10, _any("ErrorInfo", error)) + _field(10, _any("RetryInfo", retry))
    else:
        details = _field(10, json.dumps([
            {"@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": reason,
             "domain": domain, "metadata": metadata},
            {"@type": "type.googleapis.com/google.rpc.RetryInfo", "retryDelay": "145314.626835658s"},
        ]))
    message = f"{status} (code {code}): Sample error."
    error = (_field(2, message) + _field(6, f"sample-trajectory-{step}")
             + _field(7, code) + _field(9, message) + details)
    # Check 4 and Check 7: step field 24 is CortexStepErrorMessage; its field 3 holds CortexErrorDetails and
    # field 5 (should_show_user) is 1.
    return _field(24, (error if flattened else _field(3, error)) + _field(5, 1))


def _classify(payload, step=35):
    return errors.classify_error({"step_index": step, "step_payload": payload},
                                 conversation_model="claude-example")


class QuotaClassifierTests(unittest.TestCase):
    def test_measured_stop_with_protobuf_or_json_details(self):
        for encoding in ("protobuf", "json"):
            with self.subTest(encoding=encoding):
                result = _classify(_stop(encoding=encoding))
                self.assertIs(result["recoverable"], True)
                self.assertEqual(result["category"], "usage_limit")
                self.assertEqual(result["reset_at"], RESET_EPOCH)
                self.assertAlmostEqual(result["stopped_at"], RESET_EPOCH - 145314.626835658, places=5)
                self.assertEqual(result["blocked_pool"], pools.POOL_GEMINI)
                self.assertEqual(result["conversation_pool"], pools.POOL_CLAUDE_GPT)
                self.assertIs(result["uncertain"], False)

    def test_unrecognised_model_keeps_the_blocked_pool_unknown(self):
        result = _classify(_stop(model="future-model"))
        self.assertIs(result["recoverable"], True)
        self.assertEqual(result["blocked_pool"], pools.POOL_UNKNOWN)

    def test_the_details_are_read_inside_field_24_3_not_beside_it(self):
        # Check 4's payload: 24 -> 3 -> CortexErrorDetails. The same details flattened into field 24 are not the shape.
        self.assertIs(_classify(_stop())["recoverable"], True)
        flattened = _classify(_stop(flattened=True))
        self.assertIs(flattened["recoverable"], False)
        self.assertEqual(flattened["reason"], "damaged_payload")

    def test_refusals_explain_which_evidence_is_missing(self):
        # Other codes and reasons are classified, not refused (tests/test_antigravity_errors.py).
        cases = (
            (_stop(reset=None), "missing_reset_time"),
            (_stop(reset="tomorrow"), "invalid_reset_time"),
            (_stop(reset="2026-12-14T11:41:40"), "invalid_reset_time"),
            (_stop(step=34), "error_id_step_mismatch"),
            (_stop(status="UNAVAILABLE"), "error_status_mismatch"),
        )
        for payload, reason in cases:
            with self.subTest(reason=reason):
                result = _classify(payload)
                self.assertIs(result["recoverable"], False)
                self.assertIsNone(result["category"])
                self.assertEqual(result["blocked_pool"], pools.POOL_UNKNOWN)
                self.assertEqual(result["reason"], reason)

    def test_damaged_oversized_and_overdeep_payloads_fail_closed(self):
        json_detail = json.dumps({
            "reason": "QUOTA_EXHAUSTED", "metadata": {"quotaResetTimeStamp": RESET},
            "extra": None,
        }).replace("null", "[" * 50 + "null" + "]" * 50)
        nested_any = _any("ErrorInfo", _field(1, "QUOTA_EXHAUSTED"))
        for _ in range(50):
            nested_any = _any("ErrorInfo", nested_any)
        oversized = _stop() + _field(1, b"x" * 1024 * 1024)
        for payload in (_stop()[:-1], b"not protobuf", b"\x80" * 11, oversized,
                        _stop(detail=json_detail), _stop(detail=nested_any)):
            with self.subTest(length=len(payload)):
                result = _classify(payload)
                self.assertIs(result["recoverable"], False)
                self.assertEqual(result["reason"], "damaged_payload")


class QuotaHistoryTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.source = AntigravitySource(self.home)
        self.summaries = []

    def _seed(self, conversation, *, status="CASCADE_RUN_STATUS_IDLE", stop=None,
              later_step=False, user_time=USER_TIME, extra_transcript=()):
        db_rows = [(34, 14, 3, None)]
        db_rows.append((35, 17, 3, stop) if stop is not None else (35, 15, 3, None))
        if later_step:
            db_rows.append((36, 14, 3, None))
        db = paths.conversation_db(self.home, conversation)
        db.parent.mkdir(parents=True, exist_ok=True)
        with closing(sqlite3.connect(db)) as conn:
            conn.execute("CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER, "
                         "has_subtrajectory INTEGER, error_details BLOB, step_payload BLOB)")
            conn.executemany("INSERT INTO steps (idx, step_type, status, step_payload) VALUES (?, ?, ?, ?)", db_rows)
            conn.commit()
        # The summary and transcript can still be behind the per-conversation database.
        self.summaries.append((conversation, None, 0, status, 36, 34, 0, 0))
        _seed_summaries_db(self.home, self.summaries)
        log = paths.transcript_full_path(self.home, conversation)
        log.parent.mkdir(parents=True, exist_ok=True)
        rows = [{"type": "USER_INPUT", "step_index": 34, "status": "DONE", "created_at": user_time},
                *extra_transcript]
        log.write_text("".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
        return db

    def test_the_default_source_finds_the_database_only_stop(self):
        payload = _stop()
        db = self._seed(UUID_TOP_A, stop=payload)
        before = db.read_bytes()
        self.assertEqual(history.read_error_steps(self.home, UUID_TOP_A),
                         [{"step_index": 35, "step_status": 3, "step_payload": payload, "user_step_index": 34}])
        self.assertEqual(db.read_bytes(), before)
        self.assertFalse(db.with_name(db.name + "-wal").exists())
        self.assertFalse(db.with_name(db.name + "-shm").exists())
        self.assertTrue(history.conversation_is_idle(self.home, UUID_TOP_A))
        latest = self.source.latest(UUID_TOP_A)
        self.assertEqual(latest["category"], "usage_limit")
        self.assertEqual(latest["completed_at"], USER_EPOCH)
        self.assertEqual(self.source.latest_failures(USER_EPOCH), [latest])
        self.assertEqual(self.source.latest_failures(USER_EPOCH + 1), [])
        self.assertEqual(self.source.reset_hint(UUID_TOP_A, latest["turn_id"])["reset_at"], RESET_EPOCH)
        self.assertEqual(self.source.rescan_evidence(UUID_TOP_A, latest["turn_id"]), "still_latest")

    def test_engine_collects_the_measured_stop_once_and_keeps_the_reset_and_pool(self):
        self._seed(UUID_TOP_A, stop=_stop())
        now = USER_EPOCH + 60
        product = self.home / "product"
        backend = transport.AntigravityBackend(self.home, product_home=product)
        with closing(Store(product, migrate=False)) as store:
            store.set_enabled(True, now)
            engine = Engine(store, self.source, backend, clock=lambda: now)
            engine.collect()
            engine.collect()
            record, = store.records_in(("waiting_reset",))
            self.assertEqual(record["reset_at"], RESET_EPOCH)
            self.assertEqual(record["blocked_pool"], pools.POOL_GEMINI)
            self.assertTrue(engine.valid_interruption(record))
            # The backend reads the wall clock: pin it, or this test would change its answer once the reset passes.
            for wall, available in ((RESET_EPOCH - 1, False), (RESET_EPOCH, True)):
                with self.subTest(wall=wall), mock.patch.object(usage.time, "time", return_value=wall):
                    engine._usage_cache = None  # the engine reuses a reading for 30 s; each case reads afresh
                    self.assertIs(engine.usage_for(record)["available"], available)

    def test_summary_is_read_from_the_wal_and_a_newer_summary_user_supersedes(self):
        self._seed(UUID_TOP_A, stop=_stop())
        summary_db = paths.summaries_db(self.home)
        with closing(sqlite3.connect(summary_db)) as conn:
            conn.execute("PRAGMA journal_mode = WAL")
            conn.execute("UPDATE conversation_summaries SET step_count = 37")
            conn.commit()
            self.assertGreater(summary_db.with_name(summary_db.name + "-wal").stat().st_size, 0)
            self.assertEqual(len(self.source.latest_failures()), 1)
            conn.execute("UPDATE conversation_summaries SET last_user_input_step_index = 36")
            conn.commit()
            self.assertEqual(self.source.latest_failures(), [])

    def test_database_user_turn_supersedes_the_stop_even_before_projections_catch_up(self):
        db = self._seed(UUID_TOP_A, stop=_stop())
        turn_id = self.source.latest(UUID_TOP_A)["turn_id"]
        with closing(sqlite3.connect(db)) as conn, conn:
            conn.execute("INSERT INTO steps (idx, step_type, status) VALUES (36, 14, 3)")
        self.assertEqual(self.source.latest_failures(), [])
        self.assertIsNone(self.source.latest(UUID_TOP_A)["category"])
        self.assertEqual(self.source.rescan_evidence(UUID_TOP_A, turn_id), "superseded")

    def test_stale_summary_and_transcript_cannot_assign_the_stop_to_an_older_user(self):
        db = self._seed(UUID_TOP_A, stop=_stop())
        with closing(sqlite3.connect(db)) as conn, conn:
            conn.execute("UPDATE steps SET idx = 33 WHERE idx = 34")
        self.assertEqual(self.source.latest_failures(), [])

    def test_transcript_user_turn_also_supersedes_the_stop(self):
        self._seed(UUID_TOP_A, stop=_stop(), extra_transcript=[{"type": "USER_INPUT", "step_index": 36}])
        self.assertEqual(self.source.latest_failures(), [])

    def test_stop_stays_with_the_exact_conversation(self):
        self._seed(UUID_TOP_A, stop=_stop())
        self._seed(UUID_TOP_B)
        self.assertEqual([record["thread_id"] for record in self.source.latest_failures()], [UUID_TOP_A])
        self.assertIsNone(self.source.latest(UUID_TOP_B)["category"])
        stop_turn = self.source.latest(UUID_TOP_A)["turn_id"]
        self.assertIsNone(self.source.reset_hint(UUID_TOP_B, stop_turn)["reset_at"])

    def test_running_summary_prevents_recovery_even_with_a_valid_stop(self):
        self._seed(UUID_TOP_A, status="CASCADE_RUN_STATUS_RUNNING", stop=_stop())
        self.assertEqual(self.source.latest_failures(), [])
        self.assertIsNone(self.source.latest(UUID_TOP_A)["category"])

    def test_zero_reading_without_a_stop_leaves_usage_unknown(self):
        self._seed(UUID_TOP_A, extra_transcript=[
            {"type": "USAGE", "remaining_fraction": 0, "reset_time": RESET},
        ])
        self.assertEqual(self.source.latest_failures(), [])
        snapshot = usage.probe_usage(self.home, now=RESET_EPOCH + 1)
        self.assertIsNone(snapshot["pools"][pools.POOL_GEMINI]["available"])
        self.assertIsNone(snapshot["pools"][pools.POOL_GEMINI]["reset_at"])
        self.assertFalse(pools.pool_ready(snapshot, pools.POOL_GEMINI)[0])

    def test_usage_uses_newest_stop_per_pool_even_if_its_turn_was_superseded(self):
        self._seed(UUID_TOP_A, stop=_stop(reset="2026-12-15T11:41:40Z", delay="65h"),
                   user_time="2026-12-12T18:00:00Z")
        self._seed(UUID_TOP_B, stop=_stop(), later_step=True, user_time="2026-12-12T17:00:00Z")
        for now, available in ((RESET_EPOCH - 1, False), (RESET_EPOCH, True)):
            with self.subTest(now=now):
                snapshot = usage.probe_usage(self.home, now=now)
                gemini = snapshot["pools"][pools.POOL_GEMINI]
                self.assertEqual(gemini["reset_at"], RESET_EPOCH)
                self.assertIs(gemini["available"], available)
                self.assertIsNone(snapshot["pools"][pools.POOL_CLAUDE_GPT]["available"])
                # Owner's decision 2026-12-13: credits are safe because the gate opens only once the stop's own
                # reset has passed - closed one second before, open at the reset, never for the other pool.
                self.assertIs(pools.pool_ready(snapshot, pools.POOL_GEMINI)[0], available)
                self.assertFalse(pools.pool_ready(snapshot, pools.POOL_CLAUDE_GPT)[0])

    def test_newest_reset_stays_unknown_when_two_stops_cannot_be_ordered(self):
        self._seed(UUID_TOP_A, stop=_stop(delay=None))
        self._seed(UUID_TOP_B, stop=_stop(reset="2026-12-15T11:41:40Z", delay=None))
        gemini = usage.probe_usage(self.home, now=RESET_EPOCH + 1)["pools"][pools.POOL_GEMINI]
        self.assertIsNone(gemini["reset_at"])
        self.assertIsNone(gemini["available"])

    def test_another_pool_stop_cannot_replace_the_gemini_reset(self):
        self._seed(UUID_TOP_A, stop=_stop())
        self._seed(UUID_TOP_B, stop=_stop(model="claude-example", reset="2026-12-15T11:41:40Z"),
                   user_time="2026-12-12T20:19:44Z")
        snapshot = usage.probe_usage(self.home, now=RESET_EPOCH)
        self.assertEqual(snapshot["pools"][pools.POOL_GEMINI]["reset_at"], RESET_EPOCH)
        self.assertIs(snapshot["pools"][pools.POOL_GEMINI]["available"], True)
        self.assertIs(snapshot["pools"][pools.POOL_CLAUDE_GPT]["available"], False)
