"""One notification, built once, shown one way: the product's card or today's Windows toast.

v0.6.5 adds a second way to *show* a notification the watcher already raises - the product's
own card beside the notification area (`notice_card.py`, `notice_window.py`). It changes no
wording, no privacy claim, no notification policy and nothing about recovery. This module is
the half that runs off the icon's thread:

    build(event, detail, identity)  the one builder: an engine event -> a Notice
    deliver(notice, ...)            hand it to the card, or raise today's toast
    complete(notice, shown)         how a notice the card took ends: its silent history copy
                                    once the card was seen, else today's toast after all
    Inbox                           hands a Notice from any thread to the icon's thread
    activate(uri, ...)              a card button, done in process: cancel one, open a page, or
                                    (v0.6.12) stop the power action for one batch

**One builder, one set of words.** A `Notice` carries the toast's own content - the exact
arguments `notify.show` has always been given, built by `notify.*_content` - and the card's
view of the same lines. The card's buttons *are* the toast's buttons, as data: (label, URI)
pairs, so "the card offers exactly what the toast offers" is an equality, not a promise. The
card shows the toast's three lines and nothing else, plus the product's name, a status light
and - for a detected interruption - the reason's label, which is a catalog word.

**Exactly one route.** `deliver` either hands the notice to the card, or raises today's toast
exactly as before. The card is chosen only when `notice_presence.card_allowed` says so and the
icon's thread accepted the notice; anything else - the setting off, no icon, Do not disturb,
this app's notifications switched off in Windows, full screen, a locked or remote session, a
screen reader, an icon thread that did not answer - is the toast, byte for byte.

A notice the card took is then ended by its host exactly once, through `complete`: when the
card has been on screen whole, the same toast is raised silently (`SuppressPopup`, no sound: it
goes straight to Windows' notification center, so the history is the same either way); when the
card could not be drawn, or its host went away before it was seen, today's toast is raised
instead. The history copy waits for the card on purpose - raised any earlier, a card that then
failed would leave two copies in the notification center, or none on the screen.

**Nothing here can recover anything.** A card button reaches `activate`, which does in process
what `cli.cmd_activate` does for a toast button: the URI is parsed by the same two parsers, a
page must be one of the window's own, and the only change it can make is to *cancel* one exact
interruption through the control layer, with the actor the toast has always used ("toast") - or, since
v0.6.12, to stop the power action for the one batch its nonce names, which only keeps this PC on.
"""
from __future__ import annotations

from dataclasses import dataclass, replace
import re
import time

from . import demo, failures, l10n, notice_kinds, notice_presence, notify, reasons, settings
from .notice_inbox import Inbox  # noqa: F401  (moved in v0.6.23; read here as `notifier.Inbox`)

# The setting that turns the card off (settings.py, the "windows" group, default on).
CARD_SETTING = "notification_card"

# What each kind of notice is called and which brand status light it wears. The light is the
# brand's own vocabulary (brand.STATUS_FILL); only the card draws it, the toast has none.
NOTICE_STATUS = {
    "interruption": "waiting",      # detected, and it will be recovered
    "starting": "recovering",       # a continuation is being sent now
    "resumed": "monitoring",        # delivery proven: running again
    "failed": "failed",             # the attempt did not go through
    "unknown": "attention",         # it may have gone through; nothing is resent
    "stopped": "attention",         # recovery stopped for good
    "cancelled": "paused",          # a person switched it off
    "needs_you": "attention",       # v0.6.11: it needs a person, and is never resumed
    "after_sleep": "attention",     # v0.6.11: what fell due during a long sleep waits for a person (v0.6.20: attention, as every header)
    "memory_warning": "attention",  # v0.6.11: the watcher uses more memory than the guard allows
    "memory_stopped": "attention",  # v0.6.11: and stopped for it
    "demo": "waiting",              # v0.6.11: Show me what happens - made-up words, inert buttons
    "near_limit": "attention",      # v0.6.16-beta.3: the advanced edition's usage meter at a warning (issue #29)
    # v0.6.16: and its forced stop's three (notify.NEAR_LIMIT_KINDS), each a kind of its own, so each can be kept on
    # screen until clicked apart from the warning (notice_kinds: the advanced edition registers all four).
    "near_limit_not_stopped": "attention",
    "near_limit_press_resume": "attention",
    "near_limit_not_continued": "attention",
    "update_offered": "attention",  # v0.6.18: the advanced edition's weekly update check offers a newer version
    "restart_gave_up": "attention",  # v0.6.19: the advanced edition's crash restart left the watcher stopped
    "account_changed": "paused",    # v0.6.20: the advanced edition saw another account signed in; what waited, waits
    "accounts_exhausted": "paused",  # v0.6.22: its automatic switch found every saved account at its limit
    "python_returned": "paused",  # v0.6.23: the watcher went back to the bundled Python by itself
    "model_switched": "monitoring",  # continuation went on another model
    "model_mismatch": "attention",   # answer came back on another model than asked for
}
# v0.6.12: the power action after usage-limit recoveries (runtime/afterwork.py), whose kinds are words of
# its own (domain/power_vocabulary.PowerNotice). Its notices are raised whatever the notification switches
# say (runtime/app.py, Q8).
POWER_STATUS = {
    "power_grace": "attention",     # this PC goes to sleep, hibernates or shuts down at a time, unless stopped
    "power_now": "attention",       # and it does so now
    "power_failed": "failed",       # Windows did not do it
    "power_not_met": "attention",   # a Once ended without it: not every recovery ended as chosen
    "power_stopped": "paused",      # a person stopped it for this batch
}
STATUS = {**NOTICE_STATUS, **POWER_STATUS}
POWER_EVENTS = tuple(POWER_STATUS)
PROBES = ("notification_state", "notification_mode", "app_notifications", "screen_reader",
          "remote_session", "session_locked")


@dataclass(frozen=True)
class Notice:
    """One notification as data. Built by `build` or `build_cancelled`, never by a surface.

    `title`, `line` and `origin` are the toast's three lines in the order Windows draws them;
    `chip` is the reason's catalog label (a detected interruption only) and `chip_tone` its
    colour token; `actions` are the toast's buttons, (label, URI) pairs; `content` is the toast
    itself - the arguments `notify.show` receives - as sorted (name, value) pairs; `key` is the
    exact conversation id, so a newer card for the same conversation replaces the older one;
    `click` (v0.6.16) is where a click on the notice itself goes - the card's face, the toast's body
    (its `launch`) - as click_uri decided it, or "" for nowhere; `stays` (v0.6.16) is whether it stays on
    screen until clicked, its kind being one a person chose (notice_kinds).
    """
    kind: str
    status: str
    title: str
    line: str
    origin: str
    chip: str | None
    chip_tone: str | None
    actions: tuple
    content: tuple
    locale: str
    key: str | None = None
    click: str = ""
    stays: bool = False

    def toast_content(self) -> dict:
        """The toast, as `notify.show_content` takes it."""
        content = {}
        for name, value in self.content:
            if name == "extra":
                value = list(value)
            elif name == "more":
                value = [tuple(pair) for pair in value]
            content[name] = value
        return content


def _frozen(content: dict) -> tuple:
    frozen = []
    for name in sorted(content):
        value = content[name]
        if name == "extra":
            value = tuple(value)
        elif name == "more":
            value = tuple(tuple(pair) for pair in value)
        frozen.append((name, value))
    return tuple(frozen)


def toast_actions(content: dict) -> tuple:
    """The buttons a toast with this content shows, as `notify._toast_xml` lays them out."""
    button, uri = content.get("button"), content.get("uri")
    pairs = ([(button, uri)] if button and uri else []) + [
        (label, target) for label, target in content.get("more") or () if label and target]
    return tuple(tuple(pair) for pair in pairs[:notify.MAX_TOAST_ACTIONS])


def _notice(kind, content, *, key, chip=None, chip_tone=None, line=None) -> Notice:
    extra = list(content.get("extra") or ())
    return Notice(kind=kind, status=STATUS[kind], title=content["title"],
                  line=line if line is not None else (extra[0] if extra else ""),
                  origin=content["body"], chip=chip, chip_tone=chip_tone,
                  actions=toast_actions(content), content=_frozen(content),
                  locale=l10n.current(), key=key)


# ------------------------------------------------------------- a click on the notice itself
# v0.6.16 (the owner: "팝업을 클릭하면 무언가가 이미 있나? 없다면 만들어줘"). Until then a click on a card's face only put it
# away, and a click on a toast's body did nothing of ours. Now both go where the notice is about, and click_uri below is
# the one place that says where. Three destinations, the setting's values: the notice's own Dashboard page (the
# default, and the only one while the in-app chat is off); the conversation's chat here (v0.6.19's in-app chat,
# notify.chat_uri); and Codex itself at that conversation (notify.codex_thread_uri). The setting is offered - in the
# advanced edition's chat card alone (settings.DASHBOARD_ONLY) - and read only while the chat is on, which the watcher
# learns from the edition's plug (runtime/app.py, `_chat`): with the chat off, or in the standard edition, every click
# opens the page.
CLICK_SETTING = "notice_click"
CLICK_DESTINATIONS = settings.NOTICE_CLICKS
DEFAULT_CLICK = settings.FIELDS[CLICK_SETTING][0]
# The page a notice with no Open button is about: a continuation being sent is still on Pending; how one ended -
# resumed, failed, uncertain, stopped for good, cancelled - is on History. A notice with an Open button is about the
# page that button opens.
BODY_PAGES = {"starting": "pending", "resumed": "history", "failed": "history", "unknown": "history",
              "stopped": "history", "cancelled": "history", "power_stopped": "settings"}


def click_destination(values, chat=False) -> str:
    """Where a click on a notice goes under these settings: CLICK_SETTING's value while the chat is on (`chat`, True
    only where the edition's plug says so), else the page. Anything unknown is the page."""
    values = values if isinstance(values, dict) else {}
    chosen = values.get(CLICK_SETTING) if chat is True else DEFAULT_CLICK
    return chosen if chosen in CLICK_DESTINATIONS else DEFAULT_CLICK


def notice_page(kind, actions) -> str:
    """The Dashboard page a notice is about: its Open button's page, else BODY_PAGES', else the Overview."""
    for _label, uri in actions or ():
        page = notify.parse_open_uri(uri)
        if page is not None:
            return page
    return BODY_PAGES.get(kind, "overview")


def click_uri(kind, actions, key, destination=DEFAULT_CLICK) -> str:
    """THE place a click on a notice's face or body is sent: one URI, which `activate` (the card) and Windows (the
    toast's `launch`) both open. `key` is the conversation's id, or None for a notice about no conversation, which
    always opens its page."""
    if destination == "codex":
        link = notify.codex_thread_uri(key)
        if link is not None:
            return link
    if destination == "chat":
        link = notify.chat_uri(key)               # v0.6.19: that conversation's chat here, where key is one
        if link is not None:
            return link
    return notify.open_uri(notice_page(kind, actions))


def _with_click(notice, destination=DEFAULT_CLICK, stay=()):
    """The notice with its click decided, and the toast's body sent there too (its `launch`); and whether it stays
    until clicked - its kind among `stay`, the ids a person chose (notice_kinds) - which the toast carries too."""
    if notice is None:
        return None
    click = click_uri(notice.kind, notice.actions, notice.key, destination)
    stays = notice_kinds.stays(notice.kind, {notice_kinds.FIELD: list(stay or ())})
    content = dict(notice.toast_content(), launch=click)
    if stays:
        content["stays"] = True
    return replace(notice, click=click, stays=stays, content=_frozen(content))


def build(event, detail, identity=None, *, sound=False, destination=DEFAULT_CLICK, stay=()):
    """The Notice for one engine event, or None for an event that is never announced; a click on it goes to
    `destination` (click_destination of the settings), as click_uri decides, and it stays on screen until clicked
    when its kind is among `stay` (notice_kinds.chosen of the settings)."""
    return _with_click(_build(event, detail, identity, sound=sound), destination, stay)


def _build(event, detail, identity=None, *, sound=False):
    """The Notice for one engine event, or None for an event that is never announced.

    The same mapping `app.App._notifier` has made since v0.6.0, event for event, now in one
    place: an interruption, a continuation starting, a result (proven, failed or uncertain)
    and a stop. `identity` is the display labels the source found for the conversation, or
    None; the exact thread id is always the one in `detail`.
    """
    detail = detail if isinstance(detail, dict) else {}
    thread_id = detail.get("thread_id")
    state = detail.get("state")
    if event == "interruption":
        category = detail.get("category") or "usage_limit"
        hold = detail.get("hold")
        content = notify.scheduled_content(thread_id, detail.get("interruption_id"),
                                           detail.get("reset_at"), category, identity, hold=hold)
        # The card names the reason in its chip, so its line is the sentence without the label
        # the toast has to put in front of it. Both are words the toast already says.
        line = (notify.held_message(hold) if hold is not None
                else None if category == "usage_limit" else l10n.message("toast_transient"))
        chip = l10n.text(reasons.label_key(category), l10n.current())
        return _notice("interruption", content, key=thread_id, chip=chip, chip_tone="waiting", line=line)
    if event == "objection":
        # v0.6.11: the objection window. An interruption's notice in every other way - its chip,
        # its light, its two buttons - saying when the continuation goes unless it is stopped.
        category = detail.get("category") or "usage_limit"
        until = detail.get("until")
        content = notify.objection_content(thread_id, detail.get("interruption_id"), until, category,
                                           identity)
        chip = l10n.text(reasons.label_key(category), l10n.current())
        return _notice("interruption", content, key=thread_id, chip=chip, chip_tone="waiting",
                       line=notify.objection_message(until))
    if event == "starting":
        return _notice("starting", notify.starting_content(thread_id, identity,
                                                           task_changed=detail.get("task_changed") is True),
                       key=thread_id)
    if event == "result":
        if state in ("turn_started", "resumed"):
            return _notice("resumed", notify.resumed_content(thread_id, identity), key=thread_id)
        # A failed attempt is final, and an uncertain submission is never resent: neither is
        # ever described as something that will be retried.
        certain = state != "submission_unknown"
        return _notice("failed" if certain else "unknown",
                       notify.attempt_failed_content(thread_id, identity, certain=certain), key=thread_id)
    if event == "needs_you":
        # v0.6.11: a conversation that needs a person (needsyou.py). Its chip says what kind, its line
        # the one next step, and its one button opens Settings; `sound` is the person's choice.
        kind = detail.get("category")
        minutes = detail.get("minutes")
        content = notify.needs_you_content(thread_id, kind, identity, minutes=minutes, sound=sound is True)
        return _notice("needs_you", content, key=thread_id, chip=notify.needs_you_label(kind),
                       chip_tone="attention", line=notify.needs_you_message(kind, minutes))
    if event == "after_sleep":
        # v0.6.11: what fell due while this PC slept long waits for a person (power.py). About no one
        # conversation, so it has no key and replaces no card; its one button opens Pending.
        return _notice("after_sleep", notify.after_sleep_content(detail.get("slept"), detail.get("count")),
                       key=None)
    if event in ("memory_warning", "memory_stopped"):
        # v0.6.11: the memory guard (memguard.py). About the watcher, not a conversation, so it has no
        # key and replaces no card; its one button opens a page of the Dashboard.
        return _notice(event, notify.memory_content(event, detail.get("used"), detail.get("limit")), key=None)
    if event == "near_limit":
        # v0.6.16-beta.3 (issue #29): the advanced edition's usage meter reached a warning. About a usage window,
        # not a conversation, so it has no key and replaces no card; its one button opens the Dashboard. From v0.6.16
        # the forced stop's notices (a `kind` of notify.NEAR_LIMIT_KINDS) are notices of their own kinds.
        said = detail.get("kind")
        return _notice("near_limit_" + said if said in notify.NEAR_LIMIT_KINDS else "near_limit",
                       notify.near_limit_content(detail.get("minutes"), detail.get("percent"),
                                                 detail.get("reset_at"), said, bucket=detail.get("bucket")), key=None)
    if event == "update_offered":
        # v0.6.18: the advanced edition's weekly update check found a newer version. About this installation: no key, no card
        # replaced; its button opens Diagnostics, where an update is installed. A version not of a release's shape says nothing.
        content = notify.update_offered_content(detail.get("version"), detail.get("prerelease") is True)
        return None if content is None else _notice("update_offered", content, key=None)
    if event == "restart_gave_up":
        # v0.6.19: the advanced edition's crash restart started the watcher three times in an hour and left it stopped. About
        # this installation: no key, no card replaced; its button opens the Overview, where the watcher is started again.
        return _notice("restart_gave_up", notify.restart_gave_up_content(), key=None)
    if event in ("account_changed", "accounts_exhausted"):
        # v0.6.20: the advanced edition's account switch saw another Codex account signed in, and held what waited for a usage
        # limit - or (v0.6.22) its automatic switch found every saved account at its limit. About this PC: no key, one button, Pending.
        return _notice(event, _account_changed_content(detail.get("count"), event, detail.get("why")), key=None)
    if event in ("python_returned", "model_switched", "model_mismatch"):
        return _notice(event, detail["content"], key=None)
    if event in POWER_EVENTS:
        # v0.6.12: the power action (runtime/afterwork.py). About this PC, not a conversation, so it has
        # no key and replaces no card. Only the countdown's has a stop button, named by its batch (A28).
        return _notice(event, notify.power_content(event, detail), key=None)
    if event == "stopped":
        if detail.get("reason") in notify.NOT_RESUMED:
            # 2026-10-22: born stopped because the person took the conversation over, or its recovery was cancelled
            # (notify.not_resumed_content) - nothing gave up, so it is not said as a stop. The card names the new
            # failure's reason in its chip and the sentence on its line, as a held interruption's does.
            category = detail.get("category") or "usage_limit"
            content = notify.not_resumed_content(thread_id, identity, reason=detail["reason"], category=category)
            chip = l10n.text(reasons.label_key(category), l10n.current())
            return _notice("stopped", content, key=thread_id, chip=chip, chip_tone="attention",
                           line=notify.not_resumed_message(detail["reason"]))
        reason = ("no_progress" if state == "no_progress_exhausted"
                  else "time" if detail.get("reason") == "chain_time_cap"
                  else "attempts" if state == "retry_budget_exhausted" else None)
        return _notice("stopped", notify.stopped_content(thread_id, identity, reason=reason), key=thread_id)
    return None


def build_demo(now) -> Notice:
    """Show me what happens (v0.6.11): an interruption's card, built by `build` from the made-up task
    of demo.py, its title saying Demo and every button's URI empty - drawn as a button, doing nothing
    (`activate` ignores it). Its content is none: a demo is never a toast (`complete`, `show_demo`), and a click on
    it opens nothing either (v0.6.16): it only goes, as a click always made a card go."""
    notice = build("interruption", demo.detail(now),
                   {"name": l10n.text("demo.conversation", l10n.current())})
    return replace(notice, kind="demo", status=STATUS["demo"], key=None, content=(), click="",
                   title=l10n.text("demo.card_title", l10n.current(), title=notice.title),
                   actions=tuple((label, "") for label, _uri in notice.actions))


def show_demo(notice, *, inbox=None, setting=True, probe=None) -> bool:
    """Hand a demo card to the card host when a card may be shown now, as `deliver` decides it - and
    otherwise nothing: never a toast, so nothing made up reaches Windows' notification center."""
    if setting is not True or inbox is None or not inbox.attached:
        return False
    try:
        answers = dict((probe or _presence)() or {})
    except Exception:
        answers = {}
    if not notice_presence.card_allowed(setting=True, tray_present=True,
                                        **{name: answers.get(name) for name in PROBES}):
        return False
    return inbox.post(notice)


def build_power_stopped(stay=()) -> Notice:
    """What a power action's stop button says afterwards, from a card or a toast (v0.6.12)."""
    return _with_click(_notice("power_stopped", notify.power_content("power_stopped", {}), key=None), stay=stay)


def build_cancelled(thread_id, stay=()) -> Notice:
    """What a cancel from a notification button says afterwards, as `notify.cancelled` does."""
    return _with_click(_notice("cancelled", notify.cancelled_content(thread_id), key=thread_id), stay=stay)


# ------------------------------------------------------------- Open Codex (v0.6.18, an edition's)
# The standard edition's buttons cancel one interruption or open one page of the Dashboard (A28). An edition may ask
# that a notice about one conversation open Codex at it - the Codex app's own link to it (notify.codex_thread_uri), which
# only shows a conversation - through what its plug adds to the icon's surface (runtime/app.py reads it); the standard
# edition never asks, so its notices are exactly as before. Since v0.6.20 that is not a button of its own (the owner,
# 2026-10-28: a white button under the text was awkward): the notice itself is the target - the card's face, the
# toast's body - which is where a click on a notice has always gone (click_uri), now sent to Codex.
def with_open_codex(notice, on=False):
    """`notice` with a click that opens Codex at its conversation, when `on` is True and it is about one conversation -
    its key that conversation's id, a UUID (notify.codex_thread_uri): the card's face and the toast's body (`launch`)
    go to that link, and the buttons stay as they were (the Cancel button alone carries the decision, below). A click
    the in-app chat's setting sent elsewhere stays: where the chat is on and the setting chose the chat or Codex,
    `click_uri` decided it already; only the notice that would open its Dashboard page - the setting's default -
    opens Codex instead. `notice` itself otherwise, and for anything that is not a Notice."""
    if on is not True or not isinstance(notice, Notice):
        return notice
    link = notify.codex_thread_uri(notice.key)
    if link is None:
        return notice
    content = notice.toast_content()
    # The cancel button carries the decision, for the notice its press raises from Windows' toast (notify.py).
    if content.get("uri"):
        content["uri"] = notify.with_open_codex_flag(content["uri"])
    click = notice.click
    if click in ("", notify.open_uri(notice_page(notice.kind, notice.actions))):
        click = link
        content["launch"] = link
    return replace(notice, click=click, actions=toast_actions(content), content=_frozen(content))


def _presence() -> dict:
    """What Windows says now, asked about the identity the toast is raised under."""
    return notice_presence.snapshot(notify.aumid())


def told(notice, detail, opened=None, at=None) -> dict:
    """What the edition's plug is told of `notice` at P20 (v0.6.19): its kind; its failure category, where it has one
    (an interruption's, usage_limit when it names none, as `build` reads it), else None; its record's 1-based place in
    Pending as core lists it (store.pending, oldest first) - read from `opened()`, a store of its own closed after, and
    only for a notice about one record - else None; and when. Closed words and numbers only: never a label, an id, a
    path or a word of the notice."""
    detail = detail if isinstance(detail, dict) else {}
    category = detail.get("category") or ("usage_limit" if notice.kind == "interruption" else None)
    key, thread = detail.get("interruption_id"), detail.get("thread_id")
    index = None
    if opened is not None and (key or thread):
        try:
            store = opened()
            try:
                pending = store.pending()
            finally:
                store.close()
            for place, record in enumerate(pending, start=1):
                if (record.get("interruption_id") == key) if key else (record.get("thread_id") == thread):
                    index = place
                    break
        except Exception:
            index = None
    return {"kind": notice.kind, "category": category if category in failures.CATEGORIES else None,
            "alias_index": index, "at": time.time() if at is None else at}


def deliver(notice, *, inbox=None, setting=True, probe=None, show=None):
    """Show one notice by exactly one route. Returns (route, shown): route "card" or "toast".

    Card: the host accepted it (`shown` is True) and will end it with `complete` - the silent
    history copy once the card has been seen, or today's toast if it never could be. Toast:
    today's toast, exactly as `notify` has always raised it. The presence probes are only read
    when the card is possible at all. Called on the notifications thread, never on the tick path
    and never on the icon's thread (raising a toast runs PowerShell). `show` is notify.show_content
    unless given, looked up when called: a default bound at import kept the real toast past a test's
    patch of notify.show_content, and test runs raised real toasts under the product's identity.
    """
    show = notify.show_content if show is None else show
    allowed = False
    # A notice with a sound of its own (v0.6.11, a needs-you notice a person asked to hear) is Windows'
    # toast: the card makes no sound, and the sound is the toast's own audio element (notify.py).
    if setting is True and inbox is not None and inbox.attached and not sounds(notice):
        try:
            answers = dict((probe or _presence)() or {})
        except Exception:
            answers = {}
        allowed = notice_presence.card_allowed(setting=True, tray_present=True,
                                               **{name: answers.get(name) for name in PROBES})
    if allowed and inbox.post(notice):
        return "card", True
    return "toast", bool(show(notice.toast_content()))


def sounds(notice) -> bool:
    """Whether a notice carries a sound of its own - only a needs-you notice, only when chosen."""
    return dict(getattr(notice, "content", ()) or ()).get("sound") is True


def complete(notice, card_shown, *, show=None) -> bool:
    """End a notice the card took, once its host knows how it went. Called once per notice.

    `card_shown` True: the card was on screen whole (or was clicked, or a newer card about the
    same conversation took its place) - the same toast is raised silently, for Windows'
    notification center only. Anything else: the card could not be drawn, had no room, or its
    host went away before it was seen - today's toast is raised instead, exactly as the toast
    route raises it. Either way the notification center ends up with the notice once. Runs
    PowerShell: a worker thread's job. `show`, as `deliver`'s, is looked up when called.
    """
    show = notify.show_content if show is None else show
    if notice.kind == "demo":
        return False                       # made up: no history copy, and no toast in its place
    content = notice.toast_content()
    if card_shown is True:
        return bool(show(content, silent=True))
    return bool(show(content))


# ------------------------------------------------------------------------- the buttons
def activate(uri, *, control=None, open_dashboard=None, announce=None, log=None, open_link=None, stay=(),
             open_chat=None) -> str:
    """Do what a card button's URI asks, in process. Returns what happened, as one word.

    "opened" / "not_installed"  an open URI: `open_dashboard(page)` for one of the window's pages
    "opened" / "not_opened"     (v0.6.16) the Codex app's link to one conversation (notify.codex_thread_uri), the
                                destination a click on a notice may have: `open_link(link)`, Windows' URL handler -
                                or (v0.6.19) the chat at one conversation (notify.chat_uri): `open_chat(thread)`
    "cancelled"                  a cancel URI: that one interruption, through the control layer
    "already_finished"           (v0.6.18) a cancel URI whose recovery had finished: nothing changed, nothing said
    "stopped"                    a power-stop URI (v0.6.12): the power action stopped for its batch
    "refused" / "failed"         the control layer said no (a coded refusal) or broke
    "ignored"                    anything else, including every malformed URI

    Called on a worker thread by the card's host: cancelling may wait for a busy store. After a
    cancel, `announce(notice)` is given the notice `notify.cancelled` would have raised.

    Every press leaves exactly one line through `log`, as the toast's buttons do (cli.cmd_activate):
    which conversation was cancelled from a card, or why nothing was - a refusal's code or an
    exception's type, never its text. The card retires either way, so the log is the only record.
    """
    def say(line):
        if log is not None:
            try:
                log(line)
            except Exception:
                pass                        # a log that cannot be written changes nothing a press does

    thread_id = notify.parse_codex_thread_uri(uri)
    if thread_id is not None:
        try:
            opened = open_link is not None and open_link(notify.codex_thread_uri(thread_id)) is True
        except Exception as exc:
            say("notification card: opening Codex failed (%s)" % type(exc).__name__)
            return "failed"
        say("thread %s: Codex opened from a notification card" % thread_id if opened
            else "notification card: Codex could not be opened")
        return "opened" if opened else "not_opened"
    chat_thread = notify.parse_chat_uri(uri)
    if chat_thread is not None:
        try:
            opened = open_chat is not None and open_chat(chat_thread) is True
        except Exception as exc:
            say("notification card: opening the chat failed (%s)" % type(exc).__name__)
            return "failed"
        say("thread %s: the chat opened from a notification card" % chat_thread if opened
            else "notification card: the chat could not be opened")
        return "opened" if opened else "not_opened"
    page = notify.parse_open_uri(uri)
    if page is not None:
        if open_dashboard is None:
            say("notification card: the Dashboard is not installed here")
            return "not_installed"
        try:
            opened = open_dashboard(page)
        except Exception as exc:
            say("notification card: opening the Dashboard failed (%s)" % type(exc).__name__)
            return "failed"
        say("dashboard opened from a notification card" if opened
            else "notification card: the Dashboard is not installed here")
        return "opened" if opened else "not_installed"
    nonce = notify.parse_power_stop_uri(uri)
    if nonce is not None:
        return _power_stop(nonce, control, announce, say, stay)
    interruption_id = notify.parse_cancel_uri(uri)
    if interruption_id is None or control is None:
        say("notification card: a button was ignored (%s)" % ("malformed or unsupported URI"
                                                               if interruption_id is None else "no control layer"))
        return "ignored"
    try:
        result = control.cancel_interruption(interruption_id, actor="toast")
    except Exception as exc:
        code = getattr(exc, "code", None)
        if isinstance(code, str) and code:
            # The control layer's codes are identifiers; anything else is not written out.
            say("notification card: the cancel was refused (%s)"
                % (code if re.fullmatch(r"[a-z][a-z0-9_]{0,47}", code) else "unrecognised code"))
            return "refused"
        say("notification card: the cancel failed (%s)" % type(exc).__name__)
        return "failed"
    thread_id = (result or {}).get("thread_id")
    if (result or {}).get("changed", True) is False:
        # v0.6.18: a stale notice's Cancel on a recovery that has finished since - nothing is announced, since the
        # notice it would raise says the recovery was cancelled, which is not true.
        say("thread %s: a notification card's cancel changed nothing; it had already finished" % thread_id)
        return "already_finished"
    say("thread %s: cancelled from a notification card" % thread_id)
    if announce is not None and thread_id:
        try:
            announce(build_cancelled(thread_id, stay))
        except Exception:
            pass
    return "cancelled"


def _power_stop(nonce, control, announce, say, stay=()) -> str:
    """A power action's stop button (v0.6.12, the A28 amendment), from a card or a toast - the toast's
    `activate` (commands/watcher.py) comes here too, so the press does one thing on either route.

    "stopped": the stop is written for the batch the nonce names, and the watcher ends that batch
    skipped at its next look, whatever its countdown is doing; `announce` is given the notice that says
    the PC stays on. "ignored": a nonce of a batch that is over, or no control layer. "refused" /
    "failed": the control layer said no, or broke. One line in the log either way, never a nonce."""
    if control is None:
        say("notification: a power action's stop was ignored (no control layer)")
        return "ignored"
    try:
        result = control.stop_power_countdown(nonce, actor="toast")
    except Exception as exc:
        code = getattr(exc, "code", None)
        if isinstance(code, str) and code:
            say("notification: the power action's stop was refused (%s)"
                % (code if re.fullmatch(r"[a-z][a-z0-9_]{0,47}", code) else "unrecognised code"))
            return "refused"
        say("notification: the power action's stop failed (%s)" % type(exc).__name__)
        return "failed"
    if result != "stopped":
        say("notification: a power action's stop named a batch that is over; nothing changed")
        return "ignored"
    say("power action stopped from a notification; this PC stays on this time")
    if announce is not None:
        try:
            announce(build_power_stopped(stay))
        except Exception:
            pass
    return "stopped"


def _account_changed_content(count, event="account_changed", why=None) -> dict:
    """v0.6.20: another Codex account signed in, how many recoveries wait for a person, Open Dashboard at Pending. v0.6.22:
    or every saved account at its limit (accounts_exhausted) - or, `why` "not_finished", a switch that did not finish."""
    if event == "accounts_exhausted":
        title, body = (("toast_switch_not_finished", "toast_switch_not_finished_body") if why == "not_finished"
                       else ("toast_accounts_exhausted", "toast_accounts_exhausted_body"))
        return notify._content(l10n.message(title), l10n.message(body),
                               more=[(l10n.message("toast_button_open"), notify.open_uri("pending"))])
    try:
        waiting = max(1, int(count))
    except (TypeError, ValueError, OverflowError):
        waiting = 1
    return notify._content(l10n.message("toast_account_changed"), l10n.message("toast_after_sleep_next"),
                           extra=[l10n.message("toast_account_changed_count").replace("{n}", str(waiting))],
                           more=[(l10n.message("toast_button_open"), notify.open_uri("pending"))])
