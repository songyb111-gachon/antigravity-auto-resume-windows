"""What the helper answers the advanced Dashboard with in tests/repeat_advanced.rs: the replies the C# check opens its window
with (tests/repeatcheck/repeatwindow.py `given`, a pinned scratch installation's), the first to each command, but the words
and what the standard edition's helper has already. Run it from anywhere:

    python -X utf8 src/advanced/rust/crates/car-adv-window/tests/repeat/record_given.py
"""
import json
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[6]
sys.path.insert(0, str(ROOT / "tests" / "repeatcheck"))
import repeatwindow  # noqa: E402

with tempfile.TemporaryDirectory() as folder:
    given = json.loads(repeatwindow.given(Path(folder), "overview", True).read_text(encoding="utf-8"))
kept = {}
for one in given["forms"][0]["answers"]:
    command = one["key"].split(" ", 1)[0]
    if command.startswith("advanced-") or command in ("dashboard", "status"):
        kept.setdefault(command, json.loads(one["line"])["reply"])
# On, so that its cards are read.
for one in kept["advanced-list"]["result"]["capabilities"]:
    if one["id"] == "account_switch":
        one["state"] = "armed"
lines = ["%s %s" % (command, json.dumps(reply, ensure_ascii=False, separators=(",", ":"))) for command, reply in kept.items()]
(HERE / "given.txt").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
