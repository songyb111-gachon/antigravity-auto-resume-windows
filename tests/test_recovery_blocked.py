"""The watcher's self-check on Antigravity: recovery rules, unknown error codes, and unseen relay after update.

Every rule is judged only while the Antigravity relay is on, held for its duration over at least LOOKS looks at most
GAP_SECONDS apart, and cleared by the first look that does not find it. Ordinary waits (quota exhausted, relay off,
agy missing, signed-out account, stopping/disabled relay) never raise it.

No test starts Antigravity, agy, or the watcher: every fixture uses scratch directories and stubs.
"""
from __future__ import annotations

import json
import logging
from pathlib import Path
import sys
import tempfile
import types
import unittest
from unittest.mock import patch

_HERE = str(Path(__file__).resolve().parent)
for entry in (str(Path(_HERE).parent / "src"), _HERE):
    if entry not in sys.path:
        sys.path.insert(0, entry)

from antigravity_auto_resume import config  # noqa: E402
from antigravity_auto_resume.antigravity import AntigravitySource, quota, relay, transport, usage  # noqa: E402
from antigravity_auto_resume.domain import pools, public  # noqa: E402
from antigravity_auto_resume.engine import Engine, impossible  # noqa: E402
from antigravity_auto_resume.runtime import loop  # noqa: E402
from antigravity_auto_resume.store import Store as RealStore  # noqa: E402
from antigravity_auto_resume.ui.popup import model as popup  # noqa: E402
from test_antigravity_errors import _step  # noqa: E402
from test_antigravity_passed_over import PassedOverHome, _cid, _iso  # noqa: E402
from test_antigravity_quota import USER_EPOCH, _stop  # noqa: E402

T1 = "0a1b2c3d-0000-7000-8000-000000000001"
RELAY_REFUSES = "recovery_blocked:relay_refuses"
USAGE_PROTOCOL = "recovery_blocked:usage_protocol"


def look_over(judge, facts, *, minutes=11, runs=True, start=1000.0):
    """One look a minute for `minutes` minutes, each finding `facts`; returns the time of the last."""
    now = start
    for step in range(minutes + 1):
        now = start + 60.0 * step
        judge.look(now, runs, facts)
    return now


class RulesTests(unittest.TestCase):
    def test_contract_mismatch_refusals_raise_relay_refuses_after_ten_minutes_and_five_looks(self):
        for outcome in sorted(impossible.RELAY_REFUSAL_OUTCOMES):
            for wait_reason in ("queue_process_not_started", "thread_submission_cooldown"):
                with self.subTest(outcome=outcome, wait_reason=wait_reason):
                    facts = impossible.recovery_facts(
                        reasons={wait_reason}, relay_outcome=outcome, relay_identity_matches=True,
                    )
                    self.assertIs(facts["relay_refuses"], True)
                    judge = impossible.Judge()
                    self.assertIsNone(judge.word(look_over(judge, facts, minutes=9)))
                    judge = impossible.Judge()
                    self.assertEqual(judge.word(look_over(judge, facts, minutes=10)), RELAY_REFUSES)

    def test_ordinary_relay_refusals_and_waits_never_raise_relay_refuses(self):
        ordinary = (
            "sent", "expired", "withdrawn", "unanswered", "timeout", "failed:1",
            "refused:stopping", "refused:disabled", "refused:app_exited", "refused:consent",
            "refused:conversation_unavailable", "refused:relay_changed", "refused:text",
            "refused:conversation_id", "refused:timestamp", "refused:drop_folder", None,
        )
        for outcome in ordinary:
            with self.subTest(outcome=outcome):
                facts = impossible.recovery_facts(
                    reasons={"queue_process_not_started"}, relay_outcome=outcome, relay_identity_matches=True,
                )
                self.assertIs(facts["relay_refuses"], False)
        # A different relay generation (restarted Antigravity) clears the refusal.
        restarted = impossible.recovery_facts(
            reasons={"thread_submission_cooldown"}, relay_outcome="refused:format", relay_identity_matches=False,
        )
        self.assertIs(restarted["relay_refuses"], False)
        # A record waiting for a reset or usage is not waiting on a relay refusal.
        waiting_reset = impossible.recovery_facts(
            reasons={"waiting_reset", "usage_unavailable"}, relay_outcome="refused:format", relay_identity_matches=True,
        )
        self.assertIs(waiting_reset["relay_refuses"], False)

    def test_usage_reason_maps_quota_outcomes_and_excludes_missing_agy_and_signed_out(self):
        broken = {
            quota.UNREADABLE: "usage_probe_broken_answer",
            quota.POOL_ABSENT: "usage_probe_broken_answer",
            quota.NO_BINDING_BUCKET: "usage_probe_broken_answer",
            quota.AGY_TIMEOUT_REASON: "usage_probe_broken_start",
        }
        for source_reason, expected in broken.items():
            with self.subTest(reason=source_reason):
                self.assertEqual(impossible.usage_reason({"available": None, "reason": source_reason}), expected)
        ordinary = (
            quota.AGY_MISSING,
            quota.AGY_FAILED,
            quota.REFRESHING,
            "quota_stop_unknown",
            "unknown_blocked_pool",
            "ai_credits_not_safe",
            "missing_pool_state",
            "missing_blocked_pool",
            "pool_unavailable",
            None,
        )
        for source_reason in ordinary:
            with self.subTest(ordinary=source_reason):
                self.assertEqual(impossible.usage_reason({"available": None, "reason": source_reason}), "usage_unknown")

    def test_with_the_relay_off_nothing_is_judged(self):
        judge = impossible.Judge()
        facts = {"relay_refuses": True, "usage_protocol": True}
        self.assertIsNone(judge.word(look_over(judge, facts, minutes=31, runs=False)))
        self.assertIsNone(judge.word(look_over(judge, facts, minutes=31, runs=None)))

    def test_ten_minutes_and_five_looks_are_needed_and_one_clear_look_clears_it(self):
        judge = impossible.Judge()
        held = {"relay_refuses": True}
        # Only 4 looks over 10 minutes is not enough (needs LOOKS = 5).
        for offset in (0, 200, 400, 600):
            judge.look(1000.0 + offset, True, held)
        self.assertIsNone(judge.word(1600.0))
        judge.look(1700.0, True, held)
        self.assertEqual(judge.word(1700.0), RELAY_REFUSES)
        # First look without it clears immediately.
        judge.look(1760.0, True, {"relay_refuses": False})
        self.assertIsNone(judge.word(1760.0))

    def test_looks_far_apart_start_the_count_again(self):
        judge = impossible.Judge()
        judge.look(1000.0, True, {"relay_refuses": True})
        judge.look(1000.0 + 7200, True, {"relay_refuses": True})
        self.assertIsNone(judge.word(1000.0 + 7200))

    def test_usage_protocol_holds_after_half_an_hour(self):
        judge = impossible.Judge()
        facts = impossible.recovery_facts(reasons={"usage_probe_broken_answer"})
        self.assertIs(facts["usage_protocol"], True)
        self.assertIsNone(judge.word(look_over(judge, facts, minutes=29)))
        judge = impossible.Judge()
        self.assertEqual(judge.word(look_over(judge, facts, minutes=30)), USAGE_PROTOCOL)
        judge.look(1000.0 + 31 * 60.0, True, {"usage_protocol": False})
        self.assertIsNone(judge.word(1000.0 + 31 * 60.0))

    def test_codex_only_rules_are_gone_from_public_words(self):
        self.assertEqual(public.RECOVERY_RULES, ("relay_refuses", "usage_protocol"))
        for gone in ("held_elsewhere", "locks_unread", "stale_database"):
            self.assertNotIn(gone, public.RECOVERY_RULES)
            self.assertNotIn("recovery_blocked:" + gone, public.WORDS)


class Store:
    def __init__(self, rows):
        self.rows = rows

    def records_in(self, states, home_key=None):
        return [dict(row) for row in self.rows]


class Watcher(loop.WatchLoop):
    """The watch loop's self-check alone, over a scratch home."""

    def __init__(self, root):
        self.paths = config.Paths(root)
        self.paths.state_dir.mkdir(parents=True, exist_ok=True)
        self.logger = logging.getLogger("test_recovery_blocked")
        self.failures = []

    def _record_failure(self, label):
        self.failures.append(label)


class FeederTests(unittest.TestCase):
    """The watcher gathers Antigravity self-check facts, writes selfcheck.json, and readers show it."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.watcher = Watcher(self.root / "product")
        self.relay_identity = (1234, 500.0)
        self.relay_on = True
        self.watcher.relay_status = lambda: ("on", self.relay_identity) if self.relay_on else ("off", None)
        self.backend = types.SimpleNamespace(last_relay_result=None)
        self.unknown_rows = []
        self.source = types.SimpleNamespace(
            summary_problem=lambda: None,
            unknown_errors=lambda since: list(self.unknown_rows),
        )
        self.engine = types.SimpleNamespace(
            detection_failed=False, home_key="", backend=self.backend, source=self.source,
        )
        self.store = Store([])
        self.now = 0.0
        clock = patch.object(loop.time, "time", side_effect=lambda: self.now)
        clock.start()
        self.addCleanup(clock.stop)

    def run_for(self, minutes, started=500.0, start=1000.0):
        for step in range(minutes + 1):
            self.now = start + 60.0 * step
            self.watcher._self_check(self.store, self.engine, started)

    def written(self):
        return json.loads(self.watcher.paths.self_check_file.read_text(encoding="utf-8"))

    def test_the_watcher_writes_history_unreadable_and_readers_show_attention(self):
        self.engine.detection_failed = True
        self.run_for(2)
        self.assertEqual(self.watcher.failures, [])
        reason = "detection_blocked:history_unreadable"
        check = public.self_check(self.written(), 500.0)
        self.assertEqual(check, {"blocked": reason, "unknown_error": None, "layout_untested": None,
                                 "updated_from": None})
        watcher = {"running": True, "ticking": True, "engine_state": "structurally_compatible", "self_check": check}
        status = {"watcher_running": True, "enabled": True, "watcher": watcher}
        self.assertEqual(popup.activity(status, [], 0.0), "attention")
        self.assertTrue(popup.icon_attention(status, []))
        self.assertEqual(popup.snapshot_activity({"enabled": True, "blocked": True}, 0.0), "attention")

    def test_before_three_ticks_and_of_another_watcher_nothing_is_said(self):
        self.engine.detection_failed = True
        self.run_for(1)
        self.assertIsNone(public.self_check(self.written(), 500.0))
        self.run_for(2)
        self.assertIsNotNone(public.self_check(self.written(), 500.0))
        self.assertIsNone(public.self_check(self.written(), 501.0))

    def test_a_relay_without_a_fresh_identity_says_nothing_about_unreadable_history(self):
        self.engine.detection_failed = True
        self.watcher.relay_status = lambda: ("stale", None)
        self.run_for(3)
        self.assertIsNone(self.written()["blocked"])

    def test_relay_refuses_is_written_after_ten_minutes_and_clears_when_relay_restarts_or_succeeds(self):
        self.store = Store([{"thread_id": T1, "last_error": "thread_submission_cooldown"}])
        self.backend.last_relay_result = ("refused:format", self.relay_identity)
        self.run_for(9)
        self.assertIsNone(self.written()["blocked"])
        self.now = 1000.0 + 10 * 60.0
        self.watcher._self_check(self.store, self.engine, 500.0)
        self.assertEqual(self.written()["blocked"], RELAY_REFUSES)
        # Restarting Antigravity gives a new relay identity and clears it on the very next look.
        self.relay_identity = (5678, 1500.0)
        self.now = 1000.0 + 11 * 60.0
        self.watcher._self_check(self.store, self.engine, 500.0)
        self.assertIsNone(self.written()["blocked"])
        # Re-establish, then clear by a successful send.
        self.backend.last_relay_result = ("refused:agentapi_unavailable", self.relay_identity)
        self.run_for(10, start=2000.0)
        self.assertEqual(self.written()["blocked"], RELAY_REFUSES)
        self.backend.last_relay_result = ("sent", self.relay_identity)
        self.now = 2000.0 + 11 * 60.0
        self.watcher._self_check(self.store, self.engine, 500.0)
        self.assertIsNone(self.written()["blocked"])

    def test_relay_refuses_is_not_judged_while_relay_is_off_or_refusal_is_ordinary(self):
        self.store = Store([{"thread_id": T1, "last_error": "queue_process_not_started"}])
        self.backend.last_relay_result = ("refused:format", self.relay_identity)
        self.relay_on = False
        self.run_for(12)
        self.assertIsNone(self.written()["blocked"])
        self.relay_on = True
        self.backend.last_relay_result = ("refused:stopping", self.relay_identity)
        self.run_for(12, start=3000.0)
        self.assertIsNone(self.written()["blocked"])

    def test_usage_protocol_is_written_after_half_an_hour_and_never_for_ordinary_usage_waits(self):
        self.store = Store([{"thread_id": T1, "last_error": "usage_unknown"}])
        self.run_for(32)
        self.assertIsNone(self.written()["blocked"])
        self.store = Store([{"thread_id": T1, "last_error": "usage_unavailable"}])
        self.run_for(32, start=4000.0)
        self.assertIsNone(self.written()["blocked"])
        self.store = Store([{"thread_id": T1, "last_error": "usage_probe_broken_answer"}])
        self.run_for(29, start=8000.0)
        self.assertIsNone(self.written()["blocked"])
        self.now = 8000.0 + 30 * 60.0
        self.watcher._self_check(self.store, self.engine, 500.0)
        self.assertEqual(self.written()["blocked"], USAGE_PROTOCOL)
        self.store = Store([])
        self.now = 8000.0 + 31 * 60.0
        self.watcher._self_check(self.store, self.engine, 500.0)
        self.assertIsNone(self.written()["blocked"])

    def test_unknown_error_reports_newest_code_and_its_count_only(self):
        self.unknown_rows = [
            {"completed_at": 900.0, "code": "OlderNewError"},
            {"completed_at": 950.0, "code": "ModelQuotaExhausted"},
            {"completed_at": 980.0, "code": "ModelQuotaExhausted"},
            {"completed_at": 990.0, "code": "not valid free text!"},
        ]
        self.run_for(0)
        check = public.self_check(self.written(), 500.0)
        self.assertEqual(check["unknown_error"], {"code": "ModelQuotaExhausted", "count": 2})
        self.assertIsNone(check["blocked"])
        self.assertIsNone(check["layout_untested"])

    def test_updated_from_appears_only_when_prior_version_saw_relay_and_clears_when_seen(self):
        # Prior version 0.1.0 never saw the relay on -> updating to 0.1.1 says nothing.
        with patch.object(config, "version", return_value="0.1.0"):
            first = Watcher(self.root / "never_seen")
            first.relay_status = lambda: ("off", None)
            first._self_check(Store([]), self.engine, 500.0)
        with patch.object(config, "version", return_value="0.1.1"):
            after = Watcher(self.root / "never_seen")
            after.relay_status = lambda: ("off", None)
            after._self_check(Store([]), self.engine, 600.0)
            self.assertIsNone(json.loads(after.paths.self_check_file.read_text(encoding="utf-8"))["updated_from"])

        # Prior version 0.1.0 saw the relay on -> updating to 0.1.1 reports updated_from until relay comes on.
        with patch.object(config, "version", return_value="0.1.0"):
            prior = Watcher(self.root / "seen")
            prior.relay_status = lambda: ("on", (10, 100.0))
            prior._self_check(Store([]), self.engine, 500.0)
            self.assertIsNone(json.loads(prior.paths.self_check_file.read_text(encoding="utf-8"))["updated_from"])
        with patch.object(config, "version", return_value="0.1.1"):
            updated = Watcher(self.root / "seen")
            seen_now = False
            updated.relay_status = lambda: ("on", (20, 200.0)) if seen_now else ("off", None)

            def said(watcher, at, started=600.0):
                self.now = at
                watcher._self_check(Store([]), self.engine, started)
                self.assertEqual(watcher.failures, [])
                note = public.self_check(json.loads(watcher.paths.self_check_file.read_text(encoding="utf-8")), started)
                return note["updated_from"] if note is not None else None

            # While Antigravity is closed there is nothing to restart; once it runs, its relay is given a minute.
            desktops = []
            listed = self.enterContext(patch.object(loop.probes, "running_desktops", side_effect=lambda: list(desktops)))
            self.assertIsNone(said(updated, 1000.0))
            self.assertIsNone(said(updated, 1900.0))
            desktops.append("Antigravity.exe")
            self.assertIsNone(said(updated, 2000.0))
            count = listed.call_count
            self.assertIsNone(said(updated, 2010.0))
            self.assertEqual(listed.call_count, count)              # asked once a minute, not every tick
            self.assertEqual(said(updated, 2061.0), "0.1.0")
            desktops.clear()
            self.assertIsNone(said(updated, 2122.0))
            desktops.append("Antigravity.exe")
            # A restarted 0.1.1 watcher before Antigravity restarts still remembers 0.1.0.
            restarted = Watcher(self.root / "seen")
            restarted.relay_status = lambda: ("on", (20, 200.0)) if seen_now else ("off", None)
            self.assertIsNone(said(restarted, 3000.0, 700.0))
            self.assertEqual(said(restarted, 3061.0, 700.0), "0.1.0")
            # Once Antigravity restarts and the relay comes on, updated_from goes away and stays gone.
            seen_now = True
            restarted._self_check(Store([]), self.engine, 700.0)
            self.assertIsNone(json.loads(restarted.paths.self_check_file.read_text(encoding="utf-8"))["updated_from"])
            seen_now = False
            restarted._self_check(Store([]), self.engine, 700.0)
            self.assertIsNone(json.loads(restarted.paths.self_check_file.read_text(encoding="utf-8"))["updated_from"])

    def test_the_self_check_does_not_ask_the_relay_once_seen_and_healthy(self):
        # First tick records that this version saw the relay on; subsequent healthy ticks with nothing waiting stop asking.
        self.run_for(0)
        asked = patch.object(self.watcher, "relay_status", side_effect=AssertionError)
        with asked as port:
            self.run_for(3, start=2000.0)
        port.assert_not_called()
        self.assertEqual(self.watcher.failures, [])
        self.assertIsNone(self.written()["blocked"])


class AntigravityEndToEndSelfCheckTests(unittest.TestCase):
    """Real AntigravitySource, AntigravityBackend, Engine, and WatchLoop._self_check wired together."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.sim = PassedOverHome(self.root / "desktop")
        self.source = AntigravitySource(self.sim.home)
        self.product = self.root / "product"

    def test_source_unknown_errors_reads_unknown_reason_and_code_from_latest_turns(self):
        c1, c2, c3, c4 = _cid(1), _cid(2), _cid(3), _cid(4)
        self.sim.seed(c1, stop=_step(code=429, reason="MODEL_QUOTA_EXHAUSTED"), user_time=_iso(USER_EPOCH + 10))
        self.sim.seed(c2, stop=_step(code=429, reason="MODEL_QUOTA_EXHAUSTED"), user_time=_iso(USER_EPOCH + 20))
        self.sim.seed(c3, stop=_step(code=403, reason=None), user_time=_iso(USER_EPOCH + 5))
        # Superseded error turn must not be counted.
        self.sim.seed(c4, stop=_step(code=429, reason="NEWER_IGNORED_REASON"),
                      user_time=_iso(USER_EPOCH + 30), later_db_step=True)
        found = self.source.unknown_errors(USER_EPOCH)
        self.assertEqual(sorted((row["completed_at"], row["code"]) for row in found), [
            (USER_EPOCH + 5, "HTTP403"),
            (USER_EPOCH + 10, "ModelQuotaExhausted"),
            (USER_EPOCH + 20, "ModelQuotaExhausted"),
        ])
        watcher = Watcher(self.product)
        watcher.relay_status = lambda: ("on", (12, 34.0))
        engine = types.SimpleNamespace(detection_failed=False, home_key="", backend=None, source=self.source)
        with patch.object(loop.time, "time", return_value=USER_EPOCH + 120):
            watcher._self_check(Store([]), engine, 500.0)
        written = json.loads(watcher.paths.self_check_file.read_text(encoding="utf-8"))
        self.assertEqual(written["unknown_error"], {"code": "ModelQuotaExhausted", "count": 2})

    def test_engine_usage_wait_records_usage_probe_broken_reason_from_quota_outcomes(self):
        self.sim.seed(_cid(1), stop=_step(code=503, reason="MODEL_CAPACITY_EXHAUSTED"))
        now = [USER_EPOCH + 60]
        for quota_reason, expected_error in (
            (quota.UNREADABLE, "usage_probe_broken_answer"),
            (quota.AGY_TIMEOUT_REASON, "usage_probe_broken_start"),
            (quota.AGY_MISSING, "usage_unknown"),
            (quota.AGY_FAILED, "usage_unknown"),
        ):
            with self.subTest(quota_reason=quota_reason):
                case_product = self.root / ("usage_" + quota_reason)
                reader = types.SimpleNamespace(read=lambda r=quota_reason: quota.unread(r), age=lambda: None)
                backend = transport.AntigravityBackend(
                    self.sim.home, product_home=case_product, quota_reader=reader,
                )
                with RealStore(case_product / "config", migrate=False) as store:
                    store.set_enabled(True, now[0])
                    engine = Engine(store, self.source, backend, clock=lambda: now[0])
                    engine.collect()
                    row, = store.records_in(("waiting_backoff",))
                    usage_snap = engine.usage_for(row)
                    engine._usage_wait(row, usage_snap, now[0])
                    waited, = store.records_in(("waiting_for_usage",))
                    self.assertEqual(waited["last_error"], expected_error)

    def test_backend_records_last_relay_result_and_relay_seen_is_in_owned_state_files(self):
        backend = transport.AntigravityBackend(self.sim.home, product_home=self.product)
        identity = (42, 100.0)
        with (patch.object(backend, "loaded", return_value="loaded"),
              patch.object(relay, "request_send", return_value="refused:format")):
            result = backend.send(_cid(1), "Please retry.\n\n[antigravity-auto-resume:0123456789abcdef]",
                                  app_identity=identity)
        self.assertEqual(result, {"outcome": "not_started", "error_code": "relay_refused_format"})
        self.assertEqual(backend.last_relay_result, ("refused:format", identity))

        paths = config.Paths(self.product)
        paths.ensure()
        (paths.state_dir / "relay-seen.123.json.tmp").write_text("{}", encoding="utf-8")
        owned = paths.owned_state_files()
        self.assertIn(paths.relay_seen_file, owned)
        self.assertIn(paths.state_dir / "relay-seen.123.json.tmp", owned)


if __name__ == "__main__":
    unittest.main()
