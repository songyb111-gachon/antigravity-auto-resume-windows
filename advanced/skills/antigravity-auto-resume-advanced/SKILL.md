---
name: antigravity-auto-resume-advanced
description: What the advanced edition of Antigravity Auto Resume adds to the standard one, and the rule for its opt-in capabilities - only the user turns one on, in the Dashboard. Use alongside antigravity-auto-resume when the user asks about the advanced edition, which edition is installed, or an advanced capability.
---

<!-- ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's. -->

# Antigravity Auto Resume, advanced edition

The advanced edition is the standard edition plus capabilities that go further than the
standard edition's own rules allow. Each one is off until the user turns it on, one at a time,
after reading a plain statement of what it does, what the standard edition does instead, which
rules it departs from, what can go wrong and how to stop it.

Everything in the `antigravity-auto-resume` skill applies here unchanged: the tools, the commands,
the two kinds of id, how to report results and how to remove the product. This file adds only
what the advanced edition changes.

Windows only.

## Which edition is installed

An installation names its edition in one word: `Standard`, `Advanced`, or
`Advanced - not loaded`. The last means the advanced edition is installed but its own code
could not be loaded, so the installation is doing exactly what the standard edition does and
nothing more. Say so plainly and offer the setup script's repair path from the
`antigravity-auto-resume` skill. Never describe an installation in that state as having any advanced
capability.

## What it can do

Every capability is off until the user turns it on, so an advanced installation with nothing
turned on behaves exactly as the standard edition does. Do not describe capabilities from
anywhere else, and do not present one as active unless `list_advanced_capabilities` says it is.

- **Start with Antigravity** (`start_with_codex`). When Antigravity starts the plugin server,
  start the watcher independently if recovery is enabled and a deliberate stop, installation,
  policy or unsupported process context does not prevent it.
- **Recover agy CLI conversations** (`other_sessions`). Detect the CLI store's usage-limit stops,
  wait for their reset and a positive live reading in the stopped model's pool, and continue the
  exact conversation through a hidden agy run from its working folder. An open terminal waits.
  Approval requests cannot be answered in the hidden run. AI credits are switched off for that run,
  and nothing is sent without a live reading that says quota is left.
- **Wake this PC for a reset** (`wake_for_reset`). Set a process-owned wake timer for the earliest
  waiting usage-limit recovery, less the chosen lead, where Windows allows wake timers.
- **Power after selected tasks** (`power_after_tasks`). Sleep, hibernate or shut down once the
  selected conversations have finished as chosen, including any recovery, and core's safety
  checks and countdown pass. Unknown task status waits.
- **Restart the watcher after a crash** (`crash_restart`). If the watcher stops unexpectedly,
  the supervisor restarts it within its retry limits. A deliberate stop stays stopped.
- **Usage meter** (`usage_meter`). Shows the Gemini and Claude/GPT pools' five-hour and weekly
  usage windows and optionally warns near each limit. The hidden agy usage reader is shared
  with recovery; if it is unavailable, there is no reading.
- **Usage and token analytics** (`usage_analytics`). Adds up the token counts of the model calls by
  day for each project, and shows how fast each limit is being used. Only counts are kept, for 90 days,
  never the text of a conversation; they can be saved as a CSV file. Where the
  calls of a subagent are counted is not measured yet. It needs the usage meter, which is turned on with it.
- **Stop near a limit** (`usage_pause`). Once a window the user lets it act on reaches the chosen
  percentage, nothing of the product's own is sent into that quota pool until the window resets; the
  other pool goes on. It does not stop a turn already running. A recovery sent with Send now goes all
  the same. It needs the usage meter, which is turned on with it.
- **Notice a usage limit that lifts early** (`early_reset`). While a conversation waits for a limit
  to reset, Antigravity's usage is read about every five minutes, once for every waiting conversation.
  Two readings at least five minutes apart that show quota in both windows of its own pool continue
  it before its reset; it only reads, and never sends anything to open a usage window.
- **Continue with another model when a limit is reached** (`pool_switch`). When a conversation stops
  at a usage limit in one quota pool (Gemini, or Claude and GPT) and the other pool has enough quota
  left in both windows on a live reading from after the stop, continues the conversation at once on
  the model the user picked for the other pool, if `agy models` listed it within ten minutes. The
  models are picked on its card in the Dashboard; with none picked it does nothing. Antigravity's own
  model picker follows the switch. If another model answers than the one asked for, it turns itself
  off. When the first pool has room again, the next continuation goes back to the first model, unless
  the user chose to stay or picked another model in Antigravity.
- **Send now** (`send_now`). A confirmed request for one waiting recovery skips its own retry
  schedule, cooldown and personal attempt budget after its reset, while all other gates still run.
  Both windows of its quota pool must be available live. The request expires after 15 minutes.
- **Short retries when Antigravity is at capacity** (`capacity_retry`). The measured capacity
  and overload errors use short retry intervals, respecting server RetryInfo and live quota
  in the conversation's pool. Other failures retain the standard retry policy.
- **Send your own message when a limit resets** (`reset_message`). One message of the user's own for one
  conversation, written in the Dashboard, sent once when the five-hour or weekly window they picked - of
  the Gemini quota or the one Claude and GPT share - has reset, the next time or a later one. It goes in
  the place of a recovery waiting there for the same reset, never into a running turn, and with the model
  the conversation already uses. Resets missed while the PC was off are counted on only when the user
  says so. Once sent, it cannot be taken back.
- **Queue messages for later** (`prompt_queue`). The user's own messages for one conversation, written in
  the Dashboard: after the turn now running, at a time, or every day or week. Each is sent once, as
  written with a marker, never into a running turn; a recovery waiting in the conversation goes first.
  Text only. Once sent, a message cannot be taken back.
- **Push notices** (`push_notices`). The watcher can relay the notices the user chooses to the
  channels they configure in the Dashboard. The user controls the destinations and may turn
  the capability off at any time.
- **Check for updates once a week** (`idle_update_check`). While no recovery is waiting or
  running, the watcher can perform the Dashboard's update check once a week. It refreshes
  Antigravity Desktop compatibility data and shows a notice if an update is offered. The
  notice opens Diagnostics, where the user can install it. The check installs nothing.
- **Choose which Python runs the product** (`python_choice`). The user can choose a supported
  Python in the Dashboard of an installed copy. The product checks the interpreter before
  using it. The bundled Python remains available.
- **Read this PC's status from a browser or a script** (`local_api`). While it is on, a small server on
  this PC alone answers what the status file holds, and the waiting recoveries as task 1, task 2 and so
  on, never by name, to a request that carries its token. It changes nothing and sends nothing.
- **Let whoever holds the token pause and cancel** (`local_api_actions`). With the status server on, the
  token also pauses recovery and cancels one waiting recovery by its place on the list just read. There
  is no way to resume from outside.
- **Open the status server to your local network** (`local_api_lan`). The server also answers other
  devices that hold the token. The connection is not encrypted, and no firewall rule is changed.
- **Control recovery from Telegram** (`telegram_remote`). The bot paired for notices also takes the
  commands of that one chat: the status, the list, cancel one task, pause. Answers carry task numbers and
  state words alone.
- **Let Telegram continue a held recovery and lift a pause** (`telegram_continue`). The paired chat may
  also let one held recovery go on and lift a pause. Neither sends: the watcher still checks everything.
- **See your other PCs** (`fleet_view`). This PC writes its status every five minutes as one small file
  into a folder the user keeps in sync, and the Overview lists the files of their other PCs. It acts on
  no other PC and contacts none.
- **Compatibility report** (`compat_report`). Writes the Diagnostics page's report of this PC's own
  records for one Antigravity version. The user reads the whole file, and only after they type `send`
  does their own GitHub CLI open a public pull request with it.

## Control

Use `list_advanced_capabilities` to read which capabilities this installation offers and
their current states. Use `disarm_advanced_capability` with the exact capability id to turn
one off, or `disarm_all_advanced` to turn all off.

**Never turn a capability on** for the user. They can do that only in the Dashboard, after
reading its statement and confirming the choice there. If a user asks to turn one on,
explain what it does and tell them where to find it on Advanced features.
