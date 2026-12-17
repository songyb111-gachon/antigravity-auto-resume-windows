"""A compatibility report from someone else, read as the untrusted document it is.

Four readers share this file: the pull-request check that judges a report as it arrives
(build/community_check.py, which .github/workflows/community-report.yml runs from main's own
copy), the filer that files an accepted one with no step by the maintainer
(build/community_file.py, run by .github/workflows/community-file.yml), the tests that hold the
reports already filed (tests/test_reported_data.py), and the maintainer's tool, which imports this
file from main rather than keeping a copy, so the index, the README and the counts are written by
one implementation whoever files. It is not shipped: build/ never enters a release
(build/make_release.py), so nothing here runs on anyone's machine, and it has no network code.

The format is `antigravity-auto-resume-compat-evidence/1`: one Antigravity Desktop version's body
from the report the product makes of its own records (src/antigravity_auto_resume/ownreport/), in
an envelope that names the sender and the setup. The product writes the body; it sends nothing, so
a person puts the file together and opens the pull request (docs/CONTRIBUTING.md, "Sending a
compatibility report"). A report is refused whole for anything outside the format: a missing or
unknown key, a word outside the product's own vocabularies, a time that cannot be true, a count
that cannot be, or a fingerprint that is not plausible. What it concludes - each capability's level and the verdict - is not refused but worked out again from
its records (`recompute`), and the filed copy holds that recomputation with our own sentences in
place of the sender's (`filed_copy`), so a hand-edited conclusion does not survive and no sentence
is shown as written.

A report's path is its login and its version, so both have to be names every checkout can hold.
A login Windows reserves as a device (con, nul, aux, prn, com0-9, lpt0-9, in any letter case) is
refused: git for Windows will not check out `docs/evidence/community/nul/...`, and one such file on
main would stop every Windows checkout of it - the tests, the ko sync, the release and the filer
itself. And a version has one spelling: `2.38.0`, `02.38.0` and `2.38.0.0` are one Antigravity
Desktop, so only the spelling the product writes (`canonical_version`) is accepted, and one login
cannot file the same version three times under three names.

The fingerprint. A report names the setup that measured: the Antigravity Desktop version the
product read (`antigravity_version`), and the product's and Windows' own versions
(`reporter.product_version`, `.tool_version`, `.windows`). Each has to be one that could have
written this file: a Desktop version in the grammar the product's compatibility data names versions
by (compat/desktopdata.py VERSION_KEY), each part one Windows' file version can hold; a product
version that is one of this repository's releases, later than v0.1.0-beta - the last one with no
report of its own - and published before the report was written; the same version again as the
tool's, because the product is the only writer there is; Windows 10 or later. It names the setup,
not the binary: the format carries no digest of Antigravity, and nothing here can prove that a
person did not write the numbers by hand. That is why Reported grants nothing.

Counting (docs/ROADMAP.md): a report is worked when at least one delivered record ended in
`recovered`; failed when at least one delivered record ended in `recovery_turn_failed`, `failed`
or `terminal_failure`; neither when no delivered record ended in either, which includes a report
with nothing delivered; and both when it is worked and failed at once. Only filed reports count,
and a report's own levels and verdict never do.
"""
from __future__ import annotations

import calendar
import copy
import json
from pathlib import Path
import re
import sys
import time

_SRC = str(Path(__file__).resolve().parents[1] / "src")
if _SRC not in sys.path:
    sys.path.insert(0, _SRC)

from antigravity_auto_resume import machine  # noqa: E402
from antigravity_auto_resume.compat import desktopdata  # noqa: E402
from antigravity_auto_resume.compat import reported as product_reported  # noqa: E402
from antigravity_auto_resume.ownreport import evidence as product_evidence  # noqa: E402
from antigravity_auto_resume.domain import vocabulary as words  # noqa: E402
from antigravity_auto_resume.domain.compat_vocabulary import CompatState  # noqa: E402

FORMAT = "antigravity-auto-resume-compat-evidence/1"
INDEX_FORMAT = "antigravity-auto-resume-compat-community/1"
COMMUNITY = "docs/evidence/community"
MAX_BYTES, MAX_RECORDS = 1_000_000, 500
MAX_COUNT = 10 ** 6
MAX_PROSE = 1000
SKEW = 86400                                     # a clock a day ahead is still believed
# Nothing a report can say happened before this repository's first commit, 2026-12-08.
FLOOR = calendar.timegm((2026, 12, 8, 0, 0, 0))

OTHER = "other"                                  # what the product writes for a word it does not know
CATEGORIES = frozenset(words.FailureCategory) | {OTHER}
STATES = frozenset(words.RecordState) | {OTHER}
REASONS = frozenset(words.ReasonCode) | {OTHER}
TURN_STATUSES = frozenset(words.TurnStatus) | {OTHER}
GATES = len(words.GateName)                       # a record cannot pass more gates than there are

# The ten capabilities a recovery a record shows can exercise: a report names these and no
# others; the rest of domain/compat_vocabulary.py Capability is not something a record can show.
REPORTABLE = ("engine_present", "exact_thread_recovery", "loaded_state_detection",
              "outcome_observation", "projection_freshness", "recovery_turn_tracking",
              "thread_eligibility", "usage_limit_detection", "usage_probe", "usage_reset_hint")
GATE = tuple(product_evidence.GATE)
# An outcome the product observed. `outcome_unverified` says it could not observe one.
OUTCOMES = frozenset(machine.OUTCOMES) - {"outcome_unverified"}
# The counting rule is the product's own (ownreport/evidence.py graded, which its own report counts this PC's
# records by): one rule, so a report filed here and one read on the PC are counted alike.
WORKED, FAILED = product_evidence.WORKED, product_evidence.FAILED
VERIFIED, CHECKED = CompatState.VERIFIED.value, CompatState.CHECKED.value
LEVELS = (VERIFIED, CHECKED, None)
VERDICTS = ("PASS", "CHECKED", "NONE")

TOP_KEYS = frozenset({"format", "antigravity_version", "verdict", "recorded_at", "recorded_by", "reporter",
                      "attribution", "local_checks", "records", "capabilities", "note"})
REPORTER_KEYS = frozenset({"github_login", "tool", "tool_version", "product_version", "windows"})
ATTRIBUTION_KEYS = frozenset({"rule", "window", "basis"})
LOCAL_KEYS = frozenset({"reports", "first", "last", "covers"})
RECORD_KEYS = frozenset({"detected_at", "delivered_at", "outcome_at", "category", "state", "reason",
                         "turn_status", "gates_passed", "progress_items"})
CAPABILITY_KEYS = frozenset({"confirmed", "missed", "last_confirmed", "level"})
# What a report may carry beside those: `advanced_records`, the records an advanced-edition feature carried by a route of
# its own, with RECORD_KEYS each, counted apart as the advanced edition's Reported and never read by recompute(); and
# `credit`, the sender's own choice to be named in the contributors list - a boolean, never a name: the login credited is
# the pull request's author as GitHub reports it (build/community_file.py credit_files).
OPTIONAL_KEYS = frozenset({"advanced_records", "credit"})
# No advanced edition of this product has been released, so no machine can have such records yet and a report that
# carries them is refused. The release that brings the advanced edition sets this, and everything below is ready for it.
ADVANCED_RELEASED = False

LOGIN = re.compile(r"[A-Za-z0-9](?:[A-Za-z0-9]|-(?=[A-Za-z0-9])){0,38}")
# Names Windows gives to devices, which no folder can have there (LOGIN already keeps out the dots,
# spaces and `$` of the rest of the list, such as conin$). Compared casefolded.
RESERVED = frozenset({"con", "prn", "aux", "nul"} | {"com%d" % n for n in range(10)}
                     | {"lpt%d" % n for n in range(10)})
VERSION = desktopdata.VERSION_KEY                # an Antigravity Desktop version as the compatibility data names it
SPELLED = re.compile(r"[0-9]{1,9}(?:\.[0-9]{1,9}){2,3}")    # the same, however it is spelled
MAX_PART = 0xFFFF                                # a Windows file version is four 16-bit parts
# The one writer of a report's body: this product (ownreport/). Its tool_version is its own product_version.
TOOL = "antigravity-auto-resume"
PRODUCT = re.compile(r"(\d{1,4})\.(\d{1,4})\.(\d{1,4})(?:-(alpha|beta)(?:\.([2-9]|[1-9][0-9]{1,2}))?)?")
STAGES = {"alpha": 0, "beta": 1, None: 2}        # a pre-release comes before its final
LAST_WITHOUT_REPORT = "0.1.0-beta"               # the last release that has no compatibility report of its own
WINDOWS = re.compile(r"10\.0\.(\d{5})")
FIRST_WINDOWS_BUILD = 10240                      # Windows 10's first build
TIME = re.compile(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ")

# The sentences a filed report carries: ours, never the sender's. The filer and the maintainer's
# tool both write them from here, through filed_copy().
OURS = {
    "recorded_by": "a contributor's Windows machine, through %s %s",
    "rule": "a record counts for this version only when the product's compatibility log lines before "
            "and after it - or the Antigravity Desktop version installed now - name this version and "
            "no other",
    "note": "Reported by someone other than the maintainer: counts, states and times from their "
            "own machine, kept apart from this project's own evidence. It does not raise any "
            "version's tier and does not change what the product allows itself to do.",
}

# data/reported.json's own comment, word for word: project() writes the whole file, and
# tests/test_reported_data.py holds it equal to what the index gives.
COUNTS_COMMENT = [
    "Reported: other people's filed compatibility reports, counted per Antigravity Desktop version.",
    "src/antigravity_auto_resume/compat/reported.py reads this file only to show the counts. Nothing",
    "that decides reads it, and it is not the compatibility data: antigravity_compat.json carries",
    "no counts. Each report counts as worked, failed, neither, or both at once, so",
    "worked + failed - both + neither = reports: one report per GitHub login per Antigravity Desktop",
    "version, so these are reports, not machines.",
]


# ------------------------------------------------------------------------------ small readers
def moment(value):
    """Seconds since the epoch for `2026-12-22T17:27:30Z`, or None for anything else."""
    if not isinstance(value, str) or not TIME.fullmatch(value):
        return None
    try:
        return calendar.timegm(time.strptime(value, "%Y-%m-%dT%H:%M:%SZ"))
    except (ValueError, OverflowError):
        return None


def iso(seconds) -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(seconds))


def is_count(value, limit=MAX_COUNT) -> bool:
    return not isinstance(value, bool) and isinstance(value, int) and 0 <= value <= limit


def decode(raw, limit=MAX_BYTES):
    """The bytes as a JSON value by the product's own hardened reading (compat/reported.py): a cap before anything
    is parsed, no duplicate key, no NaN or infinity, no deep nesting. Raises desktopdata.DataRefused."""
    return product_reported._decode(raw, limit)


def file_name(version: str) -> str:
    """antigravity-<version>.json, the one name a report for that version has."""
    return "antigravity-%s.json" % version


def canonical_path(login: str, version: str) -> str:
    return "%s/%s/%s" % (COMMUNITY, login, file_name(version))


def version_key(value):
    """The order the product gives an Antigravity Desktop version: its four numbers, a missing fourth as 0, or
    None for what is not one. Reads every spelling of a version, so that `canonical_version` can say the one."""
    if not isinstance(value, str) or not SPELLED.fullmatch(value):
        return None
    parts = [int(part) for part in value.split(".")]
    return tuple(parts + [0] * (4 - len(parts))) if max(parts) <= MAX_PART else None


def canonical_version(value):
    """An Antigravity Desktop version as the product writes it (probes.desktop_version()), or None.

    `2.38.0`, `02.38.0` and `2.38.0.0` are one Desktop with several spellings; this is the one spelling: no
    leading zero, and a fourth part only when it is not zero."""
    key = version_key(value)
    return None if key is None else ".".join(str(part) for part in (key if key[3] else key[:3]))


def desktop_version(value) -> bool:
    """An Antigravity Desktop version the product's compatibility data could name, in its one spelling, and so
    safe as a file and branch name: digits and dots only."""
    return (isinstance(value, str) and bool(VERSION.fullmatch(value)) and canonical_version(value) == value)


def login_name(value) -> bool:
    """A GitHub login that can also be a folder on every checkout of this repository."""
    return isinstance(value, str) and bool(LOGIN.fullmatch(value)) and value.casefold() not in RESERVED


def product_key(value):
    """A release's place in this product's own order - alpha, beta and beta.2 before their final - or None."""
    found = PRODUCT.fullmatch(value) if isinstance(value, str) else None
    if not found:
        return None
    major, minor, patch, stage, number = found.groups()
    return int(major), int(minor), int(patch), STAGES[stage], int(number or 1)


# ------------------------------------------------------------------------------ the report
class _Reading:
    def __init__(self, report, now):
        self.report, self.now, self.refusals = report, now, []
        self.written = None

    def refuse(self, text):
        self.refusals.append(text)

    def when(self, value, field, *, required=False):
        """A time the report states: well formed, not before the project, not after it was written."""
        if value is None:
            if required:
                self.refuse("%s is missing" % field)
            return None
        seconds = moment(value)
        if seconds is None:
            self.refuse("%s is not a UTC time like 2026-12-22T17:27:30Z" % field)
            return None
        if seconds < FLOOR:
            self.refuse("%s is before this project existed" % field)
        elif seconds > self.now + SKEW:
            self.refuse("%s is in the future" % field)
        elif self.written is not None and seconds > self.written:
            self.refuse("%s is after the report was written" % field)
        return seconds

    def prose(self, value, field):
        if not isinstance(value, str) or len(value) > MAX_PROSE:
            self.refuse("%s is not a sentence of at most %d characters" % (field, MAX_PROSE))


def inspect(raw, *, author=None, now=None, releases=None):
    """(report, refusals, recomputed) for a file's bytes.

    `refusals` non-empty means the file is refused; each is fixed text naming a field of the
    format, never a value from the file. `recomputed` lists what `recompute` changes: reported,
    not refused. `author` is the login that opened the pull request, when there is one.
    `releases` maps this repository's tags to when each was made; None skips that one rule.
    """
    now = time.time() if now is None else now
    if not isinstance(raw, (bytes, bytearray)):
        return None, ["the file is not bytes"], []
    raw = bytes(raw)
    if len(raw) > MAX_BYTES:
        return None, ["the file is larger than 1 MB"], []
    if raw.startswith(b"\xef\xbb\xbf"):
        return None, ["the file starts with a byte-order mark"], []
    try:
        raw.decode("utf-8")
    except UnicodeDecodeError:
        return None, ["the file is not UTF-8"], []
    try:
        report = decode(raw, MAX_BYTES)
    except desktopdata.DataRefused as error:
        return None, ["the file is not JSON the product would read: %s" % error.code], []
    if not isinstance(report, dict):
        return None, ["the file is not one JSON object"], []
    missing, extra = sorted(TOP_KEYS - set(report)), set(report) - TOP_KEYS - OPTIONAL_KEYS
    if missing or extra:
        said = (["missing " + ", ".join(missing)] if missing else []) + (
            ["%d the format does not have" % len(extra)] if extra else [])
        return report, ["keys: " + "; ".join(said)], []

    reading = _Reading(report, now)
    _envelope(reading, author, releases)
    _local_checks(reading)
    records = _records(reading)
    _optional(reading, records)
    _capabilities(reading, records)
    if reading.refusals:
        return report, reading.refusals, []
    return report, [], changes(report)


def _envelope(reading, author, releases):
    report, refuse = reading.report, reading.refuse
    if report["format"] != FORMAT:
        refuse("format is not %s" % FORMAT)
    if not desktop_version(report["antigravity_version"]):
        refuse("antigravity_version is not an Antigravity Desktop version, written as the product "
               "writes it (like 2.38.0: no leading zero, no fourth part of .0)")
    if report["verdict"] not in VERDICTS:
        refuse("verdict is not PASS, CHECKED or NONE")
    reading.written = None
    written = reading.when(report["recorded_at"], "recorded_at", required=True)
    reading.written = written
    reading.prose(report["recorded_by"], "recorded_by")
    reading.prose(report["note"], "note")

    attribution = report["attribution"]
    if not isinstance(attribution, dict) or set(attribution) != ATTRIBUTION_KEYS:
        refuse("attribution: its keys are not basis, rule, window")
    else:
        reading.prose(attribution["rule"], "attribution.rule")
        if attribution["window"] is not None or attribution["basis"] is not None:
            refuse("attribution.window and .basis are for a window set by hand; a report sets neither")

    sender = report["reporter"]
    if not isinstance(sender, dict) or set(sender) != REPORTER_KEYS:
        refuse("reporter: its keys are not " + ", ".join(sorted(REPORTER_KEYS)))
        return
    login = sender["github_login"]
    if not isinstance(login, str) or not LOGIN.fullmatch(login):
        refuse("reporter.github_login is not a GitHub login")
    elif not login_name(login):
        refuse("reporter.github_login is a name Windows keeps for a device, which no folder can have")
    elif author is not None and login != author:
        refuse("reporter.github_login is not the login that opened the pull request")
    # The fingerprint: the setup that measured, each part one that could have written this file.
    product = product_key(sender["product_version"])
    if sender["tool"] != TOOL:
        refuse("reporter.tool is not %s, the one program that writes a report" % TOOL)
    elif not isinstance(sender["tool_version"], str) or sender["tool_version"] != sender["product_version"]:
        refuse("reporter.tool_version is not the product_version, as a report %s writes names it" % TOOL)
    if product is None:
        refuse("reporter.product_version is not a release of this product")
    elif product <= product_key(LAST_WITHOUT_REPORT):
        refuse("reporter.product_version is not a release that writes a report: the first comes after v%s"
               % LAST_WITHOUT_REPORT)
    elif releases is not None:
        made = releases.get("v" + sender["product_version"])
        if made is None:
            refuse("reporter.product_version is not one of this repository's releases")
        elif written is not None and made > written + SKEW:
            refuse("reporter.product_version was not released yet when the report was written")
    build = WINDOWS.fullmatch(sender["windows"]) if isinstance(sender["windows"], str) else None
    if not build or int(build.group(1)) < FIRST_WINDOWS_BUILD:
        refuse("reporter.windows is not Windows 10 or later (10.0.NNNNN)")


def _local_checks(reading):
    checks, refuse = reading.report["local_checks"], reading.refuse
    if not isinstance(checks, dict) or set(checks) != LOCAL_KEYS:
        refuse("local_checks: its keys are not covers, first, last, reports")
        return
    if not is_count(checks["reports"]):
        refuse("local_checks.reports is not a count")
    first = reading.when(checks["first"], "local_checks.first")
    last = reading.when(checks["last"], "local_checks.last")
    passed = checks["reports"] != 0 if is_count(checks["reports"]) else None
    if ((passed is not None and passed == (checks["first"] is None))
            or (checks["first"] is None) != (checks["last"] is None)):
        refuse("local_checks: first and last are set exactly when a check passed")
    if first is not None and last is not None and first > last:
        refuse("local_checks: first is after last")
    covers = checks["covers"]
    if (not isinstance(covers, list) or not all(isinstance(name, str) for name in covers)
            or len(set(covers)) != len(covers) or not set(covers) <= set(REPORTABLE)):
        refuse("local_checks.covers names something that is not one of the ten capabilities, or twice")


def _records(reading, listed="records", records=None):
    records, refuse = reading.report[listed] if records is None else records, reading.refuse
    if not isinstance(records, list) or len(records) > MAX_RECORDS:
        refuse("%s is not a list of at most %d" % (listed, MAX_RECORDS))
        return []
    for number, record in enumerate(records, 1):
        where = "%s[%d]" % (listed, number)
        if not isinstance(record, dict) or set(record) != RECORD_KEYS:
            refuse("%s: its keys are not %s" % (where, ", ".join(sorted(RECORD_KEYS))))
            continue
        found = reading.when(record["detected_at"], where + ".detected_at", required=True)
        delivered = reading.when(record["delivered_at"], where + ".delivered_at")
        ended = reading.when(record["outcome_at"], where + ".outcome_at")
        for earlier, later, names in ((found, delivered, "detected_at, delivered_at"),
                                      (delivered, ended, "delivered_at, outcome_at"),
                                      (found, ended, "detected_at, outcome_at")):
            if earlier is not None and later is not None and later < earlier:
                refuse("%s: %s are out of order" % (where, names))
        for field, vocabulary in (("category", CATEGORIES), ("state", STATES),
                                  ("reason", REASONS), ("turn_status", TURN_STATUSES)):
            value = record[field]
            if value is not None and (not isinstance(value, str) or value not in vocabulary):
                refuse("%s.%s is not one of the product's own words" % (where, field))
        if not is_count(record["gates_passed"], GATES):
            refuse("%s.gates_passed is not a count of the product's %d gates" % (where, GATES))
        # The product does not read Antigravity's conversation files for a report, so it counts no items.
        if record["progress_items"] is not None:
            refuse("%s.progress_items is not null, and the product counts no items for a report" % where)
    return records


def _optional(reading, records):
    """The two keys a report may carry beside the format's own (OPTIONAL_KEYS), each held to its rule."""
    report, refuse = reading.report, reading.refuse
    if "credit" in report and not isinstance(report["credit"], bool):
        refuse("credit is not true or false")
    if "advanced_records" in report:
        advanced = report["advanced_records"]
        if not ADVANCED_RELEASED:
            refuse("advanced_records: no advanced edition of this product is released, so no report has any")
        elif not isinstance(advanced, list) or not advanced or len(records) + len(advanced) > MAX_RECORDS:
            refuse("advanced_records is not a list of 1 to %d, with records counted in" % MAX_RECORDS)
        else:
            _records(reading, "advanced_records", advanced)


def advanced_graded(report):
    """What a report's advanced_records say, in the Reported grade's two words, or None where it has none. Counted
    apart: never in graded(), recompute(), the verdict, a level or the counts a release ships."""
    advanced = report.get("advanced_records")
    return product_evidence.graded(advanced) if advanced else None


def credited(report) -> bool:
    """Whether the sender chose to be named in the contributors list: `credit` true, exactly."""
    return report.get("credit") is True


def _capabilities(reading, records):
    capabilities, refuse = reading.report["capabilities"], reading.refuse
    if not isinstance(capabilities, dict) or set(capabilities) != set(REPORTABLE):
        refuse("capabilities: its keys are not the ten capabilities a report names")
        return
    for name in REPORTABLE:
        entry = capabilities[name]
        where = "capabilities." + name
        if not isinstance(entry, dict) or set(entry) != CAPABILITY_KEYS:
            refuse("%s: its keys are not %s" % (where, ", ".join(sorted(CAPABILITY_KEYS))))
            continue
        counted = [entry[field] for field in ("confirmed", "missed")]
        if not all(is_count(value, MAX_RECORDS) for value in counted):
            refuse("%s: confirmed and missed are not counts" % where)
        elif sum(counted) > len(records):
            refuse("%s counts more judgements than the report has records" % where)
        reading.when(entry["last_confirmed"], where + ".last_confirmed")
        if entry["level"] not in LEVELS:
            refuse("%s.level is not VERIFIED, CHECKED or null" % where)


# ------------------------------------------------------------------------------ recomputed
def recompute(report) -> dict:
    """The report with each level and the verdict worked out again from its own records.

    It only ever lowers: a VERIFIED the records do not support (confirmed, nothing missed, a
    delivered recovery seen to an outcome, and the two gate capabilities verified with it)
    becomes CHECKED where the local checks cover it and null where they do not; a CHECKED the
    local checks do not cover becomes null. Nothing is raised, and it is idempotent."""
    kept = copy.deepcopy(report)
    covers = set(report["local_checks"]["covers"])
    delivered = any(record["delivered_at"] and record["state"] in OUTCOMES for record in report["records"])

    def fallback(name):
        return CHECKED if name in covers else None

    levels = {}
    for name, entry in report["capabilities"].items():
        level = entry["level"]
        if level == VERIFIED and not (entry["confirmed"] and not entry["missed"] and delivered):
            level = fallback(name)
        if level == CHECKED and name not in covers:
            level = None
        levels[name] = level
    if VERIFIED in levels.values() and not all(levels.get(name) == VERIFIED for name in GATE):
        levels = {name: fallback(name) if level == VERIFIED else level for name, level in levels.items()}
    for name, level in levels.items():
        kept["capabilities"][name]["level"] = level
    present = [level for level in levels.values() if level]
    kept["verdict"] = "PASS" if VERIFIED in present else (CHECKED if present else "NONE")
    return kept


def changes(report) -> list:
    """What recompute() changes, as fixed text naming only fields of the format."""
    again = recompute(report)
    said = ["capabilities.%s: %s is more than its records show; kept as %s"
            % (name, report["capabilities"][name]["level"], again["capabilities"][name]["level"] or "null")
            for name in REPORTABLE if again["capabilities"][name]["level"] != report["capabilities"][name]["level"]]
    if again["verdict"] != report["verdict"]:
        said.append("verdict: %s is more than its records show; kept as %s" % (report["verdict"], again["verdict"]))
    return said


def filed_copy(report) -> dict:
    """The file as it is kept: recomputed, with every sentence in it one of ours."""
    kept = recompute(report)
    kept["recorded_by"] = OURS["recorded_by"] % (report["reporter"]["tool"], report["reporter"]["tool_version"])
    kept["attribution"]["rule"] = OURS["rule"]
    kept["note"] = OURS["note"]
    return kept


def encode(report) -> bytes:
    """The bytes a filed report has: two-space JSON, ASCII, one newline at the end."""
    return (json.dumps(report, indent=2, ensure_ascii=True) + "\n").encode("ascii")


# ------------------------------------------------------------------------------ counted
def graded(report) -> dict:
    """What one report says, in the two words the Reported grade counts (docs/ROADMAP.md).

    Only delivered records speak. Neither is neither of them - nothing delivered, or every
    delivered record ended some other way - and both is both at once, shown, not resolved."""
    return product_evidence.graded(report["records"])


def tally(graded_reports) -> dict:
    """reports, worked, failed, neither and both, from what each report said."""
    said = list(graded_reports)
    return {"reports": len(said), **{word: sum(1 for one in said if one[word])
                                     for word in ("worked", "failed", "neither", "both")}}


def index_entry(path, report) -> dict:
    """One filed report as the index lists it, from its recomputed reading."""
    again = recompute(report)
    levels = [entry["level"] for entry in again["capabilities"].values() if entry["level"]]
    says = graded(report)
    advanced = advanced_graded(report)
    apart = ({} if advanced is None else
             {"advanced": {"records": len(report["advanced_records"]), "worked": advanced["worked"],
                           "failed": advanced["failed"]}})
    return {"reported_by": report["reporter"]["github_login"], "path": path,
            "recorded_at": report["recorded_at"], "verdict": again["verdict"],
            "records": len(report["records"]),
            "delivered": sum(1 for record in report["records"] if record["delivered_at"]),
            "verified": levels.count(VERIFIED), "checked": levels.count(CHECKED),
            "product_version": report["reporter"]["product_version"],
            "worked": says["worked"], "failed": says["failed"], **apart}


def build_index(reports, *, generated_at=None) -> dict:
    """docs/evidence/community/index.json for the filed reports, {path: report}.

    A listing, not a claim: the Reported grade and nothing else."""
    versions = {}
    for path, report in sorted(reports.items()):
        versions.setdefault(report["antigravity_version"], []).append(index_entry(path, report))
    listing = {}
    for version, entries in sorted(versions.items()):
        listing[version] = {"reported": tally(graded_of_entry(entry) for entry in entries),
                            "reports": entries}
        # The advanced edition's own routes, counted apart and only where a report carried them.
        advanced = [entry["advanced"] for entry in entries if "advanced" in entry]
        if advanced:
            listing[version]["advanced"] = tally(graded_of_entry(entry) for entry in advanced)
    return {"format": INDEX_FORMAT,
            "generated_at": iso(time.time() if generated_at is None else generated_at),
            "grade": "REPORTED",
            "grants": "nothing: Reported is a grade of its own beside VERIFIED, CHECKED and "
                      "COMPATIBLE and never becomes one of them; no version's tier comes from a "
                      "report, and a version whose own evidence says nothing stays compatible "
                      "however many arrive",
            "versions": listing}


def graded_of_entry(entry) -> dict:
    worked, failed = bool(entry["worked"]), bool(entry["failed"])
    return {"worked": worked, "failed": failed, "neither": not (worked or failed), "both": worked and failed}


def project(index) -> dict:
    """The counts file a release carries (src/antigravity_auto_resume/data/reported.json)."""
    return {"_comment": list(COUNTS_COMMENT), "format": product_reported.FORMAT,
            "versions": [dict(version=version, **{name: held["reported"][name]
                                                  for name in product_reported.COUNTS})
                         for version, held in sorted((index or {}).get("versions", {}).items())]}


def build_readme(index) -> str:
    """docs/evidence/community/README.md for an index: what the folder is, and what it adds up to.

    Written from the index alone, so it says nothing the index does not, and
    tests/test_reported_data.py holds the file equal to this. ASCII, one newline at the end."""
    versions = (index or {}).get("versions", {})
    lines = ["# Reported: what other people's machines say", "",
             "Compatibility reports people sent, each from the report Antigravity Auto Resume makes of its"
             " own records on their Windows machine"
             " ([how to send one](../../CONTRIBUTING.md#sending-a-compatibility-report)). Each file holds"
             " counts, states and times from that machine - no conversation text, no identifiers, no"
             " paths.", "",
             "**Reported is a grade of its own.** What is known about an Antigravity Desktop version is said with four"
             " words, and they are a ladder: *verified*, *checked*, *compatible*, and *failed here*."
             " Reported is not one of them and never becomes one. Nothing can prove that a report was"
             " not written by hand on the machine that sent it, so a report never moves a version up"
             " the ladder. It is shown beside the version, with the number of reports that said the"
             " same thing. A version whose own evidence says nothing stays *compatible* however many"
             " reports arrive.", "",
             "A report is counted as **worked** when at least one of its records was delivered and"
             " ended in the state `recovered`; as **failed** when at least one delivered record ended"
             " in `recovery_turn_failed`, `failed` or `terminal_failure`; and as **neither** when no"
             " delivered record ended in either, which includes a report that delivered nothing. One"
             " report can be counted as both, and that is shown rather than resolved. There is one"
             " report per GitHub login per Antigravity Desktop version, so these are reports, not machines.", "",
             "Every conclusion in a report is recomputed from the records it carries when it is filed,"
             " and every sentence in it is replaced by one of ours, so nothing here is displayed as its"
             " sender wrote it.", "",
             "| Desktop version | Reports | Worked | Failed | Neither | Both |",
             "| --- | --- | --- | --- | --- | --- |"]
    for version, held in sorted(versions.items()):
        said = held["reported"]
        lines.append("| `%s` | %d | %d | %d | %d | %d |" % (version, said["reports"], said["worked"],
                                                           said["failed"], said["neither"], said["both"]))
    if not versions:
        lines.append("| - | none yet | - | - | - | - |")
    lines += ["", "### Every report", "",
              "| Desktop version | Reported by | Says | Records | Delivered | Recorded |",
              "| --- | --- | --- | --- | --- | --- |"]
    for version, held in sorted(versions.items()):
        for entry in held["reports"]:
            says = ", ".join(word for word in ("worked", "failed") if entry[word]) or "neither"
            lines.append("| `%s` | [%s](%s/) | %s | %d | %d | %s |"
                         % (version, entry["reported_by"], entry["reported_by"], says,
                            entry["records"], entry["delivered"], entry["recorded_at"][:10]))
    if not versions:
        lines.append("| - | - | - | - | - | - |")
    advanced = [(version, held["advanced"]) for version, held in sorted(versions.items()) if "advanced" in held]
    if advanced:
        lines += ["", "### The advanced edition's own routes", "",
                  "Records an advanced-edition feature carried by a route of its own, which a report keeps apart from"
                  " the standard route's. Counted by the same rule, and Reported only: they move no verdict, no tier"
                  " and none of the counts above.", "",
                  "| Desktop version | Reports | Worked | Failed | Neither | Both |",
                  "| --- | --- | --- | --- | --- | --- |"]
        for version, said in advanced:
            lines.append("| `%s` | %d | %d | %d | %d | %d |" % (version, said["reports"], said["worked"],
                                                               said["failed"], said["neither"], said["both"]))
    lines += ["", "Written by build/community_report.py whenever a report is filed or withdrawn - by"
              " .github/workflows/community-file.yml, or by the maintainer's tool - from index.json."
              " Do not edit it by hand: tests/test_reported_data.py holds it equal to what that code"
              " writes.", ""]
    return "\n".join(lines)
