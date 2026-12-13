# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Which App Server methods each measurement may call, and the one-turn session that calls them.

Core's finite helper (codex/appserver.py) may call three methods and no others, and
tests/test_privacy_claims.py holds it to that list. A measurement needs more - to read the
loaded threads, set a goal, add a queue item, resume a thread for one headless turn - so those
method names are here, in the advanced package, and never in core. `MEASUREMENT_METHODS` says
which measurement may call which, and a session opened for a measurement refuses every method
that measurement did not declare, even one another measurement is allowed. `ADVANCED_METHODS`
is their union, the whole of what this edition may ever ask beyond core's three.

`Session` is the helper the design calls SessionProtocol: opened for one turn against a Codex
whose thread no process is holding, it follows that turn's notifications, answers every request
Codex makes of it - approvals, elicitations, input - with that request's own refusal from Codex's
schema (`DECLINE_ANSWERS`), never an accepting one, answers the requests that touch
authentication or attestation with an error and never with what they ask, refuses to call those
methods whatever the allow-list says, and always ends with `thread/unsubscribe`. It is a thin
client over `codex app-server --stdio`; the harness drives it through an injected factory, so
the tests use a fake and no test opens a real Codex.
Its own correctness against a live engine is what the owner proves by running the measurements
(that is what M6 records) - the alpha exists for exactly that.
"""
from __future__ import annotations

from collections import Counter
import copy
import json
from pathlib import Path
import queue
import subprocess as S
import threading
import time

from antigravity_auto_resume_advanced.codex.legacy.appserver import PROTOCOL_METHODS, SKIPPED, next_message
from antigravity_auto_resume_advanced.codex.legacy.pairing import own_server, own_server_gone
from antigravity_auto_resume.win.kernel import NO_WINDOW

from ..vocabulary import Measurement

# The methods each measurement is allowed to call, beyond `initialize`. A measurement that reads
# nothing over the protocol - MW proves the WMI escape, and works from the launcher and the
# heartbeat - declares none, so its session (if one is ever opened) may call nothing.
MEASUREMENT_METHODS = {
    Measurement.M1: ("thread/loaded/list", "thread/queue/list"),
    Measurement.M2: ("thread/loaded/list", "thread/goal/get", "thread/goal/set"),
    Measurement.M2B: ("thread/goal/get", "thread/goal/set", "thread/queue/add", "thread/queue/list"),
    Measurement.M3: ("thread/queue/add", "thread/queue/list"),
    # v0.6.20: M4 makes its failed turn itself, as M6 starts its turn (a model no Codex offers).
    Measurement.M4: ("hooks/list", "thread/resume", "turn/start", "turn/interrupt", "thread/unsubscribe"),
    Measurement.M5: ("thread/loaded/list", "thread/queue/list"),
    Measurement.M6: ("thread/resume", "turn/start", "turn/interrupt", "thread/unsubscribe"),
    Measurement.M7: ("thread/queue/add", "thread/queue/list"),
    Measurement.MH: ("thread/loaded/list",),
    Measurement.MA: ("account/read",),
    Measurement.MW: (),
    Measurement.AM8: (),  # Checks agy's CLI without opening a Codex session.
    # MP1 lists the Codex home's MCP servers as the app does (`mcpServerStatus/list`), to see the
    # panel's tool still carry its side-panel entrypoint - a read, though Codex starts each server it
    # lists (measure._mp1 says what that does). MP2 and MP3 are what a person sees in the app, and
    # open no session.
    Measurement.MP1: ("mcpServerStatus/list",),
    Measurement.MP2: (),
    Measurement.MP3: (),
    # The reset actions' three (v0.6.14). MU reads usage as core does, with and without the reset
    # credits' details; MN and MR spend a credit through the one method that does, MN only where there
    # is none to spend and MR only at a real limit, by a person's explicit yes (measure._mr).
    Measurement.MU: ("account/rateLimits/read",),
    Measurement.MN: ("account/rateLimits/read", "account/rateLimitResetCredit/consume"),
    Measurement.MR: ("account/rateLimits/read", "account/rateLimitResetCredit/consume"),
    # v0.6.15-beta: MQ lists what the app holds, before core's backend sends to two to four of them at once.
    Measurement.MQ: ("thread/loaded/list",),
    # ME reads the turn history from its database (codex/turns.py) and calls nothing.
    Measurement.ME: (),
    # MS reads the spawn edges and the subagent's latest turn from their databases (codex/lineage.py), nothing more.
    Measurement.MS: (),
    # MK reads the newest plan item's step statuses from the turn history (codex/turns.py), nothing more.
    Measurement.MK: (),
    # MT lists what the app holds, before core's backend queues one message while a turn runs.
    Measurement.MT: ("thread/loaded/list",),
    # v0.6.16-beta.3: the three read-only probes open no app-server session - MIPC touches the Desktop's own IPC
    # pipe, MAWS and MCLOUD read the engine's own CLI help - so none declares a protocol method here.
    Measurement.MIPC: (),
    Measurement.MAWS: (),
    Measurement.MCLOUD: (),
    # v0.6.16-beta.4 (stage 4). M6B runs one headless turn on the thread's saved settings, as M6 did on forced ones;
    # MX asks thread/compact/start on our own server and lets go; MF reads Codex's models, overrides one at resume or
    # on a turn, and restores it with thread/settings/update; M3B starts a turn with no input; MB writes and reads
    # Codex's config on a scratch home; MC1 adds one item to a queue the app holds, as M7 did. MO, MXA and MC2 read
    # Codex's files only.
    Measurement.M6B: ("thread/resume", "turn/start", "turn/interrupt", "thread/unsubscribe"),
    Measurement.MO: (),
    Measurement.MX: ("thread/resume", "thread/compact/start", "thread/unsubscribe"),
    Measurement.MXA: (),
    Measurement.MF: ("thread/resume", "model/list", "turn/start", "turn/interrupt", "thread/settings/update",
                     "thread/unsubscribe"),
    Measurement.M3B: ("thread/resume", "turn/start", "turn/interrupt", "thread/unsubscribe"),
    Measurement.MB: ("config/read", "config/value/write"),
    Measurement.MC1: ("thread/queue/add", "thread/queue/list"),
    Measurement.MC2: (),
    # v0.6.17: MQO looks who holds the conversation (core's loaded check and Restart Manager - no method), adds one item
    # with no marker to a conversation it does not hold - M7's
    # call - and follows that conversation's queue until the person opens it; the history is read from its database.
    Measurement.MQO: ("thread/queue/add", "thread/queue/list"),
    # MQP does MQO's calls for two to four conversations at once, each add in a session of its own; MQG adds M2's goal
    # read and set before MQO's add, and reads the turns from the history database.
    Measurement.MQP: ("thread/queue/add", "thread/queue/list"),
    Measurement.MQG: ("thread/goal/get", "thread/goal/set", "thread/queue/add",
                      "thread/queue/list"),
    # v0.6.19 (the groundwork). MTOK reads a rollout and the history's database and runs the engine's own schema
    # generation on a scratch home - no session; MOPEN looks who holds the conversation before and after it opens a link
    # (core's loaded check and Restart Manager; a session of ours never lists what the Desktop loads) - no session; MAL
    # reads the account, MA's call, while the person signs out and in; MWAKE reads power settings and sets a wake timer
    # - no session; MHK runs the engine on a scratch home - no session; M4B lists the hooks, M4's call, and is the Stop
    # hook's writer's to finish.
    Measurement.MTOK: (),
    Measurement.MOPEN: (),
    Measurement.MAL: ("account/read",),
    # v0.6.20 final: MALR reads the account as MAL does, then restarts the Codex app as the card's Restart does (a
    # process ended and started, not a call) and reads it once more.
    Measurement.MALR: ("account/read",),
    Measurement.MWAKE: (),
    Measurement.MHK: (),
    Measurement.M4B: ("hooks/list",),
    # v0.6.20: MANCHOR reads usage before and after one `codex exec` (window_anchor) - the exec is a process, not a call.
    Measurement.MANCHOR: ("account/rateLimits/read",),
    # v0.6.20 (issue #50). MIMG adds an item with an image to a queue the app holds, as MC1 added one with words, and
    # follows that queue; the history is read from its database. MSTEER looks whether the app holds the conversation (as
    # MOPEN does) and calls turn/steer
    # for the exact active turn of one conversation - once, whatever the answer - and reads the history afterwards.
    Measurement.MIMG: ("thread/queue/add", "thread/queue/list"),
    Measurement.MSTEER: ("turn/steer",),
    # MSTEER2 uses the Desktop's IPC pipe (codex/ipc.py), not an app-server session: no protocol method.
    Measurement.MSTEER2: (),
    # v0.6.20: MGAVE reads the history's database and the rollouts of a Codex home - no session.
    Measurement.MGAVE: (),
    # v0.6.22: MB2 reads the config of our own server started with the retry provider's `-c` settings (on a scratch home),
    # then on a throwaway conversation reads the account, lists, resumes, runs one turn and lets go, and on a plain
    # server reads and lists that conversation again.
    Measurement.MB2: ("config/read", "account/read", "thread/list", "thread/resume", "turn/start", "turn/interrupt",
                      "thread/unsubscribe", "thread/read"),
    # v0.6.22 (account_auto_switch): MPROFILE reads one saved account on a scratch home as the capability does; MSWAP reads
    # the account before and after each swap (the swap is a file renamed and the app restarted, not a call).
    Measurement.MPROFILE: ("account/read", "account/rateLimits/read"),
    Measurement.MSWAP: ("account/read", "account/rateLimits/read"),
    # v0.6.22: MAUTO runs the automatic check's commands on a scratch home - no session.
    Measurement.MAUTO: (),
}

# The methods a capability's own route may call, beyond `initialize` - each one a measurement
# declared first, so nothing is asked of Codex in use that was not measured. The marker-free
# continuation (engine/markerfree.py) adds one item to a thread's queue under the client id core
# gives it, as M7 did: nothing else, and never a read. The goal continuation (engine/goal.py) sets
# an existing goal's status, as M2 did, and - only where M2b passed - adds the one item M2b added
# after it: never a read over the protocol, since the goal's status is read from its database and
# its words are read nowhere. A reset credit (engine/credits.py, v0.6.14) reads usage as core does and spends one
# credit, as MN and MR did - never a credit's id, which the backend picks.
CAPABILITY_METHODS = {
    "marker_free_continuation": ("thread/queue/add",),
    "goal_continuation": ("thread/goal/set", "thread/queue/add"),
    "reset_credit": ("account/rateLimits/read", "account/rateLimitResetCredit/consume"),
    # A message sent at a reset (engine/resetmessage.py) reads usage, to count the resets, and nothing else.
    "reset_message": ("account/rateLimits/read",),
    # v0.6.16-beta.4: a turn run here (codex/headless.py) - resumed, started, interrupted, let go - as M6 and M6B did;
    # never a compaction or another model, which are compact_continue's and model_fallback's own rows.
    "headless_run": ("thread/resume", "turn/start", "turn/interrupt", "thread/unsubscribe"),
    # A full conversation compacted here, then continued (engine/compact.py): the headless route's calls and the one
    # compaction MX asked.
    "compact_continue": ("thread/resume", "thread/compact/start", "turn/start", "turn/interrupt",
                         "thread/unsubscribe"),
    # One turn on Codex's default model (engine/fallback.py): what MF asked - the model read, the turn, the
    # conversation's own model put back.
    "model_fallback": ("thread/resume", "model/list", "turn/start", "turn/interrupt", "thread/settings/update",
                       "thread/unsubscribe"),
    # v0.6.19: a chat message (engine/chat.py) is added to its conversation's queue under its client id, as
    # MC1 added one - nothing else, and never a read: the page reads Codex's history (codex/conversation.py).
    "codex_chat": ("thread/queue/add",),
    # v0.6.20 (#50 item 1): a scheduled message with pictures (engine/promptqueue.py) is added to its conversation's
    # queue, words then localImage items, under its client id, as MIMG added one - nothing else, and never a read.
    "prompt_queue": ("thread/queue/add",),
    # The usage meter (engine/usage.py, v0.6.16-beta.3) reads usage on its schedule, and nothing else.
    "usage_meter": ("account/rateLimits/read",),
    # v0.6.20: starting an idle 5-hour window early (engine/anchor.py) reads usage, as MU and MANCHOR did, and whether an
    # account is signed in, MA's read - never anything more; the start itself is a `codex exec`, not a call.
    "window_anchor": ("account/rateLimits/read", "account/read"),
    # v0.6.20: which account is signed in (engine/account.py, control/account.py), as MA and MAL read it - and nothing
    # else: a sign-out and a sign-in are Codex's own `codex logout` and `codex login` (codex/account.switch), never a
    # method of this session; FORBIDDEN_METHODS refuses every one of those whatever this row said.
    "account_switch": ("account/read",),
    # v0.6.22: Codex's own retry settings (engine/retries.py) read the configuration and the account kind on our own
    # server, MB2's first two reads, to know whether the retry provider fits - and nothing else: the settings are `-c`
    # settings of the servers headless turns start, never a config write.
    "codex_retry_settings": ("config/read", "account/read"),
    # v0.6.22: the automatic switch reads which account is signed in and each saved account's usage, on scratch homes, as
    # MPROFILE and MSWAP read them - and nothing else: the switch itself is a file put in place, never a method.
    "account_auto_switch": ("account/read", "account/rateLimits/read"),
}

# Every method some measurement declared: what a capability's own route may be given, and nothing
# beyond it. Core's usage read is one of them from v0.6.14 (MU, MN, MR), as core's helper calls it.
MEASURED_METHODS = frozenset(method for methods in MEASUREMENT_METHODS.values()
                             for method in methods)
# Everything this edition may ever ask beyond core's three. A method not here, nor one of core's
# three a measurement declared, is one no measurement declared, and a session refuses it whatever it
# was asked for.
ADVANCED_METHODS = MEASURED_METHODS - frozenset(PROTOCOL_METHODS)

# Never asked, whatever the allow-list says: the account's own routes and attestation. The
# product never authenticates by a route of its own and never mints an attestation (B11); a
# measurement that reads the account (MA) reads its state and no more.
FORBIDDEN_METHODS = frozenset({
    "account/login/start", "account/login", "account/logout",
    "account/chatgptAuthTokens/refresh", "chatgptAuthTokens/refresh", "attestation/generate",
    "item/tool/call",
})

# The requests Codex may make of a client that this session answers, each with the refusal Codex's
# own schema gives it (codex-cli 0.158.0-alpha.2.1, `app-server generate-json-schema`: the
# ServerRequest methods and each one's *Response type). Answering one with a JSON-RPC error, as the
# first version did, is not a decline Codex knows - and the method names it listed
# ("commandExecution/approval", ...) were never ones Codex sends, so M6 counted nothing.
# A refusal is a constant: nothing Codex sends chooses it or shapes it, and `_grants_nothing` is
# checked again before one is written.
_REJECTION = "declined by codex-auto-resume"
DECLINE_ANSWERS = {
    # v2 CommandExecutionApprovalDecision / FileChangeApprovalDecision: "decline" - the agent is
    # told no and continues the turn ("cancel" would also interrupt it).
    "item/commandExecution/requestApproval": {"decision": "decline"},
    "item/fileChange/requestApproval": {"decision": "decline"},
    # v2 PermissionsRequestApprovalResponse: a GrantedPermissionProfile - granting nothing, for
    # this turn only, is the refusal (the schema has no decision word for it).
    "item/permissions/requestApproval": {"permissions": {}, "scope": "turn"},
    # v1 ReviewDecision: "denied" - not run, and the session continues and tries something else.
    "execCommandApproval": {"decision": {"denied": {"rejection": _REJECTION}}},
    "applyPatchApproval": {"decision": {"denied": {"rejection": _REJECTION}}},
    # ToolRequestUserInputResponse: no answer to any question.
    "item/tool/requestUserInput": {"answers": {}},
    # McpServerElicitationAction: "decline", with no content.
    "mcpServer/elicitation/request": {"action": "decline", "content": None},
}
DECLINED_REQUESTS = frozenset(DECLINE_ANSWERS)

# Every word the schema's response types grant something with: a decision that runs, allows,
# persists a rule or widens a policy. None of them is ever in anything this session sends.
ACCEPTING_WORDS = frozenset({
    "accept", "acceptForSession", "acceptWithExecpolicyAmendment", "applyNetworkPolicyAmendment",
    "approved", "approved_for_session", "approved_execpolicy_amendment",
    "approved_mcp_policy_amendment", "network_policy_amendment", "allow", "session",
})

# A request this session answers with nothing but an error: every method not named above, and
# above all those it must never answer - a token refresh, an attestation, a dynamic tool call -
# which stay refused as they always were.
_NOT_ANSWERED = {"code": -32601, "message": "declined by codex-auto-resume"}


def _words(value):
    """Every key and every string inside `value`."""
    if isinstance(value, dict):
        for key, item in value.items():
            yield key
            yield from _words(item)
    elif isinstance(value, (list, tuple)):
        for item in value:
            yield from _words(item)
    elif isinstance(value, str):
        yield value


def _grants_nothing(refusal) -> bool:
    """Whether a reply grants nothing: no accepting word anywhere in it, no permission, no answer,
    no elicited content, and no scope wider than this turn."""
    if not isinstance(refusal, dict):
        return False
    if any(word in ACCEPTING_WORDS for word in _words(refusal)):
        return False
    return (refusal.get("permissions", {}) == {} and refusal.get("answers", {}) == {}
            and refusal.get("content") is None and refusal.get("scope", "turn") == "turn")


def reply_to(request) -> dict:
    """The one reply this client sends to a request Codex makes of it: the schema's own refusal
    for an approval, a permission, an input or an elicitation request, and an error for anything
    else. Only the method's name chooses between them; nothing else in the request is read."""
    ident = request.get("id") if isinstance(request, dict) else None
    method = request.get("method") if isinstance(request, dict) else None
    if isinstance(method, str) and method not in FORBIDDEN_METHODS and method in DECLINE_ANSWERS:
        refusal = copy.deepcopy(DECLINE_ANSWERS[method])
        if _grants_nothing(refusal):
            return {"id": ident, "result": refusal}
    return {"id": ident, "error": dict(_NOT_ANSWERED)}


class SessionRefused(RuntimeError):
    """A method a session was asked for that its measurement did not declare, or that is
    forbidden outright. A static reason only - never a value, a path or a conversation."""


def _refused_by_codex(method, code):
    """Codex answered, and its answer was no: a measurement's result, not a failure to reach it.
    Raised as core's AdapterError, so a caller that knows only that still stops, and carrying the
    method and Codex's numeric error code - nothing Codex wrote in words. M3 on codex-cli
    0.158.0-alpha.2.1 (2026-09-26) was the case: an empty thread/queue/add is refused with -32600,
    and the harness first recorded that as "not reached"."""
    from antigravity_auto_resume_advanced.codex.legacy.errors import AdapterError

    class RefusedByCodex(AdapterError):
        pass
    refusal = RefusedByCodex("protocol_request_failed")
    refusal.method = method
    refusal.code = code if isinstance(code, int) and not isinstance(code, bool) else None
    return refusal


def methods_for(measurement) -> frozenset:
    """The methods `measurement` may call, `initialize` always among them and a forbidden method
    never, whatever the table says."""
    allowed = set(MEASUREMENT_METHODS[Measurement(measurement)]) - FORBIDDEN_METHODS
    return frozenset(allowed | {"initialize", "initialized"})


def methods_for_capability(capability) -> frozenset:
    """The methods a capability's route may call: its own row of CAPABILITY_METHODS, and of that
    only what some measurement also declared (MEASURED_METHODS) - core's usage read among them where a
    measurement declared it -, `initialize` always among them and a forbidden method never. A
    capability with no row may call nothing."""
    allowed = set(CAPABILITY_METHODS.get(capability, ())) & MEASURED_METHODS - FORBIDDEN_METHODS
    return frozenset(allowed | {"initialize", "initialized"})


def submitted(session, method, params=None):
    """v0.6.18: one request written now - inside a guard its caller holds (core's launch guard around a channel's first
    change of state) - and its answer awaited later, outside it: a callable that gives the answer, or raises what the
    request raised. A session with no `submit` (a test's) is called whole, now. Never raises itself."""
    try:
        submit, receive = getattr(session, "submit", None), getattr(session, "receive", None)
        if callable(submit) and callable(receive):
            sequence = submit(method, params)
            return lambda: receive(method, sequence, params)
        result = session.call(method, params)
        return lambda: result
    except Exception as exc:
        failure = exc

        def again():
            raise failure
        return again


class Session:
    """A one-turn App Server helper for one measurement, over `codex app-server --stdio`.

    `backend` is core's `codex.transport.Backend`, for the argv and the environment core uses
    (analytics and telemetry off); `measurement` fixes the methods this session may call. It is
    a context manager: it initialises, checks the home and platform as core's helper does, and
    on exit unsubscribes from anything it subscribed to and shuts the process. Nothing here
    sends a continuation - only core does (A1); a session reads, sets a goal or adds a queue
    item, and observes.

    Opened for a `capability` instead, it may call only that capability's row of
    CAPABILITY_METHODS: the marker-free continuation's channel opens one to add the one item core
    hands it, the way the measurement that proved the call opened one.
    """
    def __init__(self, backend, measurement=None, *, capability=None, config=()):
        if (measurement is None) == (capability is None):
            raise ValueError("a session is opened for one measurement or one capability")
        self.backend = backend
        # v0.6.16-beta.4: Codex's own `-c key=value` settings the server starts with (codex/headless.HEADLESS_CONFIG).
        self.config = tuple(config)
        self.measurement = Measurement(measurement) if measurement is not None else None
        self.allowed = (methods_for(self.measurement) if capability is None
                        else methods_for_capability(capability))
        self.process = None
        self.sequence = 0
        self.responses = queue.Queue(maxsize=128)
        self.events = queue.Queue(maxsize=1024)
        # What was declined with a refusal and what was refused with an error, counted by the
        # method Codex asked - in memory only; a record keeps the total and never the names.
        self.declined = Counter()
        self.refused = Counter()
        self._subscribed = []
        self.write_lock = threading.Lock()
        self.count_lock = threading.Lock()

    def __enter__(self):
        self.backend._compatible()
        settings = [part for key, value in self.config for part in ("-c", "%s=%s" % (key, value))]
        self.process = S.Popen(self.backend._argv() + settings + ["app-server", "--stdio"],
                               stdin=S.PIPE, stdout=S.PIPE, stderr=S.DEVNULL, text=True,
                               encoding="utf-8", errors="replace", bufsize=1,
                               creationflags=NO_WINDOW, close_fds=True, shell=False,
                               cwd=str(self.backend.codex_home), env=self.backend._environment())
        # Counted as our own app server by the pid and creation time of this spawn (core's pairing.own_server): a
        # route's last look takes the writer lock it holds after thread/resume as no other holder (engine/routes.py).
        self._own = own_server(getattr(self.process, "pid", None))
        try:
            self.reader = threading.Thread(target=self._read, daemon=True)
            self.reader.start()
            from antigravity_auto_resume.config import version as product_version
            from antigravity_auto_resume_advanced.codex.legacy.errors import AdapterError
            response = self.call("initialize", {"clientInfo": {"name": "antigravity_auto_resume",
                                                               "version": product_version()},
                                                "capabilities": {"experimentalApi": True}})
            if not isinstance(response, dict) or Path(response.get("codexHome", "")).resolve() != self.backend.codex_home:
                raise AdapterError("protocol_home_mismatch")
            self._write({"method": "initialized"})
            return self
        except BaseException:
            self.__exit__()
            raise

    def _write(self, payload):
        with self.write_lock:
            self.process.stdin.write(json.dumps(payload, ensure_ascii=False, allow_nan=False) + "\n")
            self.process.stdin.flush()

    def _read(self):
        try:
            while True:
                # v0.6.22: core's bounded read - a line over a megabyte (a message's pictures echoed inline) no
                # longer ends this reader; an answer too large to keep comes as its id with OVERSIZE (appserver.py).
                value = next_message(self.process.stdout)
                if value is None:
                    return
                if value is SKIPPED:
                    continue
                if "id" in value and "method" in value:
                    # A request from Codex: answer it with its refusal (or an error), then count
                    # it by what it asked.
                    reply = reply_to(value)
                    self._write(reply)
                    method = value.get("method")
                    with self.count_lock:
                        (self.declined if "result" in reply else self.refused)[
                            method if isinstance(method, str) else "?"] += 1
                elif "id" in value and ("result" in value or "error" in value):
                    try:
                        self.responses.put_nowait(value)
                    except queue.Full:
                        return
                elif "method" in value:
                    try:
                        self.events.put_nowait(value)
                    except queue.Full:
                        pass
        except (OSError, ValueError):
            return

    def call(self, method, params=None):
        return self.receive(method, self.submit(method, params), params)

    def submit(self, method, params=None) -> int:
        """Write one request, and wait for nothing: its sequence number, for `receive`. What a caller makes
        inside a guard it holds for that one write alone (v0.6.14: a reset credit's consume, made inside
        core's errand guard, its answer awaited outside it - engine/credits.py)."""
        if method not in self.allowed:
            raise SessionRefused("method not permitted for this session")
        from antigravity_auto_resume_advanced.codex.legacy.errors import AdapterError
        self.sequence += 1
        sequence = self.sequence
        # Every request carries `params`, an empty object where there are none: codex-cli
        # 0.158.0-alpha.2.1 refuses thread/loaded/list without it ("missing field `params`",
        # -32600), which made M1's probe fail on its own malformed call (2026-09-26).
        request = {"id": sequence, "method": method, "params": {} if params is None else params}
        if method == "thread/resume" and isinstance(params, dict) and params.get("threadId"):
            self._subscribed.append(params["threadId"])
        try:
            self._write(request)
        except (OSError, ValueError):
            raise AdapterError("protocol_unavailable") from None
        return sequence

    def receive(self, method, sequence, params=None, seconds=25):
        """The answer to the request `submit` wrote as `sequence`, waited for up to `seconds`: its result,
        or Codex's refusal raised (`_refused_by_codex`), or AdapterError where none came."""
        from antigravity_auto_resume_advanced.codex.legacy.errors import AdapterError
        try:
            deadline = time.monotonic() + seconds
            while time.monotonic() < deadline:
                response = self.responses.get(timeout=max(0.01, deadline - time.monotonic()))
                if response.get("id") != sequence:
                    continue
                if "error" in response:
                    error = response.get("error")
                    raise _refused_by_codex(method, error.get("code") if isinstance(error, dict) else None)
                if method == "thread/unsubscribe" and isinstance(params, dict):
                    # Unsubscribed by the caller: the exit need not do it again.
                    self._subscribed = [thread for thread in self._subscribed
                                        if thread != params.get("threadId")]
                return response.get("result")
        except (queue.Empty, OSError, ValueError):
            raise AdapterError("protocol_unavailable") from None
        raise AdapterError("protocol_timeout")

    def declined_count(self) -> int:
        """How many requests were answered with their refusal so far."""
        with self.count_lock:
            return sum(self.declined.values())

    def drain_events(self) -> list:
        """Every notification seen so far, taken from the queue. Codes and shapes only - the
        caller reads whether a status changed or a turn ended, never any text they carried."""
        seen = []
        while True:
            try:
                seen.append(self.events.get_nowait())
            except queue.Empty:
                return seen

    def __exit__(self, *unused):
        process = self.process
        if process is None:
            return
        try:
            for thread_id in self._subscribed:
                if "thread/unsubscribe" in self.allowed:
                    try:
                        self.call("thread/unsubscribe", {"threadId": thread_id})
                    except Exception:
                        pass
            if process.stdin:
                try:
                    process.stdin.close()
                except OSError:
                    pass
            try:
                process.wait(timeout=4)
            except S.TimeoutExpired:
                process.terminate()      # only our own one-turn helper
                process.wait(timeout=4)
        finally:
            own_server_gone(getattr(self, "_own", None))
            if getattr(self, "reader", None) is not None:
                self.reader.join(timeout=1)
            if process.stdout:
                process.stdout.close()
