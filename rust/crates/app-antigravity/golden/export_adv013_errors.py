"""Record synthetic answers. Pass the unpacked adv013 tree as the only argument."""
import json
from pathlib import Path
import sys

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(root / "src"), str(root / "advanced/src")]
out = Path(__file__).resolve().parents[1] / "tests/golden"

from antigravity_auto_resume import failures as f
from antigravity_auto_resume.antigravity import errors as e, source
from unittest.mock import patch

tags = sorted(set(f.CODES) | {e._unknown_tag(None, r) for r in
              e._MONEY_REASONS | e._PERMISSION_REASONS | e._INVALID_REASONS | e._FAILURE_REASONS |
              e._CAPACITY_REASONS | {"QUOTA_EXHAUSTED", "RATE_LIMIT_EXCEEDED"}} |
              {f"GRPC{n}" for n in range(18)} | {f"HTTP{n}" for n in range(399, 601)} |
              {"GRPC01", "HTTP13", "Code7", "grpc1", "HTTP", "???", "NewReason"})


def var(n):
    return bytes([n]) if n < 128 else bytes([128 + n % 128]) + var(n >> 7)


def field(k, data):
    return var(k * 8 + 2) + var(len(data)) + data


def payload(n, reason="NEW_REASON", delay=None):
    details = [{"reason": reason}]
    if delay is not None:
        details.append({"@type": "google.rpc.RetryInfo", "retryDelay": delay})
    return field(24, field(3, var(56) + var(n) + field(10, json.dumps(details).encode())))


answers = sorted(f.TAKE_UP) + ["other"]
turn = "00000000-0000-4000-8000-000000000001"
cases = []
src = source.AntigravitySource(root)


def case(raw, category="unknown", **changes):
    step = dict(step_payload=raw, step_index=3)
    shape = e.error_shape(step, admission=True)
    facts = dict(shape, turn_id=turn, ordinal=0, category=category,
                 blocked_pool="gemini", conversation_pool="gemini")
    facts.update(changes)
    with patch.object(source.history, "read_error_steps_with_latest", return_value=([step], 3)):
        capacity = [src.at_capacity(turn, n) for n in (2, 3, 4)]
    cases.append([raw.hex(), shape, category, changes, [f.admits(facts, a) for a in answers], capacity])


for n in [*range(18), 99, 100, 399, 400, 401, 403, 499, 500, 599, 600]:
    case(payload(n))
    case(payload(n, None), "terminal_auth")
for word in (*f.DECISION_FRAGMENTS, *f.CODES):
    case(payload(2, "New" + word.upper() + "Code" if word not in f.CODES else word))
for delay in ("0s", "0.000000001s", "1s", "1.01s", "86399.9s", "86400s", "86400.1s", "bad"):
    case(payload(2, delay=delay))
for key, value in (("ordinal", -1), ("ordinal", True), ("turn_id", "bad"),
                   ("conversation_pool", "unknown"), ("conversation_pool", "claude_gpt")):
    case(payload(2), **{key: value})
for reason in (*sorted(e._CAPACITY_REASONS), "OTHER"):
    for retry in (None, 0, 1, 86400, 86401):
        case(payload(14, reason), "server_5xx", retry_after=retry)
    case(payload(14, reason), "server_5xx", blocked_pool="claude_gpt")
    case(payload(14, reason), "unknown")
case(b"")
case(b"\xff")
case(payload(2, "invalid!"))
case(payload(2), "terminal_failure")
case(payload(2), "terminal_invalid")
(out / "adv013_errors.json").write_text(json.dumps([turn, answers, [[t, e.known_tag(t)] for t in tags], cases],
                                                   separators=(",", ":")) + "\n", encoding="utf8", newline="\r\n")
