"""Antigravity's other failure kinds, classified by the codes the app itself uses (Check 7), from synthetic steps."""
from __future__ import annotations

from contextlib import closing
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest

from antigravity_auto_resume import failures
from antigravity_auto_resume.antigravity import AntigravitySource, errors, history, paths, pools, transport, usage
from antigravity_auto_resume.domain import errors as domain_errors
from antigravity_auto_resume.domain import pools as domain_pools
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.store import Store
from test_antigravity_adapter import UUID_TOP_A, UUID_TOP_B
from test_antigravity_quota import USER_EPOCH, USER_TIME, _any, _field, _stop


DOMAIN = "cloudcode-pa.googleapis.com"
MONEY = ("PREPAID_BALANCE_EXHAUSTED", "INSUFFICIENT_G1_CREDITS_BALANCE", "BILLING_ACCOUNT_SPEND_LIMIT_EXCEEDED",
         "PROJECT_SPEND_CAP_EXCEEDED", "USER_SPEND_CAP_EXCEEDED")


def _fixed64(number, value):
    return bytes([(number << 3) | 1]) + value.to_bytes(8, "little")


def _step(*, code=503, reason=None, metadata=None, retry=None, encoding="protobuf", effect=None,
          status=None, step_type=None, step=35, extra=b""):
    """One type-17 step_payload: 24 -> 3 is CortexErrorDetails, 24.6 the ErrorEffect, 1 and 4 the step's type and
    status. `retry` is (seconds, nanos) in protobuf, or the retryDelay string in JSON."""
    details = b""
    if encoding == "protobuf":
        if reason is not None:
            info = _field(1, reason) + _field(2, DOMAIN)
            info += b"".join(_field(3, _field(1, key) + _field(2, value)) for key, value in (metadata or {}).items())
            details += _field(10, _any("ErrorInfo", info))
        if retry is not None:
            seconds, nanos = retry
            duration = _field(1, seconds) + (_field(2, nanos) if nanos else b"")
            details += _field(10, _any("RetryInfo", _field(1, duration)))
    else:
        items = []
        if reason is not None:
            items.append({"@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": reason, "domain": DOMAIN,
                          "metadata": metadata or {}})
        if retry is not None:
            items.append({"@type": "type.googleapis.com/google.rpc.RetryInfo", "retryDelay": retry})
        if items:
            details = _field(10, json.dumps(items))
    error = _field(1, "Sample error.") + _field(6, f"sample-trajectory-{step}") + details + extra
    if code is not None:
        error += _field(7, code)
    message = _field(3, error) + _field(5, 1)
    if effect is not None:
        message += _field(6, effect)
    envelope = b""
    if step_type is not None:
        envelope += _field(1, step_type)
    if status is not None:
        envelope += _field(4, status)
    return envelope + _field(24, message)


def _classify(payload, *, step=35, column_status=3, model="gemini-example", **entry):
    return errors.classify_error({"step_index": step, "step_status": column_status, "step_payload": payload,
                                  **entry}, conversation_model=model)


class ErrorKindTests(unittest.TestCase):
    def assertKind(self, payload, category, recoverable, reason=None, **entry):
        result = _classify(payload, **entry)
        self.assertEqual(result["category"], category)
        self.assertIs(result["recoverable"], recoverable)
        self.assertIs(result["recoverable"], failures.is_recoverable(category))
        if reason is not None:
            self.assertEqual(result["reason"], reason)
        if not recoverable:
            self.assertEqual(result["blocked_pool"], pools.POOL_UNKNOWN)
            self.assertNotIn("retry_after", result)
        return result

    def test_the_measured_quota_stop_stays_a_usage_limit(self):
        self.assertKind(_stop(), failures.USAGE_LIMIT, True, "quota_exhausted")

    def test_server_trouble_is_server_5xx(self):
        cases = ((14, None), (13, None), (500, None), (502, None), (503, None), (504, None), (599, None),
                 (503, "MODEL_CAPACITY_EXHAUSTED"), (429, "MODEL_CAPACITY_EXHAUSTED"),
                 (503, "PREFILL_QUEUE_OVERLOADED"), (14, "PREFILL_QUEUE_OVERLOADED"))
        for code, reason in cases:
            with self.subTest(code=code, reason=reason):
                result = self.assertKind(_step(code=code, reason=reason), "server_5xx", True)
                # With no model in the error, the continuation draws on the conversation's own pool.
                self.assertEqual(result["blocked_pool"], pools.POOL_GEMINI)
                self.assertIsNone(result["retry_after"])
                self.assertIsNone(result.get("reset_at"))
                self.assertEqual(result["awaits"], ())

    def test_a_deadline_is_a_timeout(self):
        self.assertKind(_step(code=4), "timeout", True, "deadline_exceeded")

    def test_the_short_rate_limit_is_rate_limit_transient(self):
        for code, reason in ((429, "RATE_LIMIT_EXCEEDED"), (8, "RATE_LIMIT_EXCEEDED"), (8, None)):
            with self.subTest(code=code, reason=reason):
                self.assertKind(_step(code=code, reason=reason), "rate_limit_transient", True)

    def test_retry_info_is_the_least_first_wait(self):
        cases = (
            (_step(code=429, reason="RATE_LIMIT_EXCEEDED", retry=(90, 500_000_000)), 91),
            (_step(code=429, reason="RATE_LIMIT_EXCEEDED", retry=(90, 0)), 90),
            (_step(code=429, reason="RATE_LIMIT_EXCEEDED", retry="90.5s", encoding="json"), 91),
            (_step(code=429, reason="RATE_LIMIT_EXCEEDED", retry="7s", encoding="json"), 7),
            (_step(code=503, reason="MODEL_CAPACITY_EXHAUSTED", retry=(9, 0)), 9),
            (_step(code=14, retry=(30, 0)), 30),
            (_step(code=4, retry="86400s", encoding="json"), 86400),
            # A zero delay is no delay (Gemini CLI: "a 0 delay counts as no delay").
            (_step(code=429, reason="RATE_LIMIT_EXCEEDED", retry=(0, 0)), None),
        )
        for payload, wait in cases:
            with self.subTest(wait=wait):
                result = _classify(payload)
                self.assertIs(result["recoverable"], True)
                self.assertEqual(result["retry_after"], wait)

    def test_the_error_model_names_the_pool_the_wait_belongs_to(self):
        payload = _step(code=503, reason="MODEL_CAPACITY_EXHAUSTED", metadata={"model": "claude-example"})
        self.assertEqual(_classify(payload)["blocked_pool"], pools.POOL_CLAUDE_GPT)
        self.assertEqual(_classify(_step(code=503), model=None)["blocked_pool"], pools.POOL_UNKNOWN)

    def test_a_wait_past_a_day_is_left_for_a_person(self):
        for payload in (_step(code=429, reason="RATE_LIMIT_EXCEEDED", retry=(86401, 0)),
                        _step(code=503, retry="86400.5s", encoding="json")):
            with self.subTest():
                self.assertKind(payload, failures.UNKNOWN, False, "retry_delay_beyond_a_day")

    def test_credits_and_spend_are_never_recovered(self):
        for reason in MONEY:
            for code in (429, 403, 8, 503):
                with self.subTest(reason=reason, code=code):
                    self.assertKind(_step(code=code, reason=reason, retry=(30, 0)), "terminal_policy", False,
                                    "credits_or_spend")

    def test_verification_and_terms_are_never_recovered(self):
        cases = ((403, "VALIDATION_REQUIRED", {"validation_url": "sample-link"}),
                 (403, "VALIDATION_REQUIRED", {}),
                 (403, "TOS_VIOLATION", {"appeal_url": "sample-link", "uiMessage": "true"}),
                 (403, "WORKSPACE_TOS_VIOLATION_CONTACT_SUPPORT", {}),
                 (403, "SAMPLE_ACTION", {"appeal_url": "sample-link"}),
                 (429, "RATE_LIMIT_EXCEEDED", {"appeal_url": "sample-link"}))
        for code, reason, metadata in cases:
            with self.subTest(code=code, reason=reason):
                self.assertKind(_step(code=code, reason=reason, metadata=metadata), "terminal_permission", False,
                                "verification_required")

    def test_sign_in_is_never_recovered(self):
        for code, reason in ((16, None), (401, None), (16, "SAMPLE_REASON")):
            with self.subTest(code=code):
                self.assertKind(_step(code=code, reason=reason), "terminal_auth", False, "unauthenticated")

    def test_invalid_request_and_not_found_are_terminal_invalid(self):
        cases = (
            (3, None, "invalid_argument"),
            (5, None, "not_found"),
            (9, None, "invalid_argument"),
            (11, None, "invalid_argument"),
            (12, None, "invalid_argument"),
            (400, None, "invalid_argument"),
            (404, None, "not_found"),
            (413, None, "invalid_argument"),
            (422, None, "invalid_argument"),
            (400, "MODEL_NOT_FOUND", "not_found"),
            (5, "MODEL_NOT_FOUND", "not_found"),
        )
        for code, reason, why in cases:
            with self.subTest(code=code, reason=reason):
                self.assertKind(_step(code=code, reason=reason), "terminal_invalid", False, why)

    def test_permission_denied_code_is_terminal_permission(self):
        self.assertKind(_step(code=7, reason=None), "terminal_permission", False, "permission_denied")

    def test_terminal_failures_are_never_recovered(self):
        cases = (
            (6, None),
            (10, None),
            (15, None),
            (429, "NON_RETRYABLE_QUOTA_EXCEEDED"),
            (400, "TURN_BUDGET_EXCEEDED"),
        )
        for code, reason in cases:
            with self.subTest(code=code, reason=reason):
                self.assertKind(_step(code=code, reason=reason), "terminal_failure", False, "terminal_error")

    def test_canceled_code_is_terminal_user(self):
        self.assertKind(_step(code=1, reason=None), "terminal_user", False, "canceled")

    def test_error_shape_is_content_free(self):
        from antigravity_auto_resume.domain.plug import FailureForm

        secret = "private user prompt text should never leak"
        step = {"step_payload": _step(code=400, reason="MODEL_NOT_FOUND", extra=_field(2, secret))}
        shape = errors.error_shape(step)
        self.assertEqual(shape, {"code": "ModelNotFound", "status": 400, "form": FailureForm.TAGGED, "has_message": True})
        self.assertNotIn(secret, repr(shape))

    def test_advanced_capacity_fence_requires_the_exact_error_info_reason_and_pool(self):
        from antigravity_auto_resume.domain.plug import Alternative
        for reason, allowed in (("MODEL_CAPACITY_EXHAUSTED", True), ("PREFILL_QUEUE_OVERLOADED", True),
                                ("ModelCapacityExhausted", False), ("serverOverloaded", False), (None, False)):
            with self.subTest(reason=reason):
                entry = {"step_payload": _step(code=503, reason=reason, retry=(420, 0))}
                classified = _classify(entry["step_payload"])
                facts = dict(errors.error_shape(entry, admission=True), category=classified["category"],
                             blocked_pool=classified["blocked_pool"], conversation_pool=classified["conversation_pool"],
                             turn_id=UUID_TOP_A, ordinal=35, retry_after=classified.get("retry_after"))
                self.assertIs(failures.admits(facts, Alternative.CAPACITY), allowed)
                self.assertFalse(failures.admits(dict(facts, blocked_pool="unknown"), Alternative.CAPACITY))
                self.assertFalse(failures.admits(dict(facts, turn_id=None), Alternative.CAPACITY))
                self.assertFalse(failures.admits(dict(facts, conversation_pool="claude_gpt"), Alternative.CAPACITY))
                if allowed:
                    self.assertEqual(facts["retry_after"], 420)

    def test_everything_else_is_unknown(self):
        cases = (
            (2, None, "unknown_error_code"),
            (99, None, "unknown_error_code"),
            (403, None, "unknown_error_code"),
            (429, None, "quota_reason_missing"),
            (429, "MODEL_QUOTA_EXHAUSTED", "unknown_error_reason"),
            (429, "GEMINI_ENTERPRISE_USER_QUOTA_EXHAUSTED", "unknown_error_reason"),
            (8, "QUOTA_EXHAUSTED", "unknown_error_reason"),
            (503, "QUOTA_EXHAUSTED", "unknown_error_reason"),
            (503, "SAMPLE_NEW_REASON", "unknown_error_reason"),
            (503, "RATE_LIMIT_EXCEEDED", "unknown_error_reason"),
            (None, None, "missing_error_code"),
        )
        for code, reason, why in cases:
            with self.subTest(code=code, reason=reason):
                self.assertKind(_step(code=code, reason=reason), failures.UNKNOWN, False, why)


class FinishedStepTests(unittest.TestCase):
    """Never twice: only a step the app has finished with is placed at all."""

    def assertRefused(self, result, reason):
        self.assertIs(result["recoverable"], False)
        self.assertIsNone(result["category"])
        self.assertEqual(result["blocked_pool"], pools.POOL_UNKNOWN)
        self.assertEqual(result["reason"], reason)

    def test_an_effect_that_retries_is_refused_by_name(self):
        for effect, reason in ((2, "effect_retry_feedback"), (3, "effect_retry_silent"),
                               (4, "effect_retry_transient"), (5, "effect_inline"), (9, "effect_unknown")):
            with self.subTest(effect=effect):
                self.assertRefused(_classify(_step(code=503, effect=effect)), reason)

    def test_no_effect_or_terminal_lets_the_step_classify(self):
        for effect in (None, 0, 1):
            with self.subTest(effect=effect):
                self.assertIs(_classify(_step(code=503, effect=effect))["recoverable"], True)

    def test_an_interrupted_step_is_refused_by_name(self):
        self.assertRefused(_classify(_step(code=503, status=12)), "interrupted_app_resumes")
        self.assertRefused(_classify(_step(code=503), column_status=12), "interrupted_app_resumes")
        self.assertRefused(_classify(_stop(), summary_cut_off=True), "interrupted_app_resumes")
        self.assertRefused(_classify(_step(code=503), summary_cut_off=True), "interrupted_app_resumes")

    def test_a_step_still_going_or_cancelled_is_refused(self):
        for status in (1, 2, 6, 8, 9, 11):
            with self.subTest(status=status):
                self.assertRefused(_classify(_step(code=503, status=status)), "step_not_finished")
                self.assertRefused(_classify(_step(code=503), column_status=status), "step_not_finished")

    def test_done_and_error_steps_classify(self):
        for status in (3, 7):
            with self.subTest(status=status):
                self.assertIs(_classify(_step(code=503, status=status, step_type=17), column_status=status)[
                    "recoverable"], True)
        self.assertIs(_classify(_step(code=503), column_status=None)["recoverable"], True)

    def test_another_step_type_is_refused(self):
        self.assertRefused(_classify(_step(code=503, step_type=15)), "step_type_mismatch")

    def test_every_kind_keeps_the_error_id_guard(self):
        self.assertRefused(_classify(_step(code=503, step=34)), "error_id_step_mismatch")
        self.assertRefused(_classify(_step(code=429, reason="RATE_LIMIT_EXCEEDED", step=34)),
                           "error_id_step_mismatch")

    def test_damaged_payloads_fail_closed(self):
        two_waits = _step(code=503, extra=_field(10, _any("RetryInfo", _field(1, _field(1, 5))))
                          + _field(10, _any("RetryInfo", _field(1, _field(1, 6)))))
        cases = (
            _step(code=503)[:-1],
            b"not protobuf",
            two_waits,
            _step(code=429, reason="RATE_LIMIT_EXCEEDED", retry="soon", encoding="json"),
            _step(code=429, reason="RATE_LIMIT_EXCEEDED", retry="5m", encoding="json"),
            _step(code=429, reason="RATE_LIMIT_EXCEEDED", retry=((1 << 64) - 5, 0)),
            _step(code=429, reason="RATE_LIMIT_EXCEEDED", retry=(5, 1_000_000_000)),
            _step(code="503"),
            _step(code=503, effect="1"),
            _field(24, _field(5, 1)),
        )
        for payload in cases:
            with self.subTest(length=len(payload)):
                self.assertRefused(_classify(payload), "damaged_payload")
        self.assertRefused(_classify(_step(code=503), column_status="DONE"), "damaged_payload")

    def test_a_fixed_width_field_in_the_step_is_skipped_not_damage(self):
        payload = _fixed64(7, 12345) + bytes([(9 << 3) | 5]) + (7).to_bytes(4, "little") + _step(code=503)
        self.assertIs(_classify(payload)["recoverable"], True)


def _raw_summary(*, killed=None, interrupted=None):
    # Field 28 = 1 (ERROR) and a fixed-width field, as a real summary may carry: neither decides anything alone.
    blob = _field(1, "Sample title") + _field(28, 1) + _fixed64(3, 1)
    if killed is not None:
        blob += _field(23, killed)
    if interrupted is not None:
        blob += _field(25, interrupted)
    return blob


class ErrorHistoryTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.source = AntigravitySource(self.home)
        self.summaries = []

    def _seed(self, conversation, payload, *, status="CASCADE_RUN_STATUS_IDLE", later_user=False,
              raw_summary=_raw_summary(), user_time=USER_TIME):
        rows = [(34, 14, 3, None), (35, 17, 3, payload)]
        if later_user:
            rows.append((36, 14, 3, None))
        db = paths.conversation_db(self.home, conversation)
        db.parent.mkdir(parents=True, exist_ok=True)
        with closing(sqlite3.connect(db)) as conn, conn:
            conn.execute("DROP TABLE IF EXISTS steps")
            conn.execute("CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER, "
                         "has_subtrajectory INTEGER, error_details BLOB, step_payload BLOB)")
            conn.executemany("INSERT INTO steps (idx, step_type, status, step_payload) VALUES (?, ?, ?, ?)", rows)
        self.summaries.append((conversation, None, 0, status, 36, 34, 0, 0, raw_summary))
        summary_db = paths.summaries_db(self.home)
        summary_db.parent.mkdir(parents=True, exist_ok=True)
        with closing(sqlite3.connect(summary_db)) as conn, conn:
            conn.execute("CREATE TABLE IF NOT EXISTS conversation_summaries (conversation_id TEXT PRIMARY KEY, "
                         "parent_conversation_id TEXT, nesting_depth INTEGER, status TEXT, step_count INTEGER, "
                         "last_user_input_step_index INTEGER, not_fully_idle INTEGER, killed INTEGER, "
                         "raw_summary BLOB)")
            conn.execute("DELETE FROM conversation_summaries")
            conn.executemany("INSERT INTO conversation_summaries VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", self.summaries)
        log = paths.transcript_full_path(self.home, conversation)
        log.parent.mkdir(parents=True, exist_ok=True)
        log.write_text(json.dumps({"type": "USER_INPUT", "step_index": 34, "status": "DONE",
                                   "created_at": user_time}) + "\n", encoding="utf-8")

    def _capacity(self, wait=120):
        return _step(code=503, reason="MODEL_CAPACITY_EXHAUSTED", metadata={"model": "gemini-example"},
                     retry=(wait, 0))

    def test_a_server_error_becomes_a_temporary_failure_with_its_wait(self):
        self._seed(UUID_TOP_A, self._capacity())
        record, = self.source.latest_failures()
        self.assertEqual(record["category"], "server_5xx")
        self.assertEqual(record["retry_after"], 120)
        self.assertIsNone(record["reset_at"])
        self.assertEqual(record["blocked_pool"], pools.POOL_GEMINI)
        self.assertEqual(record["completed_at"], USER_EPOCH)
        self.assertEqual(self.source.latest(UUID_TOP_A), record)
        # The engine's contract keeps the wait for a temporary kind (domain/errors.normalize).
        self.assertEqual(domain_errors.detect(record)["retry_after"], 120)
        self.assertEqual(self.source.rescan_evidence(UUID_TOP_A, record["turn_id"]), "still_latest")

    def test_a_newer_user_turn_supersedes_a_recoverable_kind(self):
        self._seed(UUID_TOP_A, self._capacity(), later_user=True)
        self.assertEqual(self.source.latest_failures(), [])
        self.assertIsNone(self.source.latest(UUID_TOP_A)["category"])

    def test_a_summary_not_idle_gives_no_failure(self):
        for status in ("CASCADE_RUN_STATUS_RUNNING", "CASCADE_RUN_STATUS_BUSY"):
            with self.subTest(status=status):
                self.summaries = []
                self._seed(UUID_TOP_A, self._capacity(), status=status)
                self.assertEqual(self.source.latest_failures(), [])

    def test_a_kind_never_recovered_gives_no_failure(self):
        for payload in (_step(code=429, reason="INSUFFICIENT_G1_CREDITS_BALANCE"), _step(code=401),
                        _step(code=429), _step(code=503, effect=3)):
            with self.subTest():
                self.summaries = []
                self._seed(UUID_TOP_A, payload)
                self.assertEqual(self.source.latest_failures(), [])

    def test_a_cut_off_summary_is_refused_by_name(self):
        for raw, cut_off in ((_raw_summary(), False), (_raw_summary(interrupted=0), False),
                             (_raw_summary(interrupted=1), True), (_raw_summary(killed=1), True),
                             (b"\x80", True), (_raw_summary() + b"\x0b", True)):
            with self.subTest(raw=raw):
                self.summaries = []
                self._seed(UUID_TOP_A, self._capacity(), raw_summary=raw)
                row, = history.list_conversations(self.home)
                self.assertIs(row["cut_off"], cut_off)
                self.assertEqual(len(self.source.latest_failures()), 0 if cut_off else 1)
                passed = self.source.passed_over(USER_EPOCH - 60, USER_EPOCH - 3600)["passed"]
                self.assertEqual([turn["reason"] for turn in passed], ["interrupted_app_resumes"] if cut_off else [])

    def test_a_summary_without_a_termination_reason_is_refused_by_name(self):
        # No blob is no evidence of a cut, but nor of a turn that ended in ERROR (Check 8: the startup row).
        self._seed(UUID_TOP_A, self._capacity(), raw_summary=None)
        row, = history.list_conversations(self.home)
        self.assertIs(row["cut_off"], False)
        self.assertIsNone(row["termination_reason"])
        self.assertEqual(self.source.latest_failures(), [])
        passed = self.source.passed_over(USER_EPOCH - 60, USER_EPOCH - 3600)["passed"]
        self.assertEqual([turn["reason"] for turn in passed], ["termination_not_error"])

    def test_a_temporary_stop_says_nothing_of_the_quota(self):
        self._seed(UUID_TOP_A, self._capacity())
        snapshot = usage.probe_usage(self.home, now=USER_EPOCH + 60)
        self.assertIsNone(snapshot["pools"][pools.POOL_GEMINI]["reset_at"])
        self.assertIsNone(snapshot["pools"][pools.POOL_GEMINI]["available"])

    def test_engine_waits_at_least_the_servers_retry_delay(self):
        self._seed(UUID_TOP_A, self._capacity(wait=7200))
        self._seed(UUID_TOP_B, _step(code=429, reason="PREPAID_BALANCE_EXHAUSTED"))
        now = USER_EPOCH + 60
        product = self.home / "product"
        backend = transport.AntigravityBackend(self.home, product_home=product)
        with closing(Store(product, migrate=False)) as store:
            store.set_enabled(True, now)
            engine = Engine(store, self.source, backend, clock=lambda: now)
            engine.collect()
            engine.collect()
            record, = store.records_in(("waiting_backoff", "waiting_reset", "waiting_poll"))
            self.assertEqual(record["thread_id"], UUID_TOP_A)
            self.assertEqual(record["state"], "waiting_backoff")
            self.assertEqual(record["category"], "server_5xx")
            self.assertEqual(record["blocked_pool"], pools.POOL_GEMINI)
            self.assertGreaterEqual(record["next_retry_at"], now + 7200)

    def test_a_quota_stop_that_names_an_orchestrator_is_still_waited_for(self):
        """Never offered as a model to go on with, but a stop of an unknown pool would never be continued."""
        self._seed(UUID_TOP_A, _stop(model="gemini-pro-orchestrator"))
        record, = self.source.latest_failures()
        self.assertEqual((record["blocked_pool"], record["conversation_pool"]), (pools.POOL_GEMINI, pools.POOL_GEMINI))
        reset_at = record["reset_at"]
        for now, open_ in ((reset_at - 60, False), (reset_at + 60, True)):
            with self.subTest(open=open_):
                found = domain_pools.pool_usage(usage.probe_usage(self.home, now=now), record["blocked_pool"])
                self.assertIs(found["available"], open_)

    def test_error_step_model_aligns_conversation_pool_on_first_turn_and_cross_pool_stops(self):
        # 1. First-turn quota & capacity stops: Desktop USER_INPUT carries no `model` field.
        for payload, expected_cat, expected_model, expected_pool in (
            (_stop(model="claude-opus-5-5-high"), failures.USAGE_LIMIT, "claude-opus-5-5-high", pools.POOL_CLAUDE_GPT),
            (_step(code=503, reason="MODEL_CAPACITY_EXHAUSTED", metadata={"model": "gemini-4-carbon-high"}, retry=(60, 0)),
             "server_5xx", "gemini-4-carbon-high", pools.POOL_GEMINI),
        ):
            with self.subTest(category=expected_cat, model=expected_model):
                self.summaries = []
                self._seed(UUID_TOP_A, payload)
                record, = self.source.latest_failures()
                self.assertEqual(record["category"], expected_cat)
                self.assertEqual(record["conversation_model"], expected_model)
                self.assertEqual(record["conversation_pool"], expected_pool)
                self.assertEqual(record["blocked_pool"], expected_pool)

        # 2. Cross-pool Orchestrator hand-back / UI switch: prior PLANNER_RESPONSE was Gemini,
        #    next stop failed on Claude before emitting a new PLANNER_RESPONSE.
        self.summaries = []
        self._seed(UUID_TOP_B, _stop(model="claude-opus-5-5-high"))
        log = paths.transcript_full_path(self.home, UUID_TOP_B)
        turns = [
            {"type": "USER_INPUT", "step_index": 32, "status": "DONE", "created_at": USER_TIME, "content": "plan"},
            {"type": "PLANNER_RESPONSE", "step_index": 33, "status": "DONE", "created_at": USER_TIME,
             "model": "gemini-helium-high"},
            {"type": "USER_INPUT", "step_index": 34, "status": "DONE", "created_at": USER_TIME, "content": "review"},
        ]
        log.write_text("".join(json.dumps(t) + "\n" for t in turns), encoding="utf-8")
        db = paths.conversation_db(self.home, UUID_TOP_B)
        with closing(sqlite3.connect(db)) as conn, conn:
            conn.executemany(
                "INSERT INTO steps (idx, step_type, status, step_payload) VALUES (?, ?, ?, ?)",
                [(32, 14, 3, None), (33, 15, 3, None)],
            )
        record, = self.source.latest_failures()
        self.assertEqual(record["conversation_model"], "claude-opus-5-5-high")
        self.assertEqual(record["conversation_pool"], pools.POOL_CLAUDE_GPT)
        self.assertEqual(record["blocked_pool"], pools.POOL_CLAUDE_GPT)
        # message_claim_binding holds until the Claude/GPT pool resets and binds to claude_gpt.
        reset_at = record["reset_at"]
        home_key = paths.record_home_key(self.home)
        self.assertIsNone(self.source.message_claim_binding(UUID_TOP_B, "m1", "words", home_key, reset_at - 60))
        bound = self.source.message_claim_binding(UUID_TOP_B, "m1", "words", home_key, reset_at + 60)
        self.assertIsNotNone(bound)
        self.assertEqual(bound["blocked_pool"], pools.POOL_CLAUDE_GPT)


if __name__ == "__main__":
    unittest.main()
