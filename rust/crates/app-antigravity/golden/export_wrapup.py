"""Record what a wrap-up near a limit makes of a reading: whether its window has reset, and the switch it goes on with
(`advanced/.../engine/wrapup.py`: `_window_reset_live`, `_renewed` and `_switch`).

Pass the unpacked adv013 tree as the only argument. Run with python -B. Readings, ledgers and lists are made up here, and
no program is started."""
from datetime import datetime, timezone
import json
from pathlib import Path
import random
import sys
from types import SimpleNamespace

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(Path(__file__).resolve().parent), str(root / "src"), str(root / "advanced/src")]

from antigravity_auto_resume.antigravity import quota
from antigravity_auto_resume_advanced.engine import wrapup
from compact import save

NOW = 1_760_000_000.0
GEMINI, CLAUDE = "gemini", "claude_gpt"
PREFIX = {GEMINI: "gemini", CLAUDE: "3p"}
MODELS = {GEMINI: ["gemini-sample-high", "gemini-sample-low"], CLAUDE: ["claude-sample-high", "gpt-sample"]}
rng = random.Random(1330)


def iso(at):
    return datetime.fromtimestamp(at, timezone.utc).isoformat().replace("+00:00", "Z")


def output(left, ends, odd):
    """What `agy` prints. `odd` lets a window be missing, twice there, switched off or counted by an amount."""
    groups = []
    for prefix in PREFIX.values():
        buckets = []
        for window in ("5h", "weekly"):
            for _ in range(rng.choice([1] * 9 + [0, 2]) if odd else 1):
                bucket = dict(id=f"{prefix}-{window}", window=window, remaining_fraction=rng.choice(left))
                at = rng.choice(ends)
                if at is not None:
                    bucket["reset_time"] = iso(at)
                if odd and rng.randrange(12) == 0:
                    bucket["disabled"] = True
                if odd and rng.randrange(12) == 0:
                    del bucket["remaining_fraction"]
                    bucket["remaining_amount"] = rng.choice([1, 5])
                buckets.append(bucket)
        groups.append(dict(buckets=buckets))
    return json.dumps(dict(command=dict(data=dict(groups=groups))))


class View:
    """`live_quota` over the reading held now and the one that is there when one is asked for."""
    def __init__(self, held, taken):
        self.held, self.taken, self.asked = held, taken, []

    def live_quota(self, *, refresh=True, longest=None):
        self.asked.append(None if refresh is False else longest)
        found = self.held if refresh is False else self.taken
        return None if found is None else (found[0], quota.parse_usage(found[1].encode()))


def options_of():
    options = {}
    for name in ("wrap_five_hour", "wrap_weekly"):
        value = rng.choice([None, None, 50, 90, 95, 0, "90"])
        if value is not None:
            options[name] = value
    return options


def look(scoped):
    looked = wrapup.DesktopWrapUp(SimpleNamespace(home=None), source=object(), turns=object())
    looked.bind(scoped)
    return looked


def reset_cases():
    cases = []
    for _ in range(500):
        pool, minutes = rng.choice([GEMINI, CLAUDE]), rng.choice([300, 10080])
        since = rng.choice([-7200, -600, -361, -360, -359, -61, -60, -59, 0, 600, None])
        reset = None if since is None else int(NOW) + since
        created = NOW - rng.choice([30, 5000, 9000])
        ends = [None, None, NOW + 9000, *([] if reset is None else [reset, reset + 60, reset + 61, reset + 18000])]
        ages = [0, 1, 29, 30, 31, 299, 301, 540, 541, 4999, 5000, 9001]
        held, taken = (None if rng.randrange(6) == 0 else [rng.choice(ages), output([0, 0.05, 0.1, 0.11, 0.5, 1], ends, True)]
                       for _ in range(2))
        options, view = options_of(), View(held, taken)
        answer = look(SimpleNamespace(options=lambda: options))._window_reset_live(view, pool, minutes, reset, created, NOW)
        cases.append(dict(pool=pool, minutes=minutes, reset=reset, created=created, now=NOW, options=options, held=held,
                          taken=taken, asked=view.asked, answer=answer))
    return cases


def renewed_cases():
    """The meter's rows, which say what is used and not what is left."""
    cases = []
    for minutes in (300, 10080):
        for reset in (None, 1000):
            for ends in (None, 1000, 1060, 1061, 19000):
                for used in (None, 0, 49, 50, 89, 90, 100):
                    for options in ({}, {"wrap_five_hour": 50, "wrap_weekly": 90}, {"wrap_five_hour": 0}):
                        row = dict(used_percent=used, reset_at=ends)
                        answer = look(SimpleNamespace(options=lambda: options))._renewed(row, minutes, reset)
                        cases.append(dict(row=row, minutes=minutes, reset=reset, options=options, answer=answer))
    return cases


def switch_cases():
    cases = []
    for _ in range(800):
        pool = rng.choice([GEMINI, CLAUDE])
        other = CLAUDE if pool == GEMINI else GEMINI
        usual = rng.randrange(3) > 0                                # most of the time nothing but one thing is in the way
        pick = lambda good, *bad: rng.choice(bad) if not usual or rng.randrange(8) == 0 else good
        armed = pick(True, False)
        model = pick(MODELS[pool][0], None, MODELS[other][0], MODELS[other][1])
        before = rng.choice([None, None, MODELS[other][0], MODELS[pool][1]])
        words = {"pool_switch_to_claude": pick(MODELS[CLAUDE][0], None, "", "  ", MODELS[GEMINI][0], "-bad", "sample"),
                 "pool_switch_to_gemini": pick(" " + MODELS[GEMINI][0] + " ", None, "", MODELS[CLAUDE][0], "-bad")}
        words = {key: value for key, value in words.items() if value is not None}
        active = None
        if rng.randrange(3) == 0:
            came = rng.choice([other, other, pool])
            active = dict(from_pool=came, from_model=rng.choice([*MODELS[came], None, ""]),
                          to_model=rng.choice(MODELS[CLAUDE if came == GEMINI else GEMINI]),
                          to_pool=CLAUDE if came == GEMINI else GEMINI)
        options = {}
        for name, values in (("pool_min_percent", [None, None, 25, 0, 99]), ("pool_return_mode", [None, 1, 2, 7])):
            value = rng.choice(values)
            if value is not None:
                options[name] = value
        pausing = rng.randrange(2) == 0
        rows = {}
        for bucket in (GEMINI, CLAUDE):
            for minutes in (300, 10080):
                ends = int(NOW) + pick(-61, 600, -59, -60)
                rows[bucket, minutes] = dict(bucket=bucket, minutes=minutes, reset_at=ends,
                                             paused_reset_at=rng.choice([ends, ends + 1, None]))
        created = NOW - rng.choice([200, 5000])
        taken = pick([rng.choice([0, 10, 199, 200]), output([0.1, 0.5, 1], [NOW + 900], False)], None,
                     [rng.choice([201, 300, 301, 5001]), output([0.5, 1], [NOW + 900], False)],
                     [10, output([0, 0.05, 0.24, 0.5], [None, NOW + 900], True)])
        listed = pick(["ok", True], ["ok", False], ["agy_timeout", False], ["agy_timeout", True])
        asked = []

        def list_models(now, *, refresh=False):
            asked.append(refresh)
            names = [*MODELS[GEMINI], *MODELS[CLAUDE]] if listed[1] else []
            return listed[0], dict.fromkeys(names, "Sample")

        ledger = SimpleNamespace(active=lambda _thread, home_key="": active,
                                 first_model=lambda _thread, current, home_key="": before or current)
        scoped = SimpleNamespace(armed=lambda name: armed if name == "pool_switch" else pausing,
                                 options_of=lambda _name: options, wordings_of=lambda _name: words, pool_switches=ledger,
                                 meter=SimpleNamespace(rows=lambda: rows))
        view, looked = View(None, taken), look(scoped)
        looked.lister = SimpleNamespace(list_models=list_models)
        answer = looked._switch(view, "sample", pool, model, created, NOW)
        cases.append(dict(pool=pool, model=model, before=before, active=active, armed=armed, words=words, options=options,
                          pausing=pausing, rows=list(rows.values()), created=created, now=NOW, taken=taken, listed=listed,
                          asked=view.asked, lists=asked, answer=answer))
    return cases


if __name__ == "__main__":
    save("wrapup", dict(reset=reset_cases(), renewed=renewed_cases(), switch=switch_cases()))
