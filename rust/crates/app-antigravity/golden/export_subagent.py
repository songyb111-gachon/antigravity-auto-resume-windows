"""Child stop classification and words from Codex's reference."""
from pathlib import Path
from types import SimpleNamespace as Obj
import sys

root = Path(sys.argv[1])
sys.path[:0] = [str(root), str(root / 'advanced/src')]
from codex_auto_resume_advanced.engine import subagent
from compact import save

rows = []
for status in ('failed', 'completed', 'inProgress', 'interrupted', 'other', None):
    for category in ('usage_limit', 'server_5xx', 'timeout', 'rate_limit_transient', 'terminal_failure', None):
        for child in ('00000000-0000-4000-8000-000000000002', 'invalid'):
            obj = Obj(thread_id=child, status=status, category=category)
            kind = subagent.kind_of(obj)
            rows.append(dict(status=status, category=category, child=child, kind=kind,
                             line=subagent.line(obj, kind, 'en') if kind else None))
save('subagent', rows)
