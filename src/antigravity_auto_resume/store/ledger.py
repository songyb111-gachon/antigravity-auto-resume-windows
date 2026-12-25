"""The claim's ledger (P11): the edition's plug asked inside a claim, and what it may do there.

A claim (claims.py) asks the plug's ledger last, once every check of core's has granted it, on
the claim's own connection and inside its transaction - so what the ledger counts is counted
under the same lock as core's rows. Here is how it is asked: under a savepoint that takes back
whatever it wrote if it holds the claim, through a handle that can `execute` and nothing else,
and under an authorizer that keeps core's schemas and the claim's transaction out of its reach.
The standard edition's plug is never asked, so none of this runs there. Nor do the claims only a
plug's answer leads to, which are here for that reason: the checks of a relaxation, and (v0.6.14) the
claim of an uncertain submission sent once more (`_resend_claim`).
"""
from __future__ import annotations

import os
import sqlite3

from .. import failures, ladder, machine
from ..domain.plug import Alternative, Point
from .columns import _UNREAD_BY_DISPATCH
from .validate import _finite, is_usage, reset_refused

# What a ledger may do on the claim's connection while it is asked (P11): read anything but the
# needs-you notices (schema 4), which decide no claim; attach a database of its own; and write,
# create and drop there. Core's schemas - main, and temp,
# where a trigger on core's tables could be left behind - are never written, and no transaction
# or savepoint is begun, ended or rolled back: those are the claim's. A statement with no schema
# to judge it by, other than the reads below, is refused.
_CORE_SCHEMAS = (None, "main", "temp")
_LEDGER_READS = frozenset({sqlite3.SQLITE_SELECT, sqlite3.SQLITE_READ, sqlite3.SQLITE_FUNCTION,
                           sqlite3.SQLITE_RECURSIVE})
# A pragma is read and never set, whatever schema it names. Most are settings of the whole
# connection - query_only, busy_timeout, trusted_schema, writable_schema - which a schema's name
# in front of them does not confine, and core's connection lives as long as the watcher: one
# set through the ledger's own schema outlived the claim, and query_only left every later write
# of core's failing until a restart. These are read with no argument, which would set them...
_LEDGER_PRAGMAS = frozenset({"database_list", "user_version", "schema_version", "data_version",
                             "application_id"})
# ...and these take one that names the table or index they read.
_LEDGER_NAMED_PRAGMAS = frozenset({"table_info", "table_xinfo", "index_list", "index_info",
                                   "index_xinfo", "foreign_key_list"})


def _ledger_authorizer(attached):
    """What a ledger may do while it is asked. `attached` is every file the claim's connection
    has attached, main's first; a file an ATTACH lets on is added to it."""
    def authorize(action, first, second, schema, _trigger):
        if action == sqlite3.SQLITE_READ and schema in _CORE_SCHEMAS and first in _UNREAD_BY_DISPATCH:
            return sqlite3.SQLITE_DENY                   # a needs-you notice decides no claim
        if action in _LEDGER_READS:
            return sqlite3.SQLITE_OK
        if action == sqlite3.SQLITE_ATTACH:
            if not _attachable(first, attached):
                return sqlite3.SQLITE_DENY
            attached.append(first)
            return sqlite3.SQLITE_OK
        if action == sqlite3.SQLITE_PRAGMA:
            read = first in _LEDGER_NAMED_PRAGMAS or (first in _LEDGER_PRAGMAS and second is None)
            return sqlite3.SQLITE_OK if read else sqlite3.SQLITE_DENY
        if action in (sqlite3.SQLITE_TRANSACTION, sqlite3.SQLITE_SAVEPOINT, sqlite3.SQLITE_DETACH):
            return sqlite3.SQLITE_DENY
        return sqlite3.SQLITE_DENY if schema in _CORE_SCHEMAS else sqlite3.SQLITE_OK
    return authorize


def _attachable(name, attached) -> bool:
    """Whether a ledger may attach the file `name` to the claim's connection.

    Nothing a ledger attaches can be detached - it stays for the life of core's connection - so
    a second name for a file already there stays too: under it, core's own state.sqlite needed a
    second write lock on its own file, and every write transaction core began afterwards waited
    ten seconds and failed, from the claim just granted onwards. So the file is one not attached
    already, under any spelling, a link or another path to it included, and the statement names
    it: a bound or computed name reaches this as None, and says nothing of which file it is."""
    if not isinstance(name, str) or name[:5].lower() == "file:":
        return False
    if name in ("", ":memory:"):
        return True                                  # a database of its own, with no file
    try:
        return not any(_same_file(name, other) for other in attached)
    except ValueError:                               # a NUL, say: no file anyone can name
        return False


def _same_file(first, second) -> bool:
    try:
        return os.path.samefile(first, second)
    except OSError:                                  # one is not there yet: compare the paths
        return os.path.normcase(os.path.abspath(first)) == os.path.normcase(os.path.abspath(second))


class _Rows:
    """A statement's rows, read out whole: no cursor, and so no way back to the connection."""
    __slots__ = ("_rows",)

    def __init__(self, rows):
        self._rows = list(rows)

    def fetchone(self):
        return self._rows.pop(0) if self._rows else None

    def fetchall(self):
        rows, self._rows = self._rows, []
        return rows

    def __iter__(self):
        return iter(self.fetchall())


class _LedgerConnection:
    """The claim's connection as a ledger is handed it: `execute`, and nothing else.

    Not the connection itself, whose authorizer, row factory and transaction are the claim's to
    set: a ledger holding it could have taken the authorizer off before it wrote. What ends it
    is the claim's own (`_ledger_holds`), and nothing on this object: its `close` was an
    attribute a ledger could set to a no-op, and the handle it kept then wrote core's tables
    after the authorizer was gone. Nothing can be set on it at all.

    Like the tick's view of the store (engine/storeview.py, StoreView), this guards against a
    ledger's mistakes, not its intent: the ledger runs in core's process, where the handle's
    closure, a failed statement's traceback and state.sqlite itself all reach the connection
    for code that goes looking."""
    __slots__ = ("_execute",)

    def __init__(self, execute):
        object.__setattr__(self, "_execute", execute)

    def __setattr__(self, name, value):
        raise AttributeError("the claim's connection has nothing to set")

    def __delattr__(self, name):
        raise AttributeError("the claim's connection has nothing to delete")

    def execute(self, statement, parameters=()):
        return self._execute(statement, parameters)


class LedgerMixin:
    @staticmethod
    def _early_claim(row, relaxed, ledger, carried) -> bool:
        """Whether the claim skips a record's next look and its reset time (EARLY, v0.6.14; MODEL, P23): only for
        one that waits for a usage limit to reset, or for usage a read found unavailable - the engine's
        own early states (ladder.EARLY_STATES) - and only as a relaxation the plug's ledger pays for.
        A postponement, quiet hours and every other gate hold as ever (domain/gates.py)."""
        return (row["category"] == failures.USAGE_LIMIT and row["state"] in ladder.EARLY_STATES
                and not ledger.null and ((relaxed == "early" and Point.SCHEDULE in carried)
                                         or (relaxed == "model" and Point.MODEL in carried)))

    @staticmethod
    def _caps_refusal(connection, row, now, vector, caps, forced):
        """`reserve_detailed`'s caps, (claims a day, spacing): the conversation's day and spacing, read inside
        the claim (v0.6.15-beta), a Send now passing the spacing as at the gate - the same two
        reads as the gates' (`recent_claim_count`, `recent_claims`), so a claim of the same conversation
        committed after the gates read them - by another engine or a worker's settling - is counted.
        The refusal is a wait (engine/announce.py `_refused`), never a stop: `attempt_budget` with the
        gate's own reason."""
        per_day, cooldown = caps
        thread, since = row["thread_id"], now - 86400
        count = int(connection.execute(
            "SELECT coalesce(sum(max(attempt_count, 1)), 0) FROM interruptions "
            "WHERE thread_id=? AND coalesce(submitted_at, last_claim_at)>?", (thread, since)).fetchone()[0])
        if count >= per_day:
            reason = "daily_submission_cap"
        else:
            latest = connection.execute(
                "SELECT max(coalesce(submitted_at, last_claim_at)) FROM interruptions "
                "WHERE thread_id=? AND coalesce(submitted_at, last_claim_at)>?", (thread, since)).fetchone()[0]
            if forced or _finite(latest) is None or now - latest >= cooldown:
                return None
            reason = "thread_submission_cooldown"
        vector["attempt_budget"] = machine.gate(machine.WAIT, reason)
        return "attempt_budget", reason

    @staticmethod
    def _forced_claim(row, now, vector, quiet_until, limits, ledger, carried) -> None:
        """A person's Send now (SEND_NOW, v0.6.14) as the claim takes it, written into `vector`: only for
        a record that waits, only as something the plug's ledger pays for - the schedule among what it
        carries - and only past the retry's wait, a postponement and an attempt budget of the person's
        own; `limits` holds the administrator's MaxRecoveryAttempts, which it never passes. A reset
        still ahead and quiet hours hold, and so does every other gate."""
        if (limits is None or row["state"] not in machine.WAITING or ledger.null
                or Point.SCHEDULE not in carried):
            return
        if vector["schedule"][1] in machine.FORCEABLE:
            again = machine.gate_schedule(row, now, quiet_until=quiet_until, forced=True)
            vector["schedule"] = (machine.gate(machine.PASS, machine.SEND_NOW) if again[0] == machine.PASS
                                  else again)
        if (vector["attempt_budget"] == (machine.BLOCK, "recovery_budget")
                and machine.own_budget_only(row, limits.get("managed_max_recovery_attempts"))):
            vector["attempt_budget"] = machine.gate(machine.PASS, machine.SEND_NOW)

    @staticmethod
    def _relaxation_refused(connection, row, now, vector, relaxed, ledger, carried):
        """(gate, reason) when the claim refuses a record for its kind, written into its `vector` too,
        or None (v0.6.14): the claim checks it again itself, in its own transaction. A kind core never
        recovers alone - one the plug took up (domain/plug.py, P17) - is claimed only as "admitted",
        with a ledger that is not NULL's and the gates among what it pays for (`carried`): a ledger
        that answers, and has to pay for it. Nothing else a caller says makes one claimable.
        "capacity", a server error's retries relaxed, is held the same way, and only within twelve
        hours on the clock of its task's first failure, read here from that record
        (ladder.CAPACITY_MAX_SECONDS). "reset" (v0.6.22): validate.reset_refused."""
        category = row["category"]
        if failures.is_recoverable(category):
            if relaxed != "capacity":
                return reset_refused(row, now, vector, relaxed, ledger, carried)
            origin = connection.execute("SELECT detected_at FROM interruptions WHERE interruption_id=?",
                                        (row["chain_origin_id"],)).fetchone()
            if (category != "server_5xx" or ledger.null or Point.GATES not in carried or origin is None
                    or now - origin[0] >= ladder.CAPACITY_MAX_SECONDS):
                vector["chain_budget"] = machine.gate(machine.BLOCK, "capacity_window")
                return "chain_budget", "capacity_window"
            return None
        if (relaxed != "admitted" or category not in failures.ADMISSIBLE or ledger.null
                or Point.GATES not in carried):
            vector["known_failure"] = machine.gate(machine.BLOCK, "not_recoverable")
            return "known_failure", "not_recoverable"
        return None

    @staticmethod
    def _ledger_holds(connection, ledger, row, now, carried=frozenset()) -> bool:
        """P11: whether the plug's ledger holds a claim every check of core's has granted.

        Asked inside the claim's transaction and on its connection, so what the plug counts -
        in a database of its own it attaches here - is counted under the same lock as core's
        rows. What it writes there commits with the claim and nothing else: a savepoint takes
        it back if it holds the claim, which then spends nothing, or if its hook raised.
        HOLD is all it can say; it can refuse, never grant - so it is handed `execute` alone,
        under an authorizer that refuses every write to core's schemas and every transaction
        statement (`_ledger_authorizer`). A ledger that deferred after switching a conversation
        back on would otherwise have granted what the person had refused.

        The ledger is told which of the plug's answers the send carries (`carried`), as core
        decided them, so it pays for those and for nothing core dropped. A hook that raised
        costs its own answer, and on a claim of core's own that is all: the claim is granted as
        with no plug. On a claim that `carried` an answer of the plug's, the failure is what
        that answer was to be paid with, so the claim is held and nothing the plug chose goes
        out unpaid and uncounted. Whether this call raised is asked of this
        call (`claim_ledger_checked`), not read from `failures`, which every thread holding the
        plug adds to.
        """
        connection.execute("SAVEPOINT claim_ledger")
        # The handle's one way to the connection. Emptied here once the ledger has answered, so
        # a handle it kept is no way into a later transaction.
        live = [connection]

        def execute(statement, parameters=()):
            if not live:
                raise sqlite3.ProgrammingError("the claim this connection was handed for is over")
            return _Rows(live[0].execute(statement, parameters).fetchall())
        attached = [listed[2] for listed in connection.execute("PRAGMA database_list") if listed[2]]
        connection.set_authorizer(_ledger_authorizer(attached))
        try:
            answer, broke = ledger.claim_ledger_checked(_LedgerConnection(execute), row, now,
                                                        carried)
        finally:
            connection.set_authorizer(None)
            live.clear()
        held = answer is Alternative.HOLD or (broke and bool(carried))
        if held or broke:
            connection.execute("ROLLBACK TO claim_ledger")
        connection.execute("RELEASE claim_ledger")
        return held

    def _resend_claim(self, connection, settings, row, now, limits, gates, ledger, carried,
                      quiet_until, window, caps=None) -> tuple:
        """The claim of an uncertain submission sent once more (v0.6.14, engine/resend.py), inside
        `reserve_detailed`'s transaction: the record is still one that may be (resend_candidate), consent and the
        schedule hold - its next look is the watch's, no retry's wait - nothing else of the conversation's may be
        queued, every budget holds as core computes it, and the plug's ledger is asked and pays, the schedule's
        answer being what it carries. Granted, the record is `submitting` again with its vector, submission_safe
        passed as a resend, which is what marks it resent; its attempt and its link of the chain are not charged
        again - its first claim paid them; the day and the spacing are read again here, as for a first claim
        (v0.6.18, `_caps_refusal`). Refused, nothing is written: it stays the uncertain submission it was."""
        if gates is None or limits is None or not machine.resend_candidate(row, now, window):
            return False, "submission_safe", "possibly_sent"
        vector = dict(gates)
        vector["consent"] = machine.gate_consent(
            settings["enabled"], self._thread_enabled(connection, row["thread_id"]),
            row["cancel_requested"], observe_only=settings["observe_only"], hold=row["hold"])
        others = self._others_in_flight(connection, row["thread_id"], row["interruption_id"])
        vector["submission_safe"] = (machine.gate(machine.WAIT, "other_recovery_in_flight") if others
                                     else machine.gate(machine.PASS, machine.RESEND))
        vector["schedule"] = machine.gate_schedule(dict(row, next_retry_at=None), now,
                                                   quiet_until=quiet_until)
        vector.update(machine.gate_budgets(row, limits, is_usage(row)))
        found = machine.first_refusal(vector)
        refusal = (found[0], found[1][1]) if found is not None else None
        refusal = refusal or (self._caps_refusal(connection, row, now, vector, caps, False) if caps else None)
        refusal = refusal or self._relaxation_refused(connection, row, now, vector, None, ledger, carried)
        if refusal is None and (ledger.null or Point.SCHEDULE not in carried
                                or self._ledger_holds(connection, ledger, row, now, carried)):
            refusal = ("submission_safe", machine.HELD)
        if refusal is not None:
            return False, refusal[0], refusal[1]
        connection.execute(
            "UPDATE interruptions SET state='submitting', attempt_count=attempt_count+1, submitted_at=?, "
            "last_claim_at=?, last_error=NULL, gate_eval=?, gate_eval_at=? WHERE interruption_id=?",
            (now, now, machine.encode_gates(vector), now, row["interruption_id"]))
        self._event(connection, now, "claim", record=row, from_state=row["state"], to_state="submitting")
        return True, None, None
