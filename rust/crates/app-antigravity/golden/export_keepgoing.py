"""Keep-going decisions from Codex's reference, with entirely synthetic turns."""
from pathlib import Path
from types import SimpleNamespace as Obj
import sys

root = Path(sys.argv[1])
sys.path[:0] = [str(root), str(root / 'advanced/src')]
from codex_auto_resume_advanced.engine import keepgoing
from compact import save

NOW = 3000000
THREAD = '00000000-0000-4000-8000-000000000001'
keepgoing.Goals = lambda _: Obj(read=lambda _: None)


def cases():
    base = dict(end='completed', age=60, progress=True, plan=['pending'],
                measured=True, count=5, used=0, already=False, enabled=True)
    variations = dict(end=['inProgress', 'other', 'failed', 'interrupted'],
                      age=[59, 61, None], progress=[False],
                      plan=[None, ['completed'], ['completed', 'inProgress']],
                      measured=[False], count=[1, 3, 10], used=[3, 5],
                      already=[True], enabled=[False])
    inputs = [base] + [dict(base, **{key: value}) for key, values in variations.items() for value in values]
    inputs += [dict(base, measured=False, used=n) for n in (2, 3, 4)]
    for row in inputs:
        answers = []
        turn = Obj(status=row['end'], errored=False,
                   completed_at=None if row['age'] is None else NOW-row['age'],
                   kinds={next(iter(keepgoing.PROGRESS_ITEM_TYPES)): int(row['progress'])},
                   ordinal=10, turn_id='example-turn')
        turns = Obj(latest=lambda _: turn, plan_statuses=lambda _: row['plan'])
        handle = Obj(get=lambda _: object() if row['already'] else None,
                     stop_kept=lambda reason, **_: answers.append(str(reason)),
                     add=lambda *_, **kw: answers.append('continue'))
        view = Obj(thread_enabled=lambda _: row['enabled'])
        keepgoing.KeepGoing(None)._one(handle, view, None, turns,
                                     dict(thread_id=THREAD, count=row['count'], used=row['used']), NOW, row['measured'])
        yield dict(row, expected=answers[0] if answers else 'wait')


save('keepgoing', list(cases()))
