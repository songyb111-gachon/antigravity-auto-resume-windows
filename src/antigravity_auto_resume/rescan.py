"""Rescan and reconcile (v0.6.16, issue #39): every waiting recovery looked at again, on a person's word.

A wait can outlive what it waits for. Codex can carry a conversation's work on in a file the watcher had not
followed yet (issue #30, which v0.6.16-beta.3 follows), or a person can work on in the conversation while a
recovery is held, postponed or paused - when the watcher does not look at it - and the wait stays on the Pending
page. This answers, for each waiting record, with the watcher's own rules and nothing copied from them:

* RETIRED, only on proof that a person's newer work came after its failure: its exact failed turn - that turn
  id, at the ordinal the record holds, across a split (codex/history.py `turn_observation`) - and after it a turn
  a person started, which no continuation or message of this product's started or joined (`persons`): the turns
  the engine itself calls foreign (engine/compaction.py, engine/plugrecords.py `persons_turns`), less any whose
  user messages carry a proof of any record this product holds of the conversation. What Codex's history already
  holds of that happened, so this is read whether or not the history has caught up. Where it has not, and the
  history proves nothing, the conversation's current file is read for the same proof (codex/rollout.py
  `superseded_in`): the failed turn's own end, then a person's message - never where a continuation of this
  product's was sent with no marker, which that file could not tell from a person's;
* RECHECKED, where the history is exactly current and the record is still its conversation's latest failure
  (engine/detect.py `valid_interruption`). Nothing about it changes: it waits as it did, and the watcher still
  checks it through every gate - reset grace, postponements, holds, consent, budgets - at its own time;
* UNRESOLVED, for everything else: a history behind with no proof, a file too large or unreadable, a home no
  longer in Settings, a latest turn that changed with no person's turn after it, or out of time. It stays as it
  is, and is said to be unresolved.

What is found is applied by the control layer (control/actions.py `rescan_pending`), which reads each record
again in the transaction that applies it and skips one that changed meanwhile. Read only here: nothing is sent,
nothing is written to Codex, no budget is touched - the engines this builds have no backend and no store.
"""
from __future__ import annotations

import time

from .antigravity import AntigravitySource, delivery, paths as desktop
from .antigravity.source import step_turn_id
from .antigravity.transcript import TranscriptTooLarge
from .domain import ids
from .engine import Engine
from .runtime.homes import desktop_home
from .store.actions import RECHECKED, RETIRED, UNRESOLVED

# The longest the records are judged for, well under the Dashboard's wait for a bridge answer (gui/Dashboard.cs,
# 30 s): a record not reached by then is unresolved.
SECONDS = 20.0
# Why a record is unresolved, as the answer says it.
STALE, CHANGED_LATEST, UNREADABLE, TOO_LARGE, MARKER_FREE, HOME_UNKNOWN, OUT_OF_TIME, ROLLED_BACK = (
    "projection_stale", "latest_turn_changed", "unreadable", "too_large", "marker_free", "home_unknown",
    "out_of_time", "rolled_back")
# A later turn whose row the history holds before its person's message: it stays unresolved, whatever else is read.
UNPROJECTED = "message_not_projected"
# The reason a retired record is stopped with: the engine's own, for a later turn (engine/detect.py).
LATER_TURN = "later_turn_exists"
# What a source's `rescan_evidence` answers for a failed turn its history could not settle (v0.6.26's words, from
# the Codex rollout reader that is gone): a person's later message, a file too large or unreadable to tell, or a
# rollback after the turn - and anything else, such as the Desktop's "still_latest", which proves nothing here.
EVIDENCE_LATER_MESSAGE, EVIDENCE_TOO_LARGE, EVIDENCE_UNREADABLE, EVIDENCE_ROLLED_BACK = (
    "later_message", "too_large", "unreadable", "rolled_back")


def proofs(kin) -> tuple:
    """(every proof a continuation of this product's may carry in the conversation, whether one went with no marker):
    each record's markers - its own and its key's long and short forms - and the client id a marker-free one was
    queued under (engine/delivery.py `proof`), for `kin`, every record this product holds of the conversation."""
    found, free = set(), False
    for row in kin:
        key = row["interruption_id"]
        found.update(ids.record_markers(key))
        if row.get("marker"):
            found.add(row["marker"])
        client = row.get("recovery_client_id")
        if client is not None and client == ids.continuation_client_id(key):
            found.add(client)
            free = True
    return tuple(sorted(proof for proof in found if ids.is_delivery_proof(proof))), free


def persons(engine, row, ours) -> tuple:
    """The turns after the record's exact failed turn that a person started: none unless that turn is found in the
    history at the ordinal the record holds (the anchor); then those the engine calls foreign and whose first user
    message is a person's (payload.later_turn's later_turn_exists), less any a proof in `ours` is in and any whose user
    messages carry a marker of this product's at all (ids.MARKER_PREFIX, as the file is read): a wrap-up's, say, whose
    record only the edition's plug holds. Returns (those turns, whether one such turn's user message is not in the history
    yet): a turn row the history holds before its message - it may be behind - proves nothing, and decides nothing
    else either (`judge`)."""
    source, thread = engine.source, row["thread_id"]
    proof = engine.proof(row)
    seen = source.turn_observation(thread, row["turn_id"], proof)
    if not seen.get("found") or seen.get("ordinal") != row["ordinal"]:
        return [], False
    found, unprojected = [], False
    for turn in engine.persons_turns(thread, source.later_turns(thread, row["ordinal"], proof)):
        if turn["turn_id"] is None or turn.get("reason") != LATER_TURN or not engine.foreign(row, turn):
            continue
        if source.turn_markers(thread, turn["turn_id"], ours):
            continue                     # one of this product's continuations started it, or is in it
        observed = source.turn_observation(thread, turn["turn_id"], proof)
        if observed.get("branded_user_messages", 1):
            continue                     # a message of this product's is in it, whichever record it was
        if not observed.get("foreign_user_messages"):
            unprojected = True           # its row is there, its person's message not yet
            continue
        found.append(turn)
    return found, unprojected


def _desktop_judge(engine, row) -> tuple:
    source, thread, anchor = engine.source, row["thread_id"], row["ordinal"]
    if not ids.is_uuid(thread) or type(anchor) is not int or anchor < 0:
        return UNRESOLVED, "stop_step_missing"
    if step_turn_id(thread, anchor) != row["turn_id"]:
        return UNRESOLVED, "stop_step_missing"
    steps = source.conversation_steps(thread)
    if not any(step["idx"] == anchor and step["step_type"] == 17 for step in steps):
        return UNRESOLVED, "stop_step_missing"
    parsed = source.read_conversation(thread)
    if not parsed["exists"]:
        return UNRESOLVED, "transcript_missing"
    newer = [step for step in steps if step["idx"] > anchor]
    inputs = {step["idx"] for step in newer if step["step_type"] == 14}
    users = delivery.user_input_after(parsed, anchor)
    if inputs != users.keys() or any(user is None for user in users.values()):
        return UNRESOLVED, UNPROJECTED
    if inputs:
        ours, _ = proofs([row])
        matches = [idx for idx, user in users.items() if set(ours).intersection(user["markers"])]
        if len(matches) == 1:
            return RETIRED, delivery.CONFIRMED
        if matches:
            return UNRESOLVED, "duplicate_marker"
        for user in users.values():
            if (user["source"] == "USER_EXPLICIT" and user["status"] == "DONE"
                    and not user["markers"]):
                return RETIRED, LATER_TURN
        return UNRESOLVED, "later_user_unproven"
    if newer or (parsed["last_step_index"] is not None and parsed["last_step_index"] > anchor):
        return UNRESOLVED, "later_user_unproven"
    if not engine.fresh_throughout(thread, engine.clock()):
        return UNRESOLVED, STALE
    return (RECHECKED, None) if engine.valid_interruption(row) else (UNRESOLVED, CHANGED_LATEST)


def judge(engine, row, kin, deadline=None) -> tuple:
    """(outcome, reason) for one waiting record, by `engine` - the watcher's own rules, for the record's own home.
    RETIRED only on proof; RECHECKED only with current history; UNRESOLVED otherwise."""
    if deadline is not None and time.monotonic() > deadline:
        return UNRESOLVED, OUT_OF_TIME
    thread = row["thread_id"]
    if isinstance(engine.source, AntigravitySource):
        try:
            return _desktop_judge(engine, row)
        except TranscriptTooLarge:
            return UNRESOLVED, TOO_LARGE
        except Exception:
            return UNRESOLVED, UNREADABLE
    ours, free = proofs(kin)
    try:
        found, unprojected = persons(engine, row, ours)
    except Exception:
        return UNRESOLVED, UNREADABLE
    if found:
        return RETIRED, LATER_TURN
    if unprojected:
        return UNRESOLVED, UNPROJECTED
    try:
        current = engine.fresh_throughout(thread, engine.clock())       # exactly current now, no grace
    except Exception:
        current = False
    if current:
        try:
            still = engine.valid_interruption(row)
        except Exception:
            return UNRESOLVED, UNREADABLE
        return (RECHECKED, None) if still else (UNRESOLVED, CHANGED_LATEST)
    if free:
        return UNRESOLVED, MARKER_FREE
    try:
        found = engine.source.rescan_evidence(thread, row["turn_id"])
    except Exception:
        found = EVIDENCE_UNREADABLE
    if found == EVIDENCE_LATER_MESSAGE:
        return RETIRED, LATER_TURN
    # A rollback after the failed turn's end - which Codex's history, not the file, says the outcome of - proves nothing.
    return UNRESOLVED, {EVIDENCE_TOO_LARGE: TOO_LARGE, EVIDENCE_UNREADABLE: UNREADABLE,
                        EVIDENCE_ROLLED_BACK: ROLLED_BACK}.get(found, STALE)


def sources_for(control) -> dict:
    """Use the watcher's one Desktop home. Legacy records retain their original namespace."""
    home = desktop_home()
    return {desktop.record_home_key(home): AntigravitySource(home)} if home is not None else {}


def judge_for(control, sources=None, *, now=None, seconds=SECONDS):
    """judge(row, kin) for control.rescan_pending: each record judged by an engine of its own home's - one that
    has no backend and no store, so it can read and nothing else - within `seconds` from the first record."""
    sources = sources_for(control) if sources is None else sources
    now = time.time() if now is None else now
    engines, deadline = {}, time.monotonic() + seconds

    def judged(row, kin):
        key = row.get("home_key") or ""
        if key not in sources:
            home = desktop_home()
            plug = getattr(control, "plug", None)
            reader = plug.source_for_home(home, key) if home is not None and plug is not None else None
            if reader is None:
                return UNRESOLVED, HOME_UNKNOWN
            sources[key] = reader
        if key not in engines:
            engines[key] = Engine(None, sources[key], None, clock=lambda: now, home_key=key)
        return judge(engines[key], row, kin, deadline)
    return judged
