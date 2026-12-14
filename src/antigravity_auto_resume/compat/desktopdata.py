"""The Antigravity Desktop compatibility data: its format, the bundled and refreshed copies, and the verdict.

Runtime steps 7 and 7b took the Codex Compatibility Registry out of the standard edition. The maintainer brought a
compatibility feature back on 2026-12-14 ("호환성 기능은 일단 있는게 나을거 같아 / 측정 기록은 넣지 말고 우선은
호환됨만 뜨게 하고 / 나중에 호환성 업데이트가 가능하게 해두자"): a registry about one thing, the Antigravity Desktop
version on this PC (probes.desktop_version), with no measurement records, every version compatible for now, and a
refresh that lets a later data release name a version otherwise.

The data is one closed shape, in data/antigravity_compat.json (shipped in the release; the same file on main is what
an update check fetches, scripts/bootstrap.ps1 Update-CompatibilityData):

    {"format": "antigravity-auto-resume-desktop-compat/1", "sequence": 1, "published": "2026-12-14",
     "default": "COMPATIBLE", "versions": {}}

- `format`: this tag exactly. Another major is refused whole (unknown_format), never half read.
- `sequence`: a positive integer. Newer data has a higher one; a copy is used only while it is the highest.
- `published`: the day the data was published, YYYY-MM-DD. Said; never compared with the clock.
- `default`: the word for every Desktop version `versions` does not name.
- `versions`: Desktop version -> word, at most MAX_VERSIONS, each key in the shape desktop_version() writes.

The words are the registry's (domain/compat_vocabulary.CompatState) and no others. There is no other field: no
measurement record, no evidence, no report. A file that fails any rule is refused whole with one code of REFUSALS
and never used, and nothing it holds is ever shown: only its sequence and the codes here leave this module.

The verdict is the word for the Desktop version that can be read now: UNKNOWN when none can (standards J13: never
shown as compatible), else the data's word for it, else - with no data that can be read at all - COMPATIBLE, what
the relay alone decided before there was data (G10), as v0.6.26's registry fell back to its local checks with no
bundled baseline (its compat/files.py). The gate reads it through GATE_WORDS, the heartbeat's vocabulary
the engine's engine_compatible gate already answers (engine/dispatch.py): verified, checked and
structurally_compatible send; incompatible and failed_here hold every send with engine_incompatible; unknown holds
it with engine_unknown, as v0.6.26's gate did for an engine it could not vouch for (G3).
"""
from __future__ import annotations

import datetime
import json
import os
from pathlib import Path
import re
import subprocess

from .. import config
from ..domain.compat_vocabulary import CompatState, DataSource, ImportReason, RefreshAnswer
from ..domain.vocabulary import EngineState
from ..jsonfile import write_json_atomic
from . import probes

BUNDLED_DESKTOP_DATA = Path(__file__).resolve().parent.parent / "data" / "antigravity_compat.json"
DESKTOP_DATA_FORMAT = "antigravity-auto-resume-desktop-compat/1"
FIELDS = frozenset({"format", "sequence", "published", "default", "versions"})
# The bootstrap's cap on the download ($CompatibilityMaxBytes), checked before anything is parsed, so a hostile or
# broken file costs a stat and nothing else. The data this shape can hold is a few KiB.
DESKTOP_DATA_MAX_BYTES = 262144
MAX_VERSIONS = 500
# How far a refreshed copy's sequence may run ahead of the bundled one's (v0.6.18, security M4, as the Codex registry
# had it): data is numbered one by one, and every release bundles the newest, so a copy further ahead is not this
# project's - and taking it would refuse every later one as a rollback, the project's own refreshes included.
MAX_SEQUENCE_LEAD = 100
WORDS = tuple(CompatState)
# The heartbeat's word for each verdict (store.ENGINE_STATES): what the engine's gate reads.
GATE_WORDS = {CompatState.VERIFIED: EngineState.VERIFIED, CompatState.CHECKED: EngineState.CHECKED,
              CompatState.COMPATIBLE: EngineState.STRUCTURALLY_COMPATIBLE,
              CompatState.FAILED_HERE: EngineState.FAILED_HERE, CompatState.INCOMPATIBLE: EngineState.INCOMPATIBLE,
              CompatState.UNKNOWN: EngineState.UNKNOWN}
# Why a file was refused: the registry's import reasons this shape can give. Closed, and the only words a refusal has.
REFUSALS = (ImportReason.TOO_LARGE, ImportReason.NOT_JSON, ImportReason.DUPLICATE_KEY, ImportReason.NOT_FINITE,
            ImportReason.TOO_DEEP, ImportReason.NOT_AN_OBJECT, ImportReason.UNKNOWN_FORMAT,
            ImportReason.INVALID_FIELD, ImportReason.TOO_MANY, ImportReason.ROLLBACK, ImportReason.UNREADABLE,
            ImportReason.NOT_A_JSON_FILE, ImportReason.WRITE_FAILED)
# The Desktop's file version as probes.desktop_version() writes it: three or four 16-bit parts, no leading zero, and
# a fourth part only when it is not zero. A key in any other spelling could never match, so it is refused.
_PART = r"(?:0|[1-9][0-9]{0,4})"
VERSION_KEY = re.compile(r"%s\.%s\.%s(?:\.[1-9][0-9]{0,4})?" % (_PART, _PART, _PART))
DATE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")

# The refresh the Diagnostics page asks for: this installation's own bootstrap, which fetches the data from its one
# address and hands it to `controlcli compat-import`; this reads back its one line. The answers, and the exit code
# each must come with (scripts/bootstrap.ps1, Get-CompatibilityExit).
REFRESH_SECONDS = 150
ANSWER_EXITS = {RefreshAnswer.REFRESHED: 0, RefreshAnswer.UNAVAILABLE: 12, RefreshAnswer.REFUSED: 13}
ANSWERS = (RefreshAnswer.REFRESHED, RefreshAnswer.REFUSED, RefreshAnswer.UNAVAILABLE, RefreshAnswer.INCOMPLETE,
           RefreshAnswer.FAILED)


class DataRefused(ValueError):
    """A data file that is refused. `code` is one of REFUSALS; no other text."""

    def __init__(self, code: str):
        super().__init__(code)
        self.code = code if code in REFUSALS else ImportReason.INVALID_FIELD.value


def _no_duplicates(pairs):
    found = {}
    for key, value in pairs:
        if key in found:
            raise DataRefused("duplicate_key")
        found[key] = value
    return found


def _no_constant(_name):
    raise DataRefused("not_finite")


def _finite(text):
    value = float(text)
    if value != value or value in (float("inf"), float("-inf")):
        raise DataRefused("not_finite")
    return value


def parse_desktop_data(raw) -> dict:
    """Bytes to the data, validated whole, or DataRefused: ``{"sequence", "published", "default", "versions"}``."""
    if not isinstance(raw, (bytes, bytearray)):
        raise DataRefused("not_json")
    if len(raw) > DESKTOP_DATA_MAX_BYTES:
        raise DataRefused("too_large")
    try:
        text = bytes(raw).decode("utf-8")
    except UnicodeDecodeError:
        raise DataRefused("not_json") from None
    try:
        value = json.loads(text, object_pairs_hook=_no_duplicates, parse_constant=_no_constant,
                           parse_float=_finite)
    except DataRefused:
        raise
    except RecursionError:
        raise DataRefused("too_deep") from None
    except ValueError:
        raise DataRefused("not_json") from None
    if not isinstance(value, dict):
        raise DataRefused("not_an_object")
    if value.get("format") != DESKTOP_DATA_FORMAT:
        raise DataRefused("unknown_format")
    if set(value) != FIELDS:
        raise DataRefused("invalid_field")
    sequence = value["sequence"]
    if isinstance(sequence, bool) or not isinstance(sequence, int) or not 1 <= sequence <= 2 ** 31 - 1:
        raise DataRefused("invalid_field")
    published = value["published"]
    if not isinstance(published, str) or not DATE.fullmatch(published):
        raise DataRefused("invalid_field")
    try:
        day = datetime.date.fromisoformat(published)
    except ValueError:
        raise DataRefused("invalid_field") from None
    if not 2000 <= day.year < 2100:
        raise DataRefused("invalid_field")
    if value["default"] not in WORDS:
        raise DataRefused("invalid_field")
    versions = value["versions"]
    if not isinstance(versions, dict):
        raise DataRefused("invalid_field")
    if len(versions) > MAX_VERSIONS:
        raise DataRefused("too_many")
    for version, word in versions.items():
        if not VERSION_KEY.fullmatch(version) or word not in WORDS:
            raise DataRefused("invalid_field")
    return {"sequence": sequence, "published": published, "default": CompatState(value["default"]).value,
            "versions": {version: CompatState(word).value for version, word in versions.items()}}


def read_desktop_data(path) -> dict:
    """A data file read and validated, or DataRefused. A link, a folder or a file that cannot be read is
    `unreadable`; one over the cap is `too_large` before a byte of it is read."""
    path = Path(path)
    try:
        if path.is_symlink() or not path.is_file():
            raise DataRefused("unreadable")
        if path.stat().st_size > DESKTOP_DATA_MAX_BYTES:
            raise DataRefused("too_large")
        raw = path.read_bytes()
    except OSError:
        raise DataRefused("unreadable") from None
    return parse_desktop_data(raw)


def _stamp(path):
    try:
        status = Path(path).stat()
    except (OSError, TypeError, ValueError):
        return None
    return (status.st_size, status.st_mtime_ns)


def _bundled(path=None):
    try:
        return read_desktop_data(path or BUNDLED_DESKTOP_DATA)
    except DataRefused:
        return None


def _refreshed(paths, bundled):
    """(data or None, state): the refreshed copy as a reader may use it. `absent`; `ok`, newer than the bundled data;
    `superseded`, no newer than it (or a sequence too far ahead of it); or the refusal's code for a damaged one."""
    target = Path(paths.desktop_compat_file)
    if not target.exists() and not target.is_symlink():
        return None, "absent"
    try:
        data = read_desktop_data(target)
    except DataRefused as refused:
        return None, refused.code
    if bundled is not None and (data["sequence"] <= bundled["sequence"]
                                or data["sequence"] > bundled["sequence"] + MAX_SEQUENCE_LEAD):
        return None, "superseded"
    return data, "ok"


def desktop_data(paths, *, bundled_path=None) -> dict:
    """The data in force: the bundled copy, or a refreshed one with a higher sequence.

    ``{"data", "source", "sequence", "refreshed"}``: `source` is one of DataSource (`cache` is the refreshed copy,
    `none` when no copy can be read), `refreshed` the refreshed copy's state (_refreshed)."""
    bundled = _bundled(bundled_path)
    refreshed, state = _refreshed(paths, bundled)
    if refreshed is not None:
        return {"data": refreshed, "source": DataSource.CACHE.value, "sequence": refreshed["sequence"],
                "refreshed": state}
    if bundled is not None:
        return {"data": bundled, "source": DataSource.BUNDLED.value, "sequence": bundled["sequence"],
                "refreshed": state}
    return {"data": None, "source": DataSource.NONE.value, "sequence": None, "refreshed": state}


def verdict_for(version, data) -> str:
    """The word for one Desktop version under the data in force (see the module's note)."""
    if not isinstance(version, str) or not VERSION_KEY.fullmatch(version):
        return CompatState.UNKNOWN.value
    if data is None:
        return CompatState.COMPATIBLE.value
    return data["versions"].get(version, data["default"])


def desktop_compatibility(paths, version, *, bundled_path=None) -> dict:
    """What a reader may see: ``{"compatibility": word, "compatibility_data": {"source", "sequence"}}``, for the
    Desktop version the caller read (probes.desktop_version; None when it could not)."""
    found = desktop_data(paths, bundled_path=bundled_path)
    return {"compatibility": verdict_for(version, found["data"]),
            "compatibility_data": {"source": found["source"], "sequence": found["sequence"]}}


class DesktopVerdict:
    """The watcher's side: the verdict the engine's gate reads, read again only when what it rests on changed - the
    refreshed copy, or which Desktop executable is chosen (probes.find_desktop) and that file - and one log line
    whenever what it says changes. `executable` stands in for the choice (a DesktopFound, or a path or None);
    `version` for the reading of its version."""

    def __init__(self, paths, *, log=None, version=None, executable=None, bundled_path=None):
        self.paths = paths
        self.log = log or (lambda *_args: None)
        # Looked up when called, not when this is made, so the probes are always the module's own.
        self._executable = executable or (lambda: probes.find_desktop())
        self._version = version
        self._bundled_path = bundled_path
        self._key = ("never",)
        self._word = CompatState.UNKNOWN.value
        self._said = None

    def _found(self):
        found = self._executable()
        if isinstance(found, probes.DesktopFound):
            return found
        return probes.DesktopFound(Path(found), probes.RUNNING) if found is not None else probes.DesktopFound(None,
                                                                                                         probes.NONE)

    def word(self) -> str:
        found = self._found()
        where = os.path.normcase(str(found.path)) if found.path is not None else None
        key = (_stamp(self.paths.desktop_compat_file), where, _stamp(found.path) if found.path is not None else None)
        if key != self._key:
            data = desktop_data(self.paths, bundled_path=self._bundled_path)
            version = self._version() if self._version is not None else probes.desktop_version(found)
            self._word = verdict_for(version, data["data"])
            self._key = key
            self._say(version, found.source, data)
        return self._word

    def gate_word(self) -> str:
        return GATE_WORDS[CompatState(self.word())].value

    def _say(self, version, source, found):
        said = (self._word, version, source, found["source"], found["sequence"], found["refreshed"])
        if said == self._said:
            return
        self._said = said
        if found["refreshed"] not in ("absent", "ok", "superseded"):
            self.log("compatibility: the refreshed data could not be used (%s); it is ignored" % found["refreshed"])
        self.log("compatibility: %s for Desktop %s (%s; data %s #%s)" % (
            self._word, version if isinstance(version, str) and VERSION_KEY.fullmatch(version) else "unknown",
            {probes.RUNNING: "running app", probes.DEFAULT_FOLDER: "default folder"}.get(source, "not found"),
            found["source"], found["sequence"] if found["sequence"] is not None else "-"))


def import_desktop_data(paths, file, *, bundled_path=None) -> dict:
    """Validate one downloaded data file and, only if it passes, keep it as the refreshed copy - the one writer of
    `desktop_compat_file`. ``{"imported", "reason", "sequence"}``, codes and numbers only; a refusal leaves the copy
    there was exactly as it was."""
    def refused(reason, sequence=None):
        return {"imported": False, "reason": reason, "sequence": sequence}

    source = Path(file) if isinstance(file, (str, os.PathLike)) else None
    if source is None or source.suffix.lower() != ".json":
        return refused("not_a_json_file")
    try:
        data = read_desktop_data(source)
    except DataRefused as exc:
        return refused(exc.code)
    bundled = _bundled(bundled_path)
    if bundled is not None:
        if data["sequence"] < bundled["sequence"]:
            return refused("rollback", data["sequence"])
        if data["sequence"] > bundled["sequence"] + MAX_SEQUENCE_LEAD:
            return refused("invalid_field", data["sequence"])
    current, state = _refreshed(paths, bundled)
    if current is not None and data["sequence"] < current["sequence"]:
        return refused("rollback", data["sequence"])
    document = {"format": DESKTOP_DATA_FORMAT, "sequence": data["sequence"], "published": data["published"],
                "default": data["default"], "versions": data["versions"]}
    try:
        paths.ensure()
        write_json_atomic(paths.desktop_compat_file, document, "desktop-compat.")
    except (OSError, config.ConfigError):
        return refused("write_failed", data["sequence"])
    return {"imported": True, "reason": None, "sequence": data["sequence"]}


def refresh_from_main(home, *, script=None, timeout=REFRESH_SECONDS, runner=None) -> dict:
    """The Diagnostics page's refresh: `scripts/bootstrap.ps1 -Compatibility`, which downloads the data from its one
    constant address to a temporary file and hands it to `compat-import`. This reads back its one line.

    ``{"answer", "sequence", "reason"}``. The line and the exit code have to agree, as the update check's do; a
    disagreement is `failed`, never guessed into an answer. Started hidden, as every child process is."""
    runner = runner or subprocess.run
    script = Path(script) if script else config.PROJECT_ROOT / "scripts" / "bootstrap.ps1"
    powershell = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
                  / "WindowsPowerShell" / "v1.0" / "powershell.exe")
    answer = {"answer": RefreshAnswer.FAILED.value, "sequence": None, "reason": None}
    if not script.is_file() or not powershell.is_file():
        return dict(answer, answer=RefreshAnswer.INCOMPLETE.value)
    environment = dict(os.environ, ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME=str(Path(home)))
    try:
        done = runner([str(powershell), "-NoProfile", "-NonInteractive", "-ExecutionPolicy",
                       "Bypass", "-File", str(script), "-Compatibility"],
                      stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL,
                      text=True, encoding="utf-8", errors="replace", timeout=timeout,
                      creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0), shell=False,
                      env=environment)
    except subprocess.TimeoutExpired:
        return dict(answer, answer=RefreshAnswer.UNAVAILABLE.value)
    except (OSError, ValueError, subprocess.SubprocessError):
        return answer
    line = None
    for raw in (done.stdout or "").splitlines():
        if raw.strip().startswith("compatibility: "):
            line = raw.strip()[len("compatibility: "):].split()
    if not line or line[0] not in ANSWER_EXITS or ANSWER_EXITS[RefreshAnswer(line[0])] != done.returncode:
        return answer
    result = dict(answer, answer=line[0])
    if line[0] == RefreshAnswer.REFRESHED and len(line) == 2 and line[1].isdigit() and line[1].isascii():
        result["sequence"] = int(line[1])
    if line[0] == RefreshAnswer.REFUSED and len(line) == 2 and line[1] in REFUSALS:
        result["reason"] = line[1]
    return result
