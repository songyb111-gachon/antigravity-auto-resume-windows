"""Faults that Codex Auto Resume v0.6.26 had and this port with it, as the original's v0.6.28 to v0.6.29-beta.2 found them:
each case failed here before its fix."""
from __future__ import annotations

from contextlib import nullcontext
from datetime import datetime, timedelta, timezone
import os
from pathlib import Path
import shutil
import sqlite3
import stat
import tempfile
import threading
import time
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from antigravity_auto_resume import control, failures, logbook, machine, power, quiet, savelock, settings, startup
from antigravity_auto_resume.antigravity import history
from antigravity_auto_resume.config import Paths
from antigravity_auto_resume.domain import ids as domain_ids
from antigravity_auto_resume.domain.longpath import extended
from antigravity_auto_resume.domain.plug import DEFER, Alternative
from antigravity_auto_resume.engine import Engine
from antigravity_auto_resume.engine.freshness import FreshnessMixin
from antigravity_auto_resume.engine.launches import LaunchPool
from antigravity_auto_resume.engine.outcome import OutcomeMixin
from antigravity_auto_resume.runtime.homes import ExtraHomes
from antigravity_auto_resume.runtime.waking import Waking
from antigravity_auto_resume.store import Store
from antigravity_auto_resume.win import acl, folderid, power as win_power
from test_antigravity_errors import _classify, _step
from test_engine import T1, T2, TURN_A, EngineCase
from test_power import FakeEngine, FakePort, values
from test_retry_now_usage import CheckCase


class _FakeWinreg:
    HKEY_CURRENT_USER = object()
    KEY_READ = 1
    KEY_SET_VALUE = 2
    REG_SZ = 1
    REG_DWORD = 4

    def __init__(self):
        self.keys = {}

    class _Key:
        def __init__(self, reg, path):
            self._reg, self._path = reg, path

        def __enter__(self):
            return self

        def __exit__(self, *_):
            return False

    def OpenKey(self, _root, path, _reserved, _access):
        if path not in self.keys:
            raise FileNotFoundError(path)
        return self._Key(self, path)

    def CreateKeyEx(self, _root, path, _reserved, _access):
        self.keys.setdefault(path, {})
        return self._Key(self, path)

    def QueryValueEx(self, key, name):
        values_map = self.keys.get(key._path, {})
        if name not in values_map:
            raise FileNotFoundError(name)
        return values_map[name]

    def SetValueEx(self, key, name, _reserved, kind, value):
        self.keys.setdefault(key._path, {})[name] = (value, kind)


class WakeTests(unittest.TestCase):
    def test_wake_during_notification_survives(self):
        port = FakePort()
        waking = Waking(signal=lambda: None, log=lambda _: None, port=port, clock=lambda: 10000.0)
        engine = FakeEngine()
        on = values(keep_awake="always")
        waking.before(engine, on)
        listener = port.listeners[0]
        listener.on_wake()
        original = engine.after_sleep

        def tell(*args):
            original(*args)
            listener.on_wake()

        engine.after_sleep = tell
        waking.before(engine, on)
        engine.after_sleep = original
        waking.before(engine, on)
        self.assertEqual(len(engine.told), 2)

    def test_failed_after_sleep_retells_the_wake(self):
        port = FakePort()
        waking = Waking(signal=lambda: None, log=lambda _: None, port=port, clock=lambda: 10000.0)
        engine = FakeEngine()
        on = values(keep_awake="always")
        waking.before(engine, on)
        port.listeners[0].on_wake()
        original = engine.after_sleep
        engine.after_sleep = Mock(side_effect=RuntimeError("busy"))
        with self.assertRaises(RuntimeError):
            waking.before(engine, on)
        engine.after_sleep = original
        waking.before(engine, on)
        self.assertEqual(len(engine.told), 1)


class _CountPort(FakePort):
    def __init__(self, elapsed=100.0, awake=100.0):
        super().__init__()
        self.elapsed = elapsed
        self.awake = awake

    def counts(self):
        return (self.elapsed, self.awake)


def _seed_usage(store, thread_id, turn_id, reset_at, now, *, home_key=""):
    key = domain_ids.interruption_id(thread_id, turn_id, 1, now - 10.0)
    record = {
        "thread_id": thread_id, "turn_id": turn_id, "completed_at": now - 10.0,
        "started_at": now - 20.0, "ordinal": 1, "interruption_id": key,
        "reset_at": reset_at, "limit_type": "primary", "uncertain": False,
        "category": failures.USAGE_LIMIT,
    }
    assert store.register(record, now, next_retry_at=reset_at, state="waiting_reset", home_key=home_key)
    return key


class SleepTests(EngineCase):
    def test_wall_clock_jump_is_not_a_sleep(self):
        port = _CountPort(elapsed=1000.0, awake=1000.0)
        now = [1_790_000_000.0]
        waking = Waking(signal=lambda: None, log=lambda _: None, port=port, clock=lambda: now[0])
        seen = []

        class Recorder:
            def after_sleep(self, since, slept, woke=None):
                seen.append((since, slept, woke))

        on = values(ask_after_sleep_minutes="m30")
        self.assertEqual(waking.before(Recorder(), on), 0.0)
        # Wall clock jumps forward 3 hours, but both interrupt counters move by only 60 s (no sleep).
        now[0] += 3 * 3600.0
        port.elapsed += 60.0
        port.awake += 60.0
        self.assertEqual(waking.before(Recorder(), on), 0.0)
        self.assertEqual(seen, [])

    def test_sleep_holds_every_home_under_one_notice_and_not_after_wake(self):
        h = self.h
        h.engine.apply_policy(values(ask_after_sleep_minutes="m30"))
        notices = []
        h.engine.notify = lambda kind, detail: notices.append((kind, detail))
        extra_engine = SimpleNamespace(_usage_cache=("cached", {}), _loaded_cache={"t": (1.0, "loaded")})
        h.engine._extra_engines = (extra_engine,)
        h.engine._usage_cache = ("cached", {})
        h.engine._loaded_cache["t"] = (1.0, "loaded")
        since = h.now
        woke = since + 3600.0
        h.now = woke + 120.0
        # Primary due during sleep, extra home due during sleep, primary due after wake.
        due_primary = _seed_usage(h.store, T1, TURN_A, since + 1800.0, since - 60.0)
        due_extra = _seed_usage(h.store, T2, "bbbbbbbb-bbbb-7bbb-8bbb-bbbbbbbbbbbb", since + 2400.0,
                                since - 60.0, home_key="a" * 64)
        after_wake = _seed_usage(h.store, "00000000-0000-0000-0000-000000000003",
                                 "cccccccc-cccc-7ccc-8ccc-cccccccccccc", woke + 60.0, since - 60.0)
        held = h.engine.after_sleep(since, 3600.0, woke)
        self.assertEqual(held, 2)
        self.assertEqual(h.store.get(due_primary)["hold"], power.HOLD)
        self.assertEqual(h.store.get(due_extra)["hold"], power.HOLD)
        self.assertIsNone(h.store.get(after_wake)["hold"])
        self.assertEqual(len(notices), 1)
        self.assertEqual(notices[0][0], "after_sleep")
        self.assertEqual(notices[0][1]["count"], 2)
        self.assertIsNone(extra_engine._usage_cache)
        self.assertEqual(extra_engine._loaded_cache, {})

    def test_what_a_person_let_go_after_the_wake_is_not_held(self):
        h = self.h
        h.engine.apply_policy(values(ask_after_sleep_minutes="m30"))
        since = h.now
        woke = since + 3600.0
        key = _seed_usage(h.store, T1, TURN_A, since + 1800.0, since - 60.0)
        self.assertTrue(h.store.request_retry_now(key, woke + 10.0)[0])          # pressed ten seconds after the wake
        h.now = woke + 20.0
        self.assertEqual(h.engine.after_sleep(since, 3600.0, woke), 0)
        self.assertIsNone(h.store.get(key)["hold"])

    def test_extra_homes_tick_calls_before_each_home(self):
        order = []
        extra = ExtraHomes(SimpleNamespace(_record_failure=lambda *_: None))
        extra.runs = {
            "a" * 64: SimpleNamespace(backend=SimpleNamespace(), engine=SimpleNamespace(tick=lambda: order.append("a"))),
            "b" * 64: SimpleNamespace(backend=SimpleNamespace(), engine=SimpleNamespace(tick=lambda: order.append("b"))),
        }
        extra.tick(before=lambda: order.append("before"))
        self.assertEqual(order, ["before", "a", "before", "b"])

    def test_win_power_counts_returns_monotonic_pair(self):
        if os.name != "nt":
            self.skipTest("Windows only")
        found = win_power.counts()
        self.assertIsNotNone(found)
        elapsed, awake = found
        # The two clocks are read one after the other, so the second may be a moment ahead on a PC that never slept.
        self.assertGreater(elapsed, awake - 1.0)
        self.assertGreaterEqual(awake, 0.0)


class LongPathTests(unittest.TestCase):
    def test_long_path_settings_store_history_and_win_open(self):
        if os.name != "nt":
            self.skipTest("Windows only")
        base = Path(tempfile.mkdtemp(prefix="lp_"))

        def cleanup():
            def rm(root):
                ext = "\\\\?\\" + os.path.abspath(os.fspath(root))
                shutil.rmtree(ext, ignore_errors=True)
            rm(base)

        self.addCleanup(cleanup)
        nested = base
        for index in range(6):
            nested = nested / ("segment_%02d_" % index + "x" * 35)
        self.assertGreater(len(os.fspath(nested)), 260)
        ext_nested = "\\\\?\\" + os.path.abspath(os.fspath(nested))
        os.makedirs(ext_nested, exist_ok=True)
        cfg = nested / "settings.json"
        saved = settings.save(cfg, dict(settings.defaults(), reduce_motion=True))
        self.assertTrue(saved["reduce_motion"])
        self.assertTrue(settings.read(cfg)["reduce_motion"])
        store = Store(nested / "state")
        try:
            self.assertEqual(store.settings()["enabled"], False)
            store.set_enabled(True, 1_790_000_000.0)
            self.assertEqual(store.settings()["enabled"], True)
        finally:
            store.close()
        db_file = nested / "conversation_summaries.db"
        con = sqlite3.connect("\\\\?\\" + os.path.abspath(os.fspath(db_file)))
        try:
            con.execute(
                "CREATE TABLE conversation_summaries (conversation_id TEXT, parent_conversation_id TEXT, "
                "nesting_depth INTEGER, status TEXT, step_count INTEGER, last_user_input_step_index INTEGER, "
                "not_fully_idle INTEGER, killed INTEGER)"
            )
            con.execute(
                "INSERT INTO conversation_summaries VALUES (?,?,?,?,?,?,?,?)",
                (T1, "", 0, "IDLE", 2, 0, 0, 0),
            )
            con.commit()
        finally:
            con.close()
        rows = history.list_conversations(nested)
        self.assertEqual([r["conversation_id"] for r in rows], [T1])
        self.assertIsNotNone(folderid.identity(nested))
        self.assertIsNotNone(acl.allowed_entries(nested))


class SettingsConcurrencyTests(unittest.TestCase):
    def test_concurrent_updates_preserve_both_changes(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "settings.json"
            settings.save(path, settings.defaults())
            real_replace = os.replace
            second_done = threading.Event()
            second_error = []
            interleaved = [False]

            def slow_replace(src, dst):
                if not interleaved[0] and str(dst).endswith("settings.json"):
                    interleaved[0] = True
                    started = threading.Event()

                    def other():
                        try:
                            started.set()
                            settings.update(path, {"observe_only": True})
                        except Exception as exc:
                            second_error.append(exc)
                        finally:
                            second_done.set()

                    thread = threading.Thread(target=other)
                    thread.start()
                    started.wait(2.0)
                    time.sleep(0.08)
                real_replace(src, dst)

            with patch("os.replace", side_effect=slow_replace):
                settings.update(path, {"reduce_motion": True})
            self.assertTrue(second_done.wait(5.0))
            self.assertEqual(second_error, [])
            loaded = settings.read(path)
            self.assertTrue(loaded["reduce_motion"])
            self.assertTrue(loaded["observe_only"])

    def test_held_lock_refuses_save_with_error(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "settings.json"
            settings.save(path, settings.defaults())
            began, over = threading.Event(), threading.Event()

            def other():
                with savelock.held(path):
                    began.set()
                    over.wait(5.0)
            thread = threading.Thread(target=other)
            thread.start()
            self.addCleanup(thread.join)
            self.addCleanup(over.set)
            self.assertTrue(began.wait(5.0))
            with patch.object(savelock, "WAIT", 0.05):
                with self.assertRaises(settings.SettingsError):
                    settings.update(path, {"reduce_motion": True})
                # The watcher writes what the file says all the same: its next look writes it again.
                self.assertEqual(settings.observed(path, dict, {}, lambda on: on), settings.read(path)["observe_only"])
            over.set()
            thread.join()
            self.assertTrue(settings.update(path, {"reduce_motion": True})["reduce_motion"])
            self.assertFalse(Path(str(path) + ".lock").exists())

    def test_read_only_lock_file_still_saves(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "settings.json"
            settings.save(path, settings.defaults())
            lock = Path(os.fspath(path) + ".lock")
            lock.write_text("", encoding="ascii")
            os.chmod(lock, stat.S_IREAD)
            saved = settings.update(path, {"reduce_motion": True})
            self.assertTrue(saved["reduce_motion"])

    def test_observe_only_held_until_state_matches(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = Paths(Path(directory))
            Store(paths.state_dir).close()
            ctl = control.Control(paths)
            ctl.update_settings({"observe_only": True})
            lock_held_at_state_write = []
            original = ctl._observe_only

            def spy(values):
                def look():
                    with savelock.held(paths.settings_file, wait=0.05) as had:
                        lock_held_at_state_write.append(not had)
                thread = threading.Thread(target=look)
                thread.start()
                thread.join()
                return original(values)

            ctl._observe_only = spy
            ctl.update_settings({"observe_only": False})
            self.assertEqual(lock_held_at_state_write, [True])
            with Store(paths.state_dir) as store:
                self.assertFalse(store.settings()["observe_only"])


class QuietTests(unittest.TestCase):
    def test_both_occurrences_of_quiet_quarter(self):
        change = datetime(2026, 11, 1, 2, tzinfo=timezone.utc).timestamp()

        def localtime(at):
            return time.gmtime(at - (3600 if at >= change else 0))

        def mktime(fields):
            at = (datetime(fields[0], fields[1], 1, *fields[3:6], tzinfo=timezone.utc)
                  + timedelta(days=fields[2] - 1)).timestamp()
            return at + (3600 if at >= change - 3600 else 0)

        cfg = values(quiet_hours_start="01:15", quiet_hours_end="01:45")
        for offset, expected in ((-1800, change - 900), (-900, None), (0, None),
                                 (900.5, change + 2700), (2700, None)):
            with self.subTest(offset=offset):
                self.assertEqual(quiet.quiet_until(change + offset, cfg, localtime=localtime, mktime=mktime),
                                 expected)

    def test_whatever_clock_reads_inside_is_quiet_across_both_changes(self):
        fall = datetime(2026, 11, 1, 1, 0, tzinfo=timezone.utc).timestamp()
        spring = datetime(2027, 3, 14, 2, 0, tzinfo=timezone.utc).timestamp()

        def fallback_clock(later):
            def localtime(at):
                return time.gmtime(at if at < fall else at - 3600)

            def mktime(fields):
                at = (datetime(fields[0], fields[1], 1, *fields[3:6], tzinfo=timezone.utc)
                      + timedelta(days=fields[2] - 1)).timestamp()
                if fall - 3600 <= at < fall:
                    return at + (3600 if later else 0)
                return at if at < fall else at + 3600

            return localtime, mktime

        def spring_clock(back):
            def localtime(at):
                return time.gmtime(at if at < spring else at + 3600)

            def mktime(fields):
                at = (datetime(fields[0], fields[1], 1, *fields[3:6], tzinfo=timezone.utc)
                      + timedelta(days=fields[2] - 1)).timestamp()
                if spring <= at < spring + 3600:
                    return at - (3600 if back else 0)
                return at if at < spring else at - 3600

            return localtime, mktime

        clocks = [
            ("first", fall, fallback_clock(False)),
            ("second", fall, fallback_clock(True)),
            ("on", spring, spring_clock(False)),
            ("back", spring, spring_clock(True)),
        ]
        windows = [("01:15", "01:45"), ("22:00", "01:30"), ("01:30", "03:00"), ("01:40", "01:20"),
                   ("02:30", "08:00"), ("23:00", "02:30"), ("02:15", "02:45"), ("22:00", "07:00")]
        for start, end in windows:
            cfg = values(quiet_hours_start=start, quiet_hours_end=end)
            fm = int(start[:2]) * 60 + int(start[3:])
            to = int(end[:2]) * 60 + int(end[3:])
            for name, at, (lt, mt) in clocks:
                for step in range(-240, 241, 5):
                    now = at + step * 60.0
                    wall = lt(now)
                    read = wall.tm_hour * 60 + wall.tm_min
                    inside = (fm <= read < to) if fm < to else (fm <= read or read < to)
                    said = quiet.quiet_until(now, cfg, localtime=lt, mktime=mt)
                    if inside:
                        self.assertIsNotNone(said, f"{start}-{end} {name} step={step}")
                    if abs(step) > 180:
                        self.assertEqual(said is not None, inside, f"{start}-{end} {name} step={step}")
                    if said is not None:
                        self.assertGreater(said, now, f"{start}-{end} {name} step={step}")
                        then = lt(said)
                        left_out = at == spring and 120 <= to < 180
                        off = abs(then.tm_hour * 60 + then.tm_min - to)
                        self.assertTrue(off == 0 or (left_out and off <= 60),
                                        f"{start}-{end} {name} step={step} ended={then}")


class OutcomeTests(EngineCase):
    def engine(self):
        engine = OutcomeMixin()
        engine.options = {"usage_after_reset_seconds": 86400, "usage_never_available_seconds": 604800,
                          "conservative_poll_seconds": 900, "reset_grace_seconds": 30}
        engine.policy_values = settings.defaults()
        engine._more_quiet = ()
        engine.transition = Mock()
        engine._unread_wait = lambda _, poll: poll
        engine.quiet_until = lambda at: None
        return engine

    def test_later_live_reset_is_saved_from_reset_windows_and_buckets(self):
        for payload in (
            {"available": False, "reset_at": 2000},
            {"available": False, "reset_at": None, "windows": [{"used_percent": 100, "reset_at": 2000}]},
            {"available": False, "reset_at": None,
             "buckets": [{"disabled": False, "remaining": 0.0, "reset_at": 2000}]},
        ):
            with self.subTest(payload=payload):
                engine = self.engine()
                row = {"category": failures.USAGE_LIMIT, "reset_at": 1000, "usage_probe_at": None}
                engine._usage_wait(row, payload, 1000 + 86400)
                self.assertEqual(engine.transition.call_args.args[1], "waiting_for_usage")
                self.assertEqual(engine.transition.call_args.kwargs.get("reset_at"), 2000)

    def test_quiet_time_does_not_spend_day_after_reset(self):
        engine = self.engine()
        engine.policy_values = values(quiet_hours_start="22:00", quiet_hours_end="07:00")
        engine.quiet_until = lambda at: 5000 if 1000 <= at < 5000 else None
        row = {"category": failures.USAGE_LIMIT, "reset_at": 1000, "usage_probe_at": None}
        engine._usage_wait(row, {"available": False, "reset_at": None}, 1000 + 86400)
        self.assertEqual(engine.transition.call_args.args[1], "waiting_for_usage")
        engine.transition.reset_mock()
        engine._usage_wait(row, {"available": False, "reset_at": None}, 5000 + 86400)
        self.assertEqual(engine.transition.call_args.args[1], "terminal_failure")
        self.assertEqual(engine.transition.call_args.args[2], "usage_not_restored_after_reset")

    def test_later_reset_kept_on_usage_recheck_failed(self):
        h = self.h
        h.home.fail_usage(T1, reset=h.now + 60.0)
        h.backend.loaded_map[T1] = "loaded"
        h.enable()
        h.tick()
        h.now += 120.0
        calls = [0]

        def usage():
            calls[0] += 1
            if calls[0] == 1:
                return {"available": True, "reset_at": None}
            return {"available": False, "reset_at": h.now + 7200.0}

        h.backend.usage = usage
        h.engine._usage_cache = None
        h.engine.usage = usage
        h.tick()
        row = h.record(T1)
        self.assertEqual(row["last_error"], "usage_recheck_failed")
        self.assertEqual(row["reset_at"], h.now + 7200.0)


class QuietLaunchGuardTests(EngineCase):
    def test_quiet_hours_starting_before_launch_refuses_send(self):
        h = self.h
        h.home.fail_usage(T1, reset=h.now + 60.0)
        h.backend.loaded_map[T1] = "loaded"
        h.enable()
        h.tick()
        h.now += 120.0
        in_quiet = [False]
        h.engine.quiet_until = lambda at: (at + 3600.0) if in_quiet[0] else None
        saw_permitted = []

        def send(thread, words, *, launch_guard=None, **_):
            # Quiet hours begin right after the claim and before launch enters its guard.
            in_quiet[0] = True
            with launch_guard as permitted:
                saw_permitted.append(permitted)
                if not permitted:
                    return {"outcome": "not_started", "error_code": "queue_consent_refused"}
                return {"outcome": "accepted", "queue_id": "q1"}

        h.backend.send = send
        h.tick()
        self.assertEqual(saw_permitted, [False])
        self.assertEqual(h.record(T1)["state"], "waiting_poll")
        self.assertIsNone(h.record(T1)["submitted_at"])

    def test_worker_pool_launch_guard_refuses_once_quiet_hours_start(self):
        h = self.h
        key = _seed_usage(h.store, T1, TURN_A, h.now - 120.0, h.now - 200.0)
        h.enable()
        self.assertTrue(h.store.reserve(key, h.now))
        in_quiet = [True]
        h.engine.quiet_until = lambda at: (at + 3600.0) if in_quiet[0] else None
        results = []

        def call(thread, words, *, launch_guard=None, **_):
            with launch_guard as permitted:
                return {"outcome": "accepted" if permitted else "not_started",
                        "error_code": None if permitted else "queue_consent_refused"}

        with LaunchPool(2, lambda: Store(h.store.state_dir, check=False),
                        lambda ctx, resp: results.append(resp),
                        guard=h.engine._guarded_launch) as pool:
            slot = pool.take()
            slot.launch(call, T1, "go", key, {}, settle=key)
        self.assertEqual(results[0]["outcome"], "not_started")
        self.assertEqual(results[0]["error_code"], "queue_consent_refused")


class AuthAndRetryAfterTests(unittest.TestCase):
    def test_http_refusal_beats_capacity_reason(self):
        for code in (401, 403, 7, 16):
            with self.subTest(code=code):
                result = _classify(_step(code=code, reason="MODEL_CAPACITY_EXHAUSTED"))
                self.assertFalse(result["recoverable"])

    def test_structured_connection_refusal_is_terminal(self):
        for tag in ("httpConnectionFailed", "upstreamConnectFailed", "responseStreamDisconnected",
                    "serverOverloaded", "rateLimitExceeded"):
            for status in (401, 403):
                with self.subTest(tag=tag, status=status):
                    self.assertEqual(failures.classify({tag: {"httpStatusCode": status}}), "terminal_auth")


class FailedLaunchPacingTests(EngineCase):
    def test_paced_says_continuation_went_only_when_it_did(self):
        went = {"submitted_at": 1000.0, "last_claim_at": 1000.0}
        stayed = {"submitted_at": None, "last_claim_at": 2000.0}
        later = {"submitted_at": 3000.0, "last_claim_at": 3000.0}
        cooldown, cap = "thread_submission_cooldown", "daily_submission_cap"
        cases = (
            ([went], 500.0, 1, cooldown, cooldown),
            ([went], 1000.0, 1, cooldown, "not_due"),
            ([stayed], 500.0, 1, cooldown, "not_due"),
            ([went, stayed], 500.0, 1, cooldown, cooldown),
            ([went, stayed], 1500.0, 1, cooldown, "not_due"),
            ([went, later], 0.0, 2, cap, cap),
            ([stayed, later], 0.0, 2, cap, "not_due"),
            ([went, later], 0.0, 3, cap, "not_due"),
            ([went, stayed, later], 0.0, 2, cap, cap),
        )
        for rows, since, said, reason, expected in cases:
            with self.subTest(rows=rows, since=since, said=said, reason=reason):
                self.assertEqual(machine.paced(rows, since, said, reason), expected)
        self.assertFalse(machine.waited_aside({"attempt_budget": (machine.WAIT, "not_due")}))

    def test_failed_launch_pending_gate_says_not_due(self):
        h = self.h
        h.home.fail_transient(T1)
        h.backend.loaded_map[T1] = "loaded"
        h.enable()
        h.backend.send = lambda *a, **kw: {"outcome": "not_started", "error_code": "queue_process_not_started"}
        h.tick()
        h.now += 10.0
        h.tick()
        # Next retry delay is 5s/15s, well inside the 900s thread cooldown: after delay passes, cooldown hits.
        h.now += 60.0
        h.tick()
        row = h.record(T1)
        gate = machine.decode_gates(row["gate_eval"])["attempt_budget"]
        self.assertEqual(gate, (machine.WAIT, "not_due"))


class JournalFreshnessProtocolLogTests(unittest.TestCase):
    def test_the_journal_keeps_to_its_two_bounds_while_nothing_new_is_written(self):
        with tempfile.TemporaryDirectory() as directory:
            with Store(Path(directory)) as store:
                start = 1_700_000_000.0

                def beat(now):
                    store.heartbeat(now, pid=123, session_id="sample", started_at=start, ok=True, engine_state="verified",
                                    code_version="0.1.0")
                with store._transaction() as connection:
                    for offset in range(5100):
                        connection.execute("INSERT INTO events (at, code, flags) VALUES (?, 'paused', 0)", (start + offset,))
                beat(start + 6000.0)
                with store._read() as connection:
                    self.assertEqual(connection.execute("SELECT count(*) FROM events").fetchone()[0], 5000)
                beat(start + 92.0 * 86400.0)
                self.assertEqual(store.events(), [])

    def test_plat4_install_protocol_restores_missing_or_wrong_marker(self):
        command = 'example.exe "%1"'
        for name in ("", "URL Protocol"):
            for wrong in (None, (1, _FakeWinreg.REG_DWORD)):
                with self.subTest(name=name, wrong=wrong):
                    reg = _FakeWinreg()
                    with patch.object(startup, "_winreg", return_value=reg):
                        self.assertTrue(startup.install_protocol(command))
                        self.assertFalse(startup.install_protocol(command))
                        del reg.keys[startup.PROTOCOL_KEY][name]
                        if wrong is not None:
                            reg.keys[startup.PROTOCOL_KEY][name] = wrong
                        self.assertTrue(startup.install_protocol(command))
                        self.assertEqual(reg.keys[startup.PROTOCOL_KEY][""],
                                         ("URL:Antigravity Auto Resume", _FakeWinreg.REG_SZ))
                        self.assertEqual(reg.keys[startup.PROTOCOL_KEY]["URL Protocol"],
                                         ("", _FakeWinreg.REG_SZ))
                        self.assertFalse(startup.install_protocol(command))

    def test_core3_core4_lag_eviction_keeps_active_lags_and_bounds_history(self):
        engine = FreshnessMixin()
        engine._stale_since, engine._stale_seen = {}, {}
        engine._stale_cleared_at = float("-inf")
        now = [1000.0]
        engine.clock = lambda: now[0]
        # Keep one active lag on "active", then cycle 600 other threads through stale -> fresh.
        engine.source = SimpleNamespace(projection=lambda _: {"fresh": False})
        engine._projection_now("active")
        for number in range(600):
            now[0] += 1.0
            engine.source.projection = lambda _: {"fresh": False}
            engine._projection_now(str(number))
            engine.source.projection = lambda _: {"fresh": True}
            engine._projection_now(str(number))
        self.assertLessEqual(len(engine._stale_seen), 512)
        self.assertIn("active", engine._stale_since)
        self.assertFalse(engine.fresh_throughout("0", 900.0))

    def test_core5_for_open_tracking_pruned_when_records_leave_watched(self):
        with tempfile.TemporaryDirectory() as directory:
            with Store(Path(directory)) as store:
                engine = Engine(store, SimpleNamespace(), SimpleNamespace(), clock=lambda: 1000.0)
                engine._loaded_since = {"dead": 900.0}
                engine._for_open_seen = {"dead": 950.0}
                engine.watch()
                self.assertEqual(engine._loaded_since, {})
                self.assertEqual(engine._for_open_seen, {})

    def test_blocked_rollover_loses_at_most_oldest_backup_for_every_slot(self):
        for held in range(0, logbook.BACKUP_COUNT + 1):
            with self.subTest(held=held):
                with tempfile.TemporaryDirectory() as directory:
                    file = Path(directory) / "test.log"
                    logger = logbook.setup_logging(file)
                    handler = logger.handlers[0]
                    try:
                        for index in range(1, logbook.BACKUP_COUNT + 1):
                            Path(str(file) + "." + str(index)).write_text(str(index), encoding="utf-8")
                        handler.maxBytes = 1
                        real_rename = os.rename
                        suffix = ("." + str(held)) if held else "test.log"

                        def rename(source, target):
                            if str(source).endswith(suffix):
                                raise PermissionError("held")
                            real_rename(source, target)

                        with patch("os.rename", side_effect=rename):
                            logger.info("one")
                            logger.info("two")
                        contents = {entry.read_text(encoding="utf-8") for entry in file.parent.glob("test.log.*")}
                        self.assertTrue({"1", "2", "3", "4"} <= contents)
                        self.assertIn("two", file.read_text(encoding="utf-8"))
                    finally:
                        logger.removeHandler(handler)
                        handler.close()


class UsageRequestTests(CheckCase):
    def test_busy_journal_does_not_erase_request(self):
        key = self.waiting()
        self.assertTrue(self.h.store.ask_usage_check(key, self.h.now))
        with patch.object(self.h.store, "_transaction", side_effect=RuntimeError("busy")):
            with self.assertRaises(RuntimeError):
                self.h.store.usage_not_checked(key, self.h.now, "busy")
        self.assertIn(key, self.h.store.usage_checks_asked(self.h.now))

    def test_busy_usage_checked_does_not_sweep_as_held_and_serves_next_tick(self):
        key = self.waiting()
        self.assertTrue(self.h.store.ask_usage_check(key, self.h.now))
        self.h.backend.usage = lambda: {"available": True, "reset_at": None}
        with patch.object(self.h.store, "usage_checked", side_effect=RuntimeError("busy")):
            self.h.tick()
        self.assertIn(key, self.h.store.usage_checks_asked(self.h.now))
        self.assertEqual(self.h.store.usage_checks_shown(self.h.now - 10), {})
        self.h.tick()
        self.assertNotIn(key, self.h.store.usage_checks_asked(self.h.now))
        shown = self.h.store.usage_checks_shown(self.h.now - 10)
        self.assertEqual(shown[key]["read"], "available")

    def test_newer_request_written_during_read_is_not_erased(self):
        key = self.waiting()
        first = self.h.now
        self.assertTrue(self.h.store.ask_usage_check(key, first))
        self.assertTrue(self.h.store.ask_usage_check(key, first + 5.0))
        self.h.store.usage_check_taken(key, first)
        self.assertEqual(self.h.store.usage_checks_asked(first + 5.0).get(key), first + 5.0)

    def test_an_answered_request_whose_file_will_not_go_is_not_read_for_again(self):
        key, reads = self.waiting(), []
        self.assertTrue(self.h.store.ask_usage_check(key, self.h.now))

        def usage():
            reads.append(1)
            return {"available": False, "reset_at": self.h.now + 9000.0}
        self.h.backend.usage = usage
        asked_by = self.h.store.usage_check_asked_by(key)
        with patch.object(self.h.store, "usage_check_taken", lambda *a, **k: asked_by):
            self.h.tick()
            self.h.now += 40.0                      # past the thirty seconds a reading is used for
            self.h.tick()
        self.assertEqual(len(reads), 1)
        self.assertIn(key, self.h.store.usage_checks_asked(self.h.now))


class ExtendedPathTests(unittest.TestCase):
    def test_only_a_long_whole_path_changes(self):
        long = "x" * 240
        for path, same in (("C:" + "\\" + "short", True), ("C:" + "\\" + long, False), (long, True), ("a" + "\\" + long, True),
                           ("C:" + "\\" + ".." + "\\" + long, True)):
            with self.subTest(path[:12]):
                self.assertEqual(extended(path) == path, same)
        self.assertEqual(extended("C:/" + long + "//y"), "\\\\?\\C:\\" + long + "\\y")
        self.assertEqual(extended("\\\\server\\share\\" + long), "\\\\?\\UNC\\server\\share\\" + long)
        self.assertEqual(extended(extended("C:/" + long)), extended("C:/" + long))
