"""The reference's P12 worker choice, before claims and waits."""
from pathlib import Path
from types import SimpleNamespace as Obj
import sys

root = Path(sys.argv[1])
sys.path[:0] = [str(root), str(root / 'advanced/src')]
from codex_auto_resume.domain.plug import DEFER
from codex_auto_resume_advanced.engine import parallel
from codex_auto_resume_advanced.vocabulary import OptionKey
from compact import save

rows = []
for due in (0, 1, 2, 3):
    for chosen in (None, 1, 2, 3, 4, 5, 6, 7, 8, 9):
        for measured in (None, False, True):
            code = parallel.ParallelDispatch(None)
            code.bind(Obj(options=lambda: {OptionKey.WORKERS: chosen}, passed=lambda _: measured))
            result = code.partition([{}] * due)
            rows.append(dict(due=due, chosen=chosen, measured=measured, expected=1 if result is DEFER else result))
save('parallel', rows)
