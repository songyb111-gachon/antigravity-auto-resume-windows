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


def windows(rows):
    """The rows of the five-hour and the weekly windows, any bucket's."""
    return [row for row in rows.values() if row["minutes"] in WINDOWS]


def _switched_at(paths):
    """When account_auto_switch last put another Codex account in, or None (v0.6.23 audit A-R4): a window the meter read
    before that is the old account's, so the pause holds nothing on it - or every recovery the switch was made for would
    wait for the old account's reset through the switch's early window. v0.6.26 (audit A2): or when a switch still
    under way began - an account not read yet after the swap (UNVERIFIED), a put-back not made yet - since the swap
    itself is the change, and switch.last is written only once the switch is known to have been made."""
    try:
        from ..profiles import Profiles
        profiles = Profiles(paths.home)
        found = [profiles.last_switch_at()]
        intent = profiles.intent()
        if isinstance(intent, dict) and not intent.get("damaged"):
            found.append(intent.get("at"))
        found = [at for at in found if type(at) is int]
        return max(found) if found else None
    except Exception:
        return None


# The capabilities that change the Codex account in use, and the stamps each keeps of when (changed_at), with how long
# before the stamp the change is known to have been made: a switch is stamped once it is made, so a reading in that
# very second may be the old account's; account_switch's watch stamps the change once it has seen it, so the change was
# made before that second, and a reading made in it is the new account's (the meter reads at once after a change).
AUTO_SWITCH, ACCOUNT_SWITCH = "account_auto_switch", "account_switch"
CHANGE_STAMPS = ((AUTO_SWITCH, OptionKey.AUTO_SWITCHED_AT, 0), (ACCOUNT_SWITCH, OptionKey.ACCOUNT_CHANGED_AT, 1))


def changed_at(paths, stamped_of=None, *, profiles=True):
    """When the Codex account in use last changed, as far as this edition can tell, or None (v0.6.23 second round B1):
    the newest of account_auto_switch's last switch (profiles' switch.last, which a person's Switch to this account
    writes too; `profiles` False leaves that sealed file unread, for a caller that asks often), its stamp of it, and
    the second before account_switch's watch saw another account signed in. `stamped_of` is the scoped handle's or the
    state's reader of another capability's stamp, (capability, key) -> int or None. What cannot be read counts as no
    change."""
    found = [_switched_at(paths)] if profiles else []
    for capability, key, before in CHANGE_STAMPS if stamped_of is not None else ():
        try:
            at = stamped_of(capability, key)
        except Exception:
            continue
        if isinstance(at, (int, float)) and not isinstance(at, bool):
            found.append(at - before)
    found = [at for at in found if isinstance(at, (int, float)) and not isinstance(at, bool)]
    return max(found) if found else None


def before_change(row, changed) -> bool:
    """Whether the meter read `row` at or before the change of account at `changed`: it is the old account's."""
    return changed is not None and changed >= (row["read_at"] or 0)


def of_account(rows, paths, stamped_of=None, *, profiles=True) -> list:
    """The five-hour and weekly windows of `rows` (the meter's) that a stage may act on: those read after the Codex
    account in use last changed (v0.6.23 second round B1). A reading made at or before an automatic switch, a person's
    Switch to this account or another sign-in is the old account's - acting on it would tell the turns the switch freed,
    on an account with room, to wrap up or stop, or hold them for the old account's reset. The one reader of the meter's
    rows for every stage that acts on a window - the warning, the wrap-up, the forced stop and its pause - so the next
    one cannot miss the rule (test_advanced_usage_switch)."""
    changed = changed_at(paths, stamped_of, profiles=profiles)
    return [row for row in windows(rows) if not before_change(row, changed)]
