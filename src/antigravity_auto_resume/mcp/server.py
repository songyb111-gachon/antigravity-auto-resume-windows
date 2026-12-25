"""An MCP server so the product can be managed from inside Antigravity.

What this is: a typed front end. Every tool here calls the same validated control layer
the command line, the Antigravity skill and the settings window call, so a value set from an
Antigravity conversation is the same value the window shows.

What this is deliberately not:

* **Not a second recovery engine.** No tool detects a failure, schedules an attempt,
  reserves an interruption or sends a continuation. The watcher stays the only thing
  that recovers, and it keeps running when this server is not.
* **Not a second scheduler.** The one tool that mentions timing brings a record's next
  attempt forward; it does not decide whether that attempt happens.
* **Not a second database.** Nothing here writes SQL or reads the state file directly.

This server starts nothing by itself. An app may run each MCP server in a job object that ends what the
server started (v0.6.9 measured that of Codex), and a watcher started there would die with the server, so
`Control.start_for_codex` - the start the app's own opening would ask for - refuses in such a job and records
what the job said. No surface offers the setting it would have read. What a person or a model asks for with
`start_watcher` is started, and the job is read each time: where it ends what it holds, the reply says the
watcher lasts only until Antigravity ends this server rather than reporting a lasting start.

The safety consequence matters more than the architecture: a model driving these tools
cannot make recovery less careful. It cannot retry an unclassified failure, resolve a
conversation by title, resend an uncertain submission or force a send - not because it
is asked not to, but because no such call exists.

Transport is newline-delimited JSON-RPC on stdin/stdout, which is what MCP's stdio
transport is. Nothing but protocol messages may ever reach stdout: a stray print would
corrupt the stream, so diagnostics go to stderr.

The edition's plug may offer tools of its own after core's (P10, v0.6.11): each is checked as a
declaration before a client sees it (`tools.plugged_tools`), its arguments are checked as core's
are, and a call to it is answered by the plug and by nothing else. The standard edition's plug is
never asked, so its list and its refusals are what they always were.
"""
from __future__ import annotations

import json
import math
import sys
import time

from .. import brand, config, controlcli, l10n, reasons as _reasons
from ..control import Control, ControlError, FALLBACK_CODE
from ..control.codexstart import CONFIRM_SECONDS
from ..domain.plug import DEFER, Surface
from ..settings import DASHBOARD_ONLY
from .tools import APP_MIME, RESOURCES, SETTINGS_UI, TOOLS, plugged_tools, settings_schema



# v0.6.18: settings that hold a path a person chose, said only as whether one is set - as diagnostics.py says them.
PATH_SETTINGS = frozenset({"codex_exe"})
# Keys kept out of every MCP reply: Dashboard-only settings and the legacy `codex_homes` status entry.
_STRIPPED = DASHBOARD_ONLY | {"codex_homes"}
_OLDER_LEFT_OUT = " That is as many as one list holds: finished recoveries older than these are not in it."


def _whole_minutes(value):
    """A whole number a client wrote as `30.0`, which JSON Schema's `integer` accepts too; anything else as given."""
    if type(value) is float and math.isfinite(value) and value.is_integer() and abs(value) < 1e15:
        return int(value)
    return value


def _no_homes(value):
    """`value` with Dashboard-only keys and path settings redacted before a reply leaves through MCP."""
    if isinstance(value, dict):
        return {key: (("<set>" if item else None) if key in PATH_SETTINGS else _no_homes(item))
                for key, item in value.items() if key not in _STRIPPED}
    if isinstance(value, list):
        return [_no_homes(item) for item in value]
    return value


class UnknownName(LookupError):
    """A tool or resource this server does not have (v0.6.18): the one lookup answered as invalid params, in its
    own static words. Any other LookupError - a KeyError or IndexError from inside a handler - is an internal
    error, whose text never goes out."""


PROTOCOL_VERSION = "2025-06-18"
SUPPORTED_PROTOCOLS = (PROTOCOL_VERSION, "2025-03-26", "2024-11-05")
SERVER_NAME = "antigravity-auto-resume"
# How long a finished server waits for its start-with-the-app launch (control.start_for_codex),
# and never more: the thread is a daemon, so once the grace is up the interpreter does not wait
# for it at exit. Without that, the advanced WMI route's PowerShell runs on this thread under a
# 30 s timeout (advanced control/codexstart.py), and a finished server process could linger for
# up to that long. The watcher's own single-instance mutex settles any launch cut short here.
STARTER_GRACE_SECONDS = 3.0

# JSON-RPC error codes we actually use.
PARSE_ERROR = -32700
INVALID_REQUEST = -32600
METHOD_NOT_FOUND = -32601
INVALID_PARAMS = -32602
INTERNAL_ERROR = -32603


class Server:
    """One connection. Synchronous by design: the control layer is not concurrent."""

    def __init__(self, control: Control, stream_in=None, stream_out=None):
        self.control = control
        self.stream_in = stream_in if stream_in is not None else sys.stdin
        self.stream_out = stream_out if stream_out is not None else sys.stdout
        self.initialized = False

    # ------------------------------------------------------------------ transport
    def serve(self) -> int:
        for line in self.stream_in:
            # A UTF-8 BOM ahead of the first message is a Windows fact of life - any
            # tool that wrote the stream with a default text writer put one there - and
            # rejecting it would fail the handshake and nothing else.
            line = line.lstrip("﻿").strip()
            if not line:
                continue
            try:
                message = json.loads(line)
            except ValueError:
                self._write(self._error(None, PARSE_ERROR, "invalid JSON"))
                continue
            for response in self._dispatch(message):
                self._write(response)
        return 0

    def _write(self, payload) -> None:
        if payload is None:
            return
        failed = self._error(payload.get("id"), INTERNAL_ERROR, "the request could not be completed")
        self.stream_out.write(controlcli.encode(payload, failed, dict(failed, id=None)) + "\n")
        self.stream_out.flush()

    def _dispatch(self, message):
        """A batch is a list; a single message is an object. Notifications get nothing."""
        if isinstance(message, list):
            for item in message:
                yield from self._dispatch(item)
            return
        if not isinstance(message, dict):
            yield self._error(None, INVALID_REQUEST, "message must be an object")
            return
        response = self.handle(message)
        if response is not None:
            yield response

    # ------------------------------------------------------------------- protocol
    @staticmethod
    def _error(request_id, code, message):
        return {"jsonrpc": "2.0", "id": request_id, "error": {"code": code, "message": message}}

    @staticmethod
    def _result(request_id, result):
        return {"jsonrpc": "2.0", "id": request_id, "result": result}

    def handle(self, message):
        # Check the envelope before any method can reach the control layer. In
        # particular, a false-y malformed value is not the same as an omitted one.
        method = message.get("method")
        request_id = message.get("id")
        valid_id = (request_id is None or isinstance(request_id, str)
                    or type(request_id) is int
                    or (type(request_id) is float and math.isfinite(request_id)))
        if (message.get("jsonrpc") != "2.0" or not isinstance(method, str)
                or not valid_id):
            return self._error(request_id if valid_id else None, INVALID_REQUEST,
                               "invalid JSON-RPC request")
        if "id" not in message:
            # A notification. Nothing may be written in reply, ever.
            return None
        params = message.get("params", {})
        if not isinstance(params, dict):
            return self._error(request_id, INVALID_PARAMS, "params must be an object")
        try:
            if method == "initialize":
                return self._result(request_id, self._initialize(params))
            if method == "ping":
                return self._result(request_id, {})
            if method == "tools/list":
                return self._result(request_id, {"tools": TOOLS + self._plugged_tools()})
            if method == "resources/list":
                return self._result(request_id, {"resources": RESOURCES})
            if method == "resources/templates/list":
                return self._result(request_id, {"resourceTemplates": []})
            if method == "prompts/list":
                return self._result(request_id, {"prompts": []})
            if method == "resources/read":
                return self._result(request_id, self._read_resource(params))
            if method == "tools/call":
                return self._result(request_id, self._call_tool(params))
        except ControlError as exc:
            # A rejected request is a tool-level failure, not a protocol failure: the
            # model should read the reason and correct itself, not lose the connection.
            return self._result(request_id, self._failure(str(exc), exc.code))
        except UnknownName as exc:
            return self._error(request_id, INVALID_PARAMS, str(exc))
        except Exception:
            return self._error(request_id, INTERNAL_ERROR, "the request could not be completed")
        return self._error(request_id, METHOD_NOT_FOUND, "unknown method: %s" % method)

    def _initialize(self, params) -> dict:
        self.initialized = True
        requested = params.get("protocolVersion")
        version = requested if requested in SUPPORTED_PROTOCOLS else PROTOCOL_VERSION
        return {
            "protocolVersion": version,
            "capabilities": {"tools": {"listChanged": False},
                             "resources": {"subscribe": False, "listChanged": False}},
            "serverInfo": {"name": SERVER_NAME, "version": self._version()},
            "instructions": (
                "Manage Antigravity Auto Resume, which recovers the exact Antigravity conversation an "
                "interruption stopped. Use open_settings when the user wants to see or "
                "change how it behaves. Identify a pending recovery only by the exact "
                "interruption id from list_pending; never by title, project or recency. "
                "There is no way to retry an unclassified failure or to force a send, "
                "and asking for one is not an oversight to work around."),
        }

    def _version(self) -> str:
        try:
            return str(self.control.get_status().get("version") or "unknown")
        except Exception:
            return "unknown"

    def _read_resource(self, params) -> dict:
        uri = params.get("uri")
        if uri != SETTINGS_UI:
            raise UnknownName("unknown resource")
        from .panel import settings_page
        l10n.set_preference(self.control.get_settings().get("interface_language"))
        # Where it opens is the tool's to say (tools.PANEL_ENTRYPOINTS). The page loads nothing, so it asks for no
        # domain and no permission: the app's own default, which refuses every connection, is what it runs under.
        return {"contents": [{"uri": SETTINGS_UI, "mimeType": APP_MIME,
                              "text": settings_page(day=brand.day_look_at(time.time()))}]}

    # ---------------------------------------------------------------------- tools
    @staticmethod
    def _failure(message: str, code: str) -> dict:
        """A refused call: the sentence a reader gets, and the same refusal as a value.

        The sentence is untouched - it is what the model reads and what a bug report
        quotes. Beside it travels that refusal's code, one of the closed set the control
        layer publishes, in the same `structuredContent` a successful call already
        carries and under the same `error_code` name the bridge answers with. The code is
        the only part of a refusal a front end can say in another language; without it the
        settings panel could do nothing but frame an English sentence in Korean.

        Nothing else goes in. A code from a closed set is a machine value that carries no
        content of its own - free text here would, and this reply is part of what
        Antigravity sends on.
        """
        return {"isError": True, "content": [{"type": "text", "text": message}],
                "structuredContent": {"error_code": code}}

    @staticmethod
    def _reply(summary: str, data: dict, meta=None) -> dict:
        result = {"content": [{"type": "text", "text": summary}], "structuredContent": _no_homes(data)}
        if meta:
            result["_meta"] = meta
        return result

    def _call_tool(self, params) -> dict:
        name = params.get("name")
        arguments = params.get("arguments", {})
        if not isinstance(arguments, dict):
            raise ControlError("arguments must be an object")
        tool = next((tool for tool in TOOLS if tool["name"] == name), None)
        plugged = None
        if tool is None:
            plugged = tool = next((tool for tool in self._plugged_tools() if tool["name"] == name), None)
        if tool is None:
            raise UnknownName("unknown tool")
        offered = tool["inputSchema"]["properties"]
        if set(arguments) - set(offered):
            raise ControlError("unrecognized tool arguments")
        if any(key not in arguments for key in tool["inputSchema"].get("required", ())):
            raise ControlError("missing required tool arguments")
        # Settings and identifiers receive their full validation in the control
        # layer; this flag used to coerce strings such as "false" to True.
        if "include_finished" in arguments and not isinstance(arguments["include_finished"], bool):
            raise ControlError("include_finished must be true or false")
        if plugged is not None:
            return self._plugged_call(name, arguments)
        handler = getattr(self, "_tool_" + name)
        return handler(arguments)

    def _plugged_tools(self) -> list:
        """P10: the tools the edition's plug offers after core's own, each checked as a
        declaration first (`tools.plugged_tools`). Asked afresh each time, like the status, and
        not at all in the standard edition."""
        plug = self.control.plug
        if plug.null:
            return []
        added = plug.surface(Surface.MCP, {"request": "tools"})
        return plugged_tools(None if added is DEFER else added.get("tools"))

    def _plugged_call(self, name, arguments) -> dict:
        """A call to one of the plug's own tools, answered by the plug and by nothing else.

        It answers a `summary` sentence and its `data`, the shape of every reply here, or a
        `refused` sentence, which goes back as any refusal does: the model reads why, beside the
        generic code, since only core's own refusals have words in every catalog. Anything else
        is a request that could not be completed. Nothing here sends, claims or starts anything
        for such a tool; what it does stays in the plug's own state."""
        answer = self.control.plug.surface(Surface.MCP, {"request": "call", "tool": name,
                                                          "arguments": dict(arguments)})
        if answer is not DEFER:
            refused, summary, data = answer.get("refused"), answer.get("summary"), answer.get("data")
            if isinstance(refused, str) and refused.strip():
                raise ControlError(refused[:300])
            if isinstance(summary, str) and isinstance(data, dict):
                return self._reply(summary[:500], data)
        raise ControlError(controlcli.GENERIC_ERROR)

    def _status(self) -> dict:
        """The shared status, with only public Desktop facts in the tool reply."""
        status = self.control.get_status()
        desktop = status.get("desktop")
        if isinstance(desktop, dict):
            public = {key: desktop[key] for key in ("home_found", "relay", "relay_reachable",
                                                    "app", "version", "agy_found",
                                                    # Where the version was read: a code, never the path.
                                                    "version_source",
                                                    # The gate's word for that version, and its data's sequence:
                                                    # codes and a number only (G8).
                                                    "compatibility", "compatibility_data") if key in desktop}
            status = dict(status, desktop=public, watcher=dict(status["watcher"], compatibility=public))
        return status

    def _snapshot(self) -> dict:
        """Everything the settings panel needs, in one read."""
        settings = self.control.get_settings()
        l10n.set_preference(settings.get("interface_language"))
        status = self._status()
        schema = self.control.describe_settings()
        unread = None
        try:
            pending = self.control.list_pending()
        except ControlError as exc:
            pending, unread = [], (str(exc), exc.code)
        except Exception:
            pending, unread = [], (controlcli.GENERIC_ERROR, FALLBACK_CODE)
        snapshot = {"status": status,
                    "schema": schema,
                    "settings": settings,
                    "pending": pending,
                    "reasons": list(_reasons.OFFERED),
                    "endonyms": l10n.offered_endonyms(),
                    "system_language": l10n.from_system()}
        if unread is not None:
            snapshot["pending_error"], snapshot["pending_error_code"] = unread
        return snapshot

    def _tool_open_settings(self, _arguments) -> dict:
        data = self._snapshot()
        status = data["status"]
        summary = ("Auto recovery is %s; the watcher is %s; %d pending." % (
            "on" if status["enabled"] else "paused",
            {True: "running", False: "not running"}.get(status["watcher_running"], "in an unknown state"),
            status["pending"]))
        return self._reply(summary, data)

    def _tool_get_status(self, _arguments) -> dict:
        status = self._status()
        return self._reply(
            "Auto recovery %s, watcher %s, %d pending, version %s." % (
                "enabled" if status["enabled"] else "paused",
                {True: "running", False: "not running"}.get(status["watcher_running"], "unknown"),
                status["pending"], status["version"]),
            status)

    def _tool_list_pending(self, arguments) -> dict:
        include = bool(arguments.get("include_finished"))
        if include:
            rows, left = self.control.history_and_waiting()
        else:
            rows, left = self.control.list_pending(include_terminal=False), False
        summary = "%d recover%s listed." % (len(rows), "y" if len(rows) == 1 else "ies")
        if left:
            summary += _OLDER_LEFT_OUT
        return self._reply(summary, {"pending": rows})

    def _tool_update_settings(self, arguments) -> dict:
        if not arguments:
            raise ControlError("name at least one setting to change")
        # Dashboard-only settings are refused by name whatever a schema offers.
        dashboard = sorted(set(arguments) & DASHBOARD_ONLY)
        if dashboard:
            raise ControlError("not changeable from Antigravity: %s" % ", ".join(dashboard))
        # The schema already omits them; a client that ignores the schema is refused here.
        offered = set(settings_schema()["properties"])
        refused = sorted(set(arguments) - offered)
        if refused:
            raise ControlError("not changeable from Antigravity: %s" % ", ".join(refused))
        values = self.control.update_settings(arguments)
        return self._reply("Updated %s." % ", ".join(sorted(arguments)), {"settings": values})

    def _tool_preview_recovery_message(self, arguments) -> dict:
        changes = arguments.get("changes")
        if changes is not None:
            if not isinstance(changes, dict):
                raise ControlError("changes must be an object")
            allowed = {"interface_language", "continuation_language", "continuation_style",
                       "custom_message_mode"}
            if set(changes) - allowed:
                raise ControlError("only language and style can be previewed from Antigravity")
        preview = self.control.preview_continuation(arguments.get("category"), changes)
        return self._reply(preview["text"], {"preview": preview})

    def _tool_restore_default_settings(self, _arguments) -> dict:
        return self._reply("Settings restored to their defaults.",
                           {"settings": self.control.restore_defaults()})

    def _tool_pause_auto_recovery(self, _arguments) -> dict:
        result = self.control.set_enabled(False)
        return self._reply("Automatic recovery is paused. Nothing will be sent until it is resumed.",
                           result)

    def _tool_turn_off_power_action(self, _arguments) -> dict:
        """v0.6.12: off, from Antigravity - always allowed, because it only reduces automation. Nothing here arms."""
        result = self.control.disarm_power_action("mcp")
        return self._reply("The power action is off: this PC stays on when the recoveries finish."
                           if result["changed"] else "The power action was already off.", result)

    def _tool_resume_auto_recovery(self, _arguments) -> dict:
        result = self.control.set_enabled(True)
        return self._reply("Automatic recovery is on again. Every check still applies.", result)

    def _tool_cancel_recovery(self, arguments) -> dict:
        result = self.control.cancel_interruption(arguments.get("interruption_id"), actor="mcp")
        return self._reply(result["message"][:1].upper() + result["message"][1:] + ".", result)

    def _tool_reset_recovery_budget(self, arguments) -> dict:
        result = self.control.reset_recovery_budget(arguments.get("interruption_id"), actor="mcp")
        summary = "Attempts restored; it is waiting again. Nothing was sent."
        if result.get("note"):
            summary += " Note: " + result["note"] + "."
        return self._reply(summary, result)

    def _tool_postpone_recovery(self, arguments) -> dict:
        result = self.control.postpone(arguments.get("interruption_id"), arguments.get("thread_id"),
                                       preset=arguments.get("preset"),
                                       minutes=_whole_minutes(arguments.get("minutes")),
                                       actor="mcp")
        return self._reply("Postponed: nothing is sent for it before not_before. Nothing was sent; "
                           "every check still applies.", result)

    def _tool_release_hold(self, arguments) -> dict:
        result = self.control.release_hold(arguments.get("interruption_id"), arguments.get("thread_id"),
                                           actor="mcp")
        return self._reply("It may continue now. Nothing was sent; the watcher still runs every check.",
                           result)

    def _tool_disable_conversation_recovery(self, arguments) -> dict:
        result = self.control.cancel_thread(arguments.get("thread_id"), actor="mcp")
        return self._reply("Automatic recovery is off for that conversation.", result)

    def _tool_enable_conversation_recovery(self, arguments) -> dict:
        result = self.control.set_thread_enabled(arguments.get("thread_id"), True, actor="mcp")
        return self._reply("Automatic recovery is on again for that conversation. Nothing was "
                           "sent; every check still applies.", result)

    def _tool_get_recovery_statistics(self, arguments) -> dict:
        result = self.control.statistics(controlcli.statistics_days(arguments))
        rate = result.get("success_rate")
        return self._reply("%d interruptions, %d continuations sent, %d recovered; success rate %s." % (
            result["interruptions_detected"], result["continuations_submitted"],
            result["outcomes"]["recovered"],
            "not enough data yet" if rate is None else "%d%%" % round(rate * 100)), result)

    def _tool_get_recovery_timeline(self, arguments) -> dict:
        result = self.control.timeline(arguments.get("interruption_id"))
        return self._reply("%d events." % len(result["events"]), result)

    def _tool_clear_recovery_history(self, _arguments) -> dict:
        result = self.control.clear_history(actor="mcp")
        return self._reply("%d finished recoveries hidden; %d kept visible because they may still "
                           "change. Nothing was deleted." % (result["hidden"], result["kept"]), result)

    # What each outcome of a start actually means, in the caller's words. Only the
    # first of these says the watcher is running, and it is the only one that has been
    # told so by the same probe `get_status` uses. Reporting a launch as a running
    # watcher is what produced "The watcher is running." followed immediately by a
    # status saying it was not.
    START_WORDING = {
        "running": "The watcher is running.",
        "already-running": "It was already running; nothing to do.",
        # Deliberately the directory, not `logs/launcher.log`. That file is written by
        # the stable launcher, and `start_watcher` also has an entry-script path where
        # nothing writes it - so naming it sent the reader to a file that was not there
        # on exactly the route where the diagnosis mattered.
        "exited": "The watcher was started but stopped again straight away. "
                  "The logs directory in the installation says why; nothing is "
                  "watching right now.",
        "unconfirmed": "Watcher launch requested, but its running state could not be "
                       "confirmed. Ask for the status again in a moment.",
    }

    # How long a watcher started from here lasts, said after the state's own sentence whenever it
    # may be running. Antigravity ends this server's whole process tree when it quits, so the watcher
    # is started outside that tree (win/apart.py) and outlives Antigravity: measured on Desktop 2.38.0,
    # whose job ends nothing. A job could still end it - one that ends what it holds, which Start
    # watcher asks nothing of - when Antigravity closes, if not sooner. Keyed by
    # Control.launch_ends_with_job, read from the job each time: True, or None where Windows would not
    # say. False, the measured answer, needs no sentence. The reply carries it as `ends_with_antigravity`.
    #
    # The way out it names must be one a person can take. Not "start it from the Dashboard": the
    # Dashboard starts a watcher through the bridge with no breakaway, so the watcher joins the
    # Dashboard's own job, and a Dashboard opened from this watcher's icon, card or notification
    # is this watcher's child, in the same job too - and while this watcher runs there is nothing
    # for it to start. The Start menu's entry is opened by Windows, not by Antigravity or a watcher,
    # so a watcher started there once Antigravity has closed is in no job of Antigravity's; the
    # sign-in start is launched by Windows as well.
    ENDS_WITH_ANTIGRAVITY = {
        True: "It was started from inside Antigravity, which ends what its plugins start, so it stops "
              "when Antigravity closes, if not sooner. Once Antigravity has closed, open Antigravity Auto Resume "
              "from the Start menu and start it there, or turn on Run at Windows sign-in in the "
              "Dashboard so it starts with Windows.",
        None: "It was started from inside Antigravity, and Windows would not say whether Antigravity ends what "
              "its plugins start, so it may stop when Antigravity closes. If it does, open Antigravity Auto "
              "Resume from the Start menu and start it there, or turn on Run at Windows sign-in in "
              "the Dashboard so it starts with Windows.",
    }

    def _tool_start_watcher(self, _arguments) -> dict:
        result = self.control.start_watcher(on_its_own=True)
        summary = self.START_WORDING.get(result.get("state"), self.START_WORDING["unconfirmed"])
        if result.get("started"):
            # Only a start made here: a watcher that was already running was started elsewhere.
            ends = self.control.launch_ends_with_job()
            result["ends_with_antigravity"] = ends
            if ends is not False and result.get("state") != "exited":
                summary += " " + self.ENDS_WITH_ANTIGRAVITY[ends]
        return self._reply(summary, result)

    def _tool_retry_now(self, arguments) -> dict:
        result = self.control.request_retry_now(arguments.get("interruption_id"), actor="mcp")
        return self._reply(
            result["note"][:1].upper() + result["note"][1:] + ". The watcher still revalidates "
            "it, still needs the conversation open, and still refuses anything uncertain.", result)


def main(argv=None) -> int:
    import argparse

    parser = argparse.ArgumentParser(prog="antigravity-auto-resume-mcp", add_help=True)
    parser.add_argument("--home", help="runtime home (default: the installed location)")
    args = parser.parse_args(argv)
    home = args.home or config.installed_home()
    # Line buffering keeps a reply from sitting in a buffer while the client waits.
    try:
        controlcli.use_utf8(sys.stdout)
        controlcli.use_utf8(sys.stdin, newline=None)
    except AttributeError:
        pass
    control = Control(home)
    # v0.6.9, the start the app's own opening asks for: the app starts this server, so this is the moment
    # to start a watcher that is not running - beside the handshake, never in front of it. Only for an
    # installation (a home); a source checkout run without --home starts nothing. The server may be ended
    # within seconds, so the launch is made at once and given a moment to finish when the server is done,
    # and never more. Nothing offers the setting it reads, so it answers "off" (settings.NOT_YET_OFFERED).
    starter = None
    if home:
        import threading
        # v0.6.16-beta.3 (issue #31): and a watcher it started that ends at once is said so, a few
        # seconds on, where this server lives that long.
        starter = threading.Thread(target=control.start_for_codex, name="start-for-codex",
                                   kwargs={"confirm_seconds": CONFIRM_SECONDS}, daemon=True)
        starter.start()
    try:
        return Server(control).serve()
    finally:
        if starter is not None:
            starter.join(STARTER_GRACE_SECONDS)
