"""Golden cases for a switch whose record is a wrap-up's continuation (`PoolSwitch._wrapped`).

Runs the real `PoolSwitch` with an in-memory ledger and writes every answer to `tests/golden/wrapped.json`.
Pass the unpacked adv013 tree as the only argument.
"""
import sys
from pathlib import Path
from types import SimpleNamespace

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(Path(__file__).resolve().parent), str(root / "src"), str(root / "advanced/src")]

from antigravity_auto_resume_advanced.engine import poolswitch
from compact import save

KEY = "0123456789abcdef" * 4


def answer(row_state, finished, reason, launching):
    changes = []
    made = {"record_id": KEY, "finished_at": 2.0 if finished else None, "reason": reason,
            "launching_at": 1.0 if launching else None}
    switch = object.__new__(poolswitch.PoolSwitch)
    switch._scoped = SimpleNamespace(
        continuations_of=lambda *_, **__: [made],
        pool_switches=SimpleNamespace(update=lambda key, *, state: changes.append(state)))
    record = switch._wrapped({"interruption_id": KEY, "thread_id": "t", "state": row_state})
    return {"row_state": row_state, "finished": finished, "reason": reason, "launching": launching,
            "new_state": changes[0] if changes else None, "record_state": record and record["state"]}


if __name__ == "__main__":
    reasons = [None, *(reason.value for reason in poolswitch.ContinuationReason)]
    save("wrapped", [answer(state, finished, reason, launching)
                     for state in ("submitting", "sent") for finished in (False, True)
                     for reason in reasons for launching in (False, True)])
