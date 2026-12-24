# Privacy

Antigravity Auto Resume runs on your machine. It has no server, no account and no telemetry, and
the watcher makes no outbound network request of its own.

This page describes the standard edition. There is an advanced edition as well
([EDITIONS.md](EDITIONS.md)), which is not part of the first release;
[The advanced edition](#the-advanced-edition) says where it stands.

It does cause network traffic, though, and that is worth stating up front rather than in a
footnote. There are four kinds, and they are genuinely different:

- **Google, through Antigravity.** The resumed turn runs in your Antigravity desktop app, signed in
  as you and under your own settings, and goes to Google (or to whichever model provider that
  conversation uses in Antigravity) like any turn you start. This product hands Antigravity one
  message for that turn, through its own plugin, and that message becomes part of the conversation.
  When a temporary stop waits for a quota reading, the watcher also runs Antigravity's own
  `agy usage --json` command, hidden, which asks Google for the signed-in account's quota as the
  app does. And when you use the plugin's MCP tools inside a conversation, what those tools return
  becomes part of that conversation and goes to Google like any tool output (below).
- **GitHub, when you download it.** The setup program and the ZIP come from this repository's
  releases page on GitHub, and downloading either is an ordinary GitHub download. Running the setup
  program downloads nothing more: the archive it installs is inside it.

- **GitHub, when you ask whether there is a newer version.** The Diagnostics page has a *Check for
  updates* button, and `scripts/bootstrap.ps1 -CheckOnly` does the same from a command line.
  Pressing it makes one HTTPS request to
  `github.com/songyb111-gachon/antigravity-auto-resume-windows/releases/latest`. It is a `HEAD`
  request, so no page is transferred and none is read: the answer is the address the
  redirect ends at. Choosing to install then downloads that release's archive and its
  checksum.

  The same press makes one more request once github.com has answered, because
  `releases/latest` never names a pre-release: one HTTPS `GET`, without signing in, to GitHub's
  list of this repository's ten newest releases,
  `api.github.com/repos/songyb111-gachon/antigravity-auto-resume-windows/releases?per_page=10`. No
  redirect is followed, so it goes to api.github.com and nowhere else. The list is read for the
  newest pre-release newer than both your version and the newest release; if there is one and no
  release to offer first, the window asks whether to install it, with *Not now* as the default, and
  nothing is installed unless you say yes. A yes asks both questions again, because a release may
  have been published while the question was open - then that release is what you are told about,
  and nothing is downloaded - and otherwise downloads the pre-release's archive and its checksum as
  above. A list that cannot be read, or has not arrived within the time the check has left, changes
  nothing else in the answer.

  *Install another version...*, on the same page, reads that list as well, all of it, because it
  shows every version you may pick: up to twenty HTTPS `GET` requests, without signing in, to
  `api.github.com/repos/songyb111-gachon/antigravity-auto-resume-windows/releases?per_page=30&page={page}`,
  where only the page number changes, with no redirect followed. It reads them when you press the
  button and once more when you confirm a version, and at no other time; a page that cannot be read
  lists nothing and installs nothing. Confirming then downloads that one version's archive, and its
  checksum where no digest is pinned for it, as above. Whether your administrator has set a policy
  for this product it reads from this PC's registry, read only, and that answer goes nowhere.

  Nothing about you is sent. None of these requests carries an identifier this product invented — no
  installation id, no version of yours, no machine name, no account — and GitHub sees what
  it sees for any anonymous request to a public page or its API: an IP address, a time and a
  user agent. It happens when you press the button and at no other time.

- **GitHub, for the compatibility data, when you ask for it.** The Diagnostics page has a *Refresh
  compatibility data* button, and `scripts/bootstrap.ps1 -Compatibility` does the same from a
  command line. *Check for updates* refreshes the data too, once github.com has answered it, whether
  or not an update exists; it skips the refresh when github.com could not be reached, or when too
  little of the check's time is left. Each refresh is one HTTPS `GET` to one constant address, with
  no query string: this repository's own data file on its main branch,
  `raw.githubusercontent.com/songyb111-gachon/antigravity-auto-resume-windows/main/src/antigravity_auto_resume/data/antigravity_compat.json`.
  If a redirect ends anywhere but raw.githubusercontent.com, the download is refused; as for the
  release download, that check comes after the download, so a redirect would still send the
  request to the host it pointed at before the file is refused.

  Nothing about you or this machine is in the request: no installation id, no version of yours,
  no machine name, no account - and not the Antigravity version you have, which is why the whole
  file is fetched and matched here. GitHub sees an IP address, a time and PowerShell's standard user
  agent, as for any anonymous download. What comes back is data and is never run: this
  installation's own validator keeps it (see [What it stores](#what-it-stores-and-where)) only if it
  is valid compatibility data, and that data can only make the watcher more careful. It happens only
  when you ask for it, with one of those buttons or those commands, in the standard edition.
  The advanced edition's optional weekly update check makes the same request.
- **Nothing for reports.** This product sends no report of its own. **Diagnostics > Compatibility
  report from this PC...** writes, when you ask, a report of how recoveries on this PC went, from
  this product's own records - counts, states and times per Antigravity Desktop version, with no
  conversation text, no ids, no paths and no names - and shows it whole with its SHA-256, so you
  can read exactly what it says. It is written to the window and nowhere else, and nothing sends it;
  what you do with it is up to you. **Diagnostics > Export diagnostics...** writes a redacted
  diagnostics bundle when you ask for it, with a copy of that report in it, and never sends it.
  The Reported by others line next to the Desktop version is a count of the reports other people
  filed for that exact version. It is not fetched: the counts are a file that comes with the
  release (`data/reported.json`), the refresh above never carries it, and this release ships it
  with no reports in it. It changes nothing this product does.

**There is no automatic update check, and no automatic compatibility refresh.** Nothing polls,
nothing checks on a schedule, and nothing checks when the window opens or when the watcher starts.
A machine that is never asked makes none of these requests, and a machine that never installs
makes none of the GitHub requests at all.

The sections below take each in turn.

## What it sends to the developer

Nothing, beyond the aggregate download count GitHub shows for every release (see
[Installing it](#installing-it)) and, if you press *Check for updates* or *Refresh
compatibility data*, up to three more anonymous requests to public GitHub addresses and, for *Install another version...*, up to twenty reads of the list of releases each time it is read (when you open it and again when you confirm), then the download you confirmed. There is no
telemetry, no analytics, no crash reporting, no opt-in reporting, no automatic update check and
no automatic compatibility refresh — no endpoint of any kind exists to
receive them, because no collection service is operated for this project. Local statistics
in the window are read from your own database and never leave it.

Specifically, this tool itself sends none of the following to its developer or to anyone
else; what reaches Google through Antigravity is described next:

- your prompts, or any conversation content;
- assistant replies;
- tool input or tool output;
- file or repository contents;
- account identifiers, email addresses or subscription details;
- credentials, API keys, tokens or cookies;
- raw error bodies from the provider;
- conversation titles, project names or working directory paths;
- conversation UUIDs, recovery counts or any other statistic about what it did.

Some of it does leave your computer, and then through Antigravity, to Google (or, for the
conversation, to whichever model provider the conversation uses): the conversation, when the
desktop app runs the resumed turn, with the one continuation message this product handed it.

This is a property of the code rather than a policy: nothing under `src/` or `scripts/*.py`
imports a networking module, and a test fails if an import statement names one, so the
watcher opens no connection of its own. The plugin's relay, which runs inside Antigravity, is
that same Python code. The connection the resumed turn makes is Antigravity's own.

## Installing it

You install it with the setup program, or with `Install.cmd` from the ZIP, both published on this
repository's releases page. Either way the only download is the one you make yourself from GitHub:
the setup program carries the release archive inside it, unpacks it to a temporary folder and runs
that archive's own `Install.cmd`, and `Install.cmd` installs from the files already on disk.

- The download contacts **github.com** and GitHub's release storage over HTTPS, as any download
  from a releases page does.
- It uploads nothing. No prompt, conversation, account identifier, machine identifier or
  recovery data is attached to the request. GitHub sees your IP address and your browser's
  User-Agent, as it would for any download.

When the Dashboard installs a version for you - after *Check for updates* or *Install another
version...* - `scripts/bootstrap.ps1` makes the download instead:

- it contacts **github.com** and GitHub's release storage over HTTPS, following at
  most five redirects. After the download finishes, the host it finally landed on is
  checked. If it is not one of three GitHub hosts, the file is discarded and nothing from it
  runs. Because the check comes after the download, a redirect to another host would still
  send the request there, with the details below, before the file is refused;
- it downloads at most two things: that version's release archive - the installed edition's - and,
  only when no digest is pinned for that version, the `.sha256` published beside it;
- the URL is built from constants in the repository and the version chosen. Nothing you type
  becomes part of it;
- it uploads nothing. GitHub sees your IP address and PowerShell's standard User-Agent, which
  names your Windows version and locale (for example `ko-KR`), as it would for any download made
  from PowerShell.

The downloaded archive is checked before anything in it runs: against the digest pinned for
that version in `scripts/release.json`, which comes from the main branch, where
each version's digest is committed after its release is published; or, for a version with no
pin yet, against the `.sha256` published beside it. The bootstrap says which of the two it
used. When you hand the bootstrap a file with `-ArchivePath` instead and the version has no
pinned digest, there is nothing to compare the file with; the bootstrap says so, and only
its checks of the archive's contents apply.

The installer then copies the program into the installation directory and copies this product's
Antigravity plugin into Antigravity's plugins folder,
`%USERPROFILE%\.gemini\config\plugins\antigravity-auto-resume\`, filling in the paths of this
installation; it downloads nothing for that, and changes nothing else of Antigravity's. Antigravity
turns the plugin on by default, and you can switch it off there (see
[The plugin inside Antigravity](#the-plugin-inside-antigravity)).

GitHub therefore sees an ordinary download request and counts it in the repository's public
download total; no wording here can make installing this tool invisible to GitHub. The watcher
the installer starts behaves as described under [What it runs](#what-it-runs).

Nothing in `Install.cmd` checks the archive for you — it installs whatever it was unpacked from —
so check the ZIP before you extract it. In PowerShell:

```powershell
(Get-FileHash .\AntigravityAutoResume-vX.Y.Z-win-x64.zip -Algorithm SHA256).Hash
```

Compare the result, ignoring case, with the `.sha256` file published beside the archive,
and with the digest pinned for that version in
[`scripts/release.json`](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/scripts/release.json)
on the main branch. The pinned digest reaches you by a different channel — a commit in this
repository, not a release asset. A version is pinned once its archive has been published,
so for the newest release there may briefly be only the `.sha256` to compare with. The setup
program has a `.sha256` of its own beside it. With the GitHub CLI you can also check which
workflow built the archive (this asks GitHub for the archive's attestation, and fetches Sigstore's
public signing roots):

```powershell
gh attestation verify .\AntigravityAutoResume-vX.Y.Z-win-x64.zip `
    --repo songyb111-gachon/antigravity-auto-resume-windows `
    --signer-workflow songyb111-gachon/antigravity-auto-resume-windows/.github/workflows/release.yml `
    --source-ref refs/tags/vX.Y.Z
```

An attestation says which workflow run built the archive. Nothing this project builds is
Authenticode-signed — the two executables, the setup programs, `Install.cmd`, `Uninstall.cmd` and
the PowerShell scripts — while the bundled Python interpreter (`pythonw.exe`, `python.exe` and its
DLLs) keeps the Python Software Foundation's signature, and the two Visual C++ runtime DLLs keep
Microsoft's.

The watcher itself contacts no GitHub host: the code that reaches the network is the
PowerShell installer, and a test fails if any module under `src/` or `scripts/*.py` imports
a networking module. The standard edition's update check and compatibility refresh are that same installer,
run by a button. The advanced edition can call that installer for its optional weekly check.

## What it reads

It reads Antigravity's own local data, in your `.gemini\antigravity` folder, to notice that a
conversation stopped at its quota and to decide when resuming is safe. Antigravity's databases are
opened read-only (SQLite `mode=ro` with `query_only`), and its transcript files are opened for
reading only:

- the conversation summaries database (`conversation_summaries.db`): for each conversation, its
  UUID, whether it is a subagent's (one that is is left alone), its status (running or idle, and
  whether it is fully idle), its step count and the index of its last user step;
- the conversation's own step records (`conversations\<uuid>.db`): each step's index, kind and
  status, whether it has a subtrajectory, and the size of any error it holds. For the step that
  stopped the turn it reads the error Antigravity recorded there: whether the reason is the quota,
  and the reset time written in it. Only a category name, the quota pool and the reset time are
  kept, and the error itself is dropped at once. A "0% left" display is not read as a stop;
- the exact conversation UUID and the index of the stopped step;
- the conversation's `title` and its workspace folder from the summaries database, used only as
  labels in a notification (only the folder's last segment is kept);
- only while Settings let some projects resume without you and not others (the default lets every
  project resume, and then this is never read): the conversation's project id and workspace
  folder, read to make one SHA-256 digest of the project - the id's, or else the folder's - and
  dropped. The digest decides whether an interruption waits for you when it is detected; nothing is
  ever found by it;
- only while the context-cost guard is on (off by default): the number of tokens the conversation
  has used, added up from the counts Antigravity writes in its transcript. The count is kept on the
  recovery, shown in Pending and compared with the limit you chose;
- only while the task-changed guard is on (off by default): the newest turn's model from the
  transcript and the workspace folder's `.git/HEAD` (read as a file, never by running git and never
  on a network share), combined into a SHA-256 digest and dropped. Approval mode is not checked and
  no conversation text is read or kept;
- only while needs-you notices are on (off by default): Antigravity's terminal error codes (never a
  turn you stopped yourself) and, when a stall time is chosen, the newest step's timestamps and
  status to tell whether a turn stopped moving while Antigravity runs; no conversation text is read
  or kept.

It also asks Windows content-free questions, chiefly two: whether the Antigravity desktop app is
running, which it reads from the heartbeat its own relay writes while Antigravity runs it (see
[The plugin inside Antigravity](#the-plugin-inside-antigravity)); and, through a Toolhelp process
snapshot (`CreateToolhelp32Snapshot`) and `QueryFullProcessImageNameW`, the executable path of any
running `Antigravity.exe` process this account can open (falling back to
`%LOCALAPPDATA%\Programs\Antigravity\Antigravity.exe` when none is running). It verifies that the
chosen `Antigravity.exe` carries Google LLC's Authenticode signature and reads its Windows file
version resource, without ever running it. The rest are content-free too: the program path of every process this
account can open, asked only before it deletes a folder an update set aside, to see whether a
program still runs from it, and kept nowhere but as a count in the log; the per-user
registry values it registered itself; whether High Contrast is on and whether
Windows is set to show apps light or dark - the per-user `AppsUseLightTheme` value, which it
reads and never writes - so
the Dashboard, the popup and its menu can be drawn to match; and the integrity level of the
watcher's single-instance mutex and stop event. The notification card and the icon's motion ask a
few more, all content-free and described under [Notifications](#notifications). An installed copy
also reads, and never writes, the seven values an administrator may set under
`Software\Policies\AntigravityAutoResume` in `HKEY_LOCAL_MACHINE` and
`HKEY_CURRENT_USER` - five switches, a number and a span of hours (the guide's *Settings an
administrator manages*) - each time it reads its settings. Nothing else under that key is read, and a
PC nobody manages has none. Only while the setting that needs it is on (each
is off by default): how long the PC has been awake (`QueryUnbiasedInterruptTime`), which beside the
clock says how long it slept, and a notice from Windows when it wakes
(`RegisterSuspendResumeNotification`), for **Ask me after a sleep longer than** and **Keep this PC
awake**; whether the PC runs on mains power (`GetSystemPowerStatus`), for **On mains power only**; and
whether Windows reports this PC connected to the internet (the Network List Manager's
`GetConnectivity`), for **Wait for an internet connection** - a question Windows answers from what it
already knows, with nothing sent to find out. **Keep this PC awake** is a request, not a question:
`SetThreadExecutionState`, which the watcher makes and takes back and which changes no setting.
The power action after usage-limit recoveries, which is off by default, asks
Windows three more things. The first is whether this account holds the shut-down privilege
(`GetTokenInformation` on its own token, `TokenPrivileges`) and which sleep states the PC offers
(`GetPwrCapabilities`), which say whether Sleep, Hibernate and Shut down can be offered: the
Dashboard asks it each time it shows the power action's card in Settings and when the power action
is turned on, and the watcher while it is on. The other two the watcher asks only while it is turned
on: how long ago the last keyboard or mouse input came (`GetLastInputInfo` - a time, never what was
typed or where, with no hook); and, for Shut down, how many other sessions are signed in
(`WTSEnumerateSessionsW` - a count, never a user name). Before counting down, the power action also
checks Antigravity's conversation summaries against recent transcripts, whether the desktop app runs
and its relay answers, and counts unfinished relay requests and queued steps. Only counts and a yes
or no are kept, for that look.
And at every setting, about the watcher itself: how much memory its own process has
committed and the most it has (`K32GetProcessMemoryInfo`, of that process only); the number Windows
gives the sign-in it runs in (`GetTokenInformation` on its own token, `TokenStatistics`, of which only
that number is kept - a counter that names no one, new at every sign-in); and how long ago Windows
started (`GetTickCount64`). The Dashboard asks the last two of its own
process, to compare - that is how a watcher that stopped unexpectedly is told from one that ended with
an earlier sign-in. The Dashboard as it opens, the popup and the notification
card each time they appear read Windows' text size - the per-user
`TextScaleFactor` value under `HKEY_CURRENT_USER\Software\Microsoft\Accessibility`, which they read and
never write - to draw text at it. At the same moments they ask which face Windows' interface font is and
which of the product's own letters, in the language it speaks, that face and Segoe UI have a glyph for
(`GetGlyphIndicesW`), so a language that font lacks letters of is set in Segoe UI. The Dashboard's
Diagnostics also asks, when it opens, who Windows lets open this product's `config\` folder: the
folder's access list (`GetNamedSecurityInfoW`, the list alone) and this account's own security
identifier from its own token (`GetTokenInformation`, `TokenUser`), to compare the two. Only one
word is kept of the answer - your account only, other accounts too, or not checked - and nothing is
written.

The watcher also reads the shape of Antigravity's summaries database - which columns its table has,
by name only, through the same read-only connection - so that it selects only columns that are
there.

No decision rests on the text of your messages, except whether one of them carries this
tool's own marker (below). The conversation-name label comes from the summaries database's
`title` only. Identity always comes from the UUID, never from a label.

Some files and folders it never opens at all, wherever they are: Antigravity's sign-in and browser
stores (cookies, local and session storage, IndexedDB and the like), its app storage file, the
daemon's hub files, and any file whose name speaks of a credential, a token, a secret, a password or
an API key. A test holds that rule.

Two reads pass over your conversation itself, and it is better to say so plainly:

- **To read where the conversation stands**, it reads the conversation's full transcript
  (`brain\<uuid>\.system_generated\logs\transcript_full.jsonl`) a line at a time. That file is your
  conversation. From each line it keeps only the step's index, kind, status and time, the token
  counts, and the model's name, which says which quota pool the conversation uses; an error's text
  is read only to classify it, and only the category is kept. The rest of each line is dropped as
  soon as it is parsed.
- **To prove its own message arrived**, it looks in that same transcript for a new user turn whose
  text carries its own marker. The text of your user turns is searched for the marker; only whether
  the marker is there, and in which step, is kept. The relay's "accepted" alone is never taken as
  delivery.

No conversation content from either of them is stored, logged or sent. What is kept is the reset
time (which is also logged), the quota pool's name, and the marker of the tool's own message.

It does not itself open an Antigravity database, transcript or configuration file for writing.
SQLite's read-only access does take shared locks and, for a WAL-mode database, opens the
shared-memory index (the `-shm` file) for writing to update it. It does not read credential
storage, and it never sees a token: the token Antigravity gives the relay to send is used only to
send, and is never stored or logged.

When Antigravity's state has to change, it asks Antigravity to make the change through Antigravity's
own channel:

- its relay, which Antigravity starts as part of this product's plugin, sends its one continuation
  message into one exact conversation, by its UUID, as a message from you - never with a model
  chosen, so the turn runs on the conversation's own model and quota pool;
- at install and uninstall, the installer copies the plugin folder into Antigravity's plugins
  folder and removes it again, and only that folder.

Antigravity makes the change itself. It never switches a conversation's model, never calls one of
the app's private interfaces, and never writes Antigravity's settings.

## What it runs

Every process it starts for recovery runs on your machine:

- Windows PowerShell, by its full path under `System32` and with fixed scripts, to raise a
  notification. The Restart Manager is called directly, not through PowerShell. Setting up the
  Start Menu shortcut runs a fixed PowerShell script too.

- Antigravity's own `agy` command line, as `agy usage --json`, to read the quota - only when a
  temporary stop (a rate limit, a server error or a timeout) waits for a reading, or when you press
  Retry now or Rescan on a task waiting for its quota reset, and at most once every 5 minutes. It
  runs hidden: no console window, no shell, no input, an argument list, from this product's own
  folder, on a background thread, and it is stopped by its process if it takes longer than 30
  seconds. It reads the signed-in account's quota per pool and window; it starts no conversation
  and no turn and sends no prompt. Of its answer only the per-pool numbers are kept - whether quota
  is left, the reset time and the buckets' numbers - never its text. `agy` is looked for at its
  default place, `%LOCALAPPDATA%\agy\bin\agy.exe`, then on PATH; this product does not install
  it. Without it, temporary stops are not continued.

It never starts Antigravity and never runs `agy` to send or start a turn.

Values such as a notification's label or a shortcut's path reach those scripts as
environment variables rather than as script text, so PowerShell does not parse them as code.
No Python code here uses `shell=True`, `os.system`, `eval` or `exec`, and every
Python subprocess gets an argument list. Installing, uninstalling and updating are PowerShell
scripts as well (`install\install.ps1`, `scripts\bootstrap.ps1`). The update check and the
compatibility refresh are `scripts\bootstrap.ps1` too, started from the window by Windows
PowerShell's full path; the refresh then runs this installation's own bundled Python once, to
validate what it downloaded.

The resumed turn is not run by any of those processes. The watcher leaves one request in its own
folder; the relay inside Antigravity passes it to the app as one message, and your Antigravity desktop
app runs the turn, signed in as you and under your own settings, exactly as if you had typed the
message yourself, and sends it to Google as it does every turn. It is sent only while the app runs,
only when that conversation is fully idle, and only after the reset time written in the stop itself
has passed - or, for a rate limit, server error or timeout, only when a live quota reading shows quota
left - so the turn runs on quota and this product never spends AI credits on its own. (With AI credit overages on, Antigravity does not stop at the quota, so there is nothing
to resume.) That message is written in the continuation language you chose - by default the
interface language - from translations that ship with the product, or, if you chose the Custom
style, it is your own Custom message exactly as you typed it. Like every continuation, it becomes
part of the resumed conversation that Antigravity sends on, so write nothing in it you would not
type into that conversation yourself.

## The plugin inside Antigravity

This product's Antigravity plugin has four parts, and none of them opens a network connection of
its own:

- **The send relay**, a sidecar Antigravity starts and stops with the app. It runs this
  installation's own bundled Python (`pythonw.exe`), with no window. It waits for a request file
  from the watcher in this product's own folder, sends exactly one message into exactly one
  conversation for each, and does nothing else. To send it calls the language server Antigravity
  provides it, with the address and token Antigravity gives it in its environment; that token is
  used only to send, and is never written down or logged. It writes a heartbeat every two seconds,
  so the watcher knows the app is running, and the outcome of each request as a word.
- **A Stop hook**, which Antigravity runs when a turn ends. It discards what Antigravity hands it
  without reading it, and writes only one file in this product's folder: the word *stop* and the
  time. Nothing in this version reads that file.
- **The MCP server and settings panel** (`mcp_config.json`, `mcp/run_mcp.py`), one local stdio
  server under key `resume` that Antigravity starts with this installation's bundled
  `pythonw.exe`, running the installed product's code with its working folder set to the product's
  folder, no environment variables set and no network. It serves twenty tools and one self-contained
  MCP App settings page (`ui://antigravity-auto-resume/settings`) that loads no external file and
  makes no network request.
- **The skill** (`skills/antigravity-auto-resume/SKILL.md`), copied into the plugin by setup, which
  tells Antigravity how to use those tools and, when they are not available, the command line.

You can switch the plugin off in Antigravity (Customizations > Installed, Disable on its card).
Antigravity then stops the relay and the plugin's server, the product sends nothing, and the
Dashboard says so.

### When you use the tools and settings panel in Antigravity

The plugin gives Antigravity twenty tools — `open_settings`, `get_status`, `list_pending`,
`get_recovery_statistics`, `get_recovery_timeline`, `preview_recovery_message`, `update_settings`,
`restore_default_settings`, `pause_auto_recovery`, `resume_auto_recovery`, `turn_off_power_action`,
`cancel_recovery`, `reset_recovery_budget`, `start_watcher`, `retry_now`, `postpone_recovery`,
`release_hold`, `disable_conversation_recovery`, `enable_conversation_recovery` and
`clear_recovery_history` — and a skill that falls back to the tool's commands (`status`, `pending`,
`doctor`, `logs`).

When a tool runs inside an Antigravity conversation, what it returns — the one-line summary and
the structured data — becomes part of that conversation and goes to Google like any tool output.
When you open the settings panel by hand instead (as a side panel beside a conversation or as a full
page from the left sidebar), Antigravity's documentation says the app calls `open_settings` with
`{}` without starting a model turn; the panel's view then reads and changes settings by calling
those same tools on the local MCP server through the app's `postMessage` bridge (this product does
not claim what Antigravity itself does with those view calls beyond its official documentation).

What each tool returns:

- from `get_status`: the version and edition code (`standard`, `advanced`, or `advanced_not_loaded`),
  whether recovery is on, `observe_only`, whether the watcher is running and whether sign-in
  autostart is registered, counts by state and public code, `watcher.self_check` (closed codes or
  null), `watcher.usage` (the last reading's numbers and times, or null), `power_action` while its
  file exists (closed words and times, no id), your settings — which say of any engine path only
  `<set>` or null, never a path, and include the text of any Custom message you wrote in the Dashboard
  (readable there, never writable) — and public Desktop facts under `desktop` and
  `watcher.compatibility` (`home_found`, `relay`, `relay_reachable`, `app`, `version`, `agy_found`,
  `version_source` as a code, `compatibility` code, and `compatibility_data` source and sequence
  number). It leaves out the installation directory's path (which normally includes your Windows
  user name) and every local file path;
- from `turn_off_power_action`: whether the power action was on — one sentence and status fields;
- from `list_pending`: the pending recoveries, with their full 64-character interruption ids,
  conversation UUIDs, states, public codes, reasons, overlays, categories, times and attempt counts
  (and up to 200 of the newest, finished ones included, when `include_finished` is true, without
  those *Clear history* hid); `open_settings` returns those
  together with the status, settings and schema above;
- from `get_recovery_timeline`: one recovery's whole chain as event codes, reasons, actor, turn
  references, counters, receipts and times, with the interruption ids of that chain and not the
  conversation's — codes and times only, no prompt, reply or error text;
- from `get_recovery_statistics`: over the last `days` days or all time, how many interruptions
  were detected and how many continuations were sent, how they ended, the medians and a count by
  kind — numbers only, no ids;
- from `preview_recovery_message`: the exact text a continuation would have for one kind of
  interruption, under your current settings or under a language and style given for the preview —
  this product's message or, when the Custom style is selected, your Custom message. It saves
  nothing and sends nothing;
- from `start_watcher`: the watcher's start state and whether a watcher started from inside
  Antigravity stops when Antigravity closes (`ends_with_antigravity`, read from the Windows job
  object);
- from the commands the skill falls back to (`status`, `pending`, `doctor`, `logs`): the same, plus
  local paths — which normally include your Windows user name — and, from `logs`, recent log lines.
  The `pending` command prints the first 16 characters of each interruption id; `list_pending`
  returns it in full so a tool can address the exact record.

None of it is prompt text, assistant output or tool content. The Dashboard opened from the Start
Menu reads the same information on your machine and sends it nowhere. No tool refreshes or imports
compatibility data: that happens only from the Dashboard or a command line, as described at the top.

## What it stores, and where

Its own records live in its installation directory, `%USERPROFILE%\.antigravity-auto-resume\` by
default (or wherever `ANTIGRAVITY_AUTO_RESUME_HOME` points):

- `config/state.sqlite` — pending recoveries: conversation UUID, the interruption's id, the
  stopped step's id and index, timestamps, failure category, for a quota stop the quota pool the
  conversation used and the one that stopped it, the reset time and whether that reading was
  uncertain, attempt counts, state, flags and the last reason code, and its marker, which it needs
  to prove delivery; also the on/off switch for recovery, with when it was switched on
  and the poll interval, and the switch for each conversation. It also has room
  for a time a recovery is postponed to, a word for why one waits for you, a word for how much
  a conversation asks first, an observe-only switch, and needs-you notices - each the failure's,
  or the turn's that stopped moving, and the conversation's ids, its kind and times - and, only
  while a guard is on, its conversation's token count; all of it empty until you use it.
  Beside those it holds a bounded
  journal of what happened to each recovery - codes, ids, actor, turn references, counters and
  times, at most 5,000 entries and 90 days, with no prompt, reply or error text - and one row
  for the watcher itself: its process id, session id, start and last-tick times, and which code
  version wrote them; the last quota reading and when it was taken - for each of Antigravity's two quota pools
  (`gemini`, `claude_gpt`) and its 5-hour and weekly limits only how much is used, the limit's length and when it
  resets, no account, plan or credit; while it keeps the PC awake, since when; and the most memory its process has
  committed, whether it last stopped on purpose (and when), the number Windows gives the sign-in it
  ran in and when Windows started. None of it is content;
- `config/status.json` — only while **Write a status file for other tools** is on (off
  by default): whether the watcher runs, whether recovery is on, the compatibility word, how many
  recoveries are pending at each state and when the next is looked at, the last quota reading's numbers,
  the product's version, when it was written and the file's format word. No id, name, title or path. Nothing in this product
  reads it, and it goes when the setting is turned off;
- `config/state.vN-backup-<timestamp>.sqlite` — a copy of the state file, taken before the first
  watcher of a new version upgrades the schema and before `downgrade-state` rewrites it. It holds
  what `state.sqlite` held, and it is kept to explain a bad upgrade rather than as a way back.
  Deleting `state.sqlite` does not remove it: `Uninstall.cmd` with `-Purge` takes it with the
  rest of `config/`, and without `-Purge` it stays, as the state file does; the command line's
  `uninstall` deletes `state.sqlite` unless you pass `--keep-state`, and leaves this copy either way;
- `config/settings.json` — your settings, including the interface and continuation languages
  and any Custom message you write in the Dashboard: the message for every
  interruption and any per-kind ones, each at most 2,000 characters, stored exactly as typed. It
  may also hold two lists of projects you set, on a task's row, to resume or to wait for
  you: at most 50 each, and each project only as the 64-digit digest described above - never its
  name or its path; and a message you wrote for one conversation, from its task's row in the
  Dashboard, beside that conversation's id: at most 50 of them, each a Custom message in every way;
- `config/strings-cache.json` — written by the Dashboard window so it can show its first screen
  without waiting for the Python side: the interface text in the language it resolved, the stored
  Interface language and the language Windows prefers, and the key that says whether the copy is
  still good - the window's version, the installation's full path (which normally includes your
  Windows user name), SHA-256 digests of the interface catalogs, the language modules and
  `settings.json` (a digest of it, not its contents), the values of `ANTIGRAVITY_AUTO_RESUME_LANG`,
  `LC_ALL`, `LC_MESSAGES` and `LANG`, and your Windows display languages. Nothing in it is about
  your conversations, and it holds no Custom message text. The window uses it only while that key
  still matches and writes a new one otherwise; deleting it only makes the next opening a little
  slower. `Uninstall.cmd` with `-Purge` removes it with the rest of `config/`;
- `config/window-start.jit` - the Dashboard's start profile: the list of the window's own
  methods that .NET's multicore JIT wrote down as the window started, so that the next start can compile
  them ahead on other cores. Method names only: nothing of yours, no conversation, path or text. A
  profile that cannot be read is no profile, and deleting it only makes the next opening a little
  slower. `Uninstall.cmd` with `-Purge` removes it with the rest of `config/`;
- `config/desktop-compat.json` — the Desktop compatibility data you last asked for, kept only if it
  passed validation. Its one writer is this installation's validator (`controlcli compat-import`): a
  refresh downloads to a temporary file, hands it to the validator and deletes it. It holds the data
  file as published — its format word, sequence number, published date, default status and the
  versions it covers — with nothing about you, this machine or your conversations. It is checked
  again every time it is read, and one that fails is ignored, never deleted. The standard edition
  writes no `config/compatibility.json` report file. `config/desktop-compat.json` goes with the rest
  of `config/` under `Uninstall.cmd -Purge`, and the command line's `uninstall` deletes it unless
  you pass `--keep-state`;
- `config/failure-seen.json` — one time: when a person last saw a failed recovery,
  by opening the notification-area popup or bringing the Dashboard to the front. The watcher writes
  its start there when there is none (and checks at every tick), and the popup and the window move it
  forward. It says nothing
  about which recovery failed or about you, and only decides whether the icon and the taskbar button
  are red. Deleting it only means a failure is not shown red until the watcher starts again. It goes
  with the rest of `config/` under `Uninstall.cmd -Purge`, and the command line's `uninstall` deletes
  it unless you pass `--keep-state`;
- `config/power-action.json`, only once the power action after usage-limit
  recoveries has been turned on in the Dashboard: what was chosen, in closed words; when it was turned
  on; the ids of the recoveries it waits for (this product's own interruption ids, never a
  conversation's); a random number naming the current batch, which the countdown notice's button
  carries; what it last showed; and how the last batch ended, with the time. No title, path or
  text. Deleting it turns the power action off. It goes with the rest of `config/` under
  `Uninstall.cmd -Purge`, and the command line's `uninstall` deletes it unless you pass
  `--keep-state`;
- `config/once-words.json`, only while a waiting task has words for this time
  you added in the Dashboard: for each such task, this product's own interruption id (never a
  conversation's), the words exactly as you wrote them, and when you wrote them. The words are sent
  once, after that task's next continuation, into that conversation, as a Custom message is. Each
  task's entry is deleted as the continuation carrying the words is handed to Antigravity, when you
  remove the words, and - at the watcher's next look - when the task ends without a send; the file
  itself is deleted when it holds nothing. The settings file never holds them, and the diagnostics
  bundle records only how many there are. It goes with the rest of `config/` under
  `Uninstall.cmd -Purge`, and the command line's `uninstall` deletes it unless you pass `--keep-state`;
- `config/reopen-after-update-<process id>.txt`, only for the moment an update (the setup program,
  or `-Silent`) asks an open Dashboard to close: the page the Dashboard was on, its place and size on screen,
  its theme and design and which control had the focus - no conversation, path or text. The installer reads it
  once to open the new version where it was, and deletes it;
- `config/update-unsaved-<process id>.txt`, only for the moment an update asks a Dashboard with unsaved Settings changes to close: the one word `unsaved`; the installer reads it and deletes it;
- `config/edition-left.txt`, only when an uninstall keeps your state (as `Uninstall.cmd` does
  unless you pass `-Purge`, and `uninstall --keep-state` does): one word, the edition that uninstall took
  away. The installer reads it when it installs the advanced edition over state left behind, to tell the same
  edition coming back from a change of edition, and the next install deletes it. No path, id or text. It goes
  with the rest of `config/` under `Uninstall.cmd -Purge`, and the command line's `uninstall` deletes it unless
  you pass `--keep-state`;
- `config/selfcheck.json` — the watcher's judgement of its own looks, written beside its heartbeat when
  it changes: when that watcher started (`started_at`); one closed word (`blocked`) when recovery cannot
  work here - the Desktop relay is on while the adapter is missing or local history cannot be read, the
  relay refuses every request in a way no waiting cures, or the quota reading from `agy` is in a shape
  this version does not know; the newest error code Antigravity wrote in the last day that this version
  does not know, in letters, digits and underscores, with how many turns failed with it
  (`unknown_error`); and the version of this product that was updated from, where the relay has not been
  seen on since (`updated_from`). A fourth field, `layout_untested`, is always empty. Closed words, a
  code, counts, versions and a timestamp only: no id, path or text. A reader shows it only while the
  watcher that wrote it still runs. It goes with the rest of `config/` under `Uninstall.cmd -Purge`,
  and the command line's `uninstall` deletes it unless you pass `--keep-state`;
- `config/relay-seen.json` — which version of this product last saw Antigravity's send relay on, the
  version this one was updated from while no look since has seen the relay on, and one yes or no for
  whether that was said. Version words and a yes or no only: no id, path or text. It lets the watcher say,
  after an update, that Antigravity has to be restarted for its relay to start again. It goes with the
  rest of `config/` under `Uninstall.cmd -Purge`, and the command line's `uninstall` deletes it unless
  you pass `--keep-state`;
- `config/settings.unreadable-<time>.json`, only when **Restore defaults** meets a settings file it
  cannot read: that file, renamed beside it before the defaults are written, with the UTC time in its name. It holds
  whatever the settings file held - a Custom message included - and nothing else reads it. At most five
  are kept: a new copy deletes the oldest beyond that. They go with the rest of `config/` under
  `Uninstall.cmd -Purge`, and the command line's `uninstall` deletes them unless you pass `--keep-state`;
- `relay/` — what the watcher and the plugin's relay pass between them. `requests\` holds a request
  while it waits for the relay - its own id, the conversation's UUID, the continuation message (your
  Custom message, when that is what is sent), which relay and which Antigravity data folder it is for,
  and when it was made and expires - for at most about 30 seconds, until the relay takes it or the
  watcher withdraws it. `claims\` holds an empty file named by a request's id, for an hour, so a
  request is never sent twice; `results\` the outcome of each, as a word with the request's id and a
  time, for at most a day; `relay.jsonl` a line per request with the same three; `heartbeat.json` the
  relay's process id, when it started and last beat, and its version; and `stop.json` the word *stop*
  and the time the Stop hook last ran. No reply, title, path or token is written there;
- `logs/` — `auto-resume.log`, what the watcher did, by reason code and conversation UUID;
  `errors.log`, the Python traceback when something goes wrong; and `launcher.log`, a line
  per launch (and why, if one failed).

Engine events are written from a fixed message table. The main log also records the state
directory's path, which normally includes your Windows user name, and the version of the engine it
found, beside what the compatibility data says about it, as codes. Prompt text, assistant output,
tool output and Antigravity's error text are not deliberately written to any log. When something
fails, `errors.log` receives the full Python traceback, and `launcher.log` and `errors.log` receive
the exception's message; this tool does not control what text an exception carries.

The Dashboard's Diagnostics can search `auto-resume.log` and its rotated copies:
the bridge reads them on this PC when you open **Search the log...** and hands the window the lines
that match, and nothing else reads or sends them. `errors.log` is not read there. **Show me what
happens**, beside it, plays a recovery with made-up words: nothing about it is read from or written
to the recovery state, and its one card, drawn by the watcher's icon when a named Windows event of
its own asks for it, is never a Windows notification, so none of it stays in the notification center.

Beside those it keeps the program itself (`app\` and `runtime\`), the window, the
icon notifications use, the sign-in launcher, and `runtime.json`, which records where the
program is installed.

Outside that directory the watcher keeps one empty lock file for the Antigravity data folder it
watches, in `%LOCALAPPDATA%\antigravity-auto-resume\homes\`, named by a hash of the folder's path
(and one by the folder's identity), so that two installations never watch the same folder at once.
They hold nothing. `Uninstall.cmd -Purge` removes them, except one another installation is still
using; an uninstall that keeps your settings leaves them.

One more file appears while an installation replaces one that is already there:
`.antigravity-auto-resume-install-journal.json`, at the installation root. A first install writes
none, because it has nothing to move aside. The installer writes it before it moves anything,
and it holds the time it was written, the installation directory, and one entry per program
folder being replaced - `app\` or `runtime\`, the path it lives at, and the `*.old-*` name it
was moved aside as. Nothing in it is about your conversations: it is a handful of directory
names, times and a format number. Those paths sit inside the installation directory, which
normally includes your Windows user name. It is deleted as soon as both folders are in place,
so a run that finished leaves none behind. Finding one means an installation did not finish -
it lost power part way, or it failed and put the old copy back - and the next run reads it to
restore anything still moved aside instead of sweeping it up. Uninstalling removes it with
the rest.

One more file exists only if you ask for it, and only where you put it. **Export
diagnostics...** in the window, or `auto_resume.py diagnostics` on the command line (`--out`
names the file; without it, a new one in the current directory), writes one JSON file: your
settings (a Custom message included), one entry per recovery with its state,
reason and the checks it is waiting on, up to 2,000 journal entries, the last 300 lines
of each log and this PC's own compatibility report - counts, states, times and
versions, with its SHA-256. Conversation and interruption ids are replaced by aliases that mean nothing
outside that one file; paths, your Windows user name and e-mail-shaped text are removed.
`errors.log` can carry exception text this tool did not write, which is redacted the same way
rather than filtered - so read the file before you send it to anyone. Nothing is sent by this
tool, and a file that already exists is never overwritten.

Two traces of your conversations live outside that directory, and neither is written by
this tool directly.
Windows keeps the notifications it showed in its notification history for a while, or until
you clear them - including the silent copy raised for each notification card.
And each resumed conversation contains the continuation message (your Custom message, when that
is what was sent), with its `[antigravity-auto-resume:…]` marker, in Antigravity's own history,
like any message.

Outside that directory it also registers ordinary per-user Windows plumbing, none of it
needing administrator rights and none of it containing anything about your conversations: a
Start Menu shortcut carrying the tool's notification identity, which Windows requires before
it will draw a toast at all; a shortcut on your Desktop, only if you asked for one; the registry entry that gives that identity its name and icon;
the sign-in autostart value (unless you skip it); the handler for the notification
button's `antigravity-auto-resume:` link; and the entry in Add or remove programs (one per-user key under
Windows' Uninstall key that names the version, the folder and the command that removes it, with a copy of the
installer's own uninstall, `uninstall\install.ps1`, kept in the installation for it to name). In
Antigravity's plugins folder it keeps its plugin folder,
`%USERPROFILE%\.gemini\config\plugins\antigravity-auto-resume\`, which holds the plugin's manifest,
its relay and its Stop hook with this installation's paths filled in, and nothing of yours;
Antigravity keeps its own record of whether the plugin is on. Uninstalling removes those Windows
entries and the Desktop shortcut, the Add or remove programs entry among them, each only while it
belongs to this installation, and removes the plugin folder, and the empty folder Antigravity keeps
for the relay's data, only while they are this installation's.

While the uninstall that Settings > Apps starts runs, a copy of the Dashboard program is in a new
folder of its own in your temporary folder, so that the installation can be deleted
while the window shows it. It holds the program and nothing of yours, and the folder is removed once the copy has
ended.

Uninstalling keeps the state directory by default so a reinstall does not lose pending
recoveries; `Uninstall.cmd -Purge` removes it. You can delete it yourself at any time.

## Notifications

Windows notifications are raised locally through the operating system's own notification
API. They show up to two labels — drawn from the conversation's title as Antigravity stores it,
the project name and the folder name — each on one line and at most 72 characters, plus the
conversation UUID. A quota notice also shows the local reset time. They carry no error
text or account data, and this tool does not route them through any service. If Antigravity
derived the title from your first message, the label reflects it, as Antigravity's own list does.

A transient interruption's notification also names the kind of interruption, and
both interruption notifications carry an **Open Dashboard** button. It opens the Dashboard's
Pending page through the same `antigravity-auto-resume:` handler as the cancel button, and does
nothing else.

The popup that opens from the notification-area icon shows up to three
waiting tasks: each one's conversation name, from the same read-only source the Dashboard and
the notifications use (the summaries database's `title`) and on one line of at most 120
characters, with the kind of interruption and when it is next checked. The watcher draws it on
your machine and it sends nothing anywhere. It adds nothing to the logs but a line naming a popup
action that failed, with its refusal code or exception class.

A notification can appear as the product's own card beside the notification area
instead of as a Windows toast. It is on by default and switched off under Settings > General >
Windows. What the card shows is what the toast shows - the same lines, drawn from the same
sources, and the same buttons - plus the product's name, a status light and, for a detected
interruption, the kind of interruption as a word from the product's own translations. The watcher
draws it on your machine, as it draws the popup; nothing new leaves the machine for it, and no
service is involved, as none is for the toast. Once the card has been on screen, the same toast is
raised silently - no banner, no sound - so Windows' notification history holds what it held before;
if a card cannot be drawn, the toast is raised instead. A card's button does what the toast's
does, in the watcher itself rather than through the `antigravity-auto-resume:` handler: cancel one
recovery, open one page of the Dashboard or stop the power action for one batch. Each press leaves
one line in the log: the conversation's UUID when it cancelled one, or a refusal code or an
exception class when nothing happened, as the toast's buttons do.

Only if you turn it on, a notification also tells you when a conversation needs you:
a failure it never resumes, or a turn that has recorded nothing new for the time you chose. It shows
what the other notifications show - the labels and the conversation UUID - with the kind as a word
from the product's own translations and one next step from them, never error text; its one button
opens the Dashboard's Settings page. With **Play a sound for these** on it is always Windows' own
toast, whose own audio element names Windows' reminder sound; otherwise it makes no sound. It is
kept as a row of ids, its kind and times, so that it is told once.

To decide whether a card may be drawn at all, the watcher asks Windows content-free questions each
time: whether Windows is accepting notifications right now (not locked, not a full-screen app or a
presentation, not quiet time), whether Do not disturb or Focus is on, whether notifications for
this product are switched on in Windows' Settings, whether a screen reader is running, whether the
session is remote, and whether the desktop taking input is still yours. For how the card and the
notification-area icon move, it asks whether battery saver is on and how long Windows keeps a
notification on screen, and it notices when the session is locked or disconnected - which the
settings window's taskbar button asks Windows outright for this session, so that it stops behind the
lock screen as the icon does - and whether the icon is in the overflow area, which it reads from the
settings Windows itself keeps for the notification-area icons (`NotifyIconSettings`). To find its own
icon there it looks through every program's entry: it reads each entry's icon number and whether it
has a GUID, and the program path only of an entry that could be its own, and keeps none of it. The icon
also reads whether the overflow flyout's own window is shown - a window's class and whether it is shown,
nothing of what is in it, and nothing kept - because the icon moves while the flyout is open and stands
still only while it is closed. It reads these and changes none of them; any answer it cannot get means Windows' own toast.

## Languages

The interface - the Dashboard, the popup and menu and notifications - and the continuation message
are available in twenty-two languages. The translations ship inside the release, one JSON file per
language, and are read from disk: no language data is fetched and no translation service is used.
The default, *System*, follows the first language Windows lists on this machine; a language you
choose is stored in `config/settings.json` with your other settings.

## The advanced edition

The advanced edition is not part of any release yet; it is planned for v0.1.2 ([roadmap](ROADMAP.md)). This section is
what it adds to everything above. Each of its capabilities is off until a person turns it on, in the Dashboard's **Advanced
features** page; with none on it reads, runs and sends nothing more than the standard edition. Its package imports no
networking module but in its courier's own folder, which a test checks as it checks the standard
edition's code (`tests/test_privacy_claims.py`).

- **What the courier sends.** With *Send notices to your phone or inbox* on, a notice you picked goes as a short message
  to the services you set up on its card and nowhere else: an ntfy topic, a webhook, a Telegram bot (api.telegram.org) or
  an SMTP server. It says what happened, the task's place in Pending (`task 3`), the failure's category word, the time and
  the edition - never a conversation's title or words, a project, a path, an id, an error's text or an account. Each
  service sees this PC's address and the courier's name. The addresses, tokens and passwords you type are kept in Windows
  Credential Manager, never in a file, a log or the diagnostics. While recovery is paused nothing is sent.
- **What goes into the folder you sync.** With *See your other PCs* on, this PC writes one file every 5 minutes into the
  folder you chose, named with the name you gave this PC. It holds that name, the edition, when it was written, the
  version, whether the watcher runs, whether recovery is on, paused or only observing, the engine's compatibility word,
  how many recoveries wait and at which state, the next check, and usage as last read: no conversation's id or title, no
  path, no user name, no account. This program sends it nowhere; whatever your sync tool does with the folder, it does
  with this file, and on a network share anyone who can read the share can read it. The name and the folder are kept in
  this edition's state and in no log. It reads the other `.json` files there, at most 16 of at most 16 KiB each; one that
  is not exactly this shape is counted and otherwise ignored. A folder inside Antigravity's data or this product's, a
  link and a device path are refused. Turned off, nothing more is written or read, and this PC's file stays in the
  folder until you delete it.
- **What the status server shows.** With *Read this PC's status from a browser or a script* on, a program on this PC
  that holds the token can read what the status file holds, and the waiting recoveries as `task 1`, `task 2` and so
  on: never a conversation's title or words, a project, a path, an id or an account. The token is kept in Windows
  Credential Manager; the address the card copies carries it, so that address is as private as the token. No request
  is logged. With *Open the status server to your local network* on too, the same is open to whoever on your network
  holds the token, over a connection that is not encrypted, so anyone watching that network can read the token and the
  status.
- **What Telegram sees of its commands.** With *Control recovery from Telegram* on, the courier reads your bot's messages
  through api.telegram.org and answers the one chat you paired: how many recoveries wait, their state words, `task N` and
  the time of the next check, never a conversation's title or words, a project, a path, an id or an account. Telegram
  sees the bot's token, this PC's address, every command and every answer. A message from any other chat is read only to
  be ignored, and nothing of it is kept but a count.
- **What it sends to GitHub.** Besides the weekly update check below, only the compatibility report, only while
  *Compatibility report* is on, and only after you type `send` in the Dashboard for exactly the file and the writes it
  showed you. It goes through gh, the GitHub CLI you installed, signed in as you: it forks the project, adds the
  report on a branch and opens a public pull request, so the report, your GitHub login and the fork are public. The
  report is the one the **Diagnostics** page writes. Before that, checking what sending would write asks GitHub
  questions through gh and writes nothing. gh reads your GitHub sign-in itself; this product never sees it. While
  recovery is paused nothing is checked or sent.
- **Messages of your own.** *Queue messages for later* and *Send your own message when a limit resets* keep the words you
  write on this PC until they are sent - a series until its last one - or cancelled, and then delete them. A message goes
  through Antigravity into the one conversation you chose, exactly as you wrote it, and from there it is a turn of yours
  like any other.
- **Conversations of `agy`.** With *Recover agy CLI conversations* on, the watcher also reads the conversation store
  Antigravity's command line keeps beside the desktop app's, in the same way and as far: ids, times, states, the folder a
  conversation works in and the one error record that stopped it, never an auth file. It sees which program has a
  conversation open, to leave one that is open alone. The continuation is the standard one, given to `agy` on this PC;
  from there it is a turn under your own account like any other.
- **Token counts.** With *Usage and token analytics* on, the watcher reads what is added to the history files of your
  conversations, at most every ten minutes. Those lines hold the text of the conversation; only numbers are kept: how
  many tokens its model calls used and how many of your turns began, by day, under the conversation's id and a digest of
  its project, and how far each file was read, under a digest of its path. The names the card shows are looked up while
  you have it open and are not kept. *Save as CSV...* writes the days, the projects' names and the numbers to the file
  you pick, and nowhere else. What is older than 90 days is deleted. Nothing of it leaves this PC.
- **How often usage is read.** The standard edition reads it when a recovery is due or when you ask. The usage meter reads
  it every 5 to 60 minutes, the early look at a limit and the switch to another model every five minutes while a
  conversation waits for a reset, and a message waiting for a reset about every 15 minutes: the same hidden `agy usage --json`, one reading shared by all of
  them, under your own account. Nothing is ever sent to start a usage window or keep one open.
- **Which models there are.** With *Continue with another model when a limit is reached* on and a model picked, the watcher
  asks `agy models`, hidden, before it goes on with that model, and the card asks it when you open it: the list Antigravity
  offers your account. It starts no turn and costs no quota. Kept are the models you picked and, for a conversation that
  went on with one, its id, the two models, when, and which model answered, for at most 90 days.
- **What else it reads.** The failure reason Antigravity records when it is at capacity, for the short retries: two fixed
  words, never the error's text. Whether Windows allows wake timers, for *Wake this PC for a reset*: read, never changed.
  For *Sleep or shut down after tasks you pick*, which of your conversations has a turn running and how the turns you
  picked ended, from the records on this PC. And the values an administrator may set for this edition: read, never written.
- **What it starts.** *Recover agy CLI conversations* starts one hidden `agy` for the one turn, in that conversation's own
  folder, with a settings file of this product's that switches AI credits off for that run. *Start with Antigravity* starts this installation's own watcher, and nothing else. *Run on another
  Python version*, only when you press its button, reads python.org's public list of releases and downloads one package
  from `www.python.org`, which sends nothing of yours.
- **What it stores.** `config/advanced/advanced.sqlite`, made only when something is first turned on or changed: each
  capability's state, since when, from which surface and why; the choices you made; what each has spent, with the ids of
  the conversation and the recovery it was spent on; your waiting messages, as above; what the usage windows were last
  seen to do and, with the token analytics on, its readings of 90 days and the counts above; and a journal and daily
  counts of fixed codes. Beside it, `power-tasks.json` holds the ids of the tasks you picked while a power action waits
  for them, and `fleet-seen.json` what the other PCs' files last said. No reply, error text, title, path or secret.
  `Uninstall.cmd -Purge` removes it all with the rest of `config\`.
- **Saved accounts.** Account switching is still outside the offered edition. This product
  reads, copies and keeps no Antigravity sign-in, and setup and uninstall leave an unrelated
  accounts folder alone.
- **Weekly update check.** If you turn it on, the watcher runs the installation's own
  Check for updates at most once a week, while no recovery waits or runs. GitHub sees the
  same requests as a check you start, including the Antigravity Desktop compatibility data.
  A newer version is offered for you to install from the Dashboard.

The capabilities not offered yet are listed in [EDITIONS.md](EDITIONS.md); what one adds is said here before it is.

## Third parties

**GitHub**, for the release download when you download the setup program or the ZIP; for *Check
for updates*, which also reads this repository's list of releases from api.github.com, and the
download of a version you then choose to install; for *Install another version...*, which reads that
whole list there and downloads the version you confirm; and for the compatibility data from
raw.githubusercontent.com when you ask for it or the optional weekly update check runs; and, in the
advanced edition, for the compatibility report you send, through gh under your own GitHub account
(*What it sends to GitHub*, above). It is subject to GitHub's own privacy practices, as
any download would be.

**Google**, only through the Antigravity desktop app already signed in on your machine: the resumed
turn, with the one continuation message this product handed it. This tool has no connection to
Google of its own; that traffic is Antigravity's, under your own account. If the conversation uses a
model from another provider in Antigravity, the conversation goes where Antigravity sends that
provider's turns, as all your Antigravity conversations do. The quota reading is the same: `agy
usage --json` is Antigravity's own command line asking Google for your account's quota, as the app
does; this product sends nothing to Google itself.

**The services you choose for notices**, in the advanced edition, once you turn *Send notices to your
phone or inbox* on: the ntfy topic, the webhook, the Telegram bot or the mail server you set up, each
sent only the short message described under *What the courier sends*, above. **Telegram**, once you
turn *Control recovery from Telegram* on as well: the commands your paired chat sends and their answers.

Beyond these, and a host that a GitHub redirect might send a download request to (see
[Installing it](#installing-it)), this tool sends nothing to any other party; Windows may
make certificate checks of its own during the download. What runs is
the Python standard library, the interpreter that ships in the release archive, two small
Windows programs built from this repository — the settings window and the MCP launcher —
Windows PowerShell, the .NET C# compiler Windows PowerShell uses to build the shortcut
helper when it creates the Start Menu shortcut, `cmd.exe` (with `chcp.com`, which sets the
console to UTF-8) for `Install.cmd` and `Uninstall.cmd`, Antigravity's own `agy` for the quota
reading when it is installed, and, inside Antigravity, the plugin's relay and Stop hook on that same
interpreter.

## Questions

Open an issue, or see [SECURITY.md](SECURITY.md) for the security reporting process.
