"""Golden cases of the conversation list and of the stops taken up or passed over. See export2.py."""
import io
import json
import random
from datetime import datetime, timezone
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

from antigravity_auto_resume.antigravity import errors, history, passed, paths, relay, source, transcript
from antigravity_auto_resume.domain import errors as domain_errors
from antigravity_auto_resume_advanced.engine import cli_sessions
from export import field
from export2_relay import KEY, MARK, OTHER, OUT, UUID, save

NOW = 1_760_000_000.0
Source = source.AntigravitySource
SAMPLES = json.loads((OUT / "errors.json").read_text(encoding="utf-8"))
SAMPLES = [s for s in SAMPLES if not s.get("private_number") and not s.get("oversized_model")]
# Freeze the draw population, not the verdicts. Eight formerly recoverable
# errors are permission denials now. Dropping them would reshuffle every world.
GOOD = [s for index, s in enumerate(SAMPLES)
        if s["expected"].get("recoverable") or index in {59, 359, 412, 433, 769, 911, 1093, 1369}]


def iso(at):
    return datetime.fromtimestamp(at, timezone.utc).isoformat().replace("+00:00", "Z")


class FakeDb:
    """The two reads of the summaries, answered from dicts: no file and no database."""
    def __init__(self, rows):
        self.rows = rows

    def execute(self, query, _args=()):
        if query.startswith("PRAGMA"):
            names = [*(self.rows[0] if self.rows else {}), "raw_summary"]
            return SimpleNamespace(fetchall=lambda: [(0, name) for name in names])
        if query.startswith("SELECT status"):
            picked = [(r["status"], r["not_fully_idle"], r["raw_summary"], r["raw_summary_type"], r["killed"],
                       r["parent_conversation_id"], r["nesting_depth"]) for r in self.rows]
            return SimpleNamespace(fetchall=lambda: picked)
        return SimpleNamespace(fetchall=lambda: self.rows)

    def close(self):
        pass


def listed(rows, **flags):
    there = SimpleNamespace(is_file=lambda: True)
    with (mock.patch.object(history, "assert_safe_read_path", lambda p, **_k: there), mock.patch.object(history, "summaries_db", lambda _h: there),
          mock.patch.object(history, "_open_readonly", lambda _p: FakeDb(rows))):
        return history.list_conversations(None, **flags)


def is_idle(rows):
    with (mock.patch.object(history.paths, "assert_safe_read_path", lambda p, **_k: p), mock.patch.object(history.paths, "summaries_db", lambda _h: None),
          mock.patch.object(history, "_open_readonly", lambda _p: FakeDb(rows))):
        return history.conversation_is_idle(None, UUID)


class Handle(io.BytesIO):
    def fileno(self):
        return 0


def read_transcript(rows):
    """`rows` of None are lines that are no JSON. None for no transcript at all."""
    raw = b"" if rows is None else b"".join((b"{" if row is None else json.dumps(row).encode()) + b"\n" for row in rows)
    stat = SimpleNamespace(st_size=len(raw), st_mtime_ns=1)
    file = SimpleNamespace(is_file=lambda: rows is not None, open=lambda _m: Handle(raw), stat=lambda: stat)
    file.resolve = lambda strict: file
    fake_os = SimpleNamespace(fstat=lambda _n: stat, path=SimpleNamespace(samestat=lambda _a, _b: True))
    with (mock.patch.object(transcript, "transcript_full_path", lambda *_a: file), mock.patch.object(transcript, "assert_safe_read_path", lambda p: p),
          mock.patch.object(transcript, "os", fake_os)):
        return transcript.read_transcript_full(None, UUID)


def columns(rng, conversation, good=20, **over):
    """One row of the summaries: ordinary in most columns, `good` to one."""
    odd = lambda usual, *bad: usual if rng.randrange(good) else rng.choice(bad)
    at = NOW - rng.choice([10, 60, 119, 121, 500, 4000, 90000])
    flags = [(5, odd(1, 2, 4, 7)), (21, odd(0, 1)), (23, odd(0, 1)), (25, odd(0, 1)), (28, odd(1, 0, 2, 5)), (29, odd(0, 1, 3)), (30, odd(0, 1))]
    blob = b"".join(field(n, v) for n, v in flags if v or rng.randrange(2))
    if rng.randrange(2):
        blob += field(3, field(1, int(at) + rng.choice([-50, 0, 40])))
    kind = odd("blob", "blob", "null", "text")
    if rng.randrange(good * 3) == 0:
        blob = b"\xff"
    row = dict(conversation_id=conversation, parent_conversation_id=odd(None, "", UUID, "x", ""), nesting_depth=odd(0, None, 1, 2),
               status=odd("IDLE", "CASCADE_RUN_STATUS_IDLE", "RUNNING", "CASCADE_RUN_STATUS_BUSY", "x", None, ""), step_count=odd(40, 0, 1, None, 3),
               last_user_input_step_index=odd(30, -1, 0, 29, 36, None, "30"), not_fully_idle=odd(0, 1, None), killed=odd(0, 1, None),
               title=odd("Sample title", None, "", " a\nb ", "x" * 80), workspace_uris=odd(None, "file:///C:/Work/Sample%20Project", '["C:\\\\x\\\\y"]', "[]"),
               last_modified_time=odd(iso(at), None, "x", at, iso(at)[:-1], 5), source=odd(None, "CORTEX_TRAJECTORY_SOURCE_CLI", "x"),
               app_data_dir=odd("antigravity-cli", None, "antigravity"), raw_summary=blob, raw_summary_type=kind)
    row.update(over)
    return row


def plain(row):
    return {**{k: v for k, v in row.items() if k != "raw_summary"}, "raw_summary": row["raw_summary"].hex()}


def listing_cases():
    rng = random.Random(6601)
    cases = []
    ids = [UUID] * 12 + [UUID.upper(), "x", None, 5, ""]
    for i in range(1500):
        row = columns(rng, rng.choice(ids), good=rng.choice([4, 12]))
        if i % 40 == 0:
            row["nesting_depth"] = rng.choice(["2", "", "x", 1.5, 0.0])
        if i % 40 == 1:
            row["step_count"] = rng.choice(["3", 1.5, -1])
        steps = sorted(rng.sample(range(0, 40), rng.choice([0, 1, 2, 3])))
        lines = None if i % 25 == 0 else [dict(type=rng.choice(["USER_INPUT", "PLANNER_RESPONSE"]), step_index=n, status="DONE", content="x", source="USER_EXPLICIT") for n in steps]
        if lines and i % 3 == 0:
            row["last_user_input_step_index"] = max((r["step_index"] for r in lines if r["type"] == "USER_INPUT"), default=-1)
        if lines and i % 30 == 7:
            lines.append(None)
        parsed = read_transcript(lines)
        case = dict(row=plain(row), lines=lines, now=NOW, booted=NOW - rng.choice([5, 100, 1000, 100000]), there=rng.randrange(2) == 0, second=rng.randrange(4) > 0)
        for name, all_of in (("top", False), ("all", True)):
            try:
                found = listed([row], include_subagents=all_of, ownership=True)
            except (ValueError, TypeError):
                found = None
            case[name] = None if found is None else len(found)
        if found:
            entry = found[0]
            fake = SimpleNamespace(extra_home_excludes=(1,) if case["second"] else (), home=None)
            with (mock.patch.object(source.paths, "assert_safe_read_path", lambda p: p),
                  mock.patch.object(source.paths, "transcript_full_path", lambda *_a: SimpleNamespace(is_file=lambda: case["there"]))):
                elsewhere = Source._counted_elsewhere(fake, entry)
            case.update(entry={k: entry[k] for k in ("parent_conversation_id", "nesting_depth", "status", "step_count", "not_fully_idle", "killed", "cut_off")},
                        subagent=passed._is_subagent(entry), labels=Source._labels(entry), cli_labels=cli_sessions.CliSource._labels(entry),
                        modified=source._row_modified_epoch(entry), listed_at=passed._modified_epoch(entry), running=Source._conversation_is_running(entry, NOW, case["booted"]),
                        agrees=Source._projection_agrees(entry, parsed), elsewhere=elsewhere)
        if row["conversation_id"] == UUID:
            case["idle"] = is_idle([row])
        cases.append(case)
    assert not is_idle([]) and not is_idle([cases[0]["row"]] * 2)
    save("listing", cases)


def world(rng, conversation, good=20, errors_count=1):
    """One conversation as its files tell it: the summary's row, the transcript's lines and the database's error steps."""
    odd = lambda usual, *bad: usual if rng.randrange(good) else rng.choice(bad)
    began = NOW - rng.choice([100, 1000, 5000, 80000])
    users = sorted(rng.sample(range(0, 31), rng.choice([1, 1, 2])))
    lines = [dict(type="USER_INPUT", step_index=n, status="DONE", content=odd("Go on.", MARK), source="USER_EXPLICIT",
                  created_at=odd(iso(began + n), None, "x", 5.0, began + 2 * 86400)) for n in users]
    if rng.randrange(2):
        lines.append(dict(type="PLANNER_RESPONSE", step_index=31, status=rng.choice(["DONE", "RUNNING", "ERROR", None, "x"]), created_at=iso(began + 31),
                          model=rng.choice(["sample-gemini", "sample-claude", None])))
    if rng.randrange(good) == 0:
        lines.append(dict(type=rng.choice(["USER_INPUT", "PLANNER_RESPONSE", "x"]), step_index=36, status="DONE", created_at=iso(began + 50), content="x"))
    if rng.randrange(good * 2) == 0:
        lines.append(None)
    if rng.randrange(good * 2) == 0:
        lines = None
    steps = []
    for n in range(errors_count):
        sample = rng.choice(GOOD if rng.randrange(3) else SAMPLES)
        index = sample["step"] if n == 0 else rng.choice([5, 12, 33])
        stamp = lambda at: field(1, int(at)) + field(2, 500_000_000)
        meta = b"".join([*([field(1, stamp(began + 33))] if rng.randrange(6) else []),
                         *([field(8, stamp(odd(began + 40, began - 100, NOW + 299, NOW + 301)))] if rng.randrange(3) else [])])
        before = [u for u in users if u < index]
        steps.append(dict(payload=bytes(sample["data"]), status=sample["status"], metadata=meta, index=index,
                          user=odd(max(before, default=None), None, 3, index)))
    steps.sort(key=lambda s: -s["index"])
    steps = [s for i, s in enumerate(steps) if i == 0 or s["index"] != steps[i - 1]["index"]]
    latest = odd(max([s["index"] for s in steps], default=None), 36, None)
    row = columns(rng, conversation, good=good, last_user_input_step_index=odd(users[-1], -1, 36, 2))
    if users[-1] == 0:
        row["last_user_input_step_index"] = odd(-1, 0)
    return dict(row=row, lines=lines, steps=steps, latest=latest)


def error_step(step):
    return history._error_step(dict(idx=step["index"], status=step["status"], step_payload=step["payload"], metadata=step["metadata"], user_step_index=step["user"]))


def plain_world(w):
    return dict(row=plain(w["row"]), lines=w["lines"], latest=w["latest"],
                steps=[dict(s, payload=s["payload"].hex(), metadata=s["metadata"].hex()) for s in w["steps"]])


NEEDS = sorted(["terminal_permission", "terminal_policy", "terminal_invalid", "terminal_auth", "terminal_failure", "terminal_user", "unknown"])


# These claims were submitted before classification changed. Keep their input
# even when the new classifier produces no record to draw a pool from.
CLAIM_POOLS = {
    **dict.fromkeys([9, 105, 341, 785, 805, 905, 958, 1136, 1233, 1234, 1288, 1847, 1883, 1943], "gemini"),
    **dict.fromkeys([278, 361, 560, 752, 858, 887, 947, 1244, 1248, 1335, 1415, 1543, 1570, 1851, 1908, 1944, 1985, 1992], "claude_gpt"),
    **dict.fromkeys([419, 474, 598, 663, 709, 1079, 1147, 1290, 1741, 1827, 1848, 1872, 1968], "unknown"),
}


def judge_cases():
    rng = random.Random(6602)
    cases = []
    with mock.patch.object(passed.time, "time", lambda: NOW):
        for i in range(2000):
            w = world(rng, UUID, good=rng.choice([10, 60]))
            entry = (listed([w["row"]], include_subagents=True) or [None])[0] if rng.randrange(25) else None
            parsed, step, allow = read_transcript(w["lines"]), error_step(w["steps"][0]), rng.randrange(3) == 0
            record, why, meta = passed.evaluate_error_step(UUID, step, parsed, entry, errors.classify_error, latest_turn_step_index=w["latest"], allow_subagent=allow)
            needs, admissible = rng.sample(NEEDS, rng.choice([0, 3, 7])), rng.randrange(2) == 0
            told = Source._decorate_failure(UUID, step, parsed, None if record is None else dict(record), why, meta, is_default=True, needs_you=frozenset(needs), admissible=admissible)
            claim = dict(thread_id=UUID, marker=rng.choice([MARK] * 3 + ["[antigravity-auto-resume:d4d4d4d4d4d4d4d4]"]), home_key="h", interruption_id=rng.choice([KEY] * 9 + [OTHER]),
                         turn_id=passed.step_turn_id(UUID, rng.choice([35] * 15 + [34])), ordinal=rng.choice([35] * 15 + [34]),
                         blocked_pool=None if rng.randrange(6) == 0 else (record or {}).get("blocked_pool") if rng.randrange(9) else rng.choice(["gemini", "claude_gpt", "unknown"]))
            if i in CLAIM_POOLS:
                claim["blocked_pool"] = CLAIM_POOLS[i]
            fake = SimpleNamespace(_conversation_row=lambda _t: entry, read_conversation=lambda _t: parsed, _effective_classifier=lambda _c: None, _projection_agrees=Source._projection_agrees,
                                   _failure_record_for=lambda *_a: record)
            with mock.patch.object(source.domain_errors, "normalize", lambda f: f), mock.patch.object(source.domain_errors, "identify", lambda *_a: KEY):
                same = Source.failure_matches(fake, claim)
            cases.append(dict(world=plain_world(w), summary=entry is not None, allow=allow, now=NOW, record=record, why=why, meta=meta, needs=needs, admissible=admissible,
                              told=None if told is None else dict(user_turn_id=told.get("user_turn_id"), admissible=told.get("admissible", False)), claim=claim, same=same))
    save("passed_judge", cases)


def over_cases():
    rng = random.Random(6603)
    cases = []
    with mock.patch.object(passed.time, "time", lambda: NOW):
        for i in range(600):
            worlds = []
            for n in range(rng.randrange(6)):
                w = world(rng, UUID[:-1] + str(n), good=rng.choice([10, 60]), errors_count=rng.choice([0, 1, 1, 2, 3]))
                w["broken"] = rng.randrange(20) == 0
                worlds.append(w)
            by_id = {w["row"]["conversation_id"]: w for w in worlds}

            def steps_of(_home, conversation):
                w = by_id[conversation]
                if w["broken"]:
                    raise OSError
                return [error_step(s) for s in w["steps"]], w["latest"] if w["steps"] else None

            def fake():
                return SimpleNamespace(home=None, _passed_cache={}, _effective_classifier=lambda _c: errors.classify_error,
                                       conversations=lambda include_subagents: listed([w["row"] for w in worlds], include_subagents=include_subagents),
                                       read_conversation=lambda c: read_transcript(by_id[c]["lines"]))

            every, newest = rng.randrange(2) == 0, rng.choice([None, None, 0, 1, 3])
            since = NOW - rng.choice([500, 3000, 70000])
            before = since - rng.choice([0, 3000, 100000])
            turns = [passed.step_turn_id(c, n) for c in by_id for n in (35, 34, 31, 12)]
            known = sorted(rng.sample(turns, min(len(turns), rng.choice([0, 0, 1, 4]))))
            with (mock.patch.object(history, "read_error_steps_with_latest", steps_of), mock.patch.object(passed, "_conversation_stamp", lambda *_a: object())):
                over = passed.passed_over(fake(), since, before, every_status=every, known=frozenset(known), newest=newest)
                unknown = passed.unknown_errors(fake(), since)
            cases.append(dict(worlds=[dict(plain_world(w), broken=w["broken"]) for w in worlds], every=every, newest=newest, since=since, before=before, known=known, now=NOW,
                              over=over, unknown=unknown))
    save("passed_over", cases)


def desktop_cases():
    rng = random.Random(6604)
    cases = []
    zero = 116444736000000000
    ticks = lambda at: zero + int(at * 10_000_000)
    for _ in range(300):
        entries = None if rng.randrange(6) == 0 else [dict(created=rng.choice([ticks(NOW - 100), ticks(NOW - 900.5), None, 0, 5, zero, ticks(10), ticks(5e9)])) for _ in range(rng.randrange(4))]
        beat = rng.choice([None, NOW - 50.25])

        def reader():
            if entries is None:
                raise OSError
            return entries
        fake = SimpleNamespace(product_home=None, _desktop_processes=reader)
        with mock.patch.object(source.relay, "relay_status", lambda **_k: ("off", None) if beat is None else ("on", (1, beat))):
            running, started = Source._desktop_state(fake)
        cases.append(dict(processes=None if entries is None else [e["created"] for e in entries], beat=beat, running=running, started=started))
    stalls = []
    for _ in range(1000):
        odd = lambda usual, *bad: usual if rng.randrange(14) else rng.choice(bad)
        began = NOW - rng.choice([700, 2000, 9000])
        row = columns(rng, UUID, good=25, last_modified_time=rng.choice([iso(began + 10), iso(NOW - 100), None]), raw_summary=field(28, 0) + field(29, odd(0, 1)))
        step = None if rng.randrange(25) == 0 else dict(idx=odd(12, None), step_type=15, status=rng.choice([2, 8, 9, odd(2, 3, 1, None, 7)]), user_step_index=odd(10, None),
                                                        created_at=odd(began, None), started_at=odd(None, began + 5), completed_at=odd(None, began + 9))
        facts = dict(running=odd(True, False, None), started=odd(NOW - rng.choice([10000, 5000, 1000]), None, NOW - 30), since=odd(NOW - 100000, NOW - 1000, -1), quiet=odd(600, 60, 3000, 0, -1), now=NOW)
        fake = SimpleNamespace(home=None, _desktop_state=lambda: (facts["running"], facts["started"]), conversations=lambda include_subagents: listed([row], include_subagents=include_subagents))
        with mock.patch.object(history, "read_latest_step", lambda *_a: step):
            try:
                found = Source.stalled_turns(fake, facts["since"], facts["quiet"], NOW)
            except domain_errors.SourceError:
                found = None
        stalls.append(dict(row=plain(row), step=step, facts=facts, found=found))
    save("listing_desktop", dict(desktop=cases, stalled=stalls))


@mock.patch.object(history, "_is_file", lambda _: True)
def run():
    listing_cases()
    judge_cases()
    over_cases()
    desktop_cases()
