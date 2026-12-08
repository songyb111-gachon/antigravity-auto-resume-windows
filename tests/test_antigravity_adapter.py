"""Tests for the Antigravity 2.0 adapters (measured A-M1/A-M8 desktop, two-pool tracking) and stubs."""
from __future__ import annotations

from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import tempfile
import unittest

from antigravity_auto_resume.antigravity import (
    KNOWN_POOLS,
    POOL_CLAUDE_GPT,
    POOL_GEMINI,
    POOL_UNKNOWN,
    UnmeasuredCapabilityError,
    binary,
    cli_probe,
    delivery,
    errors,
    history,
    hooks,
    paths,
    pools,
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
            CREATE TABLE conversation_summaries (
                conversation_id TEXT PRIMARY KEY,
                parent_conversation_id TEXT,
                nesting_depth INTEGER,
                status TEXT,
                step_count INTEGER,
                last_user_input_step_index INTEGER,
                not_fully_idle INTEGER,
                killed INTEGER
            )
            """
        )
        conn.executemany(
            """
            INSERT INTO conversation_summaries (
                conversation_id, parent_conversation_id, nesting_depth, status,
                step_count, last_user_input_step_index, not_fully_idle, killed
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            """,
            rows,
        )
        conn.commit()
    return db_path


class TwoPoolTrackingTests(unittest.TestCase):
    """Gemini and Claude/GPT quota pools stay strictly isolated."""

    def test_pool_for_model_separates_gemini_and_claude_gpt(self):
        self.assertEqual(KNOWN_POOLS, (POOL_GEMINI, POOL_CLAUDE_GPT))
        self.assertEqual(pools.pool_for_model("gemini-2.5-pro"), POOL_GEMINI)
        self.assertEqual(pools.pool_for_model("Gemini-3-Flash"), POOL_GEMINI)
        self.assertEqual(pools.pool_for_model("claude-4-sonnet"), POOL_CLAUDE_GPT)
        self.assertEqual(pools.pool_for_model("gpt-5.2"), POOL_CLAUDE_GPT)
        self.assertEqual(pools.pool_for_model("o3-mini"), POOL_CLAUDE_GPT)
        self.assertEqual(pools.pool_for_model(""), POOL_UNKNOWN)
        self.assertEqual(pools.pool_for_model(None), POOL_UNKNOWN)
        self.assertEqual(pools.pool_for_model("mystery-model"), POOL_UNKNOWN)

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
                    "source": "desktop",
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
        self.assertIs(safe, False)
        self.assertIn("A-M9", safe_reason)
        snap = usage.probe_usage()
        self.assertIs(snap["ai_credits_safe"], False)
        self.assertIsNone(snap["pools"][POOL_GEMINI]["available"])
        self.assertIsNone(snap["pools"][POOL_CLAUDE_GPT]["available"])
        self.assertEqual(snap["awaits"], ("A-M3", "A-M9", "A-M10"))
        self.assertFalse(pools.pool_ready(snap, POOL_GEMINI)[0])
        self.assertFalse(pools.pool_ready(snap, POOL_CLAUDE_GPT)[0])

        backend = transport.AntigravityBackend()
        iface = backend.check_interface()
        self.assertIs(iface["available"], False)
        self.assertEqual(iface["awaits"], ("A-M4", "A-M8"))
        with self.assertRaises(UnmeasuredCapabilityError) as ctx:
            backend.send(UUID_TOP_A, "continue")
        self.assertEqual(ctx.exception.measurement_ids, ("A-M4", "A-M7"))

        with tempfile.TemporaryDirectory() as tmp:
            confirm = delivery.confirm_live_delivery(Path(tmp), UUID_TOP_A, SHORT_MARKER)
            self.assertIs(confirm["confirmed"], False)
            self.assertEqual(confirm["awaits"], ("A-M5",))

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


if __name__ == "__main__":
    unittest.main()
