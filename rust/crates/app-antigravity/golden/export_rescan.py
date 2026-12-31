"""Desktop rescan decisions from Python (`rescan.py`, `control/actions.py`, `locales/en.json`)."""
from __future__ import annotations

import json
from pathlib import Path
import sys
import tempfile
from unittest.mock import patch

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(root / "src"), str(root / "advanced/src")]

from antigravity_auto_resume import rescan
from antigravity_auto_resume.antigravity import AntigravitySource, transcript
from antigravity_auto_resume.antigravity.source import step_turn_id
from antigravity_auto_resume.antigravity.transcript import TranscriptTooLarge
from antigravity_auto_resume.domain import ids
from antigravity_auto_resume.domain.states import WAITING
from compact import save

THREAD = "00000000-0000-4000-8000-000000000001"
OTHER_THREAD = "00000000-0000-4000-8000-000000000002"
KEY_A = "a" * 64
KEY_B = "b" * 64
SHORT_A = ids.short_marker(KEY_A)
FULL_A = ids.marker(KEY_A)
SHORT_B = ids.short_marker(KEY_B)
CUSTOM_M = "[antigravity-auto-resume:0123456789abcdef]"


def user_row(idx, content="hello", *, source="USER_EXPLICIT", status="DONE", truncated=None):
    row = {
        "step_index": idx,
        "type": "USER_INPUT",
        "source": source,
        "status": status,
        "content": content,
        "created_at": "2026-12-20T00:00:00Z",
    }
    if truncated is not None:
        row["truncated_fields"] = truncated
    return row


def planner_row(idx, status="DONE"):
    return {
        "step_index": idx,
        "type": "PLANNER_RESPONSE",
        "status": status,
        "content": "answer",
        "created_at": "2026-12-20T00:00:01Z",
    }


def error_row(idx):
    return {
        "step_index": idx,
        "type": "ERROR_MESSAGE",
        "status": "ERROR",
        "error": "quota exhausted",
        "created_at": "2026-12-20T00:00:02Z",
    }


def parse_tx(rows, *, stable=True):
    """Parse transcript rows through Python's real `read_transcript_full`."""
    scratch = root / "rust/target/scratch"
    scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=scratch) as folder:
        home = Path(folder)
        path = home / "brain" / THREAD / ".system_generated" / "logs" / "transcript_full.jsonl"
        path.parent.mkdir(parents=True, exist_ok=True)
        lines = []
        for row in rows:
            if row is None:
                lines.append("{broken")
            else:
                lines.append(json.dumps(row, separators=(",", ":")))
        path.write_text("\n".join(lines) + ("\n" if lines else ""), encoding="utf-8")
        parsed = transcript.read_transcript_full(home, THREAD)
        if not stable:
            parsed["complete"] = False
        return parsed


class FakeSource(AntigravitySource):
    def __init__(self, steps_kind, steps_rows, tx_kind, parsed):
        super().__init__(Path("."))
        self._steps_kind = steps_kind
        self._steps_rows = steps_rows
        self._tx_kind = tx_kind
        self._parsed = parsed

    def conversation_steps(self, conversation_id):
        if self._steps_kind == "unreadable":
            raise OSError("steps db unreadable")
        return [{"idx": idx, "step_type": st} for idx, st in self._steps_rows]

    def read_conversation(self, conversation_id):
        if self._tx_kind == "missing":
            return {"exists": False}
        if self._tx_kind == "too_large":
            raise TranscriptTooLarge("too large")
        if self._tx_kind == "unreadable":
            raise OSError("transcript unreadable")
        return self._parsed


class FakeEngine:
    def __init__(self, source, fresh, valid):
        self.source = source
        self._fresh = fresh
        self._valid = valid

    def clock(self):
        return 1_766_000_000.0

    def fresh_throughout(self, thread, now):
        if self._fresh == "raise":
            raise RuntimeError("projection error")
        return bool(self._fresh)

    def valid_interruption(self, row):
        if self._valid == "raise":
            raise RuntimeError("latest error")
        return bool(self._valid)


def run_case(
    name,
    *,
    home_known=True,
    deadline=None,
    monotonic=100.0,
    interruption_id=KEY_A,
    thread_id=THREAD,
    anchor=2,
    turn_id="AUTO",
    marker=None,
    steps_kind="read",
    steps=((0, 14), (1, 15), (2, 17)),
    tx_kind="read",
    tx_rows=None,
    tx_stable=True,
    history_settled=True,
    fresh=True,
    valid=True,
):
    if turn_id == "AUTO":
        turn_id = step_turn_id(thread_id, anchor) if isinstance(thread_id, str) and ids.is_uuid(thread_id) and type(anchor) is int and anchor >= 0 else None
    if tx_rows is None:
        tx_rows = [user_row(0, "start"), planner_row(1), error_row(2)]

    row = {
        "interruption_id": interruption_id,
        "thread_id": thread_id,
        "ordinal": anchor,
        "turn_id": turn_id,
    }
    if marker is not None:
        row["marker"] = marker

    if not home_known:
        outcome, reason = "unresolved", rescan.HOME_UNKNOWN
    else:
        parsed = parse_tx(tx_rows, stable=tx_stable) if tx_kind == "read" else None
        source = FakeSource(steps_kind, steps, tx_kind, parsed)
        engine = FakeEngine(source, fresh, valid)
        with patch.object(rescan.time, "monotonic", return_value=monotonic if monotonic is not None else 0.0):
            try:
                outcome, reason = rescan.judge(engine, row, [row], deadline=deadline)
            except Exception:
                outcome, reason = "unresolved", "unreadable"

    return {
        "name": name,
        "home_known": home_known,
        "deadline": deadline,
        "monotonic": monotonic,
        "interruption_id": interruption_id,
        "thread_id": thread_id,
        "anchor": anchor,
        "turn_id": turn_id,
        "markers": [marker] if marker is not None else [],
        "steps_kind": steps_kind,
        "steps": [list(pair) for pair in steps],
        "tx_kind": tx_kind,
        "tx_rows": tx_rows,
        "tx_stable": tx_stable,
        "history_settled": history_settled,
        "fresh": None if fresh == "raise" else fresh,
        "valid": None if valid == "raise" else valid,
        "expected": [outcome, reason],
    }


def build_cases():
    cases = []
    add = lambda *a, **kw: cases.append(run_case(*a, **kw))

    # Home & time limits (borders and None).
    add("home_unknown", home_known=False)
    add("home_unknown_beats_out_of_time", home_known=False, deadline=50.0, monotonic=100.0)
    add("home_unknown_none", home_known=None)
    add("deadline_none", deadline=None, monotonic=100.0)
    add("deadline_before", deadline=100.0, monotonic=99.5)
    add("deadline_exact_border", deadline=100.0, monotonic=100.0)
    add("deadline_exceeded", deadline=100.0, monotonic=100.001)
    add("deadline_with_none_monotonic", deadline=100.0, monotonic=None)

    # Anchor & identity checks.
    add("thread_none", thread_id=None, turn_id="00000000-0000-4000-8000-000000000099")
    add("thread_empty", thread_id="", turn_id="00000000-0000-4000-8000-000000000099")
    add("thread_not_uuid", thread_id="not-a-uuid", turn_id="00000000-0000-4000-8000-000000000099")
    add("thread_uppercase_uuid", thread_id=THREAD.upper(), turn_id=step_turn_id(THREAD, 2))
    add("anchor_none", anchor=None, turn_id=step_turn_id(THREAD, 2))
    add("anchor_negative", anchor=-1, turn_id=step_turn_id(THREAD, 0))
    add("anchor_zero_rechecked", anchor=0, steps=((0, 17),), tx_rows=[error_row(0)])
    add("turn_id_none", turn_id=None)
    add("turn_id_wrong_step", turn_id=step_turn_id(THREAD, 1))
    add("turn_id_wrong_thread", turn_id=step_turn_id(OTHER_THREAD, 2))

    # Steps read states.
    add("steps_unreadable", steps_kind="unreadable")
    add("steps_empty", steps=())
    add("steps_anchor_type_14", steps=((0, 14), (2, 14)))
    add("steps_anchor_type_15", steps=((0, 14), (2, 15)))
    add("steps_anchor_missing_other_error", steps=((0, 14), (1, 17)))
    add("steps_duplicate_index", steps=((0, 14), (2, 17), (2, 14)))

    # Transcript read states & stability.
    add("tx_missing", tx_kind="missing")
    add("tx_too_large", tx_kind="too_large")
    add("tx_unreadable", tx_kind="unreadable")
    add("tx_unstable_no_newer_stale", tx_stable=False, fresh=False)
    add("tx_unstable_no_newer_mock_fresh", tx_stable=False, fresh=True)
    add("tx_unstable_with_input", tx_stable=False, steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3)])
    add("tx_unstable_with_non_input_newer", tx_stable=False, steps=((0, 14), (2, 17), (3, 15)))
    add("tx_malformed_line_no_newer", tx_rows=[user_row(0), None, error_row(2)], fresh=False)
    add("tx_unordered_rows_with_input", steps=((0, 14), (2, 17), (4, 14)), tx_rows=[user_row(4), user_row(0), error_row(2)])
    add("history_unsettled_false", history_settled=False, steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3)])
    add("history_unsettled_none", history_settled=None)

    # Alignment between steps DB and transcript.
    add("steps_input_missing_from_tx", steps=((0, 14), (2, 17), (3, 14)))
    add("tx_input_missing_from_steps", tx_rows=[user_row(0), error_row(2), user_row(3)])
    add("tx_input_truncated", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "hi", truncated=["content"])])
    add("tx_input_blank_content", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "   ")])
    add("tx_input_duplicate_step_index", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "first"), user_row(3, "second")])
    add("tx_two_inputs_second_truncated", steps=((0, 14), (2, 17), (3, 14), (5, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "ok"), user_row(5, "cut", truncated=["content"])])

    # Marker delivery proof.
    add("marker_short_retires", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "go on\n" + SHORT_A)])
    add("marker_full_retires", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "go on\n" + FULL_A)])
    add("marker_custom_stored_retires", marker=CUSTOM_M, steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "go on\n" + CUSTOM_M)])
    add("marker_wrapped_user_request_retires", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, f"<USER_REQUEST>\nplease continue {SHORT_A}\n</USER_REQUEST>\n<META>")])
    add("marker_outside_user_request_ignored", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, f"<USER_REQUEST>\nplain text\n</USER_REQUEST>\n{SHORT_A}")])
    add("marker_while_running_still_retires", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, SHORT_A, status="RUNNING")])
    add("marker_status_none_still_retires", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, SHORT_A, status=None)])
    add("marker_beats_later_person_turn", steps=((0, 14), (2, 17), (3, 14), (5, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, SHORT_A), user_row(5, "person reply")])
    add("marker_twice_same_step_retires", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, f"{SHORT_A} {FULL_A}")])
    add("marker_duplicate_two_steps", steps=((0, 14), (2, 17), (3, 14), (5, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, SHORT_A), user_row(5, FULL_A)])
    add("marker_duplicate_beats_person_turn", steps=((0, 14), (2, 17), (3, 14), (5, 14), (7, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, SHORT_A), user_row(5, SHORT_A), user_row(7, "person")])
    add("marker_other_record_not_retired", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "wrapup " + SHORT_B)])
    add("marker_implicit_source_ignored", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, SHORT_A, source="USER_IMPLICIT")])
    add("marker_before_anchor_ignored", tx_rows=[user_row(0, SHORT_A), planner_row(1), error_row(2)])
    add("marker_short_16hex_key_retires", interruption_id="c" * 16, steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "[antigravity-auto-resume:" + "c" * 16 + "]")])
    add("marker_invalid_extra_ignored", marker="[antigravity-auto-resume:nothex]", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "nothex", status="RUNNING")])
    add("marker_retires_even_when_projection_stale", fresh=False, valid=False, steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, SHORT_A)])

    # Person's later turn proof.
    add("person_explicit_done_retires", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "next step")])
    add("person_after_sibling_marker_retires", steps=((0, 14), (2, 17), (3, 14), (5, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, SHORT_B), user_row(5, "human")])
    add("person_retires_when_stale_and_invalid", fresh=False, valid=False, steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "human")])
    add("person_retires_with_none_interruption_id", interruption_id=None, steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "human")])
    add("person_running_unproven", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "human", status="RUNNING")])
    add("person_status_none_unproven", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "human", status=None)])
    add("person_status_error_unproven", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "human", status="ERROR")])
    add("person_implicit_done_unproven", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "auto", source="USER_IMPLICIT", status="DONE")])
    add("person_source_none_unproven", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, "auto", source=None, status="DONE")])

    # Rewound transcript (edited message at step 3 replacing step 3's marker).
    add("rewound_replaced_marker_not_delivery", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, SHORT_A), planner_row(4), user_row(3, "edited", status="RUNNING")])
    add("rewound_edited_person_done_retires", steps=((0, 14), (2, 17), (3, 14)), tx_rows=[user_row(0), error_row(2), user_row(3, SHORT_A), planner_row(4), user_row(3, "edited", status="DONE")])

    # No user inputs after anchor, checking newer non-14 steps and last_step_index.
    add("newer_planner_step_unproven", steps=((0, 14), (2, 17), (3, 15)))
    add("newer_error_step_unproven", steps=((0, 14), (2, 17), (3, 17)))
    add("newer_checkpoint_step_unproven", steps=((0, 14), (2, 17), (3, 23)))
    add("tx_last_step_above_anchor_unproven", tx_rows=[user_row(0), error_row(2), planner_row(3)])
    add("tx_last_step_equals_anchor_rechecked", tx_rows=[user_row(0), error_row(2)])
    add("tx_empty_last_step_none_rechecked", tx_rows=[])

    # Freshness and valid_interruption.
    add("stale_projection", fresh=False, valid=True)
    add("fresh_none_stale", fresh=None, valid=True)
    add("latest_turn_changed", fresh=True, valid=False)
    add("valid_raises_unreadable", fresh=True, valid="raise")
    add("rechecked_clean", fresh=True, valid=True)

    return cases


def build_ordering():
    rows = [
        {"interruption_id": "d" * 64, "thread_id": THREAD, "state": "waiting_poll", "detected_at": 200.0, "cancel_requested": False, "submitted_at": None, "queue_id": None},
        {"interruption_id": "b" * 64, "thread_id": THREAD, "state": "waiting_reset", "detected_at": 100.0, "cancel_requested": False, "submitted_at": None, "queue_id": None},
        {"interruption_id": "a" * 64, "thread_id": THREAD, "state": "waiting_backoff", "detected_at": 100.0, "cancel_requested": False, "submitted_at": None, "queue_id": None},
        {"interruption_id": "c" * 64, "thread_id": THREAD, "state": "waiting_retry", "detected_at": 150.0, "cancel_requested": True, "submitted_at": None, "queue_id": None},
        {"interruption_id": "e" * 64, "thread_id": THREAD, "state": "waiting_for_app", "detected_at": 120.0, "cancel_requested": False, "submitted_at": 125.0, "queue_id": None},
        {"interruption_id": "f" * 64, "thread_id": THREAD, "state": "waiting_for_loaded_thread", "detected_at": 130.0, "cancel_requested": False, "submitted_at": None, "queue_id": "q1"},
        {"interruption_id": "1" * 64, "thread_id": THREAD, "state": "waiting_for_usage", "detected_at": 110.0, "cancel_requested": False, "submitted_at": None, "queue_id": None},
        {"interruption_id": "2" * 64, "thread_id": THREAD, "state": "submitting", "detected_at": 50.0, "cancel_requested": False, "submitted_at": None, "queue_id": None},
        {"interruption_id": "3" * 64, "thread_id": THREAD, "state": "queued", "detected_at": 60.0, "cancel_requested": False, "submitted_at": None, "queue_id": None},
        {"interruption_id": "4" * 64, "thread_id": THREAD, "state": "superseded_by_user", "detected_at": 70.0, "cancel_requested": False, "submitted_at": None, "queue_id": None},
        {"interruption_id": "5" * 64, "thread_id": OTHER_THREAD, "state": "waiting_for_app", "detected_at": 100.0, "cancel_requested": False, "submitted_at": None, "queue_id": None},
    ]
    ordered = sorted(rows, key=lambda r: (r["detected_at"], r["interruption_id"]))
    waiting = [
        r["interruption_id"]
        for r in ordered
        if r["state"] in WAITING and not r["cancel_requested"] and r["submitted_at"] is None and r["queue_id"] is None
    ]
    return {"rows": rows, "expected_order": waiting}


def reason_keys():
    en = json.loads((root / "src/antigravity_auto_resume/locales/en.json").read_text(encoding="utf-8"))
    return sorted(k for k in en if k.startswith("desktop.rescan.reason."))


if __name__ == "__main__":
    payload = {
        "reason_keys": reason_keys(),
        "cases": build_cases(),
        "ordering": build_ordering(),
    }
    save("rescan", payload)
