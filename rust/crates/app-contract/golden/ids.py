"""Every product's own id rules over the same synthetic texts. Run with python -B and the four products' `src` on PYTHONPATH."""
import json
import random
from pathlib import Path

from antigravity_auto_resume.antigravity import relay as antigravity_relay
from antigravity_auto_resume.domain import ids as antigravity
from claude_auto_resume.claude import relay as claude_relay, values as claude_values
from claude_auto_resume.domain import ids as claude
from codex_auto_resume.domain import ids as codex, states
from grok_auto_resume.domain import ids as grok

PRODUCTS = {"codex": codex, "grok": grok, "antigravity": antigravity, "claude": claude}
OUT = Path(__file__).resolve().parents[1] / "tests" / "golden"
RNG = random.Random(20261223)
UUID = "0a1b2c3d-0001-4000-8000-00000000000%x"


def seeds():
    found = ["", " ", ".", "..", "-", "_", "a", "A", "0", "a b", "a\n", "\n", "main", "main-Ab1", "account-2", "local_" + UUID % 1,
             "한글", "É" * 16, "a" * 64, "a" * 65, "f" * 63, "g" * 64, "F" * 64, "0" * 16, "0" * 32, "0" * 33, "a" * 80, "a" * 81,
             "claim-0001", "-claim-0001", "Claim-0001", "short", "a" * 7, "a" * 8, "a.b", ".ab", "_ab", "a_b",
             UUID % 1, (UUID % 1).upper(), "{" + UUID % 1 + "}", "urn:uuid:" + UUID % 1, (UUID % 1).replace("-", ""),
             UUID % 1 + "\n", " " + UUID % 1, UUID % 1 + "0", (UUID % 1)[:-1]]
    for ids in PRODUCTS.values():
        for body in ("0" * 16, "ab" * 32, "0" * 15, "0" * 17, "A" * 16, "", "0" * 63):
            found.append(ids.MARKER_PREFIX + body + "]")
        found += [ids.MARKER_PREFIX + "0" * 16, ids.MARKER_PREFIX + "0" * 16 + "] ", "x" + ids.MARKER_PREFIX + "0" * 16 + "]"]
    return found


def changed(text):
    letters = "0123456789abcdefABCDEFgz-_.:[] \n한"
    text = list(text)
    for _ in range(RNG.randint(0, 2)):
        at = RNG.randint(0, len(text))
        kind = RNG.randrange(3)
        if kind == 0:
            text.insert(at, RNG.choice(letters))
        elif kind == 1 and text:
            del text[min(at, len(text) - 1)]
        elif text:
            text[min(at, len(text) - 1)] = RNG.choice(letters)
    return "".join(text)


def texts():
    found = seeds()
    first = list(found)
    for number in range(900):
        found.append(changed(RNG.choice(first)))
    for number in range(100):
        found.append("".join(RNG.choice("0123456789abcdef") for _ in range(RNG.choice((16, 32, 36, 64)))))
    digits = lambda size: "".join(RNG.choice("0123456789abcdef") for _ in range(size))
    for number in range(300):
        text = "-".join(digits(size) for size in (8, 4, 4, 4, 12))
        if number % 2:
            text = RNG.choice(list(PRODUCTS.values())).MARKER_PREFIX + digits(RNG.choice((16, 64))) + "]"
        found.append(text)
        if number % 3 == 0:
            found.append(changed(text))
    return list(dict.fromkeys(found))


def case(text):
    row = {"text": text}
    for name, ids in PRODUCTS.items():
        row[name] = {"uuid": ids.is_uuid(text), "digest": ids.is_digest(text), "marker": ids.is_marker(text),
                     "client": ids.is_client_id(text)}
    row["request"] = antigravity_relay.REQUEST_ID.fullmatch(text) is not None
    row["claim"] = claude_relay.CLAIM_ID.match(text) is not None
    row["name"] = claude_values.safe_name(text)
    return row


def times():
    values = [0, -0.0, -1, -1e-300, 0.1, 1.5, 946684800, 4102444800, 4102444801, 253402300799, 253402300799.5, 253402300800, 1e308,
              float("inf"), float("-inf"), float("nan")]
    values += [RNG.uniform(-1e9, 3e11) for _ in range(200)]
    return [{"seconds": repr(value), "epoch": states.epoch(value, *states.EPOCH_STORE)} for value in values]


if __name__ == "__main__":
    OUT.mkdir(exist_ok=True)
    rows = [case(text) for text in texts()]
    body = {"prefixes": {name: ids.MARKER_PREFIX for name, ids in PRODUCTS.items()}, "ids": rows, "times": times()}
    (OUT / "ids.json").write_text(json.dumps(body, ensure_ascii=True) + "\n", encoding="utf-8")
    yes = {key: sum(row[key] if key in ("request", "claim", "name") else row["codex"][key] for row in rows)
           for key in ("uuid", "digest", "marker", "client", "request", "claim", "name")}
    print(len(rows), yes)
