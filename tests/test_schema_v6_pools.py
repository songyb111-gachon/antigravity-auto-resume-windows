"""State schema 6 and engine quota-pool isolation for Antigravity 2.0 (Gemini vs Claude/GPT)."""
from __future__ import annotations

from contextlib import closing
from pathlib import Path
import sqlite3
import sys
import tempfile
import unittest

_HERE = str(Path(__file__).resolve().parent)
for entry in (str(Path(_HERE).parent / "src"), _HERE):
    if entry not in sys.path:
        sys.path.insert(0, entry)

from antigravity_auto_resume import machine  # noqa: E402
from antigravity_auto_resume.domain import ids, pools  # noqa: E402
from antigravity_auto_resume.store import (LegacyStore, SCHEMA_VERSION, Store, StoreError,  # noqa: E402
                                         downgrade_state)
from antigravity_auto_resume.store.schema import READABLE_FROM  # noqa: E402
from codexsim import BASE, RESET  # noqa: E402
from test_engine import EngineCase, T1, T2, TURN_A, TURN_B  # noqa: E402

PAST_RESET = RESET - BASE + 600.0
THREAD = "0a1b2c3d-0001-7000-8000-000000000011"
TURN_1 = "0a1b2c3d-0002-7000-8000-000000000021"
TURN_2 = "0a1b2c3d-0002-7000-8000-000000000022"


def detection(key: str, turn: str = TURN_1, ordinal: int = 2) -> dict:
    return {
        "thread_id": THREAD,
        "turn_id": turn,
        "completed_at": 110.0,
        "started_at": 105.0,
        "ordinal": ordinal,
        "interruption_id": key,
        "reset_at": None,
        "limit_type": "quota_limit",
        "uncertain": False,
        "category": "usage_limit",
    }


def key_of(turn: str = TURN_1, ordinal: int = 2) -> str:
    return ids.interruption_id(THREAD, turn, 110.0, ordinal)


def multi_pool_usage(*, gemini_available, claude_available, ai_credits_safe=True,
                     gemini_reset=None, claude_reset=None, top_available=True) -> dict:
    return {
        "available": top_available,
        "ai_credits_safe": ai_credits_safe,
        "pools": {
            pools.POOL_GEMINI: {
                "available": gemini_available,
                "reset_at": gemini_reset,
                "reason": "quota_exhausted" if gemini_available is False else "ready",
            },
            pools.POOL_CLAUDE_GPT: {
                "available": claude_available,
                "reset_at": claude_reset,
                "reason": "quota_exhausted" if claude_available is False else "ready",
            },
        },
    }


class PoolUsageHelperTests(unittest.TestCase):
    """Pure domain/pools.py projection preserves legacy records and isolates pools."""

    def test_legacy_record_without_pools_passes_snapshot_through(self):
        legacy = {"available": False, "reset_at": BASE + 7200}
        self.assertIs(pools.pool_usage(legacy, ""), legacy)
        self.assertIs(pools.pool_usage(legacy, None), legacy)

    def test_pool_usage_projects_only_blocked_pool_and_fails_closed(self):
        snap = multi_pool_usage(
            gemini_available=False,
            claude_available=True,
            gemini_reset=BASE + 9000,
            claude_reset=BASE + 3000,
            top_available=True,
        )
        gem = pools.pool_usage(snap, pools.POOL_GEMINI)
        self.assertIs(gem["available"], False)
        self.assertEqual(gem["reset_at"], BASE + 9000)

        claude = pools.pool_usage(snap, pools.POOL_CLAUDE_GPT)
        self.assertIs(claude["available"], True)
        self.assertEqual(claude["reset_at"], BASE + 3000)

        unknown = pools.pool_usage(snap, pools.POOL_UNKNOWN)
        self.assertIsNone(unknown["available"])
        self.assertIsNone(unknown["reset_at"])

        unsafe = multi_pool_usage(gemini_available=True, claude_available=True, ai_credits_safe=False)
        self.assertIsNone(pools.pool_usage(unsafe, pools.POOL_GEMINI)["available"])
        self.assertIsNone(pools.pool_usage(None, pools.POOL_GEMINI)["available"])


class Schema6StorageTests(unittest.TestCase):
    """Schema 6 persists conversation_pool and blocked_pool, migrates from 5, and downgrades."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name) / "state"

    def test_fresh_schema_6_stores_valid_pools_and_rejects_invalid_or_mutation(self):
        self.assertEqual((SCHEMA_VERSION, READABLE_FROM), (6, 5))
        k1, k2 = key_of(TURN_1, 2), key_of(TURN_2, 3)
        with Store(self.root) as store:
            self.assertEqual((store.schema_version(), store.readable_from()), (6, 5))
            self.assertTrue(store.register(detection(k1, TURN_1, 2), 120.0))
            self.assertTrue(store.register(
                detection(k2, TURN_2, 3), 120.0,
                conversation_pool=pools.POOL_GEMINI, blocked_pool=pools.POOL_CLAUDE_GPT,
            ))
            self.assertEqual((store.get(k1)["conversation_pool"], store.get(k1)["blocked_pool"]), ("", ""))
            self.assertEqual(
                (store.get(k2)["conversation_pool"], store.get(k2)["blocked_pool"]),
                (pools.POOL_GEMINI, pools.POOL_CLAUDE_GPT),
            )
            with self.assertRaises(StoreError):
                store.register(detection(key_of(ordinal=9), TURN_1, 9), 120.0, blocked_pool="invalid")
            with self.assertRaises(StoreError):
                store.update(k2, blocked_pool=pools.POOL_GEMINI)

        with closing(sqlite3.connect(self.root / "state.sqlite")) as db:
            with self.assertRaises(sqlite3.IntegrityError):
                db.execute("UPDATE interruptions SET blocked_pool='bogus'")
            with self.assertRaises(sqlite3.IntegrityError):
                db.execute("UPDATE interruptions SET conversation_pool='bogus'")

    def test_migration_from_schema_5_and_downgrades_to_5_4_3_2(self):
        k1 = key_of(TURN_1, 2)
        with Store(self.root) as store:
            store.set_enabled(True, 100.0)
            store.register(
                detection(k1), 120.0,
                conversation_pool=pools.POOL_GEMINI, blocked_pool=pools.POOL_GEMINI,
            )

        res5 = downgrade_state(self.root, 5)
        self.assertTrue(res5["changed"])
        with closing(sqlite3.connect(self.root / "state.sqlite")) as db:
            self.assertEqual(db.execute("PRAGMA user_version").fetchone()[0], 5)
            cols = {row[1] for row in db.execute("PRAGMA table_info(interruptions)")}
            self.assertNotIn("conversation_pool", cols)
            self.assertNotIn("blocked_pool", cols)
        with LegacyStore(self.root) as legacy:
            self.assertEqual(legacy.version, 5)

        with Store(self.root, migrate=True, check=True) as store:
            self.assertEqual((store.migrated_from, store.schema_version()), (5, 6))
            self.assertEqual([e["code"] for e in store.events()].count("migrated"), 1)
            row = store.get(k1)
            self.assertEqual((row["conversation_pool"], row["blocked_pool"]), ("", ""))
        self.assertEqual(len(list(self.root.glob("state.v5-backup-*.sqlite"))), 1)

        for target in (4, 3, 2):
            folder = self.root.parent / f"down-{target}"
            with Store(folder) as store:
                store.set_enabled(True, 100.0)
                store.register(
                    detection(k1), 120.0,
                    conversation_pool=pools.POOL_CLAUDE_GPT, blocked_pool=pools.POOL_CLAUDE_GPT,
                )
            down = downgrade_state(folder, target)
            self.assertTrue(down["changed"])
            with closing(sqlite3.connect(folder / "state.sqlite")) as db:
                self.assertEqual(db.execute("PRAGMA user_version").fetchone()[0], target)


class EnginePoolIsolationTests(EngineCase):
    """Engine dispatch, Retry-now usage checks, and reset waits honor Antigravity pool isolation."""

    def _register_waiting(self, thread: str, turn: str, blocked_pool: str, *,
                          conversation_pool: str | None = None) -> str:
        self.h.home.fail_usage(thread, turn)
        self.h.backend.loaded_map[thread] = "loaded"
        self.h.tick()
        key = self.h.record(thread)["interruption_id"]
        conv_pool = conversation_pool or blocked_pool
        with closing(sqlite3.connect(self.h.store.path)) as db:
            db.execute(
                "UPDATE interruptions SET conversation_pool=?, blocked_pool=? WHERE interruption_id=?",
                (conv_pool, blocked_pool, key),
            )
            db.commit()
        return key

    def test_gemini_recovery_stays_blocked_while_only_claude_gpt_is_available(self):
        self._register_waiting(T1, TURN_A, pools.POOL_GEMINI)
        claude_only_reset = self.h.now + PAST_RESET + 5000.0
        other_pool_reset = self.h.now + PAST_RESET + 60.0
        self.h.backend.usage = lambda: multi_pool_usage(
            gemini_available=False,
            claude_available=True,
            gemini_reset=claude_only_reset,
            claude_reset=other_pool_reset,
            top_available=True,
        )
        self.h.tick(advance=PAST_RESET)
        rec = self.h.record(T1)
        self.assertEqual((rec["state"], rec["last_error"]), ("waiting_for_usage", "usage_unavailable"))
        # Wait must follow gemini_reset, never claude_reset.
        expected_due = claude_only_reset + self.h.options["reset_grace_seconds"]
        self.assertAlmostEqual(rec["next_retry_at"], expected_due, delta=1.0)
        self.assertEqual([t for t, _ in self.h.backend.send_calls], [])

        # Once Gemini itself is available with ai_credits_safe=True, it dispatches.
        self.h.backend.usage = lambda: multi_pool_usage(
            gemini_available=True,
            claude_available=False,
            ai_credits_safe=True,
        )
        self.h.tick(advance=6000.0)
        rec = self.h.record(T1)
        self.assertEqual(rec["state"], "queued")
        self.assertEqual([t for t, _ in self.h.backend.send_calls], [T1])

    def test_claude_gpt_recovery_stays_blocked_while_only_gemini_is_available(self):
        self._register_waiting(T2, TURN_B, pools.POOL_CLAUDE_GPT)
        claude_reset = self.h.now + PAST_RESET + 3600.0
        self.h.backend.usage = lambda: multi_pool_usage(
            gemini_available=True,
            claude_available=False,
            gemini_reset=None,
            claude_reset=claude_reset,
        )
        self.h.tick(advance=PAST_RESET)
        rec = self.h.record(T2)
        self.assertEqual((rec["state"], rec["last_error"]), ("waiting_for_usage", "usage_unavailable"))
        self.assertEqual([t for t, _ in self.h.backend.send_calls], [])

        self.h.backend.usage = lambda: multi_pool_usage(
            gemini_available=False,
            claude_available=True,
            ai_credits_safe=True,
        )
        self.h.tick(advance=4000.0)
        rec = self.h.record(T2)
        self.assertEqual(rec["state"], "queued")
        self.assertEqual([t for t, _ in self.h.backend.send_calls], [T2])

    def test_unknown_pool_or_unsafe_ai_credits_fails_closed_as_unknown(self):
        self._register_waiting(T1, TURN_A, pools.POOL_UNKNOWN)
        self._register_waiting(T2, TURN_B, pools.POOL_GEMINI)

        self.h.backend.usage = lambda: multi_pool_usage(
            gemini_available=True,
            claude_available=True,
            ai_credits_safe=False,
        )
        self.h.tick(advance=PAST_RESET)
        for thread in (T1, T2):
            rec = self.h.record(thread)
            self.assertEqual((rec["state"], rec["last_error"]), ("waiting_for_usage", "usage_unknown"))
            self.assertEqual(rec["usage_unavailable_seconds"], 0.0)
            self.assertEqual(self.h.home.queued(thread), [])

    def test_asked_usage_retry_now_and_dispatch_recheck_enforce_pool_isolation(self):
        key = self._register_waiting(T1, TURN_A, pools.POOL_GEMINI)
        # Retry now while reset is still ahead: only Claude/GPT is available -> must report unavailable, not lift reset.
        self.h.backend.usage = lambda: multi_pool_usage(gemini_available=False, claude_available=True)
        self.h.store.ask_usage_check(key, self.h.now)
        self.h.tick(advance=5.0)
        rec = self.h.record(T1)
        self.assertEqual(rec["state"], "waiting_reset")
        self.assertGreater(rec["reset_at"], self.h.now)
        shown = self.h.store.usage_checks_shown(self.h.now - 1.0)[key]
        self.assertEqual(shown["read"], "still_limited")
        self.assertFalse(shown["lifted"])

        # Now prove dispatch() re-check catches a pool becoming unavailable between _attempt() and dispatch().
        reads = iter([
            multi_pool_usage(gemini_available=True, claude_available=False),
            multi_pool_usage(gemini_available=False, claude_available=True),
        ])
        self.h.backend.usage = lambda: next(reads)

        orig_attempt = self.h.engine._attempt

        def expire_cache_then_dispatch():
            # Force dispatch() to perform a fresh usage read past the 30s cache.
            orig = self.h.engine.dispatch

            def wrapped(*args, **kwargs):
                self.h.engine._usage_cache = None
                return orig(*args, **kwargs)

            self.h.engine.dispatch = wrapped
            try:
                orig_attempt(self.h.record(T1))
            finally:
                self.h.engine.dispatch = orig

        self.h.now += PAST_RESET
        self.h.engine._usage_cache = None
        expire_cache_then_dispatch()
        rec = self.h.record(T1)
        self.assertEqual((rec["state"], rec["last_error"]), ("waiting_for_usage", "usage_recheck_failed"))
        self.assertEqual(self.h.home.queued(T1), [])


if __name__ == "__main__":
    unittest.main()
