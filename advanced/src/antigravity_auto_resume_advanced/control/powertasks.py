# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Dashboard-only selection and one-shot arming of core's power action.

The list contains the running Antigravity conversations selected by the person.
Core's nonce binds the list to its own power arming and countdown.
"""
from __future__ import annotations

from antigravity_auto_resume.domain import ids

from ..engine import powertasks
from ..vocabulary import ArmingState, Refusal

LIMIT = 200
ACTIONS = ("sleep", "hibernate", "shut_down")
GRACE_MINUTES = (2, 5, 10, 15, 30)


def _refused(refusal, runtime):
    found = {"done": False, "refusal": Refusal(refusal)}
    try:
        found["generation"] = runtime.state.meta()["generation"]
    except Exception:
        pass
    return found


def _stale(runtime, generation):
    try:
        return type(generation) is not int or generation != runtime.state.meta()["generation"]
    except Exception:
        return True


def _on(runtime, capability):
    return runtime.states(fresh=True).get(capability) == ArmingState.ARMED


def _offered(runtime):
    """The eligible desktop conversations with a known running user turn."""
    from antigravity_auto_resume.store import Store
    reader = powertasks.Turns(runtime.paths)
    with Store(runtime.paths.state_dir) as store:
        off = store.disabled_threads()
    found = []
    from antigravity_auto_resume.antigravity.source import _row_modified_epoch
    for row in sorted(reader.source.conversations(), key=lambda row: _row_modified_epoch(row) or 0, reverse=True):
        thread = row["conversation_id"]
        if thread in off or row.get("killed"):
            continue
        try:
            latest = reader.latest(thread, row=row)
        except Exception:
            continue
        if latest is not None and latest.status == "inProgress":
            found.append((thread, reader.source._labels(row)["name"] or thread))
        if len(found) >= LIMIT:
            break
    return found


def _control(runtime):
    from antigravity_auto_resume.control import Control
    return Control(runtime.paths)


def _armed(runtime):
    """Core's arming when it is one for tasks, with its nonce, else None."""
    from antigravity_auto_resume import poweraction
    why, document = _control(runtime).read_power_action()
    if why == poweraction.READ_UNREADABLE:
        raise OSError("power action unreadable")
    armed = (document or {}).get("armed") if why == poweraction.READ_OK else None
    return armed if poweraction.for_tasks(armed) else None


def view(runtime, code=None) -> dict:
    """advanced-power-tasks: {"running": [{thread_id, name}], "armed": None or {action, grace_seconds, failed,
    interrupted, tasks: [{thread_id, end}]}}."""
    try:
        offered = _offered(runtime)
        armed = _armed(runtime)
    except Exception:
        return _refused(Refusal.STATE_UNAVAILABLE, runtime)
    shown = None
    if armed is not None:
        document = powertasks.read(runtime.paths)
        if document is not None and document["nonce"] == armed["nonce"]:
            code = code or powertasks.make(runtime.paths)
            shown = {"action": armed["action"], "grace_seconds": armed["grace_seconds"],
                     "failed": document["failed"], "interrupted": document["interrupted"],
                     "tasks": [{"thread_id": task["thread_id"], "end": end} for task, end in code.stand(document)]}
    found = {"done": True, "refusal": None, "running": [{"thread_id": thread, "name": name} for thread, name in offered],
             "armed": shown}
    try:
        found["generation"] = runtime.state.meta()["generation"]
    except Exception:
        pass
    return found


def arm(runtime, threads, action, grace_minutes, failed, interrupted, generation, turns=None) -> dict:
    """advanced-power-tasks-arm: core's power action armed, once, for `threads` (each running now), and the list
    written with that arming's nonce. A list that cannot be written turns the arming off again."""
    from antigravity_auto_resume.control import ControlError
    if (not isinstance(threads, list) or not 1 <= len(threads) <= powertasks.MOST
            or not all(type(thread) is str and ids.is_uuid(thread) for thread in threads)
            or len(set(threads)) != len(threads) or action not in ACTIONS
            or type(grace_minutes) is not int or grace_minutes not in GRACE_MINUTES
            or type(failed) is not bool or type(interrupted) is not bool):
        return _refused(Refusal.INVALID_REQUEST, runtime)
    if _stale(runtime, generation):
        return _refused(Refusal.STALE_GENERATION, runtime)
    if not _on(runtime, powertasks.CAPABILITY):
        return _refused(Refusal.NOT_ON, runtime)
    try:
        offered = {thread for thread, _name in _offered(runtime)}
        reader = turns
        if reader is None:
            reader = powertasks.Turns(runtime.paths)
        tasks = []
        for thread in threads:
            latest = reader.latest(thread) if thread in offered else None
            if latest is None or latest.status != "inProgress":
                return _refused(Refusal.NO_TURN_RUNNING, runtime)
            tasks.append({"thread_id": thread, "turn_id": latest.turn_id})
    except Exception:
        return _refused(Refusal.STATE_UNAVAILABLE, runtime)
    from antigravity_auto_resume.control import Control
    layer = Control(runtime.paths, plug=_plug_of(runtime))
    choice = {"action": action, "after": "any_end", "repeat": "once", "grace_minutes": grace_minutes}
    written = []

    def prepare(armed):
        document = {"format": powertasks.FORMAT, "nonce": armed["nonce"], "armed_at": armed["armed_at"],
                    "failed": failed, "interrupted": interrupted, "tasks": tasks}
        written.append(powertasks.write(runtime.paths, document))
        return written[-1]

    try:
        layer.arm_power_action(choice, actor="dashboard", tasks=True, prepare_tasks=prepare)
    except ControlError as error:
        if written == [False]:
            return _refused(Refusal.STATE_UNAVAILABLE, runtime)
        found = _refused(Refusal.POWER_REFUSED, runtime)
        found["reason"] = getattr(error, "code", None)
        return found
    # Turned off while this armed (v0.6.23 audit seatA:B-M8): a way off that ran between the first look and the arming
    # found nothing armed to turn off, so this turns it off - an arming for tasks never outlives its capability.
    if not _on(runtime, powertasks.CAPABILITY):
        try:
            layer.disarm_power_action("dashboard")
        except ControlError:
            pass
        powertasks.remove(runtime.paths)
        return _refused(Refusal.NOT_ON, runtime)
    return view(runtime)


def _plug_of(runtime):
    """This edition's plug as the arming is asked through: one whose runtime is this one, so core's check that a plug
    answers for tasks (P21's `wants`) reads the capability's state as this request does."""
    from ..plug import AdvancedPlug
    made = AdvancedPlug(runtime.paths)
    made._runtime = runtime
    return made


def follow(paths, armed) -> None:
    """The capability's stored state moved (arming.py): while it is not on, core's power action armed for tasks is
    turned off and the list goes, so nothing waits for an answer that never comes. Never raises."""
    if armed:
        return
    try:
        from antigravity_auto_resume import poweraction
        from antigravity_auto_resume.control import Control
        layer = Control(paths)
        why, document = layer.read_power_action()
        if why == poweraction.READ_UNREADABLE:
            return
        if why == poweraction.READ_OK and poweraction.for_tasks((document or {}).get("armed")):
            layer.disarm_power_action("dashboard")
        powertasks.remove(paths)
    except Exception:
        pass
