# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Read the measured agy 1.6.1 quota stops from their own conversation store."""
from __future__ import annotations

import hashlib
import os
from pathlib import Path

from antigravity_auto_resume import config, failures
from antigravity_auto_resume.antigravity import AntigravitySource, errors, history, paths
from antigravity_auto_resume.antigravity.passed import step_turn_id
from antigravity_auto_resume.domain import ids
from antigravity_auto_resume.domain.plug import ExtraHome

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


class CliSource(AntigravitySource):
    """Only authoritative top-level CLI conversations; no temporary or stalled turns."""

    def __init__(self, home, desktop):
        super().__init__(home)
        self.desktop = Path(desktop)

    def conversations(self, *, include_subagents=False):
        summary = paths.summaries_db(self.home)
        if not all(safe_file(self.home, file) for file in self.database_files(summary)):
            return []
        rows = history.list_conversations(self.home, ownership=True)
        result = []
        for row in rows:
            if row.get("app_data_dir") != CLI_DIRECTORY:
                continue
            conversation = row["conversation_id"]
            database = paths.conversation_db(self.home, conversation)
            transcript = paths.transcript_full_path(self.home, conversation)
            files = (*self.database_files(database), transcript)
            if all(safe_file(self.home, file) for file in files) and database.is_file() and transcript.is_file():
                result.append(row)
        return result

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
        # A history in this second root must never be submitted through the desktop relay.
        return history_exists(self.home, conversation)

    @staticmethod
    def _labels(row):
        labels = AntigravitySource._labels(row)
        if row is not None and not labels["name"]:
            labels["name"] = labels["project"] or row["conversation_id"]
        return labels

    def activity(self, threads=(), now=None, recent=3600, booted=None):
        """An open terminal, even if idle, or a run of ours holds a PC power action."""
        unknown = {"history": None, "running": None, "queued": None}
        try:
            from antigravity_auto_resume.win.inventory import resource_users
            rows = self.conversations()
            owned = {row["conversation_id"] for row in rows}
            summary = paths.summaries_db(self.home)
            if not all(safe_file(self.home, file) for file in self.database_files(summary)):
                return unknown
            listed = {row["conversation_id"] for row in history.list_conversations(self.home, ownership=True,
                                                                                include_subagents=True)
                      if row.get("app_data_dir") == CLI_DIRECTORY and not row.get("killed")}
            if not (set(threads) | listed) <= owned:
                return unknown
            running = int(getattr(self, "active_run", lambda: False)())
            queued = 0
            for row in rows:
                thread = row["conversation_id"]
                lock = paths.presence_lock(self.home, thread)
                if not safe_file(self.home, lock) or not lock.is_file():
                    return unknown
                running += bool(resource_users(lock)) or not history.conversation_is_idle(self.home, thread)
                if not self.projection(thread)["fresh"]:
                    return unknown
                queued += history.count_queued_steps(self.home, thread, booted=booted)
            return {"history": True, "running": running, "queued": queued}
        except Exception:
            return unknown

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
    """Identify copied rows without reading a conversation's messages."""
    if not ids.is_uuid(thread):
        return False
    desktop = paths.resolve_home()
    if desktop is None:
        return False
    home = local_home(desktop)
    if home is None:
        return False
    try:
        if any(row["conversation_id"] == thread and row.get("source") == "CORTEX_TRAJECTORY_SOURCE_CLI"
               for row in history.list_conversations(desktop, ownership=True)):
            return True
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
