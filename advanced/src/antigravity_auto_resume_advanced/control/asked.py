# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""What every request of the Dashboard's is asked first (v0.1.2, out of control/resets.py, whose reset credits are Codex's):
whether the page it came from is stale, whether its capability stands on, whether its conversation is switched off."""
from __future__ import annotations

from ..vocabulary import ArmingState, Refusal


def _refused(refusal, runtime=None) -> dict:
    found = {"done": False, "refusal": Refusal(refusal)}
    if runtime is not None:
        try:
            found["generation"] = runtime.state.meta()["generation"]
        except Exception:
            pass
    return found


def _stale(runtime, generation) -> bool:
    try:
        return type(generation) is not int or runtime.state.meta()["generation"] != generation
    except Exception:
        return True


def _on(runtime, capability) -> bool:
    return runtime.states(fresh=True).get(capability, ArmingState.OFF) == ArmingState.ARMED


def _standing(runtime, capability) -> bool:
    """Whether `capability` is on or watched (v0.6.16-beta.3): what a person may set up - a rule, a conversation
    kept going, a queued message - since a watched capability has something to watch only once it has rows. A watched
    one's rows are evaluated and journalled, never acted on (runtime.Runtime.records); spending a credit now is still
    for one that is on alone (credit_now)."""
    return runtime.states(fresh=True).get(capability, ArmingState.OFF) in (ArmingState.ARMED, ArmingState.SHADOW)


def switched_off(runtime, thread) -> bool:
    """Whether core holds conversation `thread` switched off now, read from core's state as the Dashboard's
    own reads open it. One that cannot be read refuses nothing: P2 cancels a message whose conversation it
    finds off (engine/resetmessage.py)."""
    from antigravity_auto_resume.store import Store
    try:
        with Store(runtime.paths.state_dir) as store:
            return store.thread_enabled(thread) is False
    except Exception:
        return False
