# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Read the measured agy 1.6.1 quota stops from their own conversation store."""
from __future__ import annotations

import hashlib
import os
from pathlib import Path

from antigravity_auto_resume import config, failures
from antigravity_auto_resume.antigravity import AntigravitySource, errors, history, paths, transcript
from antigravity_auto_resume.antigravity.passed import step_turn_id
from antigravity_auto_resume.antigravity.source import _row_modified_epoch
from antigravity_auto_resume.domain import errors as domain_errors, ids
from antigravity_auto_resume.domain.plug import ExtraHome
from antigravity_auto_resume.win import inventory

CAPABILITY = "other_sessions"
CLI_DIRECTORY = "antigravity-cli"


def home_key(home):
    canonical = os.path.realpath(home)
    return hashlib.sha256(b"antigravity-cli\0" + os.fsencode(os.path.normcase(canonical))).hexdigest()


def local_home(desktop):
    """The CLI store measured beside the desktop store, never a redirected root."""
    candidate = Path(desktop).parent / CLI_DIRECTORY
    if not candidate.is_absolute() or paths.is_forbidden_secret_path(candidate):
        return None
    if any(config.is_link(part) for part in (candidate, *candidate.parents)):
        return None
    return paths.resolve_home(candidate)


def safe_file(root, file):
    """Refuse linked histories (including junctions and database sidecars)."""
    paths.assert_safe_read_path(file)
    for part in (file, *file.parents):
        try:
            part.lstat()
        except FileNotFoundError:
            pass
        if config.is_link(part):
            return False
        if part == root:
            return True
    return False


def history_exists(root, conversation):
    """Any history in another root is enough to hold a possible duplicate."""
    database = paths.conversation_db(root, conversation)
    transcript = paths.transcript_full_path(root, conversation)
    for file in (database, transcript):
        try:
            file.lstat()
        except FileNotFoundError:
            continue
        except OSError:
            return True
        return True
    return False


def went_on_in_desktop(desktop, home, conversation):
    """Whether the person went on with a conversation of agy's in the desktop app: its newest message there was written
    after everything agy's own history of it holds. From then on it is the desktop's, as it is while this capability is
    off; agy's engine leaves it alone (`collision`), so one engine answers for it. False where either cannot be read, and
    for one only opened there, whose copy ends where agy's does."""
    try:
        there, here = (transcript.read_transcript_full(root, conversation) for root in (desktop, home))
        written = [row["created_at_epoch"] for row in there["user_inputs"]]
        before = [row["created_at_epoch"] for name in ("user_inputs", "turns", "errors") for row in here[name]]
        return bool(there["complete"] and here["complete"] and written and before
                    and max(written) > max(before))
    except Exception:
        return False


class CliSource(AntigravitySource):
    """Only authoritative top-level CLI conversations; no temporary or stalled turns."""

    def __init__(self, home, desktop):
        super().__init__(home)
        self.desktop = Path(desktop)
        self.active_run = lambda: False              # cli_backend.py: whether a run of ours is live

    def conversations(self, *, include_subagents=False):
        return [row for row in self._listed(include_subagents) if self._whole(row["conversation_id"])]

    def _listed(self, include_subagents=False):
        """agy's own rows of its summaries, whatever of their history is there."""
        if not all(safe_file(self.home, file) for file in self.database_files(paths.summaries_db(self.home))):
            return []
        rows = history.list_conversations(self.home, ownership=True, include_subagents=include_subagents)
        return [row for row in rows if row.get("app_data_dir") == CLI_DIRECTORY]

    def _whole(self, conversation):
        database = paths.conversation_db(self.home, conversation)
        written = paths.transcript_full_path(self.home, conversation)
        return (all(safe_file(self.home, file) for file in (*self.database_files(database), written))
                and database.is_file() and written.is_file())

    def latest(self, thread_id):
        """The desktop source's, but a stop that cannot be seen now is not one the conversation went on after: a store
        without its summaries, or a conversation listed without its files, raises, and its recovery waits."""
        found = super().latest(thread_id)
        if found is None and (not paths.summaries_db(self.home).is_file()
                              or any(row["conversation_id"] == thread_id and not row["killed"]
                                     and not self._whole(thread_id) for row in self._listed())):
            raise OSError("the conversation's history is not there now")
        return found

    @staticmethod
    def database_files(database):
        return (database, database.with_name(database.name + "-wal"), database.with_name(database.name + "-shm"))

    def read_conversation(self, conversation_id):
        if not ids.is_uuid(conversation_id):
            raise ValueError("invalid conversation id")
        path = paths.transcript_full_path(self.home, conversation_id)
        if not safe_file(self.home, path):
            raise PermissionError("linked transcript")
        return super().read_conversation(conversation_id)

    def conversation_steps(self, conversation_id):
        if not ids.is_uuid(conversation_id):
            raise ValueError("invalid conversation id")
        database = paths.conversation_db(self.home, conversation_id)
        if not all(safe_file(self.home, file) for file in self.database_files(database)):
            raise PermissionError("linked conversation database")
        return super().conversation_steps(conversation_id)

    def collision(self, conversation):
        return history_exists(self.desktop, conversation)

    def excludes_primary(self, conversation):
        # A history in this second root is never submitted through the desktop relay, until the person writes there.
        return history_exists(self.home, conversation) and not went_on_in_desktop(self.desktop, self.home, conversation)

    @staticmethod
    def _labels(row):
        labels = AntigravitySource._labels(row)
        if row is not None and not labels["name"]:
            labels["name"] = labels["project"] or row["conversation_id"]
        return labels

    def activity(self, threads=(), now=None, recent=3600.0, booted=None):
        """The desktop source's three answers (antigravity/source.py `activity`) for the conversations of `agy`.

        There is no app whose running says that work goes on: a conversation is at work while an `agy` has it open - it
        holds the conversation's presence lock, or its parent's - and the summary says so, or while a run of ours is
        live. A terminal left open with nothing running holds no power action, as the desktop app left open holds
        none; nor does what an ended `agy` left unfinished, which nothing goes on with."""
        unknown = {"history": None, "running": None, "queued": None}
        try:
            summary = paths.summaries_db(self.home)
            if not all(safe_file(self.home, file) for file in self.database_files(summary)):
                return unknown
            rows = [row for row in history.list_conversations(self.home, ownership=True, include_subagents=True)
                    if row.get("app_data_dir") == CLI_DIRECTORY]
            # A conversation opened and never written to has a row and no history: nothing of it can be behind.
            begun = [row for row in rows if row["conversation_id"] in threads or history_exists(self.home, row["conversation_id"])]
            agrees = self._history_agrees(begun, threads, now, recent)
            if agrees is not True:
                return unknown if agrees is None else dict(unknown, history=False)
            if not domain_errors.epoch(booted) or any(row.get("summary_unreadable") for row in rows):
                return dict(unknown, history=True)
            by_id = {row["conversation_id"]: row for row in rows}
            working = [row for row in rows if self._conversation_is_running(row, now, booted) and self._open(row, by_id)]
            queued = 0
            for row in begun:
                waits = history.count_queued_steps(self.home, row["conversation_id"], booted=booted,
                                                   summary_modified=_row_modified_epoch(row))
                queued += waits if waits and self._open(row, by_id) else 0
            return {"history": True, "running": int(self.active_run()) + len(working), "queued": queued}
        except Exception:
            return unknown

    def _open(self, row, by_id):
        """Whether an `agy` has this conversation open, or one above it: a subagent works inside its parent's."""
        seen = set()
        while row is not None and row["conversation_id"] not in seen:
            seen.add(row["conversation_id"])
            lock = paths.presence_lock(self.home, row["conversation_id"])
            if not safe_file(self.home, lock):
                raise PermissionError("linked presence lock")
            if lock.is_file() and inventory.resource_users(lock):        # the 0-byte file stays behind when nobody holds it
                return True
            row = by_id.get(row.get("parent_conversation_id"))
        return False

    def latest_failures(self, since=None, **_options):
        return [row for row in super().latest_failures(since)
                if not self.collision(row["thread_id"])]

    def _failure_record_for(self, conversation_id, *args, **kwargs):
        record = super()._failure_record_for(conversation_id, *args, **kwargs)
        if not record or record["category"] != failures.USAGE_LIMIT:
            return None
        steps, newest = history.read_error_steps_with_latest(self.home, conversation_id, newest_only=True)
        if not steps or newest != record["ordinal"] or steps[0]["step_index"] != newest:
            return None
        stop = errors.classify_error(steps[0], blocked_model=True)
        if (stop["category"] != failures.USAGE_LIMIT or stop["blocked_pool"] != record["blocked_pool"]
                or stop["reset_at"] != record["reset_at"]):
            return None
        record["conversation_model"] = stop.get("blocked_model")
        record["conversation_pool"] = stop["blocked_pool"]
        return record

    def turn_observation(self, thread_id, turn_id, marker):
        seen = super().turn_observation(thread_id, turn_id, marker)
        if not seen.get("found"):
            return seen
        # Quota errors are persisted in the steps database, not necessarily in the transcript.
        for error in history.read_error_steps(self.home, thread_id):
            user = error.get("user_step_index")
            if type(user) is int and step_turn_id(thread_id, user) == turn_id:
                seen["status"] = "failed"
                if error.get("stop_epoch") is not None:
                    seen["completed_at"] = error["stop_epoch"]
                break
        return seen

    def stalled_turns(self, since, quiet_seconds, now):
        return []

    def message_claim_binding(self, *args, **kwargs):
        # The desktop relay cannot deliver a message to this root.
        return None

    def elsewhere(self, home):
        return type(self)(home, self.desktop)


class CliSessions:
    def __init__(self, paths):
        self.paths = paths

    def sessions(self):
        return frozenset({"cli"})


def make(paths):
    return CliSessions(paths)


def source_for(desktop, key):
    home = local_home(desktop)
    return CliSource(home, desktop) if home is not None and home_key(home) == key else None


def cli_conversation(thread):
    """Whether `thread` is a conversation of agy's, which no message written for later can be sent into.

    One the desktop app lists as its own is told by whether agy's store has files of it, so a store of agy's that cannot
    be read holds no desktop conversation's message. Reads no conversation."""
    if not ids.is_uuid(thread):
        return False
    desktop = paths.resolve_home()
    home = local_home(desktop) if desktop is not None else None
    if home is None:
        return False
    try:
        own = [row for row in history.list_conversations(desktop, ownership=True) if row["conversation_id"] == thread]
    except Exception:
        own = []
    if own:
        return own[0].get("source") == "CORTEX_TRAJECTORY_SOURCE_CLI" or history_exists(home, thread)
    try:
        summary = paths.summaries_db(home)
        if not all(safe_file(home, file) for file in CliSource.database_files(summary)):
            return True
        return any(row["conversation_id"] == thread and row.get("app_data_dir") == CLI_DIRECTORY
                   for row in history.list_conversations(home, ownership=True))
    except Exception:
        return True


def adapters(desktop, backend, kinds, existing, runtime):
    home = local_home(desktop)
    if home is None:
        return None
    key = home_key(home)
    enabled = "cli" in kinds
    if not enabled and key not in existing:
        return ()
    from .cli_backend import CliBackend
    made = getattr(runtime, "_cli_adapter", None)
    if made is None or made.key != key or made.backend.primary is not backend:
        source = CliSource(home, desktop)
        made = ExtraHome(key, str(home), source, CliBackend(source, backend, runtime.state, clock=runtime.clock), enabled)
        runtime._cli_adapter = made
    runtime._cli_home_key = key
    return (ExtraHome(key, made.path, made.source, made.backend, enabled),)
