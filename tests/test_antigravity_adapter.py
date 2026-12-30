"""Tests for the Antigravity 2.0 adapters (measured A-M1/A-M8 desktop, two-pool tracking) and stubs."""
from __future__ import annotations

from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest import mock

from antigravity_auto_resume.antigravity import (
    AntigravitySource,
    KNOWN_POOLS,
    POOL_CLAUDE_GPT,
    POOL_GEMINI,
    POOL_UNKNOWN,
    binary,
    cli_probe,
    delivery,
    errors,
    history,
    hooks,
    paths,
    pools,
    relay,
    transcript,
    transport,
    usage,
)

UUID_TOP_A = "0a1b2c3d-0001-4000-8000-000000000001"
UUID_TOP_B = "0a1b2c3d-0001-4000-8000-000000000002"
UUID_SUBAGENT = "0a1b2c3d-0001-4000-8000-000000000003"
MARKER_HEX = "0123456789abcdef"
SHORT_MARKER = "[antigravity-auto-resume:%s]" % MARKER_HEX


def _seed_summaries_db(home: Path, rows: list[tuple]) -> Path:
    db_path = paths.summaries_db(home)
    db_path.parent.mkdir(parents=True, exist_ok=True)
    with closing(sqlite3.connect(db_path)) as conn:
        conn.execute(
            """
            CREATE TABLE IF NOT EXISTS conversation_summaries (
                conversation_id TEXT PRIMARY KEY,
                parent_conversation_id TEXT,
                nesting_depth INTEGER,
                status TEXT,
                step_count INTEGER,
                last_user_input_step_index INTEGER,
                not_fully_idle INTEGER,
                killed INTEGER,
                raw_summary BLOB
            )
            """
        )
        conn.execute("DELETE FROM conversation_summaries")
        # A row's ninth item, where given, is its raw_summary blob; otherwise it has none.
        conn.executemany(
            """
            INSERT OR REPLACE INTO conversation_summaries (
                conversation_id, parent_conversation_id, nesting_depth, status,
                step_count, last_user_input_step_index, not_fully_idle, killed, raw_summary
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            """,
            [tuple(row) + (None,) * (9 - len(row)) for row in rows],
        )
        conn.commit()
    return db_path


class TwoPoolTrackingTests(unittest.TestCase):
    """Gemini and Claude/GPT quota pools stay strictly isolated."""

    def test_pool_for_model_separates_gemini_and_claude_gpt(self):
        from antigravity_auto_resume.domain import pools as domain_pools
        self.assertEqual(KNOWN_POOLS, (POOL_GEMINI, POOL_CLAUDE_GPT))
        self.assertEqual(pools.pool_for_model("gemini-2.5-pro"), POOL_GEMINI)
        self.assertEqual(pools.pool_for_model("Gemini-3-Flash"), POOL_GEMINI)
        self.assertEqual(pools.pool_for_model("claude-4-sonnet"), POOL_CLAUDE_GPT)
        self.assertEqual(pools.pool_for_model("gpt-5.2"), POOL_CLAUDE_GPT)
        self.assertEqual(pools.pool_for_model("o3-mini"), POOL_CLAUDE_GPT)
        self.assertEqual(pools.pool_for_model(""), POOL_UNKNOWN)
        self.assertEqual(pools.pool_for_model(None), POOL_UNKNOWN)
        self.assertEqual(pools.pool_for_model("mystery-model"), POOL_UNKNOWN)
        # Composite Orchestrator aliases can span both pools and never appear as concrete answer models: none is
        # sent with. A stop that names one is still a Gemini stop, as Antigravity's own usage lists them.
        for alias in ("gemini-pro-orchestrator", "gemini-pro-orchestrator-neon"):
            with self.subTest(alias=alias):
                self.assertEqual(domain_pools.model_prefix_pool(alias), POOL_UNKNOWN)
                self.assertEqual(pools.pool_for_model(alias), POOL_GEMINI)
        for name in ("Orchestrator (Neon)", "Orchestrator (Carbon)"):
            with self.subTest(name=name):
                self.assertEqual(pools.pool_for_model(name), POOL_UNKNOWN)
                self.assertEqual(domain_pools.model_prefix_pool(name), POOL_UNKNOWN)
        for model_id, expected in (
            ("gemini-4-neon-high", POOL_GEMINI),
            ("gemini-4-carbon-high", POOL_GEMINI),
            ("gemini-helium-high", POOL_GEMINI),
            ("gemini-4-hydrogen-high", POOL_GEMINI),
            ("claude-opus-5-5-high", POOL_CLAUDE_GPT),
            ("claude-sonnet-5-5-high", POOL_CLAUDE_GPT),
        ):
            with self.subTest(model_id=model_id):
                self.assertEqual(pools.pool_for_model(model_id), expected)
                self.assertEqual(domain_pools.model_prefix_pool(model_id), expected)

    def test_pool_ready_never_cross_unlocks_and_requires_safe_ai_credits(self):
        gemini_ready = {
            "ai_credits_safe": True,
            "pools": {
                POOL_GEMINI: {"available": True, "reset_at": None},
                POOL_CLAUDE_GPT: {"available": False, "reason": "quota_exhausted"},
            },
        }
        claude_ready = {
            "ai_credits_safe": True,
            "pools": {
                POOL_GEMINI: {"available": False, "reason": "quota_exhausted"},
                POOL_CLAUDE_GPT: {"available": True, "reset_at": None},
            },
        }
        unsafe = {
            "ai_credits_safe": False,
            "pools": {
                POOL_GEMINI: {"available": True},
                POOL_CLAUDE_GPT: {"available": True},
            },
        }
        self.assertEqual(pools.pool_ready(gemini_ready, POOL_GEMINI), (True, "ready"))
        self.assertFalse(pools.pool_ready(gemini_ready, POOL_CLAUDE_GPT)[0])
        self.assertEqual(pools.pool_ready(claude_ready, POOL_CLAUDE_GPT), (True, "ready"))
        self.assertFalse(pools.pool_ready(claude_ready, POOL_GEMINI)[0])
        self.assertEqual(pools.pool_ready(gemini_ready, POOL_UNKNOWN), (False, "unknown_blocked_pool"))
        self.assertEqual(pools.pool_ready(unsafe, POOL_GEMINI), (False, "ai_credits_not_safe"))


class AntigravityPathsAndSecretGuardTests(unittest.TestCase):
    """Measured A-M1 scratch paths and B11 never-read secret guard."""

    def test_default_home_respects_env_and_never_touches_real_profile(self):
        home = paths.default_home({paths.ENV_ANTIGRAVITY_HOME: r"C:\Users\ExampleUser\scratch-agy"})
        self.assertEqual(home, Path(r"C:\Users\ExampleUser\scratch-agy"))
        fallback = paths.default_home({"USERPROFILE": r"C:\Users\ExampleUser"})
        self.assertEqual(fallback, Path(r"C:\Users\ExampleUser\.gemini\antigravity"))
        self.assertTrue(str(paths.agentapi_bat(fallback)).endswith(os.path.join("bin", "agentapi.bat")))

    @unittest.skipUnless(os.name == "nt", "8.3 short names are Windows's")
    def test_a_home_spelled_by_its_short_name_has_the_same_record_key(self):
        # CI can spell TEMP with a short parent name such as EXAMPL~1. The pictures' records were keyed by the resolved
        # folder and the reader by the folder as written, so no record matched and every name read None.
        import ctypes

        with tempfile.TemporaryDirectory() as scratch:
            long_home = Path(scratch) / "a desktop home with a long name"
            long_home.mkdir()
            buffer = ctypes.create_unicode_buffer(1024)
            written = ctypes.windll.kernel32.GetShortPathNameW(str(long_home), buffer, len(buffer))
            short_home = Path(buffer.value) if written else None
            if short_home is None or os.path.normcase(str(short_home)) == os.path.normcase(str(long_home)):
                self.skipTest("this volume gives the folder no short name")
            self.assertEqual(paths.record_home_key(short_home), paths.record_home_key(long_home.resolve()))
            self.assertNotEqual(paths.record_home_key(short_home), paths.record_home_key(Path(scratch)))

    def test_b11_forbidden_secret_paths_are_rejected(self):
        base = Path(r"C:\Users\ExampleUser\.gemini\antigravity")
        forbidden = [
            base / "daemon" / "hub_01.json",
            base / "app_storage.json",
            base / "Cookies",
            base / "Local State",
            base / "Network" / "Cookies",
            base / "Local Storage" / "leveldb",
            base / "Session Storage" / "000003.ldb",
            base / "IndexedDB" / "data",
            base / ("o" + "auth_" + "to" + "ken.json"),
        ]
        for candidate in forbidden:
            with self.subTest(path=str(candidate)):
                self.assertTrue(paths.is_forbidden_secret_path(candidate))
                with self.assertRaises(PermissionError):
                    paths.assert_safe_read_path(candidate)
        allowed = [
            paths.summaries_db(base),
            paths.conversation_db(base, UUID_TOP_A),
            paths.presence_lock(base, UUID_TOP_A),
            paths.transcript_full_path(base, UUID_TOP_A),
        ]
        for candidate in allowed:
            with self.subTest(path=str(candidate)):
                self.assertFalse(paths.is_forbidden_secret_path(candidate))
                self.assertEqual(paths.assert_safe_read_path(candidate), candidate)

    def test_b11_a_persons_own_folder_names_do_not_name_a_secret(self):
        """An account called Gauthier, Gautham or Credo, or a folder called tokens, above Antigravity's data."""
        speaks = "to" + "ken"
        bases = [*(Path("C:/Users") / account / ".gemini" / "antigravity" for account in ("Gauthier", "Credo Cookie")),
                 Path("D:/%ss/Gautham/antigravity data" % speaks), Path(r"D:\Network\Cookies\.gemini\antigravity")]
        for base in bases:
            for allowed in (paths.summaries_db(base), paths.conversation_db(base, UUID_TOP_A),
                            paths.presence_lock(base, UUID_TOP_A), paths.transcript_full_path(base, UUID_TOP_A)):
                with self.subTest(allowed=str(allowed)):
                    self.assertEqual(paths.assert_safe_read_path(allowed), allowed)
            for refused in (base / ("o" + "auth_creds.json"), base / ("%s.json" % speaks), base / "Cookies",
                            base / "app_storage.json", base / "daemon" / "hub_01.json", base / "Network" / "state"):
                with self.subTest(refused=str(refused)), self.assertRaises(PermissionError):
                    paths.assert_safe_read_path(refused)
        inside = bases[0].parent
        for refused in (inside / ("o" + "auth") / "data.json", inside / "config" / ("%ss" % speaks) / "a.json"):
            with self.subTest(refused=str(refused)), self.assertRaises(PermissionError):
                paths.assert_safe_read_path(refused)
        self.assertTrue(paths.is_forbidden_secret_path(inside / ("o" + "auth"), above=True))

    def test_a_home_below_such_a_folder_is_read(self):
        for above in ("Gauthier/.gemini", "my " + "to" + "kens"):
            with self.subTest(above=above), tempfile.TemporaryDirectory() as tmp:
                home = Path(tmp).resolve() / above / "antigravity"
                home.mkdir(parents=True)
                _seed_summaries_db(home, [(UUID_TOP_A, "", 0, "IDLE", 2, 1, 0, 0)])
                self.assertEqual(paths.resolve_home(home), home)
                self.assertEqual([row["conversation_id"] for row in history.list_conversations(home)], [UUID_TOP_A])
                self.assertEqual(relay.plugin_copy(home, Path(tmp), "standard")["state"], "missing")
                # A home that is itself called so is still refused: the name is of what would be read.
                self.assertIsNone(paths.resolve_home(home.with_name("o" + "auth_cache")))


class AntigravityHistoryAndTranscriptTests(unittest.TestCase):
    """Measured A-M1 read-only SQLite and untruncated transcript_full.jsonl behavior."""

    def test_history_reads_summaries_readonly_without_wal_and_filters_subagents(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            db_path = _seed_summaries_db(
                home,
                [
                    (UUID_TOP_A, None, 0, "IDLE", 12, 10, 0, 0),
                    (UUID_TOP_B, "", 0, "RUNNING", 4, 2, 1, 0),
                    (UUID_SUBAGENT, UUID_TOP_A, 1, "IDLE", 3, 1, 0, 0),
                    ("not-a-uuid", None, 0, "IDLE", 1, 0, 0, 0),
                ],
            )
            top_only = history.list_conversations(home)
            self.assertEqual([item["conversation_id"] for item in top_only], [UUID_TOP_A, UUID_TOP_B])
            all_rows = history.list_conversations(home, include_subagents=True)
            self.assertEqual(
                [item["conversation_id"] for item in all_rows],
                [UUID_TOP_A, UUID_TOP_B, UUID_SUBAGENT],
            )
            self.assertFalse(db_path.with_name(db_path.name + "-wal").exists())
            self.assertFalse(db_path.with_name(db_path.name + "-shm").exists())

    def test_transcript_full_extracts_markers_model_pool_and_rejects_truncation(self):
        self.assertFalse(transcript.can_trust_compact_row({"truncated_fields": ["content"]}))
        self.assertTrue(transcript.can_trust_compact_row({"type": "USER_INPUT"}))
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            log_path = paths.transcript_full_path(home, UUID_TOP_A)
            log_path.parent.mkdir(parents=True, exist_ok=True)
            rows = [
                {
                    "type": "USER_INPUT",
                    "step_index": 1,
                    "created_at": "2026-12-08T00:00:00Z",
                    "source": "USER_EXPLICIT",
                    "status": "DONE",
                    "model": "claude-4-sonnet",
                    "content": "Continue please " + SHORT_MARKER,
                },
                {
                    "type": "ERROR_MESSAGE",
                    "step_index": 2,
                    "created_at": "2026-12-08T00:01:00Z",
                    "error": "sample error text",
                },
            ]
            log_path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
            parsed = transcript.read_transcript_full(home, UUID_TOP_A)
            self.assertTrue(parsed["exists"])
            self.assertEqual(parsed["conversation_model"], "claude-4-sonnet")
            self.assertEqual(parsed["conversation_pool"], POOL_CLAUDE_GPT)
            self.assertEqual(parsed["markers"], [SHORT_MARKER])
            self.assertEqual(len(parsed["errors"]), 1)
            self.assertTrue(delivery.check_marker_in_transcript(home, UUID_TOP_A, SHORT_MARKER))


class TranscriptCapAndDeliveryTests(unittest.TestCase):
    """B6's size cap on `transcript_full.jsonl` reads, and A4's delivery proof as Check 5 measured it."""

    def _write(self, home: Path, conversation_id: str, rows: list[dict], padding: int = 0) -> Path:
        log_path = paths.transcript_full_path(home, conversation_id)
        log_path.parent.mkdir(parents=True, exist_ok=True)
        text = "".join(json.dumps(row) + "\n" for row in rows) + " " * padding
        log_path.write_bytes(text.encode("utf-8"))
        return log_path

    def test_a_transcript_past_the_cap_is_not_read_at_all(self):
        rows = [{"type": "USER_INPUT", "step_index": 1, "content": "Continue " + SHORT_MARKER}]
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            size = self._write(home, UUID_TOP_A, rows).stat().st_size
            with mock.patch.object(transcript, "MAX_TRANSCRIPT_BYTES", size):
                self.assertEqual(transcript.read_transcript_full(home, UUID_TOP_A)["markers"], [SHORT_MARKER])
            with mock.patch.object(transcript, "MAX_TRANSCRIPT_BYTES", size - 1):
                with self.assertRaises(transcript.TranscriptTooLarge):
                    transcript.read_transcript_full(home, UUID_TOP_A)
                # Not even the marker that fitted is taken as proof.
                with self.assertRaises(transcript.TranscriptTooLarge):
                    delivery.confirm_live_delivery(home, UUID_TOP_A, SHORT_MARKER)

    def test_delivery_requires_exact_order_and_the_user_requests_body(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            row = {"type": "USER_INPUT", "source": "USER_EXPLICIT", "step_index": 4,
                   "content": "<USER_REQUEST>\nContinue " + SHORT_MARKER + "\n</USER_REQUEST>"}
            for label, records in (
                ("before stop", [dict(row, step_index=2)]),
                ("metadata", [dict(row, content="<USER_REQUEST>\nContinue\n</USER_REQUEST>\n"
                                                "<ADDITIONAL_METADATA>\n" + SHORT_MARKER)]),
                ("system", [dict(row, source="SYSTEM")]),
                ("same index", [row, dict(row, content="another input")]),
                ("reversed", [row, dict(row, step_index=3, content="earlier input")]),
                ("two markers", [dict(row, content=SHORT_MARKER + " " + SHORT_MARKER)]),
            ):
                with self.subTest(label=label):
                    self._write(home, UUID_TOP_A, records)
                    self.assertFalse(delivery.confirm_live_delivery(home, UUID_TOP_A, SHORT_MARKER,
                                                                    after_ordinal=2)["confirmed"])
            path = self._write(home, UUID_TOP_A, [row])
            self.assertTrue(delivery.confirm_live_delivery(home, UUID_TOP_A, SHORT_MARKER,
                                                           after_ordinal=2)["confirmed"])
            with path.open("ab") as stream:
                stream.write(b'{"type":')
            self.assertEqual(AntigravitySource(home).marker_rows(UUID_TOP_A, SHORT_MARKER), [])

    def test_the_default_cap_is_v0626s_whole_file_read(self):
        self.assertEqual(transcript.MAX_TRANSCRIPT_BYTES, 32 * 1024 * 1024)

    def test_one_large_transcript_leaves_only_its_own_conversation_out_of_the_scan(self):
        with tempfile.TemporaryDirectory() as tmp:
            sim = SyntheticAntigravityHome(Path(tmp) / "desktop")
            steps = [
                {"type": "USER_INPUT", "step_index": 1, "model": "claude-4-sonnet", "content": "work"},
                {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "error": "limit"},
            ]
            sim.add_conversation(UUID_TOP_A, steps=steps)
            sim.add_conversation(UUID_TOP_B, steps=steps)
            small = paths.transcript_full_path(sim.home, UUID_TOP_B).stat().st_size
            self._write(sim.home, UUID_TOP_A, steps, padding=64)

            def classify(err, *, conversation_model=None):
                pool = pools.pool_for_model(conversation_model)
                return {"recoverable": True, "category": "usage_limit", "conversation_model": conversation_model,
                        "conversation_pool": pool, "blocked_pool": pool, "reset_at": 1800000000, "uncertain": False}

            src = AntigravitySource(sim.home)
            with mock.patch.object(transcript, "MAX_TRANSCRIPT_BYTES", small):
                found = src.latest_failures(classifier=classify)
                self.assertEqual([record["thread_id"] for record in found], [UUID_TOP_B])
                # A read of that one conversation fails, so the engine treats it as unreadable, never as empty.
                with self.assertRaises(transcript.TranscriptTooLarge):
                    src.marker_rows(UUID_TOP_A, SHORT_MARKER)

    def test_delivery_is_confirmed_by_the_marker_in_a_persons_turn(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            self._write(home, UUID_TOP_A, [
                {"type": "USER_INPUT", "step_index": 1, "source": "USER_EXPLICIT",
                 "content": "Continue " + SHORT_MARKER},
            ])
            confirm = delivery.confirm_live_delivery(home, UUID_TOP_A, SHORT_MARKER)
            self.assertEqual(confirm, {"confirmed": True, "marker_seen": True, "reason": delivery.CONFIRMED,
                                       "awaits": ()})
            other = "[antigravity-auto-resume:ffffffffffffffff]"
            self.assertEqual(delivery.confirm_live_delivery(home, UUID_TOP_A, other)["confirmed"], False)
            # The same marker in a truncated row, or in a reply, proves nothing.
            self._write(home, UUID_TOP_B, [
                {"type": "USER_INPUT", "step_index": 1, "truncated_fields": ["content"], "content": SHORT_MARKER},
                {"type": "PLANNER_RESPONSE", "step_index": 2, "content": SHORT_MARKER},
            ])
            refused = delivery.confirm_live_delivery(home, UUID_TOP_B, SHORT_MARKER)
            self.assertEqual((refused["confirmed"], refused["reason"]), (False, delivery.NOT_SEEN))

    def test_user_turn_rewind_folds_active_trajectory_and_stays_consistent(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            # In-place edit/retry at step 0 with summary last_user_input_step_index = -1.
            self._write(home, UUID_TOP_A, [
                {"type": "USER_INPUT", "step_index": 0, "source": "USER_EXPLICIT",
                 "created_at": "2026-12-08T00:00:00Z", "model": "claude-4-sonnet", "content": "first try"},
                {"type": "USER_INPUT", "step_index": 0, "source": "USER_EXPLICIT",
                 "created_at": "2026-12-08T00:00:05Z", "model": "gemini-2.5-pro", "content": "edited try"},
            ])
            _seed_summaries_db(home, [(UUID_TOP_A, None, 0, "IDLE", 1, -1, 0, 0)])
            parsed = transcript.read_transcript_full(home, UUID_TOP_A)
            self.assertTrue(parsed["complete"])
            self.assertEqual([u["step_index"] for u in parsed["user_inputs"]], [0])
            self.assertEqual(parsed["conversation_model"], "gemini-2.5-pro")
            self.assertEqual(parsed["conversation_pool"], POOL_GEMINI)
            self.assertEqual(AntigravitySource(home).projection(UUID_TOP_A), {"table": True, "fresh": True})

            # In-place retry mid-conversation (209 -> 209) plus multi-step rewind discarding turns, errors and model
            # pool.
            rows = [
                {"type": "USER_INPUT", "step_index": 0, "source": "USER_EXPLICIT",
                 "created_at": "2026-12-08T00:00:00Z", "model": "gemini-2.5-pro",
                 "input_tokens": 10, "content": "root"},
                {"type": "PLANNER_RESPONSE", "step_index": 1, "created_at": "2026-12-08T00:00:10Z",
                 "model": "gemini-2.5-pro", "output_tokens": 20},
                {"type": "USER_INPUT", "step_index": 209, "source": "USER_EXPLICIT",
                 "created_at": "2026-12-08T00:01:00Z", "model": "claude-4-sonnet",
                 "input_tokens": 100, "content": "superseded prompt"},
                {"type": "PLANNER_RESPONSE", "step_index": 210, "created_at": "2026-12-08T00:01:10Z",
                 "model": "claude-4-sonnet", "output_tokens": 200},
                {"type": "ERROR_MESSAGE", "step_index": 211, "status": "ERROR",
                 "created_at": "2026-12-08T00:01:20Z", "error": "superseded error"},
                {"type": "USER_INPUT", "step_index": 209, "source": "USER_EXPLICIT",
                 "created_at": "2026-12-08T00:02:00Z", "model": "gemini-2.5-pro",
                 "input_tokens": 30, "content": "retried prompt"},
                {"type": "PLANNER_RESPONSE", "step_index": 210, "created_at": "2026-12-08T00:02:10Z",
                 "model": "gemini-2.5-pro", "output_tokens": 40},
                {"type": "USER_INPUT", "step_index": 212, "source": "USER_EXPLICIT",
                 "created_at": "2026-12-08T00:03:00Z", "model": "claude-4-sonnet",
                 "input_tokens": 500, "content": "branch to discard"},
                {"type": "ERROR_MESSAGE", "step_index": 213, "status": "ERROR",
                 "created_at": "2026-12-08T00:03:10Z", "error": "branch error"},
                {"type": "USER_INPUT", "step_index": 209, "source": "USER_EXPLICIT",
                 "created_at": "2026-12-08T00:04:00Z", "input_tokens": 5, "content": "final prompt"},
            ]
            self._write(home, UUID_TOP_B, rows)
            parsed = transcript.read_transcript_full(home, UUID_TOP_B)
            self.assertTrue(parsed["complete"])
            self.assertEqual([u["step_index"] for u in parsed["user_inputs"]], [0, 209])
            self.assertEqual([t["step_index"] for t in parsed["turns"]], [0, 1, 209])
            self.assertEqual(parsed["errors"], [])
            self.assertEqual(parsed["last_step_index"], 209)
            # What the replaced turns used stays counted: the edit gives none of it back.
            self.assertEqual(parsed["token_total"], 905)
            # Rewind dropped claude-4-sonnet and restored the surviving model from step 1.
            self.assertEqual(parsed["conversation_model"], "gemini-2.5-pro")
            self.assertEqual(parsed["conversation_pool"], POOL_GEMINI)

    def test_user_turn_rewind_fails_closed_for_untrusted_rewinds(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            base = [
                {"type": "USER_INPUT", "step_index": 0, "source": "USER_EXPLICIT", "content": "start"},
                {"type": "PLANNER_RESPONSE", "step_index": 1, "model": "gemini-2.5-pro"},
                {"type": "USER_INPUT", "step_index": 2, "source": "USER_EXPLICIT", "content": "next"},
                {"type": "PLANNER_RESPONSE", "step_index": 3, "model": "gemini-2.5-pro"},
            ]
            cases = (
                ("non-user step", {"type": "PLANNER_RESPONSE", "step_index": 2, "model": "gemini-2.5-pro"}),
                ("system source", {"type": "USER_INPUT", "step_index": 2, "source": "SYSTEM", "content": "sys"}),
                ("missing source", {"type": "USER_INPUT", "step_index": 2, "content": "unknown"}),
                ("non-user target index", {"type": "USER_INPUT", "step_index": 1, "source": "USER_EXPLICIT", "content": "bad"}),
                ("unseen earlier index", {"type": "USER_INPUT", "step_index": 99, "source": "USER_EXPLICIT", "content": "ok"}),
            )
            for label, bad_row in cases:
                if label == "unseen earlier index":
                    records = base + [
                        {"type": "USER_INPUT", "step_index": 5, "source": "USER_EXPLICIT", "content": "later"},
                        {"type": "USER_INPUT", "step_index": 4, "source": "USER_EXPLICIT", "content": "gap"},
                    ]
                else:
                    records = base + [bad_row]
                with self.subTest(label=label):
                    self._write(home, UUID_TOP_A, records)
                    self.assertFalse(transcript.read_transcript_full(home, UUID_TOP_A)["complete"])

    def test_user_turn_rewind_marker_safety_and_clean_continuation(self):
        other_marker = "[antigravity-auto-resume:fedcba9876543210]"
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            # Abandoned marker on discarded turn and replacement row: never proves delivery, still blocks re-send.
            self._write(home, UUID_TOP_A, [
                {"type": "USER_INPUT", "step_index": 0, "source": "USER_EXPLICIT", "content": "work"},
                {"type": "USER_INPUT", "step_index": 2, "source": "USER_EXPLICIT",
                 "content": "<USER_REQUEST>\nContinue " + SHORT_MARKER + "\n</USER_REQUEST>"},
                {"type": "USER_INPUT", "step_index": 4, "source": "USER_EXPLICIT",
                 "content": "<USER_REQUEST>\nContinue " + other_marker + "\n</USER_REQUEST>"},
                {"type": "USER_INPUT", "step_index": 2, "source": "USER_EXPLICIT",
                 "content": "<USER_REQUEST>\nEdited " + SHORT_MARKER + "\n</USER_REQUEST>"},
                {"type": "USER_INPUT", "step_index": 6, "source": "USER_EXPLICIT",
                 "content": "<USER_REQUEST>\nRepeated " + other_marker + "\n</USER_REQUEST>"},
            ])
            src = AntigravitySource(home)
            parsed = transcript.read_transcript_full(home, UUID_TOP_A)
            self.assertTrue(parsed["complete"])
            for marker in (SHORT_MARKER, other_marker):
                with self.subTest(abandoned=marker):
                    self.assertFalse(delivery.confirm_live_delivery(home, UUID_TOP_A, marker, after_ordinal=0)["confirmed"])
                    self.assertEqual(src.marker_rows(UUID_TOP_A, marker), [])
                    self.assertEqual(src.marker_presence(UUID_TOP_A, marker), {"history": 1, "queue": 0})

            # Marker echoed on an earlier surviving turn and then on a later rewound turn is also stripped.
            self._write(home, UUID_TOP_A, [
                {"type": "USER_INPUT", "step_index": 0, "source": "USER_EXPLICIT",
                 "content": "<USER_REQUEST>\nEcho " + SHORT_MARKER + "\n</USER_REQUEST>"},
                {"type": "USER_INPUT", "step_index": 2, "source": "USER_EXPLICIT",
                 "content": "<USER_REQUEST>\nAgain " + SHORT_MARKER + "\n</USER_REQUEST>"},
                {"type": "USER_INPUT", "step_index": 2, "source": "USER_EXPLICIT", "content": "replaced"},
            ])
            self.assertFalse(delivery.confirm_live_delivery(home, UUID_TOP_A, SHORT_MARKER)["confirmed"])
            self.assertEqual(src.marker_rows(UUID_TOP_A, SHORT_MARKER), [])
            self.assertEqual(src.marker_presence(UUID_TOP_A, SHORT_MARKER), {"history": 1, "queue": 0})

            # Clean continuation appended after an earlier rewind stays confirmed even after a later edit at a newer index.
            self._write(home, UUID_TOP_B, [
                {"type": "USER_INPUT", "step_index": 0, "source": "USER_EXPLICIT", "content": "first"},
                {"type": "USER_INPUT", "step_index": 0, "source": "USER_EXPLICIT", "content": "edited first"},
                {"type": "USER_INPUT", "step_index": 2, "source": "USER_EXPLICIT",
                 "content": "<USER_REQUEST>\nContinue " + SHORT_MARKER + "\n</USER_REQUEST>"},
                {"type": "USER_INPUT", "step_index": 4, "source": "USER_EXPLICIT", "content": "follow up"},
                {"type": "USER_INPUT", "step_index": 4, "source": "USER_EXPLICIT", "content": "edited follow up"},
            ])
            self.assertTrue(delivery.confirm_live_delivery(home, UUID_TOP_B, SHORT_MARKER, after_ordinal=1)["confirmed"])
            self.assertEqual([r["ordinal"] for r in src.marker_rows(UUID_TOP_B, SHORT_MARKER)], [2])
            self.assertEqual(src.marker_presence(UUID_TOP_B, SHORT_MARKER), {"history": 1, "queue": 0})


class DesktopBinaryAndStubTests(unittest.TestCase):
    """Measured A-M8 desktop verification and fail-closed stubs for A-M2..A-M10."""

    def test_desktop_binary_verification_uses_expected_signer_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            local = Path(tmp)
            located = binary.desktop_binary_paths(local)
            located["desktop"].parent.mkdir(parents=True, exist_ok=True)
            located["desktop"].write_bytes(b"MZ")
            self.assertEqual(
                binary.verify_desktop_binary(located["desktop"], verifier=lambda _p: binary.EXPECTED_SIGNER),
                (True, "verified"),
            )
            self.assertEqual(
                binary.verify_desktop_binary(located["desktop"], verifier=lambda _p: "Other"),
                (False, "unexpected_signer"),
            )
            self.assertEqual(
                binary.verify_desktop_binary(located["language_server"]),
                (False, "missing_binary"),
            )

    def test_unmeasured_stubs_all_fail_closed_and_name_measurements(self):
        err = errors.classify_error({"error": "rate limit"}, conversation_model="gemini-2.5-pro")
        self.assertIs(err["recoverable"], False)
        self.assertEqual(err["conversation_pool"], POOL_GEMINI)
        self.assertEqual(err["blocked_pool"], POOL_UNKNOWN)
        self.assertEqual(err["awaits"], ("A-M2",))

        safe, safe_reason = usage.ai_credits_spend_prevented()
        self.assertIs(safe, True)
        self.assertEqual(safe_reason, usage.AFTER_RESET_REASON)
        snap = usage.probe_usage()
        # Credit safety rests on the reset rule, so with no stop on record no pool is available and nothing opens.
        self.assertIsNone(snap["pools"][POOL_GEMINI]["available"])
        self.assertIsNone(snap["pools"][POOL_CLAUDE_GPT]["available"])
        self.assertFalse(pools.pool_ready(snap, POOL_GEMINI)[0])
        self.assertFalse(pools.pool_ready(snap, POOL_CLAUDE_GPT)[0])
        self.assertFalse(pools.pool_ready(snap, POOL_CLAUDE_GPT)[0])

        with tempfile.TemporaryDirectory() as tmp:
            # A-M5 is measured (Check 5): with no transcript there is no proof, which is never read as "not sent".
            confirm = delivery.confirm_live_delivery(Path(tmp), UUID_TOP_A, SHORT_MARKER)
            self.assertIs(confirm["confirmed"], False)
            self.assertEqual(confirm["reason"], delivery.NOT_SEEN)
            self.assertEqual(confirm["awaits"], ())

        hook = hooks.hook_status()
        self.assertIs(hook["supported"], False)
        self.assertEqual(hook["awaits"], ("A-M6",))

        cli_info = cli_probe.probe_agy_cli()
        self.assertIs(cli_info["installed"], False)
        self.assertEqual(cli_info["awaits"], ("A-M8",))

    def test_antigravity_package_never_references_codex_runtime_or_home(self):
        pkg_dir = Path(__file__).resolve().parents[1] / "src" / "antigravity_auto_resume" / "antigravity"
        for py_file in sorted(pkg_dir.glob("*.py")):
            text = py_file.read_text(encoding="utf-8")
            self.assertNotIn("codex.exe", text.lower(), py_file.name)
            self.assertNotIn(".codex", text.lower(), py_file.name)


class SyntheticAntigravityHome:
    """Minimal temporary Antigravity desktop home for read-only adapter tests."""

    def __init__(self, root: Path):
        self.home = Path(root)
        self.rows: list[tuple] = []

    def add_conversation(
        self,
        conversation_id: str,
        *,
        parent_id: str | None = None,
        nesting_depth: int = 0,
        status: str = "IDLE",
        steps: list[dict] | None = None,
        presence_lock: bool = False,
    ) -> None:
        step_rows = steps or []
        user_steps = [s.get("step_index") for s in step_rows if s.get("type") == "USER_INPUT" and isinstance(s.get("step_index"), int)]
        last_user = max(user_steps) if user_steps else 0
        self.rows.append((conversation_id, parent_id, nesting_depth, status, len(step_rows), last_user, 0, 0))
        _seed_summaries_db(self.home, self.rows)
        log_path = paths.transcript_full_path(self.home, conversation_id)
        log_path.parent.mkdir(parents=True, exist_ok=True)
        with log_path.open("w", encoding="utf-8") as handle:
            for item in step_rows:
                handle.write(json.dumps(item) + "\n")
        if presence_lock:
            lock_path = paths.presence_lock(self.home, conversation_id)
            lock_path.parent.mkdir(parents=True, exist_ok=True)
            lock_path.write_bytes(b"")


class AntigravitySourceTests(unittest.TestCase):
    """Behavior of `AntigravitySource` over measured A-M1 synthetic desktop homes."""

    def test_conversations_pool_markers_progress_and_presence_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            sim = SyntheticAntigravityHome(Path(tmp) / "desktop")
            sim.add_conversation(
                UUID_TOP_A,
                presence_lock=True,
                steps=[
                    {
                        "type": "USER_INPUT",
                        "step_index": 1,
                        "created_at": "2026-12-08T00:00:00Z",
                        "model": "gemini-2.5-pro",
                        "source": "USER_EXPLICIT",
                        "content": "Resume " + SHORT_MARKER,
                    },
                    {
                        "type": "PLANNER_RESPONSE",
                        "step_index": 2,
                        "created_at": "2026-12-08T00:00:10Z",
                        "model": "gemini-2.5-pro",
                    },
                    {
                        "type": "USER_INPUT",
                        "step_index": 3,
                        "truncated_fields": ["content"],
                        "content": "[antigravity-auto-resume:ffffffffffffffff]",
                    },
                ],
            )
            sim.add_conversation(
                UUID_TOP_B,
                steps=[
                    {"type": "USER_INPUT", "step_index": 1, "model": "claude-4-sonnet", "content": "hi"},
                ],
            )
            sim.add_conversation(
                UUID_SUBAGENT,
                parent_id=UUID_TOP_A,
                nesting_depth=1,
                steps=[{"type": "USER_INPUT", "step_index": 1, "model": "unknown-x", "content": "sub"}],
            )
            src = AntigravitySource(sim.home)
            self.assertEqual([c["conversation_id"] for c in src.conversations()], [UUID_TOP_A, UUID_TOP_B])
            self.assertEqual(src.conversation_pool(UUID_TOP_A), ("gemini-2.5-pro", POOL_GEMINI))
            self.assertEqual(src.conversation_pool(UUID_TOP_B), ("claude-4-sonnet", POOL_CLAUDE_GPT))
            self.assertEqual(src.conversation_pool(UUID_SUBAGENT), ("unknown-x", POOL_UNKNOWN))
            self.assertTrue(src.has_marker(UUID_TOP_A, SHORT_MARKER))
            self.assertFalse(src.has_marker(UUID_TOP_A, "[antigravity-auto-resume:ffffffffffffffff]"))
            self.assertTrue(src.presence_locked(UUID_TOP_A))
            self.assertFalse(src.presence_locked(UUID_TOP_B))
            self.assertFalse(src.presence_locked("not-a-uuid"))
            self.assertEqual(
                src.progress(UUID_TOP_A, 1),
                {
                    "later_turn": True,
                    "last_step_index": 3,
                    "markers": (SHORT_MARKER,),
                    "assistant_reply": True,
                    "later_completed": False,
                },
            )
            self.assertEqual(
                src.progress(UUID_TOP_A, 3),
                {
                    "later_turn": False,
                    "last_step_index": 3,
                    "markers": (SHORT_MARKER,),
                    "assistant_reply": False,
                    "later_completed": False,
                },
            )
            other = src.elsewhere(Path(tmp) / "other")
            self.assertEqual(other.conversations(), [])

    def test_latest_failures_fails_closed_by_default_and_respects_superseding_turns(self):
        with tempfile.TemporaryDirectory() as tmp:
            sim = SyntheticAntigravityHome(Path(tmp) / "desktop")
            sim.add_conversation(
                UUID_TOP_A,
                steps=[
                    {"type": "USER_INPUT", "step_index": 1, "model": "claude-4-sonnet", "content": "work"},
                    {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "error": "limit"},
                ],
            )
            sim.add_conversation(
                UUID_TOP_B,
                steps=[
                    {"type": "USER_INPUT", "step_index": 1, "model": "gemini-2.5-pro", "content": "start"},
                    {"type": "ERROR_MESSAGE", "step_index": 2, "status": "ERROR", "error": "limit"},
                    {"type": "PLANNER_RESPONSE", "step_index": 3, "model": "gemini-2.5-pro"},
                ],
            )
            src = AntigravitySource(sim.home)
            self.assertEqual(src.latest_failures(), [])

            def fake_classifier(err, *, conversation_model=None):
                pool = pools.pool_for_model(conversation_model)
                return {
                    "recoverable": True,
                    "category": "usage_limit",
                    "conversation_model": conversation_model,
                    "conversation_pool": pool,
                    "blocked_pool": pool,
                    "reset_at": 1800000000,
                    "uncertain": False,
                }

            records = src.latest_failures(classifier=fake_classifier)
            self.assertEqual(len(records), 1)
            self.assertEqual(records[0]["thread_id"], UUID_TOP_A)
            self.assertEqual(records[0]["conversation_pool"], POOL_CLAUDE_GPT)
            self.assertEqual(records[0]["blocked_pool"], POOL_CLAUDE_GPT)
            self.assertEqual(records[0]["step_index"], 2)
            self.assertEqual(records[0]["category"], "usage_limit")
            self.assertEqual(records[0]["reset_at"], 1800000000)

    def test_projection_is_fresh_only_while_the_summary_has_caught_up_with_the_transcript(self):
        """A18: a summary row behind the conversation's transcript blocks a new send; no summaries database blocks."""
        with tempfile.TemporaryDirectory() as tmp:
            src = AntigravitySource(Path(tmp) / "desktop")
            self.assertEqual(src.projection("not-a-uuid"), {"table": None, "fresh": None})
            self.assertEqual(src.projection(UUID_TOP_A), {"table": False, "fresh": None})
            sim = SyntheticAntigravityHome(Path(tmp) / "desktop")
            steps = [
                {"type": "USER_INPUT", "step_index": 1, "content": "work"},
                {"type": "PLANNER_RESPONSE", "step_index": 2},
            ]
            sim.add_conversation(UUID_TOP_A, steps=steps)
            # step_count 2 against two transcript turns: caught up.
            self.assertEqual(src.projection(UUID_TOP_A), {"table": True, "fresh": True})
            # No row for it (a subagent's is never one), or no transcript: not fresh.
            self.assertEqual(src.projection(UUID_TOP_B), {"table": True, "fresh": False})
            sim.add_conversation(UUID_SUBAGENT, parent_id=UUID_TOP_A, nesting_depth=1, steps=steps)
            self.assertEqual(src.projection(UUID_SUBAGENT), {"table": True, "fresh": False})
            paths.transcript_full_path(sim.home, UUID_TOP_A).unlink()
            self.assertEqual(src.projection(UUID_TOP_A), {"table": True, "fresh": False})
            # The transcript has a turn the summary does not count yet: behind.
            sim.add_conversation(UUID_TOP_B, steps=steps)
            with paths.transcript_full_path(sim.home, UUID_TOP_B).open("a", encoding="utf-8") as handle:
                handle.write(json.dumps({"type": "USER_INPUT", "step_index": 3, "content": "more"}) + "\n")
            self.assertEqual(src.projection(UUID_TOP_B), {"table": True, "fresh": False})

    def test_a_summary_ahead_of_the_latest_projected_user_is_not_fresh(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            sim = SyntheticAntigravityHome(home)
            sim.add_conversation(UUID_TOP_A, steps=[{"type": "USER_INPUT", "step_index": 1, "content": "work"}])
            with closing(sqlite3.connect(paths.summaries_db(home))) as db, db:
                db.execute("UPDATE conversation_summaries SET step_count = 3, last_user_input_step_index = 3")
            self.assertEqual(AntigravitySource(home).projection(UUID_TOP_A), {"table": True, "fresh": False})

    def test_the_app_s_word_for_a_first_message_names_step_0_and_nothing_else(self):
        """-1 is what the app writes while the newest user step is step 0 (measured 2026-12-19)."""
        for column, newest, agrees in ((-1, 0, True), (0, 0, True), (4, 4, True), (-1, 4, False), (0, 4, False),
                                       (4, 0, False), (-2, 0, False), (None, 0, False), (-1, None, False),
                                       (0, None, False), (True, 1, False), ("0", 0, False)):
            with self.subTest(column=column, newest=newest):
                self.assertIs(history.names_user_step(column, newest), agrees)
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            sim = SyntheticAntigravityHome(home)
            sim.add_conversation(UUID_TOP_A, steps=[{"type": "USER_INPUT", "step_index": 0, "content": "work"}])
            for column, fresh in ((-1, True), (0, True), (3, False)):
                with closing(sqlite3.connect(paths.summaries_db(home))) as db, db:
                    db.execute("UPDATE conversation_summaries SET last_user_input_step_index = ?", (column,))
                self.assertEqual(AntigravitySource(home).projection(UUID_TOP_A), {"table": True, "fresh": fresh})

    def test_a_cut_off_turn_is_never_a_stalled_turn(self):
        """E6: a turn cut off when Antigravity closed (summary RUNNING, not fully idle, no app) is resumed by the app
        itself (Check 8), so it never raises the stalled notice and never becomes a recovery."""
        with tempfile.TemporaryDirectory() as tmp:
            sim = SyntheticAntigravityHome(Path(tmp) / "desktop")
            sim.add_conversation(UUID_TOP_A, status="RUNNING",
                                 steps=[{"type": "USER_INPUT", "step_index": 1, "created_at": "2026-12-08T00:00:00Z",
                                         "content": "work"}])
            sim.rows[-1] = sim.rows[-1][:6] + (1, 0)
            _seed_summaries_db(sim.home, sim.rows)
            src = AntigravitySource(sim.home)
            self.assertEqual(src.stalled_turns(0.0, 60.0, 1800000000.0), [])
            self.assertEqual(src.latest_failures(), [])
            self.assertEqual(errors.CUT_OFF_REASON, "interrupted_app_resumes")

    def test_backend_engine_contract_when_the_relay_is_off(self):
        with tempfile.TemporaryDirectory() as tmp:
            backend = transport.AntigravityBackend(Path(tmp) / "desktop", product_home=Path(tmp) / "product")
            checks = backend.engine_checks()
            self.assertIs(checks["ok"], False)
            self.assertEqual(checks["reason"], "relay_off")
            snap = backend.usage()
            self.assertFalse(pools.pool_ready(snap, POOL_GEMINI)[0])
            self.assertIsNone(backend.app_identity())
            self.assertEqual(backend.loaded(UUID_TOP_A, None), "notLoaded")
            self.assertEqual(backend.holder(UUID_TOP_A), "unknown")
            self.assertIs(backend.delete_queue(UUID_TOP_A, "q1"), False)


if __name__ == "__main__":
    unittest.main()
