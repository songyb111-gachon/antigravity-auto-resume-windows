# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""P11: the one claim, counted across both editions' records and paid for before it is granted.

Core asks the plug's ledger last, inside `reserve_detailed`'s BEGIN IMMEDIATE and on its
connection, once every check of core's own has passed (store/claims.py). The ledger ATTACHes
advanced.sqlite to that connection there, so everything below is read and written under the one
lock the claim already holds, and commits with the claim or not at all - core takes back what it
wrote with a savepoint when it holds, or raises.

Two things are decided:

* The caps on one conversation, counted across both tables. Core allows one continuation in
  flight per conversation, five claims in 24 hours and fifteen minutes between them, and counts
  them in its own rows. This edition's records are claims too, so the claim is held when one of
  them is in flight on the conversation, or when they make the difference to the five or the
  fifteen minutes. With no record of this edition's on the conversation it holds nothing, so an
  installation with nothing on claims exactly what the standard edition claims.
* Spend before send. Each armed capability whose answer this dispatch carries - its words, its
  channel - pays one unit here, in the spend ledger, before the claim that leads to the send is
  granted. No unit left under its own ceilings or the global one, or a capability turned off
  since it answered, and the claim is held: a disarm always wins, and a ceiling is never passed.
  A capability's own day and conversation ceilings count its units; the global hourly one counts
  claims (v0.6.17), so the two or three capabilities one send carries cost it one of the 24
  sends an hour a person is told of, not two or three (state/spend.py, `counts`).

* A person's Send now (v0.6.14), SEND_NOW at P7: only with that capability's request of this very
  record, unused, under fifteen minutes old and made since the capability last stood where it stands
  (control/sendnow.py), which the claim uses - one click, one claim.
* A resend (v0.6.14), RESEND at P7: only one per standard record, by any capability - no RESEND_ONCE
  of it yet, and one written now, open for the sweep's duplicate watch (arming.py); and, for one paid
  by a capability that does not resend itself, only while it is kept on with Send again in the row
  this claim reads - not in the runtime's few seconds old states - so Send again turned off after P7
  answered sends nothing.

* A record of this edition's own (v0.6.14, P2): a message a person wrote, claimed in core's claim of it and
  launched in its launch guard (`record`), each with its `phase` - counted across both tables and paid for
  as a send is.

HOLD is all this can say. It never grants anything core would refuse.
"""
from __future__ import annotations

from antigravity_auto_resume import ladder
from antigravity_auto_resume.domain import ids
from antigravity_auto_resume.domain.plug import DEFER, Alternative, Point

from .registry import CORE_COOLDOWN_SECONDS, CORE_DAILY_CAP
from .engine.hookclaims import held as hook_held, spent_on
from .control.sendnow import fresh
from .state import ATTACHED
from .state.records import not_among, own_paced
from .vocabulary import ArmingState, Ceiling, KeepOn, OverrideKind, RecordState, RuleState

DAY = 86400


def ceiling_reached(counts, definition, global_hourly, verified=False):
    """The ceiling that leaves `definition` no unit, or None. The global one first: it is the
    one a person set. `verified` (v0.6.22, issue #59): the unit is for a reset core verified, which
    `definition` answered VERIFIED_RESET for and carries itself - for one that departs from A20 its
    ceiling for one conversation does not hold it; its day and the hour still do."""
    if counts["global_hour"] >= global_hourly:
        return Ceiling.GLOBAL_HOUR
    if counts["capability_day"] >= definition.ceilings.per_day:
        return Ceiling.CAPABILITY_DAY
    if (counts["conversation_day"] >= definition.ceilings.per_conversation
            and not (verified and "A20" in definition.departs_from)):
        return Ceiling.CONVERSATION_DAY
    return None


def core_claims(connection, thread_id, now) -> int:
    """Core's count of the conversation's claims in the last day, as core counts it (store/claims.py,
    recent_claim_count), on the claim's connection and so under its lock."""
    return connection.execute(
        "SELECT coalesce(sum(max(attempt_count, 1)), 0) FROM main.interruptions "
        "WHERE thread_id=? AND coalesce(submitted_at, last_claim_at) > ?",
        (thread_id, now - DAY)).fetchone()[0]


def held_by_records(connection, thread_id, now, own=(), cap=CORE_DAILY_CAP, paced=True) -> bool:
    """Whether this edition's records on `thread_id` hold a claim core's own rows allow. One of `own` - a capability
    with a pace of its own (state/records.own_paced, v0.6.19: the chat) - holds it only while in flight. And (v0.6.20)
    the Stop hook's continuations there, each a claim on the conversation as the caps count one
    (engine/hookclaims.spent_on). `cap` is the day the claim is counted against: core's five, or (v0.6.22, #59) the
    day core gives a verified reset (ladder.RESET_PER_DAY). `paced` off: a person asked for this one now, which passes the
    minutes between two sends, a message of theirs included, and nothing else."""
    hooks, hooked = spent_on(connection, ATTACHED, thread_id, now)
    row = connection.execute(
        "SELECT coalesce(sum(state=?), 0), "
        "coalesce(sum(CASE WHEN claimed_at > ? AND %s THEN max(claims, 1) ELSE 0 END), 0), "
        "max(CASE WHEN %s THEN claimed_at END) FROM %s.records WHERE thread_id=?"
        % (not_among(own), not_among(own), ATTACHED),
        (RecordState.IN_FLIGHT, now - DAY, *own, *own, thread_id)).fetchone()
    in_flight, recent, last = row[0], row[1], row[2]
    if in_flight:
        return True
    recent += hooks
    last = hooked if last is None or (hooked is not None and hooked > last) else last
    if recent:
        if core_claims(connection, thread_id, now) + recent >= cap:
            return True
    return paced and last is not None and now - last < CORE_COOLDOWN_SECONDS


class ClaimLedger:
    def __init__(self, state):
        self.state = state
        self.registry = state.registry

    def claim(self, connection, record, now, acted=(), verified=frozenset(), unvouched=False) -> object:
        """HOLD or DEFER for one claim of core's. `acted` is the capabilities whose answers the
        dispatch that claims it carries: {capability: the words it answered}, or a set of them, which
        answered no word. `verified` (v0.6.22, issue #59) is those of them that answered VERIFIED_RESET
        for it and carry it themselves - their channel or route - which core claims within its own
        spacing and a day of its own, not its five; and `unvouched`, whether one answered it and another
        channel carries the send: that send is held as core's five would hold it."""
        acted = acted if isinstance(acted, dict) else {capability: frozenset() for capability in acted}
        if not isinstance(record, dict) or not self.state.attach(connection):
            # No advanced state, so no record and no spend: nothing to count. An answer that was
            # taken cannot be paid for without one, and is not sent.
            return Alternative.HOLD if acted else DEFER
        thread_id, key = record.get("thread_id"), record.get("interruption_id")
        # v0.6.20: the Stop hook blocked this very turn - its continuation went in the turn, whatever the capability's
        # state now (engine/hookclaims.py).
        if hook_held(connection, ATTACHED, key, now):
            return Alternative.HOLD
        if held_by_records(connection, thread_id, now, own_paced(self.registry),
                           ladder.RESET_PER_DAY if verified else CORE_DAILY_CAP,
                           paced=not any(Alternative.SEND_NOW in words for words in acted.values())):
            return Alternative.HOLD
        if unvouched and core_claims(connection, thread_id, now) >= CORE_DAILY_CAP:
            return Alternative.HOLD
        if not acted:
            return DEFER
        global_hourly = connection.execute("SELECT global_hourly FROM %s.meta" % ATTACHED).fetchone()[0]
        paid = []                                 # the units this claim has written, by their spend ids
        at = None                                 # the one time they are written at (state/spend.claim_time)
        for capability in sorted(acted):
            definition = self.registry.get(capability)
            row = connection.execute("SELECT state, since FROM %s.arming WHERE capability=?" % ATTACHED,
                                     (capability,)).fetchone()
            if definition is None or row is None or row[0] != ArmingState.ARMED:
                return Alternative.HOLD
            # The hour is the one this claim found, for every capability of it: the units already paid
            # here are this send's own, named by their spend ids, and this send is one send (v0.6.17).
            counts = self.state.counts(connection, ATTACHED, capability, thread_id, now, paid=paid)
            if ceiling_reached(counts, definition, global_hourly, verified=capability in verified) is not None:
                return Alternative.HOLD
            if Alternative.RESEND in acted[capability] and not self._resend(connection, definition, key, now):
                return Alternative.HOLD
            if Alternative.SEND_NOW in acted[capability] and not self._sent_now(connection, capability, key, row[1], now):
                return Alternative.HOLD
            if Alternative.QUEUE_FOR_OPEN in acted[capability] and not self._for_open(connection, definition, key, now):
                return Alternative.HOLD
            if at is None:
                at = self.state.claim_time(connection, ATTACHED, key, now)
            paid.append(self.state.record_spend(connection, ATTACHED, capability, thread_id, key, at))
        return DEFER

    @staticmethod
    def _sent_now(connection, capability, key, since, now) -> bool:
        """Whether a person's Send now of standard record `key` stands for this claim, used if so: the
        capability's FORCE_ONCE of it, unused, fresh and made since `since` (control/sendnow.fresh)."""
        found = connection.execute("SELECT kind, created_at, used_at FROM %s.overrides WHERE interruption_id=? "
                                   "AND capability=?" % ATTACHED, (key, capability)).fetchone()
        if found is None or not fresh({"kind": found[0], "created_at": found[1], "used_at": found[2]}, since, now):
            return False
        connection.execute("UPDATE %s.overrides SET used_at=? WHERE interruption_id=? AND capability=?" % ATTACHED,
                           (now, key, capability))
        return True

    @staticmethod
    def _resend(connection, definition, key, now) -> bool:
        """Whether `definition` may pay for sending standard record `key` once more, written if so: no
        resend of it by any capability yet; for one that does not resend itself, Keep on and Send again
        both in its row now. The resend's RESEND_ONCE is written in the claim, open."""
        if not definition.resends:
            kept = {row[0] for row in connection.execute(
                "SELECT choice FROM %s.options WHERE capability=?" % ATTACHED, (definition.id,))}
            if not {str(KeepOn.KEEP_ON), str(KeepOn.SEND_AGAIN)} <= kept:
                return False
        if connection.execute("SELECT 1 FROM %s.overrides WHERE interruption_id=? AND kind=?" % ATTACHED,
                              (key, OverrideKind.RESEND_ONCE)).fetchone() is not None:
            return False
        connection.execute("INSERT OR REPLACE INTO %s.overrides (interruption_id, capability, kind, created_at, "
                           "used_at) VALUES (?,?,?,?,NULL)" % ATTACHED,
                           (key, definition.id, OverrideKind.RESEND_ONCE, now))
        return True

    @staticmethod
    def _for_open(connection, definition, key, now) -> bool:
        """Whether `definition` may pay for queueing standard record `key` for when its conversation is opened
        (v0.6.15-beta), written if so: once for each interruption - its QUEUE_FOR_OPEN override, written in the claim,
        is what the watch keeps the item queued by, and what refuses a second (engine/foropen.py)."""
        if connection.execute("SELECT 1 FROM %s.overrides WHERE interruption_id=? AND capability=?" % ATTACHED,
                              (key, definition.id)).fetchone() is not None:
            return False
        connection.execute("INSERT INTO %s.overrides (interruption_id, capability, kind, created_at, used_at) "
                           "VALUES (?,?,?,?,NULL)" % ATTACHED, (key, definition.id, OverrideKind.QUEUE_FOR_OPEN, now))
        return True

    def record(self, connection, record, now) -> object:
        """P11 for a record of this edition's own (P2, v0.6.14): core's claim of it, or its launch, in core's
        transaction and on its connection, with this file attached (`phase`, "claim" or "launch"). DEFER is
        granted, and HOLD anything else.

        claim - the record waiting, its rule due and not launched, its capability on now in the row this
        claim reads, a unit under its ceilings, and nothing of either store in flight in the conversation,
        five claims in a day and fifteen minutes since the last across both (state/records.claim_record):
        then the record goes in flight and the unit is spent, with the claim.
        launch - the record in flight and claimed, its rule due and not launched yet, its capability still
        on: when the launch began is written, with the guard's transaction, and the words then go."""
        if not isinstance(record, dict) or not self.state.attach(connection):
            return Alternative.HOLD
        key, phase = record.get("record_id"), record.get("phase")
        if phase == "relay":
            return self._relay_record(connection, record, now)
        found = self._owned(connection, key)
        if found is None or found[2] != record.get("thread_id"):
            return Alternative.HOLD
        capability = found[1]
        definition = self.registry.get(capability)
        armed = connection.execute("SELECT state FROM %s.arming WHERE capability=?" % ATTACHED,
                                   (capability,)).fetchone()
        if definition is None or armed is None or armed[0] != ArmingState.ARMED:
            return Alternative.HOLD
        if phase == "claim":
            if found[0] != RecordState.WAITING:
                return Alternative.HOLD
            global_hourly = connection.execute("SELECT global_hourly FROM %s.meta" % ATTACHED).fetchone()[0]
            counts = self.state.counts(connection, ATTACHED, capability, found[2], now)
            if ceiling_reached(counts, definition, global_hourly) is not None:
                return Alternative.HOLD
            # v0.6.19: one that departs from A20 (codex_chat) is paced by its own ceilings alone - one in
            # flight in a conversation still - never by core's five a day or fifteen minutes.
            if not self.state.claim_record(connection, key, now, own_pace="A20" in definition.departs_from):
                return Alternative.HOLD
            if "relay_binding" in record:
                if capability == "prompt_queue":
                    table = "prompts"
                elif capability == "reset_message":
                    table = "reset_rules"
                else:
                    return Alternative.HOLD
                words = connection.execute("SELECT words FROM %s.%s WHERE record_id=?" % (ATTACHED, table),
                                           (key,)).fetchone()
                if words is None or words[0] != record.get("words"):
                    return Alternative.HOLD
                connection.execute("INSERT OR REPLACE INTO %s.relay_claims VALUES (?,?,NULL)" % ATTACHED,
                                   (key, record["relay_binding"]))
            self.state.record_spend(connection, ATTACHED, capability, found[2], None, now)
            return DEFER
        if phase == "launch" and found[0] == RecordState.IN_FLIGHT:
            if "relay_binding" in record:
                binding = connection.execute(
                    "SELECT k.binding, c.claimed_at FROM {s}.relay_claims k JOIN {s}.records c "
                    "ON k.record_id=c.record_id WHERE k.record_id=?".format(s=ATTACHED), (key,)).fetchone()
                if binding is None or tuple(binding) != (record["relay_binding"], record.get("claim_at")):
                    return Alternative.HOLD
            connection.execute(found[4] % ATTACHED, (now, found[3]))
            return DEFER
        return Alternative.HOLD

    def _relay_record(self, connection, record, now):
        """Confirm the charged reservation and consume its relay authorization under the claim lock."""
        key = record.get("record_id")
        if not ids.is_interruption_id(key) or ids.short_marker(key) != record.get("marker"):
            return Alternative.HOLD
        row = connection.execute(
            "SELECT c.capability, c.thread_id, c.state, c.claimed_at, k.binding, k.relay_at, a.state, a.since, c.withdraw "
            "FROM {s}.records c JOIN {s}.relay_claims k ON c.record_id=k.record_id "
            "JOIN {s}.arming a ON c.capability=a.capability WHERE c.record_id=?".format(s=ATTACHED),
            (key,)).fetchone()
        if row is None:
            return Alternative.HOLD
        capability, thread, state, claimed, binding, relayed, armed, since, withdrawn = row
        definition = self.registry.get(capability)
        if (definition is None or Point.RECORDS not in definition.points or thread != record.get("thread_id")
                or state != RecordState.IN_FLIGHT or claimed != record.get("claimed_at")
                or binding != record.get("relay_binding") or relayed is not None or withdrawn
                or armed != ArmingState.ARMED or claimed is None or since is None or since > claimed):
            return Alternative.HOLD
        # A claim not yet published, or one whose message is no longer to go, must not launch.
        if capability == "prompt_queue":
            table, pending = "prompts", "ready"
        elif capability == "reset_message":
            table, pending = "reset_rules", str(RuleState.READY)
        else:
            return Alternative.HOLD
        launch = connection.execute("SELECT state, launching_at FROM %s.%s WHERE record_id=?" %
                                    (ATTACHED, table), (key,)).fetchone()
        if launch is None or launch[0] != pending or launch[1] is None or not claimed <= launch[1] <= now:
            return Alternative.HOLD
        connection.execute("UPDATE %s.relay_claims SET relay_at=? WHERE record_id=?" % ATTACHED, (now, key))
        return DEFER

    @staticmethod
    def _owned(connection, key):
        """(record state, capability, conversation, its row, the statement that writes when its launch began) of a
        record of this edition's own still to be launched - a message at a reset (its rule due, not launched), or
        (v0.6.15-beta) one of the edition's continuations (not finished, not launched) - or None."""
        found = connection.execute(
            "SELECT c.state, c.capability, c.thread_id, r.rule_id, r.state, r.launching_at "
            "FROM %s.records c JOIN %s.reset_rules r ON r.record_id = c.record_id WHERE c.record_id=?"
            % (ATTACHED, ATTACHED), (key,)).fetchone()
        if found is not None:
            if found[4] != RuleState.READY or found[5] is not None:
                return None
            return found[0], found[1], found[2], found[3], "UPDATE %s.reset_rules SET launching_at=? WHERE rule_id=?"
        found = connection.execute(
            "SELECT c.state, c.capability, c.thread_id, n.answer_id, n.finished_at, n.launching_at "
            "FROM %s.records c JOIN %s.continuations n ON n.record_id = c.record_id WHERE c.record_id=?"
            % (ATTACHED, ATTACHED), (key,)).fetchone()
        if found is not None:
            if found[4] is not None or found[5] is not None:
                return None
            return (found[0], found[1], found[2], found[3],
                    "UPDATE %s.continuations SET launching_at=? WHERE answer_id=?")
        found = connection.execute(
            "SELECT c.state, c.capability, c.thread_id, p.prompt_id, p.state, p.launching_at "
            "FROM %s.records c JOIN %s.prompts p ON p.record_id = c.record_id WHERE c.record_id=?"
            % (ATTACHED, ATTACHED), (key,)).fetchone()
        if found is not None:
            # (v0.6.15-beta) a prompt's occurrence: its prompt due (ready) and not launched.
            if found[4] != "ready" or found[5] is not None:
                return None
            return found[0], found[1], found[2], found[3], "UPDATE %s.prompts SET launching_at=? WHERE prompt_id=?"
        found = connection.execute(
            "SELECT c.state, c.capability, c.thread_id, m.chat_id, m.state, m.sent_at "
            "FROM %s.records c JOIN %s.chat_messages m ON m.record_id = c.record_id WHERE c.record_id=?"
            % (ATTACHED, ATTACHED), (key,)).fetchone()
        if found is not None:
            # (v0.6.19) a chat message: waiting, its send not begun.
            if found[4] != "waiting" or found[5] is not None:
                return None
            return found[0], found[1], found[2], found[3], "UPDATE %s.chat_messages SET sent_at=? WHERE chat_id=?"
        return None
