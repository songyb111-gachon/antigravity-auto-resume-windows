"""Read-only reasons why the watcher did or did not take up recent Desktop stops.

The Desktop reader supplies each stop and its refusal reason. The engine supplies the
remaining policy reasons, with matching records from the same Desktop home. Conversation
identifiers in the result are aliases local to this report.

Read only, everywhere: nothing is written, sent or started, and no process is asked anything.
Content-free: no title, message or prompt goes into the result; another home is a number, never its folder.
"""
from __future__ import annotations

import time

from . import l10n, notice_presence, notify, settings as settings_module
from .antigravity import AntigravitySource, paths as desktop
from .domain.errors import HistoryNotYet
from .runtime.homes import desktop_home
from .diagnostics import Redactor
from .domain import skips
from .domain.pools import KNOWN_POOLS
from .engine import Engine

# How far back conversations are looked at, how many of them at most (the newest), the longest the check may take
# explaining them - well under the Dashboard's wait for a bridge answer (gui/Dashboard.cs, 30 s) - and the most
# skip lines shown.
HOURS = 72
NEWEST = 200
SECONDS = 10.0
SKIP_LINES = 20
# The windows of a usage reading the check names, by their length in minutes.
FIVE_HOURS, WEEK = 300, 10080
# The summary's reasons, most likely first, where a check sees more than one.
FIRST = (skips.RECOVERY_OFF, "watcher_stopped", skips.CONVERSATION_OFF, skips.CATEGORY_OFF,
         skips.BEFORE_WINDOW, skips.OTHER_KIND, skips.CONTINUED_ELSEWHERE, skips.UNKNOWN_CONVERSATION,
         skips.INTERRUPTED_APP_RESUMES, skips.CONVERSATION_NOT_IDLE, skips.NOT_FULLY_IDLE,
         skips.BACKGROUND_TASKS, skips.TERMINATION_NOT_ERROR, skips.PROJECTION_STALE,
         skips.NOT_RECOVERED, skips.NEWER_TURN)


def _presence():
    """How a notice reaches the person now: card or toast, Do not disturb, this app's notifications - each
    None when Windows cannot say (notice_presence.snapshot, read only)."""
    found = notice_presence.snapshot(notify.aumid())
    mode, allowed = found.get("notification_mode"), found.get("app_notifications")
    card = notice_presence.card_allowed(setting=True, tray_present=True, **found)
    return {"route": "card" if card else "toast",
            "do_not_disturb": None if type(mode) is not int else mode != notice_presence.MODE_UNRESTRICTED,
            "app_allowed": None if type(allowed) is not int else allowed == notice_presence.APP_ENABLED}


def _ago(seconds, locale):
    if seconds is None:
        return l10n.text("check.never", locale)
    seconds = max(0, int(seconds))
    if seconds < 3600:
        return l10n.text("check.ago_minutes", locale, n=str(seconds // 60))
    if seconds < 2 * 86400:
        return l10n.text("check.ago_hours", locale, n=str(seconds // 3600))
    return l10n.text("check.ago_days", locale, n=str(seconds // 86400))


def _within(seconds, locale):
    seconds = max(0, int(seconds))
    if seconds < 3600:
        return l10n.text("check.in_minutes", locale, n=str(seconds // 60))
    return l10n.text("check.in_hours", locale, n=str(seconds // 3600))


def _reason(code, kind, locale):
    """A reason's words; its kind word, where it has one, after them."""
    key = "check.reason." + code
    if key not in l10n.catalog(locale):
        return code
    words = l10n.text(key, locale)
    return words + " (" + kind + ")" if kind else words


def _usage(status, now):
    """The last quota reading, each of Antigravity's two pools on its own: one's share or reset says nothing of the other's."""
    usage = ((status or {}).get("watcher") or {}).get("usage")
    if not isinstance(usage, dict) or not isinstance(usage.get("windows"), list):
        return {"read": False, "read_at": None, "pools": []}
    found = {"read": True, "read_at": usage.get("read_at"), "pools": []}
    for pool in KNOWN_POOLS:
        said, resets = {"pool": pool, "five_hour": None, "weekly": None, "reset_at": None}, []
        for window in usage["windows"]:
            if not isinstance(window, dict) or window.get("bucket") != pool:
                continue
            minutes, used = window.get("window_minutes"), window.get("used_percent")
            name = "five_hour" if minutes == FIVE_HOURS else "weekly" if minutes == WEEK else None
            if name and said[name] is None and type(used) in (int, float):
                said[name] = used
            if type(window.get("reset_at")) in (int, float) and window["reset_at"] > now:
                resets.append(window["reset_at"])
        said["reset_at"] = min(resets) if resets else None
        if said["five_hour"] is not None or said["weekly"] is not None:
            found["pools"].append(said)
    return found


def _skip_lines(control, redact):
    """The watcher's last skip lines (logbook.skipped, and the two lines beside them), redacted."""
    try:
        found = control.search_logs("not taken up", limit=SKIP_LINES)["lines"]
        found += control.search_logs("automatic recovery is off", limit=3)["lines"]
    except Exception:
        return []
    lines = sorted(found, key=lambda line: line["at"])[-SKIP_LINES:]
    return [redact.text("%s %s" % (line["at"], line["text"])) for line in lines]


def _conversations(control, sources, engine_for, now, redact):
    """Part 1 and part 2 for every home: each recent conversation's latest turn, and for one the failure
    scan brings, the engine's own remaining reasons and the records it already has of that turn."""
    found, homes, left = [], [], {"conversations": 0, "unchecked": 0}
    deadline = time.monotonic() + SECONDS
    with control._open() as store:
        stored = store.settings()
        records = store.all_records()
        for label, source in sources:
            home = {"home": label, "state_written": None, "history_written": None, "current": False,
                    "readable": True, "cloud_tasks": None}
            try:
                if isinstance(source, AntigravitySource):
                    home["history_written"] = desktop.assert_safe_read_path(desktop.summaries_db(source.home)).stat().st_mtime
                else:
                    home.update(source.written())
                    home["cloud_tasks"] = source.cloud_tasks()
            except Exception:
                home["readable"] = False
            homes.append(home)
            engine = engine_for(store, source)
            since = engine.detection_since(stored)
            try:
                if isinstance(source, AntigravitySource):
                    read = source.diagnostic_turns(since, now - HOURS * 3600, newest=NEWEST, deadline=deadline)
                else:
                    read = source.passed_over(since, now - HOURS * 3600, every_status=True, newest=NEWEST,
                                              deadline=deadline)
            except HistoryNotYet:
                continue        # v0.6.26 final: a fresh home, read and holding nothing yet - its history written "never"
            except Exception:
                home["readable"] = False
                continue
            if read.get("unreadable"):
                home["readable"] = False
            left["conversations"] += read["more"]
            left["unchecked"] += read["unchecked"]
            for entry in read["passed"]:
                row = {"thread": redact.alias(entry["thread_id"], "thread"), "home": label,
                       "status": entry["status"], "category": entry["category"],
                       "completed_at": entry["completed_at"], "reason": entry["reason"], "kind": entry["kind"],
                       "turns_under": redact.alias(entry["turns_id"], "thread") if entry["turns_id"] else None,
                       "brought": entry["status"] == "failed" and entry["reason"] is None,
                       "remaining": [], "records": []}
                row["records"] = [record["state"] for record in records
                                  if record["thread_id"] == entry["thread_id"]
                                  and record["turn_id"] == entry["turn_id"]
                                  and record.get("home_key", "") == engine.home_key]
                if row["brought"]:
                    if not stored["enabled"] or engine.managed.disable_auto_resume:
                        row["remaining"].append(skips.RECOVERY_OFF)
                    why = engine.not_taken_up(entry)
                    if why is not None:
                        row["remaining"].append(why[0])
                found.append(row)
    written = [home["history_written"] for home in homes if home["history_written"] is not None]
    for home in homes:
        home["current"] = bool(written) and home["history_written"] == max(written)
    found.sort(key=lambda row: row["completed_at"] or 0)
    return found, homes, stored, left


def _summary(rows, watcher_running, cloud):
    """The most likely reason, as a code: of the latest failed turn the check saw, else of none."""
    failed = [row for row in rows if row["status"] == "failed"]
    if not failed:
        return "cloud" if cloud else "nothing"
    latest = failed[-1]
    if latest["records"]:
        return "taken"
    reasons = ([latest["reason"]] if latest["reason"] else []) + latest["remaining"]
    if latest["brought"] and not watcher_running:
        reasons.append("watcher_stopped")
    if not reasons:
        return "ready"
    return min(reasons, key=lambda code: FIRST.index(code) if code in FIRST else len(FIRST))


def sources_for(control) -> list:
    """Read the watcher's single Desktop home."""
    home = desktop_home()
    return [(None, AntigravitySource(home))] if home is not None else []


def for_bundle(control):
    """The check as the diagnostics bundle runs it (diagnostics.collect): in English, with the bundle's own
    aliases, so a conversation is the same alias in the check and in the records beside it."""
    return lambda redact: run(control, redact=redact, locale=l10n.DEFAULT)


def run(control, sources=None, *, now=None, redact=None, locale=None, presence=None) -> dict:
    """The check, run now: the structured result and `lines`, the same in words in `locale` (the
    Interface language by default), the summary first. `sources` are (label, LocalSource) for each Codex
    home the watcher knows (`sources_for`, the default)."""
    now = time.time() if now is None else now
    local = sources is None
    sources = sources_for(control) if local else sources
    redact = redact or Redactor()
    if locale is None:
        try:
            locale = l10n.resolve(control.get_settings().get("interface_language"))
        except Exception:
            locale = l10n.DEFAULT
    values = settings_module.load(control.settings_path())
    try:
        settings_module.read(control.settings_path())
        unread = None
    except settings_module.Unreadable as exc:
        unread = exc.reason                     # v0.6.23: said second, after the summary (K1)
    held = control.managed()

    def engine_for(store, source):
        key = desktop.record_home_key(source.home) if isinstance(source, AntigravitySource) else ""
        engine = Engine(store, source, None, clock=lambda: now, home_key=key)
        engine.apply_policy(values, held)
        return engine

    rows, homes, stored, left = _conversations(control, sources, engine_for, now, redact)
    try:
        status = control.get_status()
    except Exception:
        status = {}
    running = bool(status.get("watcher_running"))
    try:
        notices = (presence or _presence)()
    except Exception:
        notices = {"route": None, "do_not_disturb": None, "app_allowed": None}
    facts = {key: value for key, value in (status.get("desktop") or {}).items() if key not in ("home", "identity")}
    if not local:
        facts = None
    cloud = [home["cloud_tasks"] for home in homes if isinstance(home["cloud_tasks"], int)]
    # An unconnected reader has no evidence about the recent conversations.
    summary = _summary(rows, running, sum(cloud)) if sources else "unknown"
    if local and not any(row["status"] == "failed" for row in rows) and (
            left["unchecked"] or not all(home["readable"] for home in homes)):
        summary = "unknown"
    result = {"summary": summary, "watcher_running": running,
              "conversations": rows, "left_out": left,
              "split": sorted({(row["thread"], row["turns_under"]) for row in rows if row["turns_under"]}),
              "homes": homes, "cloud_tasks": sum(cloud) if cloud else None,
              "usage": _usage(status, now), "notices": notices, "desktop": facts,
              "skips": _skip_lines(control, redact)}
    result["split"] = [{"thread": thread, "turns_under": other} for thread, other in result["split"]]
    result["lines"] = lines(result, now, locale)
    if unread is not None:
        # The verdicts above are on the defaults, which the watcher does not act on while the file cannot be read.
        result["lines"].insert(1, l10n.text("check.settings_unreadable", locale, reason=unread))
    return result


def lines(result, now, locale) -> list:
    """The result in words, a line each, the summary first."""
    t = lambda key, **fields: l10n.text(key, locale, **fields)  # noqa: E731
    said = []
    summary = result["summary"]
    if summary == "unknown":
        said.append(t("check.unknown"))
    elif summary in ("nothing", "cloud", "ready", "taken"):
        said.append(t("check.summary." + summary, hours=str(HOURS)))
    else:
        said.append(t("check.summary", reason=_reason(summary, None, locale)))
    said.append("")
    said.append(t("check.part1", hours=str(HOURS)))
    if not result["conversations"]:
        said.append("  " + (t("check.unknown") if summary == "unknown"
                           else t("check.none_recent", hours=str(HOURS))))
    if result["left_out"]["conversations"]:
        said.append("  " + t("check.left_out", n=str(result["left_out"]["conversations"]), newest=str(NEWEST)))
    if result["left_out"]["unchecked"]:
        said.append("  " + t("check.unchecked", n=str(result["left_out"]["unchecked"])))
    for row in result["conversations"]:
        if row["brought"]:
            verdict = t("check.yes")
        elif row["status"] != "failed" and row["reason"] in (None,):
            verdict = t("check.no", reason=_reason("not_failed", None, locale))
        else:
            verdict = t("check.no", reason=_reason(row["reason"] or "not_failed", row["kind"], locale))
        when = _ago(now - row["completed_at"], locale) if row["completed_at"] else t("check.never")
        said.append("  " + t("check.row", when=when, thread=row["thread"], status=row["status"] or "?",
                               category=" (%s)" % row["category"] if row["category"] else "", verdict=verdict))
    said.append("")
    said.append(t("check.part2"))
    brought = [row for row in result["conversations"] if row["brought"] or row["records"]]
    if not brought:
        said.append("  " + t("check.part2_none"))
    for row in brought:
        if row["records"]:
            said.append("  " + t("check.recorded", thread=row["thread"], state=", ".join(row["records"])))
            continue
        held = list(row["remaining"]) + ([] if result["watcher_running"] else ["watcher_stopped"])
        if not held:
            said.append("  " + t("check.held_none", thread=row["thread"]))
        for code in held:
            said.append("  " + t("check.held", thread=row["thread"], reason=_reason(code, None, locale)))
    said.append("")
    desktop_check = result["desktop"] is not None
    if not desktop_check:
        said.append(t("check.split_title"))
        if not result["split"]:
            said.append("  " + t("check.split_none"))
        for pair in result["split"]:
            said.append("  " + t("check.split_row", thread=pair["thread"], other=pair["turns_under"]))
        said.append("")
    said.append(t("check.desktop_history" if desktop_check else "check.homes_title"))
    for home in result["homes"]:
        name = (t("check.desktop_home") if desktop_check else t("check.home_default")
                if home["home"] is None else t("check.home_other", n=str(home["home"])))
        if not home["readable"]:
            said.append("  " + t("check.home_unreadable", home=name))
            continue
        history = _ago(None if home["history_written"] is None else now - home["history_written"], locale)
        if desktop_check:
            said.append("  " + t("check.desktop_history_written", home=name, history=history))
        else:
            said.append("  " + t("check.home_row", home=name, history=history,
                                  state=_ago(None if home["state_written"] is None else now - home["state_written"], locale),
                                  current=t("check.home_current") if home["current"] else ""))
    said.append("")
    count = result["cloud_tasks"]
    if not desktop_check:
        said.append(t("check.cloud", count=str(count)) if count else t("check.cloud_none"))
    usage = result["usage"]
    if usage["read"]:
        # The share USED of each window, as Antigravity reported it - a diagnosis (the owner, 2026-11-18): the word "used"
        # is in the sentence, since the at-a-glance surfaces say what is left. One line a quota pool, led by its name.
        percent = lambda value: "?" if value is None else "%g" % value  # noqa: E731
        for pool in usage["pools"]:
            said.append(t("usage.pool." + pool["pool"]) + ": " + t(
                "check.usage", when=_ago(now - usage["read_at"], locale) if usage["read_at"] else "?",
                five=percent(pool["five_hour"]), weekly=percent(pool["weekly"]),
                reset=_within(pool["reset_at"] - now, locale) if pool["reset_at"] else "?"))
    else:
        said.append(t("check.usage_none"))
    notices = result["notices"]
    word = lambda value, yes, no: t("check.unknown") if value is None else t(yes) if value else t(no)  # noqa: E731
    said.append(t("check.notices",
                  route=t("check.route." + notices["route"]) if notices["route"] else t("check.unknown"),
                  dnd=word(notices["do_not_disturb"], "check.on", "check.off"),
                  allowed=word(notices["app_allowed"], "check.allowed", "check.blocked")))
    facts = result["desktop"] or {}
    said.append(t("check.desktop", version=facts.get("version") or t("check.unknown"),
                  relay=t("desktop.relay." + facts.get("relay", "unknown")),
                  agy=word(facts.get("agy_found"), "check.found", "check.not_found")))
    said.append("")
    said.append(t("check.skips_title"))
    if not result["skips"]:
        said.append("  " + t("check.skips_none"))
    said.extend("  " + line for line in result["skips"])
    return said
