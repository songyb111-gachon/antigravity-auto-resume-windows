"""What the core hands the tray in tests/repeat_tray.rs: the six variants and snapshots the C# check repeats its own with
(tests/repeatcheck/repeatcheck.py `given`), but the words, which the test takes from car-words. Run it from anywhere:

    python -X utf8 src/rust/crates/car-tray/tests/repeat/record_given.py
"""
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[5]
sys.path.insert(0, str(ROOT / "tests" / "repeatcheck"))
import repeatcheck  # noqa: E402

with tempfile.TemporaryDirectory() as folder:
    given = json.loads(repeatcheck.given(Path(folder)).read_text(encoding="utf-8"),
                       parse_float=lambda text: int(float(text)) if float(text).is_integer() else float(text))
# The core says when what nobody has seen happened (car-store's `failure_marks`): the icon's word that it was seen names it.
for one in given["snapshots"]:
    if one.get("failures"):
        at = {"failure_unseen": "failed_at", "unconfirmed_unseen": "unconfirmed_at"}
        one["failures"] = dict({"failed_at": None, "started_at": None, "unconfirmed_at": None},
                               **{mark: 1700000000 for flag, mark in at.items() if one.get(flag)})
kept = ("locale", "theme", "design", "reduced", "contrast", "text", "day", "edition", "popup", "card")
lines = [json.dumps({name: one[name] for name in kept}, ensure_ascii=False) for one in given["variants"]]
text = '{"variants": [\n%s\n],\n"snapshots": [\n%s\n]}\n' % (",\n".join(lines), ",\n".join(map(json.dumps, given["snapshots"])))
(HERE / "given.json").write_text(text, encoding="utf-8", newline="\n")
