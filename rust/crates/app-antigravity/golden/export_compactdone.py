"""Reference compact outcome with a simulated latest turn; no headless route runs."""
from pathlib import Path
from types import SimpleNamespace as Obj
import sys

root = Path(sys.argv[1])
sys.path[:0] = [str(root), str(root / 'advanced/src')]
from codex_auto_resume_advanced.engine import compact
from compact import save

rows = []
for ordinal in (9, 10, 11, None):
    for kinds in ({}, {'contextCompaction': 1}, {'contextCompaction': 1, 'reasoning': 1},
                  {'reasoning': 1}, {'contextCompaction': 1, 'agentMessage': 1}):
        for status in ('inProgress', 'completed', 'failed', 'interrupted', None):
            turn = Obj(ordinal=ordinal, kinds=kinds, status=status)
            code = compact.CompactContinue(None, turns=Obj(latest=lambda _: turn), session=object(), follower=object(), app_running=lambda: False)
            try:
                result = code._compacted(dict(thread_id='00000000-0000-4000-8000-000000000001', ordinal=10))
            except TypeError:
                result = None
            rows.append(dict(ordinal=ordinal, kinds=kinds, status=status, expected=result))
save('compactdone', rows)
