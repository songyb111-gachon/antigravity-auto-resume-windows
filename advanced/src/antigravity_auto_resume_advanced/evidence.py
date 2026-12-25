# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""One content-free record per measurement, in the live-acceptance envelope, in docs/evidence/live/.

The measurement harness (measure.py) writes what it observed here, in the same JSON envelope
`scripts/live_evidence.py` reads and holds every committed file to: a format tag, when it was
recorded, the product, target and Windows versions, and the observation. The harness's format
tags identify its Codex and agy records, so the validator does not count these
towards release acceptance and does not know their steps - but it still refuses any of them that
names a person, a path or a conversation, and so does this writer, first, by construction: a
record holds booleans, counts, the engine's own closed words, verdicts, and ids only as the
aliases the diagnostics export writes. Anything else is refused rather than written, so a
measurement can never be the thing that publishes what the whole product is careful to keep in.

The directory is the source tree's `docs/evidence/live/`, because the owner runs the harness
from the source on a throwaway conversation, never against the real install (agents never do).
An installed copy has no such directory, and the writer says so rather than inventing one.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import tempfile

from antigravity_auto_resume import failures, machine
from antigravity_auto_resume.domain import ids

from .codex import authfile as _authfile
from .vocabulary import AutoResult, CheckGrade, Measurement, NoteCode, ObservedWord, PlanWord, SpendOutcome, Verdict

# The same tag scripts/live_evidence.py skips these files by; tests/test_advanced_measure.py
# keeps the two spellings identical, so neither can move without the other.
MEASUREMENT_FORMAT = "codex-auto-resume-measurement/1"
AGY_MEASUREMENT_FORMAT = "antigravity-auto-resume-measurement/1"
AGY_VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+")
# Where the records go, from the source tree: <repo>/docs/evidence/live/. This module sits at
# advanced/src/antigravity_auto_resume_advanced/evidence.py, four parents below the repository root.
DEFAULT_DIRECTORY = Path(__file__).resolve().parents[3] / "docs" / "evidence" / "live"

# What refuses a text of a record outright: anything like an id, a path or an address. The diagnostics export hides such
# parts and keeps the rest readable (diagnostics.Redactor); a record is refused whole, so its rule stays this blunt one.
UUID_RE = re.compile(r"\b" + ids.uuid_pattern(any_case=True) + r"\b")
KEY_RE = re.compile(r"\b[0-9a-f]{12,%d}\b" % ids.INTERRUPTION_ID_LENGTH)
PATH_RE = re.compile(r"(?:[A-Za-z]:[\\/]|\\\\\?\\|\\\\)[^\s'\"<>|]*")
EMAIL_RE = re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}")

# An id is recorded only as the alias the diagnostics export writes: a prefix and eight hex.
ALIAS_RE = re.compile(r"^(?:thread|record|chain)-[0-9a-f]{8}$")
# The closed words a measurement's observation may hold besides booleans and counts: the engine's
# own turn statuses and failure categories, this harness's verdicts, and (v0.6.14) what a consume of
# a reset credit came to, in this edition's words for Codex's. A word outside these is free text, and
# free text is refused.
CLOSED_WORDS = (frozenset(str(word) for word in machine.TURN_STATUSES)
                | frozenset(str(word) for word in failures.CATEGORIES)
                | frozenset(str(word) for word in Verdict)
                | frozenset(str(word) for word in SpendOutcome)
                # v0.6.16-beta.4: and the stage-4 measurements' own (vocabulary.ObservedWord).
                | frozenset(str(word) for word in ObservedWord)
                # v0.6.19: and the plan an account is on (MAL), as account_switch keeps it (vocabulary.PlanWord).
                | frozenset(str(word) for word in PlanWord)
                # v0.6.22: and what the automatic check found and the grade it comes to (MAUTO).
                | frozenset(str(word) for word in AutoResult)
                | frozenset(str(word) for word in CheckGrade)
                # v0.6.22: and how Codex keeps its sign-in (MPROFILE, MSWAP: codex/authfile's four words). Without them
                # both records were refused after their probe had run (the measurement session, 2026-11-06).
                | frozenset((_authfile.USABLE, _authfile.NOT_FILE, _authfile.NO_FILE, _authfile.UNREADABLE)))


def _closed(value: str) -> bool:
    """A closed word, or one of the protocol methods a measurement declares - core's usage read
    among them, which MU, MN and MR make: the product's own fixed names, which is what a refusal
    records (`refused_method`), never anything Codex wrote."""
    if value in CLOSED_WORDS:
        return True
    from .codex.protocol import MEASURED_METHODS
    return value in MEASURED_METHODS


class EvidenceError(RuntimeError):
    """A record that may not be written, or a directory it may not be written to. A static
    reason only - never the value that was refused."""


# Only observations the route relies on. For example, WMI may leave the watcher in a job
# that allows it to survive, and MQG's goal may already have completed by the second read.
_PREREQUISITES = {
    Measurement.M1: (("loaded_listed", True), ("queue_listed", True)),
    Measurement.M2: (("goal_read", True), ("goal_set", True)),
    Measurement.M2B: (("goal_found", True), ("goal_set_active", True), ("queue_add_accepted", True),
                      ("queued_turn_taken", True), ("goal_active_after", True)),
    Measurement.M3: (("queue_add_accepted", True), ("correlatable", True)),
    Measurement.M4: (("holders_read", True), ("held_before", False), ("turn_started", True), ("hook_noted", True)),
    Measurement.M5: (("queue_listed", True),),
    Measurement.M6: (("turn_ended_by_itself", True),),
    Measurement.M7: (("queue_add_accepted", True),),
    Measurement.MH: (("second_home_reached", True),),
    Measurement.MA: (("account_read", True),),
    Measurement.MW: (("wmi_started", True), ("kill_on_close", True), ("survived_codex_close", True),
                     ("job_kills_on_close", False)),
    Measurement.MP1: (("server_listed", True), ("template_kept", True), ("entrypoint_kept", True)),
    Measurement.MU: (("windows_read", True), ("count_read", True), ("details_with_full_read", True),
                     ("details_left_out", True)),
    Measurement.MN: (("count_read", True), ("has_credits", False), ("count_unchanged", True)),
    Measurement.MR: (("may_spend", True), ("limit_reached", True), ("has_credits", True),
                     ("count_down_by_one", True), ("count_unchanged_on_retry", True)),
    Measurement.MQ: (("loaded_listed", True),),
    Measurement.ME: (("history_read", True), ("turn_found", True), ("completed", True), ("final_agent", False),
                     ("empty_kinds_only", True)),
    Measurement.MS: (("edges_read", True), ("edge_present", True), ("child_classified", True)),
    Measurement.MK: (("plan_read", True), ("plan_found", True)),
    Measurement.MT: (("loaded_listed", True),),
    Measurement.MIPC: (("pipe_exists", True), ("pipe_opened", True)),
    Measurement.MAWS: (("help_read", True),),
    Measurement.MCLOUD: (("cloud_help_read", True), ("cloud_command_present", True), ("state_read_present", True)),
    Measurement.M6B: (("turn_ended_by_itself", True),),
    Measurement.MO: (("row_read", True), ("first_line_read", True)),
    Measurement.MX: (("compact_accepted", True), ("turn_ended", True), ("latest_compaction_only", True)),
    Measurement.MXA: (("history_read", True), ("compaction_only", True), ("user_item_present", False)),
    Measurement.MF: (("default_found", True), ("default_differs", True)),
    Measurement.M3B: (("turn_started", True), ("turn_ended_by_itself", True), ("client_id_recorded", True),
                      ("turn_in_history", True)),
    Measurement.MB: (("write_accepted", True), ("read_back", True), ("removal_restores", True),
                     ("version_conflict_refused", True), ("scratch_home", True)),
    Measurement.MC1: (("add_accepted", True), ("taken", True), ("turn_started", True), ("client_id_on_user_item", True)),
    Measurement.MC2: (("history_read", True), ("reply_item_ready_at_final", True)),
    Measurement.MQO: (("holders_read", True), ("held_before", False), ("add_accepted", True),
                      ("queued_while_not_held", True), ("taken", True), ("client_id_on_user_item", True)),
    Measurement.MQG: (("holders_read", True), ("held_before", False), ("goal_found", True), ("goal_set_active", True),
                      ("add_accepted", True), ("queued_while_not_held", True), ("taken", True),
                      ("client_id_on_user_item", True)),
    Measurement.MTOK: (("rollout_read", True), ("keys_present", True), ("totals_monotone", True)),
    Measurement.MOPEN: (("holders_read", True), ("held_before", False), ("link_opened", True)),
    Measurement.MAL: (("account_read", True), ("signed_in_before", True), ("signed_out_seen", True),
                      ("signed_in_again_seen", True)),
    Measurement.MALR: (("account_read", True), ("signed_in_before", True), ("signed_out_seen", True),
                       ("signed_in_again_seen", True), ("busy_turn_running", False), ("busy_queued", False),
                       ("busy_unknown", False), ("signed_in_after_restart", True)),
    Measurement.MWAKE: (("timer_set", True), ("timer_fired", True), ("slept", True), ("woke_on_time", True)),
    Measurement.MHK: (("features_read", True), ("schema_read", True), ("plugin_hooks_listed", True), ("stop_event", True)),
    Measurement.M4B: (("declared", True),),
    Measurement.MANCHOR: (("windows_read", True), ("idle_before", True), ("request_exit_zero", True),
                          ("window_started", True), ("reset_near_five_hours", True), ("folder_empty_after", True)),
    Measurement.MIMG: (("taken", True), ("turn_started", True), ("client_id_on_user_item", True)),
    Measurement.MSTEER: (("history_read", True), ("turn_in_progress", True)),
    Measurement.MSTEER2: (("history_read", True), ("turn_in_progress", True), ("pipe_reached", True),
                          ("owner_found", True), ("app_refused", False), ("version_mismatch", False)),
    Measurement.MGAVE: (("history_read", True),),
    Measurement.MB2: (("scratch_home", True), ("override_in_force", True), ("retries_read", True),
                      ("nothing_written", True), ("signed_in_chatgpt", True), ("turn_completed", True),
                      ("thread_kept_openai", True), ("listed_after", True)),
    Measurement.MPROFILE: (("profile_given", True), ("account_read", True), ("own_account", True), ("usage_read", True),
                           ("real_file_unchanged", True), ("app_unchanged", True), ("real_still_signed_in", True)),
    Measurement.MSWAP: (("profiles_given", True), ("swapped", True), ("signed_in_as_target", True),
                        ("target_usage_read", True), ("swapped_back", True), ("signed_in_as_first", True),
                        ("first_usage_read", True)),
    Measurement.MAUTO: (("engine_accepted", True), ("experimental_taken", True), ("schema_whole", True),
                        ("features_answered", True)),
    Measurement.AM8: (("version_exit_zero", True), ("version_parsed", True), ("version_on_stdout", True),
                      ("help_exit_zero", True), ("help_on_stderr", True), ("output_strict_utf8", True),
                      ("no_console_flag_set", True)),
}


def prerequisites(measurement) -> tuple[tuple[str, bool], ...]:
    """The observed booleans that must agree with a PASS for this measurement."""
    return _PREREQUISITES.get(Measurement(measurement), ())


def contradicts_pass(measurement, record) -> bool:
    observed = record.get("observed")
    observed = observed if isinstance(observed, dict) else {}
    # Identity also refuses missing keys and integers such as 0 or 1.
    return any(observed.get(key) is not wanted for key, wanted in prerequisites(measurement))


def _content_free(value) -> bool:
    """Whether one observed value is one a committed record may hold: a boolean, a count, an
    alias, or one of the engine's own closed words. A free string is not, whatever it says."""
    if isinstance(value, bool) or value is None:
        return True
    if isinstance(value, int):
        return True
    if isinstance(value, str):
        return bool(ALIAS_RE.match(value)) or _closed(value)
    return False


def _no_content(text: str) -> bool:
    """Whether a string that reaches the envelope's own fields carries nothing identifying: no
    conversation id, no record id or other long hex, no path, no e-mail. The version fields and
    the note pass through here."""
    return not (UUID_RE.search(text) or KEY_RE.search(text) or PATH_RE.search(text)
                or EMAIL_RE.search(text) or "\\" in text)


def build(measurement, verdict, observed, *, product_version, windows_build, recorded_at,
          codex_version=None, target_version=None, note=None) -> dict:
    """The record for one measurement, refused unless every part of it is content-free.

    `observed` is what the probe saw, in closed words, counts, booleans and aliases; `verdict`
    is pass, fail or blocked; a verdict that is not a pass needs a `note` saying what happened
    instead, as the live-acceptance schema asks."""
    measurement = Measurement(measurement)
    verdict = Verdict(verdict)
    if not isinstance(observed, dict):
        raise EvidenceError("an observation is an object of what was seen")
    for key, value in observed.items():
        if not isinstance(key, str) or not re.fullmatch(r"[a-z][a-z0-9_]{0,47}", key):
            raise EvidenceError("an observed field's name is a plain word")
        if not _content_free(value):
            raise EvidenceError("an observed value is not a boolean, a count, an alias or a "
                                "closed word; the record holds nothing else")
    agy = measurement == Measurement.AM8
    record = {"format": AGY_MEASUREMENT_FORMAT if agy else MEASUREMENT_FORMAT,
              "step": str(measurement), "verdict": str(verdict), "recorded_at": str(recorded_at),
              "product_version": str(product_version)}
    if agy:
        if target_version is not None and not (isinstance(target_version, str) and AGY_VERSION.fullmatch(target_version)):
            raise EvidenceError("the agy version must be a version number")
        record.update(target="agy", target_version=target_version)
    else:
        record["codex_version"] = str(codex_version)
    record.update(windows_build=str(windows_build), observed=dict(observed))
    if verdict != Verdict.PASS and not (isinstance(note, str) and note.strip()):
        raise EvidenceError("a verdict that is not a pass needs a note saying what happened")
    if note is not None:
        if not isinstance(note, str):
            raise EvidenceError("a note is text")
        record["note"] = note
    if agy:
        record.update(note=note, completion=None)
    for value in (recorded_at, product_version, record.get("codex_version"), windows_build, note):
        if value is not None and not _no_content(str(value)):
            raise EvidenceError("a field holds something that identifies a person, a path or a "
                                "conversation; a record never does")
    return record


def path_for(measurement, *, directory=None) -> Path:
    """The one file a measurement's record is written to. One per measurement, overwritten on a
    re-run, so a later reading of a Codex never sits beside an older one that disagrees."""
    directory = DEFAULT_DIRECTORY if directory is None else Path(directory)
    return directory / ("measurement-%s.json" % Measurement(measurement))


def complete(measurement, verdict, note, *, recorded_at, codex_version=None, target_version=None, directory=None) -> Path:
    """Append a person's completion to the blocked record of `measurement`, and return its file.

    After a probe leaves a verdict blocked - it saw what the harness could see and left the rest
    for a person to do in the Codex app - the person records what they saw with a pass or a fail
    and one closed note code (measure-verdict). The completion is added to the record, which
    keeps its own blocked verdict beside it: the probe found what it found, and the person's
    reading sits next to it, not over it.

    It is refused unless the record is here, its verdict is blocked, and it was measured on this
    same target version - a completion for another version is a different measurement, and there is
    nothing here for it to complete. The completion is content-free by the same construction the
    rest of a record is: a verdict, a closed note code, and an ISO-8601 minute, and nothing else.
    """
    measurement = Measurement(measurement)
    verdict = Verdict(verdict)
    if verdict not in (Verdict.PASS, Verdict.FAIL):
        raise EvidenceError("a completion is a pass or a fail")
    try:
        note = NoteCode(note)
    except ValueError:
        raise EvidenceError("a completion's note is one of the closed note codes") from None
    target = path_for(measurement, directory=directory)
    if not target.is_file():
        raise EvidenceError("there is no blocked record of this measurement to complete")
    try:
        record = json.loads(target.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        raise EvidenceError("the record could not be read to complete it") from None
    agy = measurement == Measurement.AM8
    if not isinstance(record, dict) or record.get("format") != (AGY_MEASUREMENT_FORMAT if agy else MEASUREMENT_FORMAT):
        raise EvidenceError("the file is not a measurement record")
    if record.get("step") != str(measurement):
        raise EvidenceError("the record is of another measurement")
    if record.get("verdict") != str(Verdict.BLOCKED):
        raise EvidenceError("only a blocked record can be completed by hand")
    if agy and (record.get("target") != "agy" or not isinstance(target_version, str)
                or not AGY_VERSION.fullmatch(target_version) or record.get("target_version") != target_version):
        raise EvidenceError("the blocked record was measured on another agy version; re-measure first")
    if not agy and (codex_version is None or str(record.get("codex_version")) != str(codex_version)):
        raise EvidenceError("the blocked record was measured on another Codex; re-measure first")
    if verdict == Verdict.PASS and contradicts_pass(measurement, record):
        raise EvidenceError("the record's own observations contradict a pass; record a fail or measure again")
    completion = {"verdict": str(verdict), "note": str(note), "recorded_at": str(recorded_at)}
    for value in completion.values():
        if not _no_content(value):
            raise EvidenceError("a completion field holds something that identifies a person, a "
                                "path or a conversation; a record never does")
    record["completion"] = completion
    _write_atomic(target, record)
    return target


def outcome(record):
    """(verdict, target version) that `record` settles, or None where it settles nothing.

    A pass or a fail is what the probe found; a blocked probe settles only through a person's
    completion beside it (`complete`), whose verdict it then is. A blocked record nobody
    completed, or anything that is not a measurement record, is no verdict at all - which a
    capability's statement shows as a route not measured, never as a pass (arming.warnings_for)."""
    if not isinstance(record, dict):
        return None
    try:
        measurement = Measurement(record.get("step"))
    except ValueError:
        return None
    if measurement == Measurement.AM8 and record.get("format") == AGY_MEASUREMENT_FORMAT:
        version = record.get("target_version")
        if record.get("target") != "agy" or not isinstance(version, str) or not AGY_VERSION.fullmatch(version):
            return None
    elif measurement != Measurement.AM8 and record.get("format") == MEASUREMENT_FORMAT:
        version = record.get("codex_version")
    else:
        return None
    verdict = record.get("verdict")
    completion = record.get("completion")
    if verdict == str(Verdict.BLOCKED) and isinstance(completion, dict):
        verdict = completion.get("verdict")
        if verdict == str(Verdict.PASS) and contradicts_pass(measurement, record):
            return None
    if verdict not in (str(Verdict.PASS), str(Verdict.FAIL)) or not isinstance(version, str):
        return None
    return Verdict(verdict), version


def write(record, *, directory=None) -> Path:
    """Write one record. The directory has to be there already (the source tree's), so the
    harness run from an installed copy, which has none, is refused rather than inventing one."""
    directory = DEFAULT_DIRECTORY if directory is None else Path(directory)
    if not directory.is_dir():
        raise EvidenceError("docs/evidence/live/ is not here; run the measurement from the "
                            "source tree, not an installed copy")
    target = path_for(record["step"], directory=directory)
    _write_atomic(target, record)
    return target


def _write_atomic(target: Path, record: dict) -> None:
    """Readers see the previous record until the complete replacement is on disk."""
    text = json.dumps(record, ensure_ascii=False, indent=2, allow_nan=False) + "\n"
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=target.parent,
                                         prefix=target.stem + ".", suffix=".tmp", delete=False) as stream:
            temporary = Path(stream.name)
            stream.write(text)
            stream.flush()
            os.fsync(stream.fileno())
        # Windows requires the temporary file to be closed before replacing the target.
        os.replace(temporary, target)
    except BaseException:
        if temporary is not None:
            temporary.unlink(missing_ok=True)
        raise
