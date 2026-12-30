# Changelog

## v0.1.4 — A stop belongs to the quota of the model that stopped

> **The right quota for every stop.** A stop on a conversation's first message, or just after you picked another model, is counted on the quota of the model that stopped.

**Kind:** Bug fixes

Two faults, felt mostly in the advanced edition; the standard edition gets its share of the first. Nothing else changed.
*Check for updates* in the Dashboard brings v0.1.0 to v0.1.3 to this version, and what is waiting keeps waiting.

- **A stop goes by the model it names itself.** Your message does not say which model it went to. On a conversation's
  first turn, or after you had picked a model of the other quota, the app therefore knew no quota for the conversation
  or kept the earlier model's, although the error named the model that stopped. It now takes the error's word.
  - In both editions, a temporary error in such a turn no longer waits for the old reset of a limit that was lifted
    early.
  - In the advanced edition, such a stop is no longer left out of *Send now*, *Short retries when Antigravity is at
    capacity* and *Notice a usage limit that lifts early*; a message you left for later in that conversation goes when it
    is due; and *Continue with another model when a limit is reached* knows which model to go back to.
- **An Orchestrator is not offered as the other model.** *Continue with another model when a limit is reached* listed
  Antigravity's Orchestrators among the Gemini models. An Orchestrator hands the work to other models, so the feature
  could take its answer for the wrong model's and turn itself off. If you had picked one, pick another model; until you
  do, a stop waits for its own quota's reset.

Both were found, traced and fixed by [@WatchKitty](https://github.com/WatchKitty)
([#2](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/pull/2)).

## v0.1.3 — A conversation goes on being recovered after you edit or retry a message in it

> **Recovery after an edited message.** A conversation in which you edited or retried an earlier message is continued after a usage limit again, like any other.

**Kind:** Bug fixes

One fault of every version so far, in both editions. Nothing else changed. *Check for updates* in the Dashboard brings
v0.1.0, v0.1.1 and v0.1.2 to this version, and what is waiting keeps waiting.

- **A conversation with an edited or retried message is taken up again.** When you edit or retry an earlier message,
  Antigravity goes on writing at that message's step number, below the turns it replaces. The app read that as a damaged
  record and trusted nothing in the conversation from then on: every later usage limit in it was passed over, with
  nothing but a line in the log and in Diagnostics to say so. It now follows the turns that count, and a stop after an
  edit is recovered like any other, once. Found, traced and fixed by [@WatchKitty](https://github.com/WatchKitty)
  ([#1](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/pull/1)).
- **What was replaced stays replaced.** A continuation that you edited away is still known to have been sent, so it is
  not sent again, and it proves nothing about a later one. A stop left over from replaced turns is not taken for a new
  one. *Tokens a conversation has used* goes on counting what the replaced turns used.

## v0.1.2 — The advanced edition, and fixes to recoveries, the installer, the panel and every translation

> **The advanced edition.** A second edition for those who want more: the standard edition plus capabilities that are each off until you turn them on. The standard edition gets fixes, and stays what it is.

**Kind:** New features · Bug fixes · Languages

Every release now carries both editions. If you have v0.1.1 or v0.1.0, *Check for updates* in the Dashboard brings you
to this version of the standard edition, and what is waiting keeps waiting. To have the advanced edition, choose it in
its own setup program, or on an installed copy with *Install another version...* on the Diagnostics page; going back
works the same way and keeps your settings and what is waiting. [The two editions](EDITIONS.md) says what each
capability does, what it departs from, and which ones wait for a measurement.

### The advanced edition

Each capability starts off, is turned on by a person on the *Advanced features* page alone, says there what the
standard edition does instead, and works together with the others that are on.

**Recovering**

- **Continue with another model when a limit is reached.** Antigravity counts two quotas: Gemini's, and the one Claude
  and GPT share. When a conversation stops because one is used up and the other still has enough left, it goes on at
  once with the model you picked for the other quota, its effort included. You choose how much must be left, and
  whether it goes back to the first model once that quota is there again.
- **Recover `agy` CLI conversations.** A conversation you run with `agy`, in a terminal or with `agy -p`, that stops
  at a usage limit is continued once after the reset, with the same model and in the same folder, through one hidden
  `agy` that is told to use no AI credits. The conversation has to be closed in its terminal. It needs `agy` 1.6.1 or
  newer; rate limits and server errors of these conversations are not recovered.
- **Notice a usage limit that lifts early**, by looking every five minutes instead of waiting for the reset time;
  **Send now**, for one waiting recovery you choose; and **Short retries when Antigravity is at capacity**.

**Your own messages**

- **Queue messages for later**, after the turn now running, at a time, or every day or week; and **Send your own
  message when a limit resets**. Text only, each sent once, never into a running turn.

**Usage**

- **Usage meter** for both quotas, with a warning at the share you set; **Usage and token analytics**, which adds up
  tokens by day and project, keeps the counts only and saves them as CSV; and **Stop near a limit**, which holds what
  this product would send and stops no turn of yours.

**This PC**

- **Start with Antigravity**, **Restart the watcher if it stops unexpectedly**, **Wake this PC for a reset**, **Sleep
  or shut down after tasks you pick**, **Run on another Python version** and **Check for updates once a week**, which
  installs nothing by itself.

**From elsewhere**

- **Send notices to your phone or inbox**, through ntfy, a webhook, Telegram or e-mail.
- **Read this PC's status from a browser or a script**, with a token; and, each turned on apart, **let whoever holds
  the token pause and cancel**, and **open the status server to your local network**.
- **Control recovery from Telegram**; and, turned on apart, **let Telegram continue a held recovery and lift a
  pause**.
- **See your other PCs** through a folder you keep in sync yourself.
- **Compatibility report**, sent to this project as a pull request through `gh`, only after you type `send`.

What leaves this PC names waiting recoveries as task 1, task 2 and so on, never by a conversation's title or words.

### The standard edition: recoveries

- **The first retry of a temporary error goes when it is due.** After a rate limit, a server error or a timeout, the
  first look asked for a usage reading and then waited a quarter of an hour, though the reading came seconds later. A
  reading that failed no longer delays the next one either.
- **A temporary error is retried only on a usage reading taken after it.** The retry could go on a reading up to
  twenty minutes old, when the quota might have run out since or the account have changed.
- **After a limit that was lifted early, a later temporary error no longer waits for the old reset.** It is continued
  as soon as the live usage shows quota left. A stop at a usage limit still waits for its own reset.
- **A conversation that cannot be read for a moment keeps its recovery.** It was ended as if the conversation had gone
  on. One conversation that cannot be read no longer hides the limits of the others.
- **Conversations are read whatever your Windows account is called.** Where the user folder has "auth", "cred" or
  "token" inside its name, the guard that keeps this product away from sign-in files took every conversation for one,
  and nothing was recovered. It now looks at Antigravity's own folders and at the file's name.
- **A continuation another program holds for a moment is still sent.** On a busy PC a virus scanner could have the
  small file open that hands the continuation to Antigravity; the try was lost, or held as one that may have gone out.
- **A message that begins with "-" is sent.** A Custom message whose first line was a list item never went: it was
  refused before it was sent, and tried again each time.
- **Your quiet hours hold to the minute.** A message whose quiet hours began just before it was sent could still go
  out. They hold on the days the clocks change too.
- **After a long sleep, what fell due waits for you, and nothing else does**, with *Ask me after a sleep longer than*.
  Setting the PC's clock no longer counts as a sleep.
- **A later reset that a usage reading names is kept**, and quiet hours no longer use up the day after which a limit
  that does not lift is given up. A refused sign-in is never tried again, whatever else the error says.

### The standard edition: Dashboard, panel and setup

- **The panel's switch for one conversation works in Antigravity.** Antigravity kept the two tools with the longest
  names off, so the switch was refused; they are shorter now. A panel in a conversation you open again shows what is
  true now, not what was true when it was last drawn, and saving changes only what you changed on it.
- **What you choose in the Dashboard is done once.** Where its helper was slow to answer, the window asked for the
  same action again another way. It now waits, and where no answer comes it says that the action may or may not have
  been done.
- **Two settings changed at the same moment are both kept**, in the window and in the tray for example, and you are
  told when a change could not be saved. Settings, history and conversations open under a very long folder name too.
- **The setup window says that Antigravity or its command line `agy` holds this app's files, and has a *Try again*
  button.** It said only "exit code 1" and gave the reason in English in its log. Nothing is changed until they are
  closed, as before.
- **An installation, an update or a removal that was cut off can be run again to its end**, after a restart, a crash
  or a file in use. An update that was cut off starts the watcher it had stopped, and an uninstall checks every file
  it needs for a second try before it deletes the first one.
- **"Delete my settings and history" also deletes the copies of the recovery history the app had made.**
- **Installing again without the setup window keeps *Run at Windows sign-in* off** where you had turned it off.
- **An update that waited for its download no longer replaces a newer version** you installed meanwhile, and *Install
  another version...* that a restart cut off is put right by the next run.
- **A folder that already holds somebody's files is refused before anything changes**, a folder with square brackets
  in its name works on a first installation too, and a download with a missing or empty program file is refused with
  the file named.
- **The diagnostics file hides more**: paths with spaces, of WSL, of Linux and with variables, unusual e-mail
  addresses, your Windows user name in other capitals, and names and passwords in web addresses. Read the file before
  you share it all the same.
- **A conversation without a project folder no longer shows "[]" as its project**, and `enable` and `disable` in the
  skill say what happened, not that it worked.

### Languages

- **Every translation was corrected, in all 21 languages**, with the corrections made for Codex Auto Resume and a
  reading of the sentences only this app has. Forty English sentences that said something else than the app does were
  put right too.

### Not tried in the real app yet

- The advanced edition's sends rest on what was measured in throwaway conversations on Antigravity 2.42.0 and `agy` 1.6.1:
  one message with a named model both ways, and one into an `agy` conversation. This product has not yet done
  them by itself after a real stop: continuing with another model, recovering an `agy` conversation, a queued message, a
  message at a reset, and the short retries at capacity. A stop of the quota Claude and GPT share has not been seen yet.
- The status server has not been read from another device, nor Telegram's commands with the real service, nor *See your
  other PCs* with a second PC, nor the report's pull request through `gh`. Some PCs that sleep the modern way may not
  wake for a reset.

## v0.1.1 — Work started from a single message is continued, and the limits for one task count all of its continuations

> **Fixes for the standard edition.** A conversation that stops on its very first message is now continued after the reset, and a task's limits and its one-time words work as the guide says.

**Kind:** Bug fixes

Three faults of v0.1.0, all in the standard edition. Nothing else changed. *Check for updates* in the Dashboard brings
v0.1.0 to this version, and what is waiting keeps waiting. What v0.1.0's notes list as not tried in the real app yet
stands for this version too.

- **A conversation that stops on its very first message is taken up and continued.** Antigravity records such a message
  in a way v0.1.0 read as a history that had not caught up, so it passed the stop over: long work started from one
  prompt was never continued. A conversation with two messages or more was not affected.
- **The limits for one task hold again.** On Antigravity every stop of a continuation was counted as a new task, so
  *Stop after this many turns without progress*, the most continuations for one task and the later waits of *Custom*
  timing never applied; what held was the limit for one conversation in a day. A continuation's own stop now belongs to
  the task it continued. A usage limit that ends a turn after work was done still costs no continuation, so long work goes
  on from reset to reset.
- **Words for this time are deleted when their task ends without a send.** The words of a cancelled, expired or
  superseded task stayed in `config/once-words.json` on this computer, and after fifty of them no new ones could be
  added. They are now deleted as the guide and the privacy page say, the ones left behind by v0.1.0 too. Words that went
  with a continuation were always deleted.

## v0.1.0 — The standard edition's tools, panel and checks, and what is still to be watched

> **The standard edition, complete.** Antigravity now carries this product's settings panel, twenty tools and a skill, and the standard edition does what Codex Auto Resume v0.6.26's standard edition does, with the differences listed below.

**Kind:** New features · Feature changes · Bug fixes · Languages

**The final of 0.1.0, with a limit you should know.** The automated tests pass, and each piece the product relies on
on Antigravity's side was measured on Antigravity Desktop 2.38.0 with throwaway conversations. The installed app was
tried there on 2026-12-18: it recorded a real weekly quota stop with its reset, and the settings panel, the tools and
the skill worked inside Antigravity. **Its continuation after such a stop's reset had not been watched** when this was
published (the lists at the end say what else); it came on 2026-12-21, with 0.1.1 installed: one continuation, 76 seconds
after the reset. It carries
the standard edition only; the advanced edition is planned for 0.1.1. It is an unofficial tool: it is not made or
endorsed by Google.

### What changed since v0.1.0-beta

- **Where the relay is not on, the Dashboard, the panel and the health check say why**: "off (app closed)", as it may
  be, or "off (check the plugin)" while Antigravity is open and this product's plugin does not answer, as when it was
  switched off there; Diagnostics then says what to do. They said only that the relay was off or its heartbeat old.
- **The settings panel, twenty tools and a skill inside Antigravity.** The plugin now carries a local MCP server with
  the same tools the Dashboard's control layer offers, a settings panel (an MCP App that opens beside a conversation or
  as a page from the plugins sidebar, without a model turn) and a skill that tells Antigravity how the product works.
  A watcher started from the panel or from a tool keeps running after Antigravity closes. A tool the panel calls
  before the app has answered its first word waits for that answer.
- **The last quota reading is shown again, one line for each pool**, for example "Gemini: 5-hour 0% left · weekly 38%
  left · Claude and GPT: weekly 71% left", and it is in the status file for other tools. Only Antigravity's two pools
  are named in the standard edition.
- **The power action after usage-limit recoveries works on Antigravity.** The watcher now asks Antigravity whether a
  turn or a background task is still running, whether input is queued and whether history has caught up, and the
  action waits, and says what for, until all three are quiet. If that cannot be read, it waits.
- **Notices that a conversation needs you work on Antigravity**, for a failure that waits for a person and for a turn
  that has stopped moving.
- **The task-changed guard compares something.** It hashes the model of the conversation's newest turn and the
  workspace's `.git/HEAD`; it does not compare an approval mode, because Antigravity records none.
- **The watcher's self-check judges recovery on Antigravity.** It says when recovery cannot work here: the relay is on
  while the adapter is missing or history cannot be read, the relay refuses every request in a way no waiting cures,
  or the quota reading from `agy` has a shape this version does not know. It also names an error code Antigravity
  wrote that this version does not know, with how many turns failed with it, and says that Antigravity has to be
  restarted for the relay after an update.
- **The log says why a failed turn was not taken up**, and *Check why a failure was not taken up...* shows it.
- **The compatibility page has this PC's own report and "Reported by others" again.** A report sent to this
  repository is judged and filed as in v0.6.26, and `compat --import FILE` takes a compatibility data file offline.
- **A recovery that is due no longer waits for other conversations to finish.** The last look before a send read
  Antigravity's list of conversations only while its write-ahead log was empty, and it fills with any turn and empties
  about 30 seconds after the last one. It now reads the state Antigravity last saved; the conversation itself must still
  be fully idle.
- **A failed turn carries the time it stopped**, not the time of the message that began it, so a long turn that stops
  after recovery was turned on is taken up. Records of the beta keep their identity: nothing is sent twice.
- **Setup stops where Antigravity is not installed**, before it changes anything. An app in a folder of its own is found
  while it is open.
- **Setup, Diagnostics and `doctor` say what is not continued without `agy`.** An earlier usage limit's reset having
  passed no longer stands in for a live reading when a temporary error stopped the turn.
- **`doctor` counts what really is wrong**: Antigravity running without the plugin's relay, a version held back, or a
  history that cannot be read. An app that is closed is still no problem.
- **Check for updates and Install another version work.** They were switched off while only pre-releases were out, in
  the alpha and the beta themselves too: from either, update by running this version's setup program. For the same
  reason *Install another version...* does not offer those two.
- **`--antigravity-home` and `--agy-exe`** name Antigravity's data folder and the `agy` program for one command.
- **The relay works where Antigravity is installed in another folder**, and winget's texts speak of Antigravity.
- **The `agy` that reads the quota can start no other program**, so its own update check opens no window.
- **Settings offers no switch for the two kinds of failure Antigravity never names.**
- **Several homes are gone from the standard edition.** The setting that watched more than one Antigravity data
  folder is retired, with its documents and tests; the standard edition watches the one folder it finds.
- **Every word a person can read names Antigravity**, and a test keeps it so. The documents describe the tools, the
  panel and the skill, and say plainly what has not been watched yet.

- **The finished page of an update and of *Install another version...* stays until you close it,** even when the Dashboard
  under it is minimized or another program asks it to close; only a later update that is really running still closes it.
- **Switching to History or Pending while the Dashboard is still loading no longer shows the column headings, or an empty
  scroll bar, as a dark strip for a moment.**
- **While the Dashboard waits for GitHub, quiet placeholder bars show where the answer will be:** *Check for updates*, the
  list in *Install another version...* and a refresh of the compatibility data.
- **The Log window always shows the whole time of each line**, however long the line beside it is.
- **An open Dashboard reads the conversations' records once for its list**, not once for each saved recovery, and shows
  the same names.
- **A notice raised just as the watcher ends is still shown.**
- **The watcher keeps at most 256 KB of its record file in memory**, where it could reach 2 MB.
- **Going to an older version that keeps its records in another form starts the watcher again** after the install, or says
  how to start it; and no wait of the installer is stretched by a clock that is set back.
- **The setup window's list of steps goes on with the run when a setup program uninstalls**: it stood on *Unpacking*
  while the Dashboard was closed and the watcher removed.
- **History is one timeline you can sort and filter,** newest first. A click on a column heading sorts by that column and a
  second click reverses it; filters above the list narrow it by conversation, kind, outcome and date, and *Clear filters*
  shows everything again.
  - **The date filter also takes a period of your own**: *Custom...* opens a small window where you choose the last hours or
    days, as many as you set, or two dates with every day between them, both included.
- **The power action's card in Settings (*When usage-limit recoveries finish*) has a *View logs...* button** under its
  *Last time* line. It opens the Log window already searched for the power action's lines.
- **Diagnostics shows the watcher's memory now under its peak.** *Current memory* is read from the running watcher's own
  process only when the Dashboard asks, and is not shown while the watcher is not running or cannot be read.
- **With the `ANTIGRAVITY_AR_NO_POWER_ACTION` environment variable set, no power action is offered or taken:** the
  Dashboard offers none and its power card says so in one line, and the watcher's check before a countdown says it is
  unavailable.
- **The Antigravity Desktop card in Diagnostics has a *Worked here* line:** how many recoveries made on this computer with
  that exact version of Antigravity Desktop recovered, failed or neither, or "none yet". It is counted from this
  computer's own records, is sent nowhere and changes no verdict; where the log cannot place them it shows "-", never
  "none yet". A *Send route* line says how a continuation goes: through this product's Antigravity plugin.

### Where it differs from Codex Auto Resume v0.6.26 on purpose

- A message handed to Antigravity cannot be taken back. **Don't resume**, **Cancel** and **Pause** stop only what the
  relay has not taken yet; a send whose result is uncertain is never sent again.
- A rate limit, a server error or a timeout is continued only with `agy` installed to read the quota. Without it
  those stops wait for you; quota stops are still continued after their reset.
- Two kinds of failure Antigravity does not name are not offered as switches.
- A turn cut off by closing the app is left to Antigravity, which continues it at its next start.
- Only conversations of the desktop app are recovered, and nothing is sent while Antigravity is closed. Setup, an
  update and the uninstaller ask you to close Antigravity while it holds the relay's files.
- The compatibility data treats every Antigravity version as compatible until a record says otherwise, and you can
  refresh it; there is no per-version check of a capability's route in the standard edition.
- **Open beside the chat** is not offered.
- Several homes are retired (above).
- The English documents only; the Korean ones follow.

### What has not been tried in the real app

- The continuation after a real quota stop's reset, by the installed app. A weekly stop of the Gemini pool was recorded
  with its reset; a 5-hour stop and a stop of the Claude and GPT pool are recognised from the app's records and have not
  been seen.
- A stop by a rate limit, a server error or a timeout, continued by the installed app after a live reading from `agy`.
- The notices on screen and the tray's popup opened by a real click on its icon.
- The power action after a real recovery, and the needs-you notices, which were tested over synthetic data only.
- What Antigravity does when the plugin's folder is deleted by hand, outside its own menu.

## v0.1.0-beta — Antigravity's own words in every language, and a live acceptance ready to run

> **The beta of Antigravity Auto Resume.** The screens, the notices and the documents now speak of Antigravity, a stop asked of a watcher that has just started reaches it, and the procedure for trying the whole product on a real Antigravity Desktop is written.

**Kind:** Feature changes · Languages · Bug fixes

**A pre-release, a beta.** Like the alpha, it **has not yet been tried end to end on a real Antigravity installation**:
the automated tests pass and each piece it relies on was measured on Antigravity 2.0, but a whole stop, wait and
continuation by the installed app has not been run yet. The final 0.1.0 follows once it has, and once the standard
edition does everything Codex Auto Resume v0.6.26's standard edition does, the tools and the settings panel inside
Antigravity included. Update checks and Install another version are not switched on yet: a later version is installed
by running its setup program. It carries the standard edition only. It is an unofficial tool: it is not made or
endorsed by Google.

### What changed since v0.1.0-alpha

- **Antigravity's words in all 22 languages.** The notices, the tray, the Dashboard, the setup program and the help
  say Antigravity where the alpha still said Codex. The tray's tooltip says how many recoveries are running ("2
  running"), so it fits the 127 characters Windows gives it in every language. The notification switch for a
  conversation that credits or a spending limit stopped is called "Credits or spending limit"; it said "Blocked by
  policy". An exported diagnostics file is named `antigravity-auto-resume-diagnostics-...`.
- **The Antigravity Desktop's version is checked against compatibility data** that ships with the release and that a
  refresh you ask for can update. A version the data marks incompatible holds every send; the check never lifts a
  restriction.
- **A stop asked of a watcher that has just started reaches it.** Stop watcher, an update and the uninstaller ask
  again until the watcher has taken the request, where a request made in its first moments could be missed.
- **Repair installation in the Dashboard puts the Antigravity plugin back** when it is missing or damaged, as the
  setup program's repair already did. It repaired everything else and said it was done, while nothing could be sent.
- **The watcher looks again for what an update set aside**, a few seconds to ten minutes later, once the install has
  let go of the files, instead of only when the watcher next starts.
- **The documents describe this version**: the guide, privacy, security and support pages name Antigravity's checks,
  the send relay and the compatibility data, and say plainly what is not done yet. Codex Auto Resume's own evidence
  files are gone from the repository.
- **A live acceptance procedure for a real Antigravity Desktop** (docs/LIVE_ACCEPTANCE.md), with a validator for the
  files it produces: what to record at each of fifteen steps, AI-credit overages off before any turn, and a real quota
  stop only.
- The pictures show this version.

## v0.1.0-alpha — The first release: Antigravity conversations continue on their own after the quota resets

> **The first Antigravity Auto Resume release.** It continues a Google Antigravity 2.0 desktop conversation that stopped at its quota, once, in that same conversation, after the reset.

**Kind:** New features

**A pre-release, an alpha.** This is the first release of Antigravity Auto Resume, published as a pre-release; the final
0.1.0 follows if nothing is found wrong. **It has not yet been tried end to end on a real Antigravity installation**:
the automated tests pass, and the pieces it relies on were each measured on Antigravity 2.0 (how a quota stop is
recorded, its reset time, and sending into one exact conversation through the plugin), but a whole stop, wait and
continuation by the installed app has not been run yet. Some screens still say Codex where they mean Antigravity.
Update checks and Install another version are not switched on yet: a later version is installed by running its setup
program. It carries the standard edition only. It is based on
[Codex Auto Resume v0.6.26](https://github.com/songyb111-gachon/codex-auto-resume-windows), and it is an unofficial
tool: it is not made or endorsed by Google.

### What it does

- **It sees a quota stop in Antigravity's own records.** The watcher reads Antigravity's local data read-only - the
  conversation summaries and the conversation's step records. A stop is the app's own "quota reached" record, which
  carries the reset time; the "0% left" display alone is not a stop. Antigravity counts Gemini models and Claude/GPT
  models against separate quotas: the product waits for the quota that stopped the conversation, never continues it
  because the other one is free, and never switches its model.
- **It continues that same conversation once, after the reset.** When the reset time written in the stop has passed,
  it sends one continuation message into exactly that conversation, found by its UUID, never "the latest", a title or
  a folder. It sends only while the Antigravity desktop app runs, whether or not the conversation is open in view,
  and only when the conversation is fully idle: no turn and no background task still running.
- **It also continues a temporary stop, when the quota allows.** It reads the error code Antigravity records with
  the failed step. Besides the quota stop (HTTP 429 with `QUOTA_EXHAUSTED`), it continues a short rate limit
  (`RATE_LIMIT_EXCEEDED`, or a bare `RESOURCE_EXHAUSTED`), server trouble (`UNAVAILABLE`, `INTERNAL`, an HTTP 5xx, model
  capacity exhausted, prefill queue overloaded) and a timeout (`DEADLINE_EXCEEDED`), the way Codex Auto Resume did:
  only once Antigravity has finished retrying the step itself, after the engine's bounded backoff (a wait the server
  asked for is the least first wait), and only when a live reading of that conversation's quota pool shows quota
  left.
- **It reads the quota with `agy usage --json`.** That reading runs hidden (no console window, no shell, no input), at
  most once every 5 minutes, on a background thread; it starts no conversation and no turn and sends no prompt, and
  only per-pool numbers are kept from it, never its text. `agy` is found at its default place or on PATH; the product
  does not install it. Without `agy`, or when its reading fails, temporary stops are not continued; quota stops still
  are, after their reset.
- **It leaves alone what a person must handle.** AI-credit and spend-cap errors, account verification and Terms of
  Service actions, and an expired sign-in are never continued: a person must act, and a send could spend money. Nor is
  any unknown error, or a turn cut off by quitting or closing the desktop app, which Antigravity continues by
  itself at its next start.
- **It sends through its own Antigravity plugin.** The setup program copies the plugin into Antigravity's plugins
  folder (`%USERPROFILE%\.gemini\config\plugins\antigravity-auto-resume\`); Antigravity turns it on by default and
  starts its send relay, which sends exactly one message into one conversation when the watcher asks and does nothing
  else. The token Antigravity gives the relay is used only to send, never stored or logged. Switch the plugin off in
  Antigravity (Customizations > Installed, Disable on its card) and the product sends nothing, and says so.
- **It proves delivery and never sends twice.** A send counts as delivered only when the product's marker shows in a
  new user turn of that exact conversation, read from the conversation's own local record; the relay accepting it is
  not enough. A send that cannot be confirmed is never repeated.
- **It never spends AI credits on its own.** It sends a quota stop's continuation only after the reset, and a
  temporary stop's only when the reading shows quota left, so the turn draws on quota.
  With AI credit overages on, Antigravity does not stop at all, so there is nothing to resume.
- **What it never does.** It never starts Antigravity, runs `agy` to send or start a turn, calls the app's private
  interfaces, reads or stores a token, or writes Antigravity's settings. It runs beside an installed Codex Auto Resume, with its own
  folder (`%USERPROFILE%\.antigravity-auto-resume`), names and registrations, and never touches it.
- **Everything else comes from Codex Auto Resume.** The Dashboard and its settings, the notification-area icon and
  its popup, the notices, quiet hours, the power action, start at sign-in, the setup program, uninstall (which keeps
  your settings and pending recoveries unless you purge them), the privacy rules and the twenty-two languages work
  as they did there.
