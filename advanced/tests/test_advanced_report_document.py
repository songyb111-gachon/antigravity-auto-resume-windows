"""The compatibility report as a file (report/document.py): the reader's body in codex-compat-reporter's
envelope, naming this product as its writer, and the self-check every report passes.

The homes are reportfixtures'; golden/report/ holds, beside each body, the envelope 1.5.0's own
`build` wrote around it (its keys in order, the format, the attribution, the note). The project's own
reader of an arriving report is codex_community_report.py (Codex Auto Resume's, frozen), and every
document here passes it.
"""
from __future__ import annotations

import ast
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import sys
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import reportfixtures as fixtures  # noqa: E402

from antigravity_auto_resume.ownreport import evidence, document as own, reading as records
from tests import test_own_report as desktop  # noqa: E402
from antigravity_auto_resume_advanced.report import document  # noqa: E402
from antigravity_auto_resume_advanced.report.document import DocumentError, DocumentRefusal  # noqa: E402

GOLDEN = HERE / "golden" / "report"
VERSION = "0.1.1"
WINDOWS = "10.0.26200"


def receiver():
    spec = importlib.util.spec_from_file_location("community_report_for_document_tests",
                                                  fixtures.ROOT / "build" / "community_report.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def body(name) -> dict:
    # Vary the real standard reader's state, including an empty installation.
    home = desktop.Home(rows=[] if name == "state4_empty" else desktop.ROWS)
    try:
        return own.assemble(records.read_all(home.paths, view=desktop.view()), product_version=VERSION,
                            windows=WINDOWS, now=desktop.dec(30, 12))
    finally:
        home.close()


def made(found, login=fixtures.LOGIN, **options) -> dict:
    if options:
        found = dict(found, **options)
    return document.assemble(found, login)


class AssemblyTests(unittest.TestCase):
    def test_it_uses_the_standard_report_body_word_for_word(self):
        for name in ("desktop_records", "state4_empty"):
            with self.subTest(name):
                source = body(name)
                written = made(source)
                entry = next(item for item in source["versions"] if item["antigravity_version"] == desktop.ENGINE)
                for field, value in entry["body"].items():
                    self.assertEqual(written[field], value)
                self.assertEqual(list(written), list(document.TOP_KEYS))
                self.assertEqual(written["recorded_at"], source["recorded_at"])
                self.assertEqual(written["reporter"], {"github_login": "ExampleUser", "tool": "antigravity-auto-resume",
                                                       "tool_version": VERSION, "product_version": VERSION,
                                                       "windows": WINDOWS})

    def test_the_project_takes_every_one_as_it_is(self):
        project = receiver()
        for name in ("desktop_records", "state4_empty"):
            with self.subTest(name):
                raw = document.check(made(body(name)))
                report, refused, recomputed = project.inspect(raw, author=fixtures.LOGIN, now=desktop.dec(30, 12) + 60)
                self.assertEqual((refused, recomputed), ([], []))
                self.assertEqual(raw, project.encode(report))

    def test_this_repository_refuses_the_old_codex_format(self):
        changed = made(body("desktop_records"))
        changed["format"] = "codex-auto-resume-compat-evidence/1"
        self.assertTrue(receiver().inspect(document.encode(changed), now=desktop.dec(30, 12) + 60)[1])

    def test_the_bytes_are_ascii_two_space_json_with_one_newline(self):
        written = made(body("state4_ledger2"))
        raw = document.encode(written)
        self.assertTrue(raw.isascii() and raw.endswith(b"}\n") and not raw.endswith(b"\n\n"))
        self.assertEqual(raw, (json.dumps(written, indent=2, ensure_ascii=True) + "\n").encode("ascii"))
        self.assertEqual(document.check(written), raw)
        self.assertEqual(hashlib.sha256(document.check(written)).hexdigest(), hashlib.sha256(raw).hexdigest())

    def test_the_product_version_and_windows_are_this_installations_own(self):
        from antigravity_auto_resume import config
        if sys.platform != "win32" or config.version() == "unknown":
            self.skipTest("an installation's own version, on Windows")
        written = document.assemble(dict(body("state4_empty"), product_version=config.version(), windows=own.windows_version()), fixtures.LOGIN)
        self.assertEqual(written["reporter"]["product_version"], config.version())
        version = sys.getwindowsversion()
        self.assertEqual(written["reporter"]["windows"], "%d.%d.%d" % (version.major, version.minor, version.build))

    def test_platform_is_never_asked(self):
        """It can start a console program to answer (tests/test_no_console_windows.py)."""
        tree = ast.parse((fixtures.ROOT / "advanced" / "src" / "antigravity_auto_resume_advanced" / "report"
                          / "document.py").read_text(encoding="utf-8"))
        imported = {alias.name for node in ast.walk(tree) if isinstance(node, ast.Import) for alias in node.names}
        imported |= {node.module for node in ast.walk(tree) if isinstance(node, ast.ImportFrom) and node.module}
        self.assertNotIn("platform", imported)


class LoginTests(unittest.TestCase):
    def test_only_a_login_the_project_can_file_under(self):
        found = body("state4_empty")
        for login, code in (("-bad-", DocumentRefusal.LOGIN_INVALID), ("", DocumentRefusal.LOGIN_INVALID),
                            ("a" * 40, DocumentRefusal.LOGIN_INVALID), ("two words", DocumentRefusal.LOGIN_INVALID),
                            (None, DocumentRefusal.LOGIN_INVALID), ("dou--ble", DocumentRefusal.LOGIN_INVALID),
                            ("nul", DocumentRefusal.LOGIN_RESERVED), ("COM1", DocumentRefusal.LOGIN_RESERVED),
                            ("songyb111-gachon", DocumentRefusal.LOGIN_OWNER),
                            ("SongYB111-Gachon", DocumentRefusal.LOGIN_OWNER)):
            with self.subTest(login=login):
                with self.assertRaises(document.DocumentRefused) as raised:
                    made(found, login)
                self.assertEqual(raised.exception.code, code)
                self.assertEqual(raised.exception.args, (str(code),))
        for login in ("ExampleUser", "a", "a-b", "com10", "x" * 39):
            self.assertEqual(made(found, login)["reporter"]["github_login"], login)


class SelfCheckTests(unittest.TestCase):
    def setUp(self):
        self.written = made(body("state4_ledger2"))

    def changed(self, change):
        broken = copy.deepcopy(self.written)
        change(broken)
        return broken

    def test_more_than_the_project_takes_is_refused(self):
        many = self.changed(lambda report: report.update(records=report["records"][:1] * (evidence.MAX_RECORDS + 1)))
        with self.assertRaises(document.DocumentRefused) as raised:
            document.check(many)
        self.assertEqual(raised.exception.code, DocumentRefusal.TOO_MANY_RECORDS)
        with mock.patch.object(document, "MAX_BYTES", len(document.encode(self.written)) - 1):
            with self.assertRaises(document.DocumentRefused) as raised:
                document.check(self.written)
        self.assertEqual(raised.exception.code, DocumentRefusal.TOO_LARGE)

    def test_anything_but_the_format_exactly_is_a_fault(self):
        faults = [
            lambda r: r.update(extra=1),
            lambda r: r.pop("note"),
            lambda r: r.update(note="Sent by me"),
            lambda r: r.update(format="codex-auto-resume-compat-evidence/2"),
            lambda r: r.update(antigravity_version="00.158.0"),
            lambda r: r.update(verdict="GREAT"),
            lambda r: r.update(recorded_at="yesterday"),
            lambda r: r["reporter"].update(tool="codex-compat-reporter"),
            lambda r: r["reporter"].update(tool_version="1.5.0"),
            lambda r: r["reporter"].update(windows="6.1.7601"),
            lambda r: r["reporter"].update(product_version="C:\\Users\\ExampleUser"),
            lambda r: r["reporter"].update(machine="x"),
            lambda r: r["attribution"].update(window=["a", "b"]),
            lambda r: r["local_checks"].update(covers=["queue_withdraw"]),
            lambda r: r["records"][0].update(state="C:\\Users\\ExampleUser\\secret.txt"),
            lambda r: r["records"][0].update(reason="Hello, world"),
            lambda r: r["records"][0].update(detected_at=1790000000),
            lambda r: r["records"][0].update(gates_passed=True),
            lambda r: r["records"][0].update(text="a private sentence"),
            lambda r: r["records"][0].update(progress_items={"agentMessage": 1}),
            lambda r: r["capabilities"].pop(next(iter(r["capabilities"]))),
            lambda r: r["capabilities"][next(iter(r["capabilities"]))].update(level="GREAT"),
            lambda r: r["capabilities"][next(iter(r["capabilities"]))].update(confirmed=-1),
        ]
        for number, change in enumerate(faults):
            with self.subTest(number):
                with self.assertRaises(DocumentError) as raised:
                    document.check(self.changed(change))
                for leak in ("ExampleUser", "secret", "Hello", "private"):
                    self.assertNotIn(leak, str(raised.exception))

    def test_the_envelope_matches_this_projects_submission_format(self):
        project = receiver()
        self.assertEqual((document.FORMAT, document.MAX_BYTES, document.TOOL),
                         (project.FORMAT, project.MAX_BYTES, project.TOOL))
        self.assertEqual(document.RULE, own.RULE)
        self.assertEqual(document.LOGIN.pattern, r"\A%s\Z" % project.LOGIN.pattern)

    def test_the_closed_words_keep_the_editions_rule(self):
        for member in DocumentRefusal:
            self.assertEqual(member.name, member.value.upper())
        self.assertEqual(DocumentRefusal.TOO_MANY_RECORDS.value, records.ReadRefusal.TOO_MANY_RECORDS.value,
                         "one word for one refusal, whoever finds it")


if __name__ == "__main__":
    unittest.main()
