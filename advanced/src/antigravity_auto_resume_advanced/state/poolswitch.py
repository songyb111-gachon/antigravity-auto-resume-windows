# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Stored switch tracking for pool_switch (advanced state schema 10, `pool_switches`).

Records which interruption switched a conversation from one quota pool's model to another,
whether the answer's model matched what was asked for, and whether the conversation has
gone back to its first model. Holds ids, model identifiers, pool words, states and timestamps
only: never a prompt or conversation name.
"""
from __future__ import annotations

from antigravity_auto_resume.domain import pools

from .session import StateError, _key, _thread

SWITCH_STATES = frozenset({"submitting", "sent", "verified", "mismatched", "cancelled"})
_ACTIVE_STATES = ("sent", "verified")
VERIFY_SECONDS = 86400


def _pool(value, label: str) -> str:
    if value not in pools.KNOWN_POOLS:
        raise StateError("invalid %s" % label)
    return str(value)


def _model_id(value, label: str, *, allow_none: bool = False) -> str | None:
    if value is None and allow_none:
        return None
    if not pools.valid_model_id(value):
        raise StateError("invalid %s" % label)
    return value


def prune(connection, now, max_age, limit) -> None:
    """Prune every pool_switches row older than `max_age`, and settled ones beyond `limit`."""
    settled = "(state IN ('mismatched', 'cancelled') OR returned_at IS NOT NULL)"
    connection.execute("DELETE FROM pool_switches WHERE switched_at < ?", (now - max_age,))
    excess = connection.execute("SELECT count(*) FROM pool_switches").fetchone()[0] - limit
    if excess > 0:
        connection.execute(
            "DELETE FROM pool_switches WHERE interruption_id IN ("
            "SELECT interruption_id FROM pool_switches WHERE %s ORDER BY switched_at LIMIT ?)" % settled,
            (excess,),
        )


class PoolSwitchHandle:
    """Scoped handle to `pool_switches`: reads always, writes only while pool_switch stands on or verifies."""
    __slots__ = ("_state", "_capability", "_on")

    def __init__(self, state, capability, on):
        self._state, self._capability, self._on = state, capability, on

    def _allowed(self) -> bool:
        return self._capability == "pool_switch" and self._on is not None and self._on() is True

    def for_interruption(self, interruption_id) -> dict | None:
        return self._state.pool_switch_for(interruption_id)

    def active(self, thread_id, *, home_key=None) -> dict | None:
        return self._state.active_pool_switch(thread_id, home_key=home_key)

    def waiting(self) -> bool:
        """Whether a conversation has yet to answer on the model it was sent, or to go back to its first."""
        return self._state.pool_switch_waiting()

    def unverified(self) -> list:
        return self._state.unverified_pool_switches()

    def record(self, interruption_id, thread_id, *, home_key="", from_model=None, from_pool,
               to_model, to_pool, returning=False, at=None) -> bool:
        if not self._allowed():
            return False
        return self._state.record_pool_switch(
            interruption_id, thread_id, home_key=home_key, from_model=from_model,
            from_pool=from_pool, to_model=to_model, to_pool=to_pool, returning=returning, at=at,
        )

    def update(self, interruption_id, *, state, answer_model=None, verified_at=None, returned_at=None) -> bool:
        if self._capability != "pool_switch":
            return False
        return self._state.update_pool_switch(
            interruption_id, state=state, answer_model=answer_model,
            verified_at=verified_at, returned_at=returned_at,
        )

    def mark_returned(self, thread_id, *, home_key=None, at=None) -> int:
        if self._capability != "pool_switch":
            return 0
        return self._state.mark_thread_returned(thread_id, home_key=home_key, at=at)


class PoolSwitchMixin:
    def record_pool_switch(self, interruption_id, thread_id, *, home_key="", from_model=None,
                           from_pool, to_model, to_pool, returning=False, at=None) -> bool:
        """Record a claimed model-switch send for `interruption_id`."""
        _key(interruption_id, "interruption id")
        _thread(thread_id)
        if not isinstance(home_key, str) or len(home_key) > 64:
            raise StateError("invalid home key")
        from_model = _model_id(from_model, "from_model", allow_none=True)
        from_pool = _pool(from_pool, "from_pool")
        to_model = _model_id(to_model, "to_model")
        to_pool = _pool(to_pool, "to_pool")
        now = self._now(at)
        with self._transaction(create=False) as connection:
            if connection is None:
                return False
            connection.execute(
                "INSERT INTO pool_switches "
                "(interruption_id, thread_id, home, from_model, from_pool, to_model, to_pool, "
                "is_return, switched_at, state, answer_model, verified_at, returned_at) "
                "VALUES (?,?,?,?,?,?,?,?,?,'submitting',NULL,NULL,NULL) "
                "ON CONFLICT (interruption_id) DO UPDATE SET "
                "from_model=excluded.from_model, from_pool=excluded.from_pool, "
                "to_model=excluded.to_model, to_pool=excluded.to_pool, "
                "is_return=excluded.is_return, switched_at=excluded.switched_at, "
                "state='submitting', answer_model=NULL, verified_at=NULL, returned_at=NULL",
                (interruption_id, thread_id, home_key, from_model, from_pool, to_model, to_pool,
                 int(bool(returning)), now),
            )
            return True

    def pool_switch_for(self, interruption_id) -> dict | None:
        """Return the `pool_switches` row for `interruption_id`, or None."""
        _key(interruption_id, "interruption id")
        with self._read() as connection:
            if connection is None:
                return None
            row = connection.execute(
                "SELECT * FROM pool_switches WHERE interruption_id=?", (interruption_id,),
            ).fetchone()
        return None if row is None else dict(row, returning=bool(row["is_return"]))

    def active_pool_switch(self, thread_id, *, home_key=None) -> dict | None:
        """Return the newest unreturned non-returning switch for `thread_id`, or None."""
        _thread(thread_id)
        where = "WHERE thread_id=? AND is_return=0 AND state IN (?,?) AND returned_at IS NULL"
        params = [thread_id, *_ACTIVE_STATES]
        if home_key is not None:
            where += " AND home=?"
            params.append(home_key)
        with self._read() as connection:
            if connection is None:
                return None
            row = connection.execute(
                "SELECT * FROM pool_switches %s ORDER BY switched_at DESC LIMIT 1" % where,
                tuple(params),
            ).fetchone()
        return None if row is None else dict(row, returning=bool(row["is_return"]))

    def pool_switch_waiting(self) -> bool:
        """Whether any switch still waits for its answer, or for the way back to the first model."""
        with self._read() as connection:
            return connection is not None and connection.execute(
                "SELECT 1 FROM pool_switches WHERE is_return=0 AND returned_at IS NULL AND state IN ('submitting', 'sent', "
                "'verified') OR state IN ('submitting', 'sent') LIMIT 1").fetchone() is not None

    def unverified_pool_switches(self) -> list:
        """Return the last day's switch rows still awaiting answer-model verification, oldest first: every one costs a look
        at its transcript at each pass."""
        with self._read() as connection:
            if connection is None:
                return []
            rows = connection.execute(
                "SELECT * FROM pool_switches WHERE state IN ('submitting', 'sent') AND switched_at > ? ORDER BY switched_at",
                (self._now(None) - VERIFY_SECONDS,),
            ).fetchall()
        return [dict(row, returning=bool(row["is_return"])) for row in rows]

    def update_pool_switch(self, interruption_id, *, state, answer_model=None,
                           verified_at=None, returned_at=None) -> bool:
        """Update the verification/delivery state of one `pool_switches` row."""
        _key(interruption_id, "interruption id")
        if state not in SWITCH_STATES:
            raise StateError("invalid switch state")
        answer_model = _model_id(answer_model, "answer_model", allow_none=True)
        with self._transaction(create=False) as connection:
            if connection is None:
                return False
            updated = connection.execute(
                "UPDATE pool_switches SET state=?, answer_model=coalesce(?, answer_model), "
                "verified_at=coalesce(?, verified_at), returned_at=coalesce(?, returned_at) "
                "WHERE interruption_id=?",
                (state, answer_model, verified_at, returned_at, interruption_id),
            ).rowcount
            return updated == 1

    def mark_thread_returned(self, thread_id, *, home_key=None, at=None) -> int:
        """Mark all unreturned switch rows for `thread_id` as returned at `at`."""
        _thread(thread_id)
        now = self._now(at)
        where = "WHERE thread_id=? AND is_return=0 AND returned_at IS NULL"
        params = [now, thread_id]
        if home_key is not None:
            where += " AND home=?"
            params.append(home_key)
        with self._transaction(create=False) as connection:
            if connection is None:
                return 0
            return connection.execute(
                "UPDATE pool_switches SET returned_at=? %s" % where, tuple(params),
            ).rowcount
