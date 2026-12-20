# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""The near-limit percentages (v0.1.2): the windows, the stages' defaults and options, and what they say of a reading.

Apart from engine/usage.py, whose Codex parts an Antigravity installation never loads."""
from __future__ import annotations

from ..vocabulary import OptionKey
from .wrapwords import ON

METER, WRAP_UP, PAUSE = "usage_meter", "usage_wrap_up", "usage_pause"
FIVE_HOUR, WEEKLY = 300, 10080
WINDOWS = (FIVE_HOUR, WEEKLY)
PERCENTS = (50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 96, 97, 98, 99)
# v0.6.16-beta.4 (f): what a person may type in beside the choices - any whole percentage, any spacing of 5 to 60.
PERCENT_RANGE = (1, 100)
# The forced stop's own percentage (usage_pause, v0.6.16-beta.4: 97, above the 95 the wrap-up's words ask for).
DEFAULT_WARN, DEFAULT_WRAP, DEFAULT_PAUSE = 85, 90, 97
# v0.6.16-beta.4: the stop percentage the wrap-up's words ask Codex to stop at (wrapwords.py), each window its own.
DEFAULT_STOP_WORDS = 95
STOP_WORDS_OPTIONS = {FIVE_HOUR: OptionKey.STOP_WORDS_FIVE_HOUR, WEEKLY: OptionKey.STOP_WORDS_WEEKLY}
# (e): each window acted on or not - from v0.6.16 final each capability's own pair (the owner's request of 2026-10-18):
# the meter's decides its warnings, the wrap-up's its messages, the stop's what it holds and stops. Until then the
# meter's pair decided for all three; state/session.py carries a window switched off there over to the other two once.
WINDOW_OPTIONS = {FIVE_HOUR: OptionKey.WINDOW_FIVE_HOUR, WEEKLY: OptionKey.WINDOW_WEEKLY}
# Each capability's percentage option for each window.
STAGE_OPTIONS = {METER: {FIVE_HOUR: OptionKey.WARN_FIVE_HOUR, WEEKLY: OptionKey.WARN_WEEKLY},
                 WRAP_UP: {FIVE_HOUR: OptionKey.WRAP_FIVE_HOUR, WEEKLY: OptionKey.WRAP_WEEKLY},
                 PAUSE: {FIVE_HOUR: OptionKey.PAUSE_FIVE_HOUR, WEEKLY: OptionKey.PAUSE_WEEKLY}}
# A window is past its reset this long after the reset time (engine/resetwatch.CLOSE_AFTER).
CLOSE_AFTER = 60


def percent(options, capability, minutes) -> int | None:
    """The percentage a capability's stage acts at for a window of `minutes`, from its options, or None."""
    key = STAGE_OPTIONS.get(capability, {}).get(minutes)
    value = options.get(key) if key is not None else None
    return value if type(value) is int else None


def reached(row, threshold, now) -> bool:
    """Whether a window's row is at or over `threshold` with its reset still ahead (and known)."""
    return (threshold is not None and row["used_percent"] >= threshold and type(row["reset_at"]) is int
            and now < row["reset_at"] + CLOSE_AFTER)


def acting(options) -> frozenset:
    """The windows a person lets a capability act on (v0.6.16-beta.4, item (e)), from its own options: each one
    switched on - both by default. Both off, it acts on neither (the page says so); the meter still reads and shows
    usage whatever any switch says."""
    return frozenset(minutes for minutes, key in WINDOW_OPTIONS.items() if options.get(key, ON) == ON)


def order_problem(values, windows_=WINDOWS) -> tuple:
    """Item (j) of the owner's additions, for each window: the warning at or below the wrap-up, and the wrap-up below the
    stop the words ask for - else ("order", None); a forced stop below the words' stop only warns ("stop_before_words"),
    as it would cut Codex off before it stops itself - never refuses. `values` is {capability: its options} as they
    would be, `windows_` the windows looked at - a change, only those it touches (`touched`), so a value an older
    beta stored out of order never blocks a change to anything else; (refusal word or None, warning word or None)."""
    warning = None
    for minutes in windows_:
        warn = values.get(METER, {}).get(STAGE_OPTIONS[METER][minutes], DEFAULT_WARN)
        wrap = values.get(WRAP_UP, {}).get(STAGE_OPTIONS[WRAP_UP][minutes], DEFAULT_WRAP)
        words = values.get(WRAP_UP, {}).get(STOP_WORDS_OPTIONS[minutes], DEFAULT_STOP_WORDS)
        forced = values.get(PAUSE, {}).get(STAGE_OPTIONS[PAUSE][minutes], DEFAULT_PAUSE)
        if not warn <= wrap < words:
            return "order", None
        if forced < words:
            warning = "stop_before_words"
    return None, warning


def touched(key) -> tuple:
    """The windows whose order an option bears on: its own window for a percentage, none for anything else."""
    return tuple(minutes for minutes in WINDOWS if key == STOP_WORDS_OPTIONS[minutes]
                 or any(key == stages[minutes] for stages in STAGE_OPTIONS.values()))
