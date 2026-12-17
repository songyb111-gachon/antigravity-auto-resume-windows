"""The state connection keeps at most 256 KB of the state file in memory, and locks no reader out any sooner for it.

SQLite's default page cache is 2 MiB and grows with the file up to it: memory the watcher holds for as long as it runs. Its
spill point - where a large write takes the exclusive lock before it commits - follows the cache's size unless it is set, so
it is set to where the default cache has it.
"""
from __future__ import annotations

from contextlib import closing
from pathlib import Path
import sqlite3
import tempfile
import unittest

from antigravity_auto_resume.store import Store
from antigravity_auto_resume.store.session import cap_page_cache


class PageCacheTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def test_the_store_caps_its_cache_at_256_kib(self):
        with Store(self.root / "state") as store:
            self.assertEqual(store._connection.execute("PRAGMA cache_size").fetchone()[0], -256)

    def spills_at(self, cap) -> int:
        """The changed pages at which a second connection is locked out of the file an open write is changing."""
        path = self.root / ("capped.db" if cap else "default.db")
        with closing(sqlite3.connect(path, isolation_level=None)) as writer, \
                closing(sqlite3.connect(path, timeout=0, isolation_level=None)) as reader:
            if cap:
                cap_page_cache(writer)
            writer.execute("CREATE TABLE filled (value BLOB)")
            writer.execute("BEGIN IMMEDIATE")
            for pages in range(1, 1200):
                writer.execute("INSERT INTO filled VALUES (zeroblob(4000))")
                try:
                    reader.execute("SELECT count(*) FROM filled").fetchone()
                except sqlite3.OperationalError:
                    writer.execute("ROLLBACK")
                    return pages
            writer.execute("ROLLBACK")
        self.fail("the write never spilled")

    def test_a_large_write_locks_readers_out_no_sooner_than_the_default_cache_does(self):
        self.assertAlmostEqual(self.spills_at(True), self.spills_at(False), delta=4)


if __name__ == "__main__":
    unittest.main()
