"""Run with python -B and the reference on PYTHONPATH. All files are synthetic."""
import json
import random
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from antigravity_auto_resume.compat import desktopdata as d, reported as r
from antigravity_auto_resume.engine.impossible import usage_reason

HERE = Path(__file__).resolve()
SCRATCH = HERE.parents[3] / "target" / "scratch"
OUTPUT = HERE.parents[1] / "tests" / "golden" / "compat.json"
BASE = dict(format=d.DESKTOP_DATA_FORMAT, sequence=7, published="2000-02-29", default="UNKNOWN",
            versions={"9.8.7": "FAILED_HERE", "1.2.3": "CHECKED"})
ENTRY = dict(version="1.2.3", reports=3, worked=2, failed=1, both=1, neither=1)
REPORTS = dict(format=r.FORMAT, versions=[ENTRY])


def compact(value):
    return json.dumps(value, separators=(",", ":"), allow_nan=False)


def paths(folder):
    return SimpleNamespace(desktop_compat_file=folder / "cache.json", ensure=lambda: None)


def exchange(folder):
    # Read Rust's file, then have Python write the same data for Rust to read.
    source = folder / "rust.json"
    assert d.read_desktop_data(source) == d.parse_desktop_data(compact(BASE).encode())
    result = d.import_desktop_data(paths(folder), source, bundled_path=folder / "missing")
    assert result == dict(imported=True, sequence=7, reason=None)


def documents(counts):
    base = REPORTS if counts else BASE
    limit = r.MAX_BYTES if counts else d.DESKTOP_DATA_MAX_BYTES
    parse = r.parse if counts else d.parse_desktop_data
    cases = []

    def add(spec, raw=None):
        try:
            value = parse(spec.encode() if raw is None else raw)
            answer = len(value) if counts else [value["sequence"], value["published"], value["default"],
                                                 len(value["versions"]), d.verdict_for("1.2.3", value)]
        except d.DataRefused as exc:
            answer = exc.code
        cases.append([spec, answer])

    for text in ("", "true", "[]", "null", "1", "{}", "NaN", "-Infinity", "Infinity", "1e999", "-1e999",
                 "1.7976931348623157e308", "1.7976931348623159e308", "1e-999", "1e", "00", "1.", "+1",
                 "\ufeff{}", '{"a":1,"a":2}', r'{"a":0,"\u0061":3}', '{"a":1,"a":2,"z":NaN}',
                 '{"a":1,"a":2,}', '[{"a":1,"a":2},NaN]', r'{"\ud800":0,"\ud801":1}',
                 r'{"\ud800":0,"\ud800":1}', '{"$serde_json::private::Number":"1"}', r'"\udfff"',
                 r'{"\ud83d\ude01":0,"😁":1}', '{"format":0,"versions":false}', '{"x":Infinityx}'):
        add(text)
    for n in (4300, 4301):
        add(["digits", n], b"7"*n)
    for n in (127, 128, 1000, 2991, 2992, 2993, 2994, 2995, 2996, 2997, 2998, 2999, 5000):
        for inner in ("1", "1.0", "NaN", "{}", "x", "1e999", '{"a":1,"a":2}', "1e"):
            add(["depth", n, inner], b"["*n + inner.encode() + b"]"*n)
        add(["objects", n], b'{"k":'*n + b"1" + b"}"*n)
    seed = compact(base).encode()
    for n in (limit-1, limit, limit+1):
        add(["size", n], seed.ljust(n))
    for n in (499, 500, 501):
        entries = ([dict(ENTRY, version=f"0.0.{i}") for i in range(n)] if counts else
                   {f"0.0.{i}": "VERIFIED" for i in range(n)})
        add(["entries", n], compact(dict(base, versions=entries)).encode())
    for name in base:
        add(compact({k: v for k, v in base.items() if k != name}))
    for name in ("extra", "format", "versions"):
        for val in (None, [], {}, 7, True, "x"):
            add(compact(dict(base, **{name: val})))
    for key in ("", "1.2.3", "0.0.0", "1.2", "1.2.3.0", "1.2.3.4", "01.2.3", "1.2.3.04", "1.2.3.4.5",
                "99999.65536.0.99999", "100000.0.0", "1.2.3\n", "１.2.3", "\udfff"):
        versions = [dict(ENTRY, version=key)] if counts else {key: "UNKNOWN"}
        add(compact(dict(base, versions=versions)))
    if counts:
        for comment in (None, [1], {}, "x", [""]*40, [""]*41, ["\ud800"], ["😁"*200], ["é"*201]):
            add(compact(dict(base, _comment=comment)))
        for entry in (None, {}, dict(ENTRY, extra=1), dict(ENTRY, version=1)):
            add(compact(dict(base, versions=[entry])))
        add(compact(dict(base, versions=[ENTRY, ENTRY])))
        for name in r.COUNTS:
            for val in (-1, 0, 1.0, True, 100001, None):
                add(compact(dict(base, versions=[dict(ENTRY, **{name: val})])))
        for numbers in ((0, 0, 0, 0, 0), (1, 1, 1, 0, 1), (2, 1, 1, 0, 0), (2, 0, 2, 1, 1),
                        (100000, 0, 0, 100000, 0), (100001, 0, 0, 100001, 0)):
            add(compact(dict(base, versions=[dict(ENTRY, **dict(zip(r.COUNTS, numbers)))])))
    else:
        for name, values in [
            ("sequence", [True, 0, -1, 1, 2**31-1, 2**31, 10**100, 1.0, "1", None]),
            ("published", ["1999-12-31", "2000-01-01", "2099-12-31", "2100-01-01", "2001-02-29",
                           "2000-02-30", "2004-02-29", "2000-04-31", "2000-1-01", "2000-01-01\n", None]),
            ("default", [*d.WORDS, "unknown", "X", [], {}, None]),
            ("versions", [{"1.2.3": word} for word in [*d.WORDS, "x", None, True, {}]])]:
            for val in values:
                add(compact(dict(base, **{name: val})))
        add(compact(BASE).replace('"sequence":7', '"sequence":{"$serde_json::private::Number":"1"}'))
    randomizer = random.Random(712)
    for _ in range(250):
        i, byte = randomizer.randrange(len(seed)), randomizer.randrange(256)
        add(["damage", i, byte], seed[:i] + bytes([byte]) + seed[i+1:])
    return [seed.decode(), cases]


def decisions(folder):
    out = []
    for i, (bundle, cache) in enumerate([(None, None), (None, 9), (10, None), (10, 0), (10, 9), (10, 10),
                                         (10, 11), (10, 110), (10, 111), (2**31-1, 2**31-1)]):
        root = folder / str(i)
        root.mkdir()
        files = paths(root)
        path = root / "bundle.json"
        if bundle is not None:
            path.write_bytes(compact(dict(BASE, sequence=bundle)).encode())
        if cache is not None:
            files.desktop_compat_file.write_bytes(compact(dict(BASE, sequence=cache)).encode())
        selected = d.desktop_data(files, bundled_path=path)
        imports = []
        for new in (1, 9, 10, 11, 110, 111, 2**31-1):
            source = root / "source.JSON"
            source.write_bytes(compact(dict(BASE, sequence=new)).encode())
            with patch.object(d, "write_json_atomic"):
                reply = d.import_desktop_data(files, source, bundled_path=path)
            imports.append([new, reply["reason"]])
        out.append([bundle, cache, selected["source"], selected["sequence"], selected["refreshed"], imports])
    return out


def answers(folder):
    results = []
    for line, code in [("refreshed 0007", 0), ("refreshed 0", 0), ("refreshed ７", 0), ("refreshed 7 more", 0),
                       ("refreshed 123456789012345678901234567890", 0), ("refused unknown", 13),
                       ("refused rollback", 0), ("unavailable", 12), ("unavailable", 13), ("failed", 0),
                       ("refused rollback\u2028 compatibility: refreshed 5", 0),
                       *((f"refused {reason}", 13) for reason in d.REFUSALS)]:
        stdout = f"compatibility: refused invalid_field\r\n ignored\n  compatibility: {line} \r\n"
        with patch.object(Path, "is_file", return_value=True):
            result = d.refresh_from_main(folder, script=folder/"dummy", runner=lambda *a, **kw:
                                         SimpleNamespace(stdout=stdout, returncode=code))
        results.append([stdout, code, result])
    return results


def main(folder):
    path = folder / "reports.json"
    path.write_bytes(compact(REPORTS).encode())
    names = [None, "", "1.2.3", "Antigravity  1.2.3 ", " 2.3.4", "antigravity 1.2.3", "\x1f1.2.3"]
    reasons = [None, "agy_output_unreadable", "pool_absent", "no_binding_bucket", "agy_timeout", "agy_failed",
               "agy_missing", "agy_reading_pending", "usage_probe_broken_request", "other"]
    result = dict(data=documents(False), reports=documents(True), decisions=decisions(folder), refresh=answers(folder),
                  lookup=[[name, r.lookup(name, path=path)] for name in names],
                  usage=[[name, usage_reason(dict(reason=name))] for name in reasons])
    OUTPUT.write_bytes((compact(result)+"\r\n").encode())
    print(len(result["data"][1]), len(result["reports"][1]), "documents")


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--exchange":
        exchange(Path(sys.argv[2]))
    else:
        SCRATCH.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=SCRATCH) as temp:
            main(Path(temp))
