# The Antigravity plugin

This project keeps the recovery engine small, local, conservative and fail-closed. The one
thing it cannot do from outside Antigravity is put a message into a conversation: Google
Antigravity lets only a process the app itself runs do that. So the product ships a small
Antigravity plugin whose send relay carries the watcher's one message, when the watcher asks,
into the one conversation it names — and which also brings the product's skill, twenty MCP tools
and settings panel into Antigravity.

The plugin is a **thin courier and front end**. It holds no recovery logic and decides nothing: it
does not detect a stop, read a reset time, choose a conversation or decide when to send. None of
its tools or skill commands sends a continuation; the watcher stays the only thing that recovers,
and the plugin's relay sends what it is handed or refuses it.

```
watcher         ->  request file in the product's folder  ->  send relay (run by Antigravity)  ->  that one conversation
Antigravity UI  ->  plugin skill / MCP tools & panel      ->  control layer / CLI              ->  the same state
```

## Layout

The plugin is the folder `antigravity-plugin/` in this repository, plus the skill in
`skills/antigravity-auto-resume/SKILL.md`, which setup copies into the installed plugin folder
(`scripts/plugin_setup.py`, `PLUGIN_FILES`). It is kept separate from `.agents/` on purpose:
Antigravity loads anything under a workspace's `.agents/` folder into the agent working there, so
the product's plugin never lives there.

| Path | Purpose |
| --- | --- |
| `plugin.json` | The plugin manifest: its name `antigravity-auto-resume`, the name Antigravity shows (*Antigravity Auto Resume*), a one-line description and the product's version. Nothing executable. |
| `sidecars/relay/sidecar.json` | Declares the one sidecar, *Auto Resume relay*, that Antigravity starts: the product's bundled `pythonw.exe` running `run_relay.py`, restarted by Antigravity only if it fails. |
| `sidecars/relay/run_relay.py` | The send relay itself (below). |
| `hooks.json` | One passive `Stop` hook (below). |
| `scripts/on_stop.py` | What that hook runs. |
| `mcp_config.json` | Declares one local stdio MCP server, key `resume`: the product's bundled `pythonw.exe` running `mcp/run_mcp.py` against the installed product's code, with its working folder set to the product's folder, no environment set and no network. |
| `mcp/run_mcp.py` | Entry point that adds the installed `app\src` to `sys.path` and runs `antigravity_auto_resume.mcpserver.main`. |
| `skills/antigravity-auto-resume/SKILL.md` | Copied from `skills/` by setup (`PLUGIN_FILES`). Tells Antigravity how to use the tools and, when they are not available, the command line. |

`sidecar.json`, `hooks.json` and `mcp_config.json` are templates. The interpreter, the product's
installed code and the product's folder are not known until the product is installed, so the setup
program fills them in with absolute paths for the copy it installs (`antigravity/relay.py`,
`render_plugin_commands`) — because Antigravity expands nothing in an MCP server's `command` — and
refuses a path it cannot write into the hook's command line safely.

## Where it is installed

The setup program copies the plugin folder, with those templates filled in, to Antigravity's own
plugins folder:

```
%USERPROFILE%\.gemini\config\plugins\antigravity-auto-resume\
```

That folder is the only thing the product writes under `%USERPROFILE%\.gemini`. It does not
write Antigravity's settings (`config.json`), its projects or anything else of Antigravity's;
Antigravity records the plugin's state there itself.

**Antigravity turns it on by itself.** A plugin copied into that folder is picked up while the
app runs, with no restart, and it is on by default: its relay starts within a second or two, with
no separate switch to turn on. That was measured on the Antigravity desktop app 2.38.0
(2026-12-11); Antigravity's documentation says a sidecar stays off until it is enabled, and for a
plugin's sidecar that did not hold. In the app it shows under **Customizations -> Installed** as
*Antigravity Auto Resume*, and its relay under that plugin's **Automations** tab by its name,
*Auto Resume relay*.

**Antigravity starts and stops the relay.** The relay is a child of the app's own language server.
It starts when the app starts, ends when the app closes, and starts again with the app. The
product never starts it, never starts Antigravity and never runs `agy` to send or start a turn
(the one `agy` command it runs, `agy usage --json`, only reads the quota, hidden). So the product can
continue a conversation only while the Antigravity desktop app is running; while it is closed, a
conversation whose reset has passed waits for the app to run again.

## What the send relay does

The relay waits in Antigravity's process tree for a request from the watcher. A request is a small
JSON file the watcher writes into the product's own folder,
`%USERPROFILE%\.antigravity-auto-resume\relay\requests\`, never into Antigravity's. For each one,
the relay:

1. **Takes it, once.** It moves the file out of the drop folder by renaming it and leaves a
   content-free claim under its id, so a request is handled by one relay, one time, even if two
   relays saw it.
2. **Checks it** before anything is started, and refuses it with a reason when any check fails:
   - the request is in this product's format, with an id that matches its file name;
   - it was written within the last 30 seconds and has not expired;
   - the conversation is named by its exact id (a UUID), never "the latest", a title or a folder;
   - the text is one message of at most 4,096 characters, not empty and not starting with a dash;
   - it is addressed to **this** relay - the running relay's process id and start time, which the
     watcher read from the relay's heartbeat - so a relay started later never takes a request meant
     for the one before it;
   - it is addressed to this Antigravity home, and the conversation is idle there at that moment: a
     conversation running a turn is never sent into.
3. **Sends exactly one message into exactly that conversation**, with the app's own command
   (`agentapi send-message --as-user <conversation id> <text>`, run windowless and without a
   shell, so the text is never expanded), and waits at most 20 seconds for it.
4. **Writes one result** - `sent`, a refusal with its reason, `expired`, `timeout`, or the exit
   code of a send that failed - to `relay\results\`, and one line with the same codes to
   `relay\relay.jsonl`. Results carry the request id and codes, never the text or the conversation.

Then it waits for the next request. Every two seconds it writes a heartbeat (`relay\heartbeat.json`:
its process id, when it started, when it last beat and the product version), which is how the
watcher knows it is running. It removes results after a day, claims after an hour, and its own
half-written files after 30 seconds.

**It never retries.** A request that was refused, expired, timed out or failed is answered once and
is finished. Whether to try again later is the watcher's decision, and the watcher never re-sends a
continuation whose delivery is uncertain.

**"Sent" is not delivery.** The relay's `sent` means only that Antigravity accepted the message.
The watcher counts a continuation as delivered only when its marker,
`[antigravity-auto-resume:<16 hex>]`, appears in a new user turn of that exact conversation, read
from the conversation's own local record. A request that ends in a timeout, or with no answer at
all, may or may not have reached the conversation, so it is recorded as uncertain and never sent
again. A request nobody took when the watcher stopped waiting is withdrawn, and it can be withdrawn
only if the relay had not taken it yet.

## What the relay never does

- It never sends anything the watcher did not ask for, never a second message for one request, and
  never into a conversation other than the one named.
- It never chooses or changes a conversation's model. The message goes into the conversation as it
  is, on the model it already uses.
- It never reads, stores or logs a token. Antigravity starts the relay with its own environment,
  which includes the values its `agentapi` command needs; the relay passes that environment to the
  one command it runs and uses it for nothing else.
- It never calls Antigravity's private interfaces, reads its credentials or writes its settings.
- It never reads conversation content, titles or the reply. Its files hold ids, times and codes.
- It opens no network connection of its own. The send goes through Antigravity's own command.
- It never takes a message back: once Antigravity has accepted one, nothing withdraws it.

## The passive Stop hook

The plugin declares one hook, on Antigravity's `Stop` event, which Antigravity raises at the end
of every turn in every conversation (a plugin's hook is global). It is passive: `scripts/on_stop.py`
reads and discards what Antigravity hands it, writes one file, `relay\stop.json` in the product's
folder, holding only the word `stop` and the time, and answers Antigravity that the turn may stop.
It never continues a turn, never sends anything and never records which conversation stopped.
Nothing in this version reads that file; what the watcher decides comes only from Antigravity's own
records.

## The MCP server

*Built from Antigravity's documentation, and from a throwaway probe plugin of the same shape that was opened
on Antigravity Desktop 2.38.0 (2026-12-15): its stdio server, declared with an absolute `pythonw.exe` command
and a `cwd`, started with no console window; both of its entry points opened by hand with no model turn; and
a call made by its page, a read and one marked as a write, ran with no approval card. This product's own
server, panel and skill, and four of its tools, were then seen working there (2026-12-18): before each tool
the model ran, one that only reads included, Antigravity asked "Allow using this MCP tool?" with the tool's
name and four choices.*

`antigravity-plugin/mcp_config.json` declares one local stdio MCP server under key `resume`
(which Antigravity namespaces as `antigravity-auto-resume_resume`). The key is that short because Antigravity 2.42.0
turns off a tool whose whole name - `mcp_`, plugin, server and tool - is longer than 64 characters.
Setup renders absolute paths into `command`, `args` and `cwd` (`antigravity/relay.py`,
`render_plugin_commands`) because Antigravity expands nothing in a server's `command`: the server
runs the product's bundled `pythonw.exe` with `-I -B -X disable-remote-debug`, launching
`mcp/run_mcp.py` against the installed `app\src` with `--home` pointing at the product's folder,
its working folder set to the product's own folder, no environment variables set and no network.
The release archive still ships `mcp/antigravity-auto-resume-mcp.exe` (`gui/McpLauncher.cs`) and
`.mcp.json` because published setup scripts require those files in the archive; Antigravity does
not run `antigravity-auto-resume-mcp.exe`.

The server exists so the product can be managed from inside Antigravity — status, pending
recoveries, settings, pause and resume, cancel — and so those actions mean the same thing they
mean everywhere else, because every one of them goes through the same validated control layer
(`Control`) the Dashboard's bridge uses. Where the command line offers the same action, both end
in the same store operations.

It is a front end and nothing more. No tool detects a failure, reserves an interruption or sends a
continuation; the watcher stays the only thing that recovers, and it keeps running when this server
is not. The server starts no watcher on its own at handshake. Antigravity ends its plugin servers
and everything below them when it quits, so what `start_watcher` starts when asked is started
outside that process tree and keeps running after Antigravity closes (measured on Antigravity
Desktop 2.38.0). One thing could still end it: a Windows job object that ends what it holds, which
that version does not use for its plugin servers. The server reads the job each time (`ends_with_job`)
and carries `ends_with_antigravity` in its reply, so where that is so both the tool reply and the panel
say that the watcher stops when Antigravity closes, if not sooner, and name a start that outlives Antigravity (opening Antigravity Auto Resume from the Start menu
once Antigravity has closed, or turning on **Run at Windows sign-in** in the Dashboard).

Two tools change *when* the watcher next looks at a record: `retry_now` moves a waiting record's
next check to now, and `reset_recovery_budget` returns an exhausted record to waiting with its
recovery attempts and its no-progress count reset to zero. It does not switch recovery for that
conversation back on (if that conversation is off, the reply says so and nothing runs until it is
switched on), and it can be used at most three times for one task. Every gate still runs. That is a
property of the surface, not a rule the model is asked to follow: there is no call that retries an
unclassified failure, resolves a conversation by anything other than its exact id, resends an
uncertain submission or forces a send.

### The tools, and which ones Antigravity asks about

The server offers twenty tools (`src/antigravity_auto_resume/mcp/tools.py`, `mcp/server.py`). Nine
of them carry MCP's `destructiveHint: true` annotation and eleven do not (six read-only tools and
five that only reduce or delay automation).

| Tool | What it does | Marked destructive |
| --- | --- | --- |
| `open_settings` | Shows the settings panel (and returns the snapshot it draws from). Read-only: opening it changes nothing. | no |
| `get_status` | Whether recovery is on, `observe_only`, whether the watcher is running, `startup_enabled`, counts by state and public code, the version and edition code, the current settings (with any engine path shown only as `<set>` or null, never a path), `watcher.usage` (last reading's numbers and times, or null), `watcher.self_check` (closed codes or null), `power_action` while its file exists (closed words and times, no id), and public Desktop facts under `desktop` and `watcher.compatibility` (`home_found`, `relay`, `relay_reachable`, `app`, `version`, `agy_found`, `version_source` as a code, `compatibility` code, and `compatibility_data` source and sequence). Leaves out the install path and every local path. | no |
| `list_pending` | Pending recoveries with their full 64-character interruption ids, conversation UUIDs, stored state, public code, reason, overlays and attempt counts. With `include_finished: true`, the newest finished recoveries as well, 200 rows at most and none that *Clear history* hid; the answer says when older ones may be missing. (The `pending` CLI command prints only the first 16 characters of each interruption id; `list_pending` returns it in full.) | no |
| `get_recovery_statistics` | How many interruptions were detected, how many continuations were sent, how they ended, and the median waits, over the last `days` days or all time. Counts only; no ids. | no |
| `get_recovery_timeline` | One interruption and everything that continued it, as event codes, receipts and times. No prompt, reply or error text. | no |
| `preview_recovery_message` | The exact text the watcher would send for one recoverable kind of interruption, under the current settings or with an unsaved Interface language, Continuation language, Message style or Custom mode. Built by the same function the watcher sends with. Accepts no Custom text; saves nothing and sends nothing. | no |
| `pause_auto_recovery` | Global pause. The watcher sends nothing while paused: a continuation stopped before publication at the launch guard or unlinked unclaimed returns to waiting with its attempt back; once the relay accepts a request nothing withdraws it, and an uncertain submission is never resent. | no |
| `retry_now` | Moves a waiting record's next check to now. A postponement or an objection window still ahead is not shortened: the reply gives that later time. | no |
| `turn_off_power_action` | Turns off the power action after usage-limit recoveries, if it is on, so this PC is not put to sleep, hibernated or shut down when they finish. Takes no arguments. No tool turns it on: only the Dashboard does. | no |
| `postpone_recovery` | Holds one exact waiting record back — 30 minutes, an hour, three hours, until 09:00 tomorrow, or a number of minutes up to a week — named by both its interruption id and its conversation id, and only ever later. Sends nothing. | no |
| `disable_conversation_recovery` | Switches recovery off for one exact conversation, its later interruptions included, and cancels what it has waiting. | no |
| `resume_auto_recovery` | Undoes a global pause. | yes |
| `enable_conversation_recovery` | Switches recovery back on for one exact conversation. Nothing is sent; every check still applies. | yes |
| `update_settings` | Changes user-facing settings: the Interface language, the recovery categories, the limits, the notifications, the continuation message's language, style and Custom mode, the theme and the panel's own theme, quiet hours, how a conversation resumes, Observe only, what a conversation seen for the first time gets, which projects may resume, the Custom retry waits and jitter, the time ceiling, the task-changed and context-cost guards, what waits after a long sleep and waiting for an internet connection — each drop-down's choices or a custom value within the range its schema describes. Refuses Custom message text (below), project lists (Dashboard/popup rows only), advanced settings and Windows-only preferences. | yes |
| `restore_default_settings` | Puts every setting back to its recommended value — the Design to Soft and Reduce motion off among them, though Antigravity can set neither. | yes |
| `cancel_recovery` | Stops the named interruption and every record that continues it. One that was never sent is cancelled outright; a turn already running in Antigravity is not stopped. The conversation itself stays switched on. | yes |
| `reset_recovery_budget` | Returns an exhausted record to waiting, as above (at most three times per task). | yes |
| `release_hold` | Lets one exact record that waits for a person continue, named by both its interruption id and its conversation id. Nothing is sent by it; every check still runs, and a postponement or quiet hours still apply. | yes |
| `clear_recovery_history` | Hides finished recoveries from the history. Deletes nothing and cancels nothing; a recovery that may still change stays visible, and hidden rows still count for every safety check. | yes |
| `start_watcher` | Starts the watcher the installer starts, if it is not running. It keeps running after Antigravity closes; where Windows says Antigravity's job ends what its plugins start, the reply says it stops when Antigravity closes, if not sooner (`ends_with_antigravity`, read from the job each time), and names a start that outlives Antigravity: Antigravity Auto Resume in the Start menu once Antigravity has closed, or Run at Windows sign-in in the Dashboard. | yes |

"Marked destructive" is MCP's `destructiveHint` annotation, which the server declares for each
tool. Per Antigravity's documentation (`https://antigravity.google/docs/mcp/`), Antigravity asks
the person before running any MCP tool that has no permission rule (`mcp(server/tool)`,
`mcp(server/*)`, `mcp(*)`). `destructiveHint` is an annotation, not an authorization lock. Every
tool that can turn automation back up, change or restore settings, or act one-way (`cancel_recovery`
and `clear_recovery_history`, since nothing revives a cancelled record or restores a hidden row)
carries `destructiveHint: true`. The six read-only tools and the five tools that only reduce or
delay automation (`pause_auto_recovery`, `turn_off_power_action`, `disable_conversation_recovery`,
`retry_now`, `postpone_recovery`) do not.

`update_settings` neither offers nor accepts advanced settings (the engine path and
`detection_lookback_hours`) or Windows-only preferences (`show_tray`, `reduce_motion`, `design`,
`notification_card`, `keep_awake`, `memory_guard`, `status_file`, `notices_stay`), and refuses any
client that sends them anyway. The panel draws in the stored Design and honours Reduce motion, and
edits neither: both are changed in the Dashboard. `get_status` leaves out the installation
directory, whose path normally contains your Windows user name, and reports any engine path only as
`<set>` or empty. No tool refreshes or imports compatibility data: that happens only from the
Dashboard's Diagnostics page, its update check, or the command line.

**Custom message text cannot be written from Antigravity.** `update_settings` offers
`custom_message_mode` — one message for every interruption, or one per kind — but neither
`custom_message` nor any `custom_message_<category>`, nor a conversation's own message
(`custom_message_by_thread`), and a client that sends one anyway is refused;
`preview_recovery_message` accepts only the four choices named in its row. Whatever a Custom
message says is later sent into your conversations by the watcher when nobody is watching, so it is
written only in the Dashboard, by the person it will speak for.

What a tool returns when called inside an Antigravity conversation becomes part of that
conversation and goes to Google like any tool output: the status summary, the settings (including
any Custom message text written in the Dashboard, read-only), pending recoveries with their
interruption and conversation ids, timeline codes and times, or statistics counts. No tool returns
a conversation's title or content. When you open the settings panel by hand instead (below),
Antigravity's documentation says the app calls `open_settings` with `{}` without starting a model
turn; the panel's view then calls these same tools through the app's `postMessage` bridge (this
product does not claim what Antigravity itself does with those calls beyond its official
documentation). The skill's fallback commands (`status`, `pending`, `doctor`, `logs`) also print
local paths and log lines when run in a conversation.

### The settings panel

`open_settings` links to one MCP App resource (`ui://antigravity-auto-resume/settings`, MIME type
`text/html;profile=mcp-app`; `mcp/tools.py`, `mcp/panel.py`, `mcp/assets/panel.js`,
`mcp/assets/panel.css`). It is one self-contained HTML page — no network, no external script,
stylesheet or font — drawn from the settings schema the tool returns, in the visual language the
Dashboard and the popup share ([BRAND.md](BRAND.md)).

`open_settings` declares two Antigravity entry points (`_meta["com.google.antigravity/ui"].entrypoints`,
never `file`): `aux_pane` (the side panel beside a conversation) and `global` (a full page from the
left sidebar's plugins), both titled *Auto Resume*. A person can open either by hand, which starts
no model turn; the panel is never drawn inside the conversation itself. Because it is already in
the side panel or its own page, there is no "Open beside the chat" button here.

The page speaks MCP Apps' JSON-RPC `postMessage` protocol (`appHost` in `mcp/assets/panel.js`,
protocol `2026-01-26`), listening only to the parent window that holds it and keeping at most four
`tools/call` requests in flight at once. When opened, it waits for the first answer from the app
(`ui/notifications/tool-result`, or calls `open_settings` itself after four seconds if none
arrives), follows Antigravity's light or dark theme (`hostContext.theme` and
`ui/notifications/host-context-changed`) when `panel_theme` is *Antigravity's theme* (or *Same as
Theme* with `theme` set to *Use system setting*), reads `open_settings` again when you return to it
(at most once every 15 seconds, and never while something is being edited), and becomes read-only
when the app stops answering or no host bridge is present.

Top to bottom, the panel shows:

* **The state**: what the watcher is doing beside a status light — monitoring, waiting, recovering,
  paused, or needing you when the watcher is not running, which is the only case that offers
  **Start watcher** (and notes `ends_with_antigravity` where a started watcher would stop with
  Antigravity).
* **Waiting to resume**, when anything is: up to eight tasks, each with its public code, reason,
  next check and attempts, and an **Auto-resume** switch for that task's conversation
  (`disable_conversation_recovery` / `enable_conversation_recovery` with that row's exact thread
  id; turning off confirms in the panel first).
* **Antigravity Desktop**, folded away and read-only: conversation folder, Desktop version and
  where it was read, compatibility state and data in force, Desktop relay state, and whether the
  quota CLI (`agy`) was found.
* **General**: the Interface language. Once a new one is saved, the panel speaks it at once.
* **Automatic recovery**: Pause or Resume recovery (acts at once), a check box for each recovery
  category, and the limits, folded away.
* **Notifications**, folded away: the switch for notifications, and a check box for each event.
* **Continuation message**: the continuation language and the message style. Under *Custom* it
  shows the stored message read-only with a note that Custom messages are written in the Dashboard.
  The page has no text field for Custom text, and neither Save nor Preview can carry one.
* **Preview**: the exact text for a chosen kind of interruption, from `preview_recovery_message`,
  following unsaved language and style choices. The page never assembles a continuation of its own.
* **Ask Antigravity**, folded away: four starter prompts in the panel's language.
* **Appearance**: **Theme** and **Theme in Antigravity** (`panel_theme`). Once saved, the panel
  redraws in its chosen theme or follows Antigravity's theme.
* **Save**, for the settings above that wait for it. It sends the Interface language and the two
  themes only when they were changed in the panel, so a save cannot overwrite one changed elsewhere.

### Two constraints that shaped it

**Antigravity expands nothing in an MCP server's `command`.** Per Antigravity's plugin
documentation, `${PLUGIN_ROOT}` and `${PLUGIN_DATA}` expand in `args`, `cwd` and custom `env`, but
not in `command`. Setup therefore renders absolute paths into `mcp_config.json` when it copies the
plugin: the bundled `pythonw.exe`, `mcp/run_mcp.py`, the installed `app\src`, and `--home` pointing
at the product's folder, with `cwd` also set to the product's folder so a running server does not
hold the plugin folder's working directory. `antigravity-auto-resume-mcp.exe` (`gui/McpLauncher.cs`)
stays in the release archive only because published setup scripts require the file; Antigravity
does not run it.

**The view is one offline document with no teardown guarantee.** Antigravity runs MCP App views
under a default-deny Content Security Policy with no browser storage, caps concurrent `tools/call`
requests at four per view, and does not guarantee a teardown notice when a view closes. The panel
therefore ships every style, script and translation catalog inline, queues its tool calls to at
most four at once, saves directly through tool calls rather than on close, and requests no network
domains or permissions.

## Switching it off

You can switch the plugin off in Antigravity at any time: **Customizations -> Installed**, then
**Disable** in the menu on the *Antigravity Auto Resume* card. Antigravity then stops the relay
(and the plugin's MCP server) within a few seconds, and **Enable** starts them again. The switch is
Antigravity's, and the product never turns the plugin back on.

While it is off, nothing can send: there is no relay to take a request, so the watcher sends
nothing at all and goes on recording and waiting. With no heartbeat, the watcher reports the relay
as off (`relay_off`), and a stale heartbeat as `relay_stale`; a waiting recovery is not sent until the
relay is back.

The Dashboard's Overview and Diagnostics pages both show the **Desktop relay** state: `on and reachable`,
`off (app closed)`, `off (check the plugin)` while Antigravity is open and no relay answers there, or
`unknown`. For the third, Diagnostics says what to do: switch the plugin on under **Customizations ->
Installed** in Antigravity, or restart Antigravity. Diagnostics also notes when the plugin copy is missing or
does not match this installation, and *Why it is waiting* says when Antigravity Desktop or its relay is not
running.

The relay's own failure is handled the same way. Antigravity restarts it after a failure; a relay
that ended normally stays down until the app restarts, or until the plugin is disabled and enabled.

## Runtime state lives outside the plugin

The plugin folder is replaced on every update, so nothing of the product's state lives in it:

- **State is in the product's folder.** Pending interruptions, settings, logs and the relay's drop
  folder live in `%USERPROFILE%\.antigravity-auto-resume\` by default. Updating, disabling or
  removing the plugin does not touch them.
- **The plugin runs the installed product**, not a copy of its own. The relay, the hook and the
  MCP server name the product's bundled interpreter and its installed `app\src` explicitly, and run
  it isolated from any `PYTHONPATH`, so they always run the same code the watcher runs.
- **Autostart never points into the plugin.** The sign-in start names the watcher in the product's
  own folder.

## Removing the plugin vs uninstalling

They are different operations.

| | **Remove** in Antigravity | Uninstall (Settings > Apps, the setup program's Remove, or `Uninstall.cmd`) |
| --- | --- | --- |
| Removes the plugin folder (relay, hook, skill, MCP server and panel) | yes | yes |
| Stops the relay and the plugin's MCP server | yes | yes, by removing the plugin |
| Stops the watcher | no | yes |
| Removes sign-in start, notifications' registration, Start Menu and Apps entries | no | yes |
| Deletes settings and pending recoveries | no | no, unless you ask it to (`Uninstall.cmd -Purge`) |

**Remove** in Antigravity's plugin menu deletes the plugin folder and Antigravity's own records of
it, and leaves only an empty `plugins` entry in Antigravity's settings and an empty folder under its
`sidecar_data`, as measured on 2.38.0. The watcher keeps running, sends nothing, and says the relay
is off, exactly as if the plugin were disabled. Running the setup program again puts the plugin
back.

The uninstaller removes the plugin folder this product installed, and only that folder: it never
removes another plugin or edits Antigravity's settings. It also removes the folder Antigravity keeps
for this plugin's data (`sidecar_data\antigravity-auto-resume`), only when it is empty. While
Antigravity runs the plugin's relay or its tools' server from the installed files
(`build/install/install.ps1`, `Test-AntigravityRelayHolder`), Windows refuses to move or replace
them: setup, an update and the uninstaller then stop before changing the installation, keep the
runtime so it can be run again, and ask you to close Antigravity first.

What Antigravity does when the plugin's folder is deleted by hand, outside its own menu, has not been
measured.

## Two installations are refused, not merged

Two installations would keep separate state and separate single-instance locks, so both watchers
would run and could each resume the same interruption. `setup` therefore checks the registered
autostart value and stops if it belongs to a different installation. `status` reports the same
conflict.

There is a second, earlier refusal. `setup` will not configure a watcher at all unless the bundled
runtime and the application are both present in the product's folder. Every registration setup
writes - the sign-in entry, the notification handler, the watcher itself, and the plugin's relay,
hook and MCP server - names the interpreter the installer deployed, not the one that ran setup.

The installer takes a named lock for the same reason, so two installers cannot copy over each
other's half-written payload. It is not released explicitly: the installer has many exit points,
Windows releases a mutex when the process ends, and an *abandoned* lock means the previous holder
died, so it is taken rather than treated as contention.

Related: `uninstall` only unregisters an autostart value that belongs to the home being
uninstalled. It reports and keeps anything else.

## Language

The product's own interface - the Dashboard, the notification-area popup and its menu, Windows
notifications and the settings panel inside Antigravity - ships in twenty-two languages: English, 한국어, 日本語, 简体中文, 繁體中文,
Español, Deutsch, Français, Português (Brasil), Русский, Italiano, Türkçe, Polski, Українська,
Tiếng Việt, Bahasa Indonesia, العربية, עברית, فارسی, Čeština, Magyar and ไทย. The plugin's own name
and description in Antigravity are in English.

**Which one.** The **Interface language** setting decides (General, in the Dashboard's Settings).
Its default, *System*, follows Windows, read from the source behind Electron's
`app.getPreferredSystemLanguages()`, which on Windows is `GetUserPreferredUILanguages`. Falling back,
it reads `LC_ALL` / `LC_MESSAGES` / `LANG`, and `ANTIGRAVITY_AUTO_RESUME_LANG` replaces all of those.
Only the first language counts: if this product does not ship it, the answer is English, never a
language further down the list and never a guess. An explicit choice in the setting wins over
Windows and over `ANTIGRAVITY_AUTO_RESUME_LANG` alike, which only decides while the setting is
*System*, and it survives restarts, repairs and updates. One function, `l10n.normalize`, maps a tag
to a catalog: a language to its own catalog in any region (`es-419`, `de-AT`, `fr-CA`, `ru-KZ`),
Chinese by script or region (`Hant`, `TW`, `HK` and `MO` are traditional, anything else simplified),
and `pt` and `pt-PT` to Brazilian Portuguese. No language is inferred from an IP address, a time
zone, a user name, a country or a keyboard layout.

**The continuation message is localized too**, in its own setting, **Continuation language**, which
by default follows the interface: the language you read and the language you want the agent
addressed in are not always the same one. A Custom message is sent as you typed it, in
whatever language that was, with its placeholders filled in.

**What is not translated.** The output of the `auto_resume.py` command line, the relay's result
codes, and the Dashboard's built-in English fallbacks, which appear only for a key a catalog does not
have.

**Where the words live.** One JSON catalog per language, in `src/antigravity_auto_resume/locales/`.
English is the source, and every other catalog is a layer over it, so a key a translation has not
reached yet shows in English rather than as a blank or an error; the loader refuses a catalog with a
duplicated key. Each translation is tracked against the English it was made from: `build/l10n.py`
records, for every translated key, a digest of the English sentence in
`build/l10n/<locale>.basis.json`, so a sentence changed in English shows as stale in every language,
and the tests fail until someone has looked at it again. The basis files live under `build/`, which
is not part of a release. Nothing is fetched from the network - no translation service, no runtime
download - and there is no i18n framework and no new dependency.

## A control inside Antigravity's own quota notice

The plugin still adds nothing to Antigravity's own quota notice: no button and no check box inside
that message. Its relay has no window of its own. Putting a control into the app's own quota
message would mean injecting into the app or automating its window, which this project does not do.

What the plugin does offer inside Antigravity is the supported settings panel (an MCP App opened in
the side panel beside a conversation or as a full page from the left sidebar, above), alongside the
three Windows surfaces below — each bound to the exact interruption or conversation it is shown
beside. Each changes only whether the watcher may resume that task and never sends anything: the
watcher still decides, checks everything again, and is still the only thing that asks the relay to
send.

**A Windows notification.** The watcher raises it the moment the interruption is recorded, whether
or not Antigravity is open, with **Don't resume** for that exact interruption, resuming as the
default, and **Open Dashboard**, which opens the Pending page and can do nothing else. It is drawn as
the product's own card beside the notification area wherever a card may be shown, with the same
words and the same two buttons, and as Windows' own notification everywhere else.

**The notification-area popup.** A single click on the watcher's icon opens a compact popup listing
what is waiting; each task has its own switch, **Auto-resume** as on the Dashboard's Pending page,
bound to that task's interruption and conversation ids.

**The Dashboard's Pending page.** The **Auto-resume** column carries the same switch for every
waiting task, beside **Why it is waiting** and the rest of the task's record.

A click on any of them that reaches a record which has since finished, disappeared, or turned out to
belong to another conversation is refused by the control layer and changes nothing.

## Long paths

The plugin folder sits under `%USERPROFILE%\.gemini\config\plugins\`, and the product's folder under
`%USERPROFILE%`. Both are short by default. A path the hook's command line cannot hold safely is
refused at install rather than written.
