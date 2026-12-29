"""Record what Python 0.1.3 reads from transcripts with edited and retried messages.

Pass the unpacked 0.1.3 tree as the only argument. Run with python -B. Everything here is synthetic."""
import json
from pathlib import Path
import random
import sys
import tempfile

root = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(root / "src"))

from antigravity_auto_resume.antigravity import paths, transcript
from compact import save

THREAD = "00000000-0000-4000-8000-000000000001"
MARKS = ["[antigravity-auto-resume:%016x]" % n for n in range(4)]
MODELS = ["gemini-x", "claude-b", "gpt-c", " ", None]


def user(rng, at, second):
    text = rng.choice(["go on", "go on " + rng.choice(MARKS), rng.choice(MARKS) + " and " + rng.choice(MARKS)])
    if rng.randrange(2):
        text = "<USER_REQUEST>\n%s\n</USER_REQUEST>%s" % (text, rng.choice(["", " " + rng.choice(MARKS)]))
    row = dict(type="USER_INPUT", step_index=at, status="DONE", source="USER_EXPLICIT", content=text,
               created_at="2026-12-08T00:%02d:%02dZ" % divmod(second, 60))
    if rng.randrange(25) == 0:
        row["source"] = rng.choice(["SYSTEM", None])
    if rng.randrange(25) == 0:
        row["truncated_fields"] = ["content"]
    return row


def lines(rng):
    rows, at, users = [], 0, []
    for second in range(rng.randrange(1, 14)):
        draw = rng.randrange(10)
        if users and draw < 3:
            # An edit or a retry: mostly at a message that still counts, now and then anywhere.
            at = rng.choice(users) if rng.randrange(12) else rng.randrange(at + 1)
            users = [step for step in users if step < at]
            row = user(rng, at, second)
            users.append(at)
        elif not rows or draw < 6:
            row = user(rng, at, second)
            users.append(at)
        elif draw < 9:
            row = dict(type="PLANNER_RESPONSE", step_index=at, status=rng.choice(["DONE", "RUNNING"]),
                       output_tokens=rng.randrange(50), created_at="2026-12-08T00:%02d:%02dZ" % divmod(second, 60))
        else:
            row = dict(type="ERROR_MESSAGE", step_index=at, status="ERROR", error="sample",
                       created_at="2026-12-08T00:%02d:%02dZ" % divmod(second, 60))
        model = rng.choice(MODELS)
        if model is not None:
            row["model"] = model
        if rng.randrange(3) == 0:
            row["input_tokens"] = rng.randrange(200)
        rows.append(row)
        at += rng.choice([1, 1, 1, 2])
        if rng.randrange(60) == 0:
            rows.append(None)
    return rows


def answer(home, rows):
    file = paths.transcript_full_path(home, THREAD)
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_bytes(b"".join((b"{" if row is None else json.dumps(row).encode()) + b"\n" for row in rows))
    parsed = transcript.read_transcript_full(home, THREAD)
    short = lambda items, *names: [[item[name] for name in names] for item in items]
    return dict(
        rows=rows, complete=parsed["complete"], rewound=parsed["rewound"], markers=parsed["markers"],
        users=short(parsed["user_inputs"], "step_index", "created_at_epoch", "markers"),
        turns=short(parsed["turns"], "type", "step_index", "created_at_epoch", "markers"),
        errors=short(parsed["errors"], "step_index", "model"), last=parsed["last_step_index"],
        tokens=parsed["token_total"], model=parsed["conversation_model"], pool=parsed["conversation_pool"])


with tempfile.TemporaryDirectory() as folder:
    draws = random.Random(20261230)
    save("rewind", [answer(Path(folder), lines(draws)) for _ in range(900)])
