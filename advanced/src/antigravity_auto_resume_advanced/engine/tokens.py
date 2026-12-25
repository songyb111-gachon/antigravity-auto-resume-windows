# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Incremental read-only transcript counts. Lines contain text, so allow 1 MiB per line
(the core wire cap), 4 MiB per file per pass and 8 MiB overall. These bounds allow
large tool responses while leaving room to finish or skip a line. Only counts and
local days survive parsing. An incomplete line waits; an oversized line is skipped
through its newline, even across passes. File keys are path digests, never paths.

A conversation of agy's that was opened in the desktop app has a transcript in both stores, the desktop's with the
earlier steps copied. Its tokens count from one file only: the desktop's, from the moment it is there, and of that one
only the lines dated after agy's file as it was last read. A step may be missed that way, and none counts twice.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import time
from typing import NamedTuple

from antigravity_auto_resume import config, projects
from antigravity_auto_resume.antigravity import AntigravitySource, paths
from antigravity_auto_resume.antigravity.source import _first_workspace_path
from antigravity_auto_resume.antigravity.transcript import _parse_iso_epoch
from antigravity_auto_resume.domain import ids

from .cli_sessions import CliSource, local_home, safe_file

LINE_BYTES = 1024 * 1024
FILE_BYTES = 4 * LINE_BYTES
PASS_BYTES = 8 * LINE_BYTES
KEEP_DAYS = 90
FILES_LIMIT = 20000
MOST = 10 ** 13
READ, CAPPED, UNREADABLE, UNCHANGED = "read", "capped", "unreadable", "unchanged"


class Transcript(NamedTuple):
    home: Path
    path: Path
    key: str
    size: int
    changed_ns: int
    thread_id: str
    project_key: str | None
    twin: str | None = None          # the key agy's own file of the same conversation has, whether or not it is there


class Read(NamedTuple):
    key: str
    thread_id: str
    size: int
    offset: int
    changed_ns: int
    days: dict
    project_key: str | None
    outcome: str
    consumed: int


def file_key(path):
    return hashlib.sha256(os.fsencode(os.path.normcase(str(path.absolute())))).hexdigest()[:16]


def watched_homes(other_sessions=False):
    candidate = paths.default_home()
    if any(config.is_link(part) for part in (candidate, *candidate.parents)):
        return []
    desktop = paths.resolve_home(candidate)
    if desktop is None:
        return []
    cli = local_home(desktop) if other_sessions else None
    return [desktop] if cli is None else [desktop, cli]


def source_for(home, desktop):
    summary = paths.summaries_db(home)
    if not all(safe_file(home, file) for file in CliSource.database_files(summary)):
        return None
    return AntigravitySource(home) if home == desktop else CliSource(home, desktop)


def root_of(row, rows):
    seen = set()
    while row is not None:
        thread = row["conversation_id"]
        if thread in seen:
            return None
        seen.add(thread)
        parent = row.get("parent_conversation_id")
        if not parent:
            return thread if not row.get("nesting_depth") else None
        row = rows.get(parent)
    return None


def transcripts(homes, now):
    """Every transcript changed within KEEP_DAYS, the newest first, each conversation once (see above)."""
    found = []
    project_keys = {}
    in_desktop = set()
    cli = local_home(homes[0]) if homes else None    # asked even where agy's conversations do not count (now)
    for home in homes:
        try:
            source = source_for(home, homes[0])
            if source is None:
                continue
            rows = {row["conversation_id"]: row for row in source.conversations(include_subagents=True)}
            for conversation, row in list(rows.items())[:FILES_LIMIT]:
                if not ids.is_uuid(conversation):
                    continue
                root = root_of(row, rows)
                if root is None:
                    continue
                # MTOK: assumes subagent calls occur only in their own file.
                path = paths.transcript_full_path(home, conversation)
                if conversation in in_desktop or not safe_file(home, path) or not path.is_file():
                    continue
                twin = None
                if home == homes[0]:
                    in_desktop.add(conversation)
                    twin = file_key(paths.transcript_full_path(cli, conversation)) if cli is not None else None
                stat = path.stat()
                if stat.st_mtime < now - KEEP_DAYS * 86400:
                    continue
                if (home, root) not in project_keys:
                    root_row = rows[root]
                    key = projects.key_for(project_id=root_row.get("project_id"),
                                           cwd=_first_workspace_path(root_row.get("workspace_uris")))
                    project_keys[home, root] = key[:16] if key else None
                found.append(Transcript(home, path, file_key(path), stat.st_size, stat.st_mtime_ns,
                                        root, project_keys[home, root], twin))
        except Exception:
            if home == homes[0]:
                break                 # which of agy's conversations the desktop has too is not known: none of them now
    return sorted(found, key=lambda file: file.changed_ns, reverse=True)


def unchanged(file, known):
    return (known is not None and known.get("mtime_ns") == file.changed_ns
            and known.get("thread_id") == file.thread_id
            and known.get("size") == file.size and known.get("offset", 0) >= file.size)


def _event(line, local, after):
    if b'_tokens"' not in line and b'USER_INPUT' not in line:
        return None
    try:
        row = json.loads(line)
        if not isinstance(row, dict):
            return None
        at = _parse_iso_epoch(row.get("created_at"))
        if at is None or after is not None and at <= after:
            return None
        day = time.strftime("%Y-%m-%d", local(at))
    except (ValueError, UnicodeError, OverflowError, OSError, RecursionError):
        return None
    # MTOK: desktop is assumed to have the measured CLI's per-call counters.
    # Cache reads are separate from input; thinking is already in output.
    numbers = [row.get(key, 0) for key in ("input_tokens", "cache_read_tokens", "output_tokens")]
    if not all(type(n) is int and 0 <= n <= MOST for n in numbers):
        return None
    turn = int(row.get("type") == "USER_INPUT" and row.get("source") == "USER_EXPLICIT")
    return day, [*numbers, 0, turn]


def read(file, known, budget, *, after=None, local=time.localtime):
    """What `file` holds beyond `known` (its token_files row), `budget` bytes at most; of a line dated at or before
    `after` (seconds) nothing counts."""
    offset = (known or {}).get("offset", 0)
    if known is None or file.size < known.get("size", 0) or file.thread_id != known.get("thread_id"):
        offset = 0
    probe = int(offset > 0 and budget > 0)
    allowed = min(FILE_BYTES - probe, max(0, budget - probe), max(0, file.size - offset))
    days = {}
    consumed = 0
    outcome = READ
    try:
        conversation = file.path.parent.parent.parent.name
        if (not ids.is_uuid(conversation) or file.path != paths.transcript_full_path(file.home, conversation)
                or not safe_file(file.home, file.path)):
            raise PermissionError("linked transcript")
        with file.path.open("rb") as stream:
            skipping = False
            if probe:
                stream.seek(offset - 1)
                skipping = stream.read(1) != b"\n"
            stream.seek(offset)
            while consumed < allowed:
                remaining = allowed - consumed
                raw = stream.readline(min(LINE_BYTES + 1, remaining))
                if not raw:
                    break
                consumed += len(raw)
                complete = raw.endswith(b"\n")
                if skipping or len(raw) > LINE_BYTES:
                    offset += len(raw)
                    skipping = not complete
                    continue
                if not complete:
                    break
                offset += len(raw)
                event = _event(raw, local, after)
                if event is not None:
                    day, numbers = event
                    if any(numbers):
                        kept = days.setdefault(day, [0, 0, 0, 0, 0])
                        for index, number in enumerate(numbers):
                            kept[index] += number
            if offset < file.size and consumed >= allowed:
                outcome = CAPPED
    except OSError:
        outcome = UNREADABLE
        days = {}
    return Read(file.key, file.thread_id, file.size, offset, file.changed_ns, days,
                file.project_key, outcome, consumed + probe)
