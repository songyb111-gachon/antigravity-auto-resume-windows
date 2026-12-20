# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""One Desktop version from the standard own report, in the project's submission envelope."""
from __future__ import annotations

import re

from antigravity_auto_resume.ownreport import document as own, evidence
from antigravity_auto_resume.ownreport.document import (
    MAX_BYTES, PRODUCT_VERSION, RULE, WINDOWS, DocumentError, DocumentRefusal, DocumentRefused,
    VERDICTS, check_parts, encode, keys as _keys, moment as _time, windows_version)

FORMAT = "antigravity-auto-resume-compat-evidence/1"
TOOL = "antigravity-auto-resume"
REPOSITORY = "songyb111-gachon/antigravity-auto-resume-windows"
RECORDED_BY = "Antigravity Auto Resume %s (advanced edition), on a contributor's Windows machine"
NOTE = ("Content-free: counts, states and times from this machine's own records, with no conversation text, "
        "identifiers or paths, counted only towards the Reported grade beside the version and never towards a "
        "version's tier.")
LOGIN = re.compile(r"\A[A-Za-z0-9](?:[A-Za-z0-9]|-(?=[A-Za-z0-9])){0,38}\Z")
RESERVED = frozenset({"con", "prn", "aux", "nul"} | {"com%d" % n for n in range(10)}
                     | {"lpt%d" % n for n in range(10)})
TOP_KEYS = ("format", "antigravity_version", "verdict", "recorded_at", "recorded_by", "reporter", "attribution",
            "local_checks", "records", "capabilities", "note")
REPORTER_KEYS = ("github_login", "tool", "tool_version", "product_version", "windows")
ATTRIBUTION_KEYS = ("rule", "window", "basis")


def check_login(login) -> str:
    """`login` as a report may be filed under, or DocumentRefused."""
    if not isinstance(login, str) or not LOGIN.match(login):
        raise DocumentRefused(DocumentRefusal.LOGIN_INVALID)
    if login.casefold() in RESERVED:
        raise DocumentRefused(DocumentRefusal.LOGIN_RESERVED)
    if login.casefold() == REPOSITORY.split("/")[0].casefold():
        raise DocumentRefused(DocumentRefusal.LOGIN_OWNER)
    return login


def assemble(report, login) -> dict:
    """Copy the current Desktop version's standard report body into the public submission format."""
    login = check_login(login)
    own.check(report)
    current = report["engine"]["current"]
    entry = next(item for item in report["versions"] if item["antigravity_version"] == current)
    body = entry["body"]
    if body is None:
        raise DocumentRefused(entry["refusal"])
    version = report["product_version"]
    made = {"format": FORMAT, "antigravity_version": body["antigravity_version"], "verdict": body["verdict"],
            "recorded_at": report["recorded_at"], "recorded_by": RECORDED_BY % version,
            "reporter": {"github_login": login, "tool": TOOL, "tool_version": version,
                         "product_version": version, "windows": report["windows"]},
            "attribution": {"rule": RULE, "window": None, "basis": None},
            "local_checks": body["local_checks"], "records": body["records"],
            "capabilities": body["capabilities"], "note": NOTE}
    check(made)
    return made


def check(document) -> bytes:
    """The document's bytes, once it is the format exactly and nothing in it can be anything but a
    time, a version, a count or a closed word; DocumentRefused when it is more than the project
    takes, DocumentError when it is anything else."""
    _keys(document, TOP_KEYS, "the report")
    if document["format"] != FORMAT or document["verdict"] not in VERDICTS:
        raise DocumentError("the format or the verdict is not the format's")
    if not isinstance(document["antigravity_version"], str) or not evidence.VERSION.fullmatch(document["antigravity_version"]):
        raise DocumentError("antigravity_version is not a Desktop version")
    _time(document["recorded_at"], "recorded_at", required=True)
    reporter = document["reporter"]
    _keys(reporter, REPORTER_KEYS, "reporter")
    check_login(reporter["github_login"])
    version = reporter["product_version"]
    if (reporter["tool"] != TOOL or not isinstance(version, str) or not PRODUCT_VERSION.match(version)
            or reporter["tool_version"] != version or document["recorded_by"] != RECORDED_BY % version):
        raise DocumentError("the report does not name this product as its writer, by its own version")
    if not isinstance(reporter["windows"], str) or not WINDOWS.match(reporter["windows"]):
        raise DocumentError("reporter.windows is not Windows 10 or later as it reports itself")
    if document["attribution"] != {"rule": RULE, "window": None, "basis": None} or document["note"] != NOTE:
        raise DocumentError("the rule or the note is not the format's sentence")
    _keys(document["attribution"], ATTRIBUTION_KEYS, "attribution")

    check_parts(document)

    raw = encode(document)
    if len(raw) > MAX_BYTES:
        raise DocumentRefused(DocumentRefusal.TOO_LARGE)
    return raw
