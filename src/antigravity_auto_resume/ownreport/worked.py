"""Worked here: what this PC's own recoveries came to on one exact Antigravity Desktop version.

A count for a person to read beside that version, and nothing else. It reads what the own report reads (reading.py: the
state, read only, and the logs) and puts each record on a Desktop version and on a route as the report does (evidence.py),
so a record the report would count for the version is counted here and one it would leave out is left out. It is no
input of any gate, verdict or compatibility word, says nothing of why a recovery failed, and is written and sent nowhere.

"None yet" is said only where this product recovered nothing on that version. Where the records and the log cannot tell -
a recovery the log's compatibility lines do not place, or one whose route cannot be told - the answer is that it cannot
be said, which the card shows as "-", never as none.

The answer is worked out when a front end asks for it and kept in memory by the size and time of the files it was read
from, so one that asks often reads nothing again until one of them changes.
"""
from __future__ import annotations

import math
import threading

from ..domain.compat_vocabulary import LocalState
from . import evidence, reading

COUNTS = ("recovered", "failed", "neither")
# A health check run beside the watcher writes its own lines into the watcher's log, each begun "(<command>, pid <n>) "
# (commands/base.py log_mark). It looks for itself, so its lines are not the watcher's word for the version.
HEALTH_CHECKS = ("doctor", "status")
WATCHER_STARTED = "watcher started (pid "

_lock = threading.Lock()
_held = {}                                           # product home -> (what it was read from, the answer)


def _answer(state, recovered=0, failed=0, neither=0, last_day=None) -> dict:
    return {"state": str(state), "recovered": recovered, "failed": failed, "neither": neither, "last_day": last_day}


def _stamp(path):
    try:
        found = path.stat()
    except OSError:
        return None
    return found.st_size, found.st_mtime_ns


def _grade(records) -> dict:
    """Each record by the report's own rule (evidence.graded): a delivered one that ended recovered, one that ended in a
    failed recovery, and every other."""
    counts, newest = dict.fromkeys(COUNTS, 0), None
    for record in records:
        said = evidence.graded([record])
        word = "recovered" if said["worked"] else "failed" if said["failed"] else "neither"
        counts[word] += 1
        if word == "recovered":
            newest = max(filter(None, (newest, record["outcome_at"] or record["detected_at"])))
    return _answer(LocalState.COUNTED, last_day=newest[:10] if newest else None, **counts)


def _next_run(watcher, starts, end) -> list:
    """The watcher's lines at or after `end` that tell what it ran next: the first, and every one before the second start
    the log names after `end`. With no start named, the first alone."""
    later = [line for line in watcher if line[0] >= end]
    after = sorted(when for when in starts if when >= end)
    if not later or not after:
        return later[:1]
    bound = after[1] if len(after) > 1 else math.inf
    return later[:1] + [line for line in later[1:] if line[0] < bound]


def _could_be_on(row, watcher, starts, version) -> bool:
    """Whether a record the log does not place on `version` may still be one: the watcher's own lines place it there, or
    cannot place it and name the version around it, or name nothing after it."""
    start, end = evidence.span(row)
    found, _why = evidence.placement(watcher, start, end, version)
    if found is not None:
        return found == version
    before = [line for line in watcher if line[0] <= start][-1:]
    during = [line for line in watcher if start < line[0] < end]
    after = [line for line in watcher if line[0] >= end][:1] if before else _next_run(watcher, starts, end)
    return not after or any(named == version for _when, named in before + during + after)


def _count(paths, version, reach) -> dict:
    try:
        _schema, every, _hidden, _paused = reading.state(paths)
    except reading.ReadRefused as refused:
        # No records yet: nothing was recovered here, which is not the same as not being able to tell.
        none = refused.code == reading.ReadRefusal.NO_STATE
        return _answer(LocalState.NONE_YET if none else LocalState.UNAVAILABLE)
    standard, _routed, _unknown = evidence.by_route(every, {}, None)
    rows, _routed, unknown = evidence.by_route(every, {}, reach)
    lines = reading.log_lines(paths)
    timeline = evidence.engine_timeline(lines)
    placed = evidence.place(rows, timeline, version, version)[0]
    if unknown and len(evidence.place(standard, timeline, version, version)[0]) > len(placed):
        return _answer(LocalState.UNAVAILABLE)       # a count short of the truth is not shown
    if not placed:
        own = [(when, text) for when, text in lines
               if not text.startswith(tuple("(%s, pid " % command for command in HEALTH_CHECKS))]
        watcher = evidence.engine_timeline(own)
        starts = [when for when, text in own if text.startswith(WATCHER_STARTED)]
        unsure = any(_could_be_on(row, watcher, starts, version) for row in every)
        return _answer(LocalState.UNAVAILABLE if unsure else LocalState.NONE_YET)
    newest = placed[-evidence.MAX_RECORDS:]
    return _grade(evidence.body(version, newest, lines, None, [None] * len(newest))["records"])


def with_local(view: dict, paths) -> dict:
    """The Desktop view with `local` beside its `reported`: what this PC's own recoveries came to on the version it names.
    For a person to read, so it is asked for where one does - the card and the diagnostics export - and never by the status
    the window polls every few seconds, nor by a tool a model calls."""
    view["local"] = worked_here(paths, view.get("version"))
    return view


def worked_here(paths, version) -> dict:
    """{"state", "recovered", "failed", "neither", "last_day"} for that exact Desktop version, as a view names it."""
    version = evidence.canonical_version(version)
    if version is None:
        return _answer(LocalState.UNAVAILABLE)
    reach = math.inf if paths.owned_advanced_files() else None
    state = paths.state_dir / "state.sqlite"
    files = [state, state.with_name(state.name + "-wal")] + [paths.logs_dir / name for name in reading.log_names(paths)]
    key, home = (version, reach, tuple(_stamp(path) for path in files)), str(paths.home)
    with _lock:
        held = _held.get(home)
    if held is None or held[0] != key:
        try:
            held = (key, _count(paths, version, reach))
        except Exception:
            return _answer(LocalState.UNAVAILABLE)   # a line on a card never takes the card away
        with _lock:
            _held[home] = held
    return dict(held[1])
