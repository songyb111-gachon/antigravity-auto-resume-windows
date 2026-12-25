# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Continue with another model when a limit is reached (pool_switch, P23 and P8).

When a usage-limit stop hits pool A (Gemini, or Claude and GPT) and pool B has at least N %
(10 by default) remaining in both windows on a live reading taken after the stop, returns a
`ModelChoice` for the picked pool B model after confirming it appears in a fresh (<= 10 min)
`agy models` listing with pool B's prefix and that the relay accepts `model`.

Inside the launch guard, re-checks armed state, picked model, pool prefix and listing freshness
without spawning. After the turn starts or settles, checks the answer's model from the
transcript: a mismatch turns pool_switch off with OffReason.WRONG_MODEL_ANSWERED and raises
one notice. On a later continuation with return mode "back" (default), carries the first model
when pool A has room unless the person picked another model in the app.
"""
from __future__ import annotations

from antigravity_auto_resume.domain import pools, states
from antigravity_auto_resume.domain.plug import DEFER, ModelChoice

from ..vocabulary import OffReason, OptionKey
from .models import (CODES, DEFAULT_LIMIT_ORDER, DEFAULT_MIN_PERCENT, LIMIT_ORDER_CHOICES,  # noqa: F401
                     MIN_PERCENT_CHOICES, MIN_PERCENT_RANGE, ModelLister, RETURN_BACK, RETURN_CHOICES,
                     RETURN_STAY, TripErrand, direction_for_pool, earlier_reset_for,
                     mismatch_notice, reading_problem, switched_notice)

CAPABILITY = "pool_switch"
_STOOD_LIMIT = 4096
_NOTICE_LIMIT = 32
_VERIFY_STATES = frozenset({"turn_started", "turn_completed", "recovered", "recovery_turn_failed", "handed_over"})


class PoolSwitch:
    """pool_switch capability: P23 model selection, P14 verification, P8 sweep and tray notices."""
    __slots__ = ("paths", "lister", "_scoped", "_stood", "_pending", "_notices")

    def __init__(self, paths, *, lister: ModelLister | None = None):
        self.paths = paths
        self.lister = lister if lister is not None else ModelLister(cwd=getattr(paths, "home", None))
        self._scoped = None
        self._stood: set[tuple[str, str]] = set()
        self._pending: dict[str, dict] = {}
        self._notices: list[dict] = []

    def bind(self, scoped) -> None:
        self._scoped = scoped

    def _min_percent(self) -> int:
        value = (self._scoped.options() or {}).get(OptionKey.POOL_MIN_PERCENT, DEFAULT_MIN_PERCENT)
        return value if type(value) is int and 1 <= value <= 95 else DEFAULT_MIN_PERCENT

    def _return_mode(self) -> int:
        value = (self._scoped.options() or {}).get(OptionKey.POOL_RETURN_MODE, RETURN_BACK)
        return value if value in RETURN_CHOICES else RETURN_BACK

    def _picked_for(self, from_pool: str) -> tuple[str | None, str | None]:
        key, target_pool = direction_for_pool(from_pool)
        if key is None:
            return None, None
        raw = (self._scoped.wordings() or {}).get(str(key))
        picked = raw.strip() if isinstance(raw, str) and raw.strip() else None
        return picked, target_pool

    def _stand_aside(self, interruption_id, code: str) -> None:
        if not isinstance(interruption_id, str) or code not in CODES:
            return
        pair = (interruption_id, code)
        if pair in self._stood:
            return
        if len(self._stood) >= _STOOD_LIMIT:
            self._stood.clear()
        self._stood.add(pair)
        try:
            self._scoped.count(code)
        except Exception:
            pass

    def _add_notice(self, entry: dict) -> None:
        key = entry.get("key")
        if any(item.get("key") == key for item in self._notices):
            return
        self._notices.append(entry)
        if len(self._notices) > _NOTICE_LIMIT:
            del self._notices[:-_NOTICE_LIMIT]

    def notices(self) -> list[dict]:
        """Tray notices built by this process (model_switched, model_mismatch)."""
        return [dict(item) for item in self._notices]

    def wanted(self) -> bool:
        """Whether there is anything to ask P23 for: a model the person picked, or a conversation on its way back. While there
        is none, core reads no quota and no transcript for it (runtime.Runtime.wants)."""
        return self._scoped is not None and (any((self._scoped.wordings() or {}).values())
                                             or self._scoped.pool_switches.waiting())

    # ------------------------------------------------------------------ P23
    def model(self, record):
        if self._scoped is None or not isinstance(record, dict):
            return DEFER
        if record.get("model_due") is True:
            return self._decide_return(record)
        return self._decide_switch(record)

    def _decide_switch(self, record):
        key = record.get("interruption_id")
        thread_id = record.get("thread_id")
        from_pool = record.get("blocked_pool")
        if from_pool not in pools.KNOWN_POOLS or not isinstance(thread_id, str):
            return DEFER
        home_key = record.get("home_key") or ""
        active = self._scoped.pool_switches.active(thread_id, home_key=home_key)
        last_model = record.get("conversation_model")
        returning = False
        picked, target_pool = self._picked_for(from_pool)
        if (active is not None and active["from_pool"] == target_pool
                and self._return_mode() == RETURN_BACK and active.get("from_model")):
            if last_model is None or last_model in (active["from_model"], active["to_model"]):
                picked = active["from_model"]
                returning = True
        if not picked:
            self._stand_aside(key, "no_model_picked")
            return DEFER
        return self._offer(record, model=picked, pool=target_pool, from_model=last_model, from_pool=from_pool,
                           returning=returning, early=True)

    def _offer(self, record, *, model, pool, from_model, from_pool, returning, early):
        """The choice of `model` for `record`'s continuation, or DEFER with the reason counted once. The reading comes before
        the listing: `agy models` takes seconds, and a record may wait for days while the other pool has no room."""
        key, thread_id, home_key = record.get("interruption_id"), record["thread_id"], record.get("home_key") or ""
        now, min_percent = self._scoped.now(), self._min_percent()
        problem = None
        if pools.model_prefix_pool(model) != pool:
            problem = "wrong_pool_prefix"
        elif record.get("primary_home", True) and record.get("relay_takes_model") is not True:
            problem = "relay_unsupported"
        else:
            problem = reading_problem(record.get("live_reading"), record.get("reading_at"),
                                      record.get("completed_at") or record.get("detected_at"), pool, min_percent, now)
            if problem == pools.READING_PENDING:
                return DEFER
        if problem is None:
            status, listed = self.lister.list_models(now, refresh=True)
            problem = status if status != "ok" else None if model in listed else "model_not_listed"
        if problem is not None:
            self._stand_aside(key, problem)
            return DEFER
        self._pending[key] = {
            "thread_id": thread_id,
            "home_key": home_key,
            "from_model": from_model if pools.model_prefix_pool(from_model) == from_pool else None,
            "from_pool": from_pool,
            "to_model": model,
            "to_pool": pool,
            "returning": returning,
        }
        return ModelChoice(
            model=model,
            pool=pool,
            min_percent=min_percent,
            early=early,
            check=lambda: self._recheck(from_pool=from_pool, target_pool=pool, model=model, returning=returning,
                                        thread_id=thread_id, home_key=home_key),
        )

    def _decide_return(self, record):
        key = record.get("interruption_id")
        thread_id = record.get("thread_id")
        if not isinstance(thread_id, str):
            return DEFER
        home_key = record.get("home_key") or ""
        active = self._scoped.pool_switches.active(thread_id, home_key=home_key)
        if active is None:
            return DEFER
        if self._return_mode() != RETURN_BACK:
            return DEFER
        first_model = active.get("from_model")
        picked_model = active.get("to_model")
        target_pool = active.get("from_pool")
        if not first_model or target_pool not in pools.KNOWN_POOLS:
            return DEFER
        last_model = record.get("conversation_model")
        if last_model is not None and last_model not in (first_model, picked_model):
            self._scoped.pool_switches.mark_returned(thread_id, home_key=home_key, at=self._scoped.now())
            self._stand_aside(key, "user_picked_other")
            return DEFER
        if last_model == first_model:
            self._scoped.pool_switches.mark_returned(thread_id, home_key=home_key, at=self._scoped.now())
            return DEFER
        return self._offer(record, model=first_model, pool=target_pool, from_model=picked_model,
                           from_pool=active["to_pool"], returning=True, early=False)

    def _recheck(self, *, from_pool: str, target_pool: str, model: str, returning: bool,
                 thread_id: str, home_key: str) -> bool:
        """Re-check armed state, model choice, pool prefix and listing freshness inside the launch guard."""
        if self._scoped is None or not self._scoped.stored_on():
            return False
        if not pools.valid_model_id(model) or pools.model_prefix_pool(model) != target_pool:
            self._scoped.count("guard_recheck_failed")
            return False
        if returning:
            active = self._scoped.pool_switches.active(thread_id, home_key=home_key)
            if self._return_mode() != RETURN_BACK or active is None or active.get("from_model") != model:
                self._scoped.count("guard_recheck_failed")
                return False
        else:
            picked, pool = self._picked_for(from_pool)
            if picked != model or pool != target_pool:
                self._scoped.count("guard_recheck_failed")
                return False
        status, listed = self.lister.fresh(self._scoped.now())
        if status != "ok" or listed is None or model not in listed:
            self._scoped.count("guard_recheck_failed")
            return False
        return True

    # ------------------------------------------------------------------ P14 & P8
    def moved(self, record, state: str):
        """Track claimed/sent switches and verify the answer's model; returns trip OffReason or None."""
        if self._scoped is None or not isinstance(record, dict):
            return None
        key = record.get("interruption_id")
        if not isinstance(key, str):
            return None
        if state == "submitting":
            pending = self._pending.pop(key, None)
            if pending is not None and pending["to_model"] == record.get("sending_model"):
                self._scoped.pool_switches.record(
                    key, pending["thread_id"], home_key=pending["home_key"],
                    from_model=pending["from_model"], from_pool=pending["from_pool"],
                    to_model=pending["to_model"], to_pool=pending["to_pool"],
                    returning=pending["returning"], at=self._scoped.now(),
                )
            return None
        if state in states.WAITING:
            row = self._scoped.pool_switches.for_interruption(key)
            if row is not None and row["state"] == "submitting":
                self._scoped.pool_switches.update(key, state="cancelled")
            return None
        if state == "queued":
            row = self._scoped.pool_switches.for_interruption(key)
            if row is not None and row["state"] == "submitting":
                self._scoped.pool_switches.update(key, state="sent")
            return None
        if state in _VERIFY_STATES:
            return self._verify_answer(key, record.get("answer_model"))
        return None

    def _verify_answer(self, interruption_id: str, answer_model) -> OffReason | None:
        row = self._scoped.pool_switches.for_interruption(interruption_id)
        if row is None or row["state"] in ("verified", "mismatched", "cancelled"):
            return None
        if not isinstance(answer_model, str) or not answer_model.strip():
            return None
        actual = answer_model.strip()
        now = self._scoped.now()
        if actual == row["to_model"]:
            self._scoped.pool_switches.update(interruption_id, state="verified",
                                              answer_model=actual, verified_at=now)
            if row["returning"]:
                self._scoped.pool_switches.mark_returned(row["thread_id"], home_key=row["home"], at=now)
                self._scoped.count("returned")
            else:
                self._scoped.count("switched")
                self._add_notice(switched_notice(interruption_id, self.lister.name(row["to_model"])))
            return None
        self._scoped.pool_switches.update(interruption_id, state="mismatched",
                                          answer_model=actual, verified_at=now)
        self._scoped.count("wrong_model")
        self._add_notice(mismatch_notice(interruption_id, self.lister.name(row["to_model"]),
                                         self.lister.name(actual)))
        return OffReason.WRONG_MODEL_ANSWERED

    def tick(self, view):
        """Verify any still-unverified switch rows from the transcript on tick."""
        if self._scoped is None:
            return DEFER
        reader = getattr(view, "read_conversation", None)
        getter = getattr(view, "get", None)
        if not callable(reader) or not callable(getter):
            return DEFER
        for row in self._scoped.pool_switches.unverified():
            if row.get("home"):
                continue
            record = getter(row["interruption_id"])
            if not isinstance(record, dict):
                continue
            if record.get("state") in states.WAITING and row["state"] == "submitting":
                self._scoped.pool_switches.update(row["interruption_id"], state="cancelled")
                continue
            if record.get("state") not in _VERIFY_STATES:
                continue
            try:
                parsed = reader(row["thread_id"])
            except Exception:
                continue
            trip = self._verify_answer(row["interruption_id"], pools.answer_model(parsed, record.get("marker")))
            if trip is not None:
                return TripErrand(trip)
        return DEFER


def make(paths) -> PoolSwitch:
    return PoolSwitch(paths)
