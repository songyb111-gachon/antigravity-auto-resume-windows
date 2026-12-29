"""Record synthetic answers. Pass the unpacked adv013 tree as the only argument."""
import json
from pathlib import Path
import sys

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(root / "src"), str(root / "advanced/src")]
out = Path(__file__).resolve().parents[1] / "tests/golden"

from unittest.mock import patch
from antigravity_auto_resume_advanced.control import chatread as chat

thread = "00000000-0000-4000-8000-000000000001"
u = dict(type="USER_INPUT", source="USER_EXPLICIT", content="sample")
p = dict(type="PLANNER_RESPONSE", content="reply", tool_calls=[{}, {}], model="gemini-test")
cases = []


def case(rows, reason=None, running=False):
    actual = [dict(r, content=r.get("content", "") * r.get("repeat", 1)) for r in rows]
    summary = dict(status="RUNNING" if running else "IDLE", termination_reason=reason)
    with patch.object(chat, "summary_of", return_value=summary), patch.object(chat, "_tail", return_value=actual), \
            patch.object(chat, "transcript_full_path", return_value=root):
        turns, pool = chat.view(root, thread)
    result = [[t["status"], t["counts"]["tools"], [[m["from"], len(m["words"].encode()), m["words"][:50]]
               for m in t["messages"]]] for t in turns]
    cases.append([rows, reason, running, result, pool])


for reason in [None, 1, 2, 4]:
    for running in [True, False]:
        case([p, u, p, dict(u, source="other"), dict(p, truncated_fields=["content"])], reason, running)
for words in ["", " \n", " \nhello\n", "x<ADDITIONAL_METADATA>note</ADDITIONAL_METADATA>y",
              "a<USER_SETTINGS_CHANGE>note</USER_SETTINGS_CHANGE>b", "a<ADDITIONAL_METADATA>open",
              "a<USER_REQUEST>\nx\ny\n</USER_REQUEST>b", "<USER_REQUEST>\nz</USER_REQUEST>",
              "x \n[antigravity-auto-resume:ab1] \n", "[antigravity-auto-resume:123]",
              "x[antigravity-auto-resume:ABC]", "x[antigravity-auto-resume:a]y"]:
    case([dict(u, content=words), dict(p, content=words)])
case([])
case([p])
case([dict(p, truncated_fields=True)])
case([u, dict(p, model="gpt-test"), dict(p, model="other")])
case([u, dict(p, model="claude-test"), dict(type="TOOL", content="ignored")])
case([dict(u, content=str(i)) for i in range(21)])
for n in [16383, 16384, 16385]:
    case([dict(u, content="x", repeat=n)])
case([dict(u, content="界", repeat=6000)])
case([dict(u, content="a", repeat=16384)]*17)
case([u, *[dict(p, content="b", repeat=16384)]*16])
(out / "adv013_chat.json").write_text(json.dumps(cases, separators=(",", ":")) + "\n",
                                      encoding="utf8", newline="\r\n")
