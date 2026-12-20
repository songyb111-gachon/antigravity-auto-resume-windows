"""Check 4 quota stops encoded from synthetic protobuf and JSON data."""
from __future__ import annotations

from contextlib import closing
from datetime import datetime
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

from antigravity_auto_resume import config
from antigravity_auto_resume.antigravity import (
    AntigravitySource, errors, history, paths, pools, quota, transport, usage,
)
from antigravity_auto_resume.domain.errors import AdapterError
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.store import Store
from antigravity_auto_resume.win import childless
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


def _summary(*, termination=1, not_fully_idle=None, background=None, status=1):
    """A CascadeTrajectorySummary blob: 5 status, 21 not_fully_idle, 28 latest_executor_termination_reason, 29
    background_task_count. Check 4's stopped row was IDLE (5 = 1) with 28 = 1 (ERROR); proto3 leaves zeros out."""
    blob = _field(2, 36) + _field(5, status) + _field(16, 34)
    for number, value in ((21, not_fully_idle), (28, termination), (29, background)):
        if value is not None:
            blob += _field(number, value)
    return blob


MEASURED_SUMMARY = _summary()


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
              later_step=False, user_time=USER_TIME, extra_transcript=(), raw_summary=MEASURED_SUMMARY, metadata=None):
        db_rows = [(34, 14, 3, None)]
        db_rows.append((35, 17, 3, stop) if stop is not None else (35, 15, 3, None))
        if later_step:
            db_rows.append((36, 14, 3, None))
        db = paths.conversation_db(self.home, conversation)
        db.parent.mkdir(parents=True, exist_ok=True)
        with closing(sqlite3.connect(db)) as conn:
            conn.execute("DROP TABLE IF EXISTS steps")
            conn.execute("CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER, "
                         "has_subtrajectory INTEGER, error_details BLOB, step_payload BLOB)")
            conn.executemany("INSERT INTO steps (idx, step_type, status, step_payload) VALUES (?, ?, ?, ?)", db_rows)
            if metadata is not None:
                conn.execute("ALTER TABLE steps ADD COLUMN metadata BLOB")
                conn.execute("UPDATE steps SET metadata = ? WHERE idx = 35", (metadata,))
            conn.commit()
        # The summary and transcript can still be behind the per-conversation database.
        self.summaries.append((conversation, None, 0, status, 36, 34, 0, 0, raw_summary))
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
                         [{"step_index": 35, "step_status": 3, "step_payload": payload, "user_step_index": 34,
                           "stop_epoch": None}])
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

    def test_a_stop_that_cannot_be_read_now_is_not_one_the_conversation_went_on_after(self):
        self._seed(UUID_TOP_A, stop=_stop())
        self.assertEqual(self.source.latest(UUID_TOP_A)["category"], "usage_limit")
        with mock.patch.object(history, "read_error_steps_with_latest",
                               side_effect=sqlite3.OperationalError("database is locked")):
            with self.assertRaises(sqlite3.OperationalError):
                self.source.latest(UUID_TOP_A)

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

    def test_only_a_fully_idle_summary_that_ended_in_error_adopts_the_stop(self):
        # Check 4's stopped row was IDLE with 28 = 1 (ERROR); Check 8 found what else an IDLE row can hide.
        cases = (
            (MEASURED_SUMMARY, 0, None),
            (_summary(termination=4), 0, "termination_not_error"),       # NO_TOOL_CALL: the normal end
            (_summary(termination=None), 0, "termination_not_error"),    # the startup row: IDLE without 28
            (None, 0, "termination_not_error"),                          # no blob: no evidence of an error end
            (_summary(not_fully_idle=1), 0, "not_fully_idle"),           # field 21
            (MEASURED_SUMMARY, 1, "not_fully_idle"),                     # the column
            (_summary(background=1), 0, "background_tasks"),            # field 29: a task still runs
            (_summary(not_fully_idle=0, background=0), 0, None),         # explicit zeros are idle
        )
        for raw, column, refusal in cases:
            with self.subTest(raw=raw, column=column):
                self.summaries = []
                self._seed(UUID_TOP_A, stop=_stop(), raw_summary=raw)
                with closing(sqlite3.connect(paths.summaries_db(self.home))) as conn, conn:
                    conn.execute("UPDATE conversation_summaries SET not_fully_idle = ?", (column,))
                row, = history.list_conversations(self.home)
                self.assertEqual(history.stop_refusal(row), refusal)
                passed = self.source.passed_over(USER_EPOCH - 60, USER_EPOCH - 3600)["passed"]
                self.assertEqual([turn["reason"] for turn in passed], [refusal] if refusal else [])
                self.assertEqual(len(self.source.latest_failures()), 0 if refusal else 1)
                self.assertEqual(self.source.latest(UUID_TOP_A)["category"], None if refusal else "usage_limit")

    def test_a_send_waits_for_a_fully_idle_conversation(self):
        for raw, idle in ((MEASURED_SUMMARY, True), (_summary(termination=4), True), (None, True),
                          (_summary(not_fully_idle=1), False), (_summary(background=2), False), (b"\x80", False)):
            with self.subTest(raw=raw):
                self.summaries = []
                self._seed(UUID_TOP_A, stop=_stop(), raw_summary=raw)
                self.assertIs(history.conversation_is_idle(self.home, UUID_TOP_A), idle)


def _bucket(bucket_id, remaining, *, window="weekly", reset=RESET, disabled=None, amount=False):
    bucket = {"id": bucket_id, "name": "Weekly Limit Remaining", "description": "Sample.", "window": window}
    if remaining is not None:
        bucket["remaining_amount" if amount else "remaining_fraction"] = remaining
    if reset is not None:
        bucket["reset_time"] = reset
    if disabled is not None:
        bucket["disabled"] = disabled
    return bucket


def _reading(gemini=None, third=None, *, third_name="Claude and GPT models", status="SUCCESS"):
    """`agy usage --json`'s envelope (Check 9, agy 1.5.30), with the measured groups by default."""
    gemini = [_bucket("gemini-weekly", 0.001), _bucket("gemini-5h", 1.0, window="5h")] if gemini is None else gemini
    third = [_bucket("3p-weekly", 0.03), _bucket("3p-5h", 0.87, window="5h")] if third is None else third
    groups = [{"name": "Gemini Models", "description": "Sample.", "buckets": gemini}]
    if third is not False:
        groups.append({"name": third_name, "description": "Sample.", "buckets": third})
    return json.dumps({
        "conversation_id": "", "status": status, "response": "Sample.", "duration_seconds": 0, "num_turns": 0,
        "usage": {"input_tokens": 0, "output_tokens": 0, "thinking_tokens": 0, "cache_read_tokens": 0,
                  "total_tokens": 0},
        "command": {"name": "usage", "data": {"description": "Sample.", "groups": groups}},
    }).encode("utf-8")


LATER = "2026-12-15T11:41:40Z"
LATER_EPOCH = datetime.fromisoformat(LATER).timestamp()


class QuotaReadingTests(unittest.TestCase):
    def assertPool(self, reading, pool, available, reset_at=None, reason=quota.READ):
        self.assertEqual((reading[pool]["available"], reading[pool]["reset_at"], reading[pool]["reason"]),
                         (available, reset_at, reason))

    def test_the_measured_reading_has_quota_left_in_both_pools(self):
        reading = quota.parse_usage(_reading())
        self.assertPool(reading, pools.POOL_GEMINI, True)
        self.assertPool(reading, pools.POOL_CLAUDE_GPT, True)
        self.assertEqual([bucket["id"] for bucket in reading[pools.POOL_GEMINI]["buckets"]],
                         ["gemini-weekly", "gemini-5h"])
        self.assertEqual(reading[pools.POOL_GEMINI]["buckets"][0]["reset_at"], RESET_EPOCH)

    def test_an_empty_weekly_with_the_5h_disabled_holds_the_pool_until_the_weekly_reset(self):
        # Check 4 after the stop: gemini-weekly 0, gemini-5h `disabled: true` with no reset_time.
        reading = quota.parse_usage(_reading(gemini=[
            _bucket("gemini-weekly", 0), _bucket("gemini-5h", 0.98993, window="5h", reset=None, disabled=True)]))
        self.assertPool(reading, pools.POOL_GEMINI, False, RESET_EPOCH)
        self.assertPool(reading, pools.POOL_CLAUDE_GPT, True)

    def test_every_empty_window_must_reset_first(self):
        reading = quota.parse_usage(_reading(third=[
            _bucket("3p-weekly", 0, reset=LATER), _bucket("3p-5h", 0.0, window="5h", reset=RESET)]))
        self.assertPool(reading, pools.POOL_CLAUDE_GPT, False, LATER_EPOCH)
        reading = quota.parse_usage(_reading(third=[
            _bucket("3p-weekly", 0.5, reset=LATER), _bucket("3p-5h", 0, window="5h", reset=RESET)]))
        self.assertPool(reading, pools.POOL_CLAUDE_GPT, False, RESET_EPOCH)
        # An empty window whose reset cannot be read keeps the pool closed with no time to wait for.
        reading = quota.parse_usage(_reading(third=[_bucket("3p-weekly", 0, reset=None)]))
        self.assertPool(reading, pools.POOL_CLAUDE_GPT, False, None)

    def test_remaining_amount_is_the_same_reading(self):
        reading = quota.parse_usage(_reading(gemini=[_bucket("gemini-weekly", 12, amount=True),
                                                     _bucket("gemini-5h", 0, window="5h", amount=True)]))
        self.assertPool(reading, pools.POOL_GEMINI, False, RESET_EPOCH)

    def test_a_disabled_bucket_does_not_bind_and_a_pool_with_none_binding_is_unknown(self):
        reading = quota.parse_usage(_reading(gemini=[_bucket("gemini-weekly", 0.4),
                                                     _bucket("gemini-5h", 0, window="5h", disabled=True)]))
        self.assertPool(reading, pools.POOL_GEMINI, True)
        reading = quota.parse_usage(_reading(gemini=[_bucket("gemini-weekly", 0.4, disabled=True)]))
        self.assertPool(reading, pools.POOL_GEMINI, None, None, quota.NO_BINDING_BUCKET)

    def test_a_pool_absent_from_the_output_is_unknown(self):
        reading = quota.parse_usage(_reading(third=False))
        self.assertPool(reading, pools.POOL_GEMINI, True)
        self.assertPool(reading, pools.POOL_CLAUDE_GPT, None, None, quota.POOL_ABSENT)

    def test_the_group_name_places_buckets_whose_ids_changed_and_other_buckets_bind_nothing(self):
        reading = quota.parse_usage(_reading(third=[_bucket("thirdparty-weekly", 0)]))
        self.assertPool(reading, pools.POOL_CLAUDE_GPT, False, RESET_EPOCH)
        reading = quota.parse_usage(_reading(third=[_bucket("other-weekly", 0), {"id": "other-5h"}],
                                             third_name="Other models"))
        self.assertPool(reading, pools.POOL_GEMINI, True)
        self.assertPool(reading, pools.POOL_CLAUDE_GPT, None, None, quota.POOL_ABSENT)

    def test_anything_unreadable_reads_every_pool_unknown(self):
        good = _reading()
        for raw in (b"", b"not json", good.replace(b"Sample.", b"Sample \xff."), b"[]", b"{}",
                    _reading(status="ERROR"), json.dumps({"command": {"data": {"groups": {}}}}).encode(),
                    _reading(gemini=[_bucket("gemini-weekly", True)]),
                    _reading(gemini=[_bucket("gemini-weekly", -0.1)]),
                    _reading(gemini=[_bucket("gemini-weekly", None)]),
                    _reading(gemini=[_bucket("gemini-weekly", 0.5, reset="tomorrow")]),
                    _reading(gemini=[_bucket("gemini-weekly", 0.5, disabled="no")]),
                    _reading(gemini=["gemini-weekly"]),
                    good + b" " * quota.MAX_OUTPUT, None):
            with self.subTest(raw=raw[:40] if isinstance(raw, bytes) else raw):
                reading = quota.parse_usage(raw)
                for pool in pools.KNOWN_POOLS:
                    self.assertPool(reading, pool, None, None, quota.UNREADABLE)

    def test_rfc3339_times_with_a_fraction_or_an_offset(self):
        for text in ("2026-12-14T11:41:40Z", "2026-12-14T11:41:40.000000000Z", "2026-12-14T20:41:40+09:00",
                     "2026-12-14t11:41:40.5z"):
            with self.subTest(text=text):
                self.assertAlmostEqual(quota._epoch(text), RESET_EPOCH, delta=0.5)
        for text in ("2026-12-14T11:41:40", "2026-12-14 11:41:40Z", "2026-13-14T11:41:40Z", 1796724000):
            with self.subTest(text=text):
                self.assertIsNone(quota._epoch(text))


class QuotaReaderTests(unittest.TestCase):
    """The reader never waits for `agy`: refreshes are handed to `spawn`, which these tests run when they choose."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.agy = self.root / "bin" / "agy.exe"
        self.now = [1000.0]
        self.calls = []
        self.jobs = []
        self.answer = _reading()

    def runner(self, path, cwd):
        self.calls.append((path, cwd))
        if isinstance(self.answer, Exception):
            raise self.answer
        return self.answer

    def reader(self, **kwargs):
        options = {"runner": self.runner, "locate": lambda: self.agy, "clock": lambda: self.now[0],
                   "spawn": self.jobs.append, **kwargs}
        return quota.QuotaReader(**options)

    def finish(self):
        """Run the refreshes started so far, as their threads would."""
        jobs, self.jobs[:] = list(self.jobs), []
        for job in jobs:
            job()

    def assertUnknown(self, reading, reason=quota.REFRESHING):
        self.assertEqual({(entry["available"], entry["reason"]) for entry in reading.values()}, {(None, reason)})

    def test_the_first_read_is_unknown_and_starts_one_refresh(self):
        reader = self.reader()
        self.assertUnknown(reader.read())
        self.assertEqual(len(self.jobs), 1)
        self.assertTrue(reader.refreshing())
        # While it runs, another read starts no second one, and no agy has run in the read itself.
        self.assertUnknown(reader.read())
        self.assertEqual((len(self.jobs), self.calls), (1, []))
        self.finish()
        self.assertFalse(reader.refreshing())
        self.assertEqual(len(self.calls), 1)
        self.assertIs(reader.read()[pools.POOL_GEMINI]["available"], True)
        self.assertEqual(self.jobs, [])

    def test_a_reading_is_kept_for_five_minutes_then_used_while_it_refreshes(self):
        reader = self.reader()
        reader.read()
        self.finish()
        first = reader.read()
        self.answer = _reading(gemini=[_bucket("gemini-weekly", 0)])
        self.now[0] += quota.CACHE_SECONDS - 1
        self.assertIs(reader.read(), first)
        self.assertEqual(self.jobs, [])
        # Stale: the old reading, and one refresh.
        self.now[0] += 1
        self.assertIs(reader.read(), first)
        self.assertIs(reader.read(), first)
        self.assertEqual(len(self.jobs), 1)
        self.finish()
        self.assertIs(reader.read()[pools.POOL_GEMINI]["available"], False)
        self.assertEqual(len(self.calls), 2)

    def test_a_reading_older_than_fifteen_minutes_is_not_used(self):
        reader = self.reader()
        reader.read()
        self.finish()
        self.now[0] += quota.STALE_SECONDS - 1
        self.assertIs(reader.read()[pools.POOL_GEMINI]["available"], True)
        self.finish()
        self.now[0] += quota.STALE_SECONDS
        self.assertUnknown(reader.read())
        self.assertEqual(len(self.jobs), 1)
        # A clock set back ends a reading too.
        self.finish()
        self.now[0] -= 10
        self.assertUnknown(reader.read())
        reader.forget()
        self.finish()
        self.assertEqual(len(self.calls), 4)

    def test_a_failed_reading_is_kept_as_long(self):
        for failure, reason in ((quota.QuotaUnavailable(quota.AGY_TIMEOUT_REASON), quota.AGY_TIMEOUT_REASON),
                                (quota.QuotaUnavailable(quota.AGY_FAILED), quota.AGY_FAILED),
                                (RuntimeError("boom"), quota.AGY_FAILED)):
            with self.subTest(reason=reason):
                self.calls.clear()
                self.answer = failure
                reader = self.reader()
                reader.read()
                self.finish()
                for _ in range(3):
                    reading = reader.read()
                    self.now[0] += 60
                self.assertEqual((len(self.calls), self.jobs), (1, []))
                self.assertUnknown(reading, reason)

    def test_a_failed_reading_is_no_answer_while_the_next_is_taken(self):
        self.answer = quota.QuotaUnavailable(quota.AGY_FAILED)
        reader = self.reader()
        reader.read()
        self.finish()
        self.now[0] += quota.CACHE_SECONDS
        self.assertUnknown(reader.read())
        self.assertEqual(len(self.jobs), 1)
        self.finish()
        self.assertUnknown(reader.read(), quota.AGY_FAILED)

    def test_a_refresh_that_cannot_start_is_tried_again(self):
        def refuse(job):
            raise RuntimeError("no thread")

        reader = self.reader(spawn=refuse)
        self.assertUnknown(reader.read())
        self.assertFalse(reader.refreshing())

    def test_the_default_refresh_runs_on_a_daemon_thread(self):
        started = []
        real = quota.threading.Thread

        def thread(**kwargs):
            started.append(kwargs)
            return real(**kwargs)

        with mock.patch.object(quota.threading, "Thread", thread):
            reader = quota.QuotaReader(runner=self.runner, locate=lambda: self.agy, clock=lambda: self.now[0])
            self.assertUnknown(reader.read())
        (kwargs,) = started
        self.assertIs(kwargs["daemon"], True)
        # Joined here, so the test does not depend on timing.
        for item in quota.threading.enumerate():
            if item.name == "agy-usage":
                item.join(5)
        self.assertIs(reader.read()[pools.POOL_GEMINI]["available"], True)

    def test_no_agy_runs_nothing(self):
        reader = self.reader(locate=lambda: None)
        reader.read()
        self.finish()
        self.assertEqual(self.calls, [])
        self.assertUnknown(reader.read(), quota.AGY_MISSING)

    def test_agy_runs_from_the_products_own_folder(self):
        product = self.root / "product"
        self.reader(cwd=product).read()
        self.finish()
        self.assertEqual(self.calls[-1], (self.agy, self.agy.parent))      # a folder not there yet: agy's own
        product.mkdir()
        self.reader(cwd=product).read()
        self.finish()
        self.assertEqual(self.calls[-1], (self.agy, product))

    def test_the_backend_reads_through_its_reader(self):
        product = self.root / "product"
        backend = transport.AntigravityBackend(self.root / "desktop", product_home=product)
        self.assertIsInstance(backend.quota, quota.QuotaReader)
        self.assertEqual(backend.quota.cwd, backend.product_home)
        backend = transport.AntigravityBackend(self.root / "desktop", product_home=product,
                                               quota_reader=self.reader())
        self.assertIsNone(backend.usage()["pools"][pools.POOL_GEMINI]["available"])
        self.finish()
        self.assertIs(backend.usage()["pools"][pools.POOL_GEMINI]["available"], True)
        self.assertEqual(backend.usage()["pools"][pools.POOL_GEMINI]["reason"], "live_reading")
        self.assertEqual(len(self.calls), 1)


class AgyPathTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def _exe(self, *parts):
        path = self.root.joinpath(*parts, "agy.exe")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"")
        return path

    def test_the_products_variable_wins_alone(self):
        local = self._exe("local", "agy", "bin")
        on_path = self._exe("onpath")
        environ = {"LOCALAPPDATA": str(self.root / "local"), "PATH": str(on_path.parent)}
        named = self._exe("named")
        self.assertEqual(quota.agy_path({**environ, config.ENV_AGY_EXE: str(named)}), named)
        # A named path that is not there finds nothing, not the installed one: tests rely on it.
        self.assertIsNone(quota.agy_path({**environ, config.ENV_AGY_EXE: str(self.root / "none" / "agy.exe")}))
        self.assertIsNone(quota.agy_path({**environ, config.ENV_AGY_EXE: "agy.exe"}))
        self.assertEqual(quota.agy_path(environ), local)

    def test_the_default_install_then_path_never_the_current_folder(self):
        on_path = self._exe("onpath")
        environ = {"LOCALAPPDATA": str(self.root / "local"),
                   "PATH": os.pathsep.join([".", "relative", "", f'"{on_path.parent}"'])}
        self.assertEqual(quota.agy_path(environ), on_path)
        self.assertIsNone(quota.agy_path({"LOCALAPPDATA": str(self.root / "local"), "PATH": "."}))
        self.assertIsNone(quota.agy_path({}))

    def test_the_test_run_points_at_no_agy(self):
        # tools/run-tests.ps1 names a path that does not exist, so no test here can reach a real agy.
        self.assertIsNone(quota.agy_path())


class _FakeChild:
    def __init__(self, *, out=b"{}", code=0, hang=False):
        self.out, self.returncode, self.hang = out, code, hang
        self.killed = False
        self.timeouts = []

    def communicate(self, timeout=None):
        self.timeouts.append(timeout)
        if self.hang and not self.killed:
            raise subprocess.TimeoutExpired(["agy"], timeout)
        return self.out, None

    def kill(self):
        self.killed = True


class RunAgyTests(unittest.TestCase):
    def _run(self, child=None, error=None, run_error=None):
        starts = []
        self.let_run = []

        def let_run(started):
            self.let_run.append(started)
            if run_error is not None:
                raise run_error
            return True

        def popen(*args, **kwargs):
            starts.append((args, kwargs))
            if error is not None:
                raise error
            return child

        with mock.patch.object(quota.subprocess, "Popen", popen), \
                mock.patch.object(quota.childless, "let_run", let_run):
            try:
                return quota.run_agy(Path(r"C:\Users\Example User\agy.exe"), Path(r"C:\Example")), starts
            except quota.QuotaUnavailable as failed:
                return failed.reason, starts

    def test_agy_usage_runs_hidden_with_no_input(self):
        child = _FakeChild(out=b"reading")
        out, starts = self._run(child)
        self.assertEqual(out, b"reading")
        (args, kwargs), = starts
        self.assertEqual(args[0], [r"C:\Users\Example User\agy.exe", "usage", "--json"])
        if os.name == "nt":
            self.assertEqual(kwargs["creationflags"], 0x08000000 | 0x4)      # hidden, and waiting to be let run
        self.assertEqual(self.let_run, [child])
        self.assertIs(kwargs["stdin"], subprocess.DEVNULL)
        self.assertIs(kwargs["stdout"], subprocess.PIPE)
        self.assertIs(kwargs["shell"], False)
        self.assertEqual(kwargs["cwd"], r"C:\Example")
        self.assertEqual(child.timeouts, [quota.AGY_TIMEOUT])

    def test_a_timeout_kills_that_child_only(self):
        child = _FakeChild(hang=True)
        reason, _ = self._run(child)
        self.assertEqual(reason, quota.AGY_TIMEOUT_REASON)
        self.assertTrue(child.killed)
        self.assertEqual(child.timeouts, [quota.AGY_TIMEOUT, quota._KILL_WAIT])

    def test_a_failed_start_or_exit_reads_nothing(self):
        self.assertEqual(self._run(_FakeChild(code=1))[0], quota.AGY_FAILED)
        self.assertEqual(self._run(error=FileNotFoundError())[0], quota.AGY_FAILED)

    def test_one_that_could_not_be_let_run_is_ended_and_reads_nothing(self):
        child = _FakeChild(out=b"reading")
        self.assertEqual(self._run(child, run_error=AdapterError("process_not_resumed"))[0], quota.AGY_FAILED)
        self.assertTrue(child.killed)


@unittest.skipUnless(os.name == "nt", "a Windows job object")
class ChildlessTests(unittest.TestCase):
    """`agy`'s look for its own update opens a terminal window from a program it starts (measured). Played by a Python
    that tries to start another three ways and says how each went."""

    TRIES = ("import subprocess, sys\n"
             "for flags in (0x08000000, 0x08000008, 0x08000200):\n"
             "    try:\n"
             "        subprocess.Popen([sys.executable, '-I', '-c', 'pass'], creationflags=flags).wait()\n"
             "        print('started')\n"
             "    except OSError as error:\n"
             "        print('refused', error.winerror)\n")

    def said(self):
        child = subprocess.Popen([sys.executable, "-I", "-c", self.TRIES], stdin=subprocess.DEVNULL,
                                 stdout=subprocess.PIPE, creationflags=0x08000000 | childless.CREATE_SUSPENDED)
        held = childless.let_run(child)
        out, _ = child.communicate(timeout=60)
        self.assertEqual(child.returncode, 0)
        return held, out.decode().split()

    def test_the_program_runs_and_can_start_no_other(self):
        self.assertEqual(self.said(), (True, ["refused", "1816"] * 3))

    def test_where_windows_refuses_the_job_it_runs_as_any_program(self):
        with mock.patch.object(childless, "_hold", return_value=False):
            self.assertEqual(self.said(), (False, ["started"] * 3))


class LiveUsageTests(unittest.TestCase):
    """usage.probe_usage per pool: a stop's reset still ahead, else the live reading, else a passed stop, else None."""

    setUp = QuotaHistoryTests.setUp
    _seed = QuotaHistoryTests._seed

    def _probe(self, now, reading):
        calls = []
        snapshot = usage.probe_usage(self.home, now=now, live=lambda: (calls.append(now), reading)[1])
        return snapshot["pools"], calls

    def test_a_stop_still_ahead_holds_its_pool_whatever_the_reading(self):
        self._seed(UUID_TOP_A, stop=_stop())
        found, calls = self._probe(RESET_EPOCH - 1, quota.parse_usage(_reading()))
        self.assertEqual((found[pools.POOL_GEMINI]["available"], found[pools.POOL_GEMINI]["reset_at"]),
                         (False, RESET_EPOCH))
        # The other pool has no stop: the reading decides it.
        self.assertEqual(found[pools.POOL_CLAUDE_GPT]["available"], True)
        self.assertEqual(found[pools.POOL_CLAUDE_GPT]["reason"], "live_reading")
        self.assertEqual(len(calls), 1)

    def test_no_reading_is_taken_while_every_pool_is_held(self):
        self._seed(UUID_TOP_A, stop=_stop())
        self._seed(UUID_TOP_B, stop=_stop(model="claude-example", reset=LATER), user_time="2026-12-12T20:19:44Z")
        found, calls = self._probe(RESET_EPOCH - 1, quota.parse_usage(_reading()))
        self.assertEqual(calls, [])
        self.assertEqual({entry["available"] for entry in found.values()}, {False})

    def test_after_the_stops_reset_the_reading_decides_and_without_one_the_stop_does(self):
        self._seed(UUID_TOP_A, stop=_stop())
        empty = quota.parse_usage(_reading(gemini=[_bucket("gemini-weekly", 0, reset=LATER)]))
        found, _ = self._probe(RESET_EPOCH, empty)
        self.assertEqual((found[pools.POOL_GEMINI]["available"], found[pools.POOL_GEMINI]["reset_at"]),
                         (False, LATER_EPOCH))
        found, _ = self._probe(RESET_EPOCH, quota.unread(quota.AGY_MISSING))
        self.assertEqual((found[pools.POOL_GEMINI]["available"], found[pools.POOL_GEMINI]["reason"]),
                         (True, "quota_stop_reset"))
        # The reading's unknown pool with no stop stays unknown, and says why.
        self.assertEqual((found[pools.POOL_CLAUDE_GPT]["available"], found[pools.POOL_CLAUDE_GPT]["reason"]),
                         (None, quota.AGY_MISSING))

    def test_a_conversation_that_cannot_be_read_costs_its_own_stops_alone(self):
        self._seed(UUID_TOP_A, stop=_stop())
        self._seed(UUID_TOP_B, stop=_stop(model="claude-example", reset=LATER), user_time="2026-12-12T20:19:44Z")
        read, left = usage.history.read_error_steps, quota.parse_usage(_reading())

        def locked(home, conversation, **kwargs):
            if conversation == UUID_TOP_B:
                raise sqlite3.OperationalError("database is locked")
            return read(home, conversation, **kwargs)

        with mock.patch.object(usage.history, "read_error_steps", locked):
            found, _ = self._probe(RESET_EPOCH - 1, left)
            self.assertEqual((found[pools.POOL_GEMINI]["available"], found[pools.POOL_GEMINI]["reset_at"]),
                             (False, RESET_EPOCH))
            # The one that cannot be read may hold a later stop: only a live reading opens a pool then.
            found, _ = self._probe(RESET_EPOCH, quota.unread(quota.AGY_MISSING))
            self.assertIsNone(found[pools.POOL_GEMINI]["available"])
            found, _ = self._probe(RESET_EPOCH, left)
            self.assertIs(found[pools.POOL_GEMINI]["available"], True)

    def test_with_no_stop_only_the_reading_opens_a_pool(self):
        self._seed(UUID_TOP_A)
        for reading, available in ((quota.parse_usage(_reading()), True),
                                   (quota.parse_usage(_reading(gemini=[_bucket("gemini-weekly", 0)])), False),
                                   (quota.unread(quota.UNREADABLE), None), (None, None), ("junk", None)):
            with self.subTest(available=available):
                found, calls = self._probe(USER_EPOCH, reading)
                self.assertIs(found[pools.POOL_GEMINI]["available"], available)
                self.assertEqual(len(calls), 1)
        snapshot = usage.probe_usage(self.home, now=USER_EPOCH, live=lambda: 1 / 0)
        self.assertIsNone(snapshot["pools"][pools.POOL_GEMINI]["available"])
        self.assertIs(pools.pool_ready(usage.probe_usage(
            self.home, now=USER_EPOCH, live=lambda: quota.parse_usage(_reading())), pools.POOL_GEMINI)[0], True)
