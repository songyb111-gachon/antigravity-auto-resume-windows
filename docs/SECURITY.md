# Security

This document describes what the tool is allowed to touch, how that is enforced, how releases are
built and can be checked, how it was reviewed, and what was actually found and fixed.

This document describes the version this source tree builds, the one its `plugin/plugin.json`
names. Unreleased source changes do not change any published release's bytes.

This tree builds two editions; the first release carries the standard edition only. Everything
below describes the standard edition, and holds for the advanced edition too unless a passage
names it: the advanced edition's capabilities are each off until a person turns one on, through
the local bridge the Dashboard uses, and [The advanced edition](#the-advanced-edition) says what
each does, once it is on, beyond what the rest of this page promises - and what its measurement
harness does when a person runs it.

## Reporting

If you find a security issue, please report it privately through this repository's security
advisories on GitHub
(https://github.com/songyb111-gachon/antigravity-auto-resume-windows/security/advisories/new), or
open an issue on this repository if it is not sensitive.

This project operates no service of its own - no server, no endpoint, no telemetry - so there is no
vendor backend to notify. The only service the code this project ships contacts is GitHub
(github.com, and the GitHub storage hosts it redirects release downloads to), when setup downloads
a release and when you press *Check for updates* - which also reads this repository's list of
releases at api.github.com - or *Install another version...*, which reads that whole list there,
and raw.githubusercontent.com, when you ask for the compatibility data refresh. The resumed turn
runs in your Antigravity desktop app, which talks to Google with your existing sign-in, as it does
for any turn you start (see *No network code in the recovery runtime* below). A finding in GitHub or
in Antigravity itself belongs to that vendor's own reporting process, not here.

## What it touches

**Reads**, read-only for everything that is not its own:

- Antigravity's conversation summaries database (`conversation_summaries.db` in Antigravity's data
  folder, `%USERPROFILE%\.gemini\antigravity`): which conversations exist, their status and step
  count, opened with `mode=ro`, `PRAGMA query_only=ON` and `PRAGMA trusted_schema=OFF`. SQLite
  takes its normal shared read locks while it reads.
- One conversation's own step records (`conversations\<uuid>.db`), opened the same way. A stop at the quota is the app's own "quota reached"
  error record there, which carries the reset time. Only that reset time and the kind of stop are
  kept, with which of Antigravity's quota pools the conversation used. Everything else is
  discarded, and nothing else from it is stored, logged or sent. The "0% left" figure the app shows
  is not read as a stop.
- To prove its own message arrived, that conversation's transcript (`transcript_full.jsonl`, under
  the conversation's folder in Antigravity's `brain` folder), opened read-only and read a line at a
  time in memory, for this tool's marker in a new user turn. That is conversation content; only the
  yes-or-no answer is kept.
- Whether a conversation is open in the app's view: whether its presence file exists. The file is
  never opened or locked.
- The recorded error of a failed turn. Its structured error type decides the category; only the
  category name is kept.
- Its own state and settings.
- Windows process information and the Authenticode signature of the Antigravity desktop app's
  programs, checked without running them, to identify the desktop app.

- On *Rescan*, a conversation's step records (`conversations\<uuid>.db`) and transcript
  (`transcript_full.jsonl`, up to 32 MiB) read read-only for this tool's marker or a newer
  completed turn started by the user (`USER_EXPLICIT` `DONE`) after the stopped step, keeping
  only the verdict. Subagent conversations are excluded.

No prompt, assistant or tool content is kept in its state or written to its main log, apart from
the conversation title Antigravity shows, which may be derived from your first message:
notifications display it, and Windows keeps them in its notification history.

**Writes** while running:

- Files in its own `config/` and `logs/` directories, including the copy of the state file it
  takes before the first watcher of a new version upgrades the schema, and before
  `downgrade-state` rewrites it (`state.vN-backup-*.sqlite`), kept for forensics. That includes
  `config/desktop-compat.json`, the Desktop compatibility data a person asked for, written only by
  the validator (`controlcli compat-import`) and only after a document passed it; the standard
  edition writes no `config/compatibility.json`. It also holds `config/failure-seen.json`, one time - when a
  person last saw a failed recovery - which the watcher, the popup and the window write through a
  temporary file under one named lock, and which decides nothing but whether the icon is red.
- One request at a time in its own `relay/` folder, for the send relay of its Antigravity plugin
  (below): the exact conversation id and the continuation's text, written whole, with a short
  expiry. The relay claims a request by renaming it and answers in the same folder. A request is
  bound to the relay it was written for and to Antigravity's data folder, and the relay refuses one
  that is not.
- One continuation message to one exact conversation, through that relay. Its text is this
  product's message in the language and style you chose or the Custom message you wrote in the
  Dashboard (see *The Custom message is written in the Dashboard, and nowhere else* below).
- The notifications it raises, which Windows keeps in its notification history. A notification can
  instead be drawn as the product's own card beside the notification area - two windows of its own
  that never take the focus - followed, once the card has been seen, by the same toast raised
  silently into that history.
- When you switch **Run at Windows sign-in** on or off in the window, its single `Run`
  value is written or removed.
- Only when you ask for it, one diagnostics JSON file at a path you choose, from **Export
  diagnostics...** in the window or `auto_resume.py diagnostics`. It holds versions, settings,
  every record's state, reason and the checks it is waiting on, the content-free journal (up to
  2,000 entries) and the last 300 lines of each log; conversation and interruption ids become
  aliases valid only inside that one file, and file-system paths, the Windows user name and
  anything shaped like an e-mail address are replaced. It refuses to overwrite an existing file,
  and nothing sends it. `errors.log` carries exception text this product did not write: that is
  redacted the same way rather than filtered, and the file says so at the top.

The send itself makes Antigravity write the new turn into its own records, as any turn you start
does. The plugin's passive `Stop` hook, which Antigravity runs when a turn stops, discards what it
is given and records only the word *stop* and the time in this product's own folder, which nothing in this version reads.

**Writes** at install time, for the current user only and never system-wide: a Start Menu
shortcut, a shortcut on the Desktop only if you asked for one, the sign-in autostart value unless
you decline it, the notification sender identity Windows requires before it will draw a toast at
all, the handler for the notification button's own URL scheme, and the entry in Windows' Add or
remove programs: one per-user key under `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall`
(`AntigravityAutoResume`; the other edition's adds its word), naming this version and folder and
the command that removes it, with a copy of the installer's own uninstall, `uninstall\install.ps1`,
kept in the installation for that command to name. It also copies this product's Antigravity
plugin into Antigravity's plugins folder, as one folder of its own,
`%USERPROFILE%\.gemini\config\plugins\antigravity-auto-resume\`; Antigravity finds it there and
turns it on. It never edits Antigravity's settings (`config.json`) or any other file of
Antigravity's. Uninstalling removes all of these, under the ownership checks described below.

**Writes** while updating or uninstalling, on this PC only, none of it sent anywhere. An update that asks an open
Dashboard to close has that window write its page and position to `config\reopen-after-update-<process id>.txt`,
which the installer reads once to open the new version where it was and deletes. The uninstall that Settings >
Apps starts copies the Dashboard program into a new folder of its own in the temporary folder,
`%TEMP%\AntigravityAutoResume-Uninstall-<random>`, so that the installation can be deleted while the window shows it;
the folder is removed once the copy has ended.

**Never reads**: sign-in files, OAuth tokens, API keys, cookies, authorization headers, or process
memory. Its reader of Antigravity's data folder refuses any path whose name marks it as one of
these. The token Antigravity gives the relay is in the environment Antigravity starts the relay
with; the relay passes it on to the one send command and nothing else - it is used only to send,
never stored, logged or shown - and the product calls no private interface of Antigravity's with
it. There is no exception: the advanced edition's code still holds a feature that switched between
a person's saved sign-ins in the program this product was ported from, and it is not carried over
(*Saved accounts*, under *The advanced edition*).

**Never opens for writing**: an Antigravity database, transcript or settings file. If an
Antigravity database uses SQLite's write-ahead log, SQLite may still update the shared-memory index
file (`-shm`) beside it while reading. Antigravity's state changes only when the product's relay,
inside Antigravity, runs Antigravity's own `agentapi send-message` command for one exact
conversation (add one user turn), and when setup or uninstall copies or removes this product's own
plugin folder. It never starts the Antigravity app, and never runs the `agy` CLI to send or start a
turn: the one `agy` command it runs is `agy usage --json`, hidden, to read the account's quota when
a temporary stop waits for it (below). The advanced edition's
capabilities and its measurement harness are described under [The advanced
edition](#the-advanced-edition).

## Enforced properties

- **No network code in the recovery runtime.** No file under `src/` or `scripts/*.py` - nor, in
  the advanced edition, under its package's `advanced/src/` but for its courier (below) - imports a
  networking module, and a test fails if one gains an import of a networking module, so the
  watcher opens no connection of its own. That is a property of the code, checked by that test,
  not a sandbox. In the advanced edition the courier (the package's `courier/`) is the
  one exception, and only while push notices, the status feed, the status server or Telegram's commands are on: a
  short-lived process of its own that sends to the services a person typed in and reads a status page - or, for the
  last two, a resident one that listens on 127.0.0.1 or reads the paired Telegram bot (*The courier*, under
  [The advanced edition](#the-advanced-edition)). The advanced edition's compatibility report reaches GitHub only by starting gh, the
  GitHub CLI the person installed, when they ask in the Dashboard. *Run on another Python version* also reaches `www.python.org`, from a file of the
  same package, but only when a button on its card is pressed (below). The traffic we know the product causes comes from elsewhere:
  - The send relay runs inside Antigravity, which starts and stops it; it reaches the Antigravity
    app on this PC only, through Antigravity's own `agentapi` command, and opens no connection of
    its own. The resumed turn itself runs in your Antigravity desktop app, on that conversation's
    own model, under your own Antigravity settings, and goes to Google like any turn you start. A
    quota stop's turn is sent only after the reset time written in the stop itself has passed, and a
    temporary stop's only when a live reading shows quota left in its pool, so it draws on quota:
    the product never spends AI credits on its own.
  - The quota reading: `agy usage --json` is Antigravity's own CLI asking Google for the signed-in
    account's quota, as the app does. The product reads only its output, and sends nothing itself.
  - Setup: `scripts/bootstrap.ps1` downloads the release from GitHub over HTTPS and verifies it
    before anything in it runs.
  - When you use this plugin's twenty MCP tools inside a conversation, what they return (status,
    settings, pending recoveries with their conversation and interruption ids, and for the skill's
    commands, local paths that include your Windows user name) becomes part of that conversation,
    which Antigravity sends to Google like any tool output. When you open the settings panel by hand
    (beside a conversation or from the left sidebar), Antigravity's documentation says the app calls
    `open_settings` with `{}` without starting a model turn; the view calls the same local MCP
    server's tools through the app's `postMessage` bridge and opens no network connection of its
    own (this product makes no claim about what Antigravity does with those calls beyond its
    official documentation). `get_status` says of any engine path only `<set>` or empty, never the path
    itself, and leaves out the install path. It also carries public Desktop facts (`home_found`,
    `relay`, `relay_reachable`, `app`, `version`, `agy_found`, `version_source` as a code,
    `compatibility`, and `compatibility_data` source and sequence) with no local path and no free
    text.

  There is no telemetry, and no update check runs unless you press the button for it:
  *Check for updates* makes one HEAD request to this repository's `releases/latest`
  page and reads the version out of the address it redirects to, never out of the page,
  which is not transferred. A redirect that leaves this exact owner and repository is
  refused, and the version is rebuilt from its three numbers before it can reach a download
  URL. This tool sends nothing to its developer; there is no
  service of the developer's to send it to.

  The same press asks one more question once github.com has answered, because
  `releases/latest` never names a pre-release: one unauthenticated `GET` to GitHub's list of this
  repository's ten newest releases
  (`api.github.com/repos/songyb111-gachon/antigravity-auto-resume-windows/releases?per_page=10`), with no
  redirect followed and nothing about the machine in it. It is the one body the update check
  parses, and it is read for one thing: the newest published pre-release - not a draft, tagged
  `vMAJOR.MINOR.PATCH-alpha` or `-beta` with a stage's number - that is newer than both the version
  installed and the newest release. A list that cannot be read, is over 32 MiB, is not a list or
  has not arrived within the time the check has left - a deadline for the whole request, not only
  for its first byte - offers nothing and changes nothing else in the answer. What it finds is only
  offered, and only where there is no release to offer first, in a question whose default button is
  *Not now*: a pre-release is installed only when you say yes, and the yes asks both questions
  again, so a release published while the question was open is reported instead and nothing is
  downloaded. It is installed only while the list still names it as published and it is newer than
  the newest release, only over an older version, in the edition you have and with your state
  kept, and - since no pre-release is ever pinned - verified against the `.sha256` published beside
  it, the trust-on-first-use case `docs/PLUGIN.md` describes. The watcher, the panel and the MCP tools
  never install one.

  *Install another version...* on the same page is the bootstrap too (`-Versions`, then `-Pick`),
  started by the window only when a person presses the button and again when they confirm a row;
  building its dialog starts nothing, so the window audit never asks GitHub. It reads the whole list
  of releases from a second api.github.com address on the same path - thirty to a page, at most twenty
  pages, ending at the first page that is short or that reaches below the oldest version it can
  install, the page number the one
  thing put in, each page under the same size, redirect and host checks and a deadline of 60 seconds,
  or what is left of one budget of 400 seconds if that is less, the budget alone bounding the run - and any page that fails lists nothing, as does a twentieth
  page as full as the rest, which more may follow. A picked version
  never reaches a URL as typed: it is rebuilt from its integers by the version rule, the row must
  still be offered exactly as it was shown when the list is read again, and `-Force` is required for
  an older version or the other edition and refused for anything else, so a stray `-Force` never
  widens a pick. The archive is downloaded, checked against its pin or its published `.sha256`,
  tested and unpacked as every install's is, and only then is the install lock
  (`Local\AntigravityAutoResume.Install`) taken; a lock held elsewhere installs nothing. For a version that
  reads an older state, the installed version's own `downgrade-state --to <that version's schema> --stop-watcher` then asks
  the watcher to stop and waits a minute at most - it is never killed, and a watcher that has not
  stopped gets nothing installed and the state left as it was, though the request stands and it may
  stop later, with nothing to start it again - converts the state in one transaction after a copy, and
  answers on one closed line that must agree with its exit code. A conversion that fails starts the
  installed watcher again and installs nothing. Only then does the archive's installer run, with the
  edition change passed to it only on a change and only to installers that know editions. While it
  runs, the window greys every action button, Start watcher included, so the window
  cannot start the current watcher between the conversion and the installer. Nor does reading the
  state put it back meanwhile: while an installation holds its lock, the window, the panel, the
  plugin's tools and the command line - a notification's Cancel, a status from the skill, an
  installer's own setup - read an older state as an older watcher's and never upgrade it; only a
  watcher, at its start, does. A window or an MCP server left open from before the pick leaves it as
  it is after the lock too, once the older version's installer has replaced the files it runs from.
  Nor can the control layer start the current watcher meanwhile: while an installation holds its
  lock, the bridge's `start-watcher`, which the window's Start watcher sends, and the `start_watcher`
  tool refuse (`start_failed`) and start nothing. The bootstrap's only registry access is a read of
  the two policy keys' value names: while any policy value an older version would stop applying is
  there - every one but `DisablePowerAction`, which holds back what no older version has - or a key
  cannot be read, no version older than those keys is offered.

  In the standard edition, a compatibility refresh runs only when you ask for it. The compatibility data refresh
  happens at exactly two moments: *Refresh compatibility data* on the
  Diagnostics page (`scripts/bootstrap.ps1 -Compatibility`), and a *Check for updates* that
  github.com answered, whether or not an update exists - and even then only while enough of the
  check's time is left, so it never makes the update answer late or changes it. It is the
  bootstrap again, and no MCP tool can start it. The advanced edition's opt-in weekly update check
  calls the same bootstrap. It makes one HTTPS `GET` to
  one constant URL - this repository's bundled compatibility data file on `main`, at
  raw.githubusercontent.com - with no query string and nothing about the machine in it; a
  download that ends on any other host is refused, and one over 256 KiB is refused before the
  validator is started. The body goes to a temporary file the bootstrap deletes afterwards, and is
  never parsed or run by PowerShell: it is handed to this installation's own Python validator,
  which is described under *Compatibility data can only restrict* below.
- **No shell, and no values in script text.** No Python code uses `shell=True`, `os.system`, `eval`
  or `exec`, and every Python subprocess gets an argument list; the relay starts its one send
  command the same way, windowless, so no shell ever reads the continuation's text. Windows
  PowerShell runs the installer, the uninstaller and the plugin's setup script; the Python runtime
  uses it to raise notifications, and at setup to create the Start Menu shortcut (the list of
  running processes is not its: that is one Toolhelp snapshot in the program's own process). Both
  receive their values - toast text, shortcut paths - as environment variables read by a constant
  script (`src/antigravity_auto_resume/pwsh.py`). PowerShell does not parse an environment
  variable's value as code, so no character in a conversation title or a folder name can change
  what runs. The Python runtime starts PowerShell by its full path under `%SystemRoot%\System32`,
  and `Install.cmd` and `Uninstall.cmd` call both `chcp` and PowerShell the same way, so a program
  of the same name sitting beside them is not run instead. The two small Windows programs start the
  bundled Python with a command line quoted by the `CommandLineToArgvW` rules.
- **Its own code, found by path.** The skill gives the setup script by its absolute path inside the
  plugin (an instruction, not a check), not as a relative `scripts/bootstrap.ps1`, which would
  resolve against the user's project and could run a script of the same name from it. The sign-in
  launcher starts the installed application, and only the copy recorded when setup ran. If neither
  qualifies, the launcher logs that no engine was found and starts nothing. The relay is started by
  Antigravity from the plugin folder setup copied, with this installation's own Python and source
  paths written into it at install time.
- **One `agy` command, read-only, hidden.** When a temporary stop (a rate limit, a server error or a
  timeout) waits for a quota reading, the watcher runs `agy usage --json` on a background thread, at
  most once every 5 minutes: an argument list, no shell, no console window (`CREATE_NO_WINDOW`), no
  input, run from the product's own folder, and only that child is stopped if it runs past 30
  seconds. It starts no conversation and no turn and sends no prompt; only per-pool numbers are kept
  from its answer, never its text. `agy` is not this product's code: it is looked for at its
  official default, `%LOCALAPPDATA%\agy\bin\agy.exe`, then in PATH's absolute folders, never in
  the current folder, and no hash is pinned because `agy` updates itself in place. Without it, or
  when its reading fails, no temporary stop is continued.
- **Exact conversation only.** Conversation ids must be canonical UUIDs. A conversation is never
  picked as the latest one, or by its title or folder.
- **The relay sends one message, and does nothing else.** It holds no state and no schedule of its
  own: it waits for a request from the watcher and sends that one message into that one
  conversation, then answers. It refuses a request that is too old, too long, not bound to its own
  identity and to Antigravity's data folder, for a conversation that is still running a turn, or
  whose text could be read as an option of the send command. In the standard edition it never names a model, so the turn
  runs on the conversation's own model and quota pool. The relay's answer that the app accepted
  the message is not delivery: only the marker found in a new user turn of that exact conversation
  is. If the plugin is switched off in Antigravity, no relay runs, the product sends nothing, and
  it says so.
- **No secrets in logs or state.** Engine events are logged from a fixed message table, with
  untrusted values masked unless they are hex or digits. Prompt text, error text and account
  identifiers are discarded at parse time. From a stop, only the reset time, the kind of stop and
  the quota pool are kept; from an error, only its category. A few lines outside the table record
  local facts: the main log records the state directory's path, which contains your Windows user
  name, and the version string of the app it found, beside the compatibility codes for it.
  Tracebacks go only to a separate error log (`errors.log`), and the main log records the exception
  class name only.
- **Fail closed.** Unknown state, an unknown reset time, an unavailable relay, a corrupted state
  file or a compatibility evaluation that could not run results in waiting or refusing, never in
  sending.
- **No duplicate resume.** The interruption is durably reserved (SQLite, `synchronous=FULL`,
  `BEGIN IMMEDIATE`) before the relay can accept a message. If the result of a send is
  ambiguous, the record enters `submission_unknown` and is never resent. The watcher keeps checking
  it for 24 hours, and if the message turns out to have arrived it is matched to the exact turn
  it started and follows that turn to its outcome.
- **Each quota pool on its own.** Antigravity keeps two separate quota pools. The product records
  which pool a conversation used and which pool stopped it, never continues a conversation because
  the other pool is free, and never changes a conversation's model.
- **Observe only sends nothing, twice over.** Observe only is refused by the watcher on
  the setting and by the claim itself on the state's own switch, which the setting is written into, so
  either one alone stops a send the other has not heard of yet. What a conversation seen for the first
  time gets and which projects may resume only ever hold an interruption for a person when it is
  detected, and a project that cannot be read is held; a project is only a digest, it narrows what
  may be sent and never names a conversation, whose identity stays its exact UUID.
- **The waits and the guards only hold back.** The Custom retry waits are picked from
  closed lists, the second to fifth starting at the engine's own 15-minute floor, which with the five
  continuations a day stays a constant of the engine, not a setting; jitter and a named Retry-After only
  lengthen a wait, and the time ceiling only stops a task sooner. The task-changed guard reads a
  folder's `.git/HEAD` as a file - git is never started - and never a share path, and keeps only a
  digest (on Antigravity it hashes the model of the conversation's newest turn and that
  `.git/HEAD`; the approval mode is not part of it, because Antigravity does not record one).
  The context-cost guard reads integer `input_tokens`, `output_tokens` and
  `cache_read_tokens` from `transcript_full.jsonl` when an interruption is detected and keeps only
  the sum. A guard's hold is a hold like any other: the claim and the last look before the send refuse it, and
  only Let it continue, bound to the exact record, lets it go. Each is off by default.
- **An administrator's policy keys only hold back.** Seven values under
  `Software\Policies\AntigravityAutoResume`, in `HKEY_LOCAL_MACHINE` or `HKEY_CURRENT_USER`, are read and
  never written - `startup.py` is still the only code that writes the registry - and applied after the
  settings are read, never to the file: they can pause recovery, force Observe only, turn off the update
  check or the status file, lower the attempts' ceiling, add quiet hours and turn the power action off, and nothing else. Both
  places' restrictions hold, a malformed value is ignored, one that is there and cannot be read holds the
  most it could, and a write that would loosen one is refused.
  `DisableAutoResume` is written into the state as a Pause before every check and refused by the engine
  on the key as well. They are what a cooperating installation obeys, not a lock: the program is the
  person's own, in their own folder, and a copy run from a source checkout reads none.
- **Path confinement.** Owned directories are rejected if they are links, or if they resolve outside the
  configured home. The resolve-based check also catches NTFS junctions, which `is_symlink()` does not.
  The relay refuses a link in its request folder.
- **No contention with the app's locks.** The tool takes no lock of Antigravity's. Whether a
  conversation is open in the app's view is read from whether its presence file exists, never by
  opening or locking it. Reading the summaries database and a conversation's step records uses SQLite's
  normal shared read locks, which keep no writer waiting on a database in write-ahead mode, as these are.
- **Least privilege.** No administrator rights are required. Optional autostart writes a single value
  under the current user's `Run` key. No service, no scheduled task, nothing system-wide.
  **Keep this PC awake while a task waits**, off by default, is the watcher's own request to
  Windows (`SetThreadExecutionState`), which it takes back when nothing waits, after the hours chosen
  (with Unlimited, not while a task waits), on a pause and when it stops, and which Windows ends with
  the watcher; no power setting is changed, and nothing wakes a sleeping PC. The memory guard (off
  by default) stops the watcher itself, between two checks, through the same stop a
  person asks for; it leaves with an exit code
  of its own that the sign-in launcher never starts again, and the standard edition has no
  supervisor or other process that would. A status file for other tools (off by default) is a file
  in the watcher's own `config\`, written whole: no port is opened and nothing listens.
- **The power action asks Windows, and starts nothing.** Off by default and turned
  on only in the Dashboard, the watcher can put the PC to sleep, hibernate it or shut it down once
  every usage-limit recovery has ended. It is the watcher's own call of `SetSuspendState`, or of
  `ExitWindowsEx` with `EWX_POWEROFF` and no `EWX_FORCE` or `EWX_FORCEIFHUNG`, so every program may
  refuse a shut down and Windows then does not shut down. Before the call it enables
  `SeShutdownPrivilege` on its own token - a privilege a standard user holds, not administrator
  rights - and disables it again if the call fails; an account without that privilege is offered
  nothing. `powrprof.dll` and `wtsapi32.dll` are loaded from System32 only
  (`LOAD_LIBRARY_SEARCH_SYSTEM32`), since neither is a KnownDLL. No process, scheduled task or
  service is started (`shutdown.exe` and `rundll32` are never used), no Windows setting is changed -
  Hibernate is never turned on and `powercfg` is never run - wake timers stay as Windows has them,
  and it never shuts down while another person's session is signed in or disconnected. The batch is
  written as done before Windows is asked, so a refusal is never retried. MCP, the icon and a notice
  can only turn it off or stop one batch, named by an opaque id that every batch end replaces; an
  administrator's `DisablePowerAction` holds it - one turned on before does nothing while the value is
  set. The code refuses to act whenever `unittest` is
  loaded, so no test can make a real call.
- **Named objects planted by a less-trusted process are refused.** The watcher's single-instance mutex, its stop event and the wake event the control layer signals to make it look now have
  predictable names in the session namespace, where a process running at Low integrity may create
  objects. If any of them already exists with an integrity label below Medium (the level an ordinary
  user's programs run at), the watcher refuses it and logs `named_object_squatted`. A planted
  mutex makes the watcher refuse to run and status read unknown; uninstall treats that unknown as
  it treats any other, and aborts before removing anything. A planted stop event makes the watcher
  refuse to start, so status reads not running. This covers an object a lower-integrity process
  creates first. It does not cover a lower-integrity process that opens the running watcher's
  mutex and takes it when the watcher exits: that mutex carries the watcher's own Medium label, so
  it is not refused, and status reports a running watcher when none is. The watcher's icon makes
  one more, the demo event that
  Diagnostics' **Show me what happens** signals, and refuses a planted one the same way; a signal on it
  can do nothing but draw one card of made-up words whose buttons do nothing, which is never a
  Windows notification and reaches neither the recovery state nor the engine. An object
  that already exists is refused as well when its owner is another account - one at the same
  integrity, such as a sandbox account commands may run under in this session - and not the
  computer's administrators or Windows itself, which only more rights can make owners.
- **Tools that turn recovery back up request approval through MCP annotations.** Nine of the
  plugin's twenty MCP tools — those that can turn recovery back on or up, change its settings, or
  act one-way (`resume_auto_recovery`, `enable_conversation_recovery`, `reset_recovery_budget`,
  `start_watcher`, `update_settings`, `restore_default_settings`, `release_hold`, `cancel_recovery`
  and `clear_recovery_history`) — are annotated `destructiveHint: true`. The other eleven are not:
  six read-only tools (`open_settings`, `get_status`, `list_pending`, `get_recovery_statistics`,
  `get_recovery_timeline`, `preview_recovery_message`) and five that only reduce or delay automation
  (`pause_auto_recovery`, `turn_off_power_action`, `disable_conversation_recovery`, `retry_now` and
  `postpone_recovery`). Per Antigravity's MCP documentation, Antigravity asks the person before
  running any MCP tool that has no permission rule; `destructiveHint` is an MCP annotation, not an
  authorization lock, and actual Desktop prompt behaviour has not been observed on a real machine
  yet. Pausing, turning the power action off and
  switching one conversation off never add automation, `retry_now` only moves an already-registered
  attempt earlier, with every check still applied, and a postponement only ever makes one record
  later. Taking a person's own postponement away again (**Don't postpone**) brings a send
  nearer, so it is no MCP tool at all: only the Dashboard and the notification-area popup offer it,
  bound to the exact record and conversation, and it goes back no further than what the schedule says
  without that postponement - never past an objection window, a retry's wait or a usage reset. The two switches do not cost the same, though. Pausing stops a
  continuation before publication at the launch guard (`refused:consent`), returning the claim to
  waiting with its attempt restored; an unclaimed request times out and is unlinked by the client
  (`withdrawn`), which likewise returns the recovery to waiting. Once the relay accepts a request
  nothing takes it back, and an uncertain submission is never released back to waiting (it becomes
  `submission_unknown`, and a pause over one that was already uncertain ends as `failed`). Switching one conversation off cancels
  every recovery it has waiting, and a cancelled recovery is final: switching that conversation
  back on does not revive it, and giving attempts back refuses it. The prompt is Antigravity's to
  show: this product can only annotate its tools, and Antigravity's permission rules decide whether
  a prompt appears. `update_settings` offers and accepts only the settings a person can change in the
  window, not the engine path or the detection look-back, and `get_status` does not
  include the install path. `update_settings` also leaves out the text of the Custom message, while the
  settings `get_status` carries include it, read-only: a model can read it there and cannot change it (see
  the next item). The MCP server runs the product's bundled `pythonw.exe` with
  `-I -B -X disable-remote-debug`, no environment set, no network and working folder set to the
  product's folder (`antigravity-plugin/mcp_config.json`, rendered with absolute paths by setup).
  Setup, an update and an uninstall stop and ask you to close Antigravity while Antigravity runs the
  plugin's relay or its tools' server from the installed files (`build/install/install.ps1`,
  `Test-AntigravityRelayHolder`). The advanced edition adds three
  tools that list its capabilities or turn them off. They carry no destructive annotation, because they
  only ever do less, and no tool turns a capability on (`advanced/tests/test_advanced_surfaces.py`).
- **The Custom message is written in the Dashboard, and nowhere else.** It is
  the one piece of text a person writes that this product then sends by itself, into that
  person's conversations, at every interruption it covers, while nobody is watching. So it is
  written only through the local control layer the Dashboard uses, and never through
  the plugin's MCP tools: `update_settings` leaves the text fields out of its schema and
  refuses them by name when a client sends them anyway. The same holds for a message
  for one conversation (`custom_message_by_thread`), written from its task's row in the Dashboard:
  checked by the same validator, at most 50 conversations, no MCP tool writes it and
  `update_settings` refuses it. A prompt-injected model that could
  write it would turn one injected instruction into a standing one, delivered at every future
  interruption. What a model may still set - the continuation language, the style and the
  Custom mode - only chooses among texts this product ships or the person wrote. The
  `preview_recovery_message` tool is annotated `readOnlyHint: true`, saves nothing and sends
  nothing; it accepts a language and style to preview with, and refuses Custom text. The
  placeholders a message may use are a whitelist - `{reason}`, `{category}`, `{attempt}`,
  `{max_attempts}` and `{reset_time}`, values this product counted or read from the stop - so
  a placeholder nobody has thought of yet is refused by default, and the ones that would put
  the prompt, the reply, the conversation title, a path, the Windows account name, the raw
  error, an account, an e-mail address, a credential or a token into the message are refused
  by name, saying why. A message is at most 2,000 characters, and it is stored and sent
  exactly as typed or refused; it is never trimmed or rewritten. The same check runs when the
  settings file is read, so text put into `config/settings.json` by other means that fails it
  is treated as not set, and the next message in the fallback is sent instead. Nothing about
  the text can change what is recovered: it is built only after the classifier has found the
  interruption recoverable and every gate has passed, it is attached only to a recoverable
  kind of interruption, and it cannot skip a check or choose a different conversation.
- **A notification button can cancel one recovery or open one page, and nothing else.** The
  `antigravity-auto-resume:` handler accepts exactly three requests. `cancel` names one interruption
  by its opaque id, which has to match a real record, and can only stop a recovery. `open`,
  for the **Open Dashboard** button, names one page from a fixed list -
  Overview, Pending, History, Statistics, Diagnostics or Settings - and opens it. It changes no
  state and cannot cause a send, so a page that knows the scheme can at worst open a window.
  The third stops the power action for one batch, named by that batch's opaque id, which every batch
  end replaces; it can only turn the action off. Anything else is logged as unsupported and ignored. The notification card's
  buttons are the toast's buttons, as data, and a press is handled inside the watcher rather than
  through the handler - parsed by the same three parsers, with the same three outcomes: one exact
  interruption cancelled through the control layer, one of the window's own pages opened, or one batch's power
  action stopped. The
  card imports nothing that can send, and the tests hold it to that. The needs-you
  notice, off by default, has one button, **Open Dashboard**, at the Settings page: no cancel, and
  no setting is written from a notification - which kinds are told is chosen on that page. What it
  keeps to be told once is a table nothing that decides a send reads, and it never becomes a record.
  The notice that tasks fell due during a long sleep (off by default) also has one
  button, **Open Dashboard**, at Pending: no cancel, since it is about several tasks, each of which
  is let continue or cancelled there on its own row. The memory guard's two notices (off by
  default) are about the watcher, not a task: each has one button, **Open Dashboard**, at
  Diagnostics or at the Overview.
- **Front ends ask; the watcher alone sends.** The **Auto-resume** switch
  beside each task, on the Pending page and in the notification-area popup, carries the exact
  interruption id and conversation id of the row it was drawn in. When the click arrives, the
  control layer reads the record again and refuses one that no longer exists, has finished,
  or belongs to a different conversation, and a refused click changes nothing - so a list that
  re-sorted between drawing and clicking cannot turn a click on one task into a change to
  another. What it changes is that conversation's switch, which is policy: it sends
  nothing, and turning it on leaves every gate to run. The popup runs inside the watcher
  process, on the notification-area icon's thread, and is a front end like the Dashboard: it
  asks the control layer only for what its rows and menus offer - the pending list, the status, the global
  switch and the per-task switch, postponing a task and taking that back, letting a held task continue, a
  conversation's or a project's rule, and, in the icon's menu, turning the power action off - and imports nothing that can put a continuation into
  a conversation. **Cancel all** on the Pending page cancels every pending recovery one exact record
  at a time. Cancelling is the only action offered in bulk, because it can only reduce what
  the tool does; there is deliberately no bulk retry. The advanced edition has one exception: a
  measurement a person runs by hand is carried out by the bridge process itself, not the
  watcher (*The measurement harness*, below).
- **Compatibility data can only restrict.** Desktop compatibility data ships in the release
  (`src/antigravity_auto_resume/data/antigravity_compat.json`) and can be refreshed from this
  repository on request (above), so data from outside the release reaches a decision the watcher
  makes - and it is built so that it can only make that decision more careful. The watcher finds the
  running `Antigravity.exe` through a Toolhelp process snapshot (or falls back to
  `%LOCALAPPDATA%\Programs\Antigravity\Antigravity.exe`), verifies Google LLC's Authenticode
  signature and reads its Windows file version resource without running it (`compat/probes.py`,
  `antigravity/binary.py`). Two distinct signed running executables or an unreadable version resolve
  to `UNKNOWN`, and `UNKNOWN` holds sends. A document can mark an exact version `INCOMPATIBLE`,
  which stops sends while that data is in force, or mark an exact version `TESTED`; unknown versions
  take the document's `default` (normally `UNTESTED`, which does not grant trust). The validator,
  `controlcli compat-import`, is the only writer of `config/desktop-compat.json`: it accepts only
  the closed document shape (`compat/desktopdata.py`), caps size at 256 KiB and versions at 500, and
  refuses a malformed document, a duplicate key, a non-finite number, a rollback to a lower sequence
  number or a jump beyond `MAX_SEQUENCE_LEAD` (100); a refusal leaves the stored file as it was. The
  stored file is validated again on every read, and an unreadable or invalid one is ignored rather
  than deleted. Every reason that reaches a person or a model is a code from a closed list, never
  text from a document, and the MCP server cannot refresh or import anything. A failing evaluation
  fails closed: the gate reads unknown and sends nothing.
- **What others report decides nothing.** The Diagnostics page can show, beside the version of the
  app, how many of the reports other people filed for that exact version saw it work, fail or
  neither. Nothing can prove such a report was not written by hand, so it is built to
  inform and never to decide. Its counts are a file of their own that ships with each release,
  `src/antigravity_auto_resume/data/reported.json`, beside the compatibility data and never inside it,
  and no request fetches it. One module reads it (`compat/reported.py`), with a reader of its own:
  a size cap checked before parsing, a duplicate key, a number that is not finite or too deep a
  structure refused, exact keys, and counts that must add up. Only the view
  a person reads imports that module; the engine, the watcher's loop, the gates, the compatibility
  data's own reader, the popup and the tray never do, and
  `tests/test_reported_isolation.py` holds that by structure and by behaviour - a thousand reports
  that a version worked leave one with no entry of its own *compatible*, a thousand that it
  failed leave a verified one verified, and neither moves the gate or what the watcher logs. A
  damaged file reads as *could not be read* and can never refuse the compatibility data. And that
  data cannot rest on someone else's report: it holds a word for each version and nothing else, and
  its validator refuses a file with any other field.
- **A report's pull request is judged by `main`'s check, as data.** This is the repository's own
  machinery rather than the product's. `.github/workflows/community-report.yml` runs on
  `pull_request_target`, so its definition is always `main`'s and a fork cannot rewrite the check
  it is judged by. It never runs the head: it checks out the base commit with no token left on
  disk, holds `contents: read` and no secret, installs nothing, keeps no cache or artifact, runs
  for at most five minutes, and reads the head's commits with git plumbing only
  (`build/community_check.py`) - nothing in them is checked out, merged or run. A contributor's pull
  request, from a branch whose name starts with `compat-report/`, may add one new file, at
  `docs/evidence/community/<their GitHub login>/antigravity-<its own version>.json`, of at most 1 MB
  known before it is read, that the report reader (`build/community_report.py`) accepts, and that
  is not a copy of a filed report; anything else is refused. The report's own levels and verdict
  are recomputed from what it measured, and only ever lowered. `tests/test_workflow_privilege.py`
  and `tests/test_community_check.py` hold each rule.
- **A report that passes is filed by `main`'s code, as data.**
  `.github/workflows/community-file.yml` files what the check accepted with no step by the
  maintainer, in two jobs, so that nothing a stranger sends can reach its write access. The first,
  `plan`, holds no write access at all: a read-only token is given only to the steps that ask
  GitHub's list and read endpoints and run nothing else, and the steps that run Python
  (`build/community_file.py`) have no token. It fetches each pull request's commits anonymously,
  with no file over 1 MB brought over, judges them again with the same check against `main` as it
  is then, builds this project's own regeneration of the report - never the sender's bytes - and
  runs the tests that read what a filing writes on the tree that would become `main`. Its whole
  answer is a git bundle and a few lines of text, kept for a day. The second, `write`, starts on a
  fresh runner, runs no Python and no repository code, uses git and gh by absolute path with no
  configuration of the runner's and no hooks, and trusts nothing it is handed: it re-derives every
  commit from git and refuses one that adds more than one report, changes a filed one, touches any
  path but that report, the index, README and counts every filing rewrites and the one line of a
  credit the sender chose, names a folder Windows keeps for a device, or carries a message other than
  the filer's own. GitHub's hash for every blob and tree it uploads has to equal the one tested, and
  `main` moves only forward and only from the exact commit the plan was made on, so a race is lost
  rather than won wrongly. `dev` takes the same files only when that cannot touch anything else on
  it. What a sender is told is fixed text, with no mention, link or markup. The limits a maintainer
  would apply by hand - account age, one open report per account, reports per account and per
  Antigravity Desktop version per week, a budget of versions the project's data does not name - are
  counted from `main`'s own history and keyed by numeric account id, which a rename does not change.
  The repository variable `COMMUNITY_AUTOFILE` pauses it on anything but unset or `on`,
  `COMMUNITY_BLOCKED` refuses an account, and cancelling a running job stops it at once. A pull
  request whose comment the survey's page of recent comments misses is read on its own before
  anything is decided about it, so none is told twice. `tests/test_workflow_privilege.py` and
  `tests/test_community_file.py` hold each of these, the second by running the write step itself
  against a stand-in for GitHub.

## The advanced edition

No release so far carries the advanced edition; it is planned for v0.1.2 ([roadmap](ROADMAP.md)),
once each of its capabilities is judged again for Antigravity. What this section says holds for its code as this tree builds it.

The advanced edition is the standard edition plus capabilities that each depart,
on purpose, from at least one of the standards the standard edition keeps, and each one's
statement - what it does, what the standard edition does instead, which standards it departs
from, what can go wrong and how to stop it - names them. While none is on and no measurement is
being run, everything above holds for it as written. Once one is on, everything above still holds
except what that capability's paragraph under *What each does* says; and while a person runs a
measurement, it does what *The measurement harness* says.

The standards are the project's own list, kept by the owner and published in
[STANDARDS.md](STANDARDS.md), each with how it is held and the tests that hold it. Where this
section names one by its id it also says in a few words what that standard is, as each
capability's statement does. [EDITIONS.md](EDITIONS.md) describes the two editions, and each
capability, in plain words.

**Saved accounts.** Account switching is still outside the offered edition. No Antigravity sign-in
is read, copied or kept. The setup program, edition change and uninstall leave an unrelated accounts
folder alone.

**How the two editions are kept apart.**

- **The standard archive holds none of the advanced code.** It is built from a list of trees that
  does not name `advanced/`, and `build/edition_audit.py` proves the rest from the two archives'
  and the two setup programs' own bytes in every release build, before anything is kept: no
  advanced path, file, name or marker in any entry of the standard ones, the standard archive
  built again from `git archive` with `advanced/` deleted is the same file, and every standard
  entry is in the advanced archive, with the edition's window and Antigravity plugin display name
  as the two permitted differences (`tests/test_edition_audit.py`,
  `tests/test_edition_build.py`).
- **An installation updates within its edition.** An update, and a pre-release the update check
  offers, fetch the installed edition's archive. A bootstrap or installer that meets the other
  edition refuses before anything is moved, unless the change was asked for and confirmed, and a
  change of edition is a reinstall that keeps settings and pending recoveries
  (`tests/test_edition_bootstrap.py`, `tests/test_edition_installer.py`).
- **Its state is its own.** Which capability is on, what each has spent and what it did are kept
  in `config/advanced/advanced.sqlite`, in closed words, ids and numbers. Nothing of it is written
  into the standard edition's state or settings, and no secret is kept in it.

**Who turns a capability on, and what turns it off.**

- **Only the Dashboard's bridge turns one on.** Every capability starts off, and entering the
  edition turns every one off. A capability is turned on, or set to watch first, one at a time - or
  turned on together with what it needs, in one confirmation that shows every statement involved - and
  only by a request on the local bridge the Dashboard uses (`controlcli serve`), which must still
  carry what the person has just been shown: the statement revision they read, the generation the
  list was read at - so that nothing turned off since is undone by a request that had not seen it -
  the warnings shown, and, for on, the version of the app shown. Every other surface may only turn
  capabilities off, and no MCP tool turns one on, whatever a client sends
  (`advanced/tests/test_advanced_arming.py`, `advanced/tests/test_advanced_surfaces.py`). The
  Dashboard's **Advanced features** page is what makes that request, sending exactly what it showed
  (`advanced/tests/test_advanced_page_arming.py`). Like every request on that bridge, it is open to
  anything running as you; what cannot make it is a model through the plugin's MCP tools. A
  capability watched first journals what it would have done and does nothing, and nothing moves it
  from watched to on but a request of this kind.
- **A warning is confirmed, never refused.** A measurement its route rests on that failed or was
  never made for the version in force, a compatibility grade of Failed here, Incompatible or Unknown,
  or a version not yet known is shown in its statement as a warning, and turning it on
  confirms each warning shown. What still refuses is an administrator's policy: three values under
  `Software\Policies\AntigravityAutoResume`, in `HKEY_LOCAL_MACHINE` or `HKEY_CURRENT_USER`, read and
  never written - one says nothing may be on or watched, one that only the
  ids listed may be, and one that a capability may be watched and never on. Both places count, together they are
  the stricter, and a value or a key that cannot be understood reads as the strictest. Like the
  standard edition's policy keys, they are what a cooperating installation obeys, not a lock.
- **What turns one off by itself.** A new revision of its statement; a warning the person did not
  confirm that says what it stands on went wrong - its compatibility failed here or is
  incompatible, a local check failed, or a measurement its route rests on failed; one of its hooks
  raising; a send it paid for becoming `submission_unknown`; and, for one that is on, a new
  version of the app. Whatever turned it off, a person can turn it on again over the same bridge, with its
  statement as it reads then.
- **Pause and consent come first.** A capability answers only where core asks it, after core's own
  checks: a paused watcher asks no capability anything, a conversation switched off or a cancelled
  record is never put to one, and a pause that commits after the last look before a send still
  stops a capability's send or route at the launch guard (`tests/test_plug_points.py`). Every gate a
  send passes, the durable claim and the last look before the send stay core's.
- **Ceilings.** Each capability has its own sends a day and in one conversation, spent when the
  claim is made, before anything is asked of the app. Over them stands one ceiling for every
  capability together, 24 an hour, which a person may lower over the same bridge and never raise, and
  every claim still counts against core's own caps for the conversation.

**What each does, once it is on.**

**What reaches a conversation.** A recovery brought forward (*Send now*, *Short retries when the service is at capacity*,
*Notice a usage limit that lifts early*) is the standard continuation, with its marker: one claim, the last look before the
send, and the relay inside Antigravity. Each passes only the waits its statement names - never consent, a pause, quiet
hours, an administrator's limit or the usage check - and only on a reading of `agy`'s that shows quota left in both windows of that
conversation's own pool. A message of your own (*Queue messages for later*, *Send your own message when a limit resets*)
goes the same way under a claim of the edition's own, into a conversation that is idle by its own record, never into one
whose last error cannot be told; a relay from before this edition is never asked to send one. It is sent once: a message
that cannot be proven to have arrived within a day turns its capability off, and is not sent again. For all of these the
other pool being free never lets anything go (`advanced/tests/test_advanced_desktop_claims.py`, `test_advanced_desktop_messages.py`,
`test_advanced_desktop_resets.py`, `test_advanced_desktop_early.py`).

**What names a model.** *Continue with another model when a limit is reached* is the only one that does. The model is one a
person picked on its card; it is letters, digits, `.` and `-`, at most 64, belongs by its name to the other pool, and goes
to the relay as one argument of its own (`--model=<id>`), checked again there, never through a shell. It goes only while
`agy models` listed it within ten minutes and a reading taken after the stop shows enough left in both windows of that pool,
and all of it is looked at once more inside the launch guard, right before the send. The claim, the marker and every other
gate are the ones a recovery always passes. A relay from before this edition is never handed one. What answered is read
from the conversation's own record: another model than the one asked for turns the capability off, kept on or not, and
nothing is sent again (`advanced/tests/test_advanced_pool_switch.py`).

**What continues a conversation of `agy`.** *Recover agy CLI conversations* is the one that starts Antigravity's own
command line for a turn. It runs `agy` by its full path, with an argument list and no shell, windowless, in a job object
that ends it when the watcher ends, in the folder the conversation itself names - exactly one, on this PC, reached through no
link. The words go to its standard input, never onto a command line. Nothing is written before its first line has named that
conversation, that folder, the model the stop named and the mode in which every tool asks first; nobody answers such a
question, so a tool that asks is refused. The run's own settings file keeps that mode and switches AI credits off, whatever
the person's settings say. One open in a terminal is left alone. The claim, the marker, the last look and the launch guard
are the ones every send passes, and a live reading has to show quota left for that model's pool. An `agy` that does not come
up as asked is tried at most five times, each wait longer (`advanced/tests/test_advanced_cli_detection.py`).

**What only holds back or watches.** *Usage meter* reads, and *Stop near a limit* holds what this product would send into the
pool near its limit; it stops no turn. *Start with Antigravity* is the one thing the plugin's server does when Antigravity
starts it: it runs this installation's own launcher, detached, and only where no watcher runs, recovery is not paused, no
installation is under way and you did not stop the watcher yourself. *Wake this PC for a reset* sets a timer of the watcher's
own, which is gone when the watcher is, and changes no Windows setting. *Sleep or shut down after tasks you pick* arms the standard
power action, with its countdown and its ways to stop it; what it cannot read keeps the PC on
(`advanced/tests/test_advanced_desktop_pairs.py`).

The capabilities not offered yet ([EDITIONS.md](EDITIONS.md)) are described here before they are.

**The compatibility report** is an action: core never asks it anything, and it sends nothing to a
conversation. Writing it reads this PC's records read-only, and saving never writes over a file.
Only while it is on, and recovery is not paused, does it start gh: the gh.exe first in an absolute
folder on PATH that is not the current one or the installation's - so whatever gh.exe is there is
trusted - by its full path, with an argument list and no shell, without GH_HOST or GH_REPO, prompts
off, every API call naming `--hostname github.com` and every pull request `--repo github.com/<the
project>`; each gh is started suspended and windowless in a job object that ends it when the
Dashboard's service ends, and one that has not answered in two minutes is ended alone. A send writes
only after the word `send`, typed exactly, for the SHA-256 and the writes the person was shown. No
MCP tool reaches any of it (`advanced/tests/test_advanced_report.py`,
`advanced/tests/test_advanced_report_github.py`).

Each capability may call only the methods it declares, and never calls a sign-in, token or
attestation method. Its package imports no networking module but in the courier's own folder
(`tests/test_privacy_claims.py`, ADVANCED_NETWORK_MODULES), below. The compatibility report reaches
GitHub only through gh, above.

**Run on another Python version** (off until a person turns it on) reaches `www.python.org` alone, from a file in the
courier's package, in the Dashboard's process and only when a button on its card is pressed. Before a byte of the package
runs, its SHA-256 matches what python.org published, it unpacks flat into a new folder, its interpreters and library carry
a valid signature of the Python Software Foundation, and every shipped module imports under it.

**The courier** (push notices and the status feed, each off until a person turns it on). The
advanced edition's only network code: `pythonw.exe` running the advanced package's `courier`, started by
the watcher at most once a minute while a notice waits or a status reading is due (or by the
Dashboard's service for a test notice, a Telegram pairing or a reading now), windowless, in the
starting process's job object made KILL_ON_JOB_CLOSE, one per installation under a named mutex. It
sends, then exits; that run never listens. Every HTTP request is HTTPS with the certificate verified (Windows'
store, TLS 1.2 or later, never downgraded), no redirect followed, no user name or password in an
address, no IP literal or loopback host; a body of at most 4 KiB, a reply read to 64 KiB; e-mail goes over SMTP on 465 (TLS) or 587 (STARTTLS), the server verified. Its hosts
are the ones a person types (an ntfy topic, a webhook, an SMTP server on 465 or 587), api.telegram.org
for a Telegram bot, and a service status page for the status feed. A push carries a closed event, a
failure category word, `task N` and the time - never a title, a path, an id, an error's text or a
word of a conversation. Addresses, tokens and passwords are kept in Windows Credential Manager
(`credentials.py`) and nowhere else; they never reach `advanced.sqlite`, a log, the journal, the
diagnostics or a bridge answer. At most 30 notices an hour across channels, three tries each,
dropped after seven days; twenty refusals in a day switch a channel off. Paused, nothing is written,
sent or read. The status feed's words are shown, never read by any decision.
The status feed reads the status page of the service the base was built for; it has no Antigravity source yet.

**The resident courier and the loopback API** (each off until a person turns it on). The same program with
`--serve`, kept running by the watcher while the status server is on: at most three restarts an hour, then its card says
stopped; a mutex of its own, so it never holds a notice back; windowless, in the watcher's job object, so it ends with the
watcher. It holds the one listening socket of this product (a test fails if a second shipped file can listen,
`tests/test_privacy_claims.py`), bound to 127.0.0.1 alone, with exclusive use of its port - or to every network only
while *Open the status server to your local network* is on too, where Windows asks about its firewall and the product
changes no rule. Each request, in this order: closed for five minutes to the program or device that sent ten wrong tokens
in a minute (503) - each address counted on its own and this PC's own loopback as one, so a device on the network can
never close it to this PC's programs or to another device; exactly
one Host header, naming 127.0.0.1 or localhost with the port - or, open to the network, an IPv4 address with the port -
or 421, which is what stops a web page rebinding a name to it; an unknown path 404, another method 405; a Bearer token kept
in Windows Credential Manager and compared in constant time, or 401; an action while actions are off 403; a body over 1 KiB
413. No answer carries a CORS header, a cookie or a server's version; a query string is never read, and nothing is logged:
no request, no address, no failure. At most eight requests at once; each has ten seconds in all, from its connection to its answer, and then its connection is shut, and after its answer one second more in all to read what the client still sends, so clients that send a byte at a time cannot hold every slot. What it serves is the status file's
closed keys and the waiting recoveries as `task N` with their public codes, never an id, a label or a path. What it does is
core's own pause and cancel, by the list the caller read or 409: it reduces, and has no route that sends, chats, changes a
setting, turns a feature on, sends now or gives attempts back (a test holds the routes to the design's table). Only the
watcher sends: neither its code nor anything it calls by name touches a claim or a dispatch (a test reads the imports and
the names, and drives every route with a spy on each claim method). Its web page names no host and loads nothing, under a
Content-Security-Policy that lets it connect only to itself; it takes the token from the address's fragment, which a browser
never sends, and writes what it reads as text. Its token is the second secret of this edition, kept and never shown as
the courier's are. On a network the connection is not encrypted; the statement says so.

**Commands from Telegram** (each off until a person turns it on). The same resident process long-polls the bot
push notices keep, over the courier's one HTTPS request (above), and waits while a pairing reads the bot. It obeys the one
chat the pairing kept: a message from any other is ignored with no answer, and so is one older than five minutes. A reply
is bounded by asking for two messages a read, so strangers' long messages cannot stop it. The text is read as one of six
commands (a test holds them to the design's table) and nothing else, and no word of it reaches a conversation; answers are
closed words, numbers and `task N`. `/status` and `/list` read; `/cancel task N`, resolved against the list last sent or
refused with "list again", and `/pause` reduce; `/continue task N` (core's release of a hold, which sends nothing and skips
no gate) and `/recovery-on` (which an administrator's policy still refuses) need a second capability of their own. The
offset is kept before a command is carried out, so it runs at most once. Five wrong codes during a pairing turn it off,
whether or not it is kept on. It answers while recovery is paused, only the paired chat and only what that chat asked - after a watcher restart
too: while paused, core asks the plug one question alone, P22, and only the residents that declare they send nothing to
a conversation answer it; no other capability is asked, so a pause still beats every send.
Group chats: every member of a paired group is obeyed; the statement says so. The bot's token is only ever in the request's
path, never in a log, the journal or an answer.

**The measurement harness.** The advanced edition's archive also carries `measure` (the advanced
package's `measure.py`), with which the owner finds out whether a capability's route can work on a
given version of the app. It is not a capability: nothing turns it on, and it runs whether or not
any capability is on - once for each request, when a person sends `measure <id>` over the same
bridge, with a conversation id where they give one. No MCP tool reaches it, and the window offers
it nowhere. Some measurements only read; others act in the conversation they are pointed at - they
send words this product wrote, start or stop a turn, or change the app's state. Each is run only by
hand, on a throwaway conversation.
The harness's measurements were written for the app this product was ported from. Which ones exist for
Antigravity, and what each does, is described here once they are re-written.

Without a conversation id, the calls carry a placeholder id that is no one's. A record is written
only into a source checkout's `docs/evidence/live/`, and holds booleans, counts and closed words
(`evidence.py`). An installed copy has no such folder, so there the record is refused - but only
after the calls were made. Run a measurement only on a throwaway conversation.

## Destructive-operation safety

**Nothing is destroyed that this installation cannot prove it owns, with two exceptions at install
time.** The rule covers files, directories, processes and registrations, when installing and when
uninstalling, because "it has the right name" was never evidence for any of them. The two exceptions
are things installing replaces by name, both described under *Installing*: this product's own
per-user registrations, which exist once per user, and this product's own plugin folder in
Antigravity's plugins folder. Every name it registers is its own, so it runs beside an installed
Codex Auto Resume and never touches it.

- **Installing.** The install path destroys things too: it sweeps set-aside copies, moves
  `app/` and `runtime/` out of the way, and deletes what it moved. It writes a small
  JSON journal at the installation root before the first move, naming every tree it is about to
  move and the `*.old-*` name it will use - written to a temporary name and moved over the real
  one, so a crash during the write leaves either the previous journal or none. The next run reads
  it before it sweeps anything: it puts back a tree whose target is missing, and checks both ends
  of every move against the installation it has already proved is its own. The two files that
  belong at the installation root are copied there by name rather than by wildcard, so nothing
  else a payload happens to carry reaches the home - including a file named like this product's
  own provenance marker. It cannot ask the question the uninstaller asks, because the first
  install happens into a directory that is not ours yet. So it asks the other half: is anything
  of ours here? A directory already holding `app`, `runtime`, `config`, `logs` or a set-aside
  copy, with no proof any of it is ours, is refused and nothing in it is touched. A directory
  holding none of them has nothing to destroy, and is marked as ours *before* the first file is
  written - never afterwards, because a marker written after the fact would authorise the
  deletions backwards. Two things are replaced by name. The notification identity, the Start Menu
  shortcut and the URL handler exist once per user, so installing writes this installation's
  values over whatever is registered under those names - in practice, another copy of this
  product that did not register for sign-in. The sign-in value is not replaced: if it belongs to
  another installation, setup stops before writing any of the per-user entries above and says so.
  And the plugin folder `antigravity-auto-resume` in Antigravity's plugins folder is replaced only
  after setup verifies that any existing folder at that path is a regular directory (not a symlink
  or junction) whose `plugin.json` names `antigravity-auto-resume` (`scripts/plugin_setup.py`). A
  link or a foreign folder is refused even with `-Force`; a newer plugin version is kept without
  `-Force`; replacement stages the existing copy and restores it on failure, and no other folder in
  Antigravity's plugins folder is touched.
- **Upgrading.** Before replacing its files, an upgrade asks a running watcher to stop through its
  stop event - the same request `stop` and uninstall make - and waits up to a minute. It never
  kills the watcher: one stopped mid-submission would leave that recovery unable to prove whether
  it was sent. If the watcher is still running after the wait, the upgrade completes and says that
  the previous version is still running and how to replace it. The relay is Antigravity's to start
  and stop; setup never kills it. Before replacing program files, the installer checks running
  processes (`Win32_Process`) for a relay running from `runtime\pythonw.exe` (`-I -B run_relay.py`);
  if one is running, setup stops with nothing replaced and asks you to close Antigravity first.
- **Uninstalling: directories.** The installation root has to be one we created: it carries our
  provenance marker (`.owned-by-antigravity-auto-resume`), or its `config/` does, or its `runtime.json`
  names that very directory. The root can be pointed anywhere by `ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME`,
  so a directory that merely contains folders called `app`, `runtime`, `config` and `logs` is
  refused and nothing in it is touched. Every path deleted is then re-checked against the
  *canonical* root, with junctions and symlinks resolved, so a link inside the installation
  cannot redirect a recursive delete out of it. Inside an owned directory, only our own file
  names are removed.
- **Uninstalling: processes.** The MCP launcher is stopped only when its executable resolves
  inside this installation. Another program running under the same filename is left alone, and a
  process whose path cannot be read is skipped: not being able to tell is not permission to kill.
- **Uninstalling: the Antigravity plugin.** Uninstalling removes this product's own plugin folder,
  `antigravity-auto-resume`, from Antigravity's plugins folder, and nothing else of Antigravity's:
  Antigravity's settings and every other plugin are left exactly as they are. Antigravity stops the
  relay when its plugin goes.
- **Uninstalling: registry and Start Menu.** The sign-in entry, the notification identity, the
  Start Menu shortcut, the `antigravity-auto-resume:` handler and the Add or remove programs entry are per-user singletons that a second
  installation would overwrite, so each is removed only when it still belongs to the
  installation being removed. A shortcut on the Desktop is no singleton of ours, since the Desktop is yours: it is
  replaced or removed only when its file name is exact and its target is inside the installation, and any other is
  left alone.

Uninstall first asks a running watcher to stop through its stop event. If a watcher is still
running, or if it cannot verify whether one is running, uninstall aborts before removing anything
at all — registrations included. The proof of ownership is deleted after the last step that can
still stop the run, so an interrupted uninstall can be run again. Uninstall never deletes
Antigravity's own files or conversations: the only thing it removes from Antigravity's side is this
product's own plugin folder. User repositories and parent directories are never deleted.

## Release integrity

Releases are built and published by GitHub Actions (`.github/workflows/release.yml`) from the
tagged commit, not from a developer's working tree.

- **Two jobs, split by privilege.** `build` runs the repository's code - the tests
  and the build scripts - with a read-only token that is not left on disk. `publish` holds the
  rights to create the release and attest it, runs no script from the repository - only the steps
  written in the workflow itself (it does not check the repository out) - and runs only on a tag
  push. A manual run builds and verifies whatever ref it names and never reaches `publish`.
- **Pinned actions.** Every GitHub Action the workflows use is pinned to a full
  commit SHA, with the release it corresponds to in a comment, and a test enforces it. Dependabot
  proposes updates as pull requests for a person to review; nothing in the repository merges them
  automatically.
- **A published version is not replaced by the workflow.** `publish` refuses a
  version that already has assets, so a correction needs a new version. These are not GitHub
  "immutable releases": that
  repository setting is not enabled, so the rule is this workflow's rather than a platform
  guarantee, and a person with write access to the repository could still change a release's
  assets by hand. The digest an install is checked against is therefore kept as a commit on
  `main` rather than as a release asset; the next item says what that does and does not catch.
- **What an install is checked against.** The plugin's setup script verifies the archive's
  SHA-256 against the digest pinned for that version in `scripts/release.json` - the copy that
  came with the plugin from `main`, where the pin is committed after the archive is published. It
  is a commit on `main`, not a release asset. A replaced asset no longer matches it unless the pin
  is changed too, and that change is a new commit on `main`, visible in its history unless that
  history is rewritten; the pin lives in the same repository, under the same write access. For a
  version with no pin yet - between publication and the pin commit - the script falls back to the
  `.sha256` published beside the archive and says so; that file shows the download is intact,
  not where it came from. A file passed with `-ArchivePath` is checked only against a pinned
  digest; if the version has none, its SHA-256 is compared with nothing, and the script says so.
  Every archive also carries a GitHub build provenance attestation, which ties it
  to the workflow run and the commit that built it.
- **Editions and attestation.** `.github/workflows/release.yml` is enabled and, while releases
  publish the standard edition alone (`PUBLISHED_EDITIONS = ("standard",)` in
  `build/make_release.py`), publishes and attests both standard files
  (`AntigravityAutoResume-vX.Y.Z-win-x64.zip` and `AntigravityAutoResume-Setup-vX.Y.Z.exe`) in one
  attestation (`tests/test_workflow_privilege.py`). When the advanced edition joins, the same
  attestation covers all four files (`AntigravityAutoResume-Advanced-vX.Y.Z-win-x64.zip` and
  `AntigravityAutoResume-Advanced-Setup-vX.Y.Z.exe` too), each with its `.sha256`.
  `scripts/release.json` pins the standard archive's digest under `sha256` and the advanced
  archive's under `advanced`, each version in both in the same commit on `main`, and each edition's
  bootstrap checks its own archive against its own pin. A setup program has no pin of its own: it
  carries its edition's archive byte for byte, and `build/make_setup.py --check` shows that from the
  published files.
- **Reproducible executables.** The in-box C# compiler stamps every build with the
  time and a random module id (MVID). `build/normalize_pe.py` fixes the PE timestamp and derives
  the MVID from the module's content, so the two executables depend only on their source and the
  compiler build (which the build log records), and the release build compiles them twice and
  refuses to publish if the two builds differ. Text files are checked out with CRLF everywhere
  (`.gitattributes`), because their line endings are part of the archive's bytes.
  [VERIFY.md](VERIFY.md) says how to rebuild a release and compare; two different compiler builds
  have never been compared.
- **Version resource.** Both executables carry a Windows version resource -
  product, publisher, file and product version - generated from the plugin manifest, so a file's
  Properties name what it is. That is a label, not a signature: it says nothing about who built
  the file.

## Code signing

Nothing this project builds is Authenticode-signed - the two executables, the setup programs,
`Install.cmd`, `Uninstall.cmd` and the PowerShell scripts. The bundled Python interpreter keeps the signatures it
was published with: the Python Software Foundation's on `pythonw.exe`, `python.exe` and the Python
DLLs, and Microsoft's on the two Visual C++ runtime DLLs.

- What the sign-in entry starts is the bundled `pythonw.exe`, which carries the Python Software
  Foundation's signature. So does what Antigravity starts as the relay.
- The two small executables - the settings window and the MCP launcher - are unsigned, and with
  Smart App Control on, Windows may block them. On the manual route SmartScreen may warn, because a
  ZIP downloaded in a browser and extracted with Explorer passes the mark of the web on to its
  files. A `.cmd` file cannot carry an embedded Authenticode signature.

Without a signature on this project's own files, what establishes that a file is the one this
repository published is the checking described under *Release integrity* and below.

## Verifying a release

If you download the archive yourself, verify it before extracting it. In PowerShell:

```powershell
(Get-FileHash .\AntigravityAutoResume-vX.Y.Z-win-x64.zip -Algorithm SHA256).Hash
```

Compare the result, ignoring case, with the `.sha256` file published beside the archive, and with
the digest pinned for that version in
[`scripts/release.json`](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/scripts/release.json)
on the `main` branch. The pin reaches you by a different channel - a commit on `main`, not a
release asset - so it is the comparison that does not rest on the release page alone. It is still
in the same repository; a change to it is a new commit on `main`, visible in its history unless
that history is rewritten. A version published very recently may not be pinned yet. You can also
check the build provenance with the GitHub CLI:

```powershell
gh attestation verify .\AntigravityAutoResume-vX.Y.Z-win-x64.zip `
    --repo songyb111-gachon/antigravity-auto-resume-windows `
    --signer-workflow songyb111-gachon/antigravity-auto-resume-windows/.github/workflows/release.yml `
    --source-ref refs/tags/vX.Y.Z
```

The advanced edition's archive, once released, is checked the same way, under its own name
(`AntigravityAutoResume-Advanced-vX.Y.Z-win-x64.zip`) and against its own pin, under `advanced` in the
same file; so is each setup program, against its `.sha256` and the attestation.

`Install.cmd` checks nothing about the archive it came in; this step is the check. The setup
script does the SHA-256 comparison itself, except for a file passed with `-ArchivePath` for a
version with no pin, as described under *Release integrity*.
[`docs/VERIFY.md`](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/VERIFY.md)
goes through each step, what the setup script checks for you, and how to rebuild a release and
compare.

## Review process

The code this product is built from went through three adversarial review rounds before the port.
Each round ran several independent reviewers across different dimensions, and every finding was
then given to three further independent agents whose task was to *refute* it. Only findings that
survived refutation were treated as real.

| Round | Scope | Confirmed | Rejected |
|---|---|---:|---:|
| 1 | detector, store, Windows adapter, scheduler | 12 | 6 |
| 2 | CLI, app, config, logging, autostart | 3 | 0 |
| 3 | final audit across 9 dimensions | 8 | 3 |

Empirical verification beyond review:

- **Mutation testing.** Around twenty safety guards were deliberately broken to confirm the test suite
  catches it. Three survivors exposed real gaps, all in uninstall safety, and regression tests were added.
- **Crash-window matrix.** The process was killed at four points around sending. After restart, every
  case sent at most once.
- **Cross-process race.** Four processes raced to reserve the same interruption, eight times, with
  exactly one winner each time.

A later review took in the installer, the plugin's skill and MCP tools, the Windows named
objects and the release workflow as well as the runtime, and its findings were checked again by
a second, independent pass. What held up is in the lists below. The PowerShell fix is
tested by running the original payload through the real interpreter (`tests/test_pwsh.py`), and
the named-object check was measured against a real low-integrity process.

The parts the port added - the reader of Antigravity's data, the send relay and the plugin - are
held by their own tests; the relay refuses a request that is not bound to its identity and to
Antigravity's data folder.
No adversarial review of those parts has been recorded yet.

## Notable issues found and fixed

These were found and fixed in the code this product is built from, before the port; every fix is
in this product.

- **The loaded-state probe could acquire the app's own exclusive writer lock** when the byte range was
  momentarily free, which could make the app's own lock attempt fail with a lock violation. The locking
  code was removed entirely.
- **Autostart could point at the wrong state.** With a home configured by environment variable, the
  registered command omitted it, so the autostarted watcher would use a different state database and a
  different single-instance mutex, allowing a second watcher and silently resuming nothing.
- **Uninstall could delete same-named files it never created.** Fixed with the provenance marker.
- **Uninstall treated an unverifiable watcher probe as "not running".** Now fails closed.
- **NTFS junctions bypassed directory confinement**, because `is_symlink()` does not detect them.
- **A transient engine probe failure at logon terminated the watcher** for the whole session.
- **Two inherited bugs made the prototype non-functional**: detection results were rejected by the store,
  so nothing was ever registered or resumed, and the entry point swallowed all exit codes.

From the later review:

- **A folder or conversation name could run PowerShell.** Toast text and shortcut paths were
  written into the script as single-quoted strings, escaping only the ASCII apostrophe. PowerShell
  also treats U+2018, U+2019, U+201A and U+201B as single quotes, so a name containing one ended the
  string and the rest ran as PowerShell under the user's account, silently. Values now travel as
  environment variables to constant scripts.
- **An upgrade could leave the old watcher running.** Renaming `app/` under a live watcher succeeds,
  so the old code carried on from the renamed copy and a security fix could be installed but not in
  effect. The installer now asks it to stop, as described under *Upgrading*.
- **`Install.cmd` and `Uninstall.cmd` called `chcp` and PowerShell by bare name**, so `cmd.exe`
  would run a program of the same name sitting in the same folder - which, if that folder is
  Downloads, could be any earlier download. Both are now called by full path.
- **The MCP tools let content in a conversation turn recovery back up without asking.**
  One switch needed no approval in either direction, so a prompt-injected turn could undo the
  user's pause; `reset_recovery_budget` revived exhausted recoveries the same way; and
  `update_settings` offered the engine path. See *Tools that turn recovery back up request approval
  through MCP annotations*.
- **The skill ran the setup script by a relative path**, which resolves against the user's
  project. It now gives the absolute path inside the plugin.
- **A lower-integrity process could squat the watcher's mutex or stop event.** Creating the mutex
  first made status report a running watcher when none existed and kept the real one from
  starting; creating and signalling the stop event made a real watcher quit on start, logging
  only an ordinary stop request - nothing that points to the planted event. Such objects are now
  refused and logged. This covers an object a lower-integrity process creates first.
  It does not cover a lower-integrity process that opens the running watcher's mutex and takes it
  when the watcher exits: that mutex carries the watcher's own Medium label, so it is not
  refused, and status reports a running watcher.
- **The release workflow's dry run was not one.** A manual run against a tag could publish, and a
  manual run against any ref ran that ref's code holding a write token left in `.git/config`. The
  workflow is split into the two jobs described under *Release integrity*.
- **An interrupted install was destroyed by the run that came next.** The old `app\` and
  `runtime\` are moved aside before the new ones are copied in, and the first thing the next run
  does is delete every `*.old-*` directory it finds - so a power cut between the two left the
  only complete copy under exactly that name, and the recovery attempt was what destroyed the
  installation. A journal written before the first move now tells the next run what to
  put back, as described under *Installing*.
- **Whatever sat at the payload root was copied into the installation home.** It was a wildcard
  copy, so a stray file in a release landed in the home under whatever name it carried,
  including the two this product reads as proof that the home is its own
  (the provenance marker and `runtime.json`). The two files that belong there
  are now copied by name, and a payload missing either fails the install before anything is moved.
- **An upgrade switched automatic recovery back on, and put back a sign-in start that had been
  removed.** Plain `setup` runs the engine's `enable`, so upgrading over an installation whose
  owner had paused recovery turned it back on silently, under the name of an update. The
  installer, and Repair in the window, now run setup with `--keep-state` whenever the program
  directory is already there: the pause is left alone, and the sign-in entry is re-registered
  only where the one registered is already this installation's.
- **Text sent as a switch's value turned the switch on.** The window's bridge read the
  `enabled` value of its switch commands with a plain truth test, so any non-empty string counted
  as on: `{"enabled": "false"}` switched automatic recovery on, and for Run at Windows sign-in
  wrote this product's value under the current user's `Run` key; a request with no value switched
  them off. The settings window always sends a real `true` or `false`, so its own switches were
  never affected; a request made some other way could be. Anything but a boolean is now refused,
  with the control layer's own code, before the control layer is asked.
- **A settings value of the wrong type was accepted whenever it equalled the default.** An update
  was compared with what it coerced to, and coercion answers a value it does not like with the
  field's default - so `{"reduce_motion": 0}` and `{"notifications": 1}` were accepted while
  `{"notifications": 0}` was refused. The type the settings schema publishes is now checked
  first, for every field, and a wrong one is refused whatever it equals.
- **The release job checked fewer entries than an installed bootstrap requires of an update.**
  It did not check the plugin manifest, `scripts/plugin_setup.py` or the icon at the
  payload's root, so an archive missing one could have been published and then refused by every
  installed copy. It now checks everything the bootstrap requires, and tests hold the two lists to
  each other in both directions and to what published bootstraps require.

## Residual risks

- Which of Antigravity's two quota pools stopped a conversation cannot always be told from its
  records with certainty: the stop's error does not name the window. Before sending, the product
  waits for the reset time written in the stop itself and looks again. This reduces but does not
  eliminate the uncertainty.
- The send goes through Antigravity's own `agentapi send-message` command, run by the relay inside
  Antigravity. An Antigravity update can change what that command does without the product
  noticing. This is mitigated rather than eliminated: every send is still proven afterwards by the
  per-interruption marker in a new user turn of that exact conversation, an unproven send is never
  recorded as a recovery, and `status`, `doctor` and the log say clearly when the app is not one
  the product was checked against.
- Nothing is sent while the Antigravity desktop app is not running, or while the plugin is
  switched off in Antigravity; the product says so and waits. This is a documented product
  limitation, not a security control.
- If withdrawing a request cannot be confirmed - the relay may already have handed it to the app -
  the record becomes `submission_unknown` and the message may arrive in the conversation. The tool
  never sends it again.
- A lower-integrity process that holds the watcher's mutex or stop event name keeps recovery from
  running while it holds it. A planted mutex makes status read unknown and a planted stop event
  makes the watcher refuse to start, so status reads not running; both are logged as
  `named_object_squatted`. This covers an object a lower-integrity process creates first. It does
  not cover a lower-integrity process that opens the running watcher's mutex and takes it when the
  watcher exits: that mutex carries the watcher's own Medium label, so it is not refused, and
  status reports a running watcher.
- Content in a conversation can pause recovery without a prompt, through `pause_auto_recovery`,
  where the client runs the product's MCP tools. Pausing withdraws a continuation request the relay
  has not yet taken. A withdrawal that can be confirmed returns that recovery to waiting with its
  attempt returned, so resuming picks it up; only a withdrawal that cannot be confirmed
  (`submission_unknown`), or a pause over an already uncertain submission (`failed`), is final.
  Either way the message is never sent twice.
- Content in a conversation can also switch recovery off for one conversation without a prompt,
  through `disable_conversation_recovery` - and that one is not reversible. It cancels every
  recovery that conversation has waiting, switching the conversation back on does not revive them,
  and giving attempts back refuses a cancelled recovery. What it costs is unfinished work left
  unresumed, never a message sent twice.
- Whether the client shows an approval prompt for the tools marked destructive is up to its
  approval settings, not this product.
- Any program running under your Windows account can write a request into the product's `relay/`
  folder, as it can your other files. The relay refuses one that is not bound to its own identity
  and to Antigravity's data folder, too old, too long or for a conversation that is running a turn;
  a program that can already run as you could also type into the app itself.
- Nothing this project builds is Authenticode-signed (the two executables, the setup programs,
  `Install.cmd`, `Uninstall.cmd` and the PowerShell scripts); the bundled Python interpreter keeps
  the signatures it was published with: the Python Software Foundation's on `pythonw.exe`,
  `python.exe` and the Python DLLs, and Microsoft's on the two Visual C++ runtime DLLs. Releases are
  not GitHub-immutable. Trust in a download rests on the pinned digest and the provenance
  attestation (*Release integrity*, *Verifying a release*). Two different compiler builds have never
  been compared ([VERIFY.md](VERIFY.md)).
- A Custom message is sent as written, and the app's model reads it as your own words. The checks
  above decide which values it may contain and that it cannot change what is recovered; they do not
  judge what it asks the model to do. Any program running under your Windows account can also edit
  `config/settings.json`, as it can your other files; the placeholder and length checks still apply
  to what it writes.
- The compatibility data a refresh fetches is not signed. It comes over HTTPS from this repository's
  `main` branch, so anyone who can change that branch can change what the next refresh on every
  machine receives. What such data could do is bounded by the rules under *Compatibility data can
  only restrict*: at worst it marks a build of the app incompatible and recovery stops for that
  build until the data changes again - unfinished work left unresumed, never a message sent that
  the local checks would refuse. Any program running under your Windows account can also write
  `config/desktop-compat.json`; it is validated on every read, and the same rules apply to it.
- What other people report can be made up. The check a report's pull request runs refuses one that
  could not have been measured - a setup that could not have written it, times the machine could
  not have recorded, a copy of a filed report - but nothing proves that a plausible report was
  measured, so the counts beside a version are only as honest as the people who sent them. They are
  shown as other people's reports and change nothing: no state, no check and nothing sent moves with
  them.
- In the advanced edition, a capability a person turned on does, by design, what the standard
  edition refuses. Each rests on a measurement, and a failed or missing one is a warning the person
  confirmed rather than a refusal. The policy keys that can forbid them are what a cooperating
  installation obeys, not a lock. And a measurement run by hand makes its calls into the
  conversation it names from an installed copy as from a source checkout; only its record is
  refused where there is no `docs/evidence/live/`.
- A version picked with *Install another version...* that reads an older state has the state
  converted before its installer runs. Between the two, reading the state no longer upgrades it - not
  through the window, the panel, the plugin's tools or the command line - nor does a window or an MCP server
  left open after the pick, once the older version's files have replaced the ones it runs from; the
  control layer starts no watcher - the window's Start watcher, the bridge's `start-watcher` and
  the `start_watcher` tool all wait for the install lock - but a watcher started outside it, from
  the command line as an installer's own setup does, would still bring the state back to the current
  schema; the older watcher would then refuse that state and send nothing. That fails closed, but
  recovery stays off until the installation is repaired. An older
  installer can also fail after the conversion: the state then stays converted, which sends less and
  never more, and the copy taken first is kept for forensics, not restored.
