"""The shapes this layer hands every surface, written down as types.

The settings window, the panel in Codex, the popup and the command line all read these replies
by field name, and until v0.6.10-alpha the only statement of what a reply held was the code that
built it and the golden copies in `tests/golden/`. These are that statement as types: what a
Rust port declares as structs, and what `tests/test_wire_types.py` holds to the goldens in both
directions - every key the wire carries is declared here, every key declared here is on the
wire, and every value seen fits its declared type.

Nothing imports this at run time, so the release archives leave it out (build/make_release.py, NOT_SHIPPED);
a reply is still a dict built where it always was. It changes what can be said about a reply, not what a reply is.

Three things the types keep that a port would be tempted to lose:

  * `bool | None` where a question can go unanswered - whether the watcher is running, whether
    its last tick succeeded. None is "cannot tell", and it is not False.
  * `float` for every time: seconds since the epoch, as the store writes them.
  * Words from the closed vocabularies (`domain/vocabulary.py`) as `str`: a state, a public code,
    a category. The vocabulary is where the allowed words are; the wire carries the word.
"""
# No `from __future__ import annotations`: under it every annotation is a string, and
# TypedDict cannot see NotRequired inside one, so every key would count as required.
from typing import NotRequired, TypedDict

# A gate's verdict as the wire carries it: [result, reason], reason None where there is none.
GateVerdict = list  # [str, str | None]


class RecordView(TypedDict):
    """One record as every interface shows it (`control/records.py:describe_record`)."""
    interruption_id: str
    thread_id: str
    state: str
    code: str
    reason: str | None
    overlays: list[str]
    eligible_at: float | None
    terminal: bool
    category: str
    # The quota pool that stopped it ("gemini", "claude_gpt"), or "" where that is not known.
    blocked_pool: str
    detected_at: float
    reset_at: float | None
    next_retry_at: float | None
    recovery_attempts: int
    no_progress_count: int
    chain_continuations: int
    chain_origin_id: str
    parent_interruption_id: str | None
    budget_resets: int
    budget_resets_left: int
    cancel_requested: bool
    recovery_turn_status: str | None
    user_joined: bool
    after_user_work: bool
    outcome_at: float | None
    first_queued_at: float | None
    gates: dict[str, GateVerdict] | None
    gates_at: float | None
    # v0.6.11 (schema 4): not before this time, of that the time a person postponed it to (which
    # Don't postpone can take away), and whether it waits for a person.
    not_before: float | None
    postponed_until: float | None
    hold: str | None
    # v0.6.11: observe only - when every check but consent last passed, or None.
    would_send_at: float | None
    # v0.6.11: the conversation's token count the context-cost guard read, or None.
    context_tokens: int | None


class UsageCheck(TypedDict):
    """What a usage reading a person's Retry now or Rescan asked for said (v0.6.19, issue #50): when, its word, and
    whether that lifted the reset the recovery waited for."""
    at: float
    read: str
    lifted: bool
    # v0.6.19 (the review of 2026-10-24): why it was not checked (read not_checked; store/schedule.NOT_CHECKED), and
    # whether the recovery has been continued since the reading lifted its reset.
    why: str | None
    continued: bool
    # v0.6.19 (the owner's decision of 2026-10-24): who asked for it - a person's Retry now or their Rescan
    # (store/schedule.py USAGE_BY_RETRY, USAGE_BY_RESCAN).
    source: str


class PendingRow(RecordView):
    """A row of Pending or History: the record, and what Codex calls its conversation."""
    thread_enabled: bool
    # v0.6.11: the conversation's own tier, or None for the default in Settings.
    tier: str | None
    # v0.6.11: the attempts a temporary failure may have now (None for a usage limit), shown beside
    # recovery_attempts even when that is more.
    attempt_limit: int | None
    name: str | None
    project: str | None
    cwd_basename: str | None
    # v0.6.15-beta: the alias of the Codex home a record of another home than the default is of, or None.
    home: str | None
    # v0.6.16-beta.3: whether a person added words for this time to it - never the words.
    once_words: bool
    # v0.6.19 (issue #50): what the last usage reading a person's Retry now asked for said, a day back, or None.
    usage_check: UsageCheck | None


class DemoRow(PendingRow):
    """Show me what happens' made-up task (v0.6.11, demo.py): a row in every key a row has, and `demo`."""
    demo: bool


class DemoReply(TypedDict):
    """`demo`: how long the made-up task counts down, its Pending row and its History entry, and whether
    the watcher's icon was asked to draw its card."""
    seconds: int
    pending: DemoRow
    history: DemoRow
    asked: bool


class LogLine(TypedDict):
    """One line of this product's own log (v0.6.11, control/tools.py): its time as written, and the rest."""
    at: str
    text: str


class LogSearch(TypedDict):
    """`logs`: the lines that matched, newest last, how many did and how many were read, and the search."""
    lines: list[LogLine]
    matched: int
    total: int
    query: str


class StateAccessReply(TypedDict):
    """`state-access`: who Windows lets open the state folder, as one StateAccess word (v0.6.11)."""
    access: str


class HostAppPart(TypedDict):
    """v0.6.17 (`host-app`): one process's answer - inside another app's private view, outside, unknown, or (the
    watcher's) not running - with the app's package family name and its name for a person while inside, else None."""
    state: str
    family: str | None
    app: str | None


class HostAppReply(TypedDict):
    """`host-app`: whether the watcher and the Dashboard's bridge run inside another app (v0.6.17)."""
    watcher: HostAppPart
    bridge: HostAppPart


class CheckConversation(TypedDict):
    """v0.6.16-beta.3 (`detection-check`, checkup.py): one recent conversation's latest turn - how Codex
    recorded it, whether the failure scan brings it and why not, and what else holds one it brings."""
    thread: str
    home: int | None
    status: str | None
    category: str | None
    completed_at: float | None
    reason: str | None
    kind: str | None
    turns_under: str | None
    brought: bool
    remaining: list[str]
    records: list[str]


class CheckHome(TypedDict):
    """A Codex home the watcher knows, by number (None for the default), and when its databases were written."""
    home: int | None
    state_written: float | None
    history_written: float | None
    current: bool
    readable: bool
    cloud_tasks: int | None


class CheckUsagePool(TypedDict):
    """What the last quota reading said of one of Antigravity's two pools ("gemini", "claude_gpt")."""
    pool: str
    five_hour: float | None
    weekly: float | None
    reset_at: float | None


class CheckUsage(TypedDict):
    """Whether the watcher's last usage reading worked, and what it said of each pool."""
    read: bool
    read_at: float | None
    pools: list[CheckUsagePool]


class CheckNotices(TypedDict):
    """How a notice reaches the person now (notice_presence), each None where Windows cannot say."""
    route: str | None
    do_not_disturb: bool | None
    app_allowed: bool | None


class CheckLeftOut(TypedDict):
    """What the check did not show: older conversations past its newest NEWEST, and those it had no time for."""
    conversations: int
    unchecked: int


class DesktopCompatData(TypedDict):
    """Which Desktop compatibility data is in force (compat/desktopdata.py): `bundled`, `cache` (refreshed from
    GitHub) or `none`, and its sequence, None with none."""
    source: str
    sequence: int | None


class ReportedCounts(TypedDict):
    """What other people's filed reports add up to for this Antigravity Desktop version (compat/reported.py).
    Display only: never a tier and never read by anything that decides."""
    state: str
    reports: int
    worked: int
    failed: int
    neither: int
    both: int


class LocalCounts(TypedDict):
    """What this PC's own recoveries came to on this Antigravity Desktop version (ownreport/worked.py), and the day of
    the newest that recovered. Display only, as ReportedCounts is."""
    state: str
    recovered: int
    failed: int
    neither: int
    last_day: str | None


class DesktopView(TypedDict):
    """Current Desktop facts. Home paths and relay identities are local-only. `version_source` is where the version
    was read: the running app's executable, the default folder's, or none (compat/probes.py SOURCES).
    `compatibility` is the Desktop compatibility data's word for the Desktop version (CompatState), the word the
    engine's gate reads."""
    home_found: bool
    relay: str
    relay_reachable: bool
    app: str | None
    version: str | None
    version_source: str
    agy_found: bool
    compatibility: str
    compatibility_data: DesktopCompatData
    reported: ReportedCounts
    # Where a person reads it (the card, the tools' status, the diagnostics export), and not in the status polled.
    local: NotRequired[LocalCounts]
    home: NotRequired[str | None]
    identity: NotRequired[list[int | float] | None]


class DesktopCompatImport(TypedDict):
    """`compat-import`: whether the file became the refreshed copy, and if not, why (one code of REFUSALS)."""
    imported: bool
    reason: str | None
    sequence: int | None


class DesktopCompatRefresh(TypedDict):
    """`compat-refresh`: what the bootstrap's refresh answered (RefreshAnswer), and the Desktop facts as they are now."""
    answer: str
    sequence: int | None
    reason: str | None
    compatibility: DesktopView


# Which Antigravity Desktop version the Dashboard's own compatibility report says is in use now, and where it was read:
# `from` is `desktop_view` (the Desktop's own file version) or `log` (the last compatibility line of the log). Written
# in the functional form because `from` is a Python keyword.
OwnReportEngine = TypedDict("OwnReportEngine", {"current": str, "from": str})


class OwnReportVersion(TypedDict):
    """One Antigravity Desktop version row in the Dashboard's own compatibility report (`own-report`)."""
    antigravity_version: str
    refusal: str | None
    verdict: str | None
    records: int | None
    delivered: int | None
    worked: bool | None
    failed: bool | None
    neither: bool | None
    both: bool | None


class OwnReportLeftOut(TypedDict):
    """What records the Dashboard's own compatibility report left out, by reason."""
    hidden: int
    another_route: int
    beyond_reach: int
    unplaced: dict[str, int]


class DetectionCheck(TypedDict):
    """`detection-check`: why a failure was not taken up, as the watcher's own functions answer it now - the
    summary's code, the parts, and `lines`, all of it in the Interface language, the summary first."""
    summary: str
    watcher_running: bool
    conversations: list[CheckConversation]
    left_out: CheckLeftOut
    split: list[dict[str, str]]
    homes: list[CheckHome]
    cloud_tasks: int | None
    usage: CheckUsage
    notices: CheckNotices
    desktop: DesktopView | None
    skips: list[str]
    lines: list[str]


class TimelineEvent(TypedDict):
    """One entry of a record's journal, as the Timeline dialog lists it."""
    event_id: int
    interruption_id: str
    at: float
    actor: str
    code: str
    from_state: str | None
    to_state: str
    to_code: str
    reason: str | None
    flags: int
    turn_ref: str | None
    value: float | int | None


class Receipt(TypedDict):
    """What delivery showed of one continuation of a chain (v0.6.11): seen, uncertain or queued."""
    interruption_id: str
    kind: str
    at: float | None


class UsageWindow(TypedDict):
    """One window of a usage reading (v0.6.11), the allowlisted numbers and nothing else
    (domain/usage.py): the bucket and the window as closed words, the share used, the window's length
    in minutes and when it resets, in whole seconds."""
    bucket: str
    window: str
    used_percent: float
    window_minutes: int | None
    reset_at: int | None


class UsageReading(TypedDict):
    """The last usage reading the watcher made (v0.6.11), and when it made it."""
    read_at: float
    windows: list[UsageWindow]


class UnknownError(TypedDict):
    """An error code Codex reported that this version does not know (v0.6.26): the newest, and how many in a day."""
    code: str
    count: int


class SelfCheck(TypedDict):
    """What the watcher's own judge says (v0.6.26, domain/public.py): that recovery cannot work here - a WORDS word -
    the newest error code Codex reported that this version does not know, and Codex's version where it runs in a
    layout this version has not been tested on. Each None where it says nothing."""
    blocked: str | None
    unknown_error: UnknownError | None
    layout_untested: str | None
    # v0.6.26 (#11): the version of this product it was updated from, while no look since has paired a server.
    updated_from: str | None


class WatcherView(TypedDict):
    """What is known of the watcher: its heartbeat, and whether it is there to beat."""
    running: bool | None
    ticking: bool | None
    engine_state: str
    last_tick_at: float | None
    last_tick_ok: bool | None
    code_version: str | None
    pid: int | None
    started_at: float | None
    # v0.6.11: Codex's usage as last read, or None until it has been read.
    usage: UsageReading | None
    # v0.6.11: since when the watcher keeps this PC awake while a task waits, or None.
    awake_since: float | None
    # v0.6.11: the most private memory the watcher committed, in bytes, or None.
    memory_peak: int | None
    # Beside these, the Dashboard's own read (`dashboard`) alone carries `memory_now`, the bytes the watcher's process holds
    # now, where it could be read (control/watcher.add_memory_now). No golden has a running watcher to carry it.
    # v0.6.11: how a watcher that is not running ended - clean, memory_guard or unexpected - and when;
    # None and None for one that runs, or of which nothing can be said.
    ended: str | None
    ended_at: float | None
    # v0.6.26: what the running watcher's judge of its own looks says, or None (domain/public.self_check).
    self_check: SelfCheck | None


class PowerArmed(TypedDict):
    """What is armed of the power action after usage-limit recoveries (v0.6.12, control/poweraction.py):
    the action, after what and how often - PowerAction, PowerAfter and PowerRepeat words - how long its
    notice warns first, and when it was armed and its batch began. Never the batch's nonce, which only
    a notice's stop button carries."""
    action: str
    after: str
    repeat: str
    grace_seconds: int
    armed_at: float
    since: float
    # v0.6.20 (Discussion #57): True for an arming the advanced edition's page made for tasks a person picked, and
    # there only then - no arming the standard edition makes has it (poweraction.view).
    tasks: NotRequired[bool]


class PowerShown(TypedDict):
    """What the watcher last showed of an arming: waiting (for a PowerWait word, or None) or counting
    down (grace) to `grace_until`. Display only."""
    phase: str
    waiting_for: str | None
    grace_until: float | None


class PowerLast(TypedDict):
    """How the last batch ended: its action, a PowerEnd word, and when."""
    action: str
    result: str
    at: float


class PowerView(TypedDict):
    """The power action as every surface is told it (poweraction.view): each part None when there is none."""
    armed: PowerArmed | None
    shown: PowerShown | None
    last: PowerLast | None


class PowerChoice(TypedDict):
    """One action, and whether Windows will do it for this account here - and why not, a
    PowerUnavailable word, or None."""
    value: str
    available: bool
    reason: str | None


class PowerOptions(TypedDict):
    """`power-action`: what the Dashboard's card draws - the view, each action, an administrator's
    DisablePowerAction, and an older watcher holding the state."""
    view: PowerView
    actions: list[PowerChoice]
    managed: bool
    upgrade_pending: bool


class PowerDisarmed(TypedDict):
    """`power-disarm`: whether there was an arming to turn off."""
    changed: bool


class HomeView(TypedDict):
    """One Codex home as Settings show it (v0.6.15-beta, homes.view): the default's key '' and no alias or folder."""
    key: str | None
    alias: str | None
    path: str | None
    state: str | None


class HomesView(TypedDict):
    """`codex_homes` (v0.6.15-beta): retained on status for older clients (default home alone)."""
    homes: list[HomeView]
    unmeasured: bool


class StatusSnapshot(TypedDict):
    """`status`, and the part of `dashboard` every page opens with."""
    enabled: bool
    # v0.6.11: nothing will be sent - the state's switch or the setting it is written from.
    observe_only: bool
    pending: int
    version: str
    # v0.6.11: the edition beside the version - standard, advanced or advanced_not_loaded (edition.shown).
    edition: str
    watcher: WatcherView
    watcher_running: bool
    startup_enabled: bool
    upgrade_pending: bool
    failure_unseen: bool
    unconfirmed_unseen: bool
    codes: dict[str, int]
    states: dict[str, int]
    settings: dict[str, object]
    # v0.6.11: the administrator's policy keys in force, by name - only while one is (managed.py).
    managed: NotRequired[list[str]]
    # v0.6.12: the power action after usage-limit recoveries - only while its file exists.
    power_action: NotRequired[PowerView]
    # v0.6.15-beta: the Codex homes watched (homes.view); taken out of every MCP reply.
    codex_homes: HomesView
    desktop: DesktopView


class Outcomes(TypedDict):
    """How many records ended which way, in a period."""
    recovered: int
    no_progress: int
    recovery_failed: int
    failed_terminal: int
    exhausted: int
    cancelled: int
    stopped_by_user: int
    superseded: int
    handed_over: int
    submission_unknown: int
    outcome_unverified: int
    delivered_legacy: int


class Statistics(TypedDict):
    """`statistics`, and the Overview's week."""
    period_days: int | None
    interruptions_detected: int
    continuations_submitted: int
    retry_now_requests: int
    pending: int
    success_denominator: int
    success_rate: float | None
    median_wait_seconds: float | None
    median_recovery_seconds: float | None
    by_category: dict[str, int]
    outcomes: Outcomes
    # Each outcome's part in the success rate: "success", "failure" or "other" (left out of it).
    outcome_groups: dict[str, str]


class OwnValue(TypedDict):
    """v0.6.11: what a drop-down takes of a person's own besides its choices (ownvalues.published): the
    kind, the words' pattern, and where they mean something the bounds, the units, a count's prefix and
    catalog words, and the days with the sets a choice names."""
    kind: str
    pattern: str
    min: NotRequired[int]
    max: NotRequired[int]
    units: NotRequired[list[str]]
    prefix: NotRequired[str]
    amount: NotRequired[str]
    label: NotRequired[str]
    days: NotRequired[list[str]]
    named: NotRequired[dict[str, list[str]]]


class SchemaField(TypedDict):
    """One setting as `describe` publishes it, which the window builds its editor from."""
    name: str
    type: str
    group: str
    default: bool | int | float | str | list[str] | None
    # Only where they mean something: a reason's own setting has its category, the switch that
    # turns a whole group on or off is its master, and the rest belong to one kind of editor.
    category: NotRequired[str]
    master: NotRequired[bool]
    choices: NotRequired[list[str]]
    min: NotRequired[int | float]
    max: NotRequired[int | float]
    max_length: NotRequired[int]
    multiline: NotRequired[bool]
    # v0.6.11: the value above which a limit is warned of; each retry preset's waits as a person is
    # shown them (ladder.preview); and each Custom wait's choices in seconds.
    high: NotRequired[int]
    waits: NotRequired[dict[str, list[int]]]
    seconds: NotRequired[dict[str, int]]
    # v0.6.11: an administrator's policy key decides it, so it is drawn greyed (managed.py).
    managed: NotRequired[bool]
    # v0.6.19: beside `managed`, on a setting the key holds only under a ceiling (managed.ceilings): the most it may
    # be. Such a setting stays editable up to there instead of greyed.
    ceiling: NotRequired[int]
    # v0.6.11: Custom... - a value of the person's own it takes besides its choices.
    custom: NotRequired[OwnValue]
    # v0.6.16: the kinds of notice that may stay on screen until clicked (notice_kinds): their ids in the order
    # listed, the catalog key each of core's is named by, and the words an edition registered its own with.
    kinds: NotRequired[list[str]]
    keys: NotRequired[dict[str, str]]
    labels: NotRequired[dict[str, str]]


# Every contract, by name, for the test that holds each to the goldens.
CONTRACTS = (RecordView, PendingRow, TimelineEvent, Receipt, UsageWindow, UsageReading, WatcherView,
             StatusSnapshot, DesktopView, Outcomes, Statistics, SchemaField, OwnValue, DemoRow, DemoReply, LogLine, LogSearch,
             DesktopCompatData, ReportedCounts, LocalCounts, DesktopCompatImport, DesktopCompatRefresh,
             OwnReportEngine, OwnReportVersion, OwnReportLeftOut,
             StateAccessReply, HostAppPart, HostAppReply, PowerArmed, PowerShown, PowerLast, PowerView, PowerChoice, PowerOptions,
             PowerDisarmed, CheckConversation, CheckHome, CheckUsage, CheckUsagePool, CheckNotices, CheckLeftOut,
             DetectionCheck)
