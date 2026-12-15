# The Antigravity plugin and its send relay

This project keeps the recovery engine small, local, conservative and fail-closed. The one
thing it cannot do from outside Antigravity is put a message into a conversation: Google
Antigravity lets only a process the app itself runs do that. So the product ships a small
Antigravity plugin whose only job is to carry the watcher's one message, when the watcher asks,
into the one conversation it names.

The plugin is a **thin courier**. It holds no recovery logic and decides nothing: it does not
detect a stop, read a reset time, choose a conversation or decide when to send. The watcher does
all of that, from Antigravity's own local records, and the plugin's relay sends what it is handed
or refuses it.

```
watcher  ->  request file in the product's folder  ->  send relay (run by Antigravity)  ->  that one conversation
```

## Layout

The plugin is the folder `antigravity-plugin/` in this repository. It is a separate folder from
the product's own code on purpose: Antigravity loads anything under a workspace's `.agents/`
folder into the agent working there, so the product's plugin never lives there.

| Path | Purpose |
| --- | --- |
| `plugin.json` | The plugin manifest: its name `antigravity-auto-resume`, the name Antigravity shows (*Antigravity Auto Resume*), a one-line description and the product's version. Nothing executable. |
| `sidecars/relay/sidecar.json` | Declares the one sidecar, *Auto Resume relay*, that Antigravity starts: the product's bundled `pythonw.exe` running `run_relay.py`, restarted by Antigravity only if it fails. |
| `sidecars/relay/run_relay.py` | The send relay itself (below). |
| `hooks.json` | One passive `Stop` hook (below). |
| `scripts/on_stop.py` | What that hook runs. |

`sidecar.json` and `hooks.json` are templates. The interpreter, the product's installed code and
the product's folder are not known until the product is installed, so the setup program fills them
in for the copy it installs (`antigravity/relay.py`, `render_plugin_commands`) and refuses a path it
cannot write into the hook's command line safely.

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
It never continues a turn, never sends anything and never records which conversation stopped. The
watcher may treat that file as a hint to look again sooner; what it decides still comes from
Antigravity's own records.

## Switching it off

You can switch the plugin off in Antigravity at any time: **Customizations -> Installed**, then
**Disable** in the menu on the *Antigravity Auto Resume* card. Antigravity then stops the relay
within a few seconds, and **Enable** starts it again. The switch is Antigravity's, and the product
never turns the plugin back on.

While it is off, nothing can send: there is no relay to take a request, so the watcher sends
nothing at all and goes on recording and waiting. With no heartbeat, the watcher reports the relay
as off (`relay_off`), and a stale heartbeat as `relay_stale`; a waiting recovery is not sent until the
relay is back.

The Dashboard's Overview and Diagnostics pages both show the **Desktop relay** state (`on and reachable`,
`off`, `heartbeat stale`, or `unknown`), Diagnostics notes when the plugin copy is missing or does not
match this installation, and *Why it is waiting* says when Antigravity Desktop or its relay is not running.
<!-- TODO(port): Overview and Diagnostics now show the Desktop relay state and Diagnostics notes a missing
plugin copy (`gui/DashboardData.cs`, `gui/DashboardCompat.cs`), and Why it is waiting names a stopped relay;
a dedicated notice pointing to Customizations -> Installed in Antigravity is not built yet. -->

The relay's own failure is handled the same way. Antigravity restarts it after a failure; a relay
that ended normally stays down until the app restarts, or until the plugin is disabled and enabled.

## Runtime state lives outside the plugin

The plugin folder is replaced on every update, so nothing of the product's state lives in it:

- **State is in the product's folder.** Pending interruptions, settings, logs and the relay's drop
  folder live in `%USERPROFILE%\.antigravity-auto-resume\` by default. Updating, disabling or
  removing the plugin does not touch them.
- **The plugin runs the installed product**, not a copy of its own. The relay and the hook name the
  product's bundled interpreter and its installed `app\src` explicitly, and run it isolated from
  any `PYTHONPATH`, so they always run the same code the watcher runs.
- **Autostart never points into the plugin.** The sign-in start names the watcher in the product's
  own folder.

## Removing the plugin vs uninstalling

They are different operations.

| | **Remove** in Antigravity | Uninstall (Settings > Apps, the setup program's Remove, or `Uninstall.cmd`) |
| --- | --- | --- |
| Removes the plugin folder | yes | yes |
| Stops the relay | yes | yes, by removing the plugin |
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
Antigravity runs and its relay holds the plugin's files, Windows refuses to move the folder: the
uninstaller then stops before removing the program, keeps the runtime so it can be run again, and asks
you to close Antigravity first. Setup does the same before it replaces the plugin.

<!-- TODO(port): deleting the plugin folder by hand is still unmeasured (plans/MEASUREMENTS.md Check 6). -->

## Two installations are refused, not merged

Two installations would keep separate state and separate single-instance locks, so both watchers
would run and could each resume the same interruption. `setup` therefore checks the registered
autostart value and stops if it belongs to a different installation. `status` reports the same
conflict.

There is a second, earlier refusal. `setup` will not configure a watcher at all unless the bundled
runtime and the application are both present in the product's folder. Every registration setup
writes - the sign-in entry, the notification handler, the watcher itself, and the plugin's relay
and hook - names the interpreter the installer deployed, not the one that ran setup.

The installer takes a named lock for the same reason, so two installers cannot copy over each
other's half-written payload. It is not released explicitly: the installer has many exit points,
Windows releases a mutex when the process ends, and an *abandoned* lock means the previous holder
died, so it is taken rather than treated as contention.

Related: `uninstall` only unregisters an autostart value that belongs to the home being
uninstalled. It reports and keeps anything else.

## Language

The product's own interface - the Dashboard, the notification-area popup and its menu, and
Windows notifications - ships in twenty-two languages: English, 한국어, 日本語, 简体中文, 繁體中文,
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
addressed in are not always the same one. A Custom message is sent exactly as you typed it, in
whatever language that was.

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

The plugin adds nothing to Antigravity's window: no button, no check box, no panel beside the chat.
Its relay has no window of its own. Putting a control into the app's own quota message would mean
injecting into the app or automating its window, which this project does not do.

<!-- TODO(port): whether Antigravity offers a supported place for a plugin's own control (a skill, an MCP
server or another surface) has not been measured. v0.6.26's MCP server (src/antigravity_auto_resume/mcp/,
mcpserver.py), its skill (skills/antigravity-auto-resume/SKILL.md), plugin/plugin.json and the plugin
bootstrap are still in the code with no Antigravity host; describe them here only once they have one, or
remove them (plans/PORT-MAP.md, row "Codex plugin + MCP settings panel"). -->

Where the control is instead, each bound to the exact interruption and the exact conversation it is
shown beside. Each changes only whether the watcher may resume that task and never sends anything:
the watcher still decides, checks everything again, and is still the only thing that asks the relay
to send.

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
