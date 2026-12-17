"""A list of recoveries reads Antigravity's conversation records once, however many recoveries it holds.

An open Dashboard asks for Pending and History again every few seconds, and each listed recovery carries its conversation's
name. Asking for the names one at a time opened `conversation_summaries.db` again for every saved recovery: with 150 of them
one refresh opened it 150 times a list. The names come from one read of it now, and are the ones asked for singly.
"""
from __future__ import annotations

from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import patch
from uuid import UUID

from antigravity_auto_resume import config
from antigravity_auto_resume.antigravity import AntigravitySource, history, paths as desktop
from antigravity_auto_resume.control import Control
from antigravity_auto_resume.store import Store
from test_antigravity_engine import SyntheticDesktopHome

RECOVERIES = 150


def conversation(number: int) -> str:
    return str(UUID(int=number + 1, version=4))


class NamesReadOnceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.folder.cleanup)
        root = Path(cls.folder.name)
        sim = SyntheticDesktopHome(root / "desktop")
        for number in range(3):
            sim.add_conversation(conversation(number), title="Conversation %d" % number,
                                 workspace_uris="file:///C:/work/project-%d" % number)
        cls.source = AntigravitySource(sim.home, product_home=root)
        cls.paths = config.Paths(root / "product")
        cls.paths.ensure()
        key = desktop.record_home_key(sim.home)
        with Store(cls.paths.state_dir) as store:
            for number in range(RECOVERIES):
                # Conversations 0 to 2 are here, the third one's records are another home's, and 3 is gone.
                where = number % 4
                at = time.time() - 60
                store.register({
                    "interruption_id": "rec-%04d" % number, "thread_id": conversation(where),
                    "turn_id": str(UUID(int=10_000 + number, version=4)), "started_at": at - 30, "completed_at": at,
                    "ordinal": number, "reset_at": at + 3600, "limit_type": "usage_limit", "uncertain": False,
                }, at + 1, home_key="0" * 64 if where == 2 else key)

    def listed(self, read):
        reads = []
        real = history.list_conversations

        def counted(*args, **kwargs):
            reads.append(args)
            return real(*args, **kwargs)
        with patch.object(history, "list_conversations", counted):
            rows = read(Control(self.paths))
        return rows, len(reads)

    def test_each_list_reads_the_records_once(self):
        for name, read in (("pending", lambda control: control.list_pending(source=self.source)),
                           ("history", lambda control: control.history(source=self.source))):
            with self.subTest(list=name):
                rows, reads = self.listed(read)
                self.assertEqual(len(rows), RECOVERIES)
                self.assertEqual(reads, 1)

    def test_the_names_are_the_ones_asked_for_singly(self):
        rows, _reads = self.listed(lambda control: control.list_pending(source=self.source))
        for row in rows[:8]:
            here = row["thread_id"] != conversation(2)
            alone = self.source.identity(row["thread_id"]) if here else {"name": None, "project": None}
            self.assertEqual((row["name"], row["project"]), (alone["name"], alone["project"]), row["thread_id"])
        self.assertEqual({row["name"] for row in rows}, {"Conversation 0", "Conversation 1", None})

    def test_records_that_cannot_be_read_cost_the_names_alone(self):
        with patch.object(history, "list_conversations", side_effect=OSError("in use")) as read:
            rows = Control(self.paths).list_pending(source=self.source)
        self.assertEqual(read.call_count, 1)
        self.assertEqual(len(rows), RECOVERIES)
        self.assertEqual({row["name"] for row in rows}, {None})


if __name__ == "__main__":
    unittest.main()
