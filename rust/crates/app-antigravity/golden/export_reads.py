"""Record what Python makes of errors, usage and stops that the other generators never draw.

Pass the published tree as the only argument. Run with python -B. Everything here is synthetic. The databases are made
in a temporary folder, and no program is started."""
import json
from pathlib import Path
import random
import sqlite3
import sys
import tempfile
from unittest import mock

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(root / "src"), str(root / "advanced/src")]

from antigravity_auto_resume.antigravity import errors, history, passed, paths, quota, usage
from compact import save
from export import field
from export2_listing import NOW, error_step, iso, listed, plain, read_transcript

INFO = "type.googleapis.com/google.rpc.ErrorInfo"
RESET = "2026-01-01T01:02:03Z"
UUID = "12345678-1234-4234-8234-123456789abc"


def payload(details, code=429, text=True, step=35):
    """An error step's payload with its details as JSON, or as messages."""
    err = field(1, "sample") + field(6, "sample-%d" % step) + field(2, "RESOURCE_EXHAUSTED") + field(7, code)
    if text:
        err += field(10, json.dumps(details, ensure_ascii=False))
    for item in () if text else details:
        body = field(1, item["reason"]) + field(2, "sample.example")
        for key, value in item["metadata"].items():
            body += field(3, field(1, key) + field(2, value))
        err += field(10, field(1, item["@type"]) + field(2, body))
    return field(4, 3) + field(24, field(3, err))


def info(reason="QUOTA_EXHAUSTED", **metadata):
    return {"@type": INFO, "reason": reason, "metadata": metadata}


def error_cases():
    cases = []

    def case(raw):
        entry = dict(step_payload=raw, step_index=35, step_status=3, summary_cut_off=False, summary_refusal=None)
        cases.append(dict(data=list(raw), step=35, status=3, cut=False, refusal=None, model="sample-gemini",
                          expected=errors.classify_error(entry, conversation_model="sample-gemini", blocked_model=True),
                          shape=errors.error_shape(entry, admission=True)))

    limit = dict(model="sample-claude", quotaResetTimeStamp=RESET)
    for reason in ("BILLING_ACCOUNT_SPEND_LIMIT_EXCEEDED", "PROJECT_SPEND_CAP_EXCEEDED", "USER_SPEND_CAP_EXCEEDED",
                   "TOS_VIOLATION_CONTACT_SUPPORT", "WORKSPACE_TOS_VIOLATION_CONTACT_SUPPORT"):
        for code in (8, 7, 16, 14, 403, 429, 503):
            for text in (True, False):
                case(payload([info(reason, **limit)], code, text))
    for link in ("validation_url", "appeal_url"):
        for value in ("sample", ""):
            for reason in ("QUOTA_EXHAUSTED", "RATE_LIMIT_EXCEEDED", "MODEL_CAPACITY_EXHAUSTED", "SAMPLE_NEW_REASON"):
                case(payload([info(reason, **limit, **{link: value})]))
    delays = ["1h2m3.5s", "0s", "3600s", "59m59.999999999s", "167h59m59s", "168h0m0s", "1.5h", "90m", "500ms", "250us",
              "250\u00b5s", "250\u03bcs", "12ns", "1h 2m", "-1h", "+1h", "1h1h", "1m1h", "1d", "h", "", " 1s", "1s ", "1",
              ".5s", "1.s", "1e3s", "\u0661s", "9" * 40 + "h", "1h2m3.5s" + "0" * 200]
    for delay in delays:
        for text in (True, False):
            case(payload([info(**limit, quotaResetDelay=delay)], text=text))
    case(payload([info(**limit)]))                                                   # no delay at all
    for value in (None, 5, True, ["1h"], {"seconds": 5}):
        case(payload([info(**limit, quotaResetDelay=value)]))
    stamps = ["2026-01-01T01:02:03+09:00", "2026-01-01T01:02:03-05:30", "2026-01-01T01:02:03.123456789+05:45",
              "2026-01-01T01:02:03.1234567Z", "2026-01-01T01:02:03-00:00", "2026-01-01T01:02:03+23:59",
              "2026-01-01T01:02:03+24:00", "2026-01-01T01:02:03+0900", "2026-01-01T01:02:03+09", "2026-01-01 01:02:03Z",
              "2026-01-01T01:02:03", "2026-01-01T24:00:00Z", "2026-01-01T01:02:60Z", "2026-01-01T01:02Z",
              "2026-02-29T01:02:03Z", "0001-01-01T00:00:00+09:00", "9999-12-31T23:59:59-09:00", "1999-12-31T23:59:59Z",
              "2100-01-01T00:00:00Z", "2100-01-01T00:00:01Z", " 2026-01-01T01:02:03Z", "2026-01-01T01:02:03,5Z",
              "2026-01-01t01:02:03z", "2026-01-01T01:02:03.1234567890Z", "\u0662026-01-01T01:02:03Z"]
    for stamp in stamps:
        for delay in ({}, dict(quotaResetDelay="1h")):
            case(payload([info(model="sample-claude", quotaResetTimeStamp=stamp, **delay)]))
    for value in (None, 1767229323, 1767229323.5, True):
        case(payload([info(model="sample-claude", quotaResetTimeStamp=value)]))
    # Two of them, a key given twice, and what lies deeper than anyone looks.
    first, other = info(**limit), info(model="sample-gemini", quotaResetTimeStamp="2026-01-01T02:02:03Z")
    for text in (True, False):
        case(payload([first, first], text=text))
        case(payload([first, other], text=text))
        case(payload([first, info("RATE_LIMIT_EXCEEDED", model="sample-claude")], text=text))
        case(payload([info("RATE_LIMIT_EXCEEDED", model="sample-claude"), first], text=text))
    twice = json.dumps(first).replace('"reason": "QUOTA_EXHAUSTED"', '"reason": "OTHER", "reason": "QUOTA_EXHAUSTED"')
    raw = payload([])
    for body in ("[" + twice + "]", twice, "[" + "[" * 2 + json.dumps(first) + "]" * 2 + "]",
                 "[" + "[" * 6 + json.dumps(first) + "]" * 6 + "]", json.dumps({"details": [first]}),
                 json.dumps({"error": {"details": [first]}}), json.dumps({"a": {"b": {"error": {"details": [first]}}}})):
        err = field(1, "sample") + field(6, "sample-35") + field(2, "RESOURCE_EXHAUSTED") + field(7, 429) + field(10, body)
        case(field(4, 3) + field(24, field(3, err)))
    case(raw)
    return cases


def bucket(id="gemini-5h", **over):
    return {**dict(id=id, window=str(id).partition("-")[2], remaining_fraction=0.5, reset_time="2026-01-01T04:00:00Z"), **over}


def usage_cases():
    cases = []

    def case(raw, pad=0):
        """`pad` spaces are kept as a number: they are what makes an output too long."""
        cases.append(dict(data=raw.hex(), pad=pad, reading=quota.parse_usage(raw + b" " * pad)))

    whole = [bucket(), bucket("gemini-weekly"), bucket("3p-5h"), bucket("3p-weekly")]
    say = lambda groups, **top: json.dumps({**dict(command=dict(data=dict(groups=groups))), **top},
                                           ensure_ascii=False).encode()
    good = say([dict(name="sample", buckets=whole)])
    for total in (quota.MAX_OUTPUT - 1, quota.MAX_OUTPUT, quota.MAX_OUTPUT + 1):
        case(good, total - len(good))
    for raw in (good.replace(b"sample", b"sam\xffple"), good.replace(b"sample", b"\xed\xa0\x80"), b"\xef\xbb\xbf" + good,
                good.decode().encode("utf-16"), good.replace(b"sample", "\ud55c".encode()), b"", b"null", b"[]", b"{}",
                good + b"x", good[:-1]):
        case(raw)
    for status in ("SUCCESS", "ERROR", "success", None, 0):
        case(say([dict(buckets=whole)], status=status))
    for group in ({}, dict(name="Gemini"), dict(buckets=None), dict(buckets={}), dict(buckets="x"), dict(buckets=[]), None,
                  [], "x"):
        case(say([group]))
        case(say([dict(buckets=whole), group]))
        case(say([group, dict(buckets=whole)]))
    for groups in (None, {}, "x", []):
        case(say(groups))
    for stamp in ("2026-01-01T04:00:00+09:00", "2026-01-01T04:00:00-05:30", "2026-01-01T04:00:00.123456789+05:45",
                  "2026-01-01T04:00:00+23:59", "2026-01-01T04:00:00+24:00", "2026-01-01T04:00:00+0900",
                  "2026-01-01T04:00:00", "2026-01-01T24:00:00Z", "2026-02-29T04:00:00Z", "0001-01-01T00:00:00+09:00", "",
                  5, True):
        for left in (0, 0.5):
            case(say([dict(buckets=[bucket(reset_time=stamp, remaining_fraction=left), bucket("gemini-weekly")])]))
    for name, id in (("Claude and GPT models", "new-5h"), ("CLAUDE", "new-5h"), ("Sample", "new-5h"), (None, "new-5h"),
                     (5, "new-5h"), ("Gemini", "3p-5h"), ("Claude", "gemini-5h"), ("Gemini", "GEMINI-5h")):
        case(say([dict(name=name, buckets=[bucket(id)])]))
    # A bucket of neither quota binds nothing, whatever it holds.
    case(say([dict(buckets=[*whole, dict(id="new", remaining_fraction="x", disabled="x")])]))
    for over in (dict(id=5), dict(id=None), dict(disabled=1), dict(disabled=None), dict(disabled=True, remaining_fraction="x"),
                 dict(disabled=True, reset_time="x"), dict(window=5), dict(remaining_fraction="0.5"),
                 dict(remaining_fraction=None, remaining_amount=5)):
        case(say([dict(buckets=[*whole[1:], bucket(**over)])]))
    return cases


def summary(row):
    with mock.patch.object(history, "_is_file", lambda _path: True):
        return listed([row])[0]


def retry_cases():
    """A stop on the first message, sent again or edited: no row names a model unless an answer was replaced."""
    cases = []
    began = NOW - 5000
    stamp = lambda at: field(1, int(at)) + field(2, 500_000_000)
    say = lambda at, step=0: dict(type="USER_INPUT", step_index=step, status="DONE", content="Go on.",
                                  source="USER_EXPLICIT", created_at=iso(at))
    answer = lambda at, model: dict(type="PLANNER_RESPONSE", step_index=1, status="DONE", created_at=iso(at), model=model)
    histories = {
        "first": [say(began)],
        "sent again": [say(began), say(began + 100)],
        "three times": [say(began), say(began + 100), say(began + 200)],
        "answered before": [say(began), answer(began + 5, "gemini-sample"), say(began + 100)],
        "answered by the other": [say(began), answer(began + 5, "claude-sample"), say(began + 100)],
        "second message": [say(began), answer(began + 5, "gemini-sample"), say(began + 100, 2)],
    }
    models = ["claude-sample", "gemini-sample", "gpt-sample", "gemini-pro-orchestrator", "sample", "", None, " claude-sample "]
    with mock.patch.object(passed.time, "time", lambda: NOW):
        for name, lines in histories.items():
            user = lines[-1]["step_index"]
            for model in models:
                for stopped in (began + 300, began + 50):               # after the last message, or before it
                    index = user + 1
                    metadata = dict(quotaResetTimeStamp=iso(stopped + 3600), quotaResetDelay="1h")
                    if model is not None:
                        metadata["model"] = model
                    step = dict(payload=payload([info(**metadata)], step=index), status=3, index=index, user=user,
                                metadata=field(1, stamp(stopped)))
                    row = dict(conversation_id=UUID, parent_conversation_id="", nesting_depth=0,
                               status="CASCADE_RUN_STATUS_IDLE", step_count=index + 1,
                               last_user_input_step_index=user or -1, not_fully_idle=0, killed=0, title="Sample",
                               workspace_uris=None, last_modified_time=iso(stopped), source=None, app_data_dir=None,
                               raw_summary=field(5, 1) + field(28, 1), raw_summary_type="blob")
                    record, why, _meta = passed.evaluate_error_step(
                        UUID, error_step(step), read_transcript(lines), summary(row), errors.classify_error,
                        latest_turn_step_index=index)
                    cases.append(dict(name=name, lines=lines, row=plain(row), now=NOW, record=record, why=why,
                                      step=dict(step, payload=step["payload"].hex(), metadata=step["metadata"].hex())))
    return cases


SUMMARIES = """CREATE TABLE conversation_summaries (conversation_id TEXT PRIMARY KEY, title TEXT,
    parent_conversation_id TEXT, nesting_depth INTEGER, status TEXT, step_count INTEGER, last_user_input_step_index INTEGER,
    not_fully_idle INTEGER, killed INTEGER, workspace_uris TEXT, last_modified_time TEXT, source TEXT, raw_summary BLOB)"""
STEPS = "CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER, step_payload, metadata BLOB)"
ODD = {"null": "NULL", "text": "'words'", "long": "zeroblob(1048577)"}


def stop_cases():
    """The newest stop of each quota over real databases, and what it makes of the quota beside a live reading."""
    rng = random.Random(1230)
    cases = []
    good = [bucket(), bucket("gemini-weekly"), bucket("3p-5h", remaining_fraction=0), bucket("3p-weekly")]
    live = quota.parse_usage(json.dumps(dict(command=dict(data=dict(groups=[dict(buckets=good)])))).encode())
    for number in range(140):
        odd = number >= 60                                       # the first sixty are what every healthy PC has
        talks = []
        for n in range(rng.randrange(1, 4)):
            at, rows = NOW - 90000, []
            for idx in range(rng.randrange(1, 6)):
                at += rng.choice([60, 4000, 20000])
                kind = rng.choice([14, 15, 17, 17, 17])
                words, meta = None, field(1, field(1, int(at)))
                if kind == 17:
                    model = rng.choice(["gemini-sample", "claude-sample", "claude-sample", None])
                    more = {} if model is None else dict(model=model)
                    if rng.randrange(4):
                        more["quotaResetDelay"] = "5h"
                    reason = rng.choice(["QUOTA_EXHAUSTED"] * 3 + ["MODEL_CAPACITY_EXHAUSTED"])
                    words = payload([info(reason, quotaResetTimeStamp=iso(at + 18000), **more)],
                                    429 if reason == "QUOTA_EXHAUSTED" else 503, step=idx).hex()
                    if odd and rng.randrange(3) == 0:
                        words = rng.choice(list(ODD))
                if odd and rng.randrange(8) == 0:
                    meta = None
                rows.append([idx, kind, words, None if meta is None else meta.hex()])
            talks.append(dict(rows=rows, broken=odd and rng.randrange(12) == 0, missing=rng.randrange(8) == 0))
        now = NOW - rng.choice([0, 0, 40000, 70000])
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder) / "antigravity"
            (home / "conversations").mkdir(parents=True)
            db = sqlite3.connect(home / "conversation_summaries.db")
            db.execute(SUMMARIES)
            for n, talk in enumerate(talks):
                thread = "0a1b2c3d-0001-4000-8000-%012x" % (n + 1)
                db.execute("INSERT INTO conversation_summaries (conversation_id, parent_conversation_id, nesting_depth, status,"
                           " step_count, not_fully_idle, killed) VALUES (?, '', 0, 'IDLE', 1, 0, 0)", (thread,))
                file = paths.conversation_db(home, thread)
                if talk["missing"]:
                    continue
                if talk["broken"]:
                    file.write_bytes(b"\x07" * 5000)
                    continue
                steps = sqlite3.connect(file)
                steps.execute(STEPS)
                for idx, kind, words, meta in talk["rows"]:
                    said = ODD.get(words, "NULL" if words is None else "x'%s'" % words)
                    steps.execute("INSERT INTO steps VALUES (?, ?, 3, %s, %s)" % (said, "NULL" if meta is None else "x'%s'" % meta),
                                  (idx, kind))
                steps.commit()
                steps.close()
            db.commit()
            db.close()
            alone, beside = (usage.probe_usage(home, now=now, live=read) for read in (None, lambda: live))
        cases.append(dict(talks=talks, now=now, alone=alone["pools"], beside=beside["pools"], stopped=alone["stopped_at"]))
    return dict(live=json.dumps(dict(command=dict(data=dict(groups=[dict(buckets=good)])))), worlds=cases)


if __name__ == "__main__":
    save("reads", dict(errors=error_cases(), usage=usage_cases(), retries=retry_cases()))
    save("stops", stop_cases())
