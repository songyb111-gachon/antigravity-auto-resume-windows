"""This PC's own compatibility report (ownreport/), as the Dashboard and the diagnostics export get it.

Held here, in the standard edition and with nothing of the advanced one on the path: the report lists every
Antigravity Desktop version the product's own log names (and the one in use now), newest first, each with its
body and the project's count of it (worked, failed, neither, both); its SHA-256 is of the very text shown;
nothing is written beside the records it reads, Antigravity's conversation files are never opened, and a home
that held the advanced edition's state counts no claimed record it cannot tell apart; the bridge answers
`own-report` and the export carries the report whole.

The homes are made on disk in a temporary folder, by core's own schema code, with log lines exactly as
compat/desktopdata.py writes them; the Desktop and `agy` probes are handed in through the reader's `view`
seam, so this machine's Antigravity is never asked. The made-up person is ExampleUser.
"""
from __future__ import annotations

import calendar
import hashlib
import json
from pathlib import Path
import sqlite3
import sys
import tempfile
import time
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
for entry in (ROOT / "src", ROOT / "tests"):
    if str(entry) not in sys.path:
        sys.path.insert(0, str(entry))

from antigravity_auto_resume import config, controlcli, diagnostics, ownreport  # noqa: E402
from antigravity_auto_resume.ownreport import document, evidence, reading  # noqa: E402
from antigravity_auto_resume.store import Store  # noqa: E402

ENGINE = "2.38.0"
OLDER = "2.37.0"
AGY = "1.5.30"
PASSED = json.dumps({name: ["PASS", "ok"] for name in ("consent", "engine_compatible", "identity",
                                                       "thread_available", "usage")})


def dec(day, hour=8, minute=0) -> float:
    return float(calendar.timegm((2026, 12, day, hour, minute, 0)))


def key(number):
    return hashlib.sha256(b"own %d" % number).hexdigest()


def uuid_of(number, kind=1):
    return "0a1b2c3d-%04d-7000-8000-%012d" % (kind, number)


def record(number, day, **fields):
    """A usage limit found on December `day`, sent, delivered and seen recovered, unless `fields` say otherwise."""
    found = dec(day, 9)
    row = {"interruption_id": key(number), "thread_id": uuid_of(number), "turn_id": uuid_of(number, 2),
           "category": "usage_limit", "state": "recovered", "last_error": "progress_observed",
           "detected_at": found, "submitted_at": found + 1800, "resumed_at": found + 1800, "outcome_at": found + 3600,
           "recovery_turn_id": uuid_of(number, 3), "recovery_turn_status": "completed", "gate_eval": PASSED,
           "reset_at": found + 900, "limit_type": "unknown", "history_hidden_at": None,
           "recovery_client_id": None, "last_claim_at": found + 1800}
    row.update(fields)
    return row


def compat_line(when, version, word="COMPATIBLE", source="running app"):
    """A log line exactly as compat/desktopdata.py DesktopVerdict writes it."""
    return ("[%s] compatibility: %s for Desktop %s (%s; data bundled #1)"
            % (time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(when)), word, version, source))


# OLDER from the 10th, ENGINE from the 20th; the last line names ENGINE, the version in use now.
LOG = [compat_line(dec(10), OLDER), compat_line(dec(15), OLDER), compat_line(dec(20), ENGINE),
       compat_line(dec(28), ENGINE)]
ROWS = [record(1, 11),                                                  # OLDER: worked
        record(2, 12, state="recovery_turn_failed", last_error="recovery_turn_failed"),   # OLDER: failed too
        record(3, 21),                                                  # ENGINE: worked
        record(4, 22, state="waiting_reset", resumed_at=None, outcome_at=None, submitted_at=None,
               last_claim_at=None),                                     # ENGINE: not delivered
        record(5, 23, history_hidden_at=dec(25))]                       # hidden with Clear history


def view(version=ENGINE, compatibility="COMPATIBLE", agy_version=AGY, relay_reachable=True):
    return lambda: {"version": version, "compatibility": compatibility, "agy_version": agy_version,
                    "relay_reachable": relay_reachable}


class Home:
    def __init__(self, rows=ROWS, log=LOG, *, state=True, advanced=False):
        self.temporary = tempfile.TemporaryDirectory(prefix="own-report-")
        self.root = Path(self.temporary.name)
        self.paths = config.Paths(self.root / "product")
        self.paths.state_dir.mkdir(parents=True)
        self.paths.logs_dir.mkdir()
        if state:
            db = sqlite3.connect(self.paths.state_dir / "state.sqlite")
            try:
                Store._create_schema(db)
                info = list(db.execute("PRAGMA table_info(interruptions)"))
                for row in rows:
                    values = dict(row)
                    for _cid, name, kind, notnull, default, _pk in info:
                        if name not in values and notnull and default is None:
                            values[name] = "x" if kind.upper() == "TEXT" else 0
                    names = [name for _cid, name, *_rest in info if name in values]
                    db.execute("INSERT INTO interruptions (%s) VALUES (%s)"
                               % (", ".join(names), ", ".join("?" * len(names))), [values[name] for name in names])
                db.commit()
            finally:
                db.close()
        if log is not None:
            (self.paths.logs_dir / "auto-resume.log").write_text("\n".join(log) + "\n", encoding="utf-8")
        if advanced:
            # The advanced edition's folder as that edition leaves it: its marker, and a file core does not name.
            self.paths.advanced_dir.mkdir()
            (self.paths.advanced_dir / config.OWNER_MARKER).write_text(config.OWNER_TEXT, encoding="utf-8")
            (self.paths.advanced_dir / "something.sqlite").write_bytes(b"")

    def close(self):
        self.temporary.cleanup()

    def snapshot(self):
        return {path.relative_to(self.root).as_posix(): (path.stat().st_size, path.stat().st_mtime_ns)
                if path.is_file() else "folder" for path in sorted(self.root.rglob("*"))}


class Case(unittest.TestCase):
    def home(self, *args, **kwargs):
        home = Home(*args, **kwargs)
        self.addCleanup(home.close)
        return home

    def written(self, home, version=ENGINE, agy_version=AGY):
        return ownreport.write(home.paths, now=dec(30, 12), view=view(version, agy_version=agy_version))


class ReportTests(Case):
    def test_every_version_the_log_names_is_listed_newest_first_and_counted_by_the_projects_rule(self):
        found = self.written(self.home())
        self.assertEqual([entry["antigravity_version"] for entry in found["versions"]], [ENGINE, OLDER])
        on_engine, on_older = found["versions"]
        self.assertEqual((on_engine["records"], on_engine["delivered"]), (2, 1))
        self.assertEqual((on_engine["worked"], on_engine["failed"], on_engine["neither"], on_engine["both"]),
                         (True, False, False, False))
        self.assertEqual((on_older["records"], on_older["delivered"]), (2, 2))
        self.assertEqual((on_older["worked"], on_older["failed"], on_older["neither"], on_older["both"]),
                         (True, True, False, True))
        self.assertEqual(found["left_out"]["hidden"], 1)
        self.assertEqual(found["engine"], {"current": ENGINE, "from": "desktop_view", "agy": AGY})

    def test_the_sha256_is_of_the_text_shown_and_the_text_passes_its_own_check(self):
        found = self.written(self.home())
        raw = found["text"].encode("ascii")
        self.assertEqual(found["sha256"], hashlib.sha256(raw).hexdigest())
        self.assertEqual(found["bytes"], len(raw))
        made = json.loads(found["text"])
        self.assertEqual(document.check(made), raw)
        self.assertEqual(made["format"], document.FORMAT)
        self.assertEqual(made["rule"], document.RULE)

    def test_each_body_holds_only_measured_capabilities_and_no_progress_counts(self):
        home = self.home()
        made = json.loads(self.written(home)["text"])
        for entry in made["versions"]:
            with self.subTest(entry["antigravity_version"]):
                self.assertEqual(tuple(entry["body"]), document.BODY_KEYS)
                self.assertEqual(entry["counted"], evidence.graded(entry["body"]["records"]))
                self.assertTrue(all(row["progress_items"] is None for row in entry["body"]["records"]))
                # usage_reset_hint is confirmed from reset_at without needing a Codex limit_type prefix.
                self.assertGreater(entry["body"]["capabilities"]["usage_reset_hint"]["confirmed"], 0)
        self.assertIn("engine_present", made["versions"][0]["body"]["local_checks"]["covers"])

    def test_it_names_nobody_and_nothing_of_this_pc(self):
        text = self.written(self.home())["text"]
        for row in ROWS:
            for name in ("interruption_id", "thread_id", "turn_id", "recovery_turn_id"):
                self.assertNotIn(row[name], text)
        for word in ("ExampleUser", "github_login", "Users", "\\\\", "C:", "codex"):
            self.assertNotIn(word.lower(), text.lower())

    def test_reading_writes_nothing_beside_the_records(self):
        home = self.home()
        before = home.snapshot()
        self.written(home)
        self.assertEqual(home.snapshot(), before)

    def test_a_home_that_held_the_advanced_editions_state_counts_no_claimed_record_it_cannot_tell_apart(self):
        found = self.written(self.home(advanced=True))
        # Every record but the one never claimed is left out: the ledger that would tell them apart is not read here.
        self.assertEqual(found["left_out"]["beyond_reach"], 3)
        self.assertEqual([entry["records"] for entry in found["versions"]], [1, 0])
        self.assertEqual(self.written(self.home())["left_out"]["beyond_reach"], 0)

    def test_another_route_is_told_by_the_states_own_marks(self):
        from antigravity_auto_resume.domain import ids
        rows = ROWS + [record(6, 24, recovery_client_id=str(ids.continuation_client_id(key(6))))]
        self.assertEqual(self.written(self.home(rows))["left_out"]["another_route"], 1)

    def test_a_version_with_more_records_than_a_report_holds_is_said_and_not_written(self):
        with mock.patch.object(evidence, "MAX_RECORDS", 1):
            found = self.written(self.home())
        self.assertEqual([entry["refusal"] for entry in found["versions"]], ["too_many_records"] * 2)
        made = json.loads(found["text"])
        self.assertTrue(all(entry["body"] is None and entry["counted"] is None for entry in made["versions"]))


class RefusalTests(Case):
    def test_no_records_and_no_engine_are_refusals_by_code(self):
        self.assertEqual(self.written(self.home(state=False)), {"refusal": "no_state"})
        home = self.home(log=None)
        self.assertEqual(ownreport.write(home.paths, view=lambda: {"version": None, "compatibility": "UNKNOWN",
                                                                   "agy_version": None}),
                         {"refusal": "no_engine_version"})

    def test_with_no_desktop_probe_the_log_names_the_version(self):
        home = self.home()
        found = ownreport.write(home.paths, now=dec(30, 12),
                                view=lambda: {"version": None, "compatibility": "UNKNOWN", "agy_version": None})
        self.assertEqual(found["engine"], {"current": ENGINE, "from": "log", "agy": None})


class SelfCheckTests(Case):
    def test_anything_but_the_format_is_a_fault(self):
        made = json.loads(self.written(self.home())["text"])
        broken = [("an extra key", lambda d: d.update(extra=1)),
                  ("a sentence changed", lambda d: d.update(note="hello")),
                  ("a count changed", lambda d: d["versions"][0]["counted"].update(worked=False)),
                  ("a word not the product's", lambda d: d["versions"][0]["body"]["records"][0].update(state="x y")),
                  ("a version twice", lambda d: d["versions"].append(d["versions"][0])),
                  ("a non-null progress_items", lambda d: d["versions"][0]["body"]["records"][0].update(progress_items={}))]
        for name, change in broken:
            with self.subTest(name):
                copy = json.loads(json.dumps(made))
                change(copy)
                with self.assertRaises(document.DocumentError):
                    document.check(copy)


class SourceTests(unittest.TestCase):
    def test_antigravity_and_codex_conversation_files_are_never_opened(self):
        """B17: the Dashboard's bridge never imports conversation readers; the report reads only this product's files."""
        import srcscan
        paths = srcscan.files_of("antigravity_auto_resume.ownreport")
        self.assertEqual(len(paths), 4)
        for path in paths:
            source = srcscan.read(path)
            with self.subTest(srcscan.relative(path)):
                for word in ("AntigravitySource", "antigravity.history", "antigravity.transcript",
                             "antigravity.source", "conversation_summaries", "transcript_full",
                             "LocalSource", "codex.history", "codex.schema", "thread_items",
                             "codex_home", "_db("):
                    self.assertNotIn(word, source)
                self.assertNotIn("antigravity_auto_resume_advanced", source)
                self.assertNotIn("codex_auto_resume_advanced", source)


class SurfaceTests(Case):
    def test_the_bridge_answers_own_report(self):
        self.assertIn("own-report", controlcli.PLAIN)
        home = self.home()
        control = mock.Mock()
        control.paths = home.paths
        with mock.patch.object(reading, "desktop_view", lambda paths: view()()):
            reply = controlcli.dispatch(control, "own-report", {})
        self.assertTrue(reply["ok"])
        self.assertEqual([entry["antigravity_version"] for entry in reply["result"]["versions"]], [ENGINE, OLDER])

    def test_the_diagnostics_export_carries_the_report_whole(self):
        home = self.home()
        report = ownreport.for_bundle(home.paths)
        with mock.patch.object(reading, "desktop_view", lambda paths: view()()):
            carried = report()
        made = carried["report"]
        self.assertEqual(carried["sha256"], hashlib.sha256(document.encode(made)).hexdigest())
        self.assertEqual(carried["bytes"], len(document.encode(made)))
        control = mock.MagicMock()
        control.paths = home.paths
        control.get_settings.return_value = {}
        control.plug.surface.return_value = diagnostics.DEFER
        bundle = diagnostics.collect(control, now=dec(30), report=lambda: carried)
        self.assertEqual(bundle["compatibility_report"], carried)
        self.assertNotIn("compatibility_report", diagnostics.collect(control, now=dec(30)))
        failing = diagnostics.collect(control, now=dec(30), report=lambda: 1 / 0)
        self.assertEqual(failing["compatibility_report"], {"error": "ZeroDivisionError"})

    def test_both_export_routes_ask_for_it(self):
        for name in ("controlcli.py", "commands/install.py"):
            source = (ROOT / "src" / "antigravity_auto_resume" / name).read_text(encoding="utf-8")
            with self.subTest(name):
                self.assertIn("report=ownreport.for_bundle(", source)


if __name__ == "__main__":
    unittest.main()
