# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Codex's words and numbers, read the same way everywhere.

A status Codex gives, a time it writes, the JSON in a row: each is read through one function
here, so two readers cannot disagree about what a value means.
"""
from __future__ import annotations

import json

from antigravity_auto_resume import failures, machine
from antigravity_auto_resume.domain import errors


MAX_SCAN_BYTES = 8 * 1024 * 1024

MAX_META_BYTES = 256 * 1024

MAX_ITEM_BYTES = 1024 * 1024

# A person's own conversations in the Codex desktop app (A15), by what Codex records of them. thread_source is
# Codex's analytics label (codex-rs ThreadSource: user, subagent, guardian_review, memory_consolidation, or a
# feature's name), not a mark of whose a conversation is: the app leaves it unset on many conversations of its
# own - the sessions it copies in from another tool (Claude Code, forks made there included; a fork made in the
# Codex app is labelled user), 41 of 64 on the owner's PC (0.149 to 0.162),
# their rollout's first line without the key - and writes chatgpt_handoff on one ChatGPT handed over to it,
# opened as codex_work_desktop (issue #27). A copied-in turn carries no Codex error code, so nothing in such a
# conversation is detected until Codex itself runs a turn there that fails (A13, A16). The state row and the
# rollout must still say the same; a subagent, a review or a memory pass is never one of these.
OWN_THREAD_SOURCES = frozenset({"user", "chatgpt_handoff", None})
# v0.6.16-beta.3 (P19, plughands.Widening.EVERY_DESKTOP): the kinds Codex makes for itself, which nothing takes up
# however widely the plug asks - a subagent (its parent is told instead), a review, a memory pass, a conversation an
# agent made. A closed list: every other label, today's and tomorrow's, is taken up while the plug asks it.
INTERNAL_THREAD_SOURCES = frozenset({"subagent", "guardian_review", "memory_consolidation", "agent_created_thread"})


# v0.6.20 (issue #54): a conversation an agent made becomes the person's own in the turns they start from the input box -
# Codex records how each turn was started (rollout.turn_trigger), and "composer" is the person typing it.
AGENT_CREATED_THREAD, COMPOSER = "agent_created_thread", "composer"


def taken_thread_source(value, widened=frozenset(), composed=False) -> bool:
    """Whether a conversation labelled `value` is one this product takes up: a person's own (OWN_THREAD_SOURCES), or -
    while the plug widens to every desktop conversation (P19) - any label but INTERNAL_THREAD_SOURCES. The standard
    edition's `widened` is always empty, so this is OWN_THREAD_SOURCES exactly. An agent-made conversation is taken up
    only where `composed`: the failed turn itself was started from the input box (issue #54), in either edition."""
    if value == AGENT_CREATED_THREAD:
        return bool(composed)
    if value in OWN_THREAD_SOURCES:
        return True
    return ("every_desktop" in widened and isinstance(value, str) and 0 < len(value) <= 64
            and value not in INTERNAL_THREAD_SOURCES)
DESKTOP_ORIGINATORS = frozenset({"Codex Desktop", "codex_work_desktop"})
# v0.6.16-beta.4 (issue #37): a conversation started in the Codex CLI's TUI and continued in the Desktop app is the
# app's - Codex rewrites its threads row to source vscode when the app takes it over, while the rollout's first line
# keeps the CLI's originator and source - and a fork the app made of it keeps the originator with source vscode. Only
# with that row (codex/eligibility.py): a TUI conversation the app never took over (threads source cli) stays the
# edition's other_sessions' to name.
ADOPTED_ORIGINATORS = frozenset({"codex-tui"})
# v0.6.24 (issue #66): a conversation a person forked from a `codex exec` run into the Desktop app, and kept working in
# there, is the app's too - its threads row is the app's (source vscode, thread_source user) while the fork's first line
# keeps the exec run's originator, with source vscode and a forked_from_id. Only in that shape (codex/eligibility.py,
# "exec_forked"): a vscode row whose first line says codex_exec and names no fork is not proven a person's, and a
# standalone exec run (threads source exec) - the product's own ephemeral anchor request included - never is.
EXEC_FORK_ORIGINATORS = frozenset({"codex_exec"})
# v0.6.24 (the owner's word of 2026-11-19, "take up everything but what is confirmed"): while the plug widens to every
# desktop conversation (P19, EVERY_DESKTOP), a conversation on the app's row (source vscode) is taken up whatever its first
# line's originator but these - a closed deny-list of the originators confirmed not to be the app's desktop conversations:
# codex_vscode, the VS Code extension's own (MO, codex-cli 0.162.0-alpha.17.2), which the edition's IDE kind (P18) names
# instead. codex-tui is not on it: on the app's row it is a conversation the app took over or forked (issue #37), the app's.
# Nor is codex_exec: on the app's row it is a fork of an exec run (issue #66), and a standalone exec run's row says exec.
NOT_DESKTOP_ORIGINATORS = frozenset({"codex_vscode"})

KNOWN_STATUSES = errors.KNOWN_STATUSES

# Item types that count as a turn having produced something. Anything Codex adds later
# does not count until it is added here on purpose.
PROGRESS_ITEM_TYPES = frozenset({"agentMessage", "commandExecution", "fileChange", "mcpToolCall"})
# The same, in one order, for a query's parameters.
PROGRESS_KINDS = tuple(sorted(PROGRESS_ITEM_TYPES))


def _turn_status(value):
    if value is None:
        return None
    return value if value in KNOWN_STATUSES else "other"


def epoch(value) -> bool:
    return machine.epoch(value, *machine.EPOCH_CODEX, exact=True)


def _json(value):
    if not isinstance(value, str) or len(value) > MAX_ITEM_BYTES:
        return None
    try:
        return json.loads(value)
    except (ValueError, RecursionError):
        return None


def normalize(row) -> dict | None:
    """Classify the Codex error and pass only scalar evidence to the turn contract."""
    if not isinstance(row, dict):
        return None
    record = dict(row, ordinal=row.get("ordinal", row.get("rollout_ordinal")))
    # A row already normalized keeps its category, so it can be read again without raw evidence.
    if "category" not in record:
        if "error_json" in row:
            err = _json(row["error_json"])
            info = err.get("codexErrorInfo") if isinstance(err, dict) else None
            text = err.get("message") if isinstance(err, dict) else None
        else:
            info = row.get("error_info", row.get("codexErrorInfo"))
            text = row.get("message")
        # Only the category continues past this point, so no error text reaches state, logs or notices.
        # The structured Retry-After is the least the first wait may be (ladder.py), for temporary errors only.
        category = failures.classify(info, text) if row.get("status") == "failed" else None
        record["category"] = category
        record["retry_after"] = failures.retry_after(info) if category in failures.TRANSIENT else None
    return errors.normalize(record)


def error_shape(row) -> dict:
    """What a failed turn's error says of itself (failures.shape), read from its row as `normalize`
    reads it: Codex's code, a status, a form, whether a message exists - never the message. An error
    that is there and is no JSON object is unrecognised."""
    if "error_json" in row:
        raw = row["error_json"]
        err = _json(raw)
        if raw is not None and not isinstance(err, dict):
            return failures.shape(False)                     # there, and no object: unrecognised
        info = err.get("codexErrorInfo") if isinstance(err, dict) else None
        text = err.get("message") if isinstance(err, dict) else None
    else:
        info, text = row.get("error_info", row.get("codexErrorInfo")), row.get("message")
    return failures.shape(info, text)
