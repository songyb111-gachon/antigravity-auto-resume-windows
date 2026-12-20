# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""One usage window's resets and fills, counted from the readings of it (v0.6.14; apart from its runner since v0.1.2,
whose reading is Codex's: engine/resetwatch.py says the rules, and engine/resetsend.py counts Antigravity's windows by
the same ones). Pure, a row in and the row after out, but for `settle`, which writes what a reading says of the rules."""
from __future__ import annotations

from ..vocabulary import RuleReason, RuleState

# The reset credit's rules count fills; the message's, resets (state/resets.py names the two the same).
CREDIT = "reset_credit"

# How far a window's reset time may move before it is another window: ten minutes, until MU has measured
# how still Codex keeps it (the harness keeps no number, so this stays).
TOL = 600
# A window open until R is closed by time this long after R.
CLOSE_AFTER = 60
# Successful readings in a row a family may be missing from before it is gone.
MISSES = 3


def blank(bucket, minutes) -> dict:
    """A family nothing has been counted of yet."""
    return {"bucket": bucket, "minutes": minutes, "open_reset_at": None, "open_full": False,
            "last_closed_at": None, "resets": 0, "hits": 0, "seen_at": None, "misses": 0}


def by_time(row, now) -> tuple:
    """Step 1 alone, which needs no reading: (row, whether it reset)."""
    opened = row["open_reset_at"]
    if opened is not None and now >= opened + CLOSE_AFTER:
        return dict(row, resets=row["resets"] + 1, last_closed_at=opened, open_reset_at=None,
                    open_full=False), True
    return row, False


def closed(row, now) -> dict:
    """Step 5: this edition's own credit reset the open window at `now`."""
    if row["open_reset_at"] is None:
        return row
    return dict(row, resets=row["resets"] + 1, last_closed_at=int(now), open_reset_at=None, open_full=False)


def advance(row, window, now, *, early=True) -> tuple:
    """One successful reading at `now` applied to one family's row: (the row after, the events), each
    event "gap", "reset", "opened", "hit", "missing" or "gone". `window` is the family's window in the
    reading - core's kept form - or None where the reading did not show it. `early` is step 2."""
    events = []
    seen = row["seen_at"]
    if seen is not None and now - seen > row["minutes"] * 60:
        events.append("gap")
    row, reset = by_time(row, now)
    if reset:
        events.append("reset")
    if window is None:
        row = dict(row, misses=row["misses"] + 1)
        events.append("gone" if row["misses"] >= MISSES else "missing")
        return row, tuple(events)
    row = dict(row, misses=0, seen_at=now)
    used, reset_at = window["used_percent"], window["reset_at"]
    opened = row["open_reset_at"]
    if early and opened is not None and (reset_at is None or abs(reset_at - opened) > TOL):
        row = dict(row, resets=row["resets"] + 1, last_closed_at=int(now), open_reset_at=None, open_full=False)
        events.append("reset")
    if (row["open_reset_at"] is None and used > 0 and reset_at is not None and reset_at > now
            and reset_at > (row["last_closed_at"] or 0) + TOL):
        row = dict(row, open_reset_at=reset_at, open_full=False)
        events.append("opened")
    if row["open_reset_at"] is not None and used >= 100 and not row["open_full"]:
        row = dict(row, open_full=True, hits=row["hits"] + 1)
        events.append("hit")
    return row, tuple(events)


def family_window(windows, family):
    """The family's window in a reading's windows - the fullest, should a bucket list one length twice -
    or None."""
    found = [window for window in windows or () if (window["bucket"], window["window_minutes"]) == family]
    return max(found, key=lambda window: window["used_percent"]) if found else None


def count(rule, row) -> int:
    """What a rule counts on its family's row: fills for a credit, resets for a message."""
    return row["hits"] if rule["capability"] == CREDIT else row["resets"]


def due(rule, row) -> bool:
    """Whether a rule's occasion has come: adopted, and its family's count past its base by its ordinal."""
    return (rule["state"] == RuleState.COUNTING and rule["base"] is not None and row is not None
            and count(rule, row) >= rule["base"] + rule["ordinal"])


def next_due(rule, row):
    """When a rule that counts resets falls due, where the reset open now is its occasion; None where that is not known
    yet: not adopted, another reset first, or no window open."""
    if (rule["capability"] == CREDIT or rule["state"] != RuleState.COUNTING or rule["base"] is None or row is None
            or row["open_reset_at"] is None or row["resets"] + 1 < rule["base"] + rule["ordinal"]):
        return None
    return row["open_reset_at"] + CLOSE_AFTER


def settle(state, rules, rows, events, adopts, now) -> None:
    """The rules that count held where their family had a gap or is gone, or adopted where `adopts(rule)` says this look's
    reading may: counted from here. One the state refuses to change is tried again at the next look."""
    from ..state import StateError
    for rule in rules:
        family = (rule["bucket"], rule["minutes"])
        row, seen = rows.get(family), events.get(family, ())
        if rule["state"] != RuleState.COUNTING or row is None:
            continue
        held = "gone" in seen and RuleReason.WINDOW_GONE or "gap" in seen and RuleReason.COUNT_GAP
        try:
            if held:
                counted = count(rule, row) - rule["base"] if rule["base"] is not None else 0
                state.change_rule(rule["rule_id"], expect=RuleState.COUNTING, state=RuleState.HELD, reason=held,
                                  ordinal=max(1, rule["ordinal"] - max(0, counted)), base=None, adopted_at=None)
            elif rule["adopted_at"] is None and adopts(rule):
                state.change_rule(rule["rule_id"], expect=RuleState.COUNTING, base=count(rule, row), adopted_at=now)
        except StateError:
            continue
