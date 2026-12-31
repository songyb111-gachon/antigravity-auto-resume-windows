"""Reference steer refusal, with a simulated open turn and no IPC."""
from pathlib import Path
from types import SimpleNamespace as Obj
import sys

root = Path(sys.argv[1])
sys.path[:0] = [str(root), str(root / 'advanced/src')]
from codex_auto_resume_advanced.engine import steer
from compact import save

base = dict(on=True, age=20, enabled=True, status='inProgress', started=99, holders=1, held=True)
variations = dict(on=[False, None], age=[-1, 0, 120, 121, None], enabled=[False, None],
                  status=['completed', 'failed', 'interrupted', 'other', None],
                  started=[100, 101, None], holders=[0, None], held=[False, None])
rows = []
for row in [base] + [dict(base, **{key: value}) for key, values in variations.items() for value in values]:
    code = steer.SteerSend(None, home=object(), status=lambda *_: row['status'],
                           count_holders=lambda *_: row['holders'], app_holds=lambda *_: row['held'])
    steer.latest_started = lambda *_: row['started']
    code.bind(Obj(now=lambda: 100 + row['age']))
    try:
        reason = code._refusal(Obj(thread_enabled=lambda _: row['enabled']), Obj(on=lambda: row['on']),
                               dict(thread_id='00000000-0000-4000-8000-000000000001', created_at=100))
        answer = str(reason) if reason else 'submit'
    except (TypeError, ValueError):
        answer = 'unknown'
    rows.append(dict(row, expected=answer))
save('steer', rows)
