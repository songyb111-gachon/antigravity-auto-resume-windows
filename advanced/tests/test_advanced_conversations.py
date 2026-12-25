# ADVANCED-EDITION-CODE: in the advanced edition's tree, never the standard one's.
"""Find a conversation's bridge command (v0.6.20, issue #50): advanced-conversations answers the person's own conversations
in Antigravity, with their names, newest first, at most 200 - no subagent's, none archived, ended or made by the app for
itself, none the person switched off for recovery, and nothing of what a conversation says. Read-only, the Dashboard's
alone.

Held against a made-up desktop home and this edition's real bridge, as the installed product runs it, in a home of its own.
"""
from __future__ import annotations

import contextlib
import hashlib
import io
import json
from pathlib import Path
import sqlite3
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

import advancedcase as ac  # noqa: E402
from antigravity_auto_resume import control, controlcli  # noqa: E402
from antigravity_auto_resume.store import Store  # noqa: E402
from antigravity_auto_resume_advanced import surfaces  # noqa: E402
from antigravity_auto_resume_advanced.control import conversations  # noqa: E402
from antigravity_auto_resume_advanced.plug import AdvancedPlug  # noqa: E402
from antigravity_auto_resume_advanced.vocabulary import BridgeCommand, Refusal  # noqa: E402
from tests.test_antigravity_errors import _field  # noqa: E402

PRIVATE = "SENTINEL-the-blue-heron-plan"
COLUMNS = ("conversation_id", "parent_conversation_id", "nesting_depth", "status", "step_count",
           "last_user_input_step_index", "not_fully_idle", "killed", "title", "workspace_uris", "last_modified_time",
           "raw_summary")
WHERE = "antigravity_auto_resume_advanced.engine.tokens.watched_homes"


def thread(number) -> str:
    return "0a1b2c3d-%04d-4000-8000-%012d" % (number, number)


class ConversationsCase(ac.AdvancedCase):
    def setUp(self):
        super().setUp()
        self.paths.ensure()
        self.advanced = AdvancedPlug(self.paths, desktop=True, clock=lambda: ac.NOW)
        self.addCleanup(lambda: self.advanced.runtime.state.close())
        self.control = control.Control(self.paths, plug=self.advanced)
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.home = Path(folder.name)
        self.database = self.home / "conversation_summaries.db"
        with self.opened() as db:
            db.execute("CREATE TABLE conversation_summaries (%s)" % ", ".join(COLUMNS))
        patcher = patch(WHERE, return_value=[self.home])
        patcher.start()
        self.addCleanup(patcher.stop)

    @contextlib.contextmanager
    def opened(self):
        """A connection to the made-up store, committed and closed (an open file cannot be removed)."""
        connection = sqlite3.connect(self.database)
        try:
            yield connection
            connection.commit()
        finally:
            connection.close()

    def bridge(self, command="advanced-conversations", argument=None):
        request = {"id": 1, "command": command, "argument": argument or {}}
        out = io.StringIO()
        controlcli.serve(self.control, io.StringIO(json.dumps(request) + "\n"), out)
        return json.loads(out.getvalue())["reply"]["result"]

    def add(self, number, name, **row):
        """One conversation, the later the higher its number; `row` changes what its summary says."""
        values = dict({"conversation_id": thread(number), "parent_conversation_id": "", "nesting_depth": 0, "status": "IDLE",
                       "step_count": 2, "last_user_input_step_index": 0, "not_fully_idle": 0, "killed": 0, "title": name,
                       "workspace_uris": None, "last_modified_time": "2026-12-20T00:%02d:%02dZ" % divmod(number, 60),
                       "raw_summary": _field(5, 1) + _field(22, 4)}, **row)
        with self.opened() as db:
            db.execute("INSERT INTO conversation_summaries VALUES (%s)" % ",".join("?" for _ in COLUMNS),
                       [values[column] for column in COLUMNS])

    def named(self):
        return [(each["thread_id"], each["name"]) for each in self.bridge()["conversations"]]


class AnswerTests(ConversationsCase):
    def test_own_conversations_with_their_names_newest_first(self):
        """Fails where the command does not pass in the installed product: every search said it could not read the list."""
        for number, name in ((1, "Release notes"), (3, "Korean words"), (2, "Fix the tray")):
            self.add(number, name)
        answer = self.bridge()
        self.assertEqual((answer["done"], answer["refusal"], answer["limit"]), (True, None, 200))
        self.assertEqual(self.named(), [(thread(3), "Korean words"), (thread(2), "Fix the tray"),
                                        (thread(1), "Release notes")], "the last written first")
        self.assertEqual(sorted(answer["conversations"][0]), ["name", "thread_id"], "an id and a name, nothing more")

    def test_only_a_persons_own_conversations(self):
        self.add(1, "Mine")
        self.add(2, "A subagent", parent_conversation_id=thread(1), nesting_depth=1)
        self.add(3, "Ended", killed=1)
        self.add(4, "Archived", raw_summary=_field(5, 1) + _field(15, _field(4, 1)))
        self.add(5, "A side question", raw_summary=_field(5, 1) + _field(22, 22))
        self.add(6, "A commit message", raw_summary=_field(5, 1) + _field(22, 23))
        self.add(7, "Hidden by the app", raw_summary=_field(17, _field(12, _field(3, 1))))
        self.add(8, "Starred", raw_summary=_field(5, 1) + _field(15, _field(6, 1)) + _field(17, _field(3, "x")))
        self.add(9, "No summary", raw_summary=None)
        self.add(10, "Not a summary", raw_summary=b"\xff\xff\xff")
        self.assertEqual([name for _, name in self.named()], ["Not a summary", "No summary", "Starred", "Mine"])

    def test_one_without_a_name_is_called_by_its_folder_or_its_id(self):
        self.add(1, None, workspace_uris=json.dumps(["file:///c:/Work/heron"]))
        self.add(2, None)
        self.assertEqual([name for _, name in self.named()], [thread(2), "heron"])

    def test_a_conversation_switched_off_is_not_offered_and_takes_no_place(self):
        """Per-conversation consent: it is core's, read before the count is made."""
        for number in range(1, 4):
            self.add(number, "Conversation %d" % number)
        with Store(self.paths.state_dir) as store:
            store.set_thread_enabled(thread(2), False)
        with patch.object(conversations, "LIMIT", 2):
            self.assertEqual([name for _, name in self.named()], ["Conversation 3", "Conversation 1"],
                             "the one off took no place of the two offered")

    def test_at_most_two_hundred(self):
        for number in range(1, 206):
            self.add(number, "Name %d" % number)
        found = self.bridge()["conversations"]
        self.assertEqual((len(found), found[0]["name"], conversations.LIMIT), (200, "Name 205", 200))

    def test_nothing_of_a_conversations_text_is_answered_and_nothing_is_written(self):
        self.add(1, "Named", raw_summary=_field(1, PRIVATE) + _field(5, 1))
        before = hashlib.sha256(self.database.read_bytes()).hexdigest()
        answer = self.bridge()
        self.assertEqual(len(answer["conversations"]), 1)
        self.assertNotIn(PRIVATE, json.dumps(answer))
        self.assertEqual(hashlib.sha256(self.database.read_bytes()).hexdigest(), before, "read-only")

    def test_no_antigravity_here_is_a_refusal_not_a_guess(self):
        with patch(WHERE, return_value=[]):
            answer = self.bridge()
        self.assertEqual((answer["done"], answer["refusal"]), (False, Refusal.STATE_UNAVAILABLE))

    def test_it_takes_no_argument_and_no_mcp_tool_reaches_it(self):
        self.assertEqual(surfaces.ARGUMENTS[BridgeCommand.ADVANCED_CONVERSATIONS], frozenset())
        self.assertEqual(self.bridge("advanced-conversations", {"thread_id": thread(1)})["refusal"],
                         Refusal.INVALID_REQUEST)
        self.assertNotIn("conversations", json.dumps(sorted(str(name) for name in getattr(surfaces, "MCP_TOOLS", ()))))


if __name__ == "__main__":
    unittest.main()
