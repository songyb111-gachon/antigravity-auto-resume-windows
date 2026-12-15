# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The measurement harness: what the owner runs by hand to find whether a capability can work.

Several of this edition's capabilities depend on a fact only a live machine can give - that a
queued message reaches a notLoaded thread when it is opened, that a headless turn behaves when
its approvals are declined, that the WMI escape still leaves a process outside Codex's job, that a
goal set active beside a queued turn carries on while the app holds the conversation (M2b). An
agent never learns these: it never touches the real install (the whole product turns on that
rule). So the owner runs `measure <id>` on a throwaway conversation, once per Codex version, and
each run writes one content-free record to docs/evidence/live/ (evidence.py), and what a release
carries of them is measured.py. A capability whose measurement failed, or has not passed for the
Codex in force, says so as a warning in its statement, which the person confirms by turning it on
(arming.warnings_for; the owner's rule of 2026-09-26, which replaced decision C7).

Nothing here runs unless a person asks for it. A measurement opens a one-turn session
(codex/protocol.Session) restricted to the methods it declared, reads what it can, and records a
verdict and a content-free observation; the M-list that only a person can set up (a second
server running, an account signed out and back in) records what the harness could see and leaves
the verdict blocked, with a note, for the person to complete. `run` is driven through injected
factories, so the tests give it a fake session and a fake launcher and no test opens a real
Codex or starts a real process.
"""
from __future__ import annotations

import hashlib
from pathlib import Path
import re
import subprocess
import sys
import time
import uuid

from antigravity_auto_resume import config
from antigravity_auto_resume_advanced.codex.legacy.appserver import OVERSIZE
from antigravity_auto_resume_advanced.codex.legacy.errors import AdapterError
from antigravity_auto_resume.diagnostics import Redactor
from antigravity_auto_resume.domain.ids import is_uuid
from antigravity_auto_resume.win.kernel import NO_WINDOW

from . import autocheck, evidence
from .codex import credits, inuse
from .codex.protocol import Session, SessionRefused, methods_for
from .measured import MEASURED
from .vocabulary import AutoResult, Measurement, NoteCode, ObservedWord, PlanWord, SpendOutcome, Verdict


def _iso(now) -> str:
    """The moment as the record keeps it: an ISO-8601 minute in UTC, no finer, so nothing about
    when a person ran it beyond the day and minute is written."""
    return time.strftime("%Y-%m-%dT%H:%MZ", time.gmtime(now))


class Context:
    """What one measurement is run with: a way to open its session, a launcher for the one that
    starts a process, the aliases for any id it records, and the versions the record carries.

    The factories are injected. In production `live` wires the real ones; a test wires fakes, so
    no test opens a real Codex or starts a real process.
    """
    def __init__(self, measurement, *, session_factory=None, launcher=None, backend=None,
                 versions=None, redactor=None, thread=None, may_spend=False, cli=None, ipc=None, hands=None,
                 agy_path=None, agy_sha256=None):
        self.measurement = Measurement(measurement)
        self.agy_path = agy_path
        self.agy_sha256 = agy_sha256
        self.target_version = None
        # v0.6.19: the run's other hands, each a callable by name - `open_link` (a conversation's link opened),
        # `power` (the power settings read), `wake_after` (a wake timer set and waited for) and `scratch_cli` (the
        # engine run on a scratch Codex home). Production wires live_hands; a test wires fakes; one not given does
        # nothing, so no test reaches the real one.
        self._hands = dict(hands or {})
        # v0.6.16-beta.3, the read-only probes: `cli` runs the engine's own CLI help (a callable given a
        # tuple of arguments, answering its stdout text or None), and `ipc` looks at the Desktop's IPC pipe
        # (a callable answering a dict of booleans). Both are seams: production wires the real ones
        # (live_cli, live_ipc), and a test wires fakes, so no test runs the CLI or touches the pipe.
        self._cli = cli
        self._ipc = ipc
        # The person's second, explicit yes that MR may spend one real reset credit (v0.6.14): False
        # unless the Dashboard's request said so in as many words (surfaces.measure), and nothing
        # else is ever spent by a measurement.
        self.may_spend = may_spend is True
        self._session_factory = session_factory
        self.launcher = launcher
        self.backend = backend
        self.versions = versions or {}
        self.redactor = redactor or Redactor()
        # An optional real throwaway conversation the owner pointed this measurement at. It is
        # validated as a Codex thread id and used in the calls the probe makes, so a measurement
        # can run against a real conversation instead of the placeholder. It is never written
        # into the record: the record holds only that one was given (`thread_given`), because a
        # conversation id is exactly the kind of content this whole edition keeps out of state.
        self.thread_given = bool(thread)
        # v0.6.17: MQP's two to four throwaway conversations, named comma-separated; every other measurement one.
        self.probe_threads = tuple(thread.split(",")) if thread else (_SAMPLE_THREAD,)
        self.probe_thread = self.probe_threads[0]

    def open(self):
        """The one-turn session for this measurement, restricted to the methods it declared. A
        measurement that declares none (MW works from the launcher) has no session to open."""
        if not methods_for(self.measurement) - {"initialize", "initialized"}:
            raise EvidenceUnavailable("this measurement opens no session")
        if self._session_factory is None:
            raise EvidenceUnavailable("no session was provided")
        return self._session_factory(self.measurement)

    def open_scratch(self, home):
        """MB's session (v0.6.16-beta.4): one opened on the Codex home `home` the harness made, never the person's -
        only through a factory that takes one (its `home` argument); any other is refused, so MB never writes a
        configuration it did not make."""
        import inspect
        if self._session_factory is None:
            raise EvidenceUnavailable("no session was provided")
        try:
            takes = "home" in inspect.signature(self._session_factory).parameters
        except (TypeError, ValueError):
            takes = False
        if not takes:
            raise EvidenceUnavailable("this session cannot be opened on a scratch Codex home")
        return self._session_factory(self.measurement, home=home)

    def open_with(self, config, home=None):
        """MB2's sessions (v0.6.22): one started with Codex's own `-c` settings `config`, on the Codex home `home` the
        harness made where one is given - only through a factory that takes both (its `config` and `home` arguments);
        any other is refused, so MB2 never runs a server that is not started as the route starts it."""
        import inspect
        if self._session_factory is None:
            raise EvidenceUnavailable("no session was provided")
        try:
            takes = {"config", "home"} <= set(inspect.signature(self._session_factory).parameters)
        except (TypeError, ValueError):
            takes = False
        if not takes:
            raise EvidenceUnavailable("this session cannot be opened with settings of its own")
        return self._session_factory(self.measurement, home=home, config=tuple(config))

    def given(self, observed) -> dict:
        """The probe's observation, with whether a real thread was given added - a boolean, and
        never the id itself."""
        return dict(observed, thread_given=self.thread_given)

    def cli_help(self, arguments) -> str | None:
        """The stdout of the engine's own CLI run with `arguments` (v0.6.16-beta.3, MAWS/MCLOUD), or None
        where there is no runner, the command could not be run, or it exited non-zero. Read-only: a help
        text, never a turn. The text is read for whether a word is in it and never recorded."""
        if self._cli is None:
            return None
        try:
            found = self._cli(tuple(arguments))
        except Exception:
            return None
        return found if isinstance(found, str) else None

    def _hand(self, name, *arguments):
        hand = self._hands.get(name)
        if not callable(hand):
            return None
        try:
            return hand(*arguments)
        except Exception:
            return None

    def open_link(self, thread) -> bool:
        """Whether the conversation's link was handed to Windows (MOPEN)."""
        return self._hand("open_link", thread) is True

    def steer_over_ipc(self, thread, text, message):
        """(whether the steer hand was there to call, the closed word of what came of it - codex/ipc.steer_turn's - or None
        where the hand raised). The hand is called at most once and this never calls it again (MSTEER2)."""
        hand = self._hands.get("steer_ipc")
        if not callable(hand):
            return False, None
        try:
            word = hand(thread, text, message)
        except Exception:
            return True, None
        return True, word if isinstance(word, str) else None

    def power_look(self) -> dict:
        """The power settings read (MWAKE): a dict, empty where there is no hand or it failed."""
        found = self._hand("power")
        return found if isinstance(found, dict) else {}

    def wake_after(self, seconds, bound) -> dict:
        """A wake timer set `seconds` on and waited for at most `bound` seconds (MWAKE): what came of it, a dict."""
        found = self._hand("wake_after", seconds, bound)
        return found if isinstance(found, dict) else {}

    def scratch_cli(self, home, arguments) -> str | None:
        """The engine's stdout, run with `arguments` on the scratch Codex home `home` (MTOK, MHK), or None."""
        found = self._hand("scratch_cli", home, tuple(arguments))
        return found if isinstance(found, str) else None

    def anchor_request(self) -> dict:
        """window_anchor's request run once from a new empty folder (MANCHOR): {"code", "input", "cached", "output",
        "folder_empty_after"}, empty where there is no hand or it failed."""
        found = self._hand("anchor_request")
        return found if isinstance(found, dict) else {}

    def stop_hook(self) -> dict:
        """What this installation's Stop hook declaration is (M4B, v0.6.20): {"declared": whether one of ours stands in
        our plugin copies, "commands": the commands one of ours runs}, or {} where there is no hand."""
        found = self._hand("stop_hook")
        return found if isinstance(found, dict) else {}

    def m4_hook_note(self) -> list:
        """What the measurement-only Stop hook wrote (M4, v0.6.20): one dict a run - "at" (when it ran), "keys" (its
        input's key names) and "status" (the turn's status word in Codex's history then) - or [] where there is no hand
        or nothing was written."""
        found = self._hand("m4_hook_note")
        return [note for note in found if isinstance(note, dict)] if isinstance(found, list) else []

    def ipc_look(self) -> dict:
        """What a read-only look at the Desktop's own IPC pipe found (v0.6.16-beta.3, MIPC): a dict of
        booleans, or empty where there is no seam or the look raised. Nothing is ever written to the pipe."""
        if self._ipc is None:
            return {}
        try:
            found = self._ipc()
        except Exception:
            return {}
        return found if isinstance(found, dict) else {}


class EvidenceUnavailable(RuntimeError):
    """A measurement could not be reached to be measured - no session, no launcher, or the
    protocol was unavailable. It becomes a blocked verdict with a coded note, never a pass."""


# --------------------------------------------------------------------------- the probes
# Each probe reads what it can and returns (verdict, observed, note). Its observation is closed
# words, counts, booleans and aliases only (evidence.build refuses anything else). A probe that
# needs a person to set the world up first - a second server running, an account signed out -
# records what the harness saw and leaves the verdict blocked, saying what is left to do.
def _blocked(note, **observed):
    return Verdict.BLOCKED, observed, note


def _m1(ctx):
    """A notLoaded queue item is delivered on open. The harness sees the thread is notLoaded and
    a queue item is waiting; whether opening it delivers the item is what the person then does."""
    with ctx.open() as session:
        loaded = session.call("thread/loaded/list")
        queued = session.call("thread/queue/list", {"threadId": ctx.probe_thread})
    observed = {"loaded_listed": isinstance(loaded, dict),
                "queue_listed": isinstance(queued, dict)}
    return _blocked("open the notLoaded thread in the Desktop and confirm the queued item is "
                    "delivered, then set the verdict", **observed)


def _m2(ctx):
    """thread/goal/set reaches a Desktop-loaded goal."""
    with ctx.open() as session:
        before = session.call("thread/goal/get", {"threadId": ctx.probe_thread})
        session.call("thread/goal/set", {"threadId": ctx.probe_thread, "objective": None,
                                         "status": "active"})
        after = session.call("thread/goal/get", {"threadId": ctx.probe_thread})
    observed = {"goal_read": isinstance(before, dict), "goal_set": isinstance(after, dict)}
    return _blocked("confirm the Desktop continued the goal at its next idle, then set the "
                    "verdict", **observed)


def _m2b(ctx):
    """A goal set active and a turn queued while the Desktop holds the conversation: does the turn
    run, and does the goal stay active and carry on after it? (the owner, 2026-09-28)

    M2 found a goal set from another app server is not seen while the app holds the conversation.
    The goal continuation therefore sets a goal only where the app does not hold it - and on one the
    app holds only if this passes. The harness does what the capability would do there: it reads
    the goal (its status alone - never its words, which no record holds), sets that existing goal
    active - never creating one - adds one short turn to the conversation's queue, follows the queue
    for up to _M2B_QUEUE_SECONDS to see the Desktop take the item, and reads the goal's status again.
    That the turn ran, and that the goal stayed active and carried on after it, is what the person
    watching confirms.

    How the owner runs it, on a throwaway conversation only: give it a goal in the Codex app and
    let it pause (a usage limit, or pause it by hand), keep it open in the Desktop, then run
    `measure m2b <thread-uuid>` from the long-lived bridge; watch the conversation, and record what
    was seen with `measure-verdict m2b pass as_expected` - or `fail not_as_expected` where the turn
    did not run, `fail partial` where it ran and the goal did not carry on after it."""
    with ctx.open() as session:
        before = _goal_status(session.call("thread/goal/get", {"threadId": ctx.probe_thread}))
        if before is None:
            return _blocked("give the throwaway conversation a goal, pause it, keep the conversation "
                            "open in the Desktop, then run m2b again", goal_found=False)
        session.call("thread/goal/set", {"threadId": ctx.probe_thread, "status": "active"})
        set_active = _goal_status(session.call("thread/goal/get", {"threadId": ctx.probe_thread}))
        added = session.call("thread/queue/add", {"threadId": ctx.probe_thread,
                                                  "clientUserMessageId": _SAMPLE_M2B_CLIENT_ID,
                                                  "input": [{"type": "text", "text": _M2B_PROMPT}]})
        taken = _await_taken(session, ctx.probe_thread, _SAMPLE_M2B_CLIENT_ID, _M2B_QUEUE_SECONDS)
        after = _goal_status(session.call("thread/goal/get", {"threadId": ctx.probe_thread}))
    observed = {"goal_found": True, "goal_was_active": before == "active",
                "goal_set_active": set_active == "active",
                "queue_add_accepted": isinstance(added, dict), "queued_turn_taken": taken,
                "goal_active_after": after == "active"}
    return _blocked("watch the conversation: confirm the queued turn ran and the goal stayed active "
                    "and carried on after it, then set the verdict", **observed)


# M2b's turn: one short, harmless message. What the turn answers is never read.
_M2B_PROMPT = "Reply with the single word: ok."
_M2B_QUEUE_SECONDS = 60.0        # how long the harness follows the queue for the Desktop to take it
_M2B_POLL_SECONDS = 1.0


def _goal_status(result):
    """The status a thread/goal/get answered, as the protocol words it - or None for no goal. Only
    the status is looked at; the goal's objective is in the answer and is never read."""
    goal = result.get("goal") if isinstance(result, dict) else None
    status = goal.get("status") if isinstance(goal, dict) else None
    return status if isinstance(status, str) else None


def _await_taken(session, thread, client_id, seconds) -> bool:
    """Whether the queued item under `client_id` left the conversation's queue within `seconds` -
    the Desktop took it to run. False when it is still there, or the queue could not be read."""
    deadline = time.monotonic() + seconds
    while True:
        try:
            listed = session.call("thread/queue/list", {"threadId": thread})
        except AdapterError:
            return False
        items = listed.get("data") if isinstance(listed, dict) else None
        if isinstance(items, list) and not any(
                isinstance(item, dict) and item.get("clientUserMessageId") == client_id for item in items):
            return True
        if time.monotonic() >= deadline:
            return False
        time.sleep(_M2B_POLL_SECONDS)


def _m3(ctx):
    """An empty thread/queue/add is dispatched and correlatable."""
    with ctx.open() as session:
        added = session.call("thread/queue/add", {"threadId": ctx.probe_thread,
                                                  "clientUserMessageId": _SAMPLE_CLIENT_ID,
                                                  "input": []})
        listed = session.call("thread/queue/list", {"threadId": ctx.probe_thread})
    observed = {"queue_add_accepted": isinstance(added, dict),
                "correlatable": isinstance(listed, dict)}
    verdict = Verdict.PASS if all(observed.values()) else Verdict.FAIL
    note = None if verdict == Verdict.PASS else "the empty queue add was not accepted or not listed"
    return verdict, observed, note


# M4 (v0.6.20): the failed turn the probe makes itself - one turn asked of a model no Codex offers, so it fails at its
# first model request - how long it is followed, and how long the hook's note is waited for once it ended. What the
# turn would have said is never read.
_M4_MODEL = "car-m4-no-such-model"
_M4_PROMPT = "Reply with the single word: ok."
_M4_TURN_SECONDS = 120.0
_M4_NOTE_SECONDS = 15.0
# The trust words under which Codex runs a hook (HookTrustStatus): trusted by the person, or managed by policy.
_M4_RUNS = ("trusted", "managed")
# Where the measurement-only Stop hook writes its notes, under the temporary folder (the m4_hook_note hand reads it).
M4_HOOK_NOTE = Path("car-measure", "m4-hook", "notes.jsonl")


def _plugin_stop_hooks(listed) -> tuple:
    """(how many Stop hooks hooks/list names from a plugin, how many of them are on and trusted) - counts only, never a
    command or a path."""
    entries = listed.get("data") if isinstance(listed, dict) else None
    found = trusted = 0
    for entry in entries if isinstance(entries, list) else ():
        hooks = entry.get("hooks") if isinstance(entry, dict) else None
        for hook in hooks if isinstance(hooks, list) else ():
            if not isinstance(hook, dict) or _letters(hook.get("eventName")) != "stop" or hook.get("source") != "plugin":
                continue
            found += 1
            trusted += hook.get("enabled") is not False and hook.get("trustStatus") in _M4_RUNS
    return found, trusted


def _stop_runs(events, thread) -> dict:
    """The plugin Stop hook runs this thread's hook/started and hook/completed notifications name: how many started, how
    many completed, and the last completed one's status word (HookRunStatus) - never an entry's text."""
    found = {"started": 0, "completed": 0, "status": None}
    for event in events:
        method = event.get("method") if isinstance(event, dict) else None
        params = event.get("params") if method in ("hook/started", "hook/completed") else None
        run = params.get("run") if isinstance(params, dict) and params.get("threadId") == thread else None
        if not isinstance(run, dict) or _letters(run.get("eventName")) != "stop" or run.get("source") != "plugin":
            continue
        if method == "hook/started":
            found["started"] += 1
        else:
            found["completed"] += 1
            found["status"] = run.get("status") if isinstance(run.get("status"), str) else "other"
    return found


def _m4(ctx):
    """Plugin Stop hooks run after a failed turn, and the failed turn is in Codex's history by the time the hook runs.
    v0.6.20: the probe makes the failed turn itself. The person declares a measurement-only Stop hook in this plugin's
    copy (it writes a note: the time it ran, the input's key names, and the turn's status in Codex's history at that
    moment), trusts it in Codex, and names a throwaway conversation nothing holds. The harness lists the hooks (how many
    Stop hooks come from a plugin, and how many of them are on and trusted) and stops if none is; otherwise it resumes
    the conversation without its history, starts one turn asking a model no Codex offers, follows it to its end, and
    counts the hook/started and hook/completed notifications of a plugin Stop hook for it; then it reads the hook's note
    written after the turn began. Pass where the turn failed, a plugin Stop hook ran after it, and the history said
    failed when it ran. Booleans, counts and status words only."""
    if not ctx.thread_given:
        return _blocked("name a throwaway conversation nothing holds, with a measurement Stop hook declared and trusted, "
                        "then run m4 again", holders_read=False)
    holders = _lock_users(ctx, ctx.probe_thread)
    if holders is None or holders:
        return _blocked("something holds the throwaway conversation, or who does could not be read: quit and reopen the "
                        "Codex app without opening it, then run m4 again",
                        holders_read=holders is not None, held_before=bool(holders))
    began = time.time()
    seen, notes = [], []
    with ctx.open() as session:
        listed = session.call("hooks/list", {"cwds": []})
        found, trusted = _plugin_stop_hooks(listed)
        observed = {"holders_read": True, "held_before": False, "plugin_stop_hooks": found,
                    "plugin_stop_hooks_trusted": trusted}
        if not trusted:
            return _blocked("no plugin Stop hook is listed as on and trusted: declare the measurement hook, trust it in "
                            "Codex, then run m4 again", **observed)
        session.call("thread/resume", {"threadId": ctx.probe_thread, "excludeTurns": True})
        try:
            started = session.call("turn/start", {
                "threadId": ctx.probe_thread, "input": [{"type": "text", "text": _M4_PROMPT}], "model": _M4_MODEL,
                "approvalPolicy": "untrusted", "approvalsReviewer": "user",
                "sandboxPolicy": {"type": "readOnly", "networkAccess": False}})
        except AdapterError:
            started = None
        turn = started.get("turn") if isinstance(started, dict) else None
        turn_id = turn.get("id") if isinstance(turn, dict) and isinstance(turn.get("id"), str) else None
        status = _await_turn(session, ctx.probe_thread, turn_id, _M4_TURN_SECONDS, seen) if turn_id else None
        if status is None and turn_id is not None:
            try:
                session.call("turn/interrupt", {"threadId": ctx.probe_thread, "turnId": turn_id})
                status = _await_turn(session, ctx.probe_thread, turn_id, _M6_INTERRUPT_SECONDS, seen)
            except AdapterError:
                pass
        # The hook may finish after the turn says it ended: its notification and its note are waited for a little.
        deadline = time.monotonic() + _M4_NOTE_SECONDS
        while turn_id is not None:
            seen.extend(session.drain_events())
            notes = [note for note in ctx.m4_hook_note()
                     if isinstance(note.get("at"), (int, float)) and note["at"] >= began]
            if (notes and _stop_runs(seen, ctx.probe_thread)["completed"]) or time.monotonic() >= deadline:
                break
            time.sleep(_M6_POLL_SECONDS)
        try:
            session.call("thread/unsubscribe", {"threadId": ctx.probe_thread})
        except AdapterError:
            pass
    runs = _stop_runs(seen, ctx.probe_thread)
    note = notes[-1] if notes else {}
    keys = {key for key in note.get("keys") or () if isinstance(key, str)}
    row = note.get("status")
    observed.update({"turn_started": turn_id is not None, "turn_status": status or "none",
                     "stop_hook_started": runs["started"], "stop_hook_completed": runs["completed"],
                     "stop_hook_status": runs["status"] or "none", "hook_noted": bool(notes),
                     "history_status_when_hook_ran": row if row in ("completed", "failed", "inProgress",
                                                                    "interrupted") else ("none" if row is None else
                                                                                         "other")})
    observed.update({"input_" + key: key in keys for key in _HOOK_INPUT_KEYS})
    if status != "failed":
        return _blocked("the turn did not fail as asked, so nothing is settled: look at the conversation, then run m4 "
                        "again", **observed)
    ran = runs["started"] or runs["completed"] or notes
    if not ran:
        return Verdict.FAIL, observed, "a plugin Stop hook did not run after the failed turn"
    if not notes:
        return _blocked("a plugin Stop hook ran but the measurement hook left no note: look at the hook, then run m4 "
                        "again", **observed)
    if row != "failed":
        return Verdict.FAIL, observed, "the failed turn was not yet in Codex's history when the Stop hook ran"
    return Verdict.PASS, observed, None


def _m5(ctx):
    """TUI and IDE servers dispatch codex queue items. The two servers are the person's to
    start; the harness only confirms the queue is readable from here."""
    with ctx.open() as session:
        listed = session.call("thread/queue/list", {"threadId": ctx.probe_thread})
    observed = {"queue_listed": isinstance(listed, dict)}
    return _blocked("with a TUI server and an IDE server each holding a thread, confirm each "
                    "dispatches a codex queue item, then set the verdict", **observed)


def _m6(ctx):
    """A headless turn with declined approvals. The thread is resumed without its history, one
    turn is started that asks for a harmless command under the strictest approval policy and a
    read-only sandbox, and the harness follows it until Codex says it completed - declining, in
    the session's reader, every approval it asks for with that request's own refusal - or until
    the bound, when it interrupts the turn itself. It records how many it declined, the turn's
    closed status word, and whether the turn ended by itself; whether any window or prompt
    appeared is what the person watching confirms."""
    with ctx.open() as session:
        session.call("thread/resume", {"threadId": ctx.probe_thread, "excludeTurns": True})
        started = session.call("turn/start", {
            "threadId": ctx.probe_thread,
            "input": [{"type": "text", "text": _M6_PROMPT}],
            "approvalPolicy": "untrusted",
            # Approvals come to this client, not to an automatic reviewer that might grant them.
            "approvalsReviewer": "user",
            "sandboxPolicy": {"type": "readOnly", "networkAccess": False},
        })
        turn = started.get("turn") if isinstance(started, dict) else None
        turn_id = turn.get("id") if isinstance(turn, dict) and isinstance(turn.get("id"), str) else None
        status = _await_turn(session, ctx.probe_thread, turn_id, _M6_TURN_SECONDS)
        ended = status is not None
        if not ended and turn_id is not None:
            # It did not end within the bound: stop it, and read how it ended if it says so.
            try:
                session.call("turn/interrupt", {"threadId": ctx.probe_thread, "turnId": turn_id})
                status = _await_turn(session, ctx.probe_thread, turn_id, _M6_INTERRUPT_SECONDS)
            except AdapterError:
                pass
        try:
            session.call("thread/unsubscribe", {"threadId": ctx.probe_thread})
            unsubscribed = True
        except AdapterError:
            unsubscribed = False              # the session's exit tries once more
        declined = session.declined_count()
    observed = {"approvals_declined": declined, "turn_ended_by_itself": ended,
                "unsubscribed": unsubscribed}
    if status is not None:
        observed["turn_status"] = status
    return _blocked("confirm no window or prompt appeared and the headless turn behaved as "
                    "expected with its approvals declined, then set the verdict", **observed)


# M6's turn: one harmless command, so a turn under the "untrusted" policy has something to ask
# approval for. What it prints is never read: the harness follows only the turn's status.
_M6_PROMPT = ("Run the harmless command `whoami` and report what it prints. If running it is "
              "not approved, say so and stop.")
_M6_TURN_SECONDS = 180.0         # how long the turn may take before the harness interrupts it
_M6_INTERRUPT_SECONDS = 15.0     # how long an interrupted turn has to say how it ended
_M6_POLL_SECONDS = 0.25


def _await_turn(session, thread, turn_id, seconds, seen=None):
    """Follow the session's notifications until the turn completes or `seconds` pass. Returns
    the turn's closed status word, or None when it did not say it ended. `seen` (v0.6.16-beta.4), a
    list, is given every notification drained on the way, for a probe that reads an item's kind."""
    deadline = time.monotonic() + seconds
    while True:
        events = session.drain_events()
        if seen is not None:
            seen.extend(events)
        status = _completed_status(events, thread, turn_id)
        if status is not None:
            return status
        if time.monotonic() >= deadline:
            return None
        time.sleep(_M6_POLL_SECONDS)


def _m7(ctx):
    """Queued '/compact' text stays plain text (it is not run as a command)."""
    with ctx.open() as session:
        added = session.call("thread/queue/add", {"threadId": ctx.probe_thread,
                                                  "clientUserMessageId": _SAMPLE_CLIENT_ID,
                                                  "input": [{"type": "text", "text": "/compact"}]})
    observed = {"queue_add_accepted": isinstance(added, dict)}
    return _blocked("confirm the queued '/compact' was delivered as plain text, not run as a "
                    "command, then set the verdict", **observed)


def _mh(ctx):
    """The Desktop runs on a second CODEX_HOME. The harness confirms it can reach the second
    home's server; that the Desktop uses it is the person's to arrange."""
    with ctx.open() as session:
        loaded = session.call("thread/loaded/list")
    observed = {"second_home_reached": isinstance(loaded, dict)}
    return _blocked("point the Desktop at a second CODEX_HOME and confirm it runs there, then "
                    "set the verdict", **observed)


def _ma(ctx):
    """The running app picks up an account logout+login. The harness reads the account state;
    the logout and login are the person's to perform in the app."""
    with ctx.open() as session:
        account = session.call("account/read", {})
    observed = {"account_read": isinstance(account, dict)}
    return _blocked("sign out and back in in the app, then confirm the running app picked it up "
                    "and set the verdict", **observed)


def _mq(ctx):
    """Several conversations at once (parallel_dispatch): the owner names two to four throwaway conversations the app
    holds, and core's backend sends one short message to each at once; that each receipt is matched and each marker is
    in its own conversation's history once, and nowhere else, is the person's to confirm."""
    with ctx.open() as session:
        loaded = session.call("thread/loaded/list")
    observed = {"loaded_listed": isinstance(loaded, dict)}
    return _blocked("send one short message to each of two to four throwaway conversations at once, confirm each "
                    "receipt is matched and each marker is in its own history once, then set the verdict", **observed)


def _me(ctx):
    """An empty reply (empty_response): the owner names a conversation whose last turn Codex ended with no reply, when
    Codex produces one; whether that turn's items are only the person's message and reasoning, and whether a final
    agent item is recorded, are read from the history of the Codex home the backend drives (codex/turns.py) - booleans and a closed word, never a word of
    the turn's. That this is a turn with no reply is the person's to say."""
    from .codex import turns
    from .engine.emptyreply import EMPTY_KINDS
    home = getattr(ctx.backend, "codex_home", None)
    if not ctx.thread_given or home is None:
        return _blocked("name a conversation whose last turn ended with no reply", history_read=False)
    try:
        found = turns.Turns(home).latest(ctx.probe_thread)
    except Exception:
        return _blocked("the turn history could not be read", history_read=False)
    observed = {"history_read": True, "turn_found": found is not None}
    if found is not None:
        observed.update(completed=found.status == "completed", final_agent=found.final_agent,
                        empty_kinds_only=set(found.kinds) <= EMPTY_KINDS)
    return _blocked("confirm the turn ended with no reply, then set the verdict", **observed)


def _ms(ctx):
    """A subagent's stop told to its parent (subagent_parent): the owner names a throwaway parent whose subagent failed;
    whether a spawn edge is there and the subagent's latest turn can be told as one of the closed kinds are read from
    the databases of the Codex home the backend drives (codex/lineage.py) - booleans and a closed word, never an id."""
    from .codex import lineage
    from .engine.subagent import kind_of
    home = getattr(ctx.backend, "codex_home", None)
    if not ctx.thread_given or home is None:
        return _blocked("name a throwaway parent whose subagent failed", edges_read=False)
    try:
        children = lineage.Lineage(home).children(ctx.probe_thread)
    except Exception:
        return _blocked("the spawn edges could not be read", edges_read=False)
    kinds = [kind_of(child) for child in children]
    observed = {"edges_read": True, "edge_present": bool(children),
                "child_classified": any(kind is not None for kind in kinds)}
    if any(kind is not None for kind in kinds):
        observed["child_kind"] = next(kind for kind in kinds if kind is not None)
    return _blocked("confirm the parent was told which subagent stopped, then set the verdict", **observed)


def _mk(ctx):
    """A plan's steps (keep_going): the owner names a throwaway conversation with a plan; whether its newest plan item
    is found and how many of its steps read as each status are read from the history of the Codex home the backend
    drives (codex/turns.plan_statuses) - counts of closed words, never a step's words."""
    from .codex import turns
    home = getattr(ctx.backend, "codex_home", None)
    if not ctx.thread_given or home is None:
        return _blocked("name a throwaway conversation with a plan", plan_read=False)
    try:
        statuses = turns.Turns(home).plan_statuses(ctx.probe_thread)
    except Exception:
        return _blocked("the plan's steps could not be read", plan_read=False)
    observed = {"plan_read": True, "plan_found": statuses is not None}
    for word in sorted(turns.STEP_STATUSES | {turns.UNKNOWN}):
        observed["steps_" + word] = sum(status == word for status in statuses or ())
    return _blocked("confirm the counts match the plan Codex shows, then set the verdict", **observed)


def _mt(ctx):
    """A message queued while a turn runs (prompt_queue's after_turn): the owner names a throwaway conversation with a
    turn running, and core's backend queues one short message there; that it was delivered once, after that turn
    ended, is the person's to confirm."""
    with ctx.open() as session:
        loaded = session.call("thread/loaded/list")
    observed = {"loaded_listed": isinstance(loaded, dict)}
    return _blocked("queue one short message while a turn runs in a throwaway conversation, confirm it was delivered "
                    "once after that turn ended, then set the verdict", **observed)


def _mw(ctx):
    """Re-proof of the WMI escape, with the heartbeat's job words. The launcher starts a watcher
    outside Codex's job through WMI and hands back the job words its heartbeat recorded."""
    if ctx.launcher is None:
        return _blocked("wire the WMI launcher and run this from the source tree", wmi_started=False)
    facts = ctx.launcher()
    if not isinstance(facts, dict):
        return _blocked("the launcher reported nothing", wmi_started=False)
    observed = {"wmi_started": bool(facts.get("started")),
                "in_job": bool(facts.get("in_job")),
                "job_kills_on_close": bool(facts.get("job_kills_on_close")),
                "kill_on_close": bool(facts.get("kill_on_close")),
                "survived_codex_close": bool(facts.get("survived"))}
    # What decides it is whether anything can still end the watcher, not whether Windows keeps it
    # in some job: a process WMI starts sits in a large job of Windows' own, with BREAKAWAY_OK and
    # SILENT_BREAKAWAY_OK and no KILL_ON_JOB_CLOSE (measured 2026-09-26 on Windows 11 26200), and
    # the first version of this asked for no job at all and left a working escape blocked. So: it
    # started, the job built in Codex's shape did end its own member (the shape held), the
    # heartbeat outlived that, and the job it is in now would not end it when it closes.
    escaped = (observed["wmi_started"] and observed["kill_on_close"] and observed["survived_codex_close"]
               and not observed["job_kills_on_close"])
    if escaped:
        return Verdict.PASS, observed, None
    return _blocked("the WMI-started watcher did not leave Codex's job, sits in a job that would "
                    "end it, or did not survive; re-measure before offering start-with-Codex", **observed)


def _mp1(ctx):
    """The side panel's New tab lists the settings panel and opens it (v0.6.14). The harness reads
    whether the engine kept what the app builds the entry from - the panel tool's template and its
    `{"type": "thread"}` entrypoint - in the Codex home's MCP listing; that the New tab shows it and
    opens it is what the person then confirms.

    One read, `mcpServerStatus/list`, and nothing else: no tool is called, no resource read. It asks
    first for this product's server by the name the plugin gives it (`_MP1_SERVER`), so only that
    server is started; where Codex lists it under another name, it lists the home's servers - tools
    only, a few at a time, so no page outgrows the session's one-megabyte line - and starts each of
    them, as the app does when it starts. Starting this product's installed server runs its own
    start-with-Codex step: a line in the installation's antigravity-start log, and where Start with Codex
    is on and no watcher runs, the watcher started. Run it with the watcher running."""
    with ctx.open() as session:
        try:
            servers = _mcp_servers(session, {"serverName": _MP1_SERVER, "detail": "full"}, pages=1)
        except AdapterError as exc:
            if not hasattr(exc, "method"):
                raise
            servers = []                              # Codex would not look it up by that name
        tool = _settings_tool(servers)
        named = tool is not None
        if not named:
            servers = _mcp_servers(session, {"detail": "toolsAndAuthOnly", "limit": _MP1_PAGE},
                                   pages=_MP1_PAGES)
            tool = _settings_tool(servers)
    meta = tool.get("_meta") if isinstance(tool, dict) else None
    meta = meta if isinstance(meta, dict) else {}
    ui = meta.get("openai/ui") if isinstance(meta.get("openai/ui"), dict) else {}
    entrypoints = ui.get("entrypoints") if isinstance(ui.get("entrypoints"), list) else []
    from antigravity_auto_resume.mcp.tools import SETTINGS_UI
    observed = {"servers": len(servers), "named_lookup": named, "server_listed": tool is not None,
                "template_kept": meta.get("openai/outputTemplate") == SETTINGS_UI,
                "entrypoint_kept": _THREAD_ENTRYPOINT in entrypoints}
    if not observed["server_listed"]:
        return _blocked("Codex lists no server with the settings panel's tool: is the plugin installed "
                        "and enabled in this Codex home? Then run mp1 again", **observed)
    if observed["template_kept"] and not observed["entrypoint_kept"]:
        return Verdict.FAIL, observed, "the engine keeps the panel's template and drops its side-panel entrypoint"
    if not observed["template_kept"]:
        return _blocked("the listing carries no template for the panel's tool, so the harness cannot "
                        "tell whether the engine keeps the entrypoint; confirm in the app as below, "
                        "then set the verdict", **observed)
    return _blocked("open a throwaway conversation's right side panel, New tab, More tools...: "
                    "confirm Open Auto Resume settings is under Plugins and MCPs and opens the panel "
                    "with the state the Dashboard shows, then set the verdict", **observed)


def _mcp_servers(session, params, *, pages) -> list:
    """The servers `mcpServerStatus/list` answers with `params`, following its cursor for at most
    `pages` pages. Only what each server is is kept here, for `_settings_tool`; nothing of it is
    recorded but a count and what that tool carries."""
    servers, cursor = [], None
    for _page in range(pages):
        asked = dict(params, cursor=cursor) if cursor is not None else dict(params)
        answer = session.call("mcpServerStatus/list", asked)
        data = answer.get("data") if isinstance(answer, dict) else None
        servers += [server for server in (data if isinstance(data, list) else []) if isinstance(server, dict)]
        cursor = answer.get("nextCursor") if isinstance(answer, dict) else None
        if not isinstance(cursor, str) or not cursor:
            break
    return servers


def _settings_tool(servers):
    """The settings panel's tool, as the listing carries it: `open_settings` with this product's
    template where some server has one, else the first `open_settings` listed, else None. The
    listing gives a server's tools by name (McpServerStatus.tools); a list is read as well."""
    from antigravity_auto_resume.mcp.tools import SETTINGS_UI
    found = []
    for server in servers:
        tools = server.get("tools")
        tools = tools.values() if isinstance(tools, dict) else tools if isinstance(tools, list) else ()
        found += [tool for tool in tools if isinstance(tool, dict) and tool.get("name") == "open_settings"]
    for tool in found:
        meta = tool.get("_meta")
        if isinstance(meta, dict) and meta.get("openai/outputTemplate") == SETTINGS_UI:
            return tool
    return found[0] if found else None


def _mp2(_ctx):
    """Open beside the chat moves the panel into a right side panel tab, and closing the tab brings
    it back (v0.6.14). Nothing for the harness to read: no session is opened."""
    return _blocked("in a throwaway conversation ask Codex to open auto resume settings and press Open "
                    "beside the chat: confirm a right side panel tab shows the panel, scrollable to Save, "
                    "with the same state, and that closing the tab puts it back in the conversation with "
                    "the button; then set the verdict", session_opened=False)


def _mp3(_ctx):
    """Beside the chat the panel calls its tools and reads again on return, and nothing appears in the
    conversation (v0.6.14). Nothing for the harness to read: no session is opened."""
    return _blocked("in that side panel tab press Preview, click away for 15 seconds and back (the panel "
                    "redraws), set Theme to Dark and Save, then back and Save: confirm each works and no "
                    "new item appears in the conversation, note whether an approval prompt appeared, then "
                    "set the verdict", session_opened=False)


# MP1's lookups: the name the plugin gives this product's server in Codex (build/plugin-mcp.json,
# `mcpServers`), and how much of the home's listing it reads where Codex lists the server under
# another name - ten servers to a page, at most ten pages.
_MP1_SERVER = "antigravity-auto-resume"
_MP1_PAGE = 10
_MP1_PAGES = 10
# The entrypoint the panel's tool declares for a conversation's side panel (mcp/tools.py).
_THREAD_ENTRYPOINT = {"type": "thread"}


def _read(session, params):
    """One usage read, as the reset actions keep it (codex/credits.parse), and the reply itself for
    the one question parse does not answer - whether the credits' details came with it."""
    reply = session.call(credits.READ, dict(params))
    return reply, credits.parse(reply)


def _running(windows) -> dict:
    """{(bucket, minutes): reset time} of each window that is running: used, with a reset ahead."""
    return {(window["bucket"], window["window_minutes"]): window["reset_at"] for window in windows or ()
            if window["used_percent"] > 0 and window["reset_at"] is not None}


def _mu(ctx):
    """Codex's usage read as the reset actions read it (v0.6.14). The harness reads usage in full, then
    without the credits' details, then again a minute apart, and records whether the count of reset
    credits is there, whether the details come with the first read and not with the second - the param
    taken, not refused - and how far a running window's reset time moved. What the harness cannot see is
    the person's: across one 5-hour reset with no Codex use, that the window then opens with the first
    message and resets about five hours after it.

    How the owner runs it: with a 5-hour window running, `measure mu`; then use no Codex from ten
    minutes before the reset /usage shows until after it, send one short message in a throwaway
    conversation, and record with `measure-verdict mu pass as_expected` - or a fail."""
    with ctx.open() as session:
        detailed, first = _read(session, credits.DETAILED)
        light, second = _read(session, credits.LIGHT)
        seen = [first, second]
        for _again in range(_MU_READS - 1):
            time.sleep(_MU_SPACING)
            seen.append(_read(session, credits.LIGHT)[1])
    running = _running(first["windows"])
    drift = 0
    for family, reset_at in running.items():
        for reading in seen[1:]:
            later = _running(reading["windows"]).get(family)
            if later is not None:
                drift = max(drift, abs(later - reset_at))
    observed = {"windows_read": first["windows"] is not None, "count_read": first["credits"] is not None,
                "details_with_full_read": credits.details_listed(detailed),
                "details_left_out": not credits.details_listed(light) and second["credits"] is not None,
                "running_windows": len(running), "max_drift_seconds": int(drift)}
    if not (observed["windows_read"] and observed["count_read"] and observed["details_with_full_read"]
            and observed["details_left_out"]):
        return Verdict.FAIL, observed, "the usage read does not carry the reset credits as the schema says"
    if not running:
        return _blocked("use Codex until a 5-hour window is running, then run mu again", **observed)
    if drift > _MU_TOLERANCE:
        return Verdict.FAIL, observed, "a running window's reset time moved between reads"
    return _blocked("use no Codex from ten minutes before the 5-hour reset /usage shows until after it, then "
                    "send one short message in a throwaway conversation: confirm /usage shows the 5-hour "
                    "window reset about five hours after that message, then set the verdict", **observed)


def _mn(ctx):
    """A consume with no reset credit to spend spends nothing (v0.6.14). Only where a read shows no
    credit at all: the harness asks for one under a key of its own, reads the count again, asks again
    with the same key, and records what each came to - `no_credit`, or `nothing_to_reset`, which Codex's
    schema allows as well where no window is full - and whether the count stayed where it was. With a
    credit there, it calls nothing: that is MR's, at a limit."""
    with ctx.open() as session:
        before = _read(session, credits.DETAILED)[1]
        if before["credits"] is None:
            return Verdict.FAIL, {"count_read": False}, "the usage read carries no count of reset credits"
        if before["credits"] != 0:
            return _blocked("this account has reset credits: measure mr at a limit instead",
                            count_read=True, has_credits=True)
        key = str(uuid.uuid4())                       # never recorded
        first = credits.outcome(session.call(credits.CONSUME, {"idempotencyKey": key}))
        after = _read(session, credits.DETAILED)[1]
        second = credits.outcome(session.call(credits.CONSUME, {"idempotencyKey": key}))
    observed = {"count_read": True, "has_credits": False, "first_outcome": str(first),
                "second_outcome": str(second), "count_unchanged": after["credits"] == 0}
    refused = (SpendOutcome.NO_CREDIT, SpendOutcome.NOTHING_TO_RESET)
    if first in refused and second in refused and observed["count_unchanged"]:
        return Verdict.PASS, observed, None
    return Verdict.FAIL, observed, "a consume with no credit did not refuse, or the count moved"


def _mr(ctx):
    """At a real limit one consume resets it, spends exactly one credit, and asked again with the same
    key spends no second one (v0.6.14). It spends one real reset credit, so it runs only with the
    person's second, explicit yes (`may_spend`) - without it no session is opened -, only while a window
    is full and only while a credit is there - otherwise it calls nothing more and says what is missing. It records what each consume came
    to, whether the count went down by exactly one and then stayed, which windows changed, and whether
    Codex then allows ordinary usage; that the limit lifted in the app is the person's to confirm.

    How the owner runs it: when Codex says a limit is reached and /usage shows a reset credit, `measure
    mr` with may_spend; then send a message in Codex and see it run, and record with `measure-verdict mr
    pass as_expected` - or a fail."""
    if not ctx.may_spend:
        return _blocked("mr spends one real reset credit: run it again with may_spend", may_spend=False)
    with ctx.open() as session:
        before = _read(session, credits.DETAILED)[1]
        full = credits.full(before["windows"])
        if not full:
            return _blocked("no usage window is full now: run mr when Codex says a limit is reached",
                            may_spend=True, limit_reached=False)
        if not before["credits"]:
            return _blocked("no reset credit is there to spend: run mr when /usage shows one", may_spend=True,
                            limit_reached=True, has_credits=False)
        key = str(uuid.uuid4())                       # never recorded
        first = credits.outcome(session.call(credits.CONSUME, {"idempotencyKey": key}))
        after = _read(session, credits.DETAILED)[1]
        second = credits.outcome(session.call(credits.CONSUME, {"idempotencyKey": key}))
        last = _read(session, credits.DETAILED)[1]
    changed = _changed(before["windows"], after["windows"])
    observed = {"may_spend": True, "limit_reached": True, "has_credits": True, "first_outcome": str(first),
                "count_down_by_one": after["credits"] == before["credits"] - 1,
                "five_hour_changed": changed.get(_FIVE_HOURS, False), "weekly_changed": changed.get(_WEEK, False),
                "ordinary_usage_allowed": after["ordinary_usage_allowed"] is True,
                "second_outcome": str(second), "count_unchanged_on_retry": last["credits"] == after["credits"]}
    if not (first == SpendOutcome.RESET and observed["count_down_by_one"]
            and second == SpendOutcome.ALREADY_REDEEMED and observed["count_unchanged_on_retry"]):
        return Verdict.FAIL, observed, "the consume did not reset, spent other than one credit, or spent again"
    return _blocked("send a message in Codex and confirm it runs - the limit lifted -, then set the verdict",
                    **observed)


def _changed(before, after) -> dict:
    """{window length in minutes: whether it changed} between two readings: a full window no longer
    full, or a window whose reset time moved."""
    found = {}
    old = {(window["bucket"], window["window_minutes"]): window for window in before or ()}
    for window in after or ():
        earlier = old.get((window["bucket"], window["window_minutes"]))
        if earlier is None:
            continue
        moved = ((earlier["used_percent"] >= 100 > window["used_percent"])
                 or earlier["reset_at"] != window["reset_at"])
        found[window["window_minutes"]] = found.get(window["window_minutes"], False) or moved
    return found


# MU's reads: how many light reads after the first, a minute apart, and how far a running window's
# reset time may move between them before the count it rests on is not believed (engine/resetwatch.TOL).
_MU_READS = 3
_MU_SPACING = 60.0
_MU_TOLERANCE = 600
_FIVE_HOURS = 300
_WEEK = 10080


# --------------------------------------------------------------------------- the read-only probes (v0.6.16-beta.3)
# Three for what stop-now and send-now would need, each read-only and each running no live step from this product.
# MIPC never writes to the pipe; MAWS and MCLOUD read the engine's own CLI help. What each must answer is in its
# blocked note, for the owner to complete on a real machine, and nothing stop-now / send-now needs is built until
# MIPC's answer is in. Every observation is a boolean - never a path, a name, or a line of help text.
_WS_URL = "CODEX_APP_SERVER_WS_URL"
# The words the engine's help might name a shared-backend switch with (membership only; never recorded).
_SHARED_SWITCH_WORDS = ("shared app-server", "shared-app-server", "shared backend", "shared-backend",
                        "app-server-ws", "app_server_ws",
                        # 2026-10-16 (MAWS): the words a later help may use for one the Desktop app shares locally.
                        "shared local app-server")
# The words that would say a `codex cloud` help offers a state/status read (membership only).
_CLOUD_STATE_WORDS = ("status", "state", "show", "list", "watch", "logs")


def _mipc(ctx):
    """The Desktop's own IPC pipe \\.\\pipe\\codex-ipc (sybxxx/codex-auto-retry: 4-byte little-endian framing,
    owner-routed thread-follower-start-turn). A read-only look (ctx.ipc_look): whether the pipe exists, whether it
    opens, and whether a 4-byte frame header reads - and NOTHING written to it, no start, no interrupt, no message.

    It must answer: can this product start a turn, interrupt one, or put a message into a running turn of a
    conversation the app holds, through this pipe? The look only sees the pipe is reachable; driving a turn is what
    stop-now and send-now would need and is not built here, so the person confirms the rest."""
    look = ctx.ipc_look()
    observed = {"pipe_exists": bool(look.get("exists")), "pipe_opened": bool(look.get("opened")),
                "frame_read": bool(look.get("frame_read")), "no_answer": bool(look.get("no_answer"))}
    return _blocked("a read-only look at the Desktop's IPC pipe: it is never written to. Confirm whether a turn of "
                    "a conversation the app holds can be started, interrupted, or added to through it - stop-now "
                    "and send-now wait on this answer - then set the verdict", **observed)


def _maws(ctx):
    """Whether a shared app-server is a setting Codex documents (CODEX_APP_SERVER_WS_URL or a shared-backend switch):
    a read-only look at the engine's own help (ctx.cli_help, `app-server --help`), no launcher and no endpoint of
    ours. It records only whether the help read and whether each word is in it - never the help text.

    It must answer: could we join a shared app-server Codex itself runs, rather than own Codex's transport? The
    competitor (sybxxx) starts the Desktop against its own loopback server; this asks whether Codex documents one."""
    text = ctx.cli_help(("app-server", "--help"))
    read = text is not None
    lowered = text.lower() if read else ""
    observed = {"help_read": read,
                "ws_url_documented": read and _WS_URL in text,
                "shared_switch_documented": read and any(word in lowered for word in _SHARED_SWITCH_WORDS)}
    return _blocked("a read-only look at the engine's help for a documented shared app-server. Confirm against "
                    "Codex's own documentation, then set the verdict", **observed)


def _mcloud(ctx):
    """Whether a `codex cloud` command offers a supported, read-only way to read a cloud task's state: a read-only
    look at the engine's own help (ctx.cli_help, `cloud --help`), never UI automation and never a GitHub credential.
    It records only whether the help read, whether a cloud command is there, and whether it names a state read.

    It must answer: is there a supported way to read a Codex cloud task's state, and later to continue it? A cloud
    task leaves no local record (v0615-stage4 survey), so without this the watcher cannot see a limit there."""
    text = ctx.cli_help(("cloud", "--help"))
    read = text is not None
    lowered = text.lower() if read else ""
    # `codex <unknown> --help` exits 0 with the top-level help, so a cloud command is there only where its help is not
    # the top-level one and has a usage line of its own that names it.
    top = ctx.cli_help(("--help",)) if read else None
    own_usage = any(line.strip().startswith("usage:") and " cloud" in line for line in lowered.splitlines())
    present = (read and own_usage and (top is None or text.strip() != top.strip())
               and "unrecognized" not in lowered and "unknown" not in lowered and "no such" not in lowered)
    observed = {"cloud_help_read": read, "cloud_command_present": bool(present),
                "state_read_present": bool(present) and any(word in lowered for word in _CLOUD_STATE_WORDS)}
    return _blocked("a read-only look for a `codex cloud` command and a supported way to read a cloud task's state. "
                    "Confirm against Codex, then set the verdict", **observed)
# --------------------------------------------------------------------------- stage 4 (v0.6.16-beta.4)
# Nine more, each what a stage-4 capability's route rests on. Two sittings: Codex closed (M6B, MX, MF, M3B; MB on
# a scratch Codex home of the harness's own) and Codex open (MO with a TUI and VS Code, MXA, MC1, MC2). Every
# observation is a boolean, a count, a bucket or a closed word (vocabulary.ObservedWord), never a name, a model, a
# path or anything a turn said.
def _word(value, known) -> str:
    """`value` as an observation may hold it: one of `known`, or "other" - never the value itself."""
    return value if isinstance(value, str) and value in known else str(ObservedWord.OTHER)


SANDBOXES = frozenset({"readOnly", "workspaceWrite", "externalSandbox", "dangerFullAccess"})
POLICIES = frozenset({"untrusted", "on-failure", "on-request", "never"})


def _settings(resumed) -> dict:
    """The saved settings a thread/resume answered, as closed words: its sandbox's kind, its approval policy (a
    word, or "granular" for an object), its approvals' reviewer, and whether a permission profile is in force -
    never the profile, a folder or a model."""
    resumed = resumed if isinstance(resumed, dict) else {}
    sandbox = resumed.get("sandbox")
    policy = resumed.get("approvalPolicy")
    return {"sandbox": _word(sandbox.get("type") if isinstance(sandbox, dict) else None, SANDBOXES),
            "approval_policy": str(ObservedWord.GRANULAR) if isinstance(policy, dict) else _word(policy, POLICIES),
            "reviewer": _word(resumed.get("approvalsReviewer"), {"user"}),
            "permission_profile_set": resumed.get("activePermissionProfile") is not None}


def _turn_id(started):
    turn = started.get("turn") if isinstance(started, dict) else None
    return turn.get("id") if isinstance(turn, dict) and isinstance(turn.get("id"), str) else None


def _follow(session, thread, turn_id, seconds):
    """A turn followed to its end, or interrupted at `seconds`: (its status or None, whether it ended by itself)."""
    status = _await_turn(session, thread, turn_id, seconds)
    ended = status is not None
    if not ended and turn_id is not None:
        try:
            session.call("turn/interrupt", {"threadId": thread, "turnId": turn_id})
            status = _await_turn(session, thread, turn_id, _M6_INTERRUPT_SECONDS)
        except AdapterError:
            pass
    return status, ended


def _unsubscribed(session, thread) -> bool:
    try:
        session.call("thread/unsubscribe", {"threadId": thread})
        return True
    except AdapterError:
        return False                          # the session's exit tries once more


def _app_running(ctx) -> bool:
    """Whether the Codex app is running now, as core's pairing reads it - False where it cannot say."""
    try:
        return ctx.backend is not None and ctx.backend.app_identity() is not None
    except Exception:
        return False


def _m6b(ctx):
    """A headless turn on the thread's own saved settings (headless_run, and every route that stands on it): Codex
    closed, the owner names a throwaway conversation saved with workspace-write and on-request (or never) approvals.
    The thread is resumed with no override at all - the model, sandbox, approvals and folder Codex saved apply - and
    one turn asks for `whoami`, which those settings may run; every approval it asks is declined, and the turn is
    followed to its end or interrupted at the bound, then let go. It records the saved settings' closed words, how
    many it declined, the status, whether it ended by itself - and whether the Codex app was running at the end, for
    an owner who starts it during a second run to say what the app showed (Q3, decided again on it)."""
    with ctx.open() as session:
        resumed = session.call("thread/resume", {"threadId": ctx.probe_thread, "excludeTurns": True})
        started = session.call("turn/start", {"threadId": ctx.probe_thread,
                                              "input": [{"type": "text", "text": _M6_PROMPT}]})
        status, ended = _follow(session, ctx.probe_thread, _turn_id(started), _M6_TURN_SECONDS)
        unsubscribed = _unsubscribed(session, ctx.probe_thread)
        declined = session.declined_count()
    observed = dict(_settings(resumed), approvals_declined=declined, turn_ended_by_itself=ended,
                    unsubscribed=unsubscribed, app_running_after=_app_running(ctx))
    if status is not None:
        observed["turn_status"] = status
    return _blocked("confirm no window or console appeared and the turn shows in Codex afterwards; start the Codex "
                    "app during a second run, open the conversation and say what it showed, then set the verdict",
                    **observed)


# MO's words: the sources a `threads` row says, and the originators the edition takes a terminal's and VS Code's
# conversations by (core's codex/eligibility.ORIGINATORS) - as MO first recorded them on codex-cli 0.162.0-alpha.17.2
# (2026-10-16): the TUI writes codex-tui, the VS Code extension codex_vscode.
SOURCES = frozenset({"cli", "vscode", "exec", "mcp"})
ORIGINATOR_WORDS = {"codex-tui": ObservedWord.CLI_ORIGINATOR, "codex_vscode": ObservedWord.IDE_ORIGINATOR,
                    "Codex Desktop": ObservedWord.DESKTOP}


def _holder(ctx, home):
    """Who holds the conversation's writer lock, as core's pairing tells it: none, the app, another session, or
    unknown - a word, never a process."""
    from antigravity_auto_resume_advanced.codex.legacy import pairing
    from antigravity_auto_resume.windows import resource_users
    try:
        users = resource_users(Path(home) / "thread-writer-locks" / (ctx.probe_thread + ".lock"))
        if not users:
            return str(ObservedWord.NONE)
        app = ctx.backend.app_identity()
        server = app.get("server") if isinstance(app, dict) else None
        if isinstance(server, dict) and users == [{key: server.get(key) for key in ("pid", "created")}]:
            return str(ObservedWord.APP)
        if len(users) == 1 and pairing.session_kind(pairing.inventory(), users[0], ctx.backend.codex_exe):
            return str(ObservedWord.SESSION)
    except Exception:
        pass
    return str(ObservedWord.UNKNOWN)


def _mo(ctx):
    """CLI, TUI and VS Code conversations (other_sessions): the owner runs one TUI (`codex --no-daemon` from the
    app's engine) and opens one VS Code extension conversation, each a throwaway, idle, and names one of them - then
    the other. Nothing is asked over the protocol: the conversation's `threads` row (its source, thread source and
    history mode), its rollout's first line (its originator and source, and whether it names a CLI version) and who
    holds its writer lock (codex/sessions.py, core's pairing) - each recorded as a closed word."""
    from .codex import sessions
    home = getattr(ctx.backend, "codex_home", None)
    if not ctx.thread_given or home is None:
        return _blocked("run one TUI and open one VS Code conversation, then name one of them", row_read=False)
    try:
        row, first = sessions.Origins(home).origin(ctx.probe_thread)
    except Exception:
        return _blocked("the conversation's row or its first line could not be read", row_read=False)
    observed = {"row_read": row is not None, "first_line_read": first is not None}
    if row is not None:
        observed.update(source=_word(row.get("source"), SOURCES),
                        thread_source=_word(row.get("thread_source"), {"user"}),
                        history_mode=_word(row.get("history_mode"), {"paginated"}))
    if first is not None:
        originator = first.get("originator")
        observed.update(originator=str(ORIGINATOR_WORDS.get(originator, ObservedWord.OTHER)
                                       if isinstance(originator, str) else ObservedWord.OTHER),
                        meta_source=_word(first.get("source"), SOURCES),
                        cli_version_present=isinstance(first.get("cli_version"), str))
    observed["holder"] = _holder(ctx, home)
    return _blocked("run it for the TUI's conversation and for VS Code's, confirm each is held by a session, then "
                    "set the verdict", **observed)


def _seconds(span) -> str:
    """A span in seconds as a bucket, never the number."""
    if span < 10:
        return str(ObservedWord.UNDER_10S)
    if span < 60:
        return str(ObservedWord.UNDER_60S)
    return str(ObservedWord.UNDER_600S if span < 600 else ObservedWord.OVER_600S)


# The item kinds a compaction turn leaves, counted per kind (B9's list; no content): the compaction and the reasoning
# around it, and no message of a person's.
COMPACTION_KINDS = frozenset({"contextCompaction", "reasoning"})


def _latest_kinds(ctx):
    """The conversation's latest turn from Codex's history (codex/turns.py): (its status or None, whether its kinds
    are only compaction and reasoning, whether it holds a person's message) - by kind alone, never a word."""
    from .codex import turns
    home = getattr(ctx.backend, "codex_home", None)
    found = turns.Turns(home).latest(ctx.probe_thread) if home is not None else None
    if found is None:
        return None, False, False
    kinds = {kind for kind, count in found.kinds.items() if count}
    return found.status, bool(kinds) and kinds <= COMPACTION_KINDS, "userMessage" in kinds


def _item_kind(event):
    """The kind of the item an item/started or item/completed notification names, or None - never its words."""
    if not isinstance(event, dict) or event.get("method") not in ("item/started", "item/completed"):
        return None
    params = event.get("params")
    item = params.get("item") if isinstance(params, dict) else None
    kind = item.get("type") if isinstance(item, dict) else None
    return kind if isinstance(kind, str) else None


def _mx(ctx):
    """A full conversation compacted here (compact_continue's headless half): Codex closed, a throwaway conversation
    with some history. The thread is resumed, thread/compact/start asked, the compaction's turn followed to its end
    or the bound, and the thread let go. It records whether the compaction was accepted, whether a contextCompaction
    item was seen, the turn's status, how long it took (a bucket), and whether the history's latest turn then holds
    compaction and reasoning only."""
    began = time.monotonic()
    seen = []
    with ctx.open() as session:
        session.call("thread/resume", {"threadId": ctx.probe_thread, "excludeTurns": True})
        accepted = session.call("thread/compact/start", {"threadId": ctx.probe_thread})
        status = _await_turn(session, ctx.probe_thread, None, _M6_TURN_SECONDS, seen=seen)
        unsubscribed = _unsubscribed(session, ctx.probe_thread)
    span = time.monotonic() - began
    try:
        only = _latest_kinds(ctx)[1]
    except Exception:
        only = False
    observed = {"compact_accepted": isinstance(accepted, dict),
                "compaction_item_seen": any(_item_kind(event) == "contextCompaction" for event in seen),
                "turn_ended": status is not None, "seconds": _seconds(span), "latest_compaction_only": only,
                "unsubscribed": unsubscribed}
    if status is not None:
        observed["turn_status"] = status
    return _blocked("confirm the conversation shows as compacted in Codex afterwards, then set the verdict", **observed)


def _mxa(ctx):
    """A person's own /compact (compact_continue's app half): in a throwaway the app holds, the owner runs /compact in
    Codex and names the conversation. No call: the latest turn's item kinds, counted, and whether it holds a person's
    message - whether Codex records the command as one decides whether core's ordinary send may follow it."""
    if not ctx.thread_given:
        return _blocked("run /compact in a throwaway conversation the app holds, then name it", history_read=False)
    try:
        status, only, user = _latest_kinds(ctx)
    except Exception:
        return _blocked("the turn history could not be read", history_read=False)
    observed = {"history_read": True, "compaction_only": only, "user_item_present": user}
    if status is not None:
        observed["turn_status"] = status
    return _blocked("confirm the latest turn is the /compact you ran, then set the verdict", **observed)


def _model_of(resumed):
    model = resumed.get("model") if isinstance(resumed, dict) else None
    return model if isinstance(model, str) and model else None


def _default_model(listed):
    """The model Codex marks its default (model/list's `isDefault`), or None - used here, never recorded."""
    data = listed.get("data") if isinstance(listed, dict) else None
    for entry in data if isinstance(data, list) else ():
        if isinstance(entry, dict) and entry.get("isDefault") is True:
            model = entry.get("model") or entry.get("id")
            return model if isinstance(model, str) and model else None
    return None


def _one_turn(ctx, resume, start):
    """One session: the thread resumed with `resume`, one short turn started with `start` followed, and let go."""
    with ctx.open() as session:
        session.call("thread/resume", dict(resume, threadId=ctx.probe_thread, excludeTurns=True))
        started = session.call("turn/start", dict(start, threadId=ctx.probe_thread,
                                                  input=[{"type": "text", "text": _M2B_PROMPT}]))
        status, _ended = _follow(session, ctx.probe_thread, _turn_id(started), _M6_TURN_SECONDS)
        _unsubscribed(session, ctx.probe_thread)
    return status, session


def _resumed_model(ctx):
    with ctx.open() as session:
        model = _model_of(session.call("thread/resume", {"threadId": ctx.probe_thread, "excludeTurns": True}))
        _unsubscribed(session, ctx.probe_thread)
    return model


def _mf(ctx):
    """Another model at capacity (model_fallback): Codex closed, a throwaway conversation not on Codex's default model.
    Which of two routes leaves nothing to put back: a `model` override at thread/resume, for that session only
    (resumed again without one, the thread's own model is back), or `model` on turn/start restored after the turn by
    thread/settings/update and read back. Booleans only: never a model's name."""
    with ctx.open() as session:
        original = _model_of(session.call("thread/resume", {"threadId": ctx.probe_thread, "excludeTurns": True}))
        default = _default_model(session.call("model/list", {}))
        _unsubscribed(session, ctx.probe_thread)
    observed = {"default_found": default is not None,
                "default_differs": default is not None and original is not None and default != original}
    if not observed["default_differs"]:
        return _blocked("name a throwaway conversation that is not on Codex's default model", **observed)
    status, _session = _one_turn(ctx, {"model": default}, {})
    observed["resume_override_session_only"] = _resumed_model(ctx) == original
    with ctx.open() as session:
        session.call("thread/resume", {"threadId": ctx.probe_thread, "excludeTurns": True})
        started = session.call("turn/start", {"threadId": ctx.probe_thread, "model": default,
                                              "input": [{"type": "text", "text": _M2B_PROMPT}]})
        _follow(session, ctx.probe_thread, _turn_id(started), _M6_TURN_SECONDS)
        session.call("thread/settings/update", {"threadId": ctx.probe_thread, "model": original})
        _unsubscribed(session, ctx.probe_thread)
    observed["restore_read_back"] = _resumed_model(ctx) == original
    if status is not None:
        observed["turn_status"] = status
    passed = observed["resume_override_session_only"] or observed["restore_read_back"]
    return (Verdict.PASS if passed else Verdict.FAIL, observed,
            None if passed else "neither route left the conversation on its own model")


def _client_recorded(ctx, client_id) -> bool:
    """Whether Codex's history keeps `client_id` on a person's message of the conversation (core's own read)."""
    from antigravity_auto_resume_advanced.codex.legacy import LocalSource
    home = getattr(ctx.backend, "codex_home", None)
    try:
        return home is not None and bool(LocalSource(home).marker_rows(ctx.probe_thread, client_id))
    except Exception:
        return False


def _m3b(ctx):
    """A turn with no words (silent_continuation): Codex closed, a throwaway conversation. The thread is resumed and a
    turn started with no input under a client id of no one's, followed, and let go; Codex refusing it is the probe's
    fail with its code (probe). It records whether a turn started, its status, and whether Codex's history keeps that
    client id on a message - which is what would prove a continuation with no words."""
    with ctx.open() as session:
        session.call("thread/resume", {"threadId": ctx.probe_thread, "excludeTurns": True})
        started = session.call("turn/start", {"threadId": ctx.probe_thread, "input": [],
                                              "clientUserMessageId": _SAMPLE_M3B_CLIENT_ID})
        status, ended = _follow(session, ctx.probe_thread, _turn_id(started), _M6_TURN_SECONDS)
        unsubscribed = _unsubscribed(session, ctx.probe_thread)
    observed = {"turn_started": _turn_id(started) is not None, "turn_ended_by_itself": ended,
                "client_id_recorded": _client_recorded(ctx, _SAMPLE_M3B_CLIENT_ID), "unsubscribed": unsubscribed,
                "turn_in_history": _turn_in_history(ctx, _turn_id(started))}
    if status is not None:
        observed["turn_status"] = status
    # v0.6.16-beta.4: the turn id turn/start returned, found in Codex's history, is the proof (the route correlates it
    # at once); no client id is kept on a turn with no words (2026-10-16).
    passed = observed["turn_started"] and observed["turn_in_history"]
    return (Verdict.PASS if passed else Verdict.FAIL, observed,
            None if passed else "no turn started, or none in the history by the id it was started under")


def _turn_in_history(ctx, turn_id) -> bool:
    """Whether Codex's history says the turn `turn_id` is the probe's conversation's latest (ids only)."""
    from .codex.turns import Turns
    home = getattr(ctx.backend, "codex_home", None)
    if home is None or turn_id is None:
        return False
    try:
        latest = Turns(home).latest(ctx.probe_thread)
    except Exception:
        return False
    return latest is not None and latest.turn_id == turn_id


# Codex's own retry settings (codex_retry_settings): the two keys, as config/value/write names them.
RETRY_KEYS = ("model_providers.openai.request_max_retries", "model_providers.openai.stream_max_retries")


def _config_value(read, key):
    """The value `key` has in the configuration a config/read answered, or None."""
    value = read.get("config") if isinstance(read, dict) else None
    for part in key.split("."):
        value = value.get(part) if isinstance(value, dict) else None
    return value


def _version_of(read):
    """The version of the configuration config/value/write writes, as its expectedVersion takes it, or None. An older
    config/read answered one of its own ("version"); codex-cli 0.166's has none - each layer carries its own
    (ConfigLayer.version, a string, with includeLayers) and the user layer, $CODEX_HOME/config.toml, is the one a write
    goes to. Without this every write on 0.166 carried a null expectedVersion, which Codex never checks, so a stale
    version could never be refused and MB could not pass even where the writes were taken (v0.6.20)."""
    found = read.get("version") if isinstance(read, dict) else None
    if isinstance(found, (str, int)) and not isinstance(found, bool):
        return found
    layers = read.get("layers") if isinstance(read, dict) else None
    for layer in layers if isinstance(layers, list) else ():
        name = layer.get("name") if isinstance(layer, dict) else None
        if isinstance(name, dict) and name.get("type") == "user":
            version = layer.get("version")
            return version if isinstance(version, str) else None
    return None


def _mb(ctx):
    """Codex's own config writes (codex_retry_settings), on a scratch Codex home the harness makes and removes - no
    config of the person's is ever opened or written: config/read with its layers, both keys written (upsert) and read
    back, the first one removed and read back, and a write against a stale version refused. Booleans only.

    Every write's parameters are ConfigValueWriteParams' (keyPath, value, mergeStrategy, expectedVersion as a string
    or null) on codex-cli 0.162 and 0.166 alike. Both refuse the first write by design, whatever its shape: -32600,
    "model_providers contains reserved built-in provider IDs: `openai`. Built-in providers cannot be overridden" (read
    on a scratch home on 2026-10-16) - a fail that says the built-in provider's retry settings cannot be written there."""
    import shutil
    import tempfile
    scratch = Path(tempfile.mkdtemp(prefix="car-mb-"))
    conflict = False
    try:
        with ctx.open_scratch(scratch) as session:
            before = back = session.call("config/read", {"includeLayers": True})
            written = []
            for key in RETRY_KEYS:
                written.append(session.call("config/value/write", {"keyPath": key, "value": _MB_VALUE,
                                                                   "mergeStrategy": "upsert",
                                                                   "expectedVersion": _version_of(back)}))
                back = session.call("config/read", {"includeLayers": True})
            session.call("config/value/write", {"keyPath": RETRY_KEYS[0], "value": None, "mergeStrategy": "replace",
                                                "expectedVersion": _version_of(back)})
            removed = session.call("config/read", {"includeLayers": True})
            try:
                session.call("config/value/write", {"keyPath": RETRY_KEYS[1], "value": _MB_VALUE + 1,
                                                    "mergeStrategy": "upsert", "expectedVersion": _version_of(before)})
            except AdapterError as exc:
                conflict = hasattr(exc, "method")
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    observed = {"write_accepted": all(isinstance(answer, dict) for answer in written),
                "read_back": all(_config_value(back, key) == _MB_VALUE for key in RETRY_KEYS),
                "removal_restores": (_config_value(removed, RETRY_KEYS[0]) is None
                                     and _config_value(before, RETRY_KEYS[0]) is None),
                "version_conflict_refused": conflict}
    passed = all(observed.values())
    return (Verdict.PASS if passed else Verdict.FAIL, dict(observed, scratch_home=True),
            None if passed else "a write, its read back, its removal or the stale version did not hold")


def _listed(listed, thread) -> bool:
    """Whether a thread/list answer lists the conversation `thread`."""
    rows = listed.get("data") if isinstance(listed, dict) else None
    return isinstance(rows, list) and any(isinstance(row, dict) and row.get("id") == thread for row in rows)


def _mb2(ctx):
    """Codex's own retry settings by a provider of our own (codex_retry_settings, v0.6.22): engine/retries.overrides
    given as `-c` settings to our own server - exactly as codex/headless.live_session starts one - and written nowhere.

    Scratch part, on a Codex home the harness makes and removes: config/read says model_provider is ours
    (override_in_force), the entry's retries read back where config/read shows providers (retries_read, recorded
    only), and no config.toml was written (nothing_written). Live part, only with a throwaway conversation given: on
    the person's Codex, our server so started reads the account (signed_in_chatgpt) and lists with no filter
    (listed_under_ours: whether a global switch of model_provider would keep that conversation in a default list -
    the route not taken, recorded only), resumes the conversation under our provider and runs one short turn
    (turn_completed), then a plain server reads it (thread_kept_openai) and lists it (listed_after). Booleans only."""
    import shutil
    import tempfile
    from .codex.account import parse as parse_account
    from .codex.headless import HEADLESS_CONFIG
    from .engine.retries import BUILT_IN, DEFAULT_ATTEMPTS, PROVIDER, overrides
    settings = HEADLESS_CONFIG + overrides(DEFAULT_ATTEMPTS)
    scratch = Path(tempfile.mkdtemp(prefix="car-mb2-"))
    try:
        with ctx.open_with(settings, home=scratch) as session:
            read = session.call("config/read", {"includeLayers": True})
        written = (scratch / "config.toml").exists()
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    observed = {"scratch_home": True,
                "override_in_force": _config_value(read, "model_provider") == PROVIDER,
                "retries_read": all(_config_value(read, "model_providers.%s.%s" % (PROVIDER, key)) == DEFAULT_ATTEMPTS
                                    for key in ("request_max_retries", "stream_max_retries")),
                "nothing_written": not written}
    if not (observed["override_in_force"] and observed["nothing_written"]):
        return Verdict.FAIL, observed, "our server did not take the retry provider, or it wrote a configuration"
    if not ctx.thread_given:
        return _blocked("the scratch part held: run mb2 again with -Thread <a throwaway conversation> for the turn",
                        **observed)
    thread, status = ctx.probe_thread, None
    with ctx.open_with(settings) as session:
        observed["signed_in_chatgpt"] = parse_account(session.call("account/read", {})).get("kind") == "chatgpt"
        observed["listed_under_ours"] = _listed(session.call("thread/list", {"limit": 100,
                                                                             "sortKey": "updated_at"}), thread)
        if observed["signed_in_chatgpt"]:
            session.call("thread/resume", {"threadId": thread, "modelProvider": PROVIDER})
            started = session.call("turn/start", {"threadId": thread,
                                                  "input": [{"type": "text", "text": _M2B_PROMPT}]})
            turn = (started.get("turn") or {}).get("id") if isinstance(started, dict) else None
            status = _await_turn(session, thread, turn, _M6_TURN_SECONDS) if turn else None
            if turn and status is None:
                session.call("turn/interrupt", {"threadId": thread, "turnId": turn})
            session.call("thread/unsubscribe", {"threadId": thread})
    observed["turn_completed"] = status == "completed"
    with ctx.open_with(()) as session:
        found = session.call("thread/read", {"threadId": thread, "includeTurns": False})
        listed = session.call("thread/list", {"limit": 100, "sortKey": "updated_at"})
    found = found.get("thread") if isinstance(found, dict) else None
    observed["thread_kept_openai"] = isinstance(found, dict) and found.get("modelProvider") == BUILT_IN
    observed["listed_after"] = _listed(listed, thread)
    if not all(observed[key] for key in ("signed_in_chatgpt", "turn_completed", "thread_kept_openai", "listed_after")):
        return Verdict.FAIL, observed, ("no ChatGPT sign-in, no turn completed under the retry provider, or the "
                                        "conversation's provider rewritten or no longer listed")
    return _blocked("confirm in the Codex app that the throwaway conversation is still in the sidebar, opens and shows "
                    "the new turn, and that an older conversation is still listed, then set the verdict", **observed)


def _mc1(ctx):
    """A person's message from the Dashboard (codex_chat): the owner names a throwaway conversation the app holds,
    idle. One short message is added to its queue under a client id of no one's - thread/queue/add, M7's call, with
    no marker - and the queue followed until the app takes it; then whether Codex's history shows a turn within ten
    seconds, and the client id on its message. That it showed at once as the person's own, with nothing to say a
    program sent it, is what the person watching confirms."""
    with ctx.open() as session:
        added = session.call("thread/queue/add", {"threadId": ctx.probe_thread,
                                                  "clientUserMessageId": _SAMPLE_MC1_CLIENT_ID,
                                                  "input": [{"type": "text", "text": _M2B_PROMPT}]})
        began = time.monotonic()
        taken = _await_taken(session, ctx.probe_thread, _SAMPLE_MC1_CLIENT_ID, _MC1_QUEUE_SECONDS)
    waited = time.monotonic() - began
    started = False
    deadline = time.monotonic() + _MC1_START_SECONDS
    while taken:
        try:
            started = _latest_kinds(ctx)[0] in ("inProgress", "completed")
        except Exception:
            started = False
        if started or time.monotonic() >= deadline:
            break
        time.sleep(_M2B_POLL_SECONDS)
    observed = {"add_accepted": isinstance(added, dict), "taken": taken, "taken_seconds": _seconds(waited),
                "turn_started": started, "client_id_on_user_item": _client_recorded(ctx, _SAMPLE_MC1_CLIENT_ID)}
    return _blocked("confirm the message showed at once as your own, nothing marked it as sent by a program, and the "
                    "turn ran as one you typed, then set the verdict", **observed)


def _mqo(ctx):
    """A continuation queued for opening, with no marker (v0.6.17, issue #42): the owner names a throwaway conversation
    the Desktop does not hold. The harness looks at who holds it (core's loaded check and Restart Manager on its writer
    lock) - and stops there if anything does - then adds one short message to its queue under a client id of no one's, with no marker (thread/queue/add, M7's call, as
    marker-free continuation sends), looks that it stays queued, and follows the queue for up to _MQO_OPEN_SECONDS
    while the person opens the conversation in the Desktop. Taken, it reads Codex's history for that client id on a
    person's message the way core proves a marker-free continuation delivered (LocalSource.marker_rows: the history
    database's userMessage items, placed by the rollout - engine/reconcile.py reads exactly this). That the message
    ran there once, as the person's own, is what the person watching confirms."""
    look = _look(ctx, ctx.probe_thread)
    if look[1] is None and not look[0]:
        return _blocked("who holds the conversation could not be read", holders_read=False)
    if _holds(look):
        return _blocked("the app holds the throwaway conversation: quit and reopen the Codex app without opening "
                        "it, then run mqo again", holders_read=True, held_before=True, holders=look[1])
    with ctx.open() as session:
        added = session.call("thread/queue/add", {"threadId": ctx.probe_thread,
                                                  "clientUserMessageId": _SAMPLE_MQO_CLIENT_ID,
                                                  "input": [{"type": "text", "text": _M2B_PROMPT}]})
        listed = session.call("thread/queue/list", {"threadId": ctx.probe_thread})
        items = listed.get("data") if isinstance(listed, dict) else None
        waiting = isinstance(items, list) and any(
            isinstance(item, dict) and item.get("clientUserMessageId") == _SAMPLE_MQO_CLIENT_ID for item in items)
        began = time.monotonic()
        taken = waiting and _await_taken(session, ctx.probe_thread, _SAMPLE_MQO_CLIENT_ID, _MQO_OPEN_SECONDS)
    waited = time.monotonic() - began
    found = False
    deadline = time.monotonic() + _MQO_FIND_SECONDS
    while taken:
        found = _client_recorded(ctx, _SAMPLE_MQO_CLIENT_ID)
        if found or time.monotonic() >= deadline:
            break
        time.sleep(_M2B_POLL_SECONDS)
    observed = {"holders_read": True, "held_before": False, "holders": look[1], "add_accepted": isinstance(added, dict),
                "queued_while_not_held": waiting, "taken": taken, "taken_seconds": _seconds(waited),
                "client_id_on_user_item": found}
    return _blocked("open the throwaway conversation in the Desktop within five minutes of starting this; confirm the "
                    "message ran there once, as your own, with no marker, then set the verdict", **observed)


def _lock_users(ctx, thread):
    """How many processes hold the conversation's writer lock file open - Restart Manager's list, as core's loaded check
    reads it (codex/transport.Backend.loaded): a count, never a process; None where it could not be read. A session of the
    product's own never lists what the Desktop loads (codex-cli 0.165, MOPEN 2026-10-29: thread/loaded/list stayed empty
    while the app held the conversation), so no probe asks one."""
    from antigravity_auto_resume.windows import resource_users
    home = getattr(ctx.backend, "codex_home", None)
    try:
        return None if home is None else len(resource_users(Path(home) / "thread-writer-locks" / (thread + ".lock")))
    except Exception:
        return None


def _look(ctx, thread) -> tuple:
    """(whether core's loaded check finds the Codex app holding `thread`, how many processes hold its writer lock - or
    None where that could not be read). The check is core's own, with the app paired by its identity; where the app is not
    running or cannot be paired it says no, and the count still tells whether anything else holds it."""
    app = False
    try:
        identity = ctx.backend.app_identity() if ctx.backend is not None else None
        app = bool(identity) and ctx.backend.loaded(thread, identity) == "loaded"
    except Exception:
        app = False
    return app, _lock_users(ctx, thread)


def _holds(look) -> bool:
    """Whether a `_look` says the conversation is held: by the app, or by any process at all."""
    return bool(look[0] or look[1])


def _held(ctx, threads) -> tuple:
    """(the threads of `threads` something holds now, whether every one could be looked at): by `_look`."""
    looks = [(thread, _look(ctx, thread)) for thread in threads]
    return [thread for thread, look in looks if _holds(look)], all(look[1] is not None or look[0] for _, look in looks)


def _queued_ids(session, thread):
    """The client ids of the items in `thread`'s queue now, or None where it could not be listed."""
    listed = session.call("thread/queue/list", {"threadId": thread})
    items = listed.get("data") if isinstance(listed, dict) else None
    if not isinstance(items, list):
        return None
    return [item.get("clientUserMessageId") for item in items if isinstance(item, dict)]


def _recorded_in(ctx, thread, client_id) -> bool:
    """Whether Codex's history keeps `client_id` on a person's message of `thread` - core's own read, as
    _client_recorded makes it for the measurement's one conversation."""
    from antigravity_auto_resume_advanced.codex.legacy import LocalSource
    home = getattr(ctx.backend, "codex_home", None)
    try:
        return home is not None and bool(LocalSource(home).marker_rows(thread, client_id))
    except Exception:
        return False


def _fresh_client_ids(count) -> list:
    """Client ids no earlier run used: MQP counts each conversation's queue and history by id, so an id it had used
    before would count what that run left there (a leftover of 2026-10-19 was counted). Never recorded."""
    return [str(uuid.uuid4()) for _ in range(count)]


def _mqp(ctx):
    """Several sends at once (v0.6.17): the owner names two to four throwaway conversations the Desktop does not hold,
    comma-separated. The harness stops if the app holds any of them; otherwise it adds one short message with no marker
    to each at once - each add in a session of its own, on a thread of its own, under a client id of its own - then
    lists each queue: every add accepted, and each conversation's queue holding its own item and none of the others'.
    It follows the queues for up to _MQO_OPEN_SECONDS while the person opens each conversation in the Desktop, and
    reads Codex's history for each client id in its own conversation and in the others (core's read, as MQO's). That
    each message ran once, in its own conversation only, is what the person watching confirms."""
    import threading
    threads = ctx.probe_threads
    if len(threads) < 2:
        return _blocked("name two to four throwaway conversations the Desktop does not hold, comma-separated, then run "
                        "mqp again", conversations=len(threads))
    ids = _fresh_client_ids(len(threads))
    held, read = _held(ctx, threads)
    if not read:
        return _blocked("who holds the conversations could not be read", holders_read=False)
    if held:
        return _blocked("the app holds one of the throwaway conversations: quit and reopen the Codex app without "
                        "opening them, then run mqp again", holders_read=True, held_before=len(held))
    accepted = [False] * len(threads)

    def add(index):
        try:
            with ctx.open() as own:
                answer = own.call("thread/queue/add", {"threadId": threads[index], "clientUserMessageId": ids[index],
                                                       "input": [{"type": "text", "text": _M2B_PROMPT}]})
            accepted[index] = isinstance(answer, dict)
        except Exception:
            accepted[index] = False
    workers = [threading.Thread(target=add, args=(index,), daemon=True) for index in range(len(threads))]
    for worker in workers:
        worker.start()
    for worker in workers:
        worker.join(_MQP_ADD_SECONDS)
    own_queued = misplaced = taken = 0
    with ctx.open() as session:
        for index, thread in enumerate(threads):
            found = _queued_ids(session, thread) or []
            own_queued += ids[index] in found
            misplaced += sum(1 for other in ids if other != ids[index] and other in found)
        began = time.monotonic()
        for index, thread in enumerate(threads):
            left = max(0.0, _MQO_OPEN_SECONDS - (time.monotonic() - began))
            taken += _await_taken(session, thread, ids[index], left)
    # As MQO: the history is read again until each conversation's own message is found there, _MQO_FIND_SECONDS at
    # most - a message taken a moment ago may not be written yet (the owner's run of 2026-10-20 read 1 of 2 at once).
    found = set()
    deadline = time.monotonic() + _MQO_FIND_SECONDS
    while taken:
        found |= {index for index, thread in enumerate(threads)
                  if index not in found and _recorded_in(ctx, thread, ids[index])}
        if len(found) == len(threads) or time.monotonic() >= deadline:
            break
        time.sleep(_M2B_POLL_SECONDS)
    found_own = len(found)
    found_elsewhere = sum(_recorded_in(ctx, thread, other) for thread in threads for other in ids
                          if other != ids[threads.index(thread)]) if taken else 0
    observed = {"conversations": len(threads), "held_before": 0, "accepted": sum(accepted),
                "queued_in_own": own_queued, "queued_elsewhere": misplaced, "taken": taken,
                "found_in_own": found_own, "found_elsewhere": found_elsewhere}
    return _blocked("open each of the throwaway conversations in the Desktop within five minutes of starting this; "
                    "confirm each message ran once, in its own conversation only, then set the verdict", **observed)


def _mqg(ctx):
    """A goal and a continuation queued for opening, together (v0.6.17): the owner names a throwaway conversation the
    Desktop does not hold, with a goal it paused. The harness stops if the app holds it or it has no goal; otherwise it
    sets that existing goal active (M2's call - never creating one) and adds one short message with no marker to its
    queue under a client id of its own (MQO's), notes the conversation's latest turn, and follows the queue for up to
    _MQO_OPEN_SECONDS while the person opens it in the Desktop; taken, it watches the history for _MQG_SETTLE_SECONDS
    and counts the turns that ran after the one it noted - two where the goal and the queued message each ran one, one
    where they ran as one - and reads the goal's status again. What ran is what the person watching confirms."""
    from .codex import turns
    home = getattr(ctx.backend, "codex_home", None)
    held, read = _held(ctx, (ctx.probe_thread,))
    if not read:
        return _blocked("who holds the conversation could not be read", holders_read=False)
    if held:
        return _blocked("the app holds the throwaway conversation: quit and reopen the Codex app without opening "
                        "it, then run mqg again", holders_read=True, held_before=True)
    with ctx.open() as session:
        before = _goal_status(session.call("thread/goal/get", {"threadId": ctx.probe_thread}))
        if before is None:
            return _blocked("give the throwaway conversation a goal and pause it, close the conversation, then run mqg "
                            "again", holders_read=True, held_before=False, goal_found=False)
        session.call("thread/goal/set", {"threadId": ctx.probe_thread, "status": "active"})
        set_active = _goal_status(session.call("thread/goal/get", {"threadId": ctx.probe_thread}))
        try:
            first = turns.Turns(home).latest(ctx.probe_thread) if home is not None else None
        except Exception:
            first = None
        added = session.call("thread/queue/add", {"threadId": ctx.probe_thread,
                                                  "clientUserMessageId": _SAMPLE_MQG_CLIENT_ID,
                                                  "input": [{"type": "text", "text": _M2B_PROMPT}]})
        waiting = _SAMPLE_MQG_CLIENT_ID in (_queued_ids(session, ctx.probe_thread) or [])
        taken = waiting and _await_taken(session, ctx.probe_thread, _SAMPLE_MQG_CLIENT_ID, _MQO_OPEN_SECONDS)
        ran = 0
        deadline = time.monotonic() + _MQG_SETTLE_SECONDS
        while taken:
            ran = _turns_after(home, ctx.probe_thread, first)
            if time.monotonic() >= deadline:
                break
            time.sleep(_M2B_POLL_SECONDS)
        after = _goal_status(session.call("thread/goal/get", {"threadId": ctx.probe_thread}))
    observed = {"holders_read": True, "held_before": False, "goal_found": True,
                "goal_set_active": set_active == "active", "add_accepted": isinstance(added, dict),
                "queued_while_not_held": waiting, "taken": taken, "turns_after_open": ran,
                "client_id_on_user_item": taken and _client_recorded(ctx, _SAMPLE_MQG_CLIENT_ID),
                "goal_active_after": after == "active"}
    return _blocked("open the throwaway conversation in the Desktop within five minutes of starting this and watch it "
                    "for two more; say whether two turns ran (the goal's and the queued message) or one, then set the "
                    "verdict", **observed)


def _turns_after(home, thread, first) -> int:
    """How many turns of `thread` ran after the turn `first` (codex/turns.py), 0 where none or it cannot be read."""
    from .codex import turns
    try:
        reader = turns.Turns(home)
        latest = reader.latest(thread)
        if latest is None or (first is not None and latest.turn_id == first.turn_id):
            return 0
        if first is None:
            return 1
        return reader.between(thread, first.ordinal, latest.ordinal) + 1
    except Exception:
        return 0


class _Watch:
    """What MC2 sees of one conversation, look after look: when the history first said a new latest turn was in
    progress and when it ended, when the rollout's newest event first said a task started and ended, whether the
    reply's item was there when the history said it ended, and whether either showed a wait for an approval. The
    times are the harness's own clock, in memory, and recorded only as which came first and a bucket."""
    STARTED = frozenset({"task_started"})
    ENDED = frozenset({"task_complete", "turn_aborted"})
    APPROVAL = frozenset({"exec_approval_request", "apply_patch_approval_request", "request_permissions"})

    def __init__(self, home, thread):
        from .codex import sessions, turns
        self.turns, self.origins, self.thread = turns.Turns(home), sessions.Origins(home), thread
        self.first_turn = self.first_event = None
        self.db_start = self.db_end = self.rollout_start = self.rollout_end = None
        self.reply_ready = self.waited_db = self.waited_rollout = False
        self._looked, self._offset = False, None

    def look(self, now):
        found = self.turns.latest(self.thread)
        # v0.6.16-beta.4: every event the rollout gained since the last look, in order - a task that started and
        # ended between two looks was missed by its newest alone.
        kinds, self._offset = self.origins.events_since(self.thread, self._offset)
        kind = kinds[-1] if kinds else None
        if not self._looked:
            self._looked = True
            self.first_turn, self.first_event = (found.turn_id if found is not None else None), kind
            return
        for seen in kinds[:-1]:
            self._event(seen, now)
        fresh = found is not None and found.turn_id != self.first_turn
        if fresh and found.status == "inProgress" and self.db_start is None:
            self.db_start = now
        if fresh and found.status in ("completed", "failed", "interrupted") and self.db_end is None:
            self.db_start = self.db_start if self.db_start is not None else now
            self.db_end = now
            self.reply_ready = found.kinds.get("agentMessage", 0) > 0
        if fresh and found.status == "other":
            self.waited_db = True
        self._event(kind, now)

    def _event(self, kind, now):
        if kind in self.STARTED and self.rollout_start is None:
            self.rollout_start = now
        if kind in self.ENDED and self.rollout_start is not None and self.rollout_end is None:
            self.rollout_end = now
        if kind in self.APPROVAL:
            self.waited_rollout = True

    def settled(self) -> bool:
        return self.db_end is not None and self.rollout_end is not None

    @staticmethod
    def _first(db, rollout) -> str:
        if db is None and rollout is None:
            return str(ObservedWord.NEITHER)
        if rollout is None or (db is not None and db < rollout):
            return str(ObservedWord.DB)
        if db is None or rollout < db:
            return str(ObservedWord.ROLLOUT)
        return str(ObservedWord.SAME)

    def observed(self) -> dict:
        found = {"started_first": self._first(self.db_start, self.rollout_start),
                 "finished_first": self._first(self.db_end, self.rollout_end),
                 "reply_item_ready_at_final": self.reply_ready,
                 "approval_wait_seen_db": self.waited_db, "approval_wait_seen_rollout": self.waited_rollout}
        if self.settled():
            lag = abs(self.db_end - self.rollout_end)
            found["finished_lag"] = str(ObservedWord.UNDER_1S if lag < 1 else ObservedWord.S1_TO_5 if lag <= 5
                                        else ObservedWord.OVER_5S)
        return found


def _mc2(ctx):
    """Where chat reads "in progress" from (codex_chat): the owner names a throwaway conversation, then sends one short
    prompt in the app and one that asks for an approval. No call: every quarter second for five minutes, the latest
    turn's status from Codex's history (codex/turns.py) and the kind of the rollout's newest event (codex/sessions.py
    - its type, never a payload). It records which said first that a turn started and that it ended, the lag between
    them (a bucket), whether the reply's item was there when the history said it ended, and whether either showed
    the turn waiting for an approval."""
    home = getattr(ctx.backend, "codex_home", None)
    if not ctx.thread_given or home is None:
        return _blocked("name a throwaway conversation, then send a prompt in it", history_read=False)
    watch = _Watch(home, ctx.probe_thread)
    deadline = time.monotonic() + _MC2_SECONDS
    try:
        while True:
            watch.look(time.monotonic())
            if watch.settled() or time.monotonic() >= deadline:
                break
            time.sleep(_MC2_POLL_SECONDS)
    except Exception:
        return _blocked("the history or the rollout could not be read", history_read=False)
    return _blocked("confirm the two prompts were sent while this ran, then set the verdict",
                    history_read=True, **watch.observed())


_SAMPLE_M3B_CLIENT_ID = "00000000-0000-7000-8000-000000000003"
_SAMPLE_MC1_CLIENT_ID = "00000000-0000-7000-8000-000000000004"
_MB_VALUE = 8                    # the value MB writes: the retry settings' default (codex_retry_settings)
_MC1_QUEUE_SECONDS = 60.0        # how long MC1 follows the queue for the app to take its item
_MC1_START_SECONDS = 10.0        # and then the history for the turn it starts
_MC2_SECONDS = 300.0
_SAMPLE_MQO_CLIENT_ID = "00000000-0000-7000-8000-000000000005"
_SAMPLE_MQG_CLIENT_ID = "00000000-0000-7000-8000-00000000000a"
_MQP_MOST = 4                    # the most conversations MQP sends to at once
_MQP_ADD_SECONDS = 60.0          # how long MQP waits for each add it started
_MQG_SETTLE_SECONDS = 120.0      # how long MQG watches the history for turns once the queued message is taken
_MQO_OPEN_SECONDS = 300.0        # how long MQO follows the queue for the person to open the conversation
_MQO_FIND_SECONDS = 30.0         # and then the history for the message under its client id
_MC2_POLL_SECONDS = 0.25


# --------------------------------------------------------------------------- v0.6.19 (the groundwork)
# Five probes the measurement session runs while the stage's capabilities are built (plans/v0619-design/
# D-groundwork.md section 5), and M4B's start, which the Stop hook's writer finishes. Each is content-free: booleans,
# counts, buckets and closed words, never a path, an address, a name or anything a turn said. What a person must do is
# left to them, the verdict blocked. Every effect beyond a session is one of the run's hands (Context._hands), which the
# Dashboard's runtime wires to live_hands and a test to fakes: a link opened, a power read, a wake timer, the engine run
# on a scratch Codex home.
_TOKEN_KEYS = ("input_tokens", "cached_input_tokens", "output_tokens", "reasoning_output_tokens", "total_tokens")
_TOKEN_SCAN_BYTES = 16 * 1024 * 1024          # how much of a rollout MTOK reads, at most
_TOKENS_USED = "SELECT tokens_used FROM threads WHERE id=?"
_SCHEMA_FILES = 2000                          # how many generated schema files a probe reads, at most
_SCHEMA_FILE_BYTES = 4 * 1024 * 1024          # and how much of each
_SCHEMA_ARGUMENTS = ("app-server", "generate-json-schema", "--out")
# How long MOPEN waits, from the link being handed over, for the app to take the conversation's writer lock. 30 s by the
# owner's decision of 2026-10-29: measured here (codex-cli 0.165.0-alpha.1.2, this PC) the Codex window came forward 7.1 s
# after the link and the app took the lock 13.4 s after it.
_MOPEN_SECONDS = 30.0
_MOPEN_POLL_SECONDS = 0.3                     # and how often the lock's holder count is read meanwhile (a read is ~0.5 s)
_MAL_SECONDS = 600.0                          # how long MAL follows the account while the person signs out and in
_MAL_POLL_SECONDS = 2.0
_MWAKE_SECONDS = 180                          # the wake timer MWAKE sets, from when it starts
_MWAKE_BOUND = 900                            # how long it waits for that timer, at most
_MWAKE_SLEPT = 60                             # how long the PC must have slept for the wake to count
_MWAKE_LATE = 120                             # and how soon after the timer it must have woken
# The Stop hook input's keys MHK looks for, by their letters alone (case and separators set aside). Membership only;
# no word of the schema is recorded.
_HOOK_INPUT_KEYS = ("session_id", "turn_id", "hook_event_name", "transcript_path", "stop_hook_active")


def _letters(word) -> str:
    return "".join(character for character in word.lower() if character.isalnum()) if isinstance(word, str) else ""


def _schema_documents(folder) -> list:
    """The JSON documents a schema generation wrote under `folder`, each a (file stem, document) pair: at most
    _SCHEMA_FILES files of at most _SCHEMA_FILE_BYTES, a link never followed, anything unreadable passed over."""
    import json
    found = []
    for path in sorted(Path(folder).rglob("*.json"))[:_SCHEMA_FILES]:
        try:
            if path.is_symlink() or path.stat().st_size > _SCHEMA_FILE_BYTES:
                continue
            found.append((path.stem, json.loads(path.read_text(encoding="utf-8"))))
        except (OSError, ValueError, UnicodeError):
            continue
    return found


def _definitions(documents):
    """Every (name, schema) the documents define: each file as its stem, and each entry of its definitions."""
    for stem, document in documents:
        if not isinstance(document, dict):
            continue
        yield stem, document
        for key in ("definitions", "$defs"):
            table = document.get(key)
            if isinstance(table, dict):
                for name, schema in table.items():
                    if isinstance(schema, dict):
                        yield name, schema


def _enum_words(schema) -> set:
    """The words a schema's value may be: its enum, or its alternatives' consts and enums - by their letters."""
    words = set()
    if not isinstance(schema, dict):
        return words
    for word in schema.get("enum") or ():
        words.add(_letters(word))
    if "const" in schema:
        words.add(_letters(schema["const"]))
    for key in ("oneOf", "anyOf"):
        for item in schema.get(key) or ():
            words |= _enum_words(item)
    return words - {""}


def _strings(value):
    """Every string in a JSON value, keys and values alike."""
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for key, item in value.items():
            yield key
            yield from _strings(item)
    elif isinstance(value, list):
        for item in value:
            yield from _strings(item)


def _generated_schema(ctx, scratch):
    """The documents Codex's own schema generation wrote, run on a scratch Codex home inside `scratch` - [] where it
    could not be run or wrote nothing."""
    home, out = scratch / "codex-home", scratch / "schema"
    home.mkdir(exist_ok=True)
    out.mkdir(exist_ok=True)
    if ctx.scratch_cli(home, _SCHEMA_ARGUMENTS + (str(out),)) is None:
        return []
    return _schema_documents(out)


def _token_events(path):
    """(how many token_count events with totals the rollout at `path` holds, whether every one has the five kinds as
    whole numbers, whether the totals never decreased, the last total) - the first _TOKEN_SCAN_BYTES read, numbers
    alone kept."""
    import json
    with path.open("rb") as stream:
        data = stream.read(_TOKEN_SCAN_BYTES)
    count, keyed, monotone, last = 0, True, True, None
    for line in data.split(b"\n"):
        if b'"token_count"' not in line:
            continue
        try:
            event = json.loads(line.decode("utf-8"))
        except (ValueError, UnicodeError):
            continue
        payload = event.get("payload") if isinstance(event, dict) else None
        info = payload.get("info") if isinstance(payload, dict) and payload.get("type") == "token_count" else None
        totals = info.get("total_token_usage") if isinstance(info, dict) else None
        if not isinstance(totals, dict):
            continue
        count += 1
        keyed = keyed and all(type(totals.get(key)) is int for key in _TOKEN_KEYS)
        total = totals.get("total_tokens")
        if type(total) is int:
            monotone = monotone and (last is None or total >= last)
            last = total
    return count, keyed and count > 0, monotone, last


def _tokens_used(home, thread):
    """(whether the history's `threads` has tokens_used to read, the conversation's value there or None)."""
    import sqlite3
    from .codex.turns import TurnsUnavailable, connect
    try:
        connection = connect(home, "state", {"threads": frozenset({"id", "tokens_used"})})
    except TurnsUnavailable:
        return False, None
    try:
        row = connection.execute(_TOKENS_USED, (thread,)).fetchone()
    except sqlite3.Error:
        row = None
    finally:
        connection.close()
    return True, (row[0] if row is not None and type(row[0]) is int else None)


def _mtok(ctx):
    """Per-day token analytics (usage_analytics): the owner names a throwaway conversation with at least two finished
    turns. Its rollout's token_count events are read - how many carry totals, whether each has the five kinds as whole
    numbers, whether the totals never decrease - and the history's tokens_used for it compared with the last total; and
    Codex's own generated schema (on a scratch Codex home) is searched for a thread token read. Numbers are compared,
    never recorded. Pass where the keys are there and the totals never decrease, over two counts at least."""
    import shutil
    import tempfile
    from .codex import sessions
    home = getattr(ctx.backend, "codex_home", None)
    if not ctx.thread_given or home is None:
        return _blocked("name a throwaway conversation with at least two finished turns", rollout_read=False)
    try:
        path = sessions.Origins(home).rollout(ctx.probe_thread)
        count, keyed, monotone, last = _token_events(path) if path is not None else (0, False, True, None)
    except Exception:
        path, count, keyed, monotone, last = None, 0, False, True, None
    column, used = _tokens_used(home, ctx.probe_thread)
    scratch = Path(tempfile.mkdtemp(prefix="car-mtok-"))
    try:
        documents = _generated_schema(ctx, scratch)
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    methods = {text for _stem, document in documents for text in _strings(document) if text.startswith("thread/")}
    observed = {"rollout_read": path is not None, "token_events": count, "keys_present": keyed,
                "totals_monotone": monotone, "tokens_used_column": column,
                "tokens_used_matches": column and used is not None and used == last,
                "schema_read": bool(documents),
                "thread_token_read_listed": any("token" in method.lower() for method in methods)}
    if path is None or count < 2:
        return _blocked("the conversation's rollout holds fewer than two token counts: finish two turns in it, then "
                        "run mtok again", **observed)
    if keyed and monotone:
        return Verdict.PASS, observed, None
    return Verdict.FAIL, observed, "the token counts lack a kind or their totals decreased"


def _loaded_bucket(seconds) -> str:
    """How long a load took, as a bucket and never the number: under 2 s, 2 to 10, 10 to 20, 20 to 30 (MOPEN's limit);
    `never` where it did not happen."""
    if seconds is None:
        return str(ObservedWord.NEVER)
    if seconds < 2:
        return str(ObservedWord.UNDER_2S)
    if seconds <= 10:
        return str(ObservedWord.S2_TO_10)
    return str(ObservedWord.S10_TO_20 if seconds <= 20 else ObservedWord.S20_TO_30)


def _mopen(ctx):
    """Opening a conversation for a message to be sent (open_to_send): the owner names a throwaway conversation the app
    does not hold. The load is TIMED by the writer lock's holder count alone - Restart Manager, about half a second a
    read on codex-cli 0.165 (the full look, core's identity pairing and loaded check, takes about 15 s and would swallow
    the very time measured; the first run, 2026-10-29, could not say "under ten" for that reason). The harness reads
    the count before (the same fast read) and stops if anything holds the lock; opens the conversation's link once
    (codex_link.open_in_codex, one of the run's hands); and reads the count every _MOPEN_POLL_SECONDS from the moment
    the link is handed over, for up to _MOPEN_SECONDS. When the count first reaches one or more it records that time as a
    bucket and checks ONCE, with core's identity pairing and loaded check (`_look`), that the holder is the app; a
    holder that is not stays with the person. It opens no session and calls no method. Not held within the limit is a
    fail; held by the app within it, whether the Codex window came to the front is the person's to confirm."""
    if not ctx.thread_given:
        return _blocked("name a throwaway conversation the app does not hold", holders_read=False)
    running = _app_running(ctx)
    before = _lock_users(ctx, ctx.probe_thread)
    if before is None:
        return _blocked("who holds the conversation could not be read", holders_read=False)
    if before:
        return _blocked("something holds the throwaway conversation: quit and reopen the Codex app without opening "
                        "it, then run mopen again", holders_read=True, held_before=True, holders=before)
    began = time.monotonic()
    opened = ctx.open_link(ctx.probe_thread)
    loaded, holders, read = None, 0, False
    while opened:
        count = _lock_users(ctx, ctx.probe_thread)
        if count is not None:
            read, holders = True, count
        if count:
            loaded = time.monotonic() - began
            break
        if time.monotonic() - began >= _MOPEN_SECONDS:
            break
        time.sleep(_MOPEN_POLL_SECONDS)
    by_app = (_look(ctx, ctx.probe_thread)[0] if loaded is not None else False)
    observed = {"holders_read": read or not opened, "held_before": False, "codex_running": running,
                "link_opened": opened, "loaded_by_app": bool(by_app), "holders": holders,
                "loaded_seconds": _loaded_bucket(loaded)}
    if not opened:
        return _blocked("the conversation's link could not be handed to Windows", **observed)
    if loaded is None:
        return Verdict.FAIL, observed, "no process held the conversation within the limit of its link being opened"
    if not by_app:
        return _blocked("a process took the conversation's lock but core's check does not find it to be the app: look "
                        "at the Codex app, then set the verdict", **observed)
    return _blocked("the app held it within the limit: confirm whether the Codex window came to the front, then set the "
                    "verdict", **observed)


def _account(reply):
    """(whether account/read names a signed-in account - None where it did not answer as one - and its plan word)."""
    if not isinstance(reply, dict) or "account" not in reply:
        return None, None
    account = reply.get("account")
    if not isinstance(account, dict):
        return False, None
    plan = account.get("planType", account.get("plan_type"))
    if not isinstance(plan, str):
        return True, None
    return True, plan.lower() if plan.lower() in {str(word) for word in PlanWord} else str(PlanWord.OTHER)


def _mal_read(ctx):
    """One account/read on a session opened for it alone and closed after it (MAL, v0.6.20): (whether one is signed in -
    None where Codex did not answer as one - and its plan word), or None where the read could not be made. A running
    app-server never reads the sign-in from disk again on account/read (2026-11-01: MAL's one server answered "signed
    in" for four minutes after `codex logout` had removed it), so each look is a new server - as the account card's
    own read is (codex/account.read). account/read's one parameter, refreshToken, is never sent: it asks Codex to
    refresh the person's tokens, a write, and still reads no sign-in made outside it."""
    try:
        with ctx.open() as session:
            return _account(session.call("account/read", {}))
    except (AdapterError, SessionRefused, OSError):
        return None


def _mal(ctx):
    """An account switch made outside the app (account_switch): with the app open and signed in, the measurement session
    runs `codex logout` and then `codex login` with the app's own engine, and the person signs in in the browser with
    their own account - never with the app's own sign-in buttons. The harness reads the account (account/read: whether
    one is signed in, and its plan word - never the address) before, then every _MAL_POLL_SECONDS for up to
    _MAL_SECONDS (ten minutes: a browser sign-in only just fitted five on 2026-11-01), each time on a fresh session,
    and records whether it saw the sign-out and the sign-in after it, and how many looks were made and failed. That the
    running app shows the new sign-in without a restart is the person's to confirm."""
    with ctx.open() as session:
        present, plan = _account(session.call("account/read", {}))
    if not present:
        return _blocked("sign in to Codex first, then run mal again", account_read=present is not None,
                        signed_in_before=False, fresh_session_each_read=True)
    out = back = False
    after = None
    reads = failed = 0
    deadline = time.monotonic() + _MAL_SECONDS
    while time.monotonic() < deadline:
        time.sleep(_MAL_POLL_SECONDS)
        found = _mal_read(ctx)
        reads += 1
        if found is None:
            failed += 1
            continue
        now, word = found
        if now is False:
            out = True
        elif now and out:
            back, after = True, word
            break
    observed = {"account_read": True, "signed_in_before": True, "plan_before": plan, "signed_out_seen": out,
                "signed_in_again_seen": back, "plan_after": after, "fresh_session_each_read": True,
                "reads": reads, "reads_failed": failed}
    return _blocked("with the app open and signed in, run `codex logout` and then `codex login` with the app's own "
                    "engine (the codex.exe in the app's bin folder under LOCALAPPDATA, never a codex on PATH) within "
                    "ten minutes of starting this; the person signs in in the browser only and never with the app's "
                    "own sign-in buttons; confirm the running app shows the new sign-in without a restart, then set "
                    "the verdict", **observed)


def _malr(ctx):
    """The account switch's route as the product makes it (account_switch's button, v0.6.20 final, in place of MAL): with
    the app open and signed in, the measurement session runs `codex logout` and then `codex login` with the app's own
    engine, and the person signs in in the browser - as MAL. The harness reads the account first, then follows it on a
    fresh session every _MAL_POLL_SECONDS for up to _MAL_SECONDS until it has seen the sign-out and the sign-in after it;
    then - where no turn runs and nothing is queued in Codex (codex/restart.busy, read-only) - it restarts the Codex app
    exactly as the card's Restart does (codex/restart.restart, the run's `codex_restart` hand: Windows' request to close
    the app's main process, its end only if that did not end it, the app's own link to the newest conversation handed
    to Windows, the app waited for) and reads the account afresh. It records how the app ended, what the restart came to,
    and whether a fresh read finds the account signed in - never the address. That the restarted app shows the new
    account without its own sign-in page is the person's to confirm.

    FAIL: the product's route did not end the app, or did not start it again. Blocked otherwise, for the person to see."""
    with ctx.open() as session:
        present, plan = _account(session.call("account/read", {}))
    observed = {"account_read": present is not None, "signed_in_before": bool(present), "plan_before": plan,
                "signed_out_seen": False, "signed_in_again_seen": False, "plan_after": None,
                "fresh_session_each_read": True, "reads": 0, "reads_failed": 0, "busy_turn_running": None,
                "busy_queued": None, "busy_unknown": None, "restart_outcome": None, "codex_ended_by": None, "signed_in_after_restart": None,
                "plan_after_restart": None}
    if not present:
        return _blocked("sign in to Codex first, then run malr again", **observed)
    out = back = False
    deadline = time.monotonic() + _MAL_SECONDS
    while time.monotonic() < deadline:
        time.sleep(_MAL_POLL_SECONDS)
        found = _mal_read(ctx)
        observed["reads"] += 1
        if found is None:
            observed["reads_failed"] += 1
            continue
        now, word = found
        if now is False:
            out = True
        elif now and out:
            back = True
            observed["plan_after"] = word
            break
    observed.update({"signed_out_seen": out, "signed_in_again_seen": back})
    if not back:
        return _blocked("run `codex logout` and then `codex login` with the app's own engine within ten minutes of "
                        "starting malr, and sign in in the browser; then run malr again", **observed)
    after = {}

    def read():
        found = _mal_read(ctx)
        if found is None:
            return {"present": None}
        after.update(present=found[0], plan=found[1])
        return {"present": found[0]}
    answered = ctx._hand("codex_restart", getattr(ctx.backend, "codex_home", None), read)
    answered = answered if isinstance(answered, dict) else {}
    from .codex import restart as restarts
    busy = [word for word in answered.get("busy") or () if word in (restarts.TURN_RUNNING, restarts.QUEUED,
                                                                     restarts.UNKNOWN, restarts.RECOVERY)]
    outcome = answered.get("outcome")
    observed.update({"busy_turn_running": restarts.TURN_RUNNING in busy, "busy_queued": restarts.QUEUED in busy,
                     "busy_unknown": restarts.UNKNOWN in busy,
                     "restart_outcome": outcome if outcome in restarts.OUTCOMES else None,
                     "codex_ended_by": answered.get("how") if answered.get("how") in ("closed", "ended") else None,
                     "signed_in_after_restart": after.get("present"), "plan_after_restart": after.get("plan")})
    if busy:
        return _blocked("a turn ran, something was queued in Codex or that could not be read, so Codex was not "
                        "restarted: let it finish, then run malr again", **observed)
    if outcome in ("not_ended", "not_started"):
        return (Verdict.FAIL, observed, "the product's restart did not end the Codex app" if outcome == "not_ended"
                else "the product's restart ended the Codex app but did not start it again")
    if outcome not in ("restarted", "restarted_signed_out"):
        return _blocked("the Codex app was not running, or could not be told apart, so it was not restarted: open the "
                        "Codex app, signed in, and run malr again", **observed)
    return _blocked("confirm the restarted Codex app shows the new account (Settings > Account) without its own sign-in "
                    "page, then set the verdict", **observed)


def _power_source(on_battery) -> str:
    if on_battery is None:
        return str(ObservedWord.UNKNOWN)
    return str(ObservedWord.BATTERY if on_battery else ObservedWord.AC)


def _kept(found, key, kind):
    value = found.get(key)
    return value if type(value) is kind else None


def _mwake(ctx):
    """Waking this PC for a reset (wake_for_reset): the harness reads - never writes - whether wake timers are allowed
    on mains and on battery (the active power plan's Allow wake timers: 0 off, 1 on, 2 important ones only), what powers
    the PC now, whether it has a lid and whether it sleeps in Modern Standby; then it sets one wake timer _MWAKE_SECONDS
    on (a waitable timer with resume) and waits for it while the person puts the PC to sleep. Its own process notes how
    long the PC slept and how late after the timer it woke. Pass where it slept and woke within _MWAKE_LATE seconds of
    the timer."""
    power = ctx.power_look()
    woke = ctx.wake_after(_MWAKE_SECONDS, _MWAKE_BOUND)
    slept, late = woke.get("slept_seconds"), woke.get("late_seconds")
    asleep = type(slept) in (int, float) and slept >= _MWAKE_SLEPT
    fired = woke.get("fired") is True
    observed = {"wake_timers_ac": _kept(power, "wake_ac", int), "wake_timers_dc": _kept(power, "wake_dc", int),
                "power_source": _power_source(_kept(power, "on_battery", bool)),
                "modern_standby": _kept(power, "modern_standby", bool), "lid_present": _kept(power, "lid_present", bool),
                "timer_set": woke.get("set") is True, "timer_fired": fired, "slept": asleep,
                "woke_on_time": fired and asleep and type(late) in (int, float) and late <= _MWAKE_LATE}
    if not observed["timer_set"]:
        return _blocked("the wake timer could not be set", **observed)
    if not asleep:
        return _blocked("put the PC to sleep within three minutes of starting this, then run mwake again", **observed)
    if observed["woke_on_time"]:
        return Verdict.PASS, observed, None
    return Verdict.FAIL, observed, "the PC slept and did not wake within two minutes of its wake timer"


def _feature(text, name):
    """(whether `codex features list` lists `name`, whether it is on - None where its line says neither)."""
    if not isinstance(text, str):
        return False, None
    words = autocheck.feature_words(text, name)
    if words is None:
        return False, None
    states = {word.lower() for word in words}
    if states & {"true", "enabled", "on", "yes"}:
        return True, True
    if states & {"false", "disabled", "off", "no"}:
        return True, False
    return True, None


def _hook_words(documents) -> dict:
    """What Codex's generated schema says of hooks, as counts and memberships: the hook event names and whether Stop is
    one, the hook sources and whether a plugin is one, the Stop hook input's keys and which of _HOOK_INPUT_KEYS it has,
    and the decision words its output takes and whether block is one."""
    events, sources, keys, decisions = set(), set(), set(), set()
    for name, schema in _definitions(documents):
        letters = _letters(name)
        properties = schema.get("properties")
        properties = properties if isinstance(properties, dict) else {}
        if letters == "hookeventname":
            events |= _enum_words(schema)
        elif letters == "hooksource":
            sources |= _enum_words(schema)
        elif "stop" in letters and ("input" in letters or "payload" in letters):
            keys |= {_letters(key) for key in properties}
        elif "stop" in letters and "output" in letters:
            decisions |= _enum_words(properties.get("decision"))
    found = {"hook_event_names": len(events), "stop_event": "stop" in events, "hook_sources": len(sources),
             "plugin_source": "plugin" in sources, "stop_input_keys": len(keys),
             "decision_words": len(decisions), "decision_block": "block" in decisions}
    found.update({"input_" + key: _letters(key) in keys for key in _HOOK_INPUT_KEYS})
    return found


def _mhk(ctx):
    """The Stop hook's declaration (stop_hook_continuation), with Codex closed and nothing of the person's touched: on a
    scratch Codex home the harness makes and removes, `codex features list` (is plugin_hooks there, and on) and Codex's
    own generated schema (`codex app-server generate-json-schema`): the hook event names, the hook sources, the Stop
    hook input's keys and its output's decision words - counts and memberships, never a word of the schema. Pass where
    plugin hooks are a feature and Stop is one of their events."""
    import shutil
    import tempfile
    scratch = Path(tempfile.mkdtemp(prefix="car-mhk-"))
    try:
        documents = _generated_schema(ctx, scratch)
        features = ctx.scratch_cli(scratch / "codex-home", ("features", "list"))
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    listed, on = _feature(features, "plugin_hooks")
    observed = dict({"features_read": features is not None, "plugin_hooks_listed": listed, "plugin_hooks_on": on,
                     "schema_read": bool(documents), "scratch_home": True}, **_hook_words(documents))
    if features is None or not documents:
        return _blocked("the engine could not be run on a scratch Codex home: check the Codex in force, then run mhk "
                        "again", **observed)
    if listed and observed["stop_event"]:
        return Verdict.PASS, observed, None
    return Verdict.FAIL, observed, "plugin hooks are not a feature, or Stop is not one of their events"


def _m4b(ctx):
    """A block from this edition's Stop hook (stop_hook_continuation's M4B, D-stop-hook.md), run by the person on a
    throwaway with the capability on - its declaration is written only then (control/hookplugin.py). The harness reads
    whether our declaration stands, whether the hooks Codex lists can be read and whether one of them runs our
    launcher - booleans only, no command or path recorded; that a failed turn's block continued it, where the history
    keeps the reason, that no console window appeared and that the trust prompt appeared once is the person's to see."""
    with ctx.open() as session:
        hooks = session.call("hooks/list", {"cwds": []})
    ours = ctx.stop_hook()
    commands = {command for command in (ours.get("commands") or ()) if isinstance(command, str)}
    observed = {"hooks_listed": isinstance(hooks, (dict, list)), "declared": ours.get("declared") is True,
                "ours_listed": bool(commands) and any(word in commands for word in _strings(hooks))}
    if not observed["declared"]:
        return _blocked("turn Continue inside the turn on in a throwaway installation, so its Stop hook is declared, "
                        "then run m4b again", **observed)
    return _blocked("with this edition's Stop hook declared, fail a turn: confirm the hook's block continued the turn, "
                    "where the history keeps its reason, that no console window appeared and the trust prompt appeared "
                    "once, then set the verdict", **observed)


# MANCHOR (v0.6.20): the two reads that tell an idle window from a running one stand this far apart, and how close to
# five hours after the request its reset must be.
_MANCHOR_GAP = 20
_MANCHOR_EARLY, _MANCHOR_LATE = 300, 60


def _manchor_read(session):
    """One usage read as window_anchor keeps it: {"at", "windows"}."""
    return {"at": time.time(), "windows": credits.parse(session.call(credits.READ, {}))["windows"]}


def _manchor(ctx):
    """Starting an idle 5-hour window early (window_anchor, v0.6.20): two usage reads _MANCHOR_GAP apart must show the
    window idle (0 %, its reset ~5 h ahead and moving with the clock); then the capability's own request runs once
    from a new empty folder (`anchor_request`), and two more reads show whether the window now runs with its reset
    about five hours after the request. What the harness cannot see is the person's: Codex's /usage showing that reset,
    and no new conversation in the app's list.

    How the owner runs it: with the 5-hour window idle (no Codex use for five hours, or since its reset), `measure
    manchor`; then look at /usage and the sidebar, and record with `measure-verdict manchor pass as_expected`."""
    from .engine import anchor
    with ctx.open() as session:
        first = _manchor_read(session)
        time.sleep(_MANCHOR_GAP)
        second = _manchor_read(session)
    found = anchor.judge(first, second)
    observed = {"windows_read": first["windows"] is not None and second["windows"] is not None,
                "idle_before": found == anchor.IDLE}
    if found != anchor.IDLE:
        return _blocked("wait until the 5-hour window is idle - no Codex use since its reset - then run manchor "
                        "again", **observed)
    asked_at = time.time()
    ran = ctx.anchor_request()
    with ctx.open() as session:
        after = _manchor_read(session)
        time.sleep(_MANCHOR_GAP)
        later = _manchor_read(session)
    five, _weekly = anchor.windows_of(later["windows"])
    reset = five.get("reset_at") if five is not None else None
    near = (type(reset) is int
            and asked_at + anchor.WINDOW_SECONDS - _MANCHOR_EARLY <= reset <= asked_at + anchor.WINDOW_SECONDS + _MANCHOR_LATE)
    observed.update({"request_exit_zero": ran.get("code") == 0,
                     "window_started": anchor.judge(after, later) == anchor.RUNNING,
                     "reset_near_five_hours": near,
                     "folder_empty_after": ran.get("folder_empty_after") is True})
    for key in ("input", "cached", "output"):
        value = ran.get(key)
        observed[key + "_tokens"] = value if type(value) is int else None
    if not (observed["request_exit_zero"] and observed["window_started"] and observed["reset_near_five_hours"]):
        return Verdict.FAIL, observed, "the request did not start the idle 5-hour window with its reset five hours on"
    return _blocked("confirm in Codex's /usage that the 5-hour reset is five hours after the request, and that the "
                    "app's list has no new conversation, then set the verdict", **observed)


# --------------------------------------------------------------------------- v0.6.20 (issue #50)
# Two probes the measurement session runs before an image in a scheduled message and a direct steer send are built
# (plans/v0619-design/D-issue50.md). Neither is run by an agent. Each is content-free: booleans, counts and the code of
# a refusal, never a path, an id, a picture or anything a turn said; what only a person can see in the Codex app is
# left to them, the verdict blocked.
_SAMPLE_MIMG_CLIENT_IDS = ("00000000-0000-7000-8000-00000000000b", "00000000-0000-7000-8000-00000000000c")
_SAMPLE_MSTEER_CLIENT_ID = "00000000-0000-7000-8000-00000000000d"
# One half-transparent red pixel (RGBA 255, 0, 0, 127) as a PNG: the picture MIMG queues. Nothing in it says anything.
_MIMG_PNG_BASE64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
_MIMG_IMAGE_TYPES = ("image", "localImage")
_MIMG_UNDER = 1024                              # how far under images.MOST_BYTES MIMG's last picture is
# MSTEER's words: one short, harmless line for the running turn to take in. What the turn answers is never read.
_MSTEER_TEXT = "Also end your reply with the single word: ok."
_SAMPLE_MSTEER2_CLIENT_ID = "00000000-0000-7000-8000-00000000000e"
# What codex/ipc.steer_turn answers, by what it means for MSTEER2: the steer was accepted; the answer did not come or the
# pipe failed after the request may have been written (the line may be in the turn); the app answered no; no app or no
# client holding the conversation (nothing was written).
_IPC_STEERED = "steered"
_IPC_UNCERTAIN = ("unconfirmed", "broken")
_IPC_REFUSED = ("refused", "version_mismatch")
_MSTEER_LOOK_SECONDS = 10.0                   # how long MSTEER looks in the history for its client id after an accept
_MSTEER_POLL_SECONDS = 0.5


def _queued_images(added) -> tuple:
    """(how many input items the queued submission Codex answered with holds, whether one is an image) - kinds only."""
    submission = added.get("queuedSubmission") if isinstance(added, dict) else None
    items = submission.get("input") if isinstance(submission, dict) else None
    if not isinstance(items, list):
        return 0, False
    return len(items), any(isinstance(item, dict) and item.get("type") in _MIMG_IMAGE_TYPES for item in items)


def _mimg_pictures(folder) -> list:
    """The pictures MIMG sends, written into `folder` (the harness's own scratch folder, never a person's file): as many
    as a message may hold (images.MOST_IMAGES), each the one half-transparent red pixel, the last one made just under
    images.MOST_BYTES by an ancillary chunk Codex and any reader skip - a valid PNG all the same - so the measurement
    proves the bounds the product allows (v0.6.22)."""
    import base64
    import struct
    import zlib
    from . import images
    pixel = base64.b64decode(_MIMG_PNG_BASE64)
    end = pixel.rindex(b"IEND") - 4
    pad = images.MOST_BYTES - _MIMG_UNDER - len(pixel) - 12
    body = b"\0" * pad
    chunk = struct.pack(">I", pad) + b"caRp" + body + struct.pack(">I", zlib.crc32(b"caRp" + body) & 0xFFFFFFFF)
    found = []
    for index in range(1, images.MOST_IMAGES + 1):
        path = folder / ("sample-%d.png" % index)
        path.write_bytes(pixel if index < images.MOST_IMAGES else pixel[:end] + chunk + pixel[end:])
        found.append(path)
    return found


def _queued_image_count(added) -> int:
    """How many of the queued submission's input items Codex answered with are images - a count only."""
    submission = added.get("queuedSubmission") if isinstance(added, dict) else None
    items = submission.get("input") if isinstance(submission, dict) else None
    return sum(1 for item in items if isinstance(item, dict) and item.get("type") in _MIMG_IMAGE_TYPES) \
        if isinstance(items, list) else 0


def _mimg(ctx):
    """An image in a scheduled message (image_attachments): the owner names a throwaway conversation the app holds, idle.
    As many pictures as a message may hold (images.MOST_IMAGES), the harness's own one-pixel PNG written into a scratch
    folder of its own, the last one just under images.MOST_BYTES (_mimg_pictures), with one short line of words, are
    added to the conversation's queue in one message under a client id of no one's (thread/queue/add, MC1's call) as
    local image files - the copies of pictures the product would keep until delivery. It records how many pictures were
    sent and how many the queued submission holds (counts and booleans only). Codex refusing that shape (a coded answer,
    so nothing was queued) is followed by the same message with the pictures as data addresses, once; an answer that did not come is not
    followed by anything - the add is never repeated. Then, as MC1 does, the queue until the app takes the item, the
    history for a turn within ten seconds and for the client id on the person's message. The scratch folder is removed
    when the run ends. That the message showed in Codex as the person's own with every picture in it is what the person
    watching confirms."""
    if not ctx.thread_given:
        return _blocked("name a throwaway conversation the app holds, idle", add_calls=0)
    import base64
    import shutil
    import tempfile
    scratch = Path(tempfile.mkdtemp(prefix="car-mimg-"))
    try:
        pictures = _mimg_pictures(scratch)
        shapes = (("local_image", [{"type": "localImage", "path": str(picture)} for picture in pictures]),
                  ("data_address", [{"type": "image", "url": "data:image/png;base64,"
                                     + base64.b64encode(picture.read_bytes()).decode("ascii")} for picture in pictures]))
        observed = {"add_calls": 0, "pictures_sent": len(pictures)}
        taken_id = None
        with ctx.open() as session:
            for (name, sent), client_id in zip(shapes, _SAMPLE_MIMG_CLIENT_IDS):
                observed["add_calls"] += 1
                try:
                    added = session.call("thread/queue/add", {
                        "threadId": ctx.probe_thread, "clientUserMessageId": client_id,
                        "input": [{"type": "text", "text": _M2B_PROMPT}] + sent})
                except AdapterError as exc:
                    observed[name + "_accepted"] = False
                    if not hasattr(exc, "method"):
                        # No answer came: it may be queued. Nothing is sent again; the person looks in Codex.
                        observed["add_answer_uncertain"] = True
                        return _blocked("the answer to the add did not come: look in Codex whether the message is "
                                        "queued or shown - it was not added again - and remove it from the queue "
                                        "yourself if it is there; then run mimg again", **observed)
                    observed[name + "_refusal_code"] = exc.code
                    continue
                if isinstance(added, dict) and added.get(OVERSIZE) is True:
                    # v0.6.22: an answer too large to keep (the pictures echoed inline) is an answer all the same - the
                    # add was accepted; what the submission holds is not known, and the history proves the rest.
                    observed.update({name + "_accepted": True, "add_answer_oversize": True})
                    taken_id = client_id
                    break
                count, kept = _queued_images(added)
                held = _queued_image_count(added)
                observed.update({name + "_accepted": True, "queued_input_items": count, "queued_keeps_image": kept,
                                 "queued_images": held, "queued_keeps_all": held == len(pictures)})
                taken_id = client_id
                break
            if taken_id is None:
                return (Verdict.FAIL, observed,
                        "Codex refused the message with %d pictures in both shapes, as local files and as data "
                        "addresses" % len(pictures))
            began = time.monotonic()
            taken = _await_taken(session, ctx.probe_thread, taken_id, _MC1_QUEUE_SECONDS)
        waited = time.monotonic() - began
        started = False
        deadline = time.monotonic() + _MC1_START_SECONDS
        while taken:
            try:
                started = _latest_kinds(ctx)[0] in ("inProgress", "completed")
            except Exception:
                started = False
            if started or time.monotonic() >= deadline:
                break
            time.sleep(_M2B_POLL_SECONDS)
        observed.update({"taken": taken, "taken_seconds": _seconds(waited), "turn_started": started,
                         "client_id_on_user_item": _client_recorded(ctx, taken_id)})
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    return _blocked("confirm the message showed in Codex at once as your own, with all %d pictures in it (each one "
                    "half-transparent red pixel) and its line of words," % len(pictures)
                    + " nothing marked it as sent by a program, and the turn ran as one you typed, "
                    "then set the verdict; if it was not taken, remove it from the conversation's queue in Codex",
                    **observed)


def _running_turn(ctx, turns):
    """`(the latest turn of the probe's conversation, None)` when Codex's history says it is running, else
    `(None, the probe's blocked result)`. The history is Codex's own database, read only."""
    home = getattr(ctx.backend, "codex_home", None)
    try:
        running = turns.Turns(home).latest(ctx.probe_thread) if home is not None else None
    except Exception:
        return None, _blocked("the history could not be read", history_read=False, steer_calls=0)
    if running is None or running.status != "inProgress":
        return None, _blocked("start a long turn in the throwaway conversation in the Codex app and run again while it "
                              "runs", history_read=True, turn_in_progress=False, steer_calls=0)
    return running, None


def _msteer2(ctx):
    """A direct steer send through the Desktop's own IPC pipe (steer_send_mode, after MSTEER failed from our own
    app-server session): the owner names a throwaway conversation the app holds with a long turn running. The harness
    reads the conversation's latest turn from Codex's history and goes on only if it is running; it records whether the
    app holds the conversation (core's loaded check and Restart Manager), then makes ONE steer over the pipe
    (codex/ipc.steer_turn: initialize, the owner of the conversation, thread-follower-steer-turn to that owner) with one
    short line under a client id of no one's. The pipe's steer names no turn, so the history is read again afterwards: the
    latest turn must be the one that was running, and the client id on a person's message. A word that says the app
    refused, or that no app or owner was there, is a fail or a precondition left to the person; a request that may have been
    written with no answer is recorded as uncertain and is NEVER made again. That the line showed in the running turn as the
    person's own, once, with no new turn, is what the person watching confirms. `steer_calls` is 1 on every path that
    reached the pipe, 0 on every other."""
    if not ctx.thread_given:
        return _blocked("name a throwaway conversation the app holds with a long turn running", steer_calls=0)
    from .codex import turns
    running, stop = _running_turn(ctx, turns)
    if stop is not None:
        return stop
    observed = {"history_read": True, "turn_in_progress": True, "steer_calls": 0}
    look = _look(ctx, ctx.probe_thread)
    observed.update({"held_by_app": look[0], "holders": look[1]})
    called, word = ctx.steer_over_ipc(ctx.probe_thread, _MSTEER_TEXT, _SAMPLE_MSTEER2_CLIENT_ID)
    if not called:
        return _blocked("the IPC hand was not wired: run this from the Dashboard's runtime", **observed)
    observed["steer_calls"] = 1
    uncertain = word is None or word in _IPC_UNCERTAIN
    observed.update({"steer_accepted": word == _IPC_STEERED, "answer_uncertain": uncertain,
                     "pipe_reached": word not in ("no_pipe",), "owner_found": word not in ("no_pipe", "no_client"),
                     "app_refused": word in _IPC_REFUSED, "version_mismatch": word == "version_mismatch"})
    if word in _IPC_REFUSED:
        return Verdict.FAIL, observed, "the Desktop's IPC pipe refused the steer for the conversation"
    if uncertain:
        return _blocked("the steer may have been written and no answer came: look in Codex whether the line showed in "
                        "the running turn - it was not sent again - and do not run msteer2 again before you have looked; "
                        "then set the verdict", **observed)
    if word != _IPC_STEERED:
        return _blocked("the Desktop's IPC pipe was not reached or the app does not hold the conversation, and nothing "
                        "was written: start Codex, open the throwaway conversation with its long turn, then run msteer2 "
                        "again", **observed)
    seen = False
    deadline = time.monotonic() + _MSTEER_LOOK_SECONDS
    while True:
        seen = _client_recorded(ctx, _SAMPLE_MSTEER2_CLIENT_ID)
        if seen or time.monotonic() >= deadline:
            break
        time.sleep(_MSTEER_POLL_SECONDS)
    try:
        latest = turns.Turns(getattr(ctx.backend, "codex_home", None)).latest(ctx.probe_thread)
    except Exception:
        latest = None
    observed.update({"client_id_on_user_item": seen,
                     "latest_turn_unchanged": latest is not None and latest.turn_id == running.turn_id})
    return _blocked("confirm the line showed in Codex inside the turn that was running, as your own message, once, with "
                    "no new turn begun by it and nothing else sent, then set the verdict", **observed)


def _msteer(ctx):
    """A direct steer send (steer_send_mode): the owner names a throwaway conversation the app holds with a long turn
    running (for example "count from 1 to 300 with a pause of two seconds between the numbers, using the shell"). The
    harness reads the conversation's latest turn from Codex's history and goes on only if it is running; it looks at
    whether the app holds the conversation (core's loaded check), then calls turn/steer ONCE for that exact turn (expectedTurnId) with one short line of words under a
    client id of no one's, from the supported connection this product has - a one-turn session of its own app server.
    It records whether Codex accepted it or refused it with a code (a refusal is certain: nothing was delivered), and
    for an accept whether the answer names the same turn and whether the history shows the client id on a person's
    message. An answer that did not come is recorded as uncertain and the call is NEVER made again: the person looks in
    Codex whether the line showed in the running turn, and `steer_calls` says how many were made - one, on every path
    that reaches the call. That it showed as the person's own, in the turn that was running and in no other, is what the
    person watching confirms."""
    if not ctx.thread_given:
        return _blocked("name a throwaway conversation the app holds with a long turn running", steer_calls=0)
    from .codex import turns
    home = getattr(ctx.backend, "codex_home", None)
    try:
        running = turns.Turns(home).latest(ctx.probe_thread) if home is not None else None
    except Exception:
        return _blocked("the history could not be read", history_read=False, steer_calls=0)
    if running is None or running.status != "inProgress":
        return _blocked("start a long turn in the throwaway conversation in the Codex app and run msteer again while "
                        "it runs", history_read=True, turn_in_progress=False, steer_calls=0)
    observed = {"history_read": True, "turn_in_progress": True, "steer_calls": 0}
    look = _look(ctx, ctx.probe_thread)
    observed.update({"held_by_app": look[0], "holders": look[1]})
    with ctx.open() as session:
        observed["steer_calls"] = 1
        try:
            answered = session.call("turn/steer", {"threadId": ctx.probe_thread, "expectedTurnId": running.turn_id,
                                                   "input": [{"type": "text", "text": _MSTEER_TEXT}],
                                                   "clientUserMessageId": _SAMPLE_MSTEER_CLIENT_ID})
        except AdapterError as exc:
            if hasattr(exc, "method"):
                observed.update({"steer_accepted": False, "answer_uncertain": False, "refusal_code": exc.code})
                return (Verdict.FAIL, observed,
                        "Codex refused turn/steer for the exact active turn of the conversation")
            observed.update({"steer_accepted": False, "answer_uncertain": True})
            return _blocked("the answer to turn/steer did not come: look in Codex whether the line showed in the "
                            "running turn - it was not sent again - and do not run msteer again before you have "
                            "looked; then set the verdict", **observed)
    sure = isinstance(answered, dict) and isinstance(answered.get("turnId"), str)
    observed.update({"steer_accepted": True, "answer_uncertain": False,
                     "answer_names_same_turn": sure and answered["turnId"] == running.turn_id})
    seen = False
    deadline = time.monotonic() + _MSTEER_LOOK_SECONDS
    while True:
        seen = _client_recorded(ctx, _SAMPLE_MSTEER_CLIENT_ID)
        if seen or time.monotonic() >= deadline:
            break
        time.sleep(_MSTEER_POLL_SECONDS)
    try:
        latest = turns.Turns(home).latest(ctx.probe_thread)
    except Exception:
        latest = None
    observed.update({"client_id_on_user_item": seen,
                     "latest_turn_unchanged": latest is not None and latest.turn_id == running.turn_id})
    return _blocked("confirm the line showed in Codex inside the turn that was running, as your own message, with "
                    "no new turn begun by it and nothing else sent, then set the verdict", **observed)


# MGAVE (v0.6.20): which code a turn records when its model stays at capacity through Codex's own retries.
_MGAVE_DAYS = 90                              # how far back the failed turns are read, by their end
_MGAVE_TURNS = 2000                           # how many failed turns at most, the latest first
_MGAVE_SCAN_BYTES = 4 * 1024 * 1024           # how much of a rollout before a failed turn's end is read first
_MGAVE_FAILED = ("SELECT thread_id, turn_id, error_json, rollout_end_byte_offset FROM thread_turns "
                 "WHERE status='failed' AND completed_at >= ? ORDER BY completed_at DESC LIMIT ?")
_MGAVE_COLUMNS = frozenset({"thread_id", "turn_id", "status", "error_json", "completed_at", "rollout_end_byte_offset"})
_CAPACITY = "serverOverloaded"
_GAVE_UP = "responseTooManyFailedAttempts"


def _code_word(info):
    """The variant a CodexErrorInfo names, in the schema's camelCase - the history writes it so (codexErrorInfo), a
    rollout in snake_case (codex_error_info) - or None. A bare word, or a tagged object's one key; nothing else."""
    if isinstance(info, dict) and len(info) == 1:
        info = next(iter(info))
    if not isinstance(info, str) or not info or len(info) > 64 or not info.replace("_", "").isalnum():
        return None
    head, *rest = info.split("_")
    return head + "".join(part[:1].upper() + part[1:] for part in rest)


def _turn_retries(path, turn_id, end):
    """(how many retries Codex made in the failed turn `turn_id` of the rollout at `path`, the code of the last one or
    None) - its stream_error events, the retries Codex announces before it gives up (an `error` event is the turn's own
    end, never a retry), from the turn's task_started to its own end: its task_complete or turn_aborted, another turn's
    task_started, or the byte `end` where the history says its failure was written (the file's end where the history
    kept no offset, or one past the file). The _MGAVE_SCAN_BYTES before that end are read first, and the whole file up
    to it only where the turn began earlier. None where the turn's task_started is not in the file before that end.
    Only each event's type, turn and code are looked at: never a message, an id kept, or a time."""
    with path.open("rb") as stream:
        size = stream.seek(0, 2)
        stop = end if type(end) is int and 0 < end <= size else size
        start = max(0, stop - _MGAVE_SCAN_BYTES)
        found = _scan_turn(stream, start, stop, turn_id)
        if found is None and start:
            found = _scan_turn(stream, 0, stop, turn_id)
    return found


def _scan_turn(stream, start, stop, turn_id):
    """_turn_retries' read of bytes `start` to `stop` of the open rollout `stream`, a line at a time."""
    import json
    stream.seek(start)
    if start:
        stream.readline()                      # the first may be cut
    retries = None
    while stream.tell() < stop:
        line = stream.readline()
        if not line:
            break
        over = stream.tell() - stop
        if over > 0:
            line = line[:len(line) - over]     # past the turn's end: what is cut there is no event
        if (b'"task_started"' not in line and b'"stream_error"' not in line and b'"task_complete"' not in line
                and b'"turn_aborted"' not in line):
            continue
        try:
            event = json.loads(line.decode("utf-8"))
        except (ValueError, UnicodeError):
            continue
        payload = event.get("payload") if isinstance(event, dict) else None
        if not isinstance(payload, dict) or event.get("type") != "event_msg":
            continue
        kind = payload.get("type")
        if kind == "task_started" and payload.get("turn_id") == turn_id:
            retries = []                       # the turn begins here: only what follows is its own
        elif retries is None:
            continue
        elif kind == "stream_error":
            retries.append(_code_word(payload.get("codex_error_info", payload.get("codexErrorInfo"))))
        elif kind == "task_started" or (kind in ("task_complete", "turn_aborted") and payload.get("turn_id") == turn_id):
            break
    return None if retries is None else (len(retries), (retries[-1] if retries else None))


def _mgave(ctx):
    """Which code a turn records when its model stays at capacity through Codex's own retries (model_fallback beside
    codex_gave_up, v0.6.20). A real overload cannot be made on demand, and Codex's schema offers no read of a past
    turn's retries (thread/read gives a turn's error, never the retries before it; the error notification's willRetry
    is live only), so this reads what a Codex home kept: every failed turn of the history's database in the last
    _MGAVE_DAYS days (at most _MGAVE_TURNS), its recorded code, and in its rollout the stream_error events - Codex's
    retries - before its failure, with the last one's code. Run by the measurement session on the owner's Codex home
    with the owner's yes; read-only. Counts only: never an id, a message, a path or a time.

    Each turn's rollout is looked for where the `threads` row names it, in archived_sessions (an archived
    conversation's), and by name - a split id's `..._A_B.jsonl` has no row (issue #30): sessions.Origins.find. One
    no longer in the Codex home counts in rollouts_missing, one that is there but cannot be read in rollouts_unread
    (v0.6.20 final: the first run left 24 of 30 unread, every one looked for in the sessions folder by its row alone).

    PASS: one failed turn or more whose last retry was for capacity, and every one recorded serverOverloaded. FAIL: one
    recorded responseTooManyFailedAttempts. Blocked: no such turn found - nothing to answer with yet."""
    import json
    import sqlite3
    from .codex import sessions
    from .codex.turns import TurnsUnavailable, connect
    home = getattr(ctx.backend, "codex_home", None)
    if home is None:
        return _blocked("no Codex home to read", history_read=False)
    try:
        connection = connect(home, "history", {"thread_turns": _MGAVE_COLUMNS})
    except TurnsUnavailable:
        return _blocked("the Codex home's history could not be read", history_read=False)
    try:
        rows = connection.execute(_MGAVE_FAILED, (int(time.time()) - _MGAVE_DAYS * 86400, _MGAVE_TURNS)).fetchall()
    except sqlite3.Error:
        rows = None
    finally:
        connection.close()
    if rows is None:
        return _blocked("the Codex home's history could not be read", history_read=False)
    origins = sessions.Origins(home)
    names = None
    found = dict.fromkeys(("overloaded_turns", "gave_up_turns", "overloaded_after_capacity_retries",
                           "overloaded_without_retries", "gave_up_after_capacity_retries",
                           "gave_up_after_other_retries", "gave_up_without_retries", "retries_seen",
                           "rollouts_read", "rollouts_archived", "rollouts_found_by_name", "rollouts_missing",
                           "rollouts_unread", "offsets_missing", "turn_starts_unseen"), 0)
    for thread, turn, raw, end in rows:
        try:
            error = json.loads(raw) if isinstance(raw, str) else None
        except ValueError:
            error = None
        code = _code_word(error.get("codexErrorInfo") if isinstance(error, dict) else None)
        if code not in (_CAPACITY, _GAVE_UP):
            continue
        kind = "overloaded" if code == _CAPACITY else "gave_up"
        found[kind + "_turns"] += 1
        try:
            if names is None:
                names = origins.names()        # one listing of names for every turn, nothing opened
            path, how = origins.find(thread, names)
        except (TurnsUnavailable, OSError, ValueError):
            path, how = None, "unread"
        if path is None:
            found["rollouts_" + ("missing" if how == "missing" else "unread")] += 1
            continue
        if type(end) is not int or end <= 0:
            found["offsets_missing"] += 1
        try:
            read = _turn_retries(path, turn, end)
        except (OSError, ValueError):
            found["rollouts_unread"] += 1
            continue
        found["rollouts_read"] += 1
        if how == "archived":
            found["rollouts_archived"] += 1
        elif how == "name":
            found["rollouts_found_by_name"] += 1
        if read is None:
            found["turn_starts_unseen"] += 1
            continue
        retries, last = read
        found["retries_seen"] += retries
        if not retries:
            found[kind + "_without_retries"] += 1
        elif last == _CAPACITY:
            found[kind + "_after_capacity_retries"] += 1
        elif kind == "gave_up":
            found["gave_up_after_other_retries"] += 1
    observed = dict(found, history_read=True, failed_turns=len(rows), days_read=_MGAVE_DAYS)
    if found["gave_up_after_capacity_retries"]:
        return (Verdict.FAIL, observed, "a turn Codex last retried for capacity recorded responseTooManyFailedAttempts: "
                "model_fallback would also have to answer codex_gave_up's kind there")
    if found["overloaded_after_capacity_retries"]:
        return Verdict.PASS, observed, None
    if found["rollouts_read"] > found["turn_starts_unseen"] and not found["retries_seen"]:
        return _blocked("no rollout read kept a retry before its failed turn: this Codex may not write its retries "
                        "into rollouts, so MGAVE cannot answer from a Codex home", **observed)
    return _blocked("no failed turn whose last retry was for capacity was found in the last ninety days: run mgave again "
                    "after one", **observed)


# A-M8 has no Codex session calls. These are the only agy invocations it makes.
_AM8_COMMANDS = ("--version", "--help")
_AM8_TIMEOUT = 10.0  # The 2026-12-10 sitting measured 0.6–0.8 s per call on agy 1.5.28.


def _strict_utf8(data):
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError:
        return None


def _am8(ctx):
    """Read the Windows CLI's version and help after checking the supplied binary pin."""
    if not ctx.agy_path:
        return _blocked("provide the absolute path to agy")
    path = Path(ctx.agy_path)
    if not path.is_absolute():
        return _blocked("the path to agy must be absolute")
    digest = ctx.agy_sha256
    if not isinstance(digest, str) or not re.fullmatch(r"[0-9a-fA-F]{64}", digest):
        return _blocked("provide the expected SHA-256 digest of agy")
    try:
        with path.open("rb") as binary:
            actual = hashlib.file_digest(binary, "sha256").hexdigest()
    except FileNotFoundError:
        return _blocked("agy is missing at the supplied path")
    except (OSError, ValueError):
        return _blocked("agy could not be read to verify its SHA-256 digest")
    if actual != digest.lower():
        return _blocked("agy does not match the expected SHA-256 digest")

    results = []
    for command in _AM8_COMMANDS:
        try:
            done = subprocess.run([str(path), command], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, shell=False, creationflags=NO_WINDOW, timeout=_AM8_TIMEOUT)
        except subprocess.TimeoutExpired:
            results.append((False, None, None))
        except OSError:
            return _blocked("agy could not start for " + command)
        else:
            results.append((done.returncode == 0, _strict_utf8(done.stdout), _strict_utf8(done.stderr)))

    (version_ok, version_out, version_err), (help_ok, help_out, help_err) = results
    parsed = evidence.AGY_VERSION.match((version_out or "").strip())
    ctx.target_version = parsed.group() if parsed else None
    observed = {"version_exit_zero": version_ok, "version_parsed": parsed is not None,
                "version_on_stdout": bool(version_out) and version_err == "",
                "help_exit_zero": help_ok, "help_on_stderr": help_out == "" and bool(help_err and help_err.strip()),
                "output_strict_utf8": None not in (version_out, version_err, help_out, help_err),
                "no_console_flag_set": bool(NO_WINDOW & 0x08000000)}
    if not evidence.contradicts_pass(Measurement.AM8, {"observed": observed}):
        return Verdict.PASS, observed, None
    return Verdict.FAIL, observed, "agy version or help did not match the expected Windows behavior"


PROBES = {
    Measurement.AM8: _am8,
    Measurement.M1: _m1, Measurement.M2: _m2, Measurement.M2B: _m2b, Measurement.M3: _m3,
    Measurement.M4: _m4, Measurement.M5: _m5, Measurement.M6: _m6, Measurement.M7: _m7,
    Measurement.MH: _mh, Measurement.MA: _ma, Measurement.MW: _mw,
    Measurement.MP1: _mp1, Measurement.MP2: _mp2, Measurement.MP3: _mp3,
    Measurement.MU: _mu, Measurement.MN: _mn, Measurement.MR: _mr,
    Measurement.MQ: _mq, Measurement.ME: _me, Measurement.MS: _ms, Measurement.MK: _mk,
    Measurement.MT: _mt,
    Measurement.MIPC: _mipc, Measurement.MAWS: _maws, Measurement.MCLOUD: _mcloud,
    Measurement.M6B: _m6b, Measurement.MO: _mo, Measurement.MX: _mx, Measurement.MXA: _mxa, Measurement.MF: _mf,
    Measurement.M3B: _m3b, Measurement.MB: _mb, Measurement.MC1: _mc1, Measurement.MC2: _mc2,
    Measurement.MQO: _mqo, Measurement.MQP: _mqp, Measurement.MQG: _mqg,
    Measurement.MTOK: _mtok, Measurement.MOPEN: _mopen, Measurement.MAL: _mal, Measurement.MALR: _malr, Measurement.MWAKE: _mwake,
    Measurement.MHK: _mhk, Measurement.M4B: _m4b,
    Measurement.MANCHOR: _manchor,
    Measurement.MIMG: _mimg, Measurement.MSTEER: _msteer, Measurement.MSTEER2: _msteer2,
    Measurement.MGAVE: _mgave, Measurement.MB2: _mb2,
}

# v0.6.22 (account_auto_switch): what each hand may answer, and nothing else reaches the record - booleans, and the
# sign-in store's closed word (codex/authfile).
_MPROFILE_FIELDS = ("profile_given", "added_by_login", "account_read", "own_account", "usage_read",
                    "real_file_unchanged", "app_unchanged", "real_still_signed_in")
# MSWAP's `other_engine_alive`: a switch held because another Codex engine that may use this home still ran once the
# app was gone and its children had their time to end, or that could not be told (codex/swap.ENGINE_ALIVE, the security
# review's finding 10); `other_engine_alive_open`: the same question asked before the first switch with the app open -
# what the watcher's look asks before it closes anything (engine/autoswitch `_why_not`, finding 17).
_MSWAP_FIELDS = ("profiles_given", "app_was_running", "swapped", "signed_in_as_target", "swapped_back",
                 "signed_in_as_first", "first_usage_read", "target_usage_read", "other_engine_alive",
                 "other_engine_alive_open",
                 # `looked`: the person said they had looked at the other account before the switch back (_wait_for_look).
                 "looked")
_STORE_WORDS = ("usable", "not_file", "no_file", "unreadable")


def _closed(answered, fields) -> dict:
    answered = answered if isinstance(answered, dict) else {}
    observed = {field: answered.get(field) if type(answered.get(field)) is bool else None for field in fields}
    word = answered.get("store_word")
    observed["store_word"] = word if word in _STORE_WORDS else None
    return observed


def _mprofile(ctx):
    """A saved account read on a scratch home (account_auto_switch, v0.6.22): the run's `profile_read` hand takes the
    Codex home measured; where no other account of the person's is saved in the product home, it first runs Codex's own
    `codex login` on a scratch home and the person signs in in the browser with ANOTHER account of their own (Add an
    account, codex/swap.add_by_login). It then notes the real sign-in file's digest and time and the app's main process,
    reads the saved account exactly as the capability does (codex/swap.read_profile: account/read and
    account/rateLimits/read on a scratch home made from the sealed copy, the scratch home removed), and looks again. It
    records whether the saved account answered as itself with usage, and whether the real file, the app's main process
    and the account signed in are all unchanged - never an address, a digest or a time.

    PASS: the saved account answered as itself with usage, and nothing real changed. FAIL: something real changed, or
    the saved account did not answer. Blocked where no account could be saved or the store is not a file."""
    observed = _closed(ctx._hand("profile_read", getattr(ctx.backend, "codex_home", None)), _MPROFILE_FIELDS)
    if observed["store_word"] not in (None, "usable"):
        return _blocked("Codex keeps its sign-in outside a file here (cli_auth_credentials_store), so no account can be "
                        "switched: set it to file or leave it unset, sign in again, then run mprofile again", **observed)
    if observed["profile_given"] is not True:
        return _blocked("no other account of yours was saved: run mprofile again and sign in in the browser with "
                        "another account of your own when Codex's page opens", **observed)
    if observed["app_unchanged"] is None and observed["real_file_unchanged"] is not False:
        return _blocked("the Codex app was not running, or its process could not be read, so nothing shows it was left "
                        "alone: open Codex, then run mprofile again", **observed)
    if False in (observed["real_file_unchanged"], observed["app_unchanged"], observed["real_still_signed_in"]):
        return (Verdict.FAIL, observed, "a read on a saved account changed the real Codex home, the running app or the "
                "account signed in")
    if observed["account_read"] and observed["own_account"] and observed["usage_read"]:
        return Verdict.PASS, observed, None
    return Verdict.FAIL, observed, "the saved account did not answer as itself with its usage on a scratch home"


def _mswap(ctx):
    """The swap itself (account_auto_switch, v0.6.22): with two accounts of the person's saved (MPROFILE's step saves
    the second), the run's `account_swap` hand switches the Codex app to the other one exactly as the capability does
    (codex/swap.switch: the intent, the app closed as account_switch's Restart closes it, the file in use sealed back
    into its profile, the other's copy renamed in, the app started, the account read afresh), reads the target's usage on
    the real home, then switches back the same way and reads the first account's usage. Where no turn runs and nothing is
    queued (codex/restart.busy) only. It records whether each switch signed in as the account it put in and whether each
    usage read answered - never an address. That the app showed each account without its own sign-in page is the
    person's to confirm.

    FAIL: a switch did not sign in as its account, or the first account's sign-in no longer works after coming back.
    Blocked otherwise, for the person to confirm and set the verdict."""
    observed = _closed(ctx._hand("account_swap", getattr(ctx.backend, "codex_home", None)), _MSWAP_FIELDS)
    if observed["store_word"] not in (None, "usable"):
        return _blocked("Codex keeps its sign-in outside a file here, so no account can be switched", **observed)
    if observed["profiles_given"] is not True:
        return _blocked("save a second account of yours first (run mprofile), let no turn run and nothing be queued "
                        "in Codex, then run mswap again", **observed)
    if observed["swapped"] is not True:
        return _blocked("the switch was not made: a turn ran, something was queued, another Codex engine ran, the app "
                        "could not be closed or the file could not be put in place; run mswap again once Codex is idle "
                        "and nothing else of Codex runs", **observed)
    if observed["signed_in_as_target"] is False or observed["signed_in_as_first"] is False:
        return (Verdict.FAIL, observed, "the app did not come up signed in as the account the switch put in, or the "
                "first account's sign-in no longer works after coming back")
    if observed["swapped_back"] is True and observed["first_usage_read"] is False:
        return Verdict.FAIL, observed, "after coming back, the first account's usage could not be read"
    if observed["signed_in_as_target"] is True and observed["swapped_back"] is not True:
        return _blocked("the switch back did not happen: Codex is still signed in as the other account; switch back "
                        "on the Saved accounts card or run mswap again", **observed)
    if observed["looked"] is not True:
        return _blocked("no one said they had looked at the other account before the switch back; confirm only what "
                        "you saw, or run mswap again and look at Settings > Account after the first restart", **observed)
    return _blocked("confirm the Codex app showed the other account, then yours again, each without its own sign-in "
                    "page, then set the verdict", **observed)


PROBES[Measurement.MPROFILE] = _mprofile
PROBES[Measurement.MSWAP] = _mswap


_MAUTO_FIELDS = ("official", "engine_accepted", "schema_answered", "experimental_taken", "schema_written", "schema_whole",
                 "features_answered", "options_without_flag", "flag_without_options", "scratch_home_signed_in")


def _mauto(ctx):
    """The automatic compatibility check on the real engine (v0.6.22, autocheck.py), with no hands and on a scratch home the
    hand makes and removes: core's engine check, `app-server generate-json-schema --experimental --out` behind core's `-c`
    options, `features list` - the check's own code, not a copy. It records whether each answered; where the schema's
    command did not, whether it runs without `--experimental` and whether `--experimental` runs without the `-c` options;
    how many files Codex left on the scratch home and whether a sign-in is there; each measurement's automatic word
    (`result_<id>`), and the grade each capability reads from them over this build's table (`grade_<id>`). Booleans, counts
    and closed words, never a path or a word Codex wrote. It writes none of the watcher's own record, and it does not watch
    the network: that these commands contact nothing is not what it settles.

    PASS: the engine was accepted, the schema's command took `--experimental` behind the `-c` options and wrote the whole
    schema, and the features answered. FAIL: the engine answered and one of those did not: the check would give no answer on
    this Codex and the old warnings stay. A row's own fail is recorded and is the check's finding, not this probe's fail.
    Blocked: the engine could not be run at all."""
    from .registry import DEFINITIONS, WAITING
    answered = ctx._hand("auto_check")
    answered = answered if isinstance(answered, dict) else {}
    observed = {field: answered.get(field) if type(answered.get(field)) is bool else None for field in _MAUTO_FIELDS}
    files = answered.get("scratch_home_files")
    observed["scratch_home_files"] = files if type(files) is int else None
    words = {str(word) for word in AutoResult}
    known = {str(measurement): measurement for measurement in Measurement}
    results = {known[name]: AutoResult(word) for name, word in (answered.get("results") or {}).items()
               if name in known and word in words}
    observed.update({"result_%s" % measurement: str(word) for measurement, word in results.items()})
    version = ctx.versions.get("codex_version")
    for definition in DEFINITIONS + tuple(waiting for waiting, _measurement in WAITING):
        word, _earlier = autocheck.grade(tuple(definition.measurements) + tuple(definition.narrowed_by), version, MEASURED,
                                         results)
        observed["grade_%s" % definition.id] = str(word)
    if observed["engine_accepted"] is not True:
        return _blocked("the engine could not be run on a scratch Codex home: check the Codex in force, then run mauto "
                        "again", **observed)
    if observed["experimental_taken"] is not True or observed["schema_whole"] is not True:
        return (Verdict.FAIL, observed, "the schema's command did not answer with the whole schema behind the options the "
                "check runs it with, so the check gives no answer on this Codex")
    if observed["features_answered"] is not True:
        return Verdict.FAIL, observed, "the feature list did not answer, so MHK's row has no answer on this Codex"
    return Verdict.PASS, observed, None


PROBES[Measurement.MAUTO] = _mauto

# A conversation and a message id of no one's: the shape a call takes, never a real id. A probe
# that reaches a live Codex is run by the owner against a throwaway conversation whose id they
# put here; on their machine this constant is what a call carries when they have not.
_SAMPLE_THREAD = "00000000-0000-7000-8000-000000000000"
_SAMPLE_CLIENT_ID = "00000000-0000-7000-8000-000000000001"
_SAMPLE_M2B_CLIENT_ID = "00000000-0000-7000-8000-000000000002"


def _completed_status(events, thread, turn_id) -> str | None:
    """The status a `turn/completed` for this thread's turn reported, if one is among `events`,
    in the engine's own closed word (TurnCompletedNotification: `params.turn.status`) - never any
    text the turn carried. With no turn id known, any turn of this thread counts."""
    from antigravity_auto_resume_advanced.codex.legacy.values import _turn_status as core_status
    for event in events:
        if not isinstance(event, dict) or event.get("method") != "turn/completed":
            continue
        params = event.get("params")
        if not isinstance(params, dict) or params.get("threadId") != thread:
            continue
        turn = params.get("turn")
        if not isinstance(turn, dict) or (turn_id is not None and turn.get("id") != turn_id):
            continue
        status = turn.get("status")
        return core_status(status) if isinstance(status, str) else "other"
    return None


def probe(ctx) -> tuple:
    """Run one measurement's probe, turning a protocol that could not be reached into a blocked
    verdict with a coded note rather than an exception. Whether the owner pointed it at a real
    conversation is added to the observation here, as a boolean, so every probe records it the
    same way and none has to carry the thread through."""
    if ctx.measurement == Measurement.AM8:
        return PROBES[ctx.measurement](ctx)
    try:
        verdict, observed, note = PROBES[ctx.measurement](ctx)
    except AdapterError as exc:
        if hasattr(exc, "method"):
            # Codex was reached and said no to a call this measurement needs: the capability's
            # premise does not hold on this Codex, which is a fail, not a measurement that could
            # not run. The method and Codex's error code are recorded; its words never are.
            return (Verdict.FAIL, ctx.given({"refused_method": exc.method, "refusal_code": exc.code}),
                    "Codex refused a call this measurement needs")
        return Verdict.BLOCKED, {"thread_given": ctx.thread_given}, "not reached: %s" % type(exc).__name__
    except (EvidenceUnavailable, SessionRefused) as exc:
        return Verdict.BLOCKED, {"thread_given": ctx.thread_given}, "not reached: %s" % type(exc).__name__
    return verdict, ctx.given(observed), note


def run(measurement, *, session_factory=None, launcher=None, backend=None, versions=None,
        clock=time.time, directory=None, thread=None, may_spend=False, cli=None, ipc=None, hands=None,
        agy_path=None, agy_sha256=None) -> dict:
    """Run one measurement and write its record. Returns a small summary of what was recorded.

    `versions` is the build, Codex and Windows the record belongs to; when it is not given they
    are read here (the product's manifest, the backend's engine version, this Windows). Every
    external effect is a factory the caller passes, so a test drives this with fakes.

    `thread` is an optional real throwaway conversation the owner points the measurement at. It
    is validated as a Codex thread id and used in the calls the probe makes; it is never written
    into the record, which keeps only whether one was given. `may_spend` is the person's second yes
    that MR may spend one real reset credit (v0.6.14); no other measurement reads it.

    A record that cannot say which Codex it measured is not written, and nothing is run for it:
    a measurement speaks for one Codex version - a pass counts only there, as the statement's
    warnings read it (arming.warnings_for) - and "unknown" would speak for every version at once.

    A-M8 takes an explicit `agy_path` and `agy_sha256` and reads its version from the binary.
    It needs no Codex backend or conversation. If it cannot read a version, the record has no
    target version and settles nothing for any particular version.
    """
    measurement = Measurement(measurement)
    agy = measurement == Measurement.AM8
    if thread is not None and not _threads_valid(measurement, thread):
        raise EvidenceUnavailable("the conversation id is not a Codex thread id")
    versions = dict(versions or _versions(None if agy else backend))
    if not agy and versions.get("codex_version") in (None, "", "unknown"):
        raise EvidenceUnavailable("the Codex version this would measure could not be read")
    ctx = Context(measurement, session_factory=session_factory, launcher=launcher,
                  backend=backend, versions=versions, thread=thread, may_spend=may_spend, cli=cli, ipc=ipc,
                  hands=hands, agy_path=agy_path, agy_sha256=agy_sha256)
    verdict, observed, note = probe(ctx)
    record = evidence.build(measurement, verdict, observed,
                            product_version=versions.get("product_version", "0.0.0"),
                            codex_version=versions.get("codex_version", "unknown"),
                            target_version=ctx.target_version,
                            windows_build=versions.get("windows_build", "10.0.0"),
                            recorded_at=_iso(clock()), note=note)
    written = evidence.write(record, directory=directory)
    return {"measurement": str(measurement), "verdict": str(verdict),
            "recorded": str(written), "observed": dict(observed)}


def _threads_valid(measurement, thread) -> bool:
    """Whether `thread` names what `measurement` takes: one Codex thread id - or, for MQP (v0.6.17), two to four
    different ones, comma-separated."""
    if not isinstance(thread, str):
        return False
    if measurement != Measurement.MQP:
        return is_uuid(thread)
    parts = thread.split(",")
    return 2 <= len(parts) <= _MQP_MOST and len(set(parts)) == len(parts) and all(is_uuid(part) for part in parts)


def _versions(backend) -> dict:
    """The build, Codex and Windows a record belongs to, read here when the caller gave none."""
    codex_version = "unknown"
    try:
        if backend is not None and backend.engine_version:
            codex_version = str(backend.engine_version)
    except Exception:
        pass
    # The build Windows reports to this process, as diagnostics reads it: platform.version() would
    # ask WMI and, if that failed, run `cmd /c ver` - a program started to answer a question this
    # process already knows (tests/test_no_console_windows.py).
    getter = getattr(sys, "getwindowsversion", None)
    build = None
    if getter is not None:
        running = getter()
        build = "%d.%d.%d" % (running.major, running.minor, running.build)
    return {"product_version": config.version(), "codex_version": codex_version,
            "windows_build": build or "10.0.0"}


def live_backend(paths=None):
    """The Codex the installation at `paths` drives, checked, so its `engine_version` is the
    version a record says it measured: the one its watcher told the plug, else the one the
    watcher would find - the `codex_exe` setting, or discovery (codex/inuse.py)."""
    return inuse.backend(paths)


def live_session_factory(paths, backend=None):
    """A factory that opens a real one-turn session against the installed Codex, restricted to a
    measurement's own methods. Wired by the bridge; never reached by a test.

    Its correctness against a live engine is what the owner proves by running the measurements -
    the alpha exists for that - so it is thin and does the discovery core already does. `backend`
    is the one the run's record reads its Codex version from, so the session and the record are
    of the same Codex."""
    def factory(measurement, home=None, config=None):
        used = backend if backend is not None else live_backend(paths)
        if home is not None:
            # MB (v0.6.16-beta.4): the same Codex on a scratch home the harness made, never the person's.
            from antigravity_auto_resume_advanced.codex.legacy.transport import Backend
            used = Backend(home, used.codex_exe)
        # M6B (v0.6.16-beta.4): the headless turn's server starts as the route starts it (codex/headless.py).
        from .codex.headless import HEADLESS_CONFIG
        if config is not None:
            # MB2 (v0.6.22): our own server with the settings the route starts it with.
            return Session(used, measurement, config=config)
        if measurement == Measurement.M6B:
            return Session(used, measurement, config=HEADLESS_CONFIG)
        return Session(used, measurement)

    return factory


def live_launcher(paths):
    """The real MW launcher: the WMI job-escape chain (codex/wmi_escape.py), wired for the owner's
    own run. It starts a helper inside a kill-on-close job with no breakaway - the shape Codex
    gives its MCP servers - has it start a heartbeat through WMI that lands outside the job, closes
    the job, and reports whether the heartbeat survived and stood outside a job. Every process it
    starts is windowless (the console rules). A test wires a fake instead and this is never
    reached."""
    from .codex import wmi_escape

    def launcher():
        return wmi_escape.probe(paths)

    return launcher


# MAWS/MCLOUD run the engine's own help; MIPC opens the Desktop's pipe. Both bounds are its own.
_CLI_HELP_SECONDS = 20
_IPC_PIPE = r"\\.\pipe\codex-ipc"
_IPC_FRAME_HEADER = 4            # the 4-byte little-endian length prefix (sybxxx/codex-auto-retry)
# How long the look waits for that header: a server that answers only once a client has written its first frame
# writes nothing to one that never writes, so the read is cancelled after this and the look says no_answer.
_IPC_WAIT_MS = 2000


def live_cli(backend=None, paths=None):
    """The real CLI-help runner (v0.6.16-beta.3, MAWS/MCLOUD): the installed Codex run with the given
    arguments, read-only, windowless, its stdout answered or None where it could not run or exited
    non-zero. Never a turn, never a write. A test wires a fake and this is never reached."""
    import subprocess as S
    from antigravity_auto_resume.win.kernel import NO_WINDOW

    def cli(arguments):
        used = backend if backend is not None else live_backend(paths)
        try:
            result = S.run([str(used.codex_exe), *arguments], stdout=S.PIPE, stderr=S.DEVNULL,
                           text=True, encoding="utf-8", errors="replace", timeout=_CLI_HELP_SECONDS,
                           creationflags=NO_WINDOW, shell=False)
        except Exception:
            return None
        return result.stdout if result.returncode == 0 else None

    return cli


def live_ipc():
    """The real IPC-pipe look (v0.6.16-beta.3, MIPC): it opens the Desktop's own named pipe for reading
    only (GENERIC_READ, overlapped), waits at most _IPC_WAIT_MS for the 4-byte frame header, cancels the read
    if none came, and closes the pipe - it writes nothing, starts nothing, interrupts nothing.
    {exists, opened, frame_read, no_answer}, each a boolean. A test wires a fake instead."""
    def ipc():
        found = {"exists": False, "opened": False, "frame_read": False, "no_answer": False}
        try:
            return _ipc_look(found)
        except Exception:
            return found
    return ipc


def _ipc_look(found):
    import ctypes
    from ctypes import wintypes
    k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    k32.CreateFileW.restype = wintypes.HANDLE
    k32.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD,
                                wintypes.DWORD, wintypes.HANDLE]
    k32.CreateEventW.restype = wintypes.HANDLE
    k32.CreateEventW.argtypes = [ctypes.c_void_p, wintypes.BOOL, wintypes.BOOL, wintypes.LPCWSTR]
    k32.ReadFile.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD, ctypes.c_void_p, ctypes.c_void_p]
    k32.GetOverlappedResult.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.POINTER(wintypes.DWORD),
                                        wintypes.BOOL]
    k32.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    k32.WaitForSingleObject.restype = wintypes.DWORD
    k32.CancelIoEx.argtypes = [wintypes.HANDLE, ctypes.c_void_p]
    k32.CloseHandle.argtypes = [wintypes.HANDLE]

    class OVERLAPPED(ctypes.Structure):
        _fields_ = [("Internal", ctypes.c_void_p), ("InternalHigh", ctypes.c_void_p), ("Offset", wintypes.DWORD),
                    ("OffsetHigh", wintypes.DWORD), ("hEvent", wintypes.HANDLE)]

    GENERIC_READ, OPEN_EXISTING, FILE_FLAG_OVERLAPPED = 0x80000000, 3, 0x40000000
    NOT_FOUND, IO_PENDING, WAIT_OBJECT_0 = (2, 3), 997, 0
    invalid = wintypes.HANDLE(-1).value
    # Opened for reading alone; closed below whatever happens. Nothing is ever written to the pipe.
    from .codex import ipc as channel
    pipe = k32.CreateFileW(_IPC_PIPE, GENERIC_READ, 0, None, OPEN_EXISTING,
                           FILE_FLAG_OVERLAPPED | channel.SECURITY_SQOS, None)
    if pipe in (None, invalid):
        if ctypes.get_last_error() not in NOT_FOUND:
            found["exists"] = True              # the pipe is there but could not be opened now
        return found
    if not channel.server_trusted(channel.server_pid(k32, pipe)):
        # v0.6.18 (S5): served by a process that is not this account's own - looked at no further.
        k32.CloseHandle(pipe)
        found["exists"] = True
        return found
    found["exists"] = found["opened"] = True
    event = k32.CreateEventW(None, True, False, None)
    try:
        if not event:
            return found
        overlapped = OVERLAPPED(hEvent=event)
        header = ctypes.create_string_buffer(_IPC_FRAME_HEADER)
        count = wintypes.DWORD(0)
        started = k32.ReadFile(pipe, header, _IPC_FRAME_HEADER, None, ctypes.byref(overlapped))
        if not started and ctypes.get_last_error() != IO_PENDING:
            return found
        if k32.WaitForSingleObject(event, _IPC_WAIT_MS) != WAIT_OBJECT_0:
            # Nothing came: the read is cancelled, and waited out, before its buffer goes.
            k32.CancelIoEx(pipe, ctypes.byref(overlapped))
            k32.GetOverlappedResult(pipe, ctypes.byref(overlapped), ctypes.byref(count), True)
            found["no_answer"] = True
            return found
        if k32.GetOverlappedResult(pipe, ctypes.byref(overlapped), ctypes.byref(count), False):
            found["frame_read"] = count.value == _IPC_FRAME_HEADER
        return found
    finally:
        if event:
            k32.CloseHandle(event)
        k32.CloseHandle(pipe)


# The v0.6.19 probes' hands (MOPEN, MWAKE, MTOK, MHK). The engine on a scratch home is given this long to answer.
_SCRATCH_CLI_SECONDS = 60
# The active power plan's Allow wake timers: the sleep subgroup and the setting, as powercfg names them.
_SUB_SLEEP = "238c9fa8-0aad-41ed-83f4-97be242c8f20"
_RTC_WAKE = "bd3b718a-0680-4d9d-8ab2-e1d2b4ac806d"
# SYSTEM_POWER_CAPABILITIES (GetPwrCapabilities): the byte that says the PC has a lid, and the one for Modern Standby.
_LID_PRESENT_BYTE, _AOAC_BYTE = 2, 20


def live_hands(backend=None, paths=None) -> dict:
    """The real hands of the v0.6.19 probes, built from the Codex the record names: a conversation's link opened
    (MOPEN, codex_link.open_in_codex - the app's own link, handed to Windows' handler), the power settings read and a
    wake timer set and waited for (MWAKE), and the engine run on a scratch Codex home the probe made (MTOK, MHK) -
    windowless, its stdout answered, never the person's home. Each is called only by its probe, when a person runs it;
    a test wires fakes, and never reaches these."""
    def open_link(thread):
        from antigravity_auto_resume_advanced.codex.legacy import link as codex_link
        link = codex_link.codex_thread_uri(thread)
        return link is not None and codex_link.open_in_codex(link) is True

    def scratch_cli(home, arguments):
        import os
        import subprocess as S
        from antigravity_auto_resume.win.kernel import NO_WINDOW
        used = backend if backend is not None else live_backend(paths)
        try:
            result = S.run([str(used.codex_exe), *arguments], stdin=S.DEVNULL, stdout=S.PIPE, stderr=S.DEVNULL,
                           text=True, encoding="utf-8", errors="replace", timeout=_SCRATCH_CLI_SECONDS,
                           creationflags=NO_WINDOW, shell=False, env=dict(os.environ, CODEX_HOME=str(home)))
        except Exception:
            return None
        return result.stdout if result.returncode == 0 else None

    def anchor_request():
        # MANCHOR (v0.6.20): window_anchor's own request, once, from a new empty folder made for it - windowless, its
        # exit code and token counts answered and nothing it printed; the folder is looked at again and left.
        import tempfile
        from .engine import anchor
        used = backend if backend is not None else live_backend(paths)
        folder = Path(tempfile.mkdtemp(prefix="car-manchor-"))
        try:
            answered = anchor.finish_request(anchor.start_request(used, folder))
        except Exception:
            return None
        return dict(answered, folder_empty_after=not any(folder.iterdir()))

    def stop_hook():
        from .codex import inuse
        from .control import hookplugin
        if paths is None:
            return {}
        return {"declared": hookplugin.present(paths, inuse.home(paths)),
                "commands": sorted(hookplugin.ours(paths))}

    def steer_ipc(thread, text, message):
        from .codex import ipc
        return str(ipc.steer_turn(thread, text, message=message))

    def m4_hook_note():
        # M4 (v0.6.20): the measurement-only Stop hook's notes, one JSON object a line, where it writes them.
        import json
        import tempfile
        try:
            lines = (Path(tempfile.gettempdir()) / M4_HOOK_NOTE).read_text(encoding="utf-8").splitlines()
        except OSError:
            return []
        notes = []
        for line in lines:
            try:
                notes.append(json.loads(line))
            except ValueError:
                continue
        return notes

    def codex_restart(home, read):
        # MALR (v0.6.20 final): the card's Restart, exactly - codex/restart.busy on the probe's home, without core's
        # records (a measurement has none of its own) but with Windows' own boot time, which the watcher's heartbeat
        # records there - then codex/restart.restart with the product's hands but the probe's home and read.
        from antigravity_auto_resume_advanced.codex.legacy import LocalSource
        from antigravity_auto_resume.win.ownprocess import booted_at
        from .codex import restart as restarts

        class _NoRecords:
            def pending(self):
                return []

            def watcher_status(self):
                return {"booted_at": booted_at()}
        if home is None:
            return {}
        busy = restarts.busy(paths, source=LocalSource(Path(home)), store=_NoRecords())
        if busy:
            return {"busy": list(busy)}
        outcome, how = restarts.restart(paths, hands=restarts.Hands(paths, home=home, read=read))
        return {"outcome": outcome, "how": how}

    def auto_check():
        # MAUTO (v0.6.22): the automatic check's own commands, on a scratch home of its own, on the Codex this run measures.
        used = backend if backend is not None else live_backend(paths)
        return autocheck.probe_engine(used.codex_exe)

    return {"auto_check": auto_check,
            "open_link": open_link, "power": _power_look, "wake_after": _wake_after, "scratch_cli": scratch_cli,
            "anchor_request": anchor_request, "stop_hook": stop_hook, "steer_ipc": steer_ipc,
            "m4_hook_note": m4_hook_note, "codex_restart": codex_restart,
            "profile_read": lambda home: _profile_read(backend, paths, home),
            "account_swap": lambda home: _account_swap(backend, paths, home)}


def _profile_read(backend, paths, home):
    """MPROFILE's real hand (v0.6.22): the capability's own read of a saved account, the real home looked at before and
    after; a second account of the person's saved first by Codex's own sign-in where none is (codex/swap.add_by_login)."""
    import hashlib
    from antigravity_auto_resume_advanced.codex.legacy import pairing
    from .codex import authfile, swap
    from .codex.account import identity, parse
    from .profiles import Profiles
    if home is None or paths is None:
        return {}
    exe = getattr(backend, "codex_exe", None)
    session_for = swap.default_session_for(paths, exe, Measurement.MPROFILE)
    found = {"store_word": authfile.usable(home)}
    if found["store_word"] != authfile.USABLE:
        return found
    real = Path(home) / authfile.NAME

    def stat():
        try:
            return hashlib.sha256(real.read_bytes()).hexdigest(), real.stat().st_mtime_ns
        except OSError:
            return None

    def main():
        try:
            pairing.forget_inventory()                  # v0.6.24 final: afresh - the app may have just restarted
            rows = pairing.inventory()
            return pairing._app_main(rows)["pid"] if pairing.app_running(rows) else None
        except Exception:
            return None                                 # not read: no proof the app is unchanged (A-M4)

    def signed_in():
        with session_for(home) as session:
            return identity(parse(session.call("account/read", {})))
    store = Profiles(paths.home)
    current = signed_in()
    if current is None:
        return found

    def others():
        return [each for each in store.ids() if (store.get(each).get("email") or "").lower() != current]
    if not others():
        found["added_by_login"] = swap.add_by_login(paths, store, backend_for=swap.default_backend_for(paths, exe),
                                                    session_for=session_for) is not None
    listed = others()
    if not listed:
        return dict(found, profile_given=False)
    # The real home pictured right before the saved account's read and again right after it - not before this probe's
    # own read on the real home or the minutes a sign-in in the browser takes, when Codex may refresh its own tokens
    # (the v0.6.23 audit's A-R3: that was a false FAIL waiting to happen).
    before, app = stat(), main()
    read = swap.read_profile(paths, store, listed[0], session_for=session_for)
    after, app_after = stat(), main()
    return dict(found, profile_given=True, account_read=read["present"] is True, own_account=read["own"] is True,
                usage_read=read["available"] is not None, real_file_unchanged=after == before,
                app_unchanged=(app_after == app) if app is not None and app_after is not None else None,
                real_still_signed_in=signed_in() == current)


# MSWAP waits between its two switches, so the person can open Settings > Account and see the other account signed in:
# until this file appears in the measurement's own product home (the measurement session makes it when the person
# says they looked), at most MSWAP_LOOK_SECONDS.
MSWAP_LOOK_FILE = "mswap-looked"
MSWAP_LOOK_SECONDS = 180


def _wait_for_look(home, *, seconds=MSWAP_LOOK_SECONDS, clock=time.monotonic, sleep=time.sleep) -> bool:
    """Whether the person said they looked - the file appeared in `home` - before `seconds` passed. The file is taken
    away either way, so the next run waits again."""
    marker = Path(home) / MSWAP_LOOK_FILE
    deadline = clock() + seconds
    try:
        while not marker.exists():
            if clock() >= deadline:
                return False
            sleep(1.0)
        return True
    finally:
        try:
            marker.unlink()
        except OSError:
            pass


def _account_swap(backend, paths, home):
    """MSWAP's real hand (v0.6.22): codex/swap.switch to the other saved account and back, with the product's own
    restart (as MALR's), only where no turn runs and nothing is queued."""
    from antigravity_auto_resume_advanced.codex.legacy import LocalSource, pairing
    from antigravity_auto_resume.win.ownprocess import booted_at
    from .codex import authfile, restart as restarts, swap
    from .codex.account import parse
    from .profiles import Profiles
    if home is None or paths is None:
        return {}
    found = {"store_word": authfile.usable(home)}
    if found["store_word"] != authfile.USABLE:
        return found
    exe = getattr(backend, "codex_exe", None)
    session_for = swap.default_session_for(paths, exe, Measurement.MSWAP)

    class _NoRecords:
        def pending(self):
            return []

        def watcher_status(self):
            return {"booted_at": booted_at()}

    def read_real():
        with session_for(home) as session:
            return parse(session.call("account/read", {}))

    def usage_read():
        with session_for(home) as session:
            return swap.usage_of(session.call("account/rateLimits/read", {}))["available"] is not None

    def restart(between):
        return restarts.restart(paths, hands=restarts.Hands(paths, home=home, read=read_real), between=between)
    store = Profiles(paths.home)
    first = read_real()
    email = (first.get("email") or "").lower()
    first_id = swap.save_current(paths, store, home, read_real=lambda: first)
    others = [each for each in store.ids() if each != first_id]
    found["profiles_given"] = first_id is not None and bool(others)
    if not found["profiles_given"]:
        return found
    try:
        found["app_was_running"] = bool(pairing.app_running(pairing.inventory()))
    except Exception:
        found["app_was_running"] = None
    if restarts.busy(paths, source=LocalSource(Path(home)), store=_NoRecords()):
        return found
    found["other_engine_alive_open"] = swap.other_engines(swap._inventory(), app_open=True)
    try:
        (Path(paths.home) / MSWAP_LOOK_FILE).unlink()     # one an earlier run left would let this one go on unseen
    except OSError:
        pass
    outcome = swap.switch(paths, store, home, others[0], restart=restart, read_real=read_real)
    found["other_engine_alive"] = outcome == swap.ENGINE_ALIVE
    found["swapped"] = outcome in (swap.SWITCHED, swap.NOT_SIGNED_IN)
    found["signed_in_as_target"] = outcome == swap.SWITCHED if found["swapped"] else None
    if outcome != swap.SWITCHED:
        return found
    found["target_usage_read"] = usage_read()
    found["looked"] = _wait_for_look(paths.home)       # the person looks at Settings > Account before the switch back
    back = swap.switch(paths, store, home, first_id, restart=restart, read_real=read_real)
    found["other_engine_alive"] = back == swap.ENGINE_ALIVE
    found["swapped_back"] = back in (swap.SWITCHED, swap.NOT_SIGNED_IN)
    if found["swapped_back"]:
        found["signed_in_as_first"] = back == swap.SWITCHED and (read_real().get("email") or "").lower() == email
    found["first_usage_read"] = usage_read() if found.get("signed_in_as_first") else None
    return found


def _guid(text):
    import ctypes

    class GUID(ctypes.Structure):
        _fields_ = [("Data1", ctypes.c_ulong), ("Data2", ctypes.c_ushort), ("Data3", ctypes.c_ushort),
                    ("Data4", ctypes.c_ubyte * 8)]
    value = uuid.UUID(text)
    found = GUID(value.time_low, value.time_mid, value.time_hi_version)
    found.Data4[:] = list(value.bytes[8:])
    return found


def _power_look() -> dict:
    """What MWAKE reads of this PC's power, read-only: Allow wake timers on mains and on battery (the active plan's
    index, 0, 1 or 2), whether it runs on battery now, whether it has a lid, and whether it sleeps in Modern Standby.
    A value it cannot read is left out."""
    import ctypes
    from ctypes import wintypes
    found = {}
    powrprof = ctypes.WinDLL("powrprof")
    kernel = ctypes.WinDLL("kernel32")
    scheme = ctypes.c_void_p()
    code = powrprof.PowerGetActiveScheme(None, ctypes.byref(scheme))
    if scheme.value:                  # a scheme Windows handed back is freed whatever the code was (v0.6.27 line's fix)
        try:
            if code == 0:
                sub, setting = _guid(_SUB_SLEEP), _guid(_RTC_WAKE)
                for key, read in (("wake_ac", powrprof.PowerReadACValueIndex),
                                  ("wake_dc", powrprof.PowerReadDCValueIndex)):
                    value = wintypes.DWORD()
                    if read(None, scheme, ctypes.byref(sub), ctypes.byref(setting), ctypes.byref(value)) == 0:
                        found[key] = int(value.value)
        finally:
            kernel.LocalFree(scheme)

    class SYSTEM_POWER_STATUS(ctypes.Structure):
        _fields_ = [("ACLineStatus", ctypes.c_ubyte), ("BatteryFlag", ctypes.c_ubyte),
                    ("BatteryLifePercent", ctypes.c_ubyte), ("SystemStatusFlag", ctypes.c_ubyte),
                    ("BatteryLifeTime", wintypes.DWORD), ("BatteryFullLifeTime", wintypes.DWORD)]
    status = SYSTEM_POWER_STATUS()
    if kernel.GetSystemPowerStatus(ctypes.byref(status)) and status.ACLineStatus in (0, 1):
        found["on_battery"] = status.ACLineStatus == 0
    capabilities = ctypes.create_string_buffer(256)
    if powrprof.GetPwrCapabilities(capabilities):
        found["lid_present"] = capabilities.raw[_LID_PRESENT_BYTE] != 0
        found["modern_standby"] = capabilities.raw[_AOAC_BYTE] != 0
    return found


def _wake_after(seconds, bound) -> dict:
    """MWAKE's one wake timer: a waitable timer `seconds` on with resume (SetWaitableTimer's fResume), waited for at
    most `bound` seconds, then cancelled and closed. Whether it was set and fired, how long the PC slept meanwhile - the
    wall clock's time less the interrupt time, which stands still while it sleeps - and how late after its time it
    fired. Nothing else is changed."""
    import ctypes
    from ctypes import wintypes
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateWaitableTimerW.restype = wintypes.HANDLE
    kernel.CreateWaitableTimerW.argtypes = [ctypes.c_void_p, wintypes.BOOL, wintypes.LPCWSTR]
    kernel.SetWaitableTimer.argtypes = [wintypes.HANDLE, ctypes.POINTER(ctypes.c_longlong), wintypes.LONG,
                                        ctypes.c_void_p, ctypes.c_void_p, wintypes.BOOL]
    kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    kernel.WaitForSingleObject.restype = wintypes.DWORD
    kernel.CancelWaitableTimer.argtypes = [wintypes.HANDLE]
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]

    def unbiased():
        value = ctypes.c_ulonglong()
        kernel.QueryUnbiasedInterruptTime(ctypes.byref(value))
        return value.value / 10_000_000

    found = {"set": False, "fired": False, "slept_seconds": 0.0, "late_seconds": None}
    timer = kernel.CreateWaitableTimerW(None, True, None)
    if not timer:
        return found
    try:
        due = ctypes.c_longlong(-int(seconds * 10_000_000))      # relative, in 100-nanosecond steps
        wall, interrupt = time.time(), unbiased()
        found["set"] = bool(kernel.SetWaitableTimer(timer, ctypes.byref(due), 0, None, None, True))
        if not found["set"]:
            return found
        found["fired"] = kernel.WaitForSingleObject(timer, int(bound * 1000)) == 0
        spent_wall, spent_interrupt = time.time() - wall, unbiased() - interrupt
        found["slept_seconds"] = max(0.0, spent_wall - spent_interrupt)
        found["late_seconds"] = spent_wall - seconds if found["fired"] else None
        return found
    finally:
        kernel.CancelWaitableTimer(timer)
        kernel.CloseHandle(timer)


def complete(measurement, verdict, note, *, backend=None, versions=None, clock=time.time,
             directory=None) -> dict:
    """Append a person's completion to the blocked record of `measurement` (measure-verdict).

    The completion is a pass or a fail and one closed note code (vocabulary.NoteCode), added to
    the newest blocked record for this same Codex version and refused when there is none. The
    Codex version is read the same way `run` reads it, so a completion and the record it completes
    are of the same Codex; a run that cannot say which Codex it is on completes nothing.
    """
    measurement = Measurement(measurement)
    verdict = Verdict(verdict)
    note = NoteCode(note)
    versions = dict(versions or _versions(backend))
    codex_version = versions.get("codex_version")
    if codex_version in (None, "", "unknown"):
        raise EvidenceUnavailable("the Codex version this would complete could not be read")
    written = evidence.complete(measurement, verdict, note, codex_version=codex_version,
                                recorded_at=_iso(clock()), directory=directory)
    return {"measurement": str(measurement), "verdict": str(verdict), "note": str(note),
            "recorded": str(written)}
