# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""account_auto_switch's two acts on Codex (v0.6.22): read a saved account's usage, and switch the Codex app to it.

`read_profile` reads one saved account on a scratch Codex home made from its sealed copy (authfile.Scratch): one finite
session of this capability's own asks account/read and account/rateLimits/read there - never on the real home, whose
file and running app it leaves alone (MPROFILE measures exactly that). A copy Codex refreshed there is sealed back into
the profile; one Codex answers as signed out is marked as needing a sign-in and never read again until the person signs
it in again. What comes back is closed: present, whether it is the profile's own account, the plan word, whether usage
is available, the most used window's percentage and the latest reset of a full window - never an address. Since the
v0.6.22 final every read is also kept in the profile for the card's meters (profiles' `usage`: the five-hour and weekly
windows' used percentage and reset time, `meters`), a read that broke says so (`unread_at`) and keeps the last one, and
the whole read holds the saved accounts' lock, so the card's Read usage and the watcher's own look never read one saved
account at once (two reads would each refresh its tokens, and one of them would be left with a spent copy).

`switch` puts a profile's account in, in this order (plans/v0622-account-autoswitch-design.md section 6):
1. the switch is written down (profiles' intent), so a crash in the middle is finished or undone at the next look;
2. the Codex app is closed as account_switch's Restart closes it (codex/restart.restart: Windows' request, its process
   ended only if still running 30 s later) - or, where it does not run, nothing is closed;
3. with nothing of the app left to write it, the sign-in file in use is sealed back into its own profile (refresh tokens
   rotate: a copy that is not saved back goes stale), then the target's copy is put in its place in one rename - while
   no other Codex engine runs that may use this home (`other_engines`: a TUI, IDE or exec-server engine left would write
   its old account's tokens after the swap; where that cannot be told, it waits - ENGINE_ALIVE, nothing written) - but
   where the file is no longer the one read at the start, the account is read again first, and another account than
   the one being saved back (a person signed in meanwhile) stops it there: nothing saved, nothing swapped, CHANGED;
4. the app is started again through its own codex: link, and the account read afresh on a session of its own;
5. the target's account signed in is SWITCHED; a definite other answer - signed out, or another account - puts the
   previous file back - with the app closed again and started, once, and only over the target's copy it put in - marks
   the target as needing a sign-in, and is NOT_SIGNED_IN. Where that put-back did not happen (the app would not close,
   the rename was refused), the intent stays - NOT_PUT_BACK - and each later look tries again (`recover`) until the
   file is the previous one. A read that gives no answer (v0.6.23 second round R1: a timeout while the app starts, a
   codex.exe that cannot be spawned, a broken session) is never "not signed in": it is read again, AFTER_TRIES reads
   AFTER_PAUSE seconds apart, and still unknown it is UNVERIFIED - nothing set aside, nothing put back, the target's
   copy left in, and the intent kept at its step "verify" with what a put-back needs, so each later look reads again
   (`recover`) and settles it only on a definite answer.

Each hand is a seam: `session_for` (a Codex home -> a session context manager), `restart` (codex/restart.restart's
shape, given `between`) and `read_real` (the account read on the real home). A test fills them all.
"""
from __future__ import annotations

import time

from . import authfile
from .account import identity, parse

CAPABILITY = "account_auto_switch"
ACCOUNT_READ = "account/read"
USAGE_READ = "account/rateLimits/read"
# A saved account may be switched to only while every window it reports is below this percentage.
ROOM_BELOW = 95
# What a switch came to (closed words: the journal's and the card's).
SWITCHED, NOT_SIGNED_IN, NOT_USABLE, NOT_CLOSED, FAILED = "switched", "not_signed_in", "not_usable", "not_closed", "failed"
# A switch left unfinished whose sign-in file is not the one it put in: the file is left as it is (recover).
LEFT = "left"
# The target was not signed in and the previous file could not be put back yet: the intent stays, the next look tries again.
NOT_PUT_BACK = "not_put_back"
# Another account was signed in while the app closed: nothing was saved back or swapped, the file left as it is.
CHANGED = "changed_under"
# Another switch, put-back, save or delete held the saved accounts: nothing was done (profiles.Profiles.locked).
LOCKED = "locked"
# The restart's hands said no right before the close - something runs or someone uses this PC now: nothing was closed.
HELD = "held"
# The target is in and signed in, but the Codex app did not start again: it stays closed until a person opens it.
NOT_STARTED = "not_started"
# Another Codex engine that may use this home still ran once the app was gone, or that could not be told: nothing was
# written - a surviving TUI, IDE or exec-server engine could write its old account's tokens after the swap.
ENGINE_ALIVE = "engine_alive"
# The target's copy is in, but who is signed in could not be read (R1): nothing undone, read again at the next look.
UNVERIFIED = "unverified"
OUTCOMES = (SWITCHED, NOT_SIGNED_IN, NOT_USABLE, NOT_CLOSED, FAILED, LEFT, NOT_PUT_BACK, CHANGED, LOCKED, NOT_STARTED,
            ENGINE_ALIVE, HELD, UNVERIFIED)
# The intent's steps: the swap under way, only the previous file's return left, or the swap made and its account not
# read yet (R1).
SWAP, BACK, VERIFY = "swap", "back", "verify"
# How many reads of the account after the swap before it counts as unknown, and the seconds between them: the app is
# starting, and its first answers may not come.
AFTER_TRIES = 3
AFTER_PAUSE = 10.0
# The most restarts later looks make to put the previous file back; after them they wait for Codex to be closed.
BACK_TRIES = 3
# Seconds the switch, once the app's main is gone, gives its children to end before it says another engine runs, and
# how often it looks meanwhile (the review's finding 17: they end a moment after the main).
ENGINES_SETTLE = 15.0
ENGINES_LOOK = 0.5
# The clock and the sleep of that wait: a test's, so no test really waits.
_clock = time.monotonic
_sleep = time.sleep


def default_backend_for(paths, exe=None):
    """Core's Backend on any Codex home, with the Codex the installation drives (or `exe`), checked."""
    def backend_for(home):
        from antigravity_auto_resume_advanced.codex.legacy.transport import Backend
        from . import inuse
        made = Backend(home, exe if exe is not None else inuse.backend(paths).codex_exe)
        made._compatible()
        return made
    return backend_for


def default_session_for(paths, exe=None, measurement=None):
    """A session factory on any Codex home: this capability's own session, or a measurement's (MPROFILE, MSWAP)."""
    backend_for = default_backend_for(paths, exe)

    def session_for(home):
        from .protocol import Session
        if measurement is not None:
            return Session(backend_for(home), measurement)
        return Session(backend_for(home), capability=CAPABILITY)
    return session_for


def add_by_login(paths, store, *, backend_for=None, session_for=None, runner=None, seconds=None):
    """Add an account: Codex's own `codex login` on a scratch home (the person signs in in their browser, on OpenAI's
    page - the product never sees a password), then that home's sign-in file sealed as a profile with the address and
    plan account/read answers there; the scratch home removed whatever happened. The profile's id, or None where the
    sign-in did not finish or no address could be read. `backend_for`, `session_for` and `runner` are a test's."""
    from .account import LOGIN_SECONDS, _run_codex
    backend_for = backend_for or default_backend_for(paths)
    session_for = session_for or default_session_for(paths)
    if runner is None:
        from ..report.github import run_process as runner
    scratch = authfile.Scratch(store.directory)
    try:
        with scratch as home:
            backend = backend_for(home)
            code = _run_codex(runner, list(backend._argv()) + ["login"], backend, seconds or LOGIN_SECONDS)
            if code != 0:
                return None
            with session_for(home) as session:
                account = parse(session.call(ACCOUNT_READ, {}))
            data = authfile.read(home)
    except Exception:
        return None
    if account.get("present") is not True or not account.get("email"):
        return None
    try:
        with store.locked():
            return store.save(data, account["email"], account.get("plan_word"))
    except OSError:
        return None


def save_current(paths, store, codex_home, *, read_real=None):
    """Save the account in use: the real sign-in file sealed as its profile. Its id, or None where the sign-in is not a
    file (authfile.usable) or the account cannot be told apart."""
    if authfile.usable(codex_home) != authfile.USABLE:
        return None
    found = (read_real or (lambda: _read_real(paths)))()
    if found.get("present") is not True or not found.get("email"):
        return None
    try:
        with store.locked():
            saved = store.save(authfile.read(codex_home), found["email"], found.get("plan_word"))
            store.update(saved, seen_at=int(store._clock()))     # the card's "in use"
            return saved
    except OSError:
        return None


def _inventory():
    """The Codex app's and every codex.exe's process rows, as core reads them (codex/pairing.inventory: a pid, a parent
    and an image path - no command line, no memory); None where they cannot be read. A test replaces it. Read afresh
    (v0.6.24 final), never a list a status read left: what runs now decides whether an account is swapped."""
    try:
        from antigravity_auto_resume_advanced.codex.legacy.pairing import forget_inventory, inventory
        forget_inventory()
        return inventory()
    except Exception:
        return None


def other_engines(rows, *, app_open) -> bool:
    """Whether a Codex engine runs that may use this Codex home and is not the app's own (the security review's finding
    10). The inventory cannot tell a codex.exe's home - it reads no command line and no environment - so every codex.exe
    counts but the app main's descendants while the app is open - its app server, and an exec-server under that (they
    end with it), found by walking parents through the rows, a loop or a chain longer than the rows counting as not the
    app's - and the app servers this process started and holds (codex/pairing.own_server); rows that cannot be read
    count as one. It ends no process.

    v0.6.26 (review K9, audit-core C1's rule, as core's pairing.under_app holds it): the inventory carries each process's
    creation time, and a parent created after its child is not its parent - Windows gave a dead parent's id to a later
    process, so a terminal's engine whose shell ended is never the app's because the app later started a helper that was
    given that id. A step whose time could not be read is not the app's either; rows that carry no time at all (as the
    inventory read them before) are walked by ids, as ever. A pid listed twice is no one."""
    if not isinstance(rows, list):
        return True
    from antigravity_auto_resume_advanced.codex.legacy import pairing
    with pairing._OWN_LOCK:
        own = {mark[0] for mark in pairing._OWN}
    main = None
    if app_open:
        try:
            main = pairing._app_main(rows)["pid"]
        except Exception:
            main = None
    listed = {}
    for each in rows:
        if isinstance(each, dict):
            listed[each.get("pid")] = None if each.get("pid") in listed else each

    def younger(parent, child) -> bool:
        """Whether `parent` cannot have started `child`: created after it, or a time that could not be read."""
        up, down = pairing._born(parent), pairing._born(child)
        if up is pairing._UNTIMED or down is pairing._UNTIMED:
            return False
        return up is None or down is None or up > down

    def under_main(row) -> bool:
        seen, child, at = set(), row, row.get("parent")
        while at is not None and at not in seen and len(seen) <= len(rows):
            up = listed.get(at)
            if up is None or younger(up, child):
                return False
            if at == main:
                return True
            seen.add(at)
            child, at = up, up.get("parent")
        return False
    for row in rows:
        if not isinstance(row, dict) or not isinstance(row.get("path"), str):
            return True
        # review-core C2: core's rule of what an engine is (pairing.engine_row, the fourth round's A3) - a codex.exe where
        # the app's main is (its update trampoline, or a main an update renamed Codex.exe, K7) is never one.
        if not pairing.engine_row(row) or row.get("pid") in own:
            continue
        if main is not None and row.get("pid") != main and under_main(row):
            continue
        return True
    return False


def engines_gone(seconds=ENGINES_SETTLE) -> bool:
    """Whether no other engine runs (other_engines, the app closed), looking again every ENGINES_LOOK seconds for at
    most `seconds`: the app's children end a moment after its main. Rows that cannot be read count as an engine once
    the time is up. It ends no process."""
    deadline = _clock() + seconds
    while True:
        if not other_engines(_inventory(), app_open=False):
            return True
        if _clock() >= deadline:
            return False
        _sleep(ENGINES_LOOK)


# A window shorter than a day is the five-hour one, any longer the weekly one; where Codex gave no length, the primary
# window is the five-hour one and the secondary the weekly one, as Codex lists them.
DAY_MINUTES = 1440


def meters(windows) -> dict:
    """{five_hour, weekly} of a reading's windows (core's kept form, domain/usage.py) for the card: each {used,
    resets_at}, or None where the reading has no such window. Codex's own bucket first; another only where it has none."""
    rows = [window for window in windows or () if isinstance(window, dict)
            and type(window.get("used_percent")) in (int, float)]
    rows = [window for window in rows if window.get("bucket") == "codex"] or rows
    found = {"five_hour": None, "weekly": None}
    for window in rows:
        minutes = window.get("window_minutes")
        if type(minutes) is int:
            name = "five_hour" if minutes < DAY_MINUTES else "weekly"
        else:
            name = {"primary": "five_hour", "secondary": "weekly"}.get(window.get("window"))
        reset = window.get("reset_at")
        if name is not None and found[name] is None:
            found[name] = {"used": round(float(window["used_percent"]), 1),
                           "resets_at": reset if type(reset) is int else None}
    return found


def usage_of(reply) -> dict:
    """{available, most_used, full_until, five_hour, weekly} of one account/rateLimits/read answer (core's allowlist,
    codex/usage.py); the last two are `meters`'."""
    from antigravity_auto_resume_advanced.codex.legacy.usage import parse_usage
    from antigravity_auto_resume.domain import usage as readings
    parsed = parse_usage(reply)
    windows = readings.windows_of(parsed) or []
    used = [window["used_percent"] for window in windows]
    full = [window["reset_at"] for window in windows
            if window["used_percent"] >= 100 and window.get("reset_at") is not None]
    resets = full or ([parsed["reset_at"]] if parsed.get("available") is False and parsed.get("reset_at") else [])
    return {"available": parsed.get("available") if type(parsed.get("available")) is bool else None,
            "most_used": max(used) if used else None, "full_until": max(resets) if resets else None, **meters(windows)}


def has_room(found) -> bool:
    """Whether a read saved account may be switched to: its own account, usage available, every window below ROOM_BELOW."""
    return (found.get("present") is True and found.get("own") is True and found.get("available") is True
            and isinstance(found.get("most_used"), (int, float)) and found["most_used"] < ROOM_BELOW)


def read_profile(paths, store, profile_id, *, session_for=None, now=None) -> dict:
    """One read of a saved account on a scratch home; see the module. {present: None, ...} where it could not be read -
    or where another read, a switch or a save held the saved accounts for KEEP_SECONDS."""
    from ..profiles import KEEP_SECONDS, Locked
    found = {"present": None, "own": None, "plan": None, "available": None, "most_used": None, "full_until": None,
             "five_hour": None, "weekly": None}
    try:
        with store.locked(KEEP_SECONDS):
            return _read_profile(paths, store, profile_id, found, session_for=session_for, now=now)
    except Locked:
        return found


def _read_profile(paths, store, profile_id, found, *, session_for=None, now=None) -> dict:
    from ..profiles import KEEP_SECONDS, ProfileError
    try:
        profile = store.get(profile_id)
    except ProfileError:
        return found
    session_for = session_for or default_session_for(paths)
    scratch = authfile.Scratch(store.directory, profile["auth"])
    try:
        with scratch as home:
            with session_for(home) as session:
                account = parse(session.call(ACCOUNT_READ, {}))
                usage = session.call(USAGE_READ, {}) if account.get("present") is True else None
    except Exception:
        # A read that broke after Codex refreshed the tokens there: the newer copy is kept all the same - the old one
        # may be spent already (the security review's finding 6). The last reading stays; the card says this one broke.
        changes = {"unread_at": int(now or store._clock())}
        if scratch.after is not None and scratch.after != profile["auth"]:
            changes["auth"] = scratch.after
        try:
            with store.locked(KEEP_SECONDS):
                store.update(profile_id, **changes)
        except (ProfileError, OSError):
            pass
        return found
    found["present"] = account.get("present")
    saved = profile.get("email")
    found["own"] = (identity(account) == saved.lower()) if isinstance(saved, str) and found["present"] else None
    found["plan"] = account.get("plan_word")
    if usage is not None:
        found.update(usage_of(usage))
    try:
        with store.locked(KEEP_SECONDS):
            _note_read(store, profile_id, profile, scratch, found, now)
    except (ProfileError, OSError):
        pass
    return found


def _note_read(store, profile_id, profile, scratch, found, now) -> None:
    """What one read found, kept in the profile: needing a sign-in, or the newer copy, the reset it is full until and
    the reading itself for the card's meters (profiles' `usage`)."""
    if found["present"] is False or found["own"] is False:
        store.update(profile_id, failed_at=int(now or store._clock()))
    else:
        changes = {}
        if scratch.after is not None and scratch.after != profile["auth"]:
            changes["auth"] = scratch.after                  # Codex refreshed the tokens there: keep the newer copy
        if found["full_until"]:
            changes["exhausted_until"] = int(found["full_until"])
        if found["present"] is True and found["available"] is not None:
            changes["usage"] = {"read_at": int(now or store._clock()), "available": found["available"],
                                "most_used": found["most_used"], "five_hour": found["five_hour"],
                                "weekly": found["weekly"]}
            changes["unread_at"] = None
        if changes:
            store.update(profile_id, **changes)


def switch(paths, store, codex_home, target_id, *, restart=None, read_real=None, now=None) -> str:
    """Put the saved account `target_id` in as Codex's sign-in at `codex_home`; see the module. One of OUTCOMES - LOCKED,
    and nothing done, where another switch, put-back, save or delete holds the saved accounts."""
    from ..profiles import Locked
    try:
        with store.locked(0):
            return _switch(paths, store, codex_home, target_id, restart=restart, read_real=read_real, now=now)
    except Locked:
        return LOCKED


def _switch(paths, store, codex_home, target_id, *, restart=None, read_real=None, now=None) -> str:
    from ..profiles import ProfileError
    from . import restart as restarts
    if authfile.usable(codex_home) != authfile.USABLE:
        return NOT_USABLE
    try:
        target = store.get(target_id)
        current = authfile.read(codex_home)
    except (ProfileError, OSError):
        return FAILED
    restart = restart or (lambda between: restarts.restart(paths, between=between))
    read_real = read_real or (lambda: _read_real(paths))
    stamp = int(now or store._clock())
    before = read_real()
    if before.get("present") is not True or not before.get("email"):
        return NOT_USABLE                                    # an account that cannot be told apart is never swapped out
    try:
        # The account in use is kept first - saved now if it never was - so its sign-in is never lost by the swap.
        source_id = store.find(before["email"]) or store.save(current, before["email"], before.get("plan_word"))
    except (ProfileError, OSError):
        return FAILED
    if source_id == target_id:
        return FAILED
    done = {"swapped": False}

    def between():
        # The app is gone: the file in use goes back into its own profile, then the target's copy takes its place -
        # unless another engine that may use this home still runs (or that cannot be told): then nothing is written.
        if not engines_gone():
            done["engines"] = True
            return
        latest = authfile.read(codex_home)
        if latest != current:
            if identity(read_real()) != identity(before):
                done["changed"] = True                       # not the account being saved back: nothing is written
                return
            # That read ran a session on the real home, which may have refreshed the tokens and written the file: what
            # is sealed is what is there after it, never the copy read before (the review's finding 14).
            latest = authfile.read(codex_home)
        store.update(source_id, auth=latest, used_at=stamp)
        authfile.replace(codex_home, target["auth"])
        done["swapped"] = True

    store.begin(source_id, target_id)
    try:
        found = restart(between)
        if found is None:
            return HELD                                      # its hands said no at the last look: nothing was closed
        outcome, _how = found
        if outcome == restarts.NOT_RUNNING:
            between()                                        # Codex is closed: the next start reads the new file
        elif outcome in (restarts.NOT_ENDED, restarts.FAILED) and not done["swapped"]:
            return NOT_CLOSED
        if done.get("changed"):
            return CHANGED
        if done.get("engines"):
            return ENGINE_ALIVE
        if not done["swapped"]:
            return FAILED
        after = read_answer(read_real)
        if identity(after) is not None and identity(after) == (target.get("email") or "").lower():
            store.update(target_id, used_at=stamp, seen_at=stamp)
            store.mark_switched(target["email"])
            # The app that did not come back is said as such: nothing is released early into a closed app.
            return NOT_STARTED if outcome == restarts.NOT_STARTED else SWITCHED
        if not known(after):
            # R1: no answer is not "not signed in" - the target is not set aside and the swap is not undone on it; the
            # intent keeps what a put-back needs, and the next look reads again.
            store.begin(source_id, target_id, step=VERIFY, put_in=target["auth"], previous=store.get(source_id)["auth"],
                        to_email=target.get("email"))
            done["kept"] = True
            return UNVERIFIED
        # Not the target: the previous file back, Codex started on it once more, and the target set aside. The intent
        # stays until the file in place is the previous one, so a put-back that did not happen is tried again.
        store.update(target_id, failed_at=stamp)
        if _put_back(codex_home, target["auth"], store.get(source_id)["auth"], restart):
            return NOT_SIGNED_IN
        store.begin(source_id, target_id, step=BACK, put_in=target["auth"], previous=store.get(source_id)["auth"],
                    to_email=target.get("email"))
        done["kept"] = True
        return NOT_PUT_BACK
    except (ProfileError, OSError):
        return FAILED
    finally:
        if not done.get("kept"):
            store.end()


def _read_real(paths) -> dict:
    from .account import read
    return read(paths)


def known(found) -> bool:
    """Whether an account read is a definite answer (R1): signed out, or an account told apart. A read that broke
    answers {present: None} (codex/account.parse, E1), and an account that cannot be told apart is no answer either."""
    return isinstance(found, dict) and (found.get("present") is False or identity(found) is not None)


def read_answer(read_real, tries=AFTER_TRIES) -> dict:
    """The account read until it gives a definite answer, `tries` reads at most, AFTER_PAUSE seconds apart: the last
    read (R1)."""
    found = read_real()
    for _again in range(max(0, tries - 1)):
        if known(found):
            break
        _sleep(AFTER_PAUSE)
        found = read_real()
    return found


def _put_back(codex_home, put_in, previous, restart) -> bool:
    """The previous sign-in file back in place of `put_in` - the target's copy a switch put there, and only over it -
    through `restart` (the app closed and started) or directly where Codex does not run. Whether the file in place is
    the previous one now. `restart` None: only where Codex does not run."""
    from . import restart as restarts

    def back():
        if _is_in_place(codex_home, put_in):
            authfile.replace(codex_home, previous)
    if restart is not None:
        outcome = restart(back)
    else:
        outcome = None if _app_running() else (restarts.NOT_RUNNING, None)
    if outcome is not None and outcome[0] == restarts.NOT_RUNNING:
        try:
            back()
        except OSError:
            pass
    return _is_in_place(codex_home, previous)


def recover(paths, store, codex_home, *, read_real=None, restart=None) -> str | None:
    """_recover, holding the saved accounts: LOCKED, and nothing settled, where another process's switch is under way -
    its intent is its own. None where no switch was under way."""
    from ..profiles import Locked
    if store.intent() is None:
        return None
    try:
        with store.locked(0):
            return _recover(paths, store, codex_home, read_real=read_real, restart=restart)
    except Locked:
        return LOCKED


def _recover(paths, store, codex_home, *, read_real=None, restart=None) -> str | None:
    """A switch the watcher did not see finish (an intent left behind by a crash): settled once and the intent cleared.
    The account signed in now is read: the target's - SWITCHED. Anything else: only where the sign-in file in place is,
    byte for byte, the target's copy this switch put in - and Codex does not run - the previous profile's copy goes back,
    NOT_SIGNED_IN; a file it did not put there (the switch never got that far, Codex refreshed it, or a person signed in
    since, the capability off meanwhile) is left exactly as it is, LEFT. Nothing writes the sign-in file unless it knows
    what is there now - nor on a read that gives no answer (R1): but for a put-back already decided (step "back"), a
    read that answers nothing leaves the intent as it is, UNVERIFIED, and the next look - one read a look - asks again;
    a switch whose account was not read yet (step "verify") answered "not the target" sets the target aside as the
    switch itself would. Where the previous copy cannot go back yet - Codex runs and may not be restarted now
    (`restart` None, or answering None), or the rename is refused - the intent stays, NOT_PUT_BACK, and the next look
    tries again; at most BACK_TRIES restarts, then only once Codex is closed. None where no switch was under way."""
    from ..profiles import ProfileError
    intent = store.intent()
    if intent is None:
        return None
    read_real = read_real or (lambda: _read_real(paths))
    kept = False
    try:
        try:
            target = store.get(intent.get("to")) if isinstance(intent.get("to"), str) else None
        except ProfileError:
            target = None                                    # deleted since: the intent's own record serves (A-R5)
        to_email = target.get("email") if target is not None else intent.get("to_email")
        put_in = target["auth"] if target is not None else intent.get("put_in")
        step = intent.get("step")
        found = read_real()
        now = identity(found)
        if isinstance(to_email, str) and now is not None and now == to_email.lower():
            if target is not None:
                # A2: what `_switch`'s own success writes - the card's account in use (the newest seen_at) and the
                # candidates' tie-break (used_at) - for a switch settled here, an UNVERIFIED one read at a later look.
                stamp = int(store._clock())
                store.update(intent["to"], used_at=stamp, seen_at=stamp)
            store.mark_switched(to_email)
            return SWITCHED
        if step != BACK and not known(found) and put_in is not None and isinstance(intent.get("from"), str):
            kept = True                                      # R1: no answer, nothing undone - read again next look
            return UNVERIFIED
        if put_in is None or not isinstance(intent.get("from"), str) or not _is_in_place(codex_home, put_in):
            return LEFT
        if step == VERIFY and target is not None:
            store.update(intent["to"], failed_at=int(store._clock()))   # a definite "not the target", as _switch says
        previous = _previous(store, intent)
        tries = intent.get("tries") if isinstance(intent.get("tries"), int) else 0
        made = []

        def counted(between):
            found = restart(between)
            made.extend(() if found is None else [found])
            return found
        hand = counted if restart is not None and tries < BACK_TRIES else None
        if _put_back(codex_home, put_in, previous, hand):
            return NOT_SIGNED_IN
        store.begin(intent["from"], intent["to"], step=BACK, tries=tries + len(made), put_in=put_in, previous=previous,
                    to_email=to_email)
        kept = True
        return NOT_PUT_BACK
    except (ProfileError, OSError):
        return FAILED
    finally:
        if not kept:
            store.end()


def unwind(store, codex_home) -> bool:
    """Before Delete all (v0.6.23 second round R2): whether nothing a switch left waits on the saved accounts any more -
    no intent; or one whose copy is not in Codex's place (nothing of it to undo: the file in place stays); or one whose
    previous sign-in this has just put back, Codex not running (`_put_back` without a restart), the intent then ended.
    False where the switch's copy is in place and Codex runs, or the put-back failed: deleting then would take the only
    copy of the sign-in that worked. An intent that cannot be read, or a Codex home that cannot be told, stops nothing,
    as before."""
    from ..profiles import ProfileError
    intent = store.intent()
    if intent is None or intent.get("damaged") or codex_home is None:
        return True
    put_in = intent.get("put_in")
    try:
        if put_in is None and isinstance(intent.get("to"), str):
            put_in = store.get(intent["to"])["auth"]
        previous = _previous(store, intent) if put_in is not None else None
    except (ProfileError, KeyError, TypeError):
        return True                                          # nothing kept to put back: deleting loses nothing more
    if previous is None or not _is_in_place(codex_home, put_in):
        return True
    if _put_back(codex_home, put_in, previous, None):
        store.end()
        return True
    return False


def _previous(store, intent) -> bytes:
    """The copy a put-back puts in: the intent's own (A-R5), else the previous profile's. ProfileError where neither is."""
    import base64
    from ..profiles import ProfileError
    kept = intent.get("previous")
    if isinstance(kept, str):
        try:
            return authfile.check(base64.b64decode(kept, validate=True))
        except (ValueError, OSError):
            raise ProfileError("the intent's copy cannot be opened") from None
    return store.get(intent["from"])["auth"]


def _is_in_place(codex_home, data) -> bool:
    """Whether the sign-in file at `codex_home` is, byte for byte, `data` - or, `data` a digest (the intent's record of
    the copy put in, profiles.digest), a file of that digest: the one way to know what is there now."""
    from ..profiles import digest
    try:
        found = authfile.read(codex_home)
    except authfile.AuthFileError:
        return False
    return digest(found) == data if isinstance(data, str) else found == data


def _app_running() -> bool:
    """Whether a sign-in file may be under the app's feet: unknown is running, so nothing is written under it."""
    from antigravity_auto_resume_advanced.codex.legacy.pairing import app_running_now
    return app_running_now() is not False
