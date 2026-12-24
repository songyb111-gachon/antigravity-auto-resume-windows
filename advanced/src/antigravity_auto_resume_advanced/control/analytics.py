# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Dashboard-only token counts and quota pace, with explicit CSV export."""
from __future__ import annotations

import csv
from datetime import date, timedelta
import io
import os
from pathlib import Path
import tempfile
import time

from antigravity_auto_resume.domain.pools import KNOWN_POOLS

from ..engine import limits, tokens
from ..engine.analytics import CAPABILITY, DAYS, DEFAULT_DAYS, pace
from ..engine.limits import WINDOWS
from ..vocabulary import ArmingState, OptionKey, Refusal, ReportRefusal
from .resets import _refused

# How many projects the card lists, and conversations under each, at most.
PROJECTS_LIMIT = 50
CONVERSATIONS_LIMIT = 50
# The CSV's columns, in order.
COLUMNS = ("day", "project", "input", "from cache", "output", "turns")
# A label a spreadsheet would take for a formula gets a quote before it.
FORMULA = ("=", "+", "-", "@", "\t", "\r")
NUMBERS = ("input", "cached", "output", "turns")


# ------------------------------------------------------------------------- seams (a test fills them)
def _homes(runtime) -> list:
    return tokens.watched_homes(runtime.states(fresh=True).get("other_sessions") == ArmingState.ARMED)


# ------------------------------------------------------------------------- reading
def _standing(runtime) -> bool:
    try:
        return runtime.states(fresh=True).get(CAPABILITY, ArmingState.OFF) in (ArmingState.ARMED, ArmingState.SHADOW)
    except Exception:
        return False


def _days(runtime, value):
    """The days asked for: one on offer, or the capability's own choice where none was asked; None for a wrong one."""
    if value is None:
        try:
            value = runtime.state.options(CAPABILITY).get(OptionKey.ANALYTICS_DAYS, DEFAULT_DAYS)
        except Exception:
            value = DEFAULT_DAYS
    return value if type(value) is int and value in DAYS else None


def first_day(now, days, local=time.localtime) -> str:
    """The first local day of the last `days` days up to `now`'s, as token_days writes a day."""
    today = date(*local(now)[:3])
    return (today - timedelta(days=days - 1)).isoformat()


def _token_days(runtime, now, days):
    today = first_day(now, 1)
    return [row for row in runtime.state.token_days(first_day(now, days)) if row["day"] <= today]


class _Labels:
    """Labels resolved at display time, never stored: each conversation's own name and its project's, through core's
    reader of whichever watched home holds it; None where none holds it or it has none."""

    def __init__(self, homes):
        self.homes = homes
        self._sources = {}
        self._seen = {}

    def source(self, home):
        if home not in self._sources:
            try:
                self._sources[home] = tokens.source_for(home, self.homes[0])
            except Exception:
                self._sources[home] = None
        return self._sources[home]

    def identity(self, thread):
        if thread not in self._seen:
            found = {"name": None, "project": None, "cwd_basename": None}
            for home in self.homes:
                source = self.source(home)
                try:
                    seen = source.identity(thread) if source is not None else None
                except Exception:
                    seen = None
                if seen and any(seen.get(name) for name in ("name", "project", "cwd_basename")):
                    found = dict(seen, home=home)
                    break
            self._seen[thread] = found
        return self._seen[thread]

    def project(self, thread):
        seen = self.identity(thread)
        return seen.get("project") or seen.get("cwd_basename")


def _numbers():
    return {name: 0 for name in NUMBERS}


def aggregate(runtime, days, *, now=None) -> dict:
    """Token counts per day, grouped by project and root conversation."""
    now = runtime.clock() if now is None else now
    homes = _homes(runtime)
    labels = _Labels(homes)
    rows = _token_days(runtime, now, days)
    projects = {}
    for row in rows:
        key = row["project_digest"]
        project = projects.setdefault(key, {"key": key, "label": None, **_numbers(), "conversations": {}})
        thread = project["conversations"].setdefault(row["thread_id"], {"thread_id": row["thread_id"], "label": None,
                                                                        **_numbers()})
        for name in NUMBERS:
            project[name] += row[name]
            thread[name] += row[name]
    shown = []
    for project in projects.values():
        conversations = sorted(project["conversations"].values(),
                               key=lambda item: -(item["input"] + item["cached"] + item["output"]))
        for item in conversations[:CONVERSATIONS_LIMIT]:
            item["label"] = labels.identity(item["thread_id"]).get("name")
        for item in conversations:
            if project["label"] is None:
                project["label"] = labels.project(item["thread_id"])
        project["conversations"] = conversations[:CONVERSATIONS_LIMIT]
        project["more"] = max(0, len(conversations) - CONVERSATIONS_LIMIT)
        shown.append(project)
    shown.sort(key=lambda item: (-(item["input"] + item["cached"] + item["output"]), item["key"] or "~"))
    total = _numbers()
    for project in shown:
        for name in NUMBERS:
            total[name] += project[name]
    return {"projects": shown[:PROJECTS_LIMIT],
            "more": max(0, len(shown) - PROJECTS_LIMIT), "total": total, "homes": homes}


def _paces(runtime, now) -> list:
    """Each five-hour and weekly window the meter last read, with its pace."""
    try:
        rows = runtime.state.meter()
        changed = limits.changed_at(runtime.paths, runtime.state.stamped, profiles=False)
        samples = runtime.state.usage_samples(now - 3600)
        if changed is not None:
            samples = [sample for sample in samples if sample["at"] > changed]
        rows = limits.of_account(rows, runtime.paths, runtime.state.stamped, profiles=False)
    except Exception:
        return []
    found = [pace(samples, row, now) for row in rows
             if row.get("read_at") and row.get("minutes") in WINDOWS and row.get("bucket") in KNOWN_POOLS]
    return sorted(found, key=lambda item: (item["minutes"], item["bucket"] or ""))


def _behind(runtime, homes, now) -> bool:
    """Whether more is left to read than one pass reads: older conversations still being read."""
    try:
        known = runtime.state.token_files()
        left = 0
        for transcript in tokens.transcripts(homes, now):
            row = known.get(transcript.key)
            left += max(0, transcript.size - (row["offset"] if row is not None and row["size"] <= transcript.size else 0))
            if left > tokens.PASS_BYTES:
                return True
    except Exception:
        return False
    return False


def view(runtime, days=None) -> dict:
    """advanced-analytics: the card's numbers - the pace of each window, the tokens of each project and its
    conversations over the last `days`, when the last pass ran and whether older conversations are still
    being read."""
    days = _days(runtime, days)
    if days is None:
        return _refused(Refusal.INVALID_REQUEST)
    if not _standing(runtime):
        return _refused(Refusal.NOT_ON)
    now = runtime.clock()
    try:
        found = aggregate(runtime, days, now=now)
        last = runtime.state.stamped(CAPABILITY, OptionKey.LAST_INGEST)
    except Exception:
        return _refused(Refusal.STATE_UNAVAILABLE)
    homes = found.pop("homes")
    return dict(found, done=True, refusal=None, days=days, choices=list(DAYS), paces=_paces(runtime, now),
                last_ingest=last, behind=_behind(runtime, homes, now))


# ------------------------------------------------------------------------- the CSV
def _cell(label) -> str:
    text = label if isinstance(label, str) else ""
    return "'" + text if text.startswith(FORMULA) else text


def rows_of(runtime, days, *, now=None) -> list:
    """CSV rows by day and project, oldest first, with formula-safe labels."""
    now = runtime.clock() if now is None else now
    labels = _Labels(_homes(runtime))
    per_day = {}
    names = {}
    for row in _token_days(runtime, now, days):
        key = row["project_digest"]
        numbers = per_day.setdefault((row["day"], key), _numbers())
        if not names.get(key):
            names[key] = labels.project(row["thread_id"])
        for name in NUMBERS:
            numbers[name] += row[name]
    lines = [[day, _cell(names.get(key))] + [numbers[name] for name in NUMBERS]
             for (day, key), numbers in sorted(per_day.items(), key=lambda item: (item[0][0], item[0][1] or "~"))]
    return lines


def save_csv(runtime, argument) -> dict:
    """advanced-analytics-csv: the numbers written as CSV at the path the person chose, and nowhere else."""
    days = _days(runtime, argument.get("days"))
    path, replace = argument.get("path"), argument.get("replace", False)
    if days is None or type(replace) is not bool:
        return _refused(Refusal.INVALID_REQUEST)
    if not isinstance(path, str) or not path or "\x00" in path or not Path(path).is_absolute():
        return {"done": False, "refusal": ReportRefusal.SAVE_FAILED}
    if not _standing(runtime):
        return _refused(Refusal.NOT_ON)
    try:
        lines = rows_of(runtime, days)
    except Exception:
        return _refused(Refusal.STATE_UNAVAILABLE)
    buffer = io.StringIO()
    writer = csv.writer(buffer, lineterminator="\r\n")
    writer.writerow(COLUMNS)
    writer.writerows(lines)
    temporary = None
    try:
        target = Path(path).resolve() if replace else Path(path)
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8-sig", newline="", dir=target.parent,
                                         prefix="aar-", suffix=".tmp", delete=False) as handle:
            temporary = handle.name
            handle.write(buffer.getvalue())
            handle.flush()
            os.fsync(handle.fileno())
        if replace:
            os.replace(temporary, target)
        else:
            os.rename(temporary, target)  # Windows: refuses an existing destination.
        temporary = None
    except FileExistsError:
        return {"done": False, "refusal": ReportRefusal.FILE_EXISTS}
    except OSError:
        return {"done": False, "refusal": ReportRefusal.SAVE_FAILED}
    finally:
        if temporary is not None:
            try:
                os.unlink(temporary)
            except OSError:
                pass
    return {"done": True, "refusal": None, "rows": len(lines)}
