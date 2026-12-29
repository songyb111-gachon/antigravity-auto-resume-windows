"""Record synthetic answers. Pass the unpacked adv013 tree as the only argument."""
import json
from pathlib import Path
import sys

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(root / "src"), str(root / "advanced/src")]
out = Path(__file__).resolve().parents[1] / "tests/golden"

from types import SimpleNamespace
from unittest.mock import patch
from io import BytesIO
import time
from antigravity_auto_resume_advanced.engine import tokens as t, cli_sessions as cli

ids = [f"00000000-0000-4000-8000-{n:012d}" for n in range(10)]
rows = [dict(conversation_id=ids[i], parent_conversation_id=ids[p] if p is not None else None,
             nesting_depth=int(i != 0)) for i, p in enumerate([None, 0, 1, 4, 3, 8, None])]
by_id = {r["conversation_id"]: r for r in rows}
cases = dict(rows=rows, roots=[t.root_of(r, by_id) for r in rows], events=[], reads=[], unchanged=[],
             limits=[t.FILES_LIMIT, t.KEEP_DAYS, t.LINE_BYTES, t.FILE_BYTES, t.PASS_BYTES])
home = root / "sample"
path = t.paths.transcript_full_path(home, ids[0])
cases["homes"] = []
for other in (True, False):
    for linked in (True, False):
        with patch.object(cli.paths, "default_home", return_value=home), \
                patch.object(cli.config, "is_link", return_value=linked), \
                patch.object(cli.paths, "resolve_home", side_effect=lambda p: p):
            cases["homes"].append([other, linked, len(t.watched_homes(other))])
cases["recent"] = []
for age in [90*86400-1, 90*86400, 90*86400+1]:
    source = SimpleNamespace(conversations=lambda **kw: rows)
    stat = SimpleNamespace(st_size=1, st_mtime=1, st_mtime_ns=10**9)
    with patch.object(t, "source_for", return_value=source), patch.object(t, "local_home", return_value=None), \
            patch.object(t, "safe_file", return_value=True), patch.object(Path, "is_file", return_value=True), \
            patch.object(Path, "stat", return_value=stat):
        cases["recent"].append([age, len(t.transcripts([home], 1+age))])

base = dict(created_at=1700000000, input_tokens=3, output_tokens=4, cache_read_tokens=5)
for key, values in [("input_tokens", [-1, 0, 1, True, 1.5, 10**13, 10**13+1]),
                    ("created_at", [None, "bad", "2023-11-14T22:13:20Z", 1700000001])]:
    for value in values:
        line = json.dumps({**base, key: value})
        for after in [None, 1700000000]:
            cases["events"].append([line, after, t._event(line.encode(), time.gmtime, after)])
for line in ["{", "{}", "[]", '{"input_tokens":', '{"type":"USER_INPUT","created_at":1700000000}',
             '{"type":"USER_INPUT","source":"USER_EXPLICIT","created_at":1700000000}']:
    cases["events"].append([line, None, t._event(line.encode(), time.gmtime, None)])
line = json.dumps(base, separators=(",", ":")) + "\n"
cases["line"] = line
for padding, tail in [(0, ""), (0, line[:-1]), (0, line), (0, "\n"+line),
                      *[(n-len(line), line) for n in (t.LINE_BYTES-1, t.LINE_BYTES, t.LINE_BYTES+1,
                                                      t.FILE_BYTES-1, t.FILE_BYTES, t.FILE_BYTES+1)]]:
    raw = (" "*padding + line + tail).encode()
    f = t.Transcript(home, path, "file", len(raw), 10, ids[0], None)
    for offset, size, budget in [(0, 0, 0), (0, 0, len(line)-1), (0, 0, len(line)), (0, 0, t.PASS_BYTES),
                                  (len(line), len(line), 1), (len(line), len(line), t.PASS_BYTES),
                                  (len(line), len(raw)+1, t.PASS_BYTES)]:
        known = dict(thread_id=ids[0], size=size, offset=offset, mtime_ns=10)
        with patch.object(Path, "open", return_value=BytesIO(raw)), patch.object(t, "safe_file", return_value=True):
            r = t.read(f, known, budget, local=time.gmtime)
        cases["reads"].append([padding, tail, offset, size, budget, r.offset, r.consumed, r.outcome, r.days])
for size, offset, mtime, thread in [(f.size,f.size,10,0),(f.size,f.size-1,10,0),(f.size,f.size,11,0),
                                    (f.size,f.size,10,1),(f.size-1,f.size,10,0)]:
    k = dict(size=size, offset=offset, mtime_ns=mtime, thread_id=ids[thread])
    cases["unchanged"].append([f.size, size, offset, mtime, thread, t.unchanged(f,k)])
(out / "adv013_tokens.json").write_text(json.dumps(cases, separators=(",", ":")) + "\n",
                                        encoding="utf8", newline="\r\n")
