"""Explicit model selection for a continuation (P23), held to live quota and launch-guard re-checks.

Core never chooses another model on its own: when a plug does not want P23 (the standard edition always),
nothing here reads transcripts, listings or extra quota, and every send stays byte-identical. When a plug
returns a validated `ModelChoice`, core enforces its live reading (both windows >= min_percent, taken after
the stop), carries the model only from answer to send, and re-checks model, pool, listing and reading right
before the first byte leaves inside the launch guard.
"""
from __future__ import annotations

from contextlib import contextmanager

from .. import failures, machine
from ..domain import pools
from ..domain.plug import DEFER, Point
from .relaxed import EARLY_STATES

_MODEL_UNKNOWN = {"available": None, "reset_at": None, "reason": "usage_unknown"}


class ModelChoiceMixin:
    def _model_reading(self, row, *, refresh=True) -> tuple:
        """Return `(reading_at, reading)` from the backend's live quota reader, or `(None, None)`."""
        live = getattr(self.backend, "live_quota", None)
        if live is None:
            return None, None
        now = self.clock()
        if not refresh:
            found = live(refresh=False)
            if not isinstance(found, tuple) or len(found) != 2 or found[0] is None:
                return None, None
            return now - found[0], found[1]
        longest = pools.READING_SECONDS
        stop_at = row.get("completed_at") or row.get("detected_at")
        if type(stop_at) in (int, float) and now >= stop_at:
            longest = min(longest, max(0.0, now - stop_at) + 1.0)
        current = live(refresh=False)
        if isinstance(current, tuple) and len(current) == 2 and current[0] is not None and isinstance(current[1], dict):
            taken_at = now - current[0]
            for name in pools.KNOWN_POOLS:
                entry = current[1].get(name)
                reset_at = entry.get("reset_at") if isinstance(entry, dict) else None
                if (isinstance(entry, dict) and entry.get("available") is False
                        and type(reset_at) in (int, float) and reset_at <= now and taken_at < reset_at):
                    longest = min(longest, max(0.0, now - reset_at))
        found = live(longest)
        if not isinstance(found, tuple) or len(found) != 2 or found[0] is None:
            reading = found[1] if isinstance(found, tuple) and len(found) == 2 and isinstance(found[1], dict) else None
            return None, reading
        return now - found[0], found[1]

    def _model_context(self, row, *, due=False) -> dict:
        """Build the plain copy handed to P23 with live reading, relay capability and conversation model."""
        takes = getattr(self.backend, "takes_model", None)
        relay_ok = True if not self.primary_home else (takes() is True if callable(takes) else False)
        reading_at, reading = self._model_reading(row, refresh=True)
        conversation_model = row.get("conversation_model")
        if due or conversation_model is None:
            latest = getattr(self.source, "latest", None)
            if callable(latest):
                try:
                    current = latest(row["thread_id"])
                    if (isinstance(current, dict) and current.get("turn_id") == row.get("turn_id")
                            and isinstance(current.get("conversation_model"), str)):
                        conversation_model = current["conversation_model"]
                except Exception:
                    pass
            if conversation_model is None or (due and conversation_model == row.get("conversation_model")):
                reader = getattr(self.source, "read_conversation", None)
                if callable(reader):
                    try:
                        parsed = reader(row["thread_id"])
                        if isinstance(parsed, dict) and isinstance(parsed.get("conversation_model"), str):
                            conversation_model = parsed["conversation_model"]
                    except Exception:
                        pass
        return dict(
            row,
            model_due=bool(due),
            now=self.clock(),
            home_key=self.home_key,
            primary_home=self.primary_home,
            relay_takes_model=relay_ok,
            live_reading=reading,
            reading_at=reading_at,
            conversation_model=conversation_model,
        )

    def _model_switch(self, row, vector, now, quiet_until, *, after_usage=False) -> bool:
        """Ask P23 for an immediate model choice on a waiting usage-limit record."""
        if (self.plug.null or vector["consent"][0] != machine.PASS
                or row["category"] != failures.USAGE_LIMIT or row["state"] not in EARLY_STATES
                or not self.plug.wants(Point.MODEL)):
            return False
        if not after_usage and vector["schedule"][1] not in ("not_due", "waiting_reset"):
            return False
        if machine.gate_schedule(row, now, quiet_until=quiet_until, early=True)[0] != machine.PASS:
            return False
        choice = self.plug.model(self._model_context(row, due=False))
        if choice is DEFER or not choice.early:
            return False
        self._model_choice = choice
        self._early_look = row["interruption_id"]
        vector["schedule"] = machine.gate(machine.PASS, machine.PLUGGED)
        return True

    def _model_return(self, row) -> bool:
        """Ask P23 whether a due continuation should carry an explicit model (such as returning to pool A)."""
        if self.plug.null or not self.plug.wants(Point.MODEL):
            return False
        choice = self.plug.model(self._model_context(row, due=True))
        if choice is DEFER:
            return False
        self._model_choice = choice
        return True

    def _model_usage(self, row, choice, *, refresh=True) -> dict:
        """Live quota check for `choice.pool`: after the stop, fresh, both windows >= `choice.min_percent`."""
        now = self.clock()
        reading_at, reading = self._model_reading(row, refresh=refresh)
        if reading_at is None or not isinstance(reading, dict):
            return dict(_MODEL_UNKNOWN)
        if now - reading_at > pools.READING_SECONDS or now < reading_at - 1:
            return dict(_MODEL_UNKNOWN)
        stop_at = row.get("completed_at") or row.get("detected_at")
        if type(stop_at) in (int, float) and reading_at < stop_at:
            return dict(_MODEL_UNKNOWN)
        stopped = self._newest_stop(choice.pool)
        if stopped is not None and reading_at < stopped:
            return dict(_MODEL_UNKNOWN)
        if pools.pool_room(reading, choice.pool, choice.min_percent):
            return {"available": True, "reset_at": None, "pool": choice.pool, "reason": pools.LIVE_READING}
        entry = reading.get(choice.pool)
        reset_at = entry.get("reset_at") if isinstance(entry, dict) else None
        return {"available": False, "reset_at": reset_at, "pool": choice.pool, "reason": pools.LIVE_READING}

    def _usage_step(self, row, vector, now, quiet_until, relaxed, early, forced):
        """Resolve a due model return or fall through to a model switch when the stopped pool has no quota."""
        if self._model_choice is None and not early and vector["consent"][0] == machine.PASS:
            self._model_return(row)
        active = relaxed or ("model" if self._model_choice is not None and self._model_choice.early
                             else "early" if early else None)
        usage = self.usage_for(row, active, forced)
        if (usage.get("available") is False and self._model_choice is None
                and self._model_switch(row, vector, now, quiet_until, after_usage=True)):
            active, early = "model", False
            usage = self.usage_for(row, active, forced)
        return active, early, usage

    def _model_usage_row(self, row) -> dict:
        """Annotate `row` with the sending model and pool for P3 usage listeners, or return `row` unchanged."""
        choice = self._model_choice
        if choice is None:
            return row
        return dict(row, sending_pool=choice.pool, sending_model=choice.model)

    def _model_carried(self) -> frozenset:
        """Return `{Point.MODEL}` when this dispatch carries an explicit model choice, else empty."""
        return frozenset({Point.MODEL}) if self._model_choice is not None else frozenset()

    def _model_launch_guard(self, guard_cm, claim, choice):
        """Re-check model, pool, listing, relay support and live reading inside the launch guard."""
        @contextmanager
        def _guard():
            with guard_cm as permitted:
                ok = permitted is True
                if ok:
                    ok = (pools.valid_model_id(choice.model)
                          and pools.model_prefix_pool(choice.model) == choice.pool
                          and choice.verify())
                if ok and self.primary_home:
                    takes = getattr(self.backend, "takes_model", None)
                    ok = callable(takes) and takes() is True
                if ok:
                    ok = self._model_usage(claim, choice, refresh=False).get("available") is True
                yield ok
        return _guard()

    def _attach_model(self, claim, launch_guard, carrying):
        """Attach the chosen model to `carrying` and wrap the launch guards, or leave untouched when none."""
        choice = self._model_choice
        if choice is None:
            return launch_guard
        carrying["model"] = choice.model
        if "start_guard" in carrying:
            carrying["start_guard"] = self._model_launch_guard(carrying["start_guard"], claim, choice)
        return self._model_launch_guard(launch_guard, claim, choice)

    def _model_answer(self, row) -> str | None:
        """Read the answer's model for `row`'s marker from the transcript, only when P23 is wanted."""
        reader = getattr(self.source, "read_conversation", None)
        if not callable(reader):
            return None
        try:
            parsed = reader(row["thread_id"])
        except Exception:
            return None
        return pools.answer_model(parsed, row.get("marker"))
