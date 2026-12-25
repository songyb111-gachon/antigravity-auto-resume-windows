"""Token analytics on the offered runtime and real engine with synthetic homes."""
from __future__ import annotations

import csv
from contextlib import closing
import json
import os
from pathlib import Path
import re
import sqlite3
import sys
import time
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

import advancedcase as ac
from test_advanced_tokens_reader import line, PRIVATE
from test_advanced_desktop_early import EarlyCase
from test_advanced_desktop_pause import PauseCase, HOUR
from antigravity_auto_resume.antigravity import paths
from antigravity_auto_resume.domain.plug import Point
from antigravity_auto_resume_advanced import registry, statement
from antigravity_auto_resume_advanced.control import analytics as control
from antigravity_auto_resume_advanced.engine import analytics, tokens
from antigravity_auto_resume_advanced.state import StateError
from antigravity_auto_resume_advanced.vocabulary import OptionKey
from tests import test_antigravity_engine as sim

CAP = "usage_analytics"
METER = "usage_meter"
ADVANCED = ac.ROOT / "advanced" / "src" / "antigravity_auto_resume_advanced"
T1, T2, T3 = sim.CONV_GEMINI, sim.CONV_CLAUDE, sim.CONV_SUBAGENT
PROJECT_A = "a" * 64


class AnalyticsCase(EarlyCase):
    def arm(self, capability):
        definition = self.rt.registry.get(capability)
        result = self.rt.arming.arm(capability, state="armed", revision=definition.revision,
                                    generation=self.rt.state.meta()["generation"], acknowledged_version=None,
                                    warnings=[str(w) for w in self.rt.arming.warnings(definition)], actor="dashboard")
        self.assertTrue(result["done"], result)

    def prepare(self, *on, **left):
        self.build(*on, **left)
        home = patch.dict(os.environ, {"ANTIGRAVITY_HOME": str(self.sim.home)})
        home.start()
        self.addCleanup(home.stop)

    def transcript(self, thread, data, **metadata):
        self.sim.add_conversation(thread, **metadata)
        path = paths.transcript_full_path(self.sim.home, thread)
        path.write_bytes(data)
        os.utime(path, (self.now[0], self.now[0]))
        return path

    def advance(self):
        self.pass_time(analytics.INGEST_EVERY + 60)        # a pass is due in it, whichever tick the last one ran in


class DefinitionTests(unittest.TestCase):
    def test_offered_unmeasured_and_read_only(self):
        definition = registry.REGISTRY.get(CAP)
        self.assertEqual(definition.departs_from, ("B6", "C4", "C9", "D2", "F3"))
        self.assertTrue(definition.unmeasured)
        self.assertIsNone(definition.compat)
        self.assertEqual(definition.requires, (METER,))
        self.assertFalse(definition.sends)
        self.assertFalse(definition.target_bound)
        self.assertEqual(definition.points, frozenset({Point.TICK}))
        self.assertEqual((definition.ceilings.per_day, definition.ceilings.per_conversation), (1, 1))
        self.assertEqual(definition.codes, ("ingested", "capped", "unreadable"))
        self.assertEqual(definition.option(OptionKey.ANALYTICS_DAYS).choices, (7, 30, 90))
        self.assertEqual(statement.CATALOGS.missing(definition), [])

    def test_card_order_and_errand_before_wake(self):
        order = registry.SHOWN_ORDER
        self.assertEqual(order[order.index(CAP)-1], "steer_send")
        self.assertEqual(order[order.index(CAP)+1], "power_after_tasks")
        self.assertEqual(order[order.index("power_after_tasks")+1], "empty_response")
        ticks = [definition.id for definition in registry.REGISTRY.at(Point.TICK)]
        self.assertLess(ticks.index(METER), ticks.index(CAP))
        self.assertLess(ticks.index(CAP), ticks.index("wake_for_reset"))


class IngestTests(AnalyticsCase):
    def test_future_days_are_excluded_from_view_and_csv(self):
        self.prepare(METER)
        self.arm(CAP)
        today = control.first_day(self.now[0], 1)
        state = self.rt.state
        state.ingest_file("1" * 16, T1, size=1, offset=1, changed_ns=1,
                          days={today: [10, 0, 0, 0, 1], "2099-01-01": [100, 0, 0, 0, 1]},
                          project_key=None, at=self.now[0])
        self.assertEqual(control.aggregate(self.rt, 7)["total"]["input"], 10)
        self.assertEqual([row[0] for row in control.rows_of(self.rt, 7)], [today])

    def test_failed_replacement_preserves_existing_csv(self):
        self.prepare(METER)
        self.arm(CAP)
        target = self.sim.home.parent / "counts.csv"
        target.write_bytes(b"previous")
        with patch.object(os, "replace", side_effect=OSError("refused")):
            result = control.save_csv(self.rt, {"path": str(target), "replace": True})
        self.assertFalse(result["done"])
        self.assertEqual(target.read_bytes(), b"previous")

    def test_off_and_on_then_incremental_and_off_again(self):
        self.prepare(METER)
        path = self.transcript(T2, line(self.now[0]))
        self.advance()
        self.assertEqual(self.rt.state.token_files(), {})
        self.assertEqual(self.rt.state.usage_samples(), [])
        self.arm(CAP)
        self.advance()
        self.assertEqual(sum(row["input"] for row in self.rt.state.token_days()), 10)
        with path.open("ab") as stream:
            stream.write(line(self.now[0], input_tokens=3))
        self.pass_time(60)
        self.assertEqual(sum(row["input"] for row in self.rt.state.token_days()), 10)
        self.advance()
        self.assertEqual(sum(row["input"] for row in self.rt.state.token_days()), 13)
        self.assertTrue(self.rt.arming.disarm(CAP, actor="dashboard")["done"])
        with path.open("ab") as stream:
            stream.write(line(self.now[0]))
        self.advance()
        self.assertEqual(sum(row["input"] for row in self.rt.state.token_days()), 13)

    def test_subagent_counts_under_root_and_no_content_in_state_csv_or_log(self):
        self.prepare(METER)
        self.transcript(T2, line(self.now[0]), workspace_uris='["file:///C:/work/=example"]')
        self.transcript(T3, line(self.now[0], input_tokens=7), parent_id=T2, nesting_depth=1,
                        workspace_uris='["file:///C:/other/child"]')
        captured = []
        self.engine.log = lambda *args: captured.append(args)
        self.arm(CAP)
        self.advance()
        rows = self.rt.state.token_days()
        self.assertEqual([(row["thread_id"], row["input"], row["cached"], row["reasoning"]) for row in rows],
                         [(T2, 17, 40, 0)])
        result = control.view(self.rt)
        self.assertEqual(result["projects"][0]["conversations"][0]["thread_id"], T2)
        self.assertEqual(result["projects"][0]["label"], "=example")
        self.assertNotIn("reasoning", result["total"])
        self.assertNotIn("lifetime", result["total"])
        target = self.sim.home.parent / "counts.csv"
        self.assertTrue(control.save_csv(self.rt, {"path": str(target)})["done"])
        with target.open(encoding="utf-8-sig", newline="") as stream:
            csv_rows = list(csv.reader(stream))
        self.assertEqual(csv_rows[0], ["day", "project", "input", "from cache", "output", "turns"])
        self.assertEqual(csv_rows[1][1:], ["'=example", "17", "40", "60", "0"])
        self.assertNotIn(PRIVATE, repr((rows, self.rt.state.token_files(), self.rt.state.journal(), result, csv_rows, captured)))
        for file in self.rt.state.path.parent.glob(self.rt.state.path.name + "*"):
            if file.is_file():
                self.assertNotIn(PRIVATE.encode("utf-8"), file.read_bytes())
        self.assertNotIn(PRIVATE.encode("utf-8"), target.read_bytes())
        self.assertFalse(control.save_csv(self.rt, {"path": str(target)})["done"])

    def test_each_project_sums_only_days_chosen(self):
        self.prepare(METER)
        self.transcript(T2, line(self.now[0], input_tokens=10) +
                        line(self.now[0] - 8 * 86400, input_tokens=100), title="Release notes")
        self.transcript(T3, line(self.now[0], input_tokens=5), title="Other work")
        fourth = "44444444-4444-4444-8444-444444444404"
        self.transcript(fourth, line(self.now[0], input_tokens=7), workspace_uris=None, title="")
        self.arm(CAP)
        self.advance()
        found = control.view(self.rt, 7)
        self.assertEqual(found["total"]["input"], 22)
        first, second = found["projects"]
        self.assertEqual(first["input"], 15)
        self.assertEqual(len(first["conversations"]), 2)
        self.assertEqual({row["label"] for row in first["conversations"]}, {"Release notes", "Other work"})
        self.assertEqual((second["key"], second["label"], second["input"]), (None, None, 7))
        self.assertEqual(control.view(self.rt, 30)["total"]["input"], 122)
        self.assertNotIn("Release notes", repr(self.rt.state.token_days()))

    def test_budget_caps_the_pass_and_card_says_behind(self):
        self.prepare(METER)
        first = self.transcript(T2, line(self.now[0]) * 4)
        self.transcript(T3, line(self.now[0]) * 4)
        self.arm(CAP)
        with patch.object(tokens, "PASS_BYTES", first.stat().st_size + 10):
            self.assertTrue(control.view(self.rt)["behind"])
            self.advance()
            self.assertLess(sum(r["input"] for r in self.rt.state.token_days()), 80)
            self.advance()
            self.advance()
        self.assertEqual(sum(r["input"] for r in self.rt.state.token_days()), 80)

    def test_shadow_reads_no_new_counts_or_samples(self):
        self.prepare(METER)
        self.transcript(T2, line(self.now[0]))
        definition = self.rt.registry.get(CAP)
        result = self.rt.arming.arm(CAP, state="shadow", revision=definition.revision,
                                    generation=self.rt.state.meta()["generation"], acknowledged_version=None,
                                    warnings=[str(w) for w in self.rt.arming.warnings(definition)], actor="dashboard")
        self.assertTrue(result["done"], result)
        self.advance()
        self.assertEqual((self.rt.state.token_days(), self.rt.state.usage_samples()), ([], []))

    def test_invalid_days_and_off_card(self):
        self.prepare(METER)
        self.assertEqual(control.view(self.rt)["refusal"], "not_on")
        self.arm(CAP)
        self.assertEqual(control.view(self.rt, 8)["refusal"], "invalid_request")


class AnalyticsMeterTests(AnalyticsCase):
    def test_meter_samples_and_tokens_both_work(self):
        self.prepare(METER)
        self.arm(CAP)
        self.advance()
        self.assertEqual({(r["bucket"], r["minutes"]) for r in self.rt.state.usage_samples()},
                         {("gemini", 300), ("gemini", 10080), ("claude_gpt", 300), ("claude_gpt", 10080)})
        self.assertEqual(len(control.view(self.rt)["paces"]), 4)

    def test_only_the_meter_writes_samples_and_only_the_analytics_their_numbers(self):
        self.prepare(METER)
        state = self.rt.state
        self.arm(CAP)
        meter_view = state.scoped("usage_meter", on=lambda: True, armed=lambda other: False)
        with self.assertRaises(StateError):
            meter_view.analytics.sample([{"bucket": "gemini", "window_minutes": 300, "used_percent": 5.0}])
        own = state.scoped("usage_analytics", on=lambda: True, armed=lambda other: True)
        with self.assertRaises(StateError):
            own.analytics.sample([{"bucket": "gemini", "window_minutes": 300, "used_percent": 5.0}])
        other = state.scoped("keep_going", on=lambda: True, armed=lambda other: True)
        with self.assertRaises(StateError):
            other.analytics.ingest("0" * 16, T1, size=1, offset=1, changed_ns=1, days={}, project_key=None)
        off = state.scoped("usage_analytics", on=lambda: False)
        with self.assertRaises(StateError):
            off.analytics.ingest("0" * 16, T1, size=1, offset=1, changed_ns=1, days={}, project_key=None)



class AnalyticsEarlyTests(AnalyticsCase):
    def test_early_recovery_and_sampling(self):
        self.prepare(METER, "early_reset", gemini=1.0)
        self.arm(CAP)
        self.pass_time(1800)
        self.assertTrue(self.rt.state.usage_samples())
        self.assertTrue(self.backend.sent)


class AnalyticsPauseTests(PauseCase):
    arm = AnalyticsCase.arm

    def test_pause_holds_and_analytics_keeps_samples(self):
        self.near(METER, "usage_pause")
        self.arm(CAP)
        self.pass_time(HOUR)
        self.assertEqual(self.backend.sent, [])
        self.assertTrue(self.held())
        self.assertTrue(self.rt.state.usage_samples())


class AnalyticsHomesTests(AnalyticsCase):
    def cli_transcript(self):
        cli = sim.SyntheticDesktopHome(self.sim.home.parent / "antigravity-cli")
        cli.add_conversation(T3)
        path = paths.transcript_full_path(cli.home, T3)
        path.write_bytes(line(self.now[0], input_tokens=7))
        os.utime(path, (self.now[0], self.now[0]))
        with closing(sqlite3.connect(paths.summaries_db(cli.home))) as db:
            db.execute("ALTER TABLE conversation_summaries ADD COLUMN app_data_dir TEXT")
            db.execute("UPDATE conversation_summaries SET app_data_dir='antigravity-cli'")
            db.commit()
        return path

    def test_a_conversation_in_both_stores_counts_each_step_once(self):
        """agy's conversation, opened in the desktop app later: its file there holds the earlier steps too."""
        for cli_first in (True, False):
            with self.subTest(cli_first=cli_first):
                self.prepare(METER)
                start = self.now[0]
                self.cli_transcript()
                if cli_first:
                    self.arm("other_sessions")
                self.arm(CAP)
                self.advance()
                self.assertEqual(self.counted(), 7 if cli_first else 0)
                copied = line(start, input_tokens=7)
                opened = self.transcript(T3, copied)
                if not cli_first:
                    self.arm("other_sessions")
                self.advance()
                self.assertEqual(self.counted(), 7)
                opened.write_bytes(copied + line(self.now[0], input_tokens=3) + line(self.now[0], input_tokens=2))
                os.utime(opened, (self.now[0], self.now[0]))
                self.advance()
                self.assertEqual(self.counted(), 12)
                self.assertTrue(self.rt.arming.disarm("other_sessions", actor="dashboard")["done"])
                with opened.open("ab") as stream:
                    stream.write(line(self.now[0], input_tokens=1))
                self.advance()
                self.assertEqual(self.counted(), 13)

    def test_agys_conversations_wait_while_the_desktops_cannot_be_listed(self):
        self.prepare(METER)
        self.cli_transcript()
        self.transcript(T3, line(self.now[0], input_tokens=7))
        self.arm("other_sessions")
        self.arm(CAP)
        real = tokens.source_for

        def unlisted(home, desktop):
            if home == desktop:
                raise OSError("busy")
            return real(home, desktop)

        with patch.object(tokens, "source_for", unlisted):
            self.advance()
        self.assertEqual(self.counted(), 0)
        self.advance()
        self.assertEqual(self.counted(), 7)

    def counted(self):
        return sum(row["input"] for row in self.rt.state.token_days())

    def test_cli_already_on_when_analytics_is_armed(self):
        self.prepare(METER)
        self.cli_transcript()
        self.arm("other_sessions")
        self.advance()
        self.assertEqual(self.rt.state.token_days(), [])
        self.arm(CAP)
        self.advance()
        self.assertEqual(sum(r["input"] for r in self.rt.state.token_days()), 7)

    def test_cli_included_only_while_other_sessions_is_on(self):
        self.prepare(METER)
        self.transcript(T2, line(self.now[0]))
        path = self.cli_transcript()
        self.arm(CAP)
        self.advance()
        self.assertEqual(sum(r["input"] for r in self.rt.state.token_days()), 10)
        self.arm("other_sessions")
        self.advance()
        self.assertEqual(sum(r["input"] for r in self.rt.state.token_days()), 17)
        self.assertTrue(self.rt.arming.disarm("other_sessions", actor="dashboard")["done"])
        with path.open("ab") as stream:
            stream.write(line(self.now[0], input_tokens=100))
        self.advance()
        self.assertEqual(sum(r["input"] for r in self.rt.state.token_days()), 17)


class PaceTests(unittest.TestCase):
    def test_local_days(self):
        now = 1800000000
        east = lambda at: time.gmtime(at + 13 * 3600)
        self.assertEqual(control.first_day(now, 7, east),
                         time.strftime("%Y-%m-%d", east(now - 6 * 86400)))

    def test_account_changed_samples_and_readings_are_excluded(self):
        from types import SimpleNamespace
        from unittest.mock import Mock
        now = 1800000000
        reset = now + 10800
        row = dict(bucket="gemini", minutes=300, reset_at=reset, read_at=now - 60, used_percent=40)
        state = Mock()
        state.meter.return_value = {("gemini", 300): row}
        state.stamped.side_effect = lambda cap, key: now - 30 if cap == "account_switch" else None
        state.usage_samples.return_value = [dict(bucket="gemini", minutes=300, reset_at=reset,
                                                at=now-900, used_percent=20)]
        runtime = SimpleNamespace(paths=None, state=state)
        self.assertEqual(control._paces(runtime, now), [])
        row["read_at"] = now
        self.assertIsNone(control._paces(runtime, now)[0]["change_hour"])

    def test_each_pool_independent_and_expired_has_no_pace(self):
        now = 1800000000
        reset = now + 10800
        samples = [dict(bucket=pool, minutes=minutes, reset_at=reset, at=now - delta, used_percent=used)
                   for pool, useds in (("gemini", (30, 40, 50)), ("claude_gpt", (45, 45, 45)))
                   for minutes in (300, 10080) for delta, used in zip((1800, 900, 0), useds)]
        for minutes in (300, 10080):
            row = dict(bucket="gemini", minutes=minutes, reset_at=reset, read_at=now, used_percent=50)
            self.assertEqual(analytics.pace(samples, row, now)["eta"], now + 4500)
            self.assertEqual(analytics.pace(samples, row, now)["change_hour"], 20)
            row.update(bucket="claude_gpt", used_percent=45)
            self.assertIsNone(analytics.pace(samples, row, now)["eta"])
            row.update(reset_at=now)
            self.assertIsNone(analytics.pace(samples, row, now)["change_hour"])


class BoundTests(AnalyticsCase):
    def setUp(self):
        super().setUp()
        self.prepare(METER)

    def test_the_journals_pass_drops_what_is_older_than_ninety_days(self):
        state = self.rt.state
        old_day = time.strftime("%Y-%m-%d", time.gmtime(self.now[0] - 100 * 86400))
        new_day = time.strftime("%Y-%m-%d", time.gmtime(self.now[0] - 10 * 86400))
        for key, day, age in (("1" * 16, old_day, 100), ("2" * 16, new_day, 10)):
            state.ingest_file(key, T1, size=1, offset=1, changed_ns=1, days={day: [1, 1, 1, 1, 1]}, project_key=None,
                              at=self.now[0] - age * 86400)
        state.add_samples([{"bucket": "gemini", "window_minutes": 300, "used_percent": 1.0, "reset_at": None}],
                          at=self.now[0] - 100 * 86400)
        with state._transaction() as connection:
            state._prune(connection, self.now[0])
        self.assertEqual([row["day"] for row in state.token_days()], [new_day])
        self.assertEqual(list(state.token_files()), ["2" * 16])
        self.assertEqual(state.usage_samples(), [])

    def test_a_row_of_the_wrong_shape_is_refused(self):
        state = self.rt.state
        for bad in ({"file_key": "nothex"}, {"thread_id": "AAAAAAAA-1111-4111-8111-111111111101"}, {"project_key": "x" * 16},
                    {"days": {"2027-1-1": [1, 1, 1, 1, 1]}}, {"days": {"2027-01-01": [1, 1, 1, -1, 1]}}):
            arguments = dict(file_key="3" * 16, thread_id=T1, size=1, offset=1, changed_ns=1,
                             days={"2027-01-01": [1, 1, 1, 1, 1]}, project_key=None)
            arguments.update(bad)
            with self.subTest(bad=bad), self.assertRaises(StateError):
                state.ingest_file(arguments.pop("file_key"), arguments.pop("thread_id"), **arguments)


class StructureTests(unittest.TestCase):
    """No gate, dispatch or plug answer reads the analytics (E11): only their own modules, the schema and the journal's
    bound name the three tables or import the engine and the reader, and core names none of them."""
    TABLES = re.compile(r"\b(token_days|token_files|usage_samples)\b")
    READERS = re.compile(r"(engine\.analytics|engine import [^\n]*\banalytics\b|codex\.tokens|codex import "
                         r"[^\n]*\btokens\b|from \.analytics import|from \.tokens import)")
    OWN = {"state/analytics.py", "state/schema.py", "state/journal.py", "engine/analytics.py", "control/analytics.py",
           "codex/tokens.py", "engine/tokens.py", "registry.py", "pythoncheck.py"}

    def test_only_the_analytics_own_modules_read_their_tables(self):
        for path in sorted(ADVANCED.rglob("*.py")):
            name = path.relative_to(ADVANCED).as_posix()
            text = path.read_text(encoding="utf-8")
            if name in self.OWN or name == "state/__init__.py" or name == "state/choices.py" or name == "surfaces.py":
                continue
            with self.subTest(name):
                self.assertIsNone(self.TABLES.search(text), "names an analytics table")
                self.assertIsNone(self.READERS.search(text), "imports the analytics")
        core = ac.ROOT / "src" / "antigravity_auto_resume"
        for path in sorted(core.rglob("*.py")):
            with self.subTest(path.relative_to(core).as_posix()):
                self.assertIsNone(self.TABLES.search(path.read_text(encoding="utf-8")))

    def test_the_handle_and_the_bridge_are_the_only_ways_in(self):
        """state/choices.py hands the handle to a capability's view; surfaces.py routes the Dashboard's two commands to
        control/analytics.py - neither reads a table itself."""
        for name in ("state/choices.py", "surfaces.py", "state/__init__.py"):
            with self.subTest(name):
                self.assertIsNone(self.TABLES.search((ADVANCED / name).read_text(encoding="utf-8")))

    def test_existing_usage_samples_accept_both_pools_without_a_version_change(self):
        from antigravity_auto_resume_advanced.state import schema
        with closing(sqlite3.connect(":memory:")) as connection:
            original = next(sql for sql in schema._STATEMENTS_V019 if sql.startswith("CREATE TABLE usage_samples"))
            legacy = original.replace(schema._one_of("bucket", schema.METER_BUCKETS),
                                      schema._one_of("bucket", schema.BUCKETS))
            connection.execute(legacy)
            connection.execute("PRAGMA user_version = 10")
            connection.execute("INSERT INTO usage_samples VALUES ('codex', 300, 1, 1, NULL)")
            schema.widen_pools(connection)
            for pool in ("gemini", "claude_gpt"):
                connection.execute("INSERT INTO usage_samples VALUES (?, 300, 1, 1, NULL)", (pool,))
            self.assertEqual({row[0] for row in connection.execute("SELECT bucket FROM usage_samples")},
                             {"codex", "gemini", "claude_gpt"})
            self.assertEqual(connection.execute("PRAGMA user_version").fetchone()[0], 10)

    def test_no_text_column_holds_anything_but_a_checked_shape(self):
        from antigravity_auto_resume_advanced.state import schema
        connection = sqlite3.connect(":memory:")
        for created in schema._STATEMENTS_V019:
            if any(table in created for table in ("usage_samples", "token_days", "token_files")) \
                    and created.lstrip().upper().startswith("CREATE TABLE"):
                connection.execute(created)
        for table in ("usage_samples", "token_days", "token_files"):
            sql = connection.execute("SELECT sql FROM sqlite_master WHERE name=?", (table,)).fetchone()[0]
            texts = [row[1] for row in connection.execute("PRAGMA table_info(%s)" % table) if row[2].upper() == "TEXT"]
            with self.subTest(table):
                self.assertLessEqual(set(texts), {"bucket", "day", "thread_id", "project_digest", "file_digest"})
                for column in texts:
                    self.assertRegex(sql, r"%s\b[^,]*CHECK" % column, column)
