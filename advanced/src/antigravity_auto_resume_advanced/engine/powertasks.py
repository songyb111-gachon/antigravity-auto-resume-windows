# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Power after selected Antigravity tasks, using core's countdown and power gates.

The list binds each selected user-input step to the nonce of one core arming.
Recovery records and the transcript connect an error step to its user input,
and a delivered continuation to its next user input. Unknown evidence waits.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import tempfile
from types import SimpleNamespace

from antigravity_auto_resume import config, machine
from antigravity_auto_resume.domain import ids
from antigravity_auto_resume.domain.power_vocabulary import PowerTasks

from ..vocabulary import PromptState, RuleState

CAPABILITY = "power_after_tasks"
QUEUE, AT_RESET = "prompt_queue", "reset_message"
FILE_NAME = "power-tasks.json"
FORMAT = "antigravity-auto-resume/power-tasks/1"
FILE_LIMIT = 16 * 1024
# How many tasks one arming waits for at most, and how many cut-offs one task is followed through (follow.STEPS).
MOST = 16
STEPS = 12
LOCK_SECONDS = 5.0
# How one task ended, or that it has not.
RUNNING, COMPLETED, FAILED, INTERRUPTED, UNKNOWN = "running", "completed", "failed", "interrupted", "unknown"
ENDS = (RUNNING, COMPLETED, FAILED, INTERRUPTED, UNKNOWN)
_KEYS = {"format", "nonce", "armed_at", "failed", "interrupted", "tasks"}
# A cut-off core gave up because the person (or a newer cut-off) continued the conversation: the task goes on in the
# conversation's newest turn, never ends where it was cut off (v0.6.23 final, audit M7).
CONTINUED = frozenset({"superseded_by_user", "superseded"})


def path_of(paths) -> Path:
    return Path(paths.advanced_dir) / FILE_NAME


# ------------------------------------------------------------------------------ the list
def valid(document) -> bool:
    """Whether `document` is a list as this writes one: exactly its keys, a power nonce, two booleans, 1 to MOST tasks
    each exactly a conversation id and a turn id, no conversation twice."""
    if not isinstance(document, dict) or set(document) != _KEYS or document["format"] != FORMAT:
        return False
    if not ids.is_power_nonce(document["nonce"]) or type(document["armed_at"]) not in (int, float):
        return False
    if type(document["failed"]) is not bool or type(document["interrupted"]) is not bool:
        return False
    tasks = document["tasks"]
    if not isinstance(tasks, list) or not 1 <= len(tasks) <= MOST:
        return False
    for task in tasks:
        if (not isinstance(task, dict) or set(task) != {"thread_id", "turn_id"} or not ids.is_uuid(task["thread_id"])
                or not ids.is_uuid(task["turn_id"])):
            return False
    return len({task["thread_id"] for task in tasks}) == len(tasks)


def read(paths):
    """The list as it may be believed, or None: missing, a link, too large, unreadable or not valid."""
    path = path_of(paths)
    try:
        if config.is_link(path) or config.is_link(path.parent) or path.stat().st_size > FILE_LIMIT:
            return None
        document = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError, UnicodeError, RecursionError):
        return None
    return document if valid(document) else None


def write(paths, document) -> bool:
    """`document` written whole under the list's named lock (a temporary file flushed, then moved over it); False where
    it is not valid, the lock was not had, or Windows refused - with nothing left behind."""
    from antigravity_auto_resume.windows import Mutex
    if not valid(document):
        return False
    path = path_of(paths)
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        if config.is_link(path.parent):
            return False
        lock = Mutex(str(path), timeout=LOCK_SECONDS)
        lock.__enter__()
    except Exception:
        return False
    try:
        descriptor, temporary = tempfile.mkstemp(dir=str(path.parent), prefix="power-tasks.", suffix=".tmp")
        try:
            with os.fdopen(descriptor, "w", encoding="utf-8") as handle:
                json.dump(document, handle, sort_keys=True)
                handle.flush()
                os.fsync(handle.fileno())
            os.replace(temporary, path)
            return True
        except (OSError, ValueError, TypeError):
            try:
                os.unlink(temporary)
            except OSError:
                pass
            return False
    except OSError:
        return False
    finally:
        lock.__exit__(None, None, None)


def remove(paths) -> None:
    """The list gone, where it is (an arming spent or turned off). Never raises."""
    try:
        path = path_of(paths)
        if not config.is_link(path):
            path.unlink()
    except OSError:
        pass


# ------------------------------------------------------------------------------ one task's end
class Turns:
    """Content-free task identities and endings from the desktop source."""

    def __init__(self, paths, *, source=None):
        from antigravity_auto_resume.antigravity.paths import resolve_home
        from antigravity_auto_resume.antigravity.source import AntigravitySource
        if source is None:
            home = resolve_home()
            if home is None:
                raise OSError("desktop home unavailable")
            source = AntigravitySource(home, product_home=paths.home)
        self.source = source

    def _read(self, thread, row=None):
        if row is None:
            row = self.source._conversation_row(thread)
        if row is None or row.get("summary_unreadable"):
            raise OSError("conversation unavailable")
        parsed = self.source.read_conversation(thread)
        if not self.source._projection_agrees(row, parsed):
            raise OSError("conversation history incomplete")
        return row, parsed

    def latest(self, thread, row=None):
        from antigravity_auto_resume.antigravity.passed import step_turn_id
        row, parsed = self._read(thread, row)
        users = parsed["user_inputs"]
        if not users:
            return None
        turn = step_turn_id(thread, users[-1]["step_index"])
        return SimpleNamespace(turn_id=turn, status=self._status(row, parsed, users[-1]["step_index"]))

    def _slice(self, thread, turn):
        from antigravity_auto_resume.antigravity.passed import step_turn_id
        row, parsed = self._read(thread)
        for user in parsed["user_inputs"]:
            index = user["step_index"]
            if step_turn_id(thread, index) == turn:
                return row, parsed, index
        raise OSError("turn unavailable")

    def error_turns(self, thread, turn):
        from antigravity_auto_resume.antigravity.passed import step_turn_id
        from antigravity_auto_resume.antigravity.source import _step_slice
        row, parsed, index = self._slice(thread, turn)
        _, errors, _ = _step_slice(parsed, index)
        return {step_turn_id(thread, error["step_index"]) for error in errors}

    def status(self, thread, turn):
        return self._status(*self._slice(thread, turn))

    def _status(self, row, parsed, index):
        from antigravity_auto_resume.antigravity import history
        from antigravity_auto_resume.antigravity.source import _step_slice
        turns, errors, later = _step_slice(parsed, index)
        if later:
            # Only the current slice has the summary's authoritative termination.
            return None
        active = (history.RUN_STATUS_RUNNING, history.RUN_STATUS_CANCELING, history.RUN_STATUS_BUSY)
        if (row.get("status") in (*active, "RUNNING", "CANCELING", "BUSY", "CASCADE_RUN_STATUS_RUNNING",
                                  "CASCADE_RUN_STATUS_CANCELING", "CASCADE_RUN_STATUS_BUSY")
                or row.get("summary_status") in active
                or row.get("not_fully_idle") or row.get("summary_not_fully_idle")
                or row.get("background_task_count") or row.get("has_running_subagents")):
            return "inProgress"
        if not history.is_idle_status(row.get("status")) or row.get("summary_status") not in (None, history.RUN_STATUS_IDLE):
            return None
        reason = row.get("termination_reason")
        if row.get("cut_off") or row.get("killed"):
            return None  # Desktop can resume a cut-off task itself.
        if reason == history.TERMINATION_USER_CANCELED:
            return "interrupted"
        if reason == history.TERMINATION_ERROR and errors:
            return "failed"
        if reason == history.TERMINATION_NO_TOOL_CALL and turns:
            last = turns[-1]
            if (last.get("type") == "PLANNER_RESPONSE" and last.get("status") == "DONE"
                    and all(error["step_index"] < last["step_index"] for error in errors)):
                return "completed"
        return None

    def pending_failure(self, thread, turn):
        """A recoverable error may precede the engine's durable waiting record."""
        latest = self.source.latest(thread)
        return (latest is not None and latest.get("user_turn_id") == turn
                and latest.get("category") is not None)


def _cut_off(records, turn_id, parent, aliases=()):
    """Core's interruption of `turn_id` - or, failing that, the one whose parent is `parent` - the earliest detected
    (control/follow.py's rule)."""
    found = [record for record in records if record.get("turn_id") in {turn_id, *aliases}]
    if not found and parent is not None:
        found = [record for record in records if record.get("parent_interruption_id") == parent]
    found.sort(key=lambda record: (record.get("detected_at") or 0, record.get("interruption_id") or ""))
    return found[0] if found else None


def _status_end(status) -> str:
    return {"inProgress": RUNNING, "completed": COMPLETED, "failed": FAILED,
            "interrupted": INTERRUPTED}.get(status, UNKNOWN)


def _newer(thread, turn, latest_of):
    """The conversation's newest turn where it is another than `turn`, else None. Antigravity says how the newest turn
    ended and nothing of the turns before it, so a task somebody went on with ends where the conversation does."""
    following = getattr(latest_of(thread), "turn_id", None) if latest_of is not None else None
    return following if ids.is_uuid(following) and following != turn else None


def end_of(task, records, status_of, latest_of=None, error_turns=None, pending_failure=None) -> str:
    """How the task `task` stands (ENDS): `records` core's interruptions of its conversation, `status_of(thread, turn)`
    a turn's status (None for no such turn; raising for unreadable), `latest_of(thread)` the conversation's newest turn
    (None for no turn; raising for unreadable) - followed where the person continued the conversation
    themselves (CONTINUED, or a later turn of their own). Pure but for `status_of` and `latest_of`."""
    thread, turn, parent, seen = task["thread_id"], task["turn_id"], None, set()
    try:
        for _ in range(STEPS):
            aliases = error_turns(thread, turn) if error_turns is not None else ()
            record = _cut_off(records, turn, parent, aliases)
            if record is None:
                end = _status_end(status_of(thread, turn))
                following = _newer(thread, turn, latest_of) if end == UNKNOWN else None
                if following is not None:
                    turn, parent = following, None  # no cut-off here: the person simply went on with the conversation
                    continue
                if end == FAILED and pending_failure is not None and pending_failure(thread, turn):
                    return RUNNING
                return end
            key = record.get("interruption_id")
            if key in seen:
                return UNKNOWN
            seen.add(key)
            state = record.get("state")
            if state in machine.WAITING or state not in machine.TERMINAL:
                return RUNNING                       # waiting for its recovery, or on its way
            if state in ("submission_unknown", "outcome_unverified"):
                return UNKNOWN
            if state in ("recovered", "resumed", "handed_over", "recovery_turn_failed") and (
                    state in ("recovered", "resumed") or record.get("recovery_turn_id")):
                following = record.get("recovery_turn_id")
                if not ids.is_uuid(following):
                    return RUNNING
                turn, parent = following, key
                continue
            following = _newer(thread, turn, latest_of) if state in CONTINUED else None
            if following is not None:
                turn, parent = following, key       # the person's own turn after it is the task's continuation
                continue
            status = _status_end(status_of(thread, turn))
            following = _newer(thread, turn, latest_of) if status == UNKNOWN else None
            if following is not None:
                turn, parent = following, None
                continue
            if status in (UNKNOWN, RUNNING):
                return status
            return INTERRUPTED if status == INTERRUPTED else FAILED
    except Exception:
        return UNKNOWN
    return UNKNOWN


def judge(ends, failed=False, interrupted=False) -> str:
    """The one word for every task's end: UNKNOWN if any cannot be read, RUNNING while any runs, MET when each ended in
    an ending counted - completed always, failed and interrupted where the person chose - else NOT_MET."""
    ends = list(ends)
    if not ends or any(end not in ENDS or end == UNKNOWN for end in ends):
        return PowerTasks.UNKNOWN.value
    if RUNNING in ends:
        return PowerTasks.RUNNING.value
    counted = {COMPLETED} | ({FAILED} if failed else set()) | ({INTERRUPTED} if interrupted else set())
    return PowerTasks.MET.value if all(end in counted for end in ends) else PowerTasks.NOT_MET.value


# ------------------------------------------------------------------------------ the capability's code
def core_records(paths) -> list:
    """Core's interruptions, every one, read as follow.py reads them; Raises where it cannot be read."""
    from antigravity_auto_resume.store import Store
    if not (Path(paths.state_dir) / "state.sqlite").is_file():
        raise OSError("recovery state unavailable")
    with Store(paths.state_dir) as store:
        return list(store.all_records())


class PowerAfterTasks:
    """power_after_tasks' code: its answer at P21. `records` and `turns` are seams a test fills: core's interruptions
    (`core_records`), and Antigravity's turn history."""

    def __init__(self, paths, *, records=None, turns=None):
        self.paths = paths
        self._records = records or (lambda: core_records(paths))
        self._turns = turns
        self._scoped = None

    def bind(self, scoped):
        self._scoped = scoped

    def queued(self) -> set:
        """The conversations a person's message is due in now and has not gone or is on its way, queued or written for a
        reset that has come (prompt_queue and reset_message, each while it is on): their task has more to do. Raises
        where it cannot be read. One due later holds nothing."""
        scoped = self._scoped
        if scoped is None:
            return set()
        found = set()
        if scoped.armed(AT_RESET):
            found = {rule["thread_id"] for rule in scoped.resets.reset_rules(capability=AT_RESET)
                     if rule["state"] == RuleState.READY}
        if not scoped.armed(QUEUE):
            return found
        handle = scoped.prompts
        now = handle.now()
        return found | {row["thread_id"] for row in handle.prompts(pending=True)
                        if row["state"] != PromptState.HELD and (row["due_at"] is None or row["due_at"] <= now)}

    def turns(self):
        if self._turns is not None:
            return self._turns
        return Turns(self.paths)

    def stand(self, document):
        """[(task, its end)] for the list `document`, every task UNKNOWN where core's records cannot be read."""
        try:
            records = self._records()
            turns = self.turns()
            queued = self.queued()
        except Exception:
            return [(task, UNKNOWN) for task in document["tasks"]]
        found = []
        for task in document["tasks"]:
            own = [record for record in records if record.get("thread_id") == task["thread_id"]]
            if task["thread_id"] in queued:
                found.append((task, RUNNING))
                continue
            found.append((task, end_of(task, own, turns.status, getattr(turns, "latest", None),
                                       getattr(turns, "error_turns", None),
                                       getattr(turns, "pending_failure", None))))
        return found

    def power(self, facts):
        """P21: {"tasks": PowerTasks word, "threads": the list's conversations}. A list missing, not valid, or for
        another arming's nonce answers UNKNOWN with no conversation: core waits."""
        nonce = facts.get("nonce") if isinstance(facts, dict) else None
        document = read(self.paths)
        if document is None or not ids.is_power_nonce(nonce) or document["nonce"] != nonce:
            return {"tasks": PowerTasks.UNKNOWN.value, "threads": []}
        word = judge([end for _task, end in self.stand(document)], document["failed"], document["interrupted"])
        threads = [task["thread_id"] for task in document["tasks"]]
        if word == PowerTasks.MET.value:
            # "Nothing else waits": the person's message that is due in another conversation is waited for too.
            try:
                word = PowerTasks.RUNNING.value if self.queued() else word
            except Exception:
                word = PowerTasks.UNKNOWN.value
        return {"tasks": word, "threads": threads}


def make(paths) -> PowerAfterTasks:
    return PowerAfterTasks(paths)
