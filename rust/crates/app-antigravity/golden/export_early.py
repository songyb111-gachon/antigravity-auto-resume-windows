"""Record early reset's answers, stamps and counts from the advanced Python implementation."""
from itertools import product
from pathlib import Path
import sys
from types import SimpleNamespace

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(root / "src"), str(root / "advanced/src")]
from antigravity_auto_resume import failures, machine
from antigravity_auto_resume.domain.plug import Alternative
from antigravity_auto_resume_advanced.engine.earlyreset import EarlyReset, LOOKED_EARLY
from antigravity_auto_resume_advanced.control import earlycheck, sendnow
from antigravity_auto_resume_advanced.vocabulary import OptionKey
from compact import save


class Scope:
    def __init__(self):
        self.at = 1000
        self.times, self.stamps, self.counts = {}, [], []

    def now(self):
        return self.at

    def stamp(self, key, at):
        self.times[key] = at
        self.stamps.append([str(key), at])
        return True

    def unstamp(self, key):
        self.times.pop(key, None)
        self.stamps.append([str(key), None])

    def stamped(self, key):
        return self.times.get(key)

    def count(self, word):
        self.counts.append(word)


def event(at, op, **over):
    item = dict(at=at, op=op, id="example-a", usage=True, waiting=True,
                pool="gemini", sending=None, stopped=900, eligible=100000,
                postponed=None, asked=None, usage_gate=True, early=True,
                available=True, reading=at, strict=False)
    item.update(over)
    return item


def run(patient, events):
    scoped = Scope()
    probe = EarlyReset(None, patient=patient)
    probe.bind(scoped)
    for e in events:
        scoped.at = e["at"]
        scoped.stamps, scoped.counts = [], []
        scoped.times[OptionKey.CHECK_ASKED] = e["asked"]
        row = dict(interruption_id=e["id"], category=failures.USAGE_LIMIT if e["usage"] else None,
                   state="waiting_reset" if e["waiting"] else None, blocked_pool=e["pool"],
                   sending_pool=e["sending"], detected_at=e["stopped"], not_before=e["postponed"])
        answer = None
        if e["op"] == "schedule":
            answer = probe.schedule(row, e["eligible"]) == Alternative.EARLY
        elif e["op"] == "not_taken":
            probe.not_taken(row)
        else:
            answer = probe.gate("usage" if e["usage_gate"] else "other", row,
                                {"schedule": LOOKED_EARLY if e["early"] else None}) == Alternative.HOLD
        e["expected"] = dict(answer=answer, stamps=scoped.stamps, counts=scoped.counts,
                             probe=probe.probe_at, read=probe.read_at, first=probe.first_available_at,
                             lifted=probe.lifted_at)
    return dict(patient=patient, events=events)


def probes():
    cases = []
    for patient, gap, delay, clicked, read in product(
            (False, True), (29, 30, 89, 90, 299, 300, 301), (0, 10, 60), (False, True), (False, True)):
        first = 1000 + delay
        second = first + gap
        events = [event(1000, "schedule"), event(first, "gate")]
        if not read:
            events.pop()
        events.append(event(second, "schedule", asked=second if clicked else None))
        # The core only calls usage for released records. A deferring schedule can still be
        # followed by a gate from another capability, which is covered separately below.
        if gap >= 300 or clicked:
            events.append(event(second, "gate"))
        cases.append(run(patient, events))
    for field, values in dict(usage=[False, None], waiting=[False, None], eligible=[None, 999, 1000, 1001],
                              postponed=[None, 999, 1000, 1001]).items():
        for value in values:
            cases.append(run(True, [event(1000, "schedule", **{field: value})]))
    for gap, pool, stop, withdrawn, same_gate in product(
            (299, 300, 301), ("gemini", "claude_gpt"), (999, 1000, 1001, 1301), (False, True), (False, True)):
        second = 1000 + gap
        events = [event(1000, "schedule"), event(1000, "gate"),
                  event(1000, "schedule", id="example-b", pool="claude_gpt"),
                  event(1000, "gate", id="example-b", pool="claude_gpt"),
                  event(second, "schedule", pool=pool, stopped=stop)]
        if withdrawn:
            events.append(event(second, "not_taken"))
        events.append(event(second, "gate", pool=pool, stopped=stop, early=same_gate,
                            strict=stop > second and not withdrawn and same_gate))
        cases.append(run(True, events))
    # A probe without a positive reading breaks the consecutive count; the first and last twelve
    # answers are retained so later stops can make use of the most recent pair.
    cases.append(run(True, [event(at, op) for at in range(1000, 7001, 300)
                            for op in ("schedule", "gate") if at != 1600 or op != "gate"]))
    for field, value in [("stopped", None), ("pool", None), ("reading", None), ("reading", 999),
                         ("available", None), ("available", False), ("sending", "unknown")]:
        cases.append(run(True, [event(1000, "schedule"), event(1000, "gate", strict=True, **{field: value})]))
    for field, value in [("usage_gate", False), ("early", False), ("sending", "claude_gpt"), ("id", "example-b")]:
        cases.append(run(True, [event(1000, "schedule"), event(1000, "gate", **{field: value})]))
    return cases


class ControlState:
    def __init__(self, checked, asked, written):
        self.times = {OptionKey.CHECKED_AT: checked, OptionKey.CHECK_ASKED: asked}
        self.written = written

    def stamped(self, capability, key):
        return self.times.get(key)

    def stamp(self, capability, key, time):
        self.times[key] = time
        return self.written

    def unstamp(self, capability, key):
        self.times.pop(key, None)


class Core:
    def __init__(self, waiting, asked, written):
        self.waiting, self.asked, self.written = waiting, asked, written

    def pending(self):
        return [dict(category=failures.USAGE_LIMIT, state="waiting_poll")] * self.waiting

    def early_check_asked(self, now):
        return self.asked

    def ask_early_check(self, now):
        self.asked = self.written
        return self.written

    def early_check_taken(self):
        self.asked = False


def checks():
    cases = []
    for registered, armed, waiting, checked, asked, core_asked in product(
            (False, True), (False, True), (0, 2), (None, 970, 971, 1001), (None, 699, 700, 1000), (False, True)):
        for written, running in [(True, True), (True, False), (False, True)]:
            state = ControlState(checked, asked, written)
            core = Core(waiting, core_asked, written)
            runtime = SimpleNamespace(registry={"early_reset": True} if registered else {},
                                      states=lambda **kw: {"early_reset": "armed" if armed else "off"},
                                      state=state, clock=lambda: 1000, paths=None)
            sendnow.wake = lambda paths: running
            answer = earlycheck.check(runtime, core)
            cases.append(dict(registered=registered, armed=armed, waiting=waiting, checked=checked, asked=asked,
                              core_asked=core_asked, written=written, running=running,
                              expected=answer.get("check", answer["refusal"])))
    return cases


def views():
    cases = []
    # Decoding the core's persisted gate vector is outside the decision being compared.
    original = machine.decode_gates
    machine.decode_gates = lambda value: {"usage": value}
    words = {"available": (machine.PASS, machine.PLUGGED), "held": (machine.WAIT, machine.HELD),
             "still_limited": (machine.WAIT, "usage_unavailable"), "unknown": (machine.WAIT, "other"),
             "not_read": (machine.WAIT, machine.NOT_CHECKED)}
    try:
        for desktop, checked, found, evaluated, reads, asked in product(
                (False, True), (None, 940, 941), (None, 941), (None, 939, 941),
                (["held"], ["still_limited", "unknown"], ["unknown"], ["not_read"], ["unknown", "available"], []),
                (None, 1000)):
            state = ControlState(checked, asked, True)
            state.times.update({OptionKey.FOUND_AT: found, OptionKey.AVAILABLE_AT: 900, OptionKey.LIFTED_AT: 941})
            runtime = SimpleNamespace(states=lambda **kw: {"early_reset": "armed"}, state=state,
                                      clock=lambda: 1000, _desktop=desktop)
            rows = [dict(category=failures.USAGE_LIMIT, state="waiting_reset", gate_eval_at=evaluated,
                         gate_eval=words[word]) for word in reads]
            core = SimpleNamespace(pending=lambda: rows)
            answer = earlycheck.view(runtime, core)["early_check"]
            cases.append(dict(desktop=desktop, checked=checked, found=found, evaluated=evaluated,
                              reads=reads, asked=asked, expected=answer))
    finally:
        machine.decode_gates = original
    return cases


if __name__ == "__main__":
    save("early", {"probes": probes(), "checks": checks(), "views": views()})
