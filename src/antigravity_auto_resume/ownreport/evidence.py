"""What a compatibility report says of records already read: pure, and counted by the project's rule.

Every report this product writes of this PC's own records uses the same pure rules: which Antigravity Desktop
version a record belongs to (`placement`), which route carried it (`another_route`, `beyond_reach`), what its
words may be (`known`), and how its capabilities and verdict are counted (`body`). What a report leaves out is
told in closed codes (`Unplaced`), never in prose. How the project counts a report - worked, failed, neither,
or both at once - is `graded`.

Nothing here opens a file: reading.py reads, and hands this what it read.
"""
from __future__ import annotations

import collections
import datetime as dt
from enum import StrEnum
import json
import math
import re
import time

from antigravity_auto_resume import machine
from antigravity_auto_resume.compat import desktopdata
from antigravity_auto_resume.domain import gates, ids
from antigravity_auto_resume.domain import vocabulary as words
from antigravity_auto_resume.domain.compat_vocabulary import Capability, CompatState

MAX_RECORDS = 500
TIME = "%Y-%m-%dT%H:%M:%SZ"
OTHER = "other"                                  # a word the report may not carry

# Antigravity Desktop file version as probes.desktop_version() and antigravity_compat.json write it:
# three or four 16-bit parts, no leading zero, fourth part only when non-zero (desktopdata.VERSION_KEY).
VERSION = re.compile(r"\A" + desktopdata.VERSION_KEY.pattern + r"\Z")
PREFIX = "Antigravity "
# A line of the product's log (logbook.py: "[%(asctime)s] %(message)s", local time), and the Desktop
# compatibility line desktopdata.DesktopVerdict logs ("compatibility: <WORD> for Desktop <version> (...)").
LOG_LINE = re.compile(r"^\[(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d)\] (.*)$")
DESKTOP_COMPAT_LINE = re.compile(r"compatibility: ([A-Z_]+) for Desktop (" + desktopdata.VERSION_KEY.pattern + r") \(")
PASSING_WORDS = frozenset({CompatState.VERIFIED.value, CompatState.CHECKED.value, CompatState.COMPATIBLE.value})

# The product's own words, which a record may carry; any other becomes OTHER.
CATEGORIES = frozenset(str(word) for word in words.FailureCategory)
STATES = frozenset(str(word) for word in words.RecordState)
REASONS = frozenset(str(word) for word in words.ReasonCode)
TURN_STATUSES = frozenset(str(word) for word in words.TurnStatus)
# Capabilities required to clear the send gate before any capability can reach VERIFIED (the registry's send gate in v0.6.26).
GATE = (str(Capability.ENGINE_PRESENT), str(Capability.EXACT_THREAD_RECOVERY))
# What the Desktop compatibility word alone vouches for: the engine is there and may be sent to (engine_compatible).
# Nothing in the product's data says anything of the relay or of one conversation, so it covers no other capability.
VOUCHED = (str(Capability.ENGINE_PRESENT),)
# An outcome the product observed; `outcome_unverified` says it could not observe one.
OUTCOMES = frozenset(machine.OUTCOMES) - {str(words.RecordState.OUTCOME_UNVERIFIED)}
# Gate words only an edition's plug writes, at any gate but consent (domain/gates.py, HELD and PLUGGED).
PLUG_WORDS = frozenset({gates.PLUGGED, gates.HELD})
CONSENT = str(words.GateName.CONSENT)


class Unplaced(StrEnum):
    """Why a record cannot be placed on one Antigravity Desktop version."""
    NO_ENGINE_LINE_BEFORE = "no_engine_line_before"        # no compatibility line before it in the logs kept
    ENGINE_CHANGED_DURING = "engine_changed_during"        # another version was named while it ran
    NEXT_LINE_OTHER_VERSION = "next_line_other_version"    # the next compatibility line after it names another
    ENGINE_CHANGED_AFTER = "engine_changed_after"          # no line after it, and the version now is another


# ------------------------------------------------------------------------------ small readers
def moment(value):
    """A stored time as a number, or None when it is not one."""
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value) or value <= 0:
        return None
    return float(value)


def iso(when) -> str:
    return dt.datetime.fromtimestamp(when, dt.timezone.utc).strftime(TIME)


def known(value, vocabulary):
    """The word itself when the report is allowed to carry it, OTHER when it is not."""
    if value is None:
        return None
    return value if isinstance(value, str) and value in vocabulary else OTHER


def canonical_version(value):
    """Antigravity Desktop version in desktopdata.VERSION_KEY spelling (an `Antigravity ` prefix is dropped), or None."""
    if not isinstance(value, str):
        return None
    version = value.strip()
    if version.startswith(PREFIX):
        version = version[len(PREFIX):].strip()
    return version if VERSION.match(version) else None


# ------------------------------------------------------------------------------ one record
def gate_vector(row) -> dict:
    """The record's gate evaluation, or {} when it is missing or not what the product writes."""
    try:
        found = json.loads(row["gate_eval"] or "{}")
    except (ValueError, TypeError, RecursionError):
        return {}
    return found if isinstance(found, dict) else {}


def gate_passed(row, name):
    """True or False for one gate; None when the evaluation is not the JSON object the product writes."""
    try:
        found = json.loads(row["gate_eval"] or "{}")
    except (ValueError, TypeError, RecursionError):
        return None
    if not isinstance(found, dict):
        return None
    gate = found.get(name)
    return isinstance(gate, list) and bool(gate) and gate[0] == gates.PASS


def delivered(row) -> bool:
    """The product proved its message arrived: resumed_at is set (the report's delivered_at)."""
    return bool(row["resumed_at"])


def _settled(row):
    return (row["state"] in OUTCOMES) if delivered(row) and row["state"] != "turn_started" else None


# What each of the ten measured capabilities a record can exercise makes of one record: True confirmed,
# False missed, None not exercised.
EXERCISED = {
    str(Capability.USAGE_LIMIT_DETECTION): lambda r: True if r["category"] == "usage_limit" else None,
    # Antigravity writes a usage limit only with the reset time its own record carries (antigravity/errors.py,
    # `quotaResetTimeStamp`), and limit_type is always "unknown": the engine-specific prefix v0.6.26 asked of limit_type
    # (the reset came from the engine's own hint, not a guess) has no counterpart, so the reset time alone confirms.
    str(Capability.USAGE_RESET_HINT): lambda r: bool(moment(r["reset_at"])) if r["category"] == "usage_limit" else None,
    str(Capability.ENGINE_PRESENT): lambda r: gate_passed(r, "engine_compatible") if r["gate_eval"] else None,
    str(Capability.PROJECTION_FRESHNESS): lambda r: gate_passed(r, "identity") if r["gate_eval"] else None,
    str(Capability.LOADED_STATE_DETECTION): lambda r: gate_passed(r, "thread_available") if r["gate_eval"] else None,
    str(Capability.USAGE_PROBE): lambda r: gate_passed(r, "usage") if r["gate_eval"] else None,
    str(Capability.THREAD_ELIGIBILITY): lambda r: True if r["submitted_at"] else None,
    str(Capability.EXACT_THREAD_RECOVERY): lambda r: True if delivered(r) else (
        False if r["submitted_at"] and r["state"] in ("submission_unknown", "failed") else None),
    str(Capability.RECOVERY_TURN_TRACKING): _settled,
    str(Capability.OUTCOME_OBSERVATION): _settled,
}
REPORTABLE = tuple(sorted(EXERCISED))


# ------------------------------------------------------------------------------ the logs
def log_lines(texts) -> list:
    """(time, text) for every line of the logs' texts, given oldest file first, sorted by time.
    The time is the line's local time (logbook.py), read back on this PC."""
    lines = []
    for text in texts:
        for line in text.splitlines():
            found = LOG_LINE.match(line)
            if not found:
                continue
            try:
                when = time.mktime(time.strptime(found.group(1), "%Y-%m-%d %H:%M:%S"))
            except (ValueError, OverflowError):
                continue
            lines.append((when, found.group(2)))
    lines.sort(key=lambda line: line[0])
    return lines


def desktop_version_of(text: str):
    """The Antigravity Desktop version named on a watcher compatibility log line, or None."""
    found = DESKTOP_COMPAT_LINE.search(text)
    return found.group(2) if found else None


def engine_timeline(lines) -> list:
    return [(when, version) for when, text in lines for version in [desktop_version_of(text)] if version]


def latest_engine(lines):
    """The Antigravity Desktop version the last compatibility log line names, or None."""
    for _when, text in reversed(lines):
        found = desktop_version_of(text)
        if found and VERSION.match(found):
            return found
    return None


def passes_checks(text: str, version: str) -> bool:
    """A log line saying the compatibility check passed on exactly this Antigravity Desktop version."""
    found = DESKTOP_COMPAT_LINE.search(text)
    return bool(found and found.group(2) == version and found.group(1) in PASSING_WORDS)


# ------------------------------------------------------------------------------ which version
def span(row):
    start = moment(row["resumed_at"]) or moment(row["detected_at"])
    return start, moment(row["outcome_at"]) or start


def placement(timeline, start, end, current):
    """(version, None) for the Desktop version a record belongs to, or (None, Unplaced) when the
    product's own log lines cannot say: the last line before must name it, no line between may name
    another, and the first line after must name it too - or there is none yet and it is the
    version in use now."""
    before = [version for when, version in timeline if when <= start]
    if not before:
        return None, Unplaced.NO_ENGINE_LINE_BEFORE
    version = before[-1]
    if {other for when, other in timeline if start < when < end} - {version}:
        return None, Unplaced.ENGINE_CHANGED_DURING
    after = [other for when, other in timeline if when >= end]
    if after:
        if after[0] == version:
            return version, None
        return None, Unplaced.NEXT_LINE_OTHER_VERSION
    return (version, None) if version == current else (None, Unplaced.ENGINE_CHANGED_AFTER)


def place(rows, timeline, current, version):
    """(the records on `version`, oldest first; how many are on another; how many could not be
    placed, by code)."""
    placed, elsewhere, unplaced = [], 0, collections.Counter()
    for row in rows:
        found, why = placement(timeline, *span(row), current)
        if found == version:
            placed.append(row)
        elif found:
            elsewhere += 1
        else:
            unplaced[why] += 1
    placed.sort(key=lambda row: moment(row["detected_at"]))
    return placed, elsewhere, unplaced


# ------------------------------------------------------------------------------ which route
def ledger_reach(units, oldest, given, now, *, max_age, limit):
    """The earliest claim time a spend ledger holding `units` units, the oldest at `oldest`, and
    given `given` in all, can still tell at `now`; None when it has pruned none and tells every
    claim."""
    if isinstance(given, int) and not isinstance(given, bool) and given <= units:
        return None
    bounds = []
    if units and moment(oldest) is not None:
        bounds.append(moment(oldest))                  # every unit pruned is older than every unit kept
    if units < limit:
        bounds.append(now - max_age)                   # then only age pruned one, and only an older one
    return min(bounds) if bounds else math.inf


def another_route(row, paid) -> bool:
    """Whether an advanced feature carried this record by a route of its own, by the product's own
    marks: the marker-free continuation's client id, a gate word only the edition's plug writes,
    or a unit the spend ledger paid at the claim the record was last sent from."""
    key = row["interruption_id"]
    if isinstance(key, str) and row["recovery_client_id"] == str(ids.continuation_client_id(key)):
        return True
    if any(name != CONSENT and isinstance(gate, list) and len(gate) == 2 and isinstance(gate[1], str)
           and gate[1] in PLUG_WORDS for name, gate in gate_vector(row).items()):
        return True
    claim = moment(row["last_claim_at"])
    return claim is not None and claim in paid.get(key, ())


def beyond_reach(row, reach) -> bool:
    """Whether the record was last claimed before its ledger can tell which route it went by."""
    claim = moment(row["last_claim_at"])
    return reach is not None and claim is not None and claim < reach


def by_route(rows, paid, reach):
    """(the records the standard route carried, how many another route did, how many were claimed
    before the ledger can tell); a report leaves out the last two."""
    kept, routed, unknown = [], 0, 0
    for row in rows:
        if another_route(row, paid):
            routed += 1
        elif beyond_reach(row, reach):
            unknown += 1
        else:
            kept.append(row)
    return kept, routed, unknown


# ------------------------------------------------------------------------------ the body
def body(version, rows, lines, current_checks, progress) -> dict:
    """What the records show for one Antigravity Desktop version: antigravity_version, verdict,
    local_checks, records and capabilities.

    `rows` are the records placed on `version`, oldest first; `lines` the logs' lines; `current_checks`
    the capability names locally checked for the version currently in use (or None); `progress` each
    record's progress counts or None, in the order of `rows`."""
    reports = [(when, text) for when, text in lines if passes_checks(text, version)]
    checked = set(VOUCHED) if reports else set()
    if current_checks:
        checked |= {name for name in current_checks if name in EXERCISED}

    capabilities = {}
    for name, judge in EXERCISED.items():
        verdicts = [judge(row) for row in rows]
        last = max((moment(row["outcome_at"]) or moment(row["detected_at"])
                    for row, verdict in zip(rows, verdicts) if verdict), default=None)
        capabilities[name] = {"confirmed": verdicts.count(True), "missed": verdicts.count(False),
                              "last_confirmed": iso(last) if last else None}
    seen = any(delivered(row) and row["state"] in OUTCOMES for row in rows)
    for name in sorted(capabilities):
        entry = capabilities[name]
        if seen and entry["confirmed"] and not entry["missed"]:
            entry["level"] = CompatState.VERIFIED.value
        elif name in checked:
            entry["level"] = CompatState.CHECKED.value
        else:
            entry["level"] = None
    # A recovery that did not clear the gate verifies nothing.
    if seen and not all(capabilities[name]["level"] == CompatState.VERIFIED.value for name in GATE):
        for name, entry in capabilities.items():
            if entry["level"] == CompatState.VERIFIED.value:
                entry["level"] = CompatState.CHECKED.value if name in checked else None
    levels = [entry["level"] for entry in capabilities.values() if entry["level"]]

    return {
        "antigravity_version": version,
        "verdict": "PASS" if CompatState.VERIFIED.value in levels else ("CHECKED" if levels else "NONE"),
        "local_checks": {"reports": len(reports),
                         "first": iso(reports[0][0]) if reports else None,
                         "last": iso(reports[-1][0]) if reports else None,
                         "covers": sorted(checked)},
        "records": [{
            "detected_at": iso(moment(row["detected_at"])),
            "delivered_at": iso(moment(row["resumed_at"])) if moment(row["resumed_at"]) else None,
            "outcome_at": iso(moment(row["outcome_at"])) if moment(row["outcome_at"]) else None,
            "category": known(row["category"], CATEGORIES), "state": known(row["state"], STATES),
            "reason": known(row["last_error"], REASONS),
            "turn_status": known(row["recovery_turn_status"], TURN_STATUSES),
            "gates_passed": sum(1 for gate in gate_vector(row).values()
                                if isinstance(gate, list) and gate and gate[0] == gates.PASS),
            "progress_items": counts,
        } for row, counts in zip(rows, progress)],
        "capabilities": {name: capabilities[name] for name in sorted(capabilities)},
    }


# ------------------------------------------------------------------------------ how a report counts
# The project's counting rule: only delivered records speak.
WORKED = frozenset({str(words.RecordState.RECOVERED)})
FAILED = frozenset({str(words.RecordState.RECOVERY_TURN_FAILED), str(words.RecordState.FAILED),
                    str(words.RecordState.TERMINAL_FAILURE)})


def graded(records) -> dict:
    """What one report's records say, in the two words the Reported grade counts: worked when at
    least one delivered record ended recovered, failed when at least one ended in a failed recovery,
    neither when no delivered record ended either way - nothing delivered included - and both when
    it is worked and failed at once, shown, not resolved. `records` are a body's, as `body` writes them."""
    delivered_rows = [record for record in records if record["delivered_at"]]
    worked = any(record["state"] in WORKED for record in delivered_rows)
    failed = any(record["state"] in FAILED for record in delivered_rows)
    return {"worked": worked, "failed": failed, "neither": not (worked or failed), "both": worked and failed}
