"""Bounded reads of synthetic Antigravity transcripts."""
import json
import os
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import patch

from antigravity_auto_resume.antigravity import paths
from antigravity_auto_resume_advanced.engine import tokens
from tests.test_antigravity_engine import SyntheticDesktopHome, CONV_GEMINI, CONV_CLAUDE, _iso

NOW = 1800000000
PRIVATE = "unique-private-transcript-sentinel"


def line(at=NOW, **changes):
    row = dict(type="PLANNER_RESPONSE", source="MODEL", created_at=_iso(at),
               input_tokens=10, cache_read_tokens=20, output_tokens=30, content=PRIVATE,
               thinking=PRIVATE, tool_calls=[{"text": PRIVATE}], model=PRIVATE)
    row.update(changes)
    return json.dumps(row).encode("utf-8") + b"\n"


def known(read):
    return dict(thread_id=read.thread_id, size=read.size, offset=read.offset, mtime_ns=read.changed_ns)


class ReaderCase(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.home = Path(folder.name)
        self.sim = SyntheticDesktopHome(self.home)
        self.sim.add_conversation(CONV_GEMINI)
        self.path = paths.transcript_full_path(self.home, CONV_GEMINI)

    def write(self, data, path=None):
        path = path or self.path
        path.write_bytes(data)
        os.utime(path, (NOW, NOW))

    def file(self):
        return tokens.transcripts([self.home], NOW)[0]

    def read(self, previous=None, budget=tokens.PASS_BYTES, local=time.gmtime):
        return tokens.read(self.file(), known(previous) if previous else None, budget, local=local)


class NumbersTests(ReaderCase):
    def test_only_counts_and_explicit_turns_survive(self):
        self.write(line() + line(type="USER_INPUT", source="USER_EXPLICIT", input_tokens=0,
                                 cache_read_tokens=0, output_tokens=0) +
                   line(type="USER_INPUT", source="SYSTEM", input_tokens=0, cache_read_tokens=0, output_tokens=0))
        result = self.read()
        self.assertEqual(list(result.days.values()), [[10, 20, 30, 0, 1]])
        self.assertNotIn(PRIVATE, repr(result))

    def test_each_event_counts_on_its_local_day(self):
        midnight = NOW - NOW % 86400 - 13 * 3600
        self.write(line(midnight - 1) + line(midnight))
        result = self.read(local=lambda at: time.gmtime(at + 13 * 3600))
        self.assertEqual(len(result.days), 2)
        self.assertEqual(list(result.days.values()), [[10, 20, 30, 0, 0]] * 2)

    def test_malformed_and_oversized_lines_are_skipped(self):
        with patch.object(tokens, "LINE_BYTES", 512):
            self.write(line(content="x" * 1000) + b'bad _tokens"\n' + line())
            self.assertEqual(list(self.read().days.values()), [[10, 20, 30, 0, 0]])


class ResumeTests(ReaderCase):
    def test_incremental_and_half_written(self):
        first, second = line(), line(input_tokens=42)
        self.write(first + second[:-10])
        read = self.read()
        self.assertEqual(read.offset, len(first))
        self.write(first + second)
        new = self.read(read)
        self.assertEqual(list(new.days.values()), [[42, 20, 30, 0, 0]])
        self.assertTrue(tokens.unchanged(self.file(), known(new)))

    def test_shrunk_file_read_again(self):
        self.write(line() * 2)
        read = self.read()
        self.write(line(input_tokens=4))
        self.assertEqual(list(self.read(read).days.values()), [[4, 20, 30, 0, 0]])


class CapTests(ReaderCase):
    def test_budget_waits_for_the_next_complete_line(self):
        chunk = line()
        self.write(chunk * 3)
        read = self.read(budget=len(chunk) + 10)
        self.assertEqual(read.offset, len(chunk))
        self.assertLessEqual(read.consumed, len(chunk) + 10)
        self.assertEqual(list(self.read(read).days.values()), [[20, 40, 60, 0, 0]])

    def test_oversized_line_across_passes_never_counts_its_tail(self):
        with patch.object(tokens, "LINE_BYTES", 512), patch.object(tokens, "FILE_BYTES", 1024):
            self.write(b"x" * 1024 + line() + line(input_tokens=7))
            first = self.read()
            self.assertFalse(first.days)
            later = self.read(first)
            final = self.read(later)
            self.assertEqual(list(later.days.values()) + list(final.days.values()), [[7, 20, 30, 0, 0]])


class WhichFilesTests(ReaderCase):
    def test_newest_first_and_old_files_excluded(self):
        self.sim.add_conversation(CONV_CLAUDE)
        second = paths.transcript_full_path(self.home, CONV_CLAUDE)
        self.write(line())
        self.write(line(), second)
        self.write(line(), self.path.with_name("transcript.jsonl"))
        os.utime(second, (NOW - 1, NOW - 1))
        self.assertEqual([f.path for f in tokens.transcripts([self.home], NOW)], [self.path, second])
        os.utime(second, (NOW - 91 * 86400, NOW - 91 * 86400))
        self.assertEqual([f.path for f in tokens.transcripts([self.home], NOW)], [self.path])

    def test_link_guard_refuses_brain_component(self):
        self.write(line())
        brain = self.home / "brain"
        actual = tokens.config.is_link
        with patch.object(tokens.config, "is_link", side_effect=lambda path: path == brain or actual(path)):
            self.assertEqual(tokens.transcripts([self.home], NOW), [])

    def test_link_outside_brain_refused(self):
        import _winapi
        outside = self.home / "outside"
        outside.mkdir()
        # Add another summary whose brain directory is a junction, without changing a real home.
        self.sim.add_conversation(CONV_CLAUDE)
        linked = paths.transcript_full_path(self.home, CONV_CLAUDE)
        linked.parent.parent.parent.rename(outside / "fixture")
        _winapi.CreateJunction(str(outside / "fixture"), str(linked.parent.parent.parent))
        self.assertNotIn(linked, [f.path for f in tokens.transcripts([self.home], NOW)])

    def test_file_key_is_a_digest(self):
        self.assertRegex(tokens.file_key(self.path), r"^[0-9a-f]{16}$")
        self.assertNotEqual(tokens.file_key(self.path), tokens.file_key(self.home / "elsewhere"))
