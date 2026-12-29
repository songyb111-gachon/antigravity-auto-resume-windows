"""Record synthetic answers. Pass the unpacked adv013 tree as the only argument."""
import json
from pathlib import Path
import sys

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(root / "src"), str(root / "advanced/src")]
out = Path(__file__).resolve().parents[1] / "tests/golden"

from antigravity_auto_resume.antigravity import history, source
from antigravity_auto_resume.antigravity.passed import step_turn_id
from antigravity_auto_resume_advanced.engine import powertasks as power

thread = "00000000-0000-4000-8000-000000000001"
ids = [step_turn_id(thread, n) for n in range(30)]
cases = []


def case(pattern="ud", records=(), **changes):
    rows = []
    for i, letter in enumerate(pattern):
        kind = {"u": "USER_INPUT", "e": "ERROR_MESSAGE"}.get(letter, "PLANNER_RESPONSE")
        status = {"r": "RUNNING", "e": "ERROR", "x": "ERROR"}.get(letter, "DONE")
        rows.append(dict(type=kind, status=status, step_index=i))
    users = [r for r in rows if r["type"] == "USER_INPUT"]
    parsed = dict(exists=True, complete=True, turns=[r for r in rows if r["type"] != "ERROR_MESSAGE"],
                  user_inputs=users, errors=[r for r in rows if r["status"] == "ERROR"])
    row = dict(conversation_id=thread, status="IDLE", killed=False, not_fully_idle=False,
               nesting_depth=0, step_count=len(rows), last_user_input_step_index=users[-1]["step_index"],
               termination_reason=4)
    row.update(changes)
    src = source.AntigravitySource(root)
    src._conversation_row = lambda t: row
    src.read_conversation = lambda t: parsed
    src._failure_record_for = lambda *args, **kwargs: None
    turns = power.Turns(None, source=src)
    task = dict(thread_id=thread, turn_id=ids[0])
    result = power.end_of(task, records, turns.status, turns.latest, turns.error_turns, turns.pending_failure)
    latest = src.latest_taken_up(thread)
    cases.append([row, rows, records, history.summary_is_running(row), turns.status(thread, ids[0]),
                  turns.latest(thread).turn_id, sorted(turns.error_turns(thread, ids[0])), result,
                  latest and [latest["ordinal"], latest["status"], latest["turn_status"]]])


for status in [None, 0, 1, 2, 3, 4, 5, "RUNNING", "CANCELING", "BUSY", "idle", "CASCADE_RUN_STATUS_IDLE",
               "CASCADE_RUN_STATUS_BUSY", "CASCADE_RUN_STATUS_CANCELING", "CASCADE_RUN_STATUS_RUNNING"]:
    case(status=status)
for status in [None, 0, 1, 2, 3, 4, 5]:
    case(summary_status=status)
for key in ["cut_off", "killed", "not_fully_idle", "summary_not_fully_idle",
            "background_task_count", "has_running_subagents"]:
    case(**{key: 1 if key not in ("cut_off", "killed") else True})
for reason in [None, 0, 1, 2, 3, 4, 5]:
    for pattern in ["u", "ud", "ue", "ued", "ude", "ux", "ur", "ueud", "ueue"]:
        case(pattern, termination_reason=reason)


def record(state, turn=0, recovery=None, key="a", parent=None, at=1):
    return dict(state=state, turn_id=ids[turn], recovery_turn_id=recovery,
                interruption_id=key, parent_interruption_id=parent, detected_at=at)


for state in sorted(power.machine.STATES | {"future"}):
    for pattern in ["ud", "ueud"]:
        case(pattern, [record(state)])
for state in ["recovered", "resumed", "handed_over", "recovery_turn_failed"]:
    for recovery in [ids[0], ids[2], ids[9], "bad"]:
        case("ueud", [record(state, 1, recovery)])
for at in [0, 1, 2]:
    case("ued", [record("failed", key="b"), record("queued", 1, at=at)])
case("ueud", [record("superseded"), record("queued", 9, key="b", parent="a")])
case("ueud", [record("failed"), record("queued", 9, key="b", parent="a")])
case("ud", [record("failed")], termination_reason=2)
case("ud", [record("failed")], status=2)
case("udud", status=2)
for count in [11, 12, 13]:
    case("u" * count + "d", [record("recovered", i, ids[i+1], str(i)) for i in range(count-1)])

from unittest.mock import patch

failures = []
for code in [1, 2, 3, 7, 8, 10, 13, 16]:
    raw = bytes([194, 1, 9, 26, 7, 50, 3, 120, 45, 49, 56, code])
    step = dict(step_payload=raw, step_index=1, step_status=7, user_step_index=0, stop_epoch=1700000002)
    row = dict(status="IDLE", termination_reason=1, last_user_input_step_index=0, killed=False,
               step_count=2, nesting_depth=0, not_fully_idle=False, conversation_id=thread)
    user = dict(type="USER_INPUT", status="DONE", step_index=0, created_at_epoch=1700000000)
    parsed = dict(exists=True, complete=True, last_step_index=1, turns=[user], user_inputs=[user],
                  conversation_model="gemini-test", conversation_pool="gemini", errors=[step])
    src = source.AntigravitySource(root)
    src._conversation_row = lambda t: row
    src.read_conversation = lambda t: parsed
    with patch.object(history, "read_error_steps_with_latest", return_value=([step], 1)):
        result = src.latest_taken_up(thread)
        pending = power.Turns(None, source=src).pending_failure(thread, ids[0])
    failures.append([list(raw), row, result["ordinal"], result["category"], result.get("blocked_pool"),
                     result.get("identity_at"), result.get("completed_at"), result.get("admissible", False), pending])

votes = [[ends, f, i, power.judge(ends, f, i)] for f in [True, False] for i in [True, False]
         for ends in [[], *[[a, b] for a in power.ENDS for b in power.ENDS]]]
(out / "adv013_turns.json").write_text(json.dumps([ids[0], cases, votes, failures], separators=(",", ":")) + "\n",
                                       encoding="utf8", newline="\r\n")
