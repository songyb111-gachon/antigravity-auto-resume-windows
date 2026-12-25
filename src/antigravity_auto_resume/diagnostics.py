"""A diagnostics bundle a person can read before deciding whether to share it.

Built locally and written to a file the user picks; nothing here sends anything. It
holds what is needed to understand a recovery that went wrong - versions, the watcher's
health, settings, every record's state, reason and gates, the content-free journal and
the tail of the logs - and it is redacted before it is written:

* conversation and interruption ids become aliases that are consistent inside one
  bundle, so a timeline can be followed, but that no one can map back to a real id -
  the key is random and discarded with the bundle;
* file-system paths, the Windows user name and anything shaped like an e-mail address
  are replaced.

The logs never contained prompts, replies or tool output. `errors.log` holds exception
tracebacks whose messages are not filtered; they are redacted the same way, and the
bundle says so, so the reader knows to look before sharing.

What the edition's plug adds (P10) is redacted the same way too, word by word. The standard
edition adds nothing, and its bundle is what it always was.
"""
from __future__ import annotations

from bisect import bisect_left, bisect_right
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
from string import ascii_lowercase, ascii_uppercase
import sys
import time
import unicodedata

from . import config, interface, logbook, machine, oncewords, startup
from .domain import ids
from .domain.plug import DEFER, EXTRA, Surface
from .settings import is_custom_text

LOG_LINES = 300

# What the file hides. The synthetic cases in tests/data/redaction_table.json
# cover the boundaries between private text and the error details a reader needs.
_BLANK = r"\x00-\x20\x85\xa0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000"
_MARKS = r"\u00ab\u00bb\u2018-\u201f\u2026\u3001\u3008-\u3011\uff01\uff08\uff09\uff0c\uff1a\uff1b\uff1f"
_DOTS = r"\u3002\uff0e\uff61"
_ROOT = "(?:home|mnt|Users|root|tmp|var|etc|opt|usr|srv|media|private|Volumes|run)"
# A character of one folder's name, and the same where no path is known to have begun.
_PART = _BLANK + r"/\\\"'<>|:"
_NAME = "[^" + _PART + r"*?=,;()\[\]{}`]"
_START = r"(?<![0-9A-Za-z_.\-~$%/\\<])"
_CODED = r"(?ai:(?<![0-9A-Z])(?:[A-Z]%3A(?:%5C|%2F|[\\/])|%5C%5C|%2F" + _ROOT + "%2F))"
# The address of a page on the web stays, except what it says of this PC.
_WEB = "(?ai:(?:https?|wss?|ftp)://)(?=[^" + _BLANK + r"/\\\"'<>])"
_LEAD = "|".join((
    # Not the line break of "Error:\n" written out, nor the @ of an address in JSON inside JSON.
    r"[A-Za-z]:(?:/(?!/)|\\(?![nrt])|(?<![A-Za-z]..)\\)", r"\\\\(?!\\{0,16}u0040)", "//(?=[^" + _BLANK + "])", _START + "/" + _ROOT + "/",
    _START + r"(?<![\x80-\U0010ffff])/(?:[^" + _PART + "]{1,255}/(?=[^" + _BLANK + "])|[^" + _PART
    + r".]{0,255}\.[0-9A-Za-z])",
    _START + r"(?:\.{1,2}[\\/]){1,64}(?=[^" + _BLANK + "\"'])",
    _START + "~(?:(?![0-9])[^" + _PART + r"~]{1,64})?[\\/](?=[^" + _BLANK + "])",
    "%[A-Za-z_][^" + _PART + r"%]{0,63}%[\\/]", r"\$(?:[Ee][Nn][Vv]:)?[A-Za-z_][0-9A-Za-z_]{0,63}[\\/]",
    r"\$\{[^" + _BLANK + r"}/\\\"']{1,64}\}[\\/]", r"\$\([^()\"']{1,64}\)[\\/]"))
# Folders joined by a backslash with nothing before them: Clients\Acme.
_BARE = "(?<!" + _NAME + r")(?<!\\)(?:" + _NAME + r"{1,255})?(?:\\" + _NAME + "{1,255})+"
PATH_RE = re.compile("(?P<web>%s)|(?P<coded>%s)|(?P<lead>%s)|(?P<bare>%s)" % (_WEB, _CODED, _LEAD, _BARE))
_LEADS_RE = re.compile(_LEAD + "|" + _WEB)
_WEB_STOP_RE = re.compile("[" + _BLANK + r"\"'<>|\\`]|(?<![0-9A-Za-z])[A-Za-z]:[\\/]|" + _CODED + "|(?<=[=,;])/" + _ROOT + "/|" + _WEB)
_CODED_STOP_RE = re.compile("[" + _BLANK + r"\"'<>|&\\`]")
_BARE_STOP_RE = re.compile("[" + _BLANK + r"\"'<>|,;)\]}]|:(?=[" + _BLANK + "]|$)")
_WRITTEN_OUT_RE = re.compile(r"[^\\]*(?:\\(?:[nrtbf0]|u[0-9A-Fa-f]{4}|x[0-9A-Fa-f]{2})[^\\]*)+")
_REGISTRY_RE = re.compile(r"HK(?:CU|LM|CR|EY_CURRENT_USER|EY_LOCAL_MACHINE|EY_CLASSES_ROOT)\\", re.I | re.A)
_NAME_RE = re.compile(_NAME)
_NOT_SLASH_RE = re.compile(r"[^\\]")
_BLANK_RE = re.compile("[" + _BLANK + "]")
# An e-mail address: whatever stands before the @, and a domain that ends in a word.
_AT_RE = re.compile(r"@|%40|(?<!\\)\\+u0040")
_BOX_RE = re.compile("[^" + _BLANK + _MARKS + _DOTS + r"\"(),:;<>@\[\]\\]")
_WORD = r"[^\x00-\x40\x5b-\x60\x7b-\x7f" + _BLANK[9:] + _MARKS + _DOTS + "]"
_DOMAIN_RE = re.compile(r"[^\x00-\x2c\x2f\x3a-\x40\x5b-\x5e\x60\x7b-\x7f" + _BLANK[9:] + _MARKS + "]+[." + _DOTS
                        + r"](?:[Xx][Nn]--[0-9A-Za-z\-]+|" + _WORD
                        + r"{2,})|\[(?:[Ii][Pp][Vv]6:)?[0-9A-Fa-f.:]{2,64}\]")
_FIELD_RE = re.compile(r"[0-9A-Za-z_.\-]")
# A conversation id wherever a line holds one, in either case.
UUID_RE = re.compile(ids.uuid_pattern(any_case=True) + "(?![0-9A-Fa-f])")
# Record ids are 64 hex characters; the log prints their first 12. Any run of 12 to 64
# hex characters is aliased: over-redacting a hash is harmless, missing an id is not.
KEY_RE = re.compile(r"(?<![0-9A-Za-z])[0-9a-f]{12,%d}(?![0-9A-Za-z])" % ids.INTERRUPTION_ID_LENGTH)
_PLAIN_RE = re.compile(r'[^"\\\r\n]*')
_ESCAPE_RE = re.compile(r'\\(?:(["\\/bfnrt])|u([0-9A-Fa-f]{4}))')
_ESCAPES = {"b": "\b", "f": "\f", "n": "\n", "r": "\r", "t": "\t"}


def _slashes(value: str, end: int, floor: int = 0) -> int:
    """How many backslashes stand right before `end`."""
    at = end
    while at > floor and value[at - 1] == "\\":
        at -= 1
    return end - at


def _blank(value: str, at: int) -> bool:
    return bool(_BLANK_RE.match(value, at))


def _ends_quote(value: str, at: int, most: int) -> bool:
    """Whether what follows the apostrophe at `at` can follow a closing quote."""
    return at + 1 >= most or value[at + 1] in ":,;.)]}|" or _blank(value, at + 1)


def _closes(value: str, at: int, separator: str, most: int) -> bool:
    """Whether the apostrophe at `at` closes a path. One within a component is legal: O'Neil, but also
    Users' Files, which only what comes after it tells from a closing quote. No name holds a colon."""
    if not _ends_quote(value, at, most):
        return False
    if value[at + 1:min(at + 2, most)] == ":":
        return True
    for later in range(at + 1, most):
        char = value[later]
        opens = value[later - 1] in "'\"([{=,:;" or _blank(value, later - 1)
        if char in "\r\n\"" or (opens and (char == "'" or _LEADS_RE.match(value, later, most))):
            return True
        if char == "\\" or char == separator or (char == "'" and _ends_quote(value, later, most)):
            return False
    return True


def _path_end(value: str, start: int, end: int, most: int) -> int:
    """Keep spaces through the closing quote or the next unambiguous boundary, `most` at the latest. In an
    unquoted path prefer losing extra prose to exposing a suffix; a colon and a space introduce an error
    message."""
    separator = value[end - 1]
    quote = value[start - 1] if start and value[start - 1] in "\"'" else None
    while end < most and value[end] not in "\r\n":
        char = value[end]
        if quote == "'":
            if char == "'" and _closes(value, end, separator, most):
                break
        elif char == '"':
            # The backslash of a quote written inside another string is the quote's.
            escape = _slashes(value, end, start)
            return end - escape if escape % 2 else end
        elif not quote and (char in "<>|\t" or (char == ":" and end + 1 < most and _blank(value, end + 1))
                            or (char == " " and _LEADS_RE.match(value, end + 1, most))):
            break
        end += 1
    return end


def _redaction_stop(pattern, value: str, at: int) -> int:
    found = pattern.search(value, at)
    return found.start() if found else len(value)


def _paths(value: str, known, begins):
    """Every path, whole, and whom a web address signs in as. One inside a JSON string ends with it."""
    at = floor = 0
    while found := PATH_RE.search(value, at):
        start, end = found.span()
        if found.lastgroup == "web":
            at = floor = _redaction_stop(_WEB_STOP_RE, value, end)
            host = min(spot if spot >= 0 else at for spot in (value.find(mark, end, at) for mark in "/?#"))
            if (sign := value.rfind("@", end, host)) >= 0:
                yield end, sign, "<user>"
            continue
        if found.lastgroup == "bare":
            if _REGISTRY_RE.match(value, start):
                at = end
                continue
            if _WRITTEN_OUT_RE.fullmatch(value, start, end):
                at = start + 1          # line breaks and tabs, not folders
                continue
            end = _redaction_stop(_BARE_STOP_RE, value, end)
        elif found.lastgroup == "coded":
            end = _redaction_stop(_CODED_STOP_RE, value, end)
        else:
            first = start
            if value.startswith("\\\\", start):
                while start > floor and _NAME_RE.match(value, start - 1):
                    start -= 1
            holds = _holding(known, begins, first)
            end = _path_end(value, start, end, holds[1] if holds else len(value))
            if end <= first:            # only the backslashes of an escaped quote
                at = _redaction_stop(_NOT_SLASH_RE, value, first)
                continue
        yield start, end, "<path>"
        at = floor = end


def _box_start(value: str, at: int, floor: int) -> int:
    """Where the mailbox before the @ at `at` begins; `at` when there is none."""
    if at > floor and value[at - 1] == '"':
        floor = max(floor, at - 258)
        depth, spot = _slashes(value, at - 1, floor), at - 1
        while (spot := value.rfind('"', floor, spot)) >= 0:
            before = spot - _slashes(value, spot, floor)
            if spot - before <= depth:
                # A quote that opens; the one before the @ of {"to":"@example" closes nothing.
                return spot if not before or value[before - 1] in "<>(,:;=[{'" or _blank(value, before - 1) else at
        return at
    start = at
    while start > floor and _BOX_RE.match(value, start - 1):
        start -= 1
    if value.startswith("//", start, at):
        start = value.rfind("/", start, at) + 1
    # A bracket, a quote or a field's name before it is not the mailbox's: mail=, {'
    for _ in range(2):
        while start < at and value[start] in "'`{|/=?&":
            start += 1
        mark = field = value.rfind("=", start, at)
        if mark < 0 or mark == at - 1:
            break
        while field > start and _FIELD_RE.match(value, field - 1):
            field -= 1
        if value[field] in "=.-0123456789" or (field > start and value[field - 1] not in "?&{|,#"):
            break
        start = mark + 1
    return start


def _mail(value: str):
    floor = 0
    for found in _AT_RE.finditer(value):
        domain = _DOMAIN_RE.match(value, found.end()) if found.start() >= floor else None
        if domain:
            start = _box_start(value, found.start(), floor)
            floor = domain.end()
            if start < found.start():
                yield start, floor, "<email>"


def _numeral(value: str, at: int) -> bool:
    """A digit of another script goes on with an id as 0 to 9 do."""
    return 0 <= at < len(value) and not value[at].isascii() and unicodedata.category(value[at])[0] == "N"


def _each(pattern, value: str, accept):
    at = 0
    while found := pattern.search(value, at):
        if accept(found.start(), found.end()):
            yield found
            at = found.end()
        else:
            at = found.start() + 1


def _literals(value: str):
    """Every JSON string: where it begins and ends, and, with an escape in it, what it says and where each
    character of that stands."""
    at = value.find('"')
    while at >= 0:
        if _slashes(value, at) % 2:
            at = value.find('"', at + 1)
            continue
        begin = at = at + 1
        text, places = [], []
        while True:
            plain = _PLAIN_RE.match(value, at)
            text.append(plain.group())
            places.extend(range(at, plain.end()))
            at = plain.end()
            escape = _ESCAPE_RE.match(value, at)
            if not escape:
                break
            places.append(at)
            at = escape.end()
            code = int(escape[2], 16) if escape[2] else 0
            if 0xD800 <= code < 0xDC00 and (low := _ESCAPE_RE.match(value, at)) and low[2] \
                    and 0xDC00 <= int(low[2], 16) < 0xE000:
                code = 0x10000 + ((code - 0xD800) << 10) + int(low[2], 16) - 0xDC00
                at = low.end()
            text.append(_ESCAPES.get(escape[1], escape[1]) if escape[1]
                        else chr(0xFFFD if 0xD800 <= code < 0xE000 else code))
        if value[at:at + 1] == '"':
            yield (begin, at, "".join(text), places + [at]) if at - begin > len(places) else (begin, at, "", [])
        elif at < len(value) and value[at] == "\\":
            # A path between quotes, not JSON: go on after the quote that closes it.
            while at < len(value) and value[at] not in "\"\r\n":
                at += 1
        at = value.find('"', at + 1)


def _holding(known, begins, at: int):
    """The JSON string that holds the character at `at`."""
    before = bisect_right(begins, at) - 1
    return known[before] if before >= 0 and at < known[before][1] else None


def _aligned(known, begins, start: int, end: int):
    """The same stretch, never ending inside an escape of a JSON string."""
    if (holds := _holding(known, begins, start)) and holds[3]:
        start = holds[3][bisect_right(holds[3], start) - 1]
    if (holds := _holding(known, begins, end)) and holds[3]:
        end = holds[3][bisect_left(holds[3], end)]
    return start, end


class Redactor:
    """Aliases and replacements for one bundle. The key never leaves this object."""

    def __init__(self):
        self._key = secrets.token_bytes(16)
        self._user = (os.environ.get("USERNAME") or "").strip() or None

    def alias(self, value: str, prefix: str) -> str:
        digest = hashlib.sha256(self._key + str(value).lower().encode("utf-8")).hexdigest()
        return "%s-%s" % (prefix, digest[:8])

    def _stands(self, value: str, start: int, end: int) -> bool:
        """A short name is also a part of other words - Tim of timeout, Li of failing - so it counts
        only as a word of its own, or as one of those run together: TimPC."""
        if len(self._user) >= (5 if self._user.isascii() else 2):
            return True
        before, after, small, large = value[start - 1:start], value[end:end + 1], ascii_lowercase, ascii_uppercase
        return (not before.isalnum() or (before in small and value[start] in large)) and (
            not after.isalnum() or (after in large and value[end - 1] in small))

    def _spans(self, value: str):
        """Match on the original line: a name, mailbox or id can also be part of a path. A JSON string
        is read as what it says too, however deep it stands, because an escape can hide an address."""
        known = list(_literals(value))
        begins = [literal[0] for literal in known]
        whole = list(_paths(value, known, begins))
        if self._user:
            whole = [(m.start(), m.end(), "<user>") for m in
                     _each(re.compile(re.escape(self._user), re.IGNORECASE), value,
                           lambda start, end: self._stands(value, start, end))] + whole
        spans = [(*_aligned(known, begins, start, end), kind) for start, end, kind in whole]
        found = list(_mail(value))
        for pattern, prefix in ((UUID_RE, "thread"), (KEY_RE, "record")):
            found.extend((m.start(), m.end(), self.alias(m.group(), prefix)) for m in _each(
                pattern, value, lambda start, end: not _numeral(value, start - 1) and not _numeral(value, end)))
        for span in found:
            holds = _holding(known, begins, span[0])
            if not holds or not holds[3]:       # one with escapes is read below, as what it says
                spans.append(span)
        for _begin, _end, text, places in known:
            spans.extend((places[start], places[end], kind) for start, end, kind in self._spans(text))
        return spans

    def text(self, value: str) -> str:
        out = []
        cursor = 0
        for start, end, replacement in sorted(self._spans(value), key=lambda span: (span[0], -span[1])):
            if start >= cursor:
                out.extend((value[cursor:start], replacement))
            cursor = max(cursor, end)
        out.append(value[cursor:])
        return "".join(out)

    def unexpected(self, value) -> str:
        """What the bundle writes for a value that is not JSON - there should be none: its
        text, redacted like a log line, so a path or a user name in it never reaches the file
        and an odd value never costs the export."""
        return self.text(str(value))


def _record(row, redact: Redactor) -> dict:
    gates = machine.decode_gates(row.get("gate_eval")) if row.get("gate_eval") else None
    return {
        "record": redact.alias(row["interruption_id"], "record"),
        "thread": redact.alias(row["thread_id"], "thread"),
        "chain": redact.alias(row["chain_origin_id"], "record"),
        "state": row["state"], "code": machine.public_code(row), "reason": machine.public_reason(row),
        "category": row["category"], "detected_at": row["detected_at"], "next_retry_at": row["next_retry_at"],
        "reset_at": row["reset_at"], "submitted_at": row["submitted_at"],
        "first_queued_at": row["first_queued_at"], "turn_started_at": row["turn_started_at"],
        "outcome_at": row["outcome_at"], "recovery_turn_status": row["recovery_turn_status"],
        "attempts": row["attempt_count"], "recovery_attempts": row["recovery_attempts"],
        "no_progress_count": row["no_progress_count"], "chain_continuations": row["chain_continuations"],
        "budget_resets": row["budget_resets"], "cancel_requested": bool(row["cancel_requested"]),
        "user_joined": bool(row["user_joined"]), "after_user_work": bool(row["after_user_work"]),
        "legacy": bool(row["legacy"]), "hidden": row["history_hidden_at"] is not None,
        "gates": {name: list(result) for name, result in gates.items()} if gates else None,
    }


def _event(event, redact: Redactor) -> dict:
    event = dict(event)
    if event.get("interruption_id"):
        event["interruption_id"] = redact.alias(event["interruption_id"], "record")
    return event


def _tail(path: Path, redact: Redactor) -> list:
    try:
        lines = logbook.tail(path, LOG_LINES)
    except OSError:
        return []
    return [redact.text(line) for line in lines]


def _installation(control) -> dict:
    """Whether the pieces outside the state file are where they should be.

    Not paths, and not what they contain: only whether each one is there, and whether the
    one that names an owner names this installation. These are the first four questions
    asked of a machine where something is not happening - the sign-in entry is missing, the
    notification handler belongs to another copy, the MCP launcher was never unpacked, the
    window is speaking the wrong language - and each of them used to need a person to walk
    somebody through the registry over a support thread.
    """
    found = {}
    try:
        # What the settings choose, not what this process adopted: an export from the
        # command line never adopts the Interface language, and an open Dashboard adopted
        # it when it opened, which may be a language ago.
        found["language"] = interface.resolve(control.get_settings().get("interface_language"))
    except Exception:
        found["language"] = None
    for name, read in (("startup_entry", lambda: startup.current_value()),
                       ("protocol_handler", lambda: startup.protocol_value())):
        try:
            value = read()
        except Exception:
            found[name] = "unreadable"
            continue
        if not value:
            found[name] = "absent"
        else:
            # Whether it points at this installation, never where it points.
            try:
                found[name] = "ours" if startup.belongs_to(value, control.paths.home) else "another"
            except Exception:
                found[name] = "unreadable"
    try:
        found["notification_identity"] = {True: "ours", False: "another", None: "absent"}[
            startup.notification_identity_owner(control.paths.home)]
    except Exception:
        found["notification_identity"] = "unreadable"
    home = Path(control.paths.home)
    for name, relative in (("owner_marker", config.OWNER_MARKER),
                           ("runtime_record", "runtime.json"),
                           ("mcp_manifest", "app/.mcp.json"),
                           ("mcp_launcher", "app/mcp/antigravity-auto-resume-mcp.exe"),
                           ("settings_window", "AntigravityAutoResumeSettings.exe"),
                           ("bundled_runtime", "runtime/python.exe"),
                           # The watcher runs under this one or not at all: without it nothing
                           # is registered or started, rather than a console interpreter.
                           ("windowless_runtime", "runtime/pythonw.exe")):
        try:
            found[name] = (home / relative).exists()
        except OSError:
            found[name] = None
    return found


def _compatibility(control, local=None) -> dict:
    """Current Desktop facts with local paths and relay process identity omitted, and with Worked here for its version
    where `local` (ownreport.local_for_bundle) is given: counts, a word and a day."""
    try:
        view = control.desktop_view(private=False)
    except Exception as exc:
        return {"status": "invalid", "error": type(exc).__name__}
    if local is not None:
        try:
            view["local"] = local(view.get("version"))
        except Exception as exc:
            view["local"] = {"error": type(exc).__name__}
    return view


def _redacted(value, redact: Redactor):
    """A plug's fields with every word in them - keys too - redacted as a log line is."""
    if isinstance(value, str):
        return redact.text(value)
    if isinstance(value, list):
        return [_redacted(item, redact) for item in value]
    if isinstance(value, dict):
        out, taken = {}, {}
        for key, item in value.items():
            named = said = redact.text(key)
            while named in out:
                taken[said] = taken.get(said, 1) + 1
                named = "%s (%d)" % (said, taken[said])
            out[named] = _redacted(item, redact)
        return out
    return value


def _system() -> dict:
    """Which Windows, which Python, which processor - without starting a program to ask.

    `platform.version()` and `platform.machine()` go through `platform.uname()`, which asks WMI
    and, when WMI fails, runs `cmd /c ver` with `shell=True`. That fallback is hidden, but it is
    still a console program started from wherever this runs - the settings window's bridge, the
    command line, and in v0.6.11 perhaps the watcher - and this product starts nothing that could
    put a console window on the screen (tests/test_no_console_windows.py bans the module). Both
    answers are to hand without it: the build Windows reports to this process, which is the one
    `platform.version()` prints (10.0.26200), and the processor Windows puts in the environment,
    which is the one this runtime runs as (AMD64 for the x64 runtime even on an ARM64 machine).
    `platform_version` is not used: it is kernel32.dll's file version, which an enablement
    package leaves behind (10.0.26100 on the same machine).
    """
    getter = getattr(sys, "getwindowsversion", None)
    windows = None
    if getter is not None:
        version = getter()
        windows = "%d.%d.%d" % (version.major, version.minor, version.build)
    machine = os.environ.get("PROCESSOR_ARCHITEW6432") or os.environ.get("PROCESSOR_ARCHITECTURE") or None
    return {"windows": windows, "python": sys.version.split()[0], "machine": machine}


def collect(control, *, now=None, redact=None, check=None, report=None, local=None) -> dict:
    """The whole bundle, redacted. Works with the watcher stopped and Antigravity closed. `check`,
    the Diagnostics check as the bundle runs it (checkup.for_bundle), is asked with this bundle's
    Redactor, so its aliases are the bundle's. `report`, this PC's own compatibility report as the
    bundle writes it (ownreport.for_bundle), is put in whole: it holds only counts, states, times
    and versions, so there is nothing in it to redact, and its SHA-256 is of the report as written."""
    redact = redact or Redactor()
    now = time.time() if now is None else now
    bundle = {
        "format": "antigravity-auto-resume-diagnostics/1",
        "created_at": now,
        "note": ("Redacted: ids are aliases valid only inside this file; paths, the Windows user "
                 "name and e-mail addresses are removed. The logs never held prompts or replies. "
                 "errors.log holds exception messages that are not filtered - read it before "
                 "sharing this file."),
        "product": {"version": config.version()},
        "system": _system(),
    }
    settings = control.get_settings()
    settings = dict(settings, codex_exe="<set>" if settings.get("codex_exe") else None)
    # A Custom message is the user's own writing and may say anything, so the bundle records
    # only whether each one is set. What was sent is not something a bug report needs.
    for name in list(settings):
        if is_custom_text(name):
            settings[name] = "<set>" if settings.get(name) else None
    bundle["settings"] = settings
    try:
        status = control.get_status()
        bundle["status"] = {key: status[key] for key in
                            ("enabled", "watcher", "upgrade_pending", "startup_enabled", "pending",
                             "states", "codes")}
        # v0.6.11: the administrator's policy keys in force, by name only - never their values.
        if "managed" in status:
            bundle["status"]["managed"] = list(status["managed"])
        # v0.6.12: the power action's closed words and times - never its nonce, which the view leaves out.
        if "power_action" in status:
            bundle["status"]["power_action"] = status["power_action"]
    except Exception as exc:
        bundle["status"] = {"error": redact.text(str(exc))[:200]}
    # v0.6.16-beta.3: how many waiting recoveries have words for this time - never the words (oncewords.py).
    try:
        bundle["once_words"] = {"count": oncewords.OnceWords.of(control.paths).count()}
    except Exception:
        bundle["once_words"] = {"count": None}
    try:
        with control._open() as store:
            bundle["schema_version"] = store.schema_version()
            bundle["records"] = [_record(row, redact) for row in store.all_records()]
            bundle["events"] = [_event(event, redact) for event in store.events(limit=2000)]
            bundle["statistics"] = store.statistics()
    except Exception as exc:
        bundle["records"] = []
        bundle["events"] = []
        bundle["state_error"] = redact.text(str(exc))[:200]
    bundle["installation"] = _installation(control)
    bundle["compatibility"] = _compatibility(control, local)
    if check is not None:
        try:
            bundle["detection_check"] = check(redact)
        except Exception as exc:
            bundle["detection_check"] = {"error": type(exc).__name__}
    if report is not None:
        try:
            bundle["compatibility_report"] = report()
        except Exception as exc:
            bundle["compatibility_report"] = {"error": type(exc).__name__}
    added = control.plug.surface(Surface.DIAGNOSTICS, {})
    if added is not DEFER:
        bundle[EXTRA] = _redacted(added, redact)
    logs = control.paths.logs_dir
    bundle["logs"] = {name: _tail(logs / name, redact)
                      for name in ("auto-resume.log", "errors.log", "launcher.log", "antigravity-start.log")
                      if (logs / name).is_file()}
    return bundle


def write(control, target: Path, check=None, report=None, local=None) -> Path:
    """Write the bundle as one JSON file. Refuses to overwrite anything. `check`, `report` and `local` as `collect` takes
    them."""
    target = Path(target)
    if target.exists():
        raise FileExistsError("refusing to overwrite %s" % target.name)
    redact = Redactor()
    # Written whole or not at all: the text is made before the file is, so a value that
    # cannot be written leaves no half a bundle behind to block the next attempt's name.
    asked = {}
    if check is not None:
        asked["check"] = check
    if report is not None:
        asked["report"] = report
    text = json.dumps(collect(control, redact=redact, **asked), indent=1, ensure_ascii=False, allow_nan=False,
                      default=redact.unexpected)
    target.parent.mkdir(parents=True, exist_ok=True)
    with target.open("x", encoding="utf-8") as stream:
        stream.write(text)
    return target


def default_name(now=None) -> str:
    return "antigravity-auto-resume-diagnostics-%s.json" % time.strftime("%Y%m%d-%H%M%S",
                                                                   time.localtime(now or time.time()))
