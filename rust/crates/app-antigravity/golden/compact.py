"""Share field lists and repeated strings without dropping any rows."""
import json
from pathlib import Path
from collections import Counter


def compact(rows):
    counts = Counter()

    def collect(value):
        if isinstance(value, dict):
            for item in value.values():
                collect(item)
        elif isinstance(value, list):
            for item in value:
                collect(item)
        elif isinstance(value, str) and len(value) > 5:
            counts[value] += 1

    collect(rows)
    strings = {s: n for n, s in enumerate(s for s in counts if counts[s] > 1)}
    shapes = {}

    def encode(value):
        if isinstance(value, dict):
            shape = shapes.setdefault(tuple(value), len(shapes))
            return {shape: [encode(item) for item in value.values()]}
        if isinstance(value, list):
            if len(value) >= 8 and all(type(v) is int and 0 <= v <= 255 for v in value):
                return {"bytes": bytes(value).hex()}
            return [encode(item) for item in value]
        if isinstance(value, str) and value in strings:
            return {"s": strings[value]}
        return value

    data = encode(rows)
    return dict(shapes=list(shapes), strings=list(strings), data=data)


OUT = Path(__file__).resolve().parents[1] / "tests" / "golden"


def save(name, cases):
    # errors.json also feeds app-contract and the next group of Python draws.
    plain = json.dumps(cases, separators=(",", ":"), ensure_ascii=False)
    if name != "errors" and len(plain) > 300000:
        plain = json.dumps(compact(json.loads(plain)), separators=(",", ":"), ensure_ascii=False)
    OUT.mkdir(exist_ok=True)
    (OUT / (name + ".json")).write_bytes((plain + "\r\n").encode())
    print(name, len(cases))
