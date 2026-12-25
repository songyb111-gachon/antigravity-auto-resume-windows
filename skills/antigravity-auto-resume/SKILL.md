---
name: antigravity-auto-resume
description: Set up, inspect and control automatic recovery of Antigravity tasks interrupted by a usage limit or a temporary failure on Windows. Use for requests like enable/disable auto resume, show auto resume status, show pending auto resumes, cancel auto resume for a task, start it at Windows sign-in, or uninstall it.
---

# Antigravity Auto Resume

Controls a small local watcher that resumes the exact Antigravity conversation a usage limit or
temporary failure interrupted, once the limit resets or the failure clears. It waits for quota
and never spends AI credits. This skill is a front end: every command below calls the project's
own command-line interface, which owns all detection and safety logic.

Windows only.

## Prefer the tools when they are available

This plugin also exposes tools to Antigravity through an MCP server (`open_settings`,
`get_status`, `list_pending`, `update_settings`, `restore_default_settings`,
`pause_auto_recovery`, `resume_auto_recovery`, `cancel_recovery`,
`disable_conversation_recovery`, `enable_conversation_recovery`, `reset_recovery_budget`,
`start_watcher`, `retry_now`, `postpone_recovery`, `release_hold`, `get_recovery_statistics`,
`get_recovery_timeline`, `clear_recovery_history`, `preview_recovery_message`,
`turn_off_power_action`). When they are available, use them instead of the commands below: they
are typed, they refuse an invalid value instead of writing it, and `open_settings` opens the
settings panel in the side panel beside a conversation, or as a full page from this plugin's
entry in the left sidebar. A person can open either by hand without asking the model, and the
panel is never drawn inside the conversation. Actual panel rendering has not been observed on a
PC yet, so claim no more than this.

`preview_recovery_message` shows the exact words the watcher would send for one kind of
interruption, under the current language and style. It saves nothing and sends nothing.
The user's own Custom message text cannot be written from Antigravity - not through
`update_settings` and not through the preview. If the user wants to change it, tell them it
is edited in the Dashboard, under Settings > Continuation message.

`turn_off_power_action` turns off the power action after usage-limit recoveries (sleep, hibernate
or shut down once they finish), so this PC stays on. Nothing in Antigravity turns it on: only
the Dashboard does, and if the user asks for it, send them there.

`resume_auto_recovery`, `enable_conversation_recovery`, `update_settings`,
`restore_default_settings`, `cancel_recovery`, `reset_recovery_budget`, `start_watcher`,
`clear_recovery_history` and `release_hold` carry MCP's `destructiveHint` annotation to request
approval. In Antigravity, a tool with no rule asks the person first (official docs), and a
person can allow a tool for good; actual approval behavior has not been observed on a PC yet,
and the annotation is not an authorization lock. If the user declines one, do not run the
matching command below instead.

Use the commands below when the tools are not available - the plugin's server has not
started, or the user is asking to repair, update or remove the product, which the tools
deliberately cannot do.

## Installing, repairing and updating it

**Whoever reads this skill already has the product installed.** The setup program installs the
Windows runtime, the Dashboard and the background watcher into
`%USERPROFILE%\.antigravity-auto-resume`, and publishes this plugin folder
(`antigravity-auto-resume`: manifest, hook, relay sidecar, MCP server config and this skill)
into Antigravity.

An update, a repair or an uninstall requires **Antigravity closed**, because Antigravity runs
this plugin's relay and tool server from the installed files and Windows refuses to replace or
remove files held in use. Do **not** run the setup script or the setup program from inside
Antigravity. Instead, tell the user to close Antigravity and use the Dashboard (**Check for
updates...** or **Repair installation** on the Diagnostics page) or the setup program.

Inside the installation, the setup script is at **its absolute path**:

```bash
powershell -NoProfile -ExecutionPolicy Bypass -File '%USERPROFILE%\.antigravity-auto-resume\app\scripts\bootstrap.ps1'
```

Never run or suggest it as a relative `scripts/bootstrap.ps1`. The working directory is usually
the user's project, and a project can contain a script of the same name - running that one
with `-ExecutionPolicy Bypass` would run someone else's code in the user's name.

It needs nothing installed first: no Python, no administrator rights, no manual download.
It is safe to run again with Antigravity closed - that is also the repair path and the upgrade
path. Add `-NoStartup` if the user does not want the watcher to run at Windows sign-in.

Current releases publish the standard edition only (there is no published advanced edition yet).
Never pass `-Edition` on your own. Never pass `-Version` either: it installs a pre-release, and
a pre-release is installed only when the user says yes to it in the Dashboard's **Check for
updates...**. Never run `-Versions` or `-Pick`: they are the Dashboard's **Install another
version...**, which shows the user every version, asks them and passes on only what they
confirmed. If the user wants another version, point them to it on the Diagnostics page.

Tell the user plainly what the setup script does before they run it: it downloads this
version's release archive from the project's GitHub releases over HTTPS, checks its
SHA-256, checks the contents are this product at this version, and only then installs,
for their Windows user only and without administrator rights. Besides the files in
`%USERPROFILE%\.antigravity-auto-resume`, it registers the watcher to start at sign-in (unless
`-NoStartup`), a Start Menu entry and a notification sender, an entry in Windows' Apps list and
a link handler for its notification buttons, and this plugin folder for Antigravity.

Nothing this project builds is code-signed, so Smart App Control may block its two small
programs, and SmartScreen may warn about a downloaded `Install.cmd`. Say so plainly if it
happens, and do not suggest turning either off.

If they would rather do it themselves, the same archive is on the project's GitHub
releases page and the ZIP contains `Install.cmd`. `Install.cmd` does not check the archive
it came in, so tell them to verify the ZIP before extracting it, as described in
https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/VERIFY.md.
Never state a digest yourself.

If it reports that it could not download, say so and stop. Do not look for another
source for the archive, do not offer a different URL, and do not try to assemble an
installation by hand.

## Running commands

Everything below needs the product to be installed, because it runs through the
interpreter the installer deploys:

```bash
%USERPROFILE%\.antigravity-auto-resume\runtime\python.exe %USERPROFILE%\.antigravity-auto-resume\app\scripts\plugin_setup.py <command>
```

If that interpreter is not there, the product is not installed: tell the user to close
Antigravity and run the setup program instead of looking for another Python. A system Python
can run these files, but it would configure a *second*, lesser installation - a different
interpreter, no settings window, no panel - which is why `setup` refuses to do it.

Commands:

| Request | Command |
| --- | --- |
| Install, repair or update | close Antigravity, then use the Dashboard or the setup program above |
| Turn auto resume on | `enable` |
| Turn auto resume off | `disable` |
| Show status | `status` |
| Show what is waiting to resume | `pending` |
| Stop auto resume for one task | `cancel <thread-uuid>` |
| Stop the background watcher now | `stop` |
| Check the installation | `doctor` |
| Show recent activity (last 30 lines by default) | `logs` |
| Stop the watcher and unregister Windows entries (keeps plugin, program files, settings, pending recoveries and logs) | `uninstall` |
| The same, and also delete settings, pending recoveries and logs | `uninstall --purge` |

## Cancelling one task

Two kinds of id, and they are not interchangeable. `cancel_recovery`, `reset_recovery_budget`,
`retry_now` and `get_recovery_timeline` take an `interruption_id`: one interruption's own
64-character hex id, as `list_pending` returns it. `disable_conversation_recovery` and
`enable_conversation_recovery` take a `thread_id`, the conversation's UUID, and so does the
`cancel` command. Never guess either, and never pass one where the other belongs: the wrong
shape is refused outright, and the right shape would act on something the user did not ask
about. `postpone_recovery` and `release_hold` take both, the `interruption_id` and the
`thread_id` from the same `list_pending` entry, and are refused if the two do not belong
together. The `pending` command prints the conversation UUID in full but only the first 16
characters of the interruption id, so take the whole interruption id from `list_pending`.
Never pass `--last`, and never pick "the most recent thread".

1. Run `list_pending`, or `pending`, and read the entries.
2. Show the pending entries and ask which one to cancel.

`cancel_recovery` stops one interruption and every continuation of it, and nothing else: the
conversation stays switched on, so a later interruption in it is still recovered.
`disable_conversation_recovery` is what switches a whole conversation off and cancels what it
has waiting, and the `cancel <thread-uuid>` command does the same from the command line. Only
`enable_conversation_recovery` switches one conversation back on again; the `enable` command
here is the global one. In every case a recovery that was never sent is cancelled outright;
once a continuation has been handed over to Antigravity through the plugin's relay, there is no
queue to withdraw it from, and a turn already running in Antigravity is not stopped. What a
cancel stopped stays stopped. None of this turns off auto resume globally.

## Reporting results

Report what the command actually printed. Useful fields from `status` and `pending`:

- `auto-resume` — whether it is on at all.
- `watcher` — `running` means it is waiting in the background. `not running` means nothing
  will be resumed; offer the `start_watcher` tool, or `enable`, which also starts it but
  switches auto resume back on if the user had paused it. A watcher `start_watcher` starts keeps
  running after Antigravity closes, unless the reply says otherwise: it checks each time whether
  Windows would end the watcher with Antigravity. When the reply says so
  (`ends_with_antigravity`), pass it on with the way out it names: once Antigravity has closed,
  open Antigravity Auto Resume from the Start menu and start it there, or turn on Run at Windows
  sign-in in the Dashboard. Not a Dashboard opened from that watcher's own icon: there it would be
  inside Antigravity's job too. `unknown` means the check itself
  could not answer; do not report it as running, and offer `doctor`.
- the `status` line on a pending entry — the stable public code, which is what `pending`
  prints there and what `list_pending` returns as `code`. It never depends on a setting, so
  prefer it to `state` when telling the user what is happening.
- `overlays`, on a `list_pending` entry — circumstances that change what a waiting recovery
  will do next: `paused`, `thread_disabled`, `held`, `engine_unavailable`,
  `watcher_not_ticking`, `compatibility_blocked`, `compatibility_failed_here`, `cancel_pending`,
  plus a self-check blocked overlay when `watcher.self_check` reports a detection block. A
  recovery can be waiting exactly as it should and still never run because of one of these, so
  say which. `held` means its conversation asks the user first, or only notifies - or its
  project, or a conversation seen for the first time, is set to wait for them: nothing is sent
  for it until the user lets it continue (`release_hold`, or Let it continue on its row in the
  Dashboard).
- `observe_only` in `get_status` — Observe only is on: every check runs and nothing is sent, and
  a pending entry's `would_send_at` says when it would have been. Say so plainly; never describe a
  recovery as about to resume while it is true. Turning it off is `update_settings` with
  `observe_only` false, which asks the user first.
- `state` on a pending entry — the engine's own name for where that recovery is:
  - `waiting_reset` / `waiting_poll` / `waiting_for_usage` — waiting for the interrupted
    model's quota pool (Gemini, or Claude and GPT) to reset or become available. This product
    waits for quota and never spends AI credits.
  - `waiting_backoff` / `waiting_retry` — a temporary failure; waiting out a short bounded
    delay.
  - `waiting_for_loaded_thread` — the conversation is not ready to receive a continuation yet
    (for example, it is still busy, its local history is still catching up, or the relay could
    not be confirmed). A conversation does not need to be open in Antigravity's active view, so
    do not tell the user to open it; wait for it to become idle, and offer `doctor` if it stays
    stuck.
  - `waiting_for_app` — the Antigravity desktop app or this plugin's send relay is not running
    or reachable, or a compatibility, lock, or conversation-index check is holding recovery. Tell
    the user to make sure Antigravity is running with this plugin enabled, and offer `doctor` if
    it already is.
  - `submitting` / `queued` — the watcher has claimed the recovery or handed the continuation to
    Antigravity through the plugin's relay and is waiting for the delivery marker in the
    conversation's transcript. There is no queue to withdraw it from. Never describe either as
    safe to send again.
  - `turn_started` / `turn_completed` — the continuation started a turn, and the engine is
    following that exact turn to see how it ends.
  - `recovered` — that turn ran and made progress. This is what a recovery that worked looks
    like, also when the turn then failed, or Antigravity closed or the PC restarted before it
    ended.
  - `completed_no_progress` — that turn ran and produced nothing.
  - `recovery_turn_failed` — the recovery turn itself failed; a new record continues the same
    chain.
  - `outcome_unverified` — what that turn did could not be established. Not a success; tell
    the user to check that conversation.
  - `submission_unknown` — the result could not be confirmed, so it will never be resent.
    Tell the user to check that conversation themselves.
  - `superseded_by_user` / `superseded` — a later turn exists in that conversation, so the old
    failure was dropped rather than replayed on top of newer work. This is correct, not a fault.
  - `cancelled` — someone stopped it. Nothing restarts a cancelled recovery.
  - `failed` / `terminal_failure` — stopped for good.
  - `retry_budget_exhausted` / `no_progress_exhausted` — recovery gave up on purpose, either
    after too many attempts or after repeated attempts that produced nothing. Tell the user to
    look at that conversation first. If they want it to keep trying anyway, `reset_recovery_budget`
    gives that one interruption its attempts back — it sends nothing, and every check runs again
    from the top. It does not switch a conversation back on: if that conversation was switched
    off, the reply says so, and `enable_conversation_recovery` is what turns it on. It works at
    most three times for one task; after that, tell the user to continue that task in Antigravity
    themselves. Never offer it as a way to "force" a resume.

If a tool or a command refuses with "an older watcher still owns the state", an upgrade is
waiting for the watcher that is running to exit. What still works is pausing and resuming,
switching a conversation off or on, and `get_status`; the rest refuses until that watcher
exits. That is not a fault; the setup notes below say what to do.

`retry_now` brings a waiting recovery's next attempt forward. It is not a send: the watcher still
revalidates the interruption, still needs Antigravity and the plugin's relay running with the
conversation idle, still waits for the conversation's quota pool, and still refuses anything
uncertain. Do not describe it as making a resume happen. It never shortens a postponement or an
objection window that is still ahead; its reply gives that later time.

`postpone_recovery` makes one waiting recovery wait longer - 30 minutes, an hour, three hours,
tomorrow at 09:00, or a number of minutes up to a week - and only ever later. It sends nothing.
Quiet hours, a setting, make any recovery that falls due in them wait until they end.
`release_hold` lets one held recovery continue; it sends nothing either, and every check still
runs. Offer it only when the user asks for that recovery to go ahead. There is no tool that takes a
postponement away again: that is **Don't postpone**, on the task's row menu in the Dashboard or the
notification-area popup, because it brings a send nearer. If the user asks, say where it is. In
`list_pending`, `postponed_until` is the time the user postponed a task to, or null; `not_before`
may also be an objection window's time, which nobody takes away.

Two more settings can hold a recovery back, both off by default. With `ask_after_sleep_minutes`
set, a recovery that fell due while the PC slept for longer than that waits for the user, as a
held one does (`hold` is `after_sleep`). With `wait_for_network` true, a due recovery waits
while Windows reports no internet connection; its reason is `offline`. Neither sends anything
or makes a recovery sooner. Keeping the PC awake while a task waits is a Dashboard setting, not
one these tools change; `watcher.awake_since` in `get_status` says since when the watcher keeps
it awake, or is null.

`get_status` also says, of a watcher that is not running, how it ended: `watcher.ended` is
`unexpected` (it stopped without saying so, in this Windows sign-in, at `watcher.ended_at`),
`memory_guard` (the memory guard stopped it, as the user chose), `clean`, or null when nothing
can be said. Report it as it is, never as a crash you have diagnosed, and offer
`start_watcher`; nothing restarts it on its own. `watcher.memory_peak` is the most memory it
has used, in bytes. The memory guard and the status file for other tools are Dashboard settings,
not ones these tools change.

`get_status` carries an Antigravity Desktop compatibility summary under `watcher.compatibility`,
as codes: whether Antigravity's home and `agy` were found (`home_found`, `agy_found`), whether
the plugin's relay is active (`relay`: `on`, `off`, or `stale`, and `relay_reachable`), the
detected app and version (`app`, `version`, and `version_source`: `running`, `default_folder`,
or `none`), the compatibility verdict (`compatibility`), and which compatibility data produced
it (`compatibility_data`: `source` of `bundled`, `cache`, or `none`, and its `sequence`). The
`compatibility` verdict is one of `VERIFIED`, `CHECKED`, `COMPATIBLE`, `FAILED_HERE`,
`INCOMPATIBLE`, or `UNKNOWN`. Say what it says and add nothing to it.

The watcher tracks Antigravity's two independent quota pools — **Gemini** and **Claude and
GPT** — using each pool's newest recorded quota-stop reset time and, when no recorded reset is
still ahead, a hidden reading of `agy usage --json` (cached for five minutes). It waits for
quota in that conversation's pool and never spends AI credits. In `get_status`, `watcher.usage`
is currently `null` in this edition; never invent usage percentages or reset windows from it,
and never read a count of credits into it.

`get_status` also carries, under `watcher.self_check`, the watcher's judgement of its own
detection looks - or null when it says nothing. In this edition, `blocked` is null or one of
two closed codes: `detection_blocked:engine_missing` or `detection_blocked:history_unreadable`
(the plugin's relay is on, yet new interruptions cannot be read from Antigravity's local
history). `unknown_error`, `layout_untested` and `updated_from` are always null in this
edition. If the user asks why nothing is being detected or recovered while `blocked` is set,
say what it says: nothing is sent because of it, no setting cures it, and an update of this
product may be needed - Check for updates..., or Export diagnostics... and a report where none
is offered. Never call it an Antigravity outage and never promise a fix.

Do not restate the reset time the Antigravity usage-limit notice already shows.

## Looking further back

- `get_recovery_statistics` — content-free counts over the last `days` days, or over all of
  it when no `days` is given: how many interruptions were detected, how many continuations
  were sent, how they ended, and the median waits. The success rate appears only once five
  recoveries have ended, and says so until then.
- `get_recovery_timeline` — one interruption and everything that continued it, as codes and
  times. No prompt, no reply and no error text is kept there, so there is nothing to quote
  back from it.
- `list_pending` with `include_finished: true` — finished recoveries as well as waiting ones: the
  newest 200, without those the user cleared. When the answer says that older ones are not in it, say so.
- `clear_recovery_history` — hides finished recoveries from the history view. It deletes
  nothing and cancels nothing, a recovery that may still change stays visible, and hidden
  rows still count for every cap and duplicate check. Nothing brings a hidden row back, and
  it makes nothing run again; do not offer it as a way to retry anything.

## Settings

There are three ways to change a setting, and all three write the same file through the same
validator, so a value set in one is the value the others show:

- `open_settings` — the settings panel in Antigravity's side panel or as a full page from the
  left sidebar (never inside the conversation). Best when the user wants to look.
- `update_settings` — one or more named settings. Only the named ones change, and it accepts
  only the settings described below.
- **Start Menu → Antigravity Auto Resume** — a standalone window that works with Antigravity
  closed. It has six pages: Overview, Pending, History, Statistics, Diagnostics and Settings.
  Its Diagnostics page is where "Export diagnostics..." lives, which writes a redacted JSON
  file the user can read before sending it anywhere; no tool and none of the commands above do
  that.

Never edit `settings.json` by hand, and never tell the user to. A hand-written file is
validated on read, so a bad value is silently replaced by the default and the user is left
believing they changed something.

What `update_settings` can change: which classified failure categories are recovered, how many
attempts each interruption gets, how many continuations one task gets in total (six by default,
one to ten), when to stop after repeated no-progress recoveries, the retry timing (a preset, or
Custom with its five waits and optional jitter - the watcher still sends to one conversation at
most every 15 minutes and five times a day, whatever is chosen), a time after which a task that
keeps failing stops, quiet hours, the default tier and objection window, Observe only, the new
conversation and project policies, the task-changed and context-cost guards (off by default;
each only holds a recovery for the user or adds a line to its notification, and never sends
anything sooner), ask after a long sleep and wait for an internet connection, which
notifications appear (including *When a conversation needs you*, its stall time and sound), the
interface language, the theme (light, dark, or following the system), the panel's own theme in
Antigravity (`panel_theme`: the same as the theme, Antigravity's, light or dark), the
continuation language, the message style (Minimal, Standard, Detailed or Custom), and whether a
Custom message is one message for every interruption or one per kind. A setting chosen from a
list also takes a value of the user's own in the same words, within the range its schema
description gives - quiet hours at any minute (`13:15`) and on any days (`mon,wed,fri`), a
custom wait, the time ceiling, the stall or the sleep as `m45` or `h36`, the context-cost limit
as `above_300k` - and a value past that range is refused; never offer one past it or say a
safety limit can be lifted. The window has things `update_settings` does not offer: the
notification-area icon, Reduce motion (the one way to stop the animations), the Design (Soft,
Classic or Plain), the notification card, Keep this PC awake while a task waits (and for how
many hours at most), the memory guard (and its limit), the status file for other tools - each a
question of this PC rather than of recovery - which notifications stay on screen until clicked,
and the Custom message text itself. It also refuses Dashboard-only settings and row actions.
If the user asks for any of them, say it is changed in the Dashboard, under Settings. If the
user wants to change what a Custom message says, tell them it is written in the Dashboard,
under Settings > Continuation message. A message for one conversation alone
(`custom_message_by_thread`) is written from that conversation's row in the Dashboard's Pending
page, **Message for this conversation...**, and nowhere else; do not try to set it.

What cannot, and is not an oversight: there is no setting that retries an unclassified failure,
resolves a conversation by title, resends an uncertain submission, or forces a send. If the user
asks for one, say plainly that it does not exist by design and do not look for a way around it.

## Notifications

Windows notifications cover the lifecycle: an interruption is detected, recovery starts, how it
turned out, and when recovery stops for good. The first one carries a **Don't resume** button
(**Don't retry** for a temporary failure) and an **Open Dashboard** button, which only opens the
Dashboard's Pending page; doing nothing resumes, which is the default. Each event has its own
switch, and there is a master switch for all of them.

Turning notifications off changes nothing about whether a task is recovered - say so, because
people reasonably assume otherwise.

There is one more notification group, off by default: *When a conversation needs you*. Its
settings cover failures this product never resumes — *Request refused or conversation too
long*, *Credits or spending limit* (for AI-credit exhaustion or a spending cap; this product
never spends AI credits), *Sign-in needed*, and *Antigravity gave up* — plus, if a time is
chosen for it, *When a turn has not moved for*. Its one button, **Open Dashboard**, opens the
Settings page, where each kind is switched off. It never resumes, sends or records anything. In
this edition, Antigravity itself resumes turns cut off when the app closes (so stalled-turn
notices are not emitted) and non-recoverable failures are currently passed over during scans. A
turn that has not moved may simply still be working: never say it is waiting for an approval.

While the watcher runs there is an icon in the notification area. It belongs to the watcher
process, so it cannot show a watcher that is not there. Hovering over it says whether recovery
is paused, how many recoveries are waiting and how many are running in Antigravity, and how
long until the next check - which is when the watcher looks again, not when anything is sent. A
single click opens a small popup beside it with the same state, the next check, up to three
waiting tasks - each with a switch that turns automatic recovery off or on for that task's
conversation, refused if the task has since finished or changed - Pause or Resume, and Open
Dashboard. Its right-click menu opens the Dashboard, opens the popup, shows what is waiting
(when any), pauses or resumes recovery, turns off an armed power action (when armed), and stops
the watcher. Nothing in the popup or the menu sends a continuation. It is on by default and can
be switched off on the Dashboard's Settings page.

Do not offer to build any other interface. The plugin adds no button, checkbox or injected
control inside Antigravity's own quota notice (only the MCP settings panel opened via
`open_settings` exists); see
https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/PLUGIN.md if
asked why.

## What it does and does not do

- Recovers a **usage limit**, and failures it can positively classify as temporary from the
  error step Antigravity records: a usage limit is HTTP 429 with `RESOURCE_EXHAUSTED`,
  `QUOTA_EXHAUSTED` and a valid reset timestamp (tracked per quota pool — Gemini, or Claude and
  GPT — waiting for quota and never spending AI credits). Temporary failures are capacity and
  overload errors (`MODEL_CAPACITY_EXHAUSTED`, `PREFILL_QUEUE_OVERLOADED`), server errors (HTTP
  500 to 599, or gRPC `INTERNAL` / `UNAVAILABLE`), temporary rate limits (HTTP 429 or gRPC
  `RESOURCE_EXHAUSTED` with `RATE_LIMIT_EXCEEDED`, or gRPC `RESOURCE_EXHAUSTED` with no
  reason), and timeouts (gRPC `DEADLINE_EXCEEDED` with no reason). A server `RetryInfo` delay
  up to a day is respected as a minimum wait; a longer delay or any unlisted reason or code
  counts as unknown and is not retried. It does not match free-text error phrases.
- It is **not** a general retry tool. AI-credit exhaustion and spending limits, verification
  and terms-of-service errors, authentication failures (HTTP 401 or gRPC `UNAUTHENTICATED`),
  turns cut off when Antigravity closed (which Antigravity resumes itself), user cancellations,
  and any failure it cannot classify are never retried. If asked to "retry everything", explain
  that unknown failures are deliberately left alone, and do not try to work around it.
- Resumes only the **exact** interrupted conversation.
- Sends nothing while any part of the situation is uncertain. It prefers missing a resume
  over resuming twice.
- The **Antigravity desktop app must be running with this plugin enabled** (so its send relay
  is active) and the conversation must be idle at reset time; the conversation does not have to
  be open in the active view. While Antigravity is closed or the plugin is disabled, recoveries
  wait at `waiting_for_app` until it is running again. State this plainly rather than promising
  recovery while Antigravity is closed.
- Its own code opens Antigravity's local databases and transcripts read-only and never reads
  credentials. Continuations are handed to Antigravity through this plugin's send relay running
  inside the app, and delivery is confirmed when the continuation's marker appears in the
  conversation's transcript. There is no external queue to withdraw from.
- Its own runtime has no network code and no telemetry. It never checks for updates on its
  own: the Diagnostics page has a button that asks GitHub which release is newest, reads this
  repository's list of releases on api.github.com for a newer pre-release, and refreshes
  Desktop compatibility data from raw.githubusercontent.com — those requests happen only when a
  person presses it; Install another version... on the same page reads that whole list there
  only when a person opens it and confirms a version. The setup script downloads the release
  from GitHub. When a usage check is due, a hidden `agy usage --json` check and the resumed
  turn sent through Antigravity use the user's existing Antigravity sign-in. What these tools
  and commands return becomes part of this conversation and goes to Google with it.

## Setup notes

- The setup script is safe to run again with Antigravity closed; it does not reset existing
  settings or lose pending entries. When the user asks to repair or update it, tell them to
  close Antigravity and use the Dashboard (**Check for updates...** or **Repair installation**)
  or the setup program: if the installed version already matches, it repairs registrations and
  the plugin folder rather than downloading anything.
- An upgrade asks the running watcher to stop and waits up to a minute; it never ends it by
  force. If setup says the previous watcher is still running, it will exit when it finishes
  what it is doing; then `start_watcher` starts the new version. Do not end the process
  yourself.
- There is one installation, in `%USERPROFILE%\.antigravity-auto-resume`, and everything points
  at it: the watcher, the sign-in entry, the notification buttons, the settings window,
  this plugin's relay and tools, and the command line. If the user has two, that is a fault
  worth reporting, not a configuration.
- If setup reports that another auto-resume installation is already registered to start at
  sign-in, do not force it. Two watchers could resume the same task twice. Tell the user to
  remove the other installation first.
- The watcher keeps running after Antigravity is closed, and starts again at Windows sign-in
  once registered, though it can only send while Antigravity is running with this plugin
  enabled.
- Antigravity picks up a newly installed plugin without restarting the app; however, replacing,
  repairing or removing the plugin requires closing Antigravity first because its running relay
  and tool server hold the files.

## Removing it

**Remove** in Antigravity's plugin list deletes only the plugin folder and stops the relay. It
does not stop a watcher that is already running, does not remove Windows registrations, and
does not remove the installation in `%USERPROFILE%\.antigravity-auto-resume`.

Full removal requires **Antigravity closed**, because Antigravity holds the plugin's relay and
tool server files. Do not try to finish a full uninstall from inside Antigravity. Tell the user
to close Antigravity and remove the product in one of three ways:

1. **Settings > Apps** (`Antigravity Auto Resume`),
2. the setup program's **Remove**, or
3. `%USERPROFILE%\.antigravity-auto-resume\Uninstall.cmd` (add `-Purge` to also delete
   settings, pending recoveries and logs; without `-Purge` they are kept so a later install
   picks them up).

That uninstaller stops the watcher (if it cannot confirm the watcher stopped, it removes
nothing and says so), removes this installation's Windows registrations (sign-in entry,
notification sender, link handler, Start Menu and Apps entries), removes
`%USERPROFILE%\.gemini\config\plugins\antigravity-auto-resume\` (and empty
`sidecar_data\antigravity-auto-resume`), and deletes the program files in
`%USERPROFILE%\.antigravity-auto-resume`.

If you run the `uninstall` (or `uninstall --purge`) command in `plugin_setup.py` on its own,
it only stops the watcher and removes the Windows registrations (and with `--purge`, deletes
settings, pending recoveries and logs); it leaves the Antigravity plugin folder and the program
files behind. "Removed completely" is only true after the full uninstaller runs with
Antigravity closed.
