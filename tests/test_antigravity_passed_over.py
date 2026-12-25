"""Tests for `AntigravitySource.passed_over` and watcher skip-reason logging."""
from __future__ import annotations

from contextlib import closing
from datetime import datetime, timezone
import json
import logging
import os
from pathlib import Path
import sqlite3
import tempfile
import time
import unittest
from unittest.mock import patch

from antigravity_auto_resume import logbook
from antigravity_auto_resume.antigravity import (
    AntigravitySource,
    history,
    paths,
    step_turn_id,
    transcript,
    transport,
)
from antigravity_auto_resume.domain import errors as domain_errors, skips
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.store import Store
from test_antigravity_errors import _step
from test_antigravity_quota import MEASURED_SUMMARY, USER_EPOCH, USER_TIME, _field, _stop, _summary

PRIVATE = "secret-prompt-title-and-error-never-logged"


def _cid(number: int) -> str:
    return "0a1b2c3d-0099-4000-8000-%012d" % number


def _iso(epoch: float) -> str:
    return datetime.fromtimestamp(epoch, tz=timezone.utc).isoformat().replace("+00:00", "Z")


class PassedOverHome:
    """Minimal synthetic Antigravity Desktop home over scratch storage."""

    def __init__(self, root: Path):
        self.home = Path(root)
        self.rows: dict[str, dict] = {}

    def seed(
        self,
        conversation_id: str,
        *,
        stop: bytes | None = None,
        status: str = "CASCADE_RUN_STATUS_IDLE",
        parent_id: str | None = None,
        nesting_depth: int = 0,
        not_fully_idle: int = 0,
        killed: int = 0,
        raw_summary: bytes | None = MEASURED_SUMMARY,
        user_time: str = USER_TIME,
        modified_time: str | None = None,
        later_db_step: bool = False,
        later_transcript_step: bool = False,
        last_user_input_step_index: int = 34,
        step_status: int = 3,
        extra_transcript: list[dict] | None = None,
        append_broken_line: bool = False,
        title: str = "Sample Task",
        workspace_uris: str = '["file:///C:/Users/ExampleUser/project"]',
    ) -> str:
        db_rows = [(34, 14, 3, None)]
        if stop is not None:
            db_rows.append((35, 17, step_status, stop))
        else:
            db_rows.append((35, 15, 3, None))
        if later_db_step:
            db_rows.append((36, 14, 3, None))
        db = paths.conversation_db(self.home, conversation_id)
        db.parent.mkdir(parents=True, exist_ok=True)
        with closing(sqlite3.connect(db)) as conn, conn:
            conn.execute("DROP TABLE IF EXISTS steps")
            conn.execute(
                "CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER, "
                "has_subtrajectory INTEGER, error_details BLOB, step_payload BLOB)"
            )
            conn.executemany(
                "INSERT INTO steps (idx, step_type, status, step_payload) VALUES (?, ?, ?, ?)",
                db_rows,
            )

        self.rows[conversation_id] = {
            "conversation_id": conversation_id,
            "parent_conversation_id": parent_id,
            "nesting_depth": nesting_depth,
            "status": status,
            "step_count": len(db_rows),
            "last_user_input_step_index": last_user_input_step_index,
            "not_fully_idle": not_fully_idle,
            "killed": killed,
            "raw_summary": raw_summary,
            "title": title,
            "workspace_uris": workspace_uris,
            "last_modified_time": modified_time if modified_time is not None else user_time,
        }
        self._flush_summaries()

        log = paths.transcript_full_path(self.home, conversation_id)
        log.parent.mkdir(parents=True, exist_ok=True)
        lines = [
            {
                "type": "USER_INPUT",
                "step_index": 34,
                "status": "DONE",
                "source": "USER_EXPLICIT",
                "created_at": user_time,
                "model": "gemini-2.5-pro",
                "content": PRIVATE,
            }
        ]
        if stop is None:
            lines.append(
                {
                    "type": "PLANNER_RESPONSE",
                    "step_index": 35,
                    "status": "DONE",
                    "created_at": user_time,
                    "model": "gemini-2.5-pro",
                }
            )
        if later_transcript_step:
            lines.append(
                {
                    "type": "USER_INPUT",
                    "step_index": 36,
                    "status": "DONE",
                    "created_at": user_time,
                    "content": "later",
                }
            )
        if extra_transcript:
            lines.extend(extra_transcript)
        raw = "".join(json.dumps(item) + "\n" for item in lines)
        if append_broken_line:
            raw += '{"type":'
        log.write_text(raw, encoding="utf-8")
        return step_turn_id(conversation_id, 35)

    def _flush_summaries(self) -> None:
        db = paths.summaries_db(self.home)
        db.parent.mkdir(parents=True, exist_ok=True)
        with closing(sqlite3.connect(db)) as conn, conn:
            conn.execute(
                "CREATE TABLE IF NOT EXISTS conversation_summaries ("
                "conversation_id TEXT PRIMARY KEY, parent_conversation_id TEXT, nesting_depth INTEGER, "
                "status TEXT, step_count INTEGER, last_user_input_step_index INTEGER, "
                "not_fully_idle INTEGER, killed INTEGER, raw_summary BLOB, "
                "title TEXT, workspace_uris TEXT, last_modified_time TEXT)"
            )
            conn.execute("DELETE FROM conversation_summaries")
            conn.executemany(
                "INSERT INTO conversation_summaries VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                [
                    (
                        r["conversation_id"],
                        r["parent_conversation_id"],
                        r["nesting_depth"],
                        r["status"],
                        r["step_count"],
                        r["last_user_input_step_index"],
                        r["not_fully_idle"],
                        r["killed"],
                        r["raw_summary"],
                        r["title"],
                        r["workspace_uris"],
                        r["last_modified_time"],
                    )
                    for r in self.rows.values()
                ],
            )


class PassedOverReasonTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.sim = PassedOverHome(Path(tmp.name) / "desktop")
        self.source = AntigravitySource(self.sim.home)
        self.since = USER_EPOCH - 60
        self.before = USER_EPOCH - 7 * 86400

    def test_file_stamp_distinguishes_a_replaced_file_with_identical_size_and_mtime(self):
        from antigravity_auto_resume.antigravity import passed

        first = self.sim.home / "brain" / _cid(70) / ".system_generated" / "logs" / "transcript_full.jsonl"
        first.parent.mkdir(parents=True, exist_ok=True)
        first.write_bytes(b"{\"a\":1}\n")
        mtime_ns = first.stat().st_mtime_ns
        stamp_before = passed._file_stamp(first)
        other = first.with_name("other.jsonl")
        other.write_bytes(b"{\"b\":2}\n")
        os.utime(other, ns=(mtime_ns, mtime_ns))
        os.replace(other, first)
        os.utime(first, ns=(mtime_ns, mtime_ns))
        self.assertNotEqual(passed._file_stamp(first), stamp_before)

    def test_one_case_per_reason_and_agreement_with_latest_failures(self):
        cases = (
            ("newer_turn_db", {"stop": _stop(), "later_db_step": True}, skips.NEWER_TURN, None, 0),
            ("newer_turn_transcript", {"stop": _stop(), "later_transcript_step": True}, skips.NEWER_TURN, None, 0),
            (
                "before_window",
                {"stop": _stop(), "user_time": _iso(self.since - 3600), "modified_time": _iso(self.since - 3600)},
                skips.BEFORE_WINDOW,
                None,
                0,
            ),
            (
                "other_kind_subagent",
                {"stop": _stop(), "parent_id": _cid(99), "nesting_depth": 1},
                skips.OTHER_KIND,
                "subagent",
                1,
            ),
            ("interrupted_killed", {"stop": _stop(), "killed": 1}, skips.INTERRUPTED_APP_RESUMES, None, 1),
            (
                "interrupted_summary_flag",
                {"stop": _stop(), "raw_summary": MEASURED_SUMMARY + _field(25, 1)},
                skips.INTERRUPTED_APP_RESUMES,
                None,
                1,
            ),
            (
                "interrupted_step_status",
                {"stop": _stop(), "step_status": 12},
                skips.INTERRUPTED_APP_RESUMES,
                None,
                1,
            ),
            (
                "conversation_not_idle",
                {"stop": _stop(), "status": "CASCADE_RUN_STATUS_RUNNING"},
                skips.CONVERSATION_NOT_IDLE,
                None,
                1,
            ),
            (
                "not_fully_idle_column",
                {"stop": _stop(), "not_fully_idle": 1},
                skips.NOT_FULLY_IDLE,
                None,
                1,
            ),
            (
                "not_fully_idle_blob",
                {"stop": _stop(), "raw_summary": _summary(not_fully_idle=1)},
                skips.NOT_FULLY_IDLE,
                None,
                1,
            ),
            (
                "background_tasks",
                {"stop": _stop(), "raw_summary": _summary(background=2)},
                skips.BACKGROUND_TASKS,
                None,
                1,
            ),
            (
                "termination_not_error",
                {"stop": _stop(), "raw_summary": _summary(termination=4)},
                skips.TERMINATION_NOT_ERROR,
                None,
                1,
            ),
            (
                "projection_stale_incomplete",
                {"stop": _stop(), "append_broken_line": True},
                skips.PROJECTION_STALE,
                None,
                1,
            ),
            (
                "projection_stale_summary_behind",
                {"stop": _stop(), "last_user_input_step_index": 30},
                skips.PROJECTION_STALE,
                None,
                1,
            ),
            (
                # -1 is the app's word for "no user step after step 0" and for nothing else.
                "projection_stale_first_message_word_on_a_later_one",
                {"stop": _stop(), "last_user_input_step_index": -1},
                skips.PROJECTION_STALE,
                None,
                1,
            ),
            (
                "not_recovered_terminal_policy",
                {"stop": _step(code=429, reason="PREPAID_BALANCE_EXHAUSTED")},
                skips.NOT_RECOVERED,
                "terminal_policy",
                1,
            ),
            (
                "not_recovered_terminal_auth",
                {"stop": _step(code=401)},
                skips.NOT_RECOVERED,
                "terminal_auth",
                1,
            ),
            (
                "not_recovered_missing_reset",
                {"stop": _stop(reset=None)},
                skips.NOT_RECOVERED,
                "missing_reset_time",
                1,
            ),
            (
                "not_recovered_effect_retry",
                {"stop": _step(code=503, effect=3)},
                skips.NOT_RECOVERED,
                "effect_retry_silent",
                1,
            ),
        )
        for index, (label, kwargs, expected_reason, expected_kind, expected_seen) in enumerate(cases, start=1):
            with self.subTest(label=label):
                with tempfile.TemporaryDirectory() as case_tmp:
                    sim = PassedOverHome(Path(case_tmp) / "desktop")
                    source = AntigravitySource(sim.home)
                    cid = _cid(index)
                    turn_id = sim.seed(cid, **kwargs)
                    self.assertEqual(source.latest_failures(self.since), [])
                    read = source.passed_over(self.since, self.before)
                    self.assertEqual(read["seen"], expected_seen)
                    self.assertEqual(read["more"], 0)
                    self.assertEqual(read["unchecked"], 0)
                    self.assertEqual(len(read["passed"]), 1)
                    entry = read["passed"][0]
                    self.assertEqual(entry["thread_id"], cid)
                    self.assertEqual(entry["turn_id"], turn_id)
                    self.assertIsNone(entry["turns_id"])
                    self.assertEqual(entry["status"], "failed")
                    self.assertEqual(entry["reason"], expected_reason)
                    self.assertEqual(entry["kind"], expected_kind)
                    self.assertIn(expected_reason, skips.REASONS)
                    self.assertIn(expected_reason, logbook.SKIP_WORDS)

    def test_a_turn_taken_up_is_not_listed_but_counted_in_seen(self):
        cid = _cid(1)
        turn_id = self.sim.seed(cid, stop=_stop())
        brought = self.source.latest_failures(self.since)
        self.assertEqual([(row["thread_id"], row["turn_id"]) for row in brought], [(cid, turn_id)])

        read = self.source.passed_over(self.since, self.before)
        self.assertEqual(read["passed"], [])
        self.assertEqual(read["seen"], 1)

        # With every_status=True (Diagnostics contract), brought turns appear with reason=None.
        diag = self.source.passed_over(self.since, self.before, every_status=True)
        self.assertEqual(len(diag["passed"]), 1)
        self.assertEqual((diag["passed"][0]["turn_id"], diag["passed"][0]["reason"]), (turn_id, None))

    def test_known_turns_are_not_repeated(self):
        cid = _cid(1)
        turn_id = self.sim.seed(cid, stop=_stop(), parent_id=_cid(99), nesting_depth=1)
        first = self.source.passed_over(self.since, self.before)
        self.assertEqual([entry["turn_id"] for entry in first["passed"]], [turn_id])
        self.assertEqual(first["seen"], 1)

        second = self.source.passed_over(self.since, self.before, known=frozenset({turn_id}))
        self.assertEqual(second["passed"], [])
        self.assertEqual(second["seen"], 1)

    def test_nothing_is_listed_for_a_normal_stop(self):
        cid = _cid(1)
        self.sim.seed(cid, stop=None)
        with patch.object(transcript, "read_transcript_full", wraps=transcript.read_transcript_full) as read_tx:
            read = self.source.passed_over(self.since, self.before)
            self.assertEqual(read, {"seen": 0, "passed": [], "more": 0, "unchecked": 0})
            read_tx.assert_not_called()

        diag = self.source.passed_over(self.since, self.before, every_status=True)
        self.assertEqual(len(diag["passed"]), 1)
        self.assertEqual((diag["passed"][0]["status"], diag["passed"][0]["reason"]), ("completed", None))

    def test_an_unreadable_conversation_is_skipped_without_raising(self):
        bad_db = _cid(1)
        good_sub = _cid(2)
        too_large = _cid(3)
        self.sim.seed(bad_db, stop=_stop())
        paths.conversation_db(self.sim.home, bad_db).write_bytes(b"not a sqlite file")
        good_turn = self.sim.seed(good_sub, stop=_stop(), parent_id=_cid(99), nesting_depth=1)
        self.sim.seed(too_large, stop=_stop(), status="CASCADE_RUN_STATUS_RUNNING")
        big_path = paths.transcript_full_path(self.sim.home, too_large)
        big_size = big_path.stat().st_size
        small_size = paths.transcript_full_path(self.sim.home, good_sub).stat().st_size
        big_path.write_bytes(big_path.read_bytes() + b" " * (small_size + 64))

        with patch.object(transcript, "MAX_TRANSCRIPT_BYTES", max(big_size, small_size) + 16):
            read = self.source.passed_over(self.since, self.before)
        self.assertEqual([entry["turn_id"] for entry in read["passed"]], [good_turn])
        self.assertEqual(read["unchecked"], 2)

    def test_unchanged_conversations_are_not_reopened_across_ticks(self):
        c1, c2 = _cid(1), _cid(2)
        self.sim.seed(c1, stop=_stop(), parent_id=_cid(99), nesting_depth=1)
        self.sim.seed(c2, stop=None)

        with (
            patch.object(history, "read_error_steps_with_latest", wraps=history.read_error_steps_with_latest) as db_read,
            patch.object(transcript, "read_transcript_full", wraps=transcript.read_transcript_full) as tx_read,
        ):
            first = self.source.passed_over(self.since, self.before)
            self.assertEqual(len(first["passed"]), 1)
            self.assertEqual(db_read.call_count, 2)
            self.assertEqual(tx_read.call_count, 1)

            # Second and third ticks with nothing changed open neither conversation DB nor transcript.
            second = self.source.passed_over(self.since, self.since)
            third = self.source.passed_over(self.since, self.since)
            self.assertEqual(len(second["passed"]), 1)
            self.assertEqual(len(third["passed"]), 1)
            self.assertEqual(db_read.call_count, 2)
            self.assertEqual(tx_read.call_count, 1)

            # Changing the summary row invalidates the cache for that conversation alone.
            self.sim.rows[c1]["killed"] = 1
            self.sim._flush_summaries()
            fourth = self.source.passed_over(self.since, self.since)
            self.assertEqual(fourth["passed"][0]["reason"], skips.OTHER_KIND)
            self.assertEqual(db_read.call_count, 3)

    def test_newest_deadline_window_and_invalid_timestamps(self):
        for index in range(1, 6):
            ts = _iso(self.since + index * 10)
            self.sim.seed(_cid(index), stop=_stop(), status="CASCADE_RUN_STATUS_RUNNING", user_time=ts, modified_time=ts)
        # Strictly before `before` is excluded.
        old_ts = _iso(self.before - 10)
        self.sim.seed(_cid(6), stop=_stop(), status="CASCADE_RUN_STATUS_RUNNING", user_time=old_ts, modified_time=old_ts)

        capped = self.source.passed_over(self.since, self.before, newest=2)
        self.assertEqual(len(capped["passed"]), 2)
        self.assertEqual(capped["more"], 3)
        self.assertEqual([e["thread_id"] for e in capped["passed"]], [_cid(5), _cid(4)])

        expired = self.source.passed_over(self.since, self.before, deadline=time.monotonic() - 1.0)
        self.assertEqual(expired["passed"], [])
        self.assertEqual(expired["unchecked"], 5)

        for bad in (0.0, -1.0, float("nan")):
            with self.subTest(bad=bad), self.assertRaises(domain_errors.SourceError):
                self.source.passed_over(bad, self.before)
            with self.subTest(bad_before=bad), self.assertRaises(domain_errors.SourceError):
                self.source.passed_over(self.since, bad)

    def test_content_free_and_read_only(self):
        cid = _cid(1)
        self.sim.seed(
            cid,
            stop=_step(code=429, reason="PREPAID_BALANCE_EXHAUSTED"),
            title=PRIVATE,
            workspace_uris='["file:///C:/Users/ExampleUser/' + PRIVATE + '"]',
        )
        db_file = paths.conversation_db(self.sim.home, cid)
        sum_file = paths.summaries_db(self.sim.home)
        before_db = db_file.read_bytes()
        before_sum = sum_file.read_bytes()

        read = self.source.passed_over(self.since, self.before)
        self.assertEqual(len(read["passed"]), 1)
        self.assertEqual(read["passed"][0]["reason"], skips.NOT_RECOVERED)
        dumped = json.dumps(read)
        self.assertNotIn(PRIVATE, dumped)
        self.assertNotIn("ExampleUser", dumped)
        self.assertEqual(db_file.read_bytes(), before_db)
        self.assertEqual(sum_file.read_bytes(), before_sum)
        self.assertFalse(db_file.with_name(db_file.name + "-wal").exists())
        self.assertFalse(sum_file.with_name(sum_file.name + "-wal").exists())


class WatcherLogIntegrationTests(unittest.TestCase):
    """Drive `engine/detect.py` + `logbook.EngineLog` and verify one log line per skipped turn."""

    def setUp(self):
        self._loggers: list[tuple[logging.Logger, logging.Handler]] = []
        self.addCleanup(self._close_loggers)

    def _close_loggers(self):
        for logger, handler in self._loggers:
            logger.removeHandler(handler)
            handler.close()
        self._loggers.clear()

    def _file_log(self, path: Path) -> logbook.EngineLog:
        logger = logging.getLogger("test_antigravity_passed_over.%d.%d" % (id(self), len(self._loggers)))
        logger.propagate = False
        logger.setLevel(logging.INFO)
        handler = logging.FileHandler(path, encoding="utf-8")
        logger.addHandler(handler)
        self._loggers.append((logger, handler))
        return logbook.EngineLog(logger)

    def test_watcher_logs_each_passed_over_turn_once_and_never_logs_taken_up_turns(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.addCleanup(self._close_loggers)
        root = Path(tmp.name)
        sim = PassedOverHome(root / "desktop")
        now = USER_EPOCH + 60
        since = now - 3600

        c_brought = _cid(1)
        c_sub = _cid(2)
        c_idle = _cid(3)
        c_kind = _cid(4)
        c_old = _cid(5)
        c_newer = _cid(6)
        c_normal = _cid(7)

        sim.seed(c_brought, stop=_stop())
        t_sub = sim.seed(c_sub, stop=_stop(), parent_id=c_brought, nesting_depth=1)
        t_idle = sim.seed(c_idle, stop=_stop(), not_fully_idle=1)
        t_kind = sim.seed(c_kind, stop=_step(code=429, reason="PREPAID_BALANCE_EXHAUSTED"))
        t_old = sim.seed(c_old, stop=_stop(), user_time=_iso(since - 3600), modified_time=_iso(since - 3600))
        t_newer = sim.seed(c_newer, stop=_stop(), later_db_step=True)
        sim.seed(c_normal, stop=None)

        log_path = root / "watcher.log"
        source = AntigravitySource(sim.home)
        backend = transport.AntigravityBackend(sim.home, product_home=root / "product")
        with closing(Store(root / "state", migrate=False)) as store:
            store.set_enabled(True, now)
            engine = Engine(
                store,
                source,
                backend,
                clock=lambda: now,
                log=self._file_log(log_path),
                options={"detection_lookback_seconds": 3600},
            )
            for _ in range(3):
                engine.collect()
                now += 30

            # The brought turn became a waiting recovery record; none of the others did.
            records = store.all_records()
            self.assertEqual([row["thread_id"] for row in records], [c_brought])

            # A restarted watcher reading the same log does not repeat the skip lines.
            restarted = Engine(
                store,
                AntigravitySource(sim.home),
                backend,
                clock=lambda: now,
                log=self._file_log(log_path),
                options={"detection_lookback_seconds": 3600},
            )
            restarted.collect()

        self._close_loggers()
        lines = log_path.read_text(encoding="utf-8").splitlines()
        skip_lines = [line for line in lines if "not taken up (" in line]
        self.assertEqual(len(skip_lines), 5, "\n".join(skip_lines))
        parsed = {}
        for line in skip_lines:
            match = logbook.SKIP_LINE.search(line)
            self.assertIsNotNone(match, line)
            groups = match.groupdict()
            parsed[groups["turn"]] = (groups["thread"], groups["reason"], groups["kind"])
        self.assertEqual(
            parsed,
            {
                t_sub: (c_sub, skips.OTHER_KIND, "subagent"),
                t_idle: (c_idle, skips.NOT_FULLY_IDLE, None),
                t_kind: (c_kind, skips.NOT_RECOVERED, "terminal_policy"),
                t_old: (c_old, skips.BEFORE_WINDOW, None),
                t_newer: (c_newer, skips.NEWER_TURN, None),
            },
        )
        self.assertNotIn(c_brought, "\n".join(skip_lines))
        self.assertNotIn(c_normal, "\n".join(skip_lines))
        self.assertNotIn(PRIVATE, "\n".join(lines))
        seen_lines = [line for line in lines if "failed turn(s) seen" in line]
        self.assertEqual(len(seen_lines), 2, seen_lines)  # once for initial engine, once for restarted
        self.assertTrue(all("4 failed turn(s) seen" in line for line in seen_lines), seen_lines)


if __name__ == "__main__":
    unittest.main()
