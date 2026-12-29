"""Record synthetic answers. Pass the unpacked adv013 tree as the only argument."""
import json
from pathlib import Path
import sys

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(root / "src"), str(root / "advanced/src")]
out = Path(__file__).resolve().parents[1] / "tests/golden"

from datetime import datetime, timedelta, timezone
from types import SimpleNamespace
from antigravity_auto_resume.antigravity.usage import live_windows
from antigravity_auto_resume_advanced.engine import limits as l, poolanchor as a, wrapup as w

g, c = a.KNOWN_POOLS
cases = dict(encode=[[h, m, a.encode_time(h, m)] for h in (-1, 0, 23, 24) for m in (-1, 0, 59, 60)],
             decode=[[v, a.decode_time(v)] for v in (-1, 0, 1, 2, 1441, 1442)])
options = dict(anchor_at_1=1441, anchor_at_2=182, anchor_at_3=182)
words = dict(anchor_gemini=" gemini-test ", anchor_claude_gpt="gpt-test")
cases["active"] = [[p, o, v, a.pool_active(p, o, v)] for p in (g, c, "unknown")
                   for o in ({}, dict(anchor_gemini=2, anchor_claude_gpt=1))
                   for v in (words, {}, dict(anchor_gemini="gpt-test"), dict(anchor_gemini="gemini-?"))]
cases["times"] = []
# Two synthetic local time changes. Give both programs the same calendar conversion.
for shift in (-3600, 3600):
    base = datetime(2026, 3, 29, tzinfo=timezone.utc)
    change = int(base.timestamp()) + 7200

    def local(t):
        return datetime.fromtimestamp(t + (shift if t >= change else 0), timezone.utc).timetuple()

    def mktime(parts):
        y, m, day, h, minute = parts[:5]
        t = (datetime(y, m, 1, h, minute, tzinfo=timezone.utc) + timedelta(days=day-1)).timestamp()
        return t - (shift if t >= change else 0)

    for delta in [-7200, -60, 0, 3600-shift-1, 3600-shift, 3600-shift+1799, 3600-shift+1800, 79200-shift]:
        now = change + delta
        for opt, done, seen, used, look in [(options, None, None, None, None), (options, now, now-59, None, now+0.5),
                                            ({}, None, now-60, None, None), ({}, None, now-61, now-61, None),
                                            (dict(anchor_after_reset=2), None, now, None, None)]:
            keys = a.POOL_STAMPS[g]
            stamps = {keys["slot_done"]: done, keys["seen_reset"]: seen, keys["reset_done"]: used,
                      keys["next_look"]: look}
            table = [[day, m, a.occurrence(now, day, m, local, mktime)] for day in (-1, 0, 1)
                     for m in a.picked_times(opt)]
            cases["times"].append([opt, now, done, seen, used, look, table, a.picked_times(opt),
                                   a.slot_due(opt, now, done, local, mktime), a.reset_due(opt, now, seen, used),
                                   a.next_due_pool(opt, now, done, seen, used, local, mktime),
                                   a.next_due_any(opt, words, now, stamps.get, local, mktime)])
cases["limits"] = []
for m in l.WINDOWS:
    for cap in l.STAGE_OPTIONS:
        for value in [None, False, 90]:
            opt = {l.STAGE_OPTIONS[cap][m]: value, l.WINDOW_OPTIONS[m]: 2}
            cases["limits"].append([opt, cap, m, l.percent(opt, cap, m), sorted(l.acting(opt))])
cases["order"] = []
for warn, wrap, stop, pause in [(90,90,95,95),(91,90,95,94),(90,90,90,95),(89,90,95,94)]:
    v = {l.METER: dict(warn_weekly=warn), l.WRAP_UP: dict(wrap_weekly=wrap, stop_words_weekly=stop),
         l.PAUSE: dict(pause_weekly=pause)}
    for ms in [(300,), l.WINDOWS]:
        cases["order"].append([v, ms, l.order_problem(v, ms)])
cases["rows"] = []
for now in [158, 159.9, 160, 161]:
    for used in [89.99, 90, 91]:
        for reset in [None, 100, 101, 100.5]:
            rows = [dict(bucket=g, minutes=300, used_percent=used, read_at=100, reset_at=reset, paused_reset_at=100),
                    dict(bucket=c, minutes=99, reset_at=999, paused_reset_at=999)]
            data = {(r["bucket"], r["minutes"]): r for r in rows}
            scoped = SimpleNamespace(armed=lambda _: True, meter=SimpleNamespace(rows=lambda: data))
            cases["rows"].append([rows, now, l.reached(rows[0], 90, now), l.paused_until(scoped, g, now),
                                  [l.before_change(rows[0], at) for at in (None, 99, 100, 101)], l.windows(data)])
cases["buckets"] = []
five = dict(window="5h", disabled=False, remaining=1, fraction=True, reset_at=None)
week = dict(five, window="weekly")
idle = {g: dict(buckets=[five, week])}
for bs in [[], [five], [week], [week, five], [five, week, dict(five, remaining=0.2)], [five, week]*3]:
    cases["buckets"].append(bs)
for key, vals in dict(remaining=[None, 0, 1e-12, 1.5e-8, .123456789, .99, 1], disabled=[True],
                      fraction=[False], reset_at=[0, 1, 100, 101.5, 4102444800, 4102444801]).items():
    for v in vals:
        for i in range(2):
            bs = [five.copy(), week.copy()]
            bs[i][key] = v
            cases["buckets"].append(bs)
for i, bs in enumerate(cases["buckets"]):
    reading = {g: dict(buckets=bs)}
    pair = [a.judge_pool(g, dict(at=0, reading=x), dict(at=t, reading=y))
            for t in (None, 299.99, 300, 301) for x, y in [(reading, idle), (idle, reading)]]
    cases["buckets"][i] = [bs, live_windows(reading), a.judge_one(g, reading), pair,
                           a._running_reset(g, reading, 100), a._weekly_reset(g, reading, 100),
                           w._bucket_of(reading, g, 300)]
cases["pause"] = []
for armed in [True, False]:
    for stamp in (99, 100, 101, None):
        rows = [dict(bucket=g, minutes=300, reset_at=100, paused_reset_at=100),
                dict(bucket=g, minutes=10080, reset_at=101, paused_reset_at=stamp)]
        data = {(r["bucket"], r["minutes"]): r for r in rows}
        scoped = SimpleNamespace(armed=lambda _: armed, meter=SimpleNamespace(rows=lambda: data))
        cases["pause"].append([armed, rows, l.paused_until(scoped, g, 159)])
cases["chains"] = [[n, w._unpack_window(n)] for n in (0,1,300,10080)]
cases["await"] = []
for p in (g,c):
    for m in l.WINDOWS:
        n = w._pack_window(p,m,1700000000)
        cases["chains"].append([n, w._unpack_window(n)])
        for reason in ("sent","delivered","other"):
            r = dict(thread_id="00000000-0000-4000-8000-000000000001", chain=n, created_at=100.5,
                     answer_id="first", kind="wrap_up", reason=reason)
            key = w._after_key(r)
            for rows in [[r], [r, dict(r, kind="after_reset", answer_id=key)]]:
                cases["await"].append([rows, key, w.awaited_resets(rows)])
(out / "adv013_limits.json").write_text(json.dumps(cases, separators=(",", ":")) + "\n",
                                        encoding="utf8", newline="\r\n")
