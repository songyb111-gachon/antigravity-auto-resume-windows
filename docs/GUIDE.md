# Antigravity Auto Resume — the full guide

Everything about Antigravity Auto Resume in one place. The [README](../README.md) is the short version.

**Automatically resume the exact same Google Antigravity conversation on Windows after its quota resets.**

<sub>The app speaks twenty-two languages: English · 한국어 · 日本語 · 简体中文 · 繁體中文 · Español · Deutsch · Français · Português (Brasil) · Русский · Italiano · Türkçe · Polski · Українська · Tiếng Việt · Bahasa Indonesia · العربية · עברית · فارسی · Čeština · Magyar · ไทย</sub>

Antigravity stops mid-task because your quota is used up, and the quota refreshes at 6:34 AM. You
are asleep at 6:34 AM, and in the morning the task is exactly where it stopped.

Antigravity Auto Resume waits until the reset time Antigravity wrote into that stop (the 5-hour or
the weekly limit), checks that continuing is genuinely safe, and then continues **that exact
conversation** once — so you come back to finished work instead of a stopped task.

It is a small local watcher for the Google Antigravity 2.0 desktop app on Windows. It reads
Antigravity's own local data read-only, recognises the app's own "quota reached" record, and sends
one continuation message through this product's own Antigravity plugin, whose send relay
Antigravity starts and stops. The watcher has no network code of its own, and nothing is sent to
this project. The resumed turn runs in your desktop app under your own Antigravity settings and goes
to Google like any turn you start, and the install and update downloads come from GitHub.

**It deliberately does not retry everything.** A failure it cannot name is left alone.

|  |  |
| --- | --- |
| **Recovers** | An Antigravity conversation stopped by its quota (the 5-hour or the weekly limit), after the reset time written in that stop has passed; and one stopped by a short rate limit, a server error or a timeout, once Antigravity has stopped retrying it and a live quota reading shows quota left. Antigravity keeps two separate quota pools - Gemini models, and Claude and GPT models - and a conversation is continued only when the pool that stopped it has reset, never because the other one is free, and never on another model |
| **Never touches** | AI credits and spending caps · account verification and Terms of Service actions · an expired sign-in · a turn cut off by closing the app · a turn you stopped · a "0% left" display that is not a stop · a conversation that is not fully idle · anything unclassified |
| **Identity** | the exact conversation UUID only — never "the latest", never a title or a folder name |
| **Configure it** | a Windows window from the Start Menu — a Dashboard whose settings are one of its six pages — a settings panel and twenty tools inside Antigravity, or the command line |
| **Languages** | English · 한국어 · 日本語 · 简体中文 · 繁體中文 · Español · Deutsch · Français · Português (Brasil) · Русский · Italiano · Türkçe · Polski · Українська · Tiếng Việt · Bahasa Indonesia · العربية · עברית · فارسی · Čeština · Magyar · ไทย — in the Dashboard, the notification-area popup, Windows notifications, the settings panel inside Antigravity and the continuation message sent into the conversation. It follows Windows unless you choose one; see [Languages](#languages) |
| **Tells you** | Notifications when a task is interrupted, when recovery starts, how it went, and when it gives up - as a card of the product's own beside the notification area, with Windows' own notification wherever a card must not show. While the watcher runs it also shows a notification-area icon, whose tooltip says whether recovery is paused, how many recoveries are waiting, how many are running in Antigravity, and how long until the next check |
| **Privacy** | no telemetry, no analytics, no automatic update check, never reads your credentials or any token. *Check for updates* in the window asks GitHub which release is newest - and reads its list of releases on api.github.com for a newer pre-release, which it installs only if you say yes - and only when you press it; *Install another version...* reads that whole list there, page by page, when you open it and again when you confirm a version, and downloads only the version you confirmed. The watcher has no network code; the resumed turn and what the plugin's tools return into a conversation go to Google through Antigravity, as Antigravity's traffic always does; and setup downloads the release from GitHub |

> **One honest limitation, up front.** The Antigravity desktop app has to be running, with this
> product's plugin switched on, for a recovery to be delivered. If it is closed, the recovery waits
> and goes once the app runs again. [Why](#please-read-this-limitation-first).

**Not the only tool in this space, and not the right one for everybody.** If you want the widest
possible recovery, another agent, or a platform other than Windows, one of the others may suit you
better — [`docs/COMPARISON.md`](COMPARISON.md) is a map of the others, saying what each does better
than this one.

## Install

**Windows 10/11. No Python needed. No administrator rights.**

### With the setup program (recommended)

Download `AntigravityAutoResume-Setup-vX.Y.Z.exe` from the
[latest release](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/releases/latest) (every release
carries one) and double-click it. That is the whole install: there is nothing to
unzip.

<img src="images/install-motion.png" alt="The setup window installing Antigravity Auto Resume, drawn by the window's own code: the Welcome page, Next, the choices before it installs, Install, the steps of the installation one after another as the bar fills, and the finished page with the watcher running and Open the Dashboard ticked" width="450">

The setup program is the release archive of [From the release archive](#from-the-release-archive)
in one file. It carries that archive byte for byte, with the archive's SHA-256 beside it. When you
start it, it checks the archive against that digest and stops if they differ, unpacks it into a new
folder of its own in your temporary folder, runs the archive's own `Install.cmd` there - the same
installer - and then removes that folder. It does this in a window of its own, in the
Dashboard's look - the theme your installation is set to, where there is one - and in your Windows language (you
can pick another): it says what it installs, which
edition and version, and where; asks only what the installer has a choice about - whether to run at
Windows sign-in on a first installation, and whether to change the edition when the other one is
installed - shows how far the installer is and which step it is on, and ends by saying whether it
finished, with the installer's exit code and its log, and offers to open the Dashboard. Run where its own
version is installed already, it first offers Repair, which installs it again in place and keeps your settings,
everything waiting and the sign-in choice, or Remove, the uninstall with its question about the settings and the
recovery history; a newer version updates as before, and `-Silent` asks neither. No console window
opens. When it updates an installation whose Dashboard is open, it asks that Dashboard to close and opens it again
on the new version where it was, as it starts the watcher again. A Dashboard with unsaved Settings changes keeps them
and stays open, on the previous version until you open it again, and the installer says so only of such a window. With
`-Silent` it does the same. It downloads nothing, needs no administrator rights and brings no Python of its
own: the installation runs on the Python inside the archive. It loads DLLs from Windows' System32
folder only, so a DLL lying beside it in Downloads is never loaded, and it stops if a `.config` file
is beside it. Started from a command line, it passes switches such as `-SkipStartup` on to
`Install.cmd`, and refuses anything but switches and plain words.

The installation includes this product's Antigravity plugin: the setup program copies its folder into
Antigravity's plugins folder, `%USERPROFILE%\.gemini\config\plugins\antigravity-auto-resume\`, and writes nothing
else of Antigravity's. Antigravity turns a plugin there on by default and starts its *send relay*, the one piece that
can send a message into a conversation; the plugin also carries a skill, twenty MCP tools and a settings panel. See
[The Antigravity plugin](#the-antigravity-plugin).

`-Silent` installs without a question and without waiting for a key:
`AntigravityAutoResume-Setup-vX.Y.Z.exe -Silent`, which is how `winget` runs it. Nothing else changes: it prints what
it prints and ends with the exit code it ends with otherwise (0 done, 1 stopped, 14 when the other edition is
installed, in which case nothing is changed, since nobody can be asked). It is a Windows program rather than a
console one, so that no console window opens when it is double-clicked, and PowerShell does not wait for a Windows
program it only starts: there, in the folder it is in, run `cmd /c .\AntigravityAutoResume-Setup-vX.Y.Z.exe -Silent`,
which waits, shows its lines and leaves its exit code in `$LASTEXITCODE`. `winget`, a `.cmd` script and `cmd /c` wait for it as they are. The
same switch works on the archive's `Install.cmd` and `Uninstall.cmd`, and the setup program does not wait for Enter
when it stops.

The setup window can add a shortcut on your Desktop, which opens what the Start Menu entry opens: *Add a shortcut to
the desktop*, on the last page - Finish, once the installation is made, as an ordinary installer has it - off unless you
tick it. After a repair or an update, from the setup program or from the Dashboard, the box shows what is true now:
where this installation's shortcut is already there, it reads *Keep the shortcut on the desktop*, ticked, and unticking
it removes the shortcut when you press Finish. Where none is there, it reads *Add a shortcut to the desktop*, and
ticking it makes the shortcut when you press Finish. Left as it was, nothing changes. A failed installation, and an uninstall (which removes this
installation's shortcut as it always did), have no box. `-Silent` makes none: add `-DesktopShortcut` to make one, or
`-NoDesktopShortcut` to remove it (`AntigravityAutoResume-Setup-vX.Y.Z.exe -Silent -DesktopShortcut`); with neither, as
`winget` runs it, the Desktop is left as it is. Only a shortcut named `Antigravity Auto Resume.lnk` whose target is inside
this installation counts as ours: any other, even one you made with that name, is never changed or removed. One that
cannot be made stops nothing: the Finish page says so in one line, and the log says more, and the window stays open until
you press Finish again.

An installation also appears in Windows' Settings > Apps and in `winget list`, as *Antigravity Auto Resume*,
for your Windows user only. Its Uninstall button runs the
uninstaller the installer keeps in `%USERPROFILE%\.antigravity-auto-resume\uninstall\`, the same one as `Uninstall.cmd`, in
the same installer window: it asks whether to delete the settings and the recovery history too, and shows the
removal as it goes. `winget uninstall` runs the same uninstaller with `-Silent`, with no window.
An update rewrites the entry. An installation placed
elsewhere with `ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME` gets neither the kept uninstaller nor an entry.

It is not code-signed (see the end of [From the release archive](#from-the-release-archive)), so
SmartScreen may show *Windows protected your PC* when you start it. Choose **More info**, then
**Run anyway**. That warning says the file is unsigned and has no reputation with Microsoft yet; it
does not say whether this is the file this project published. The `.sha256` published beside it and
its attestation do. In PowerShell, in the folder you downloaded it to:

```powershell
(Get-FileHash .\AntigravityAutoResume-Setup-vX.Y.Z.exe -Algorithm SHA256).Hash
gh attestation verify .\AntigravityAutoResume-Setup-vX.Y.Z.exe `
    --repo songyb111-gachon/antigravity-auto-resume-windows `
    --signer-workflow songyb111-gachon/antigravity-auto-resume-windows/.github/workflows/release.yml `
    --source-ref refs/tags/vX.Y.Z
```

The first value must match the `.sha256` file. `scripts/release.json` pins archives, not setup
programs; the archive a setup program carries is the pinned one, and
[`docs/VERIFY.md`](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/VERIFY.md)
shows how to check that as well. The digest the program checks by itself catches a damaged
download, not a replaced one: whoever could change the archive inside could change the digest
beside it. Where Smart App Control is turned on, it may block the setup program outright, with no
**Run anyway**, as it may block the unsigned files the other route runs; this project does not ask
you to turn it off.

### From the release archive

If you would rather download the release archive yourself and run its installer:

1. Download `AntigravityAutoResume-vX.Y.Z-win-x64.zip` from the
   [latest release](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/releases/latest).
2. **Verify it before you extract it.** `Install.cmd` does not verify the archive it came in (no
   hash, no signature), so this step is the check. In PowerShell, in the folder you downloaded it to:

   ```powershell
   (Get-FileHash .\AntigravityAutoResume-vX.Y.Z-win-x64.zip -Algorithm SHA256).Hash
   ```

   The value must match the `.sha256` file published beside the archive, and the digest
   recorded for that version in
   [`scripts/release.json`](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/scripts/release.json)
   on the `main` branch (`Get-FileHash` prints capital letters; the case does not matter). The
   `.sha256` comes from the same place as the archive, so it shows the download is intact; the
   `release.json` entry is a commit in this repository, not a release asset, so it is a separate
   record: changing it takes a new commit on `main`. It is added after a
   release is published, so a brand-new version may not be listed yet; the attestation check
   below does not depend on it. With the GitHub CLI you can check which workflow run and commit
   built the archive:

   ```powershell
   gh attestation verify .\AntigravityAutoResume-vX.Y.Z-win-x64.zip `
       --repo songyb111-gachon/antigravity-auto-resume-windows `
       --signer-workflow songyb111-gachon/antigravity-auto-resume-windows/.github/workflows/release.yml `
       --source-ref refs/tags/vX.Y.Z
   ```

   If anything does not match, delete the file and do not run it.
   [`docs/VERIFY.md`](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/VERIFY.md)
   explains each check and what it does and does not prove. Releases are built and published by
   separate jobs, with GitHub Actions pinned to exact commits and executables that can be rebuilt
   byte for byte.
3. Extract it anywhere and double-click **`Install.cmd`**.

The archive carries its own Python runtime, so there is nothing to install first, and the
recommended settings are already on when it finishes. `Install.cmd` downloads nothing itself:
it copies the Antigravity plugin from the files in the archive into Antigravity's plugins folder,
so this route gets the plugin too.

Nothing this project builds is Authenticode-signed: not its executables, not the setup
program, not `Install.cmd` or `Uninstall.cmd`, and not its PowerShell or Python scripts. The bundled Python interpreter
keeps the Python Software Foundation's signature (`pythonw.exe`, `python.exe` and the Python
DLLs; its two Visual C++ runtime DLLs are signed by Microsoft), and the watcher, the plugin's send
relay and the plugin's MCP server run under that `pythonw.exe`. On the setup program's route SmartScreen asks about the setup program alone: what
it unpacks carries no downloaded-file mark, so the `Install.cmd` inside is not asked about again.
On either route, Smart App Control, where it is turned on, may block the unsigned settings window
`AntigravityAutoResumeSettings.exe` (the archive also still carries `antigravity-auto-resume-mcp.exe`
because published setup scripts require the file, though Antigravity does not run it). On this manual
route it may also block `Install.cmd` and `Uninstall.cmd`, and SmartScreen may warn of an
unknown publisher, because Explorer keeps the downloaded-file mark. Such a warning or block means the file is unsigned and has no
reputation with Microsoft yet (or is a script type downloaded from the internet); it does not
tell you whether the file is the one this project published. Step 2 does.

### Either way

Both routes end at the same installation, by default in `%USERPROFILE%\.antigravity-auto-resume`: one
watcher, one database, one settings file, one sign-in entry, one Antigravity plugin. Running either of them again is the
upgrade and the repair path, and keeps anything already waiting to resume. An upgrade asks the
running watcher to stop and waits up to a minute so the new version takes over; it never kills
it, and if the old one is still finishing it leaves it running and says so. It replaces the plugin's
folder in Antigravity's plugins folder with the new version's; while Antigravity runs the plugin's
relay or its tools' server from the installed files, setup stops before replacing them and asks you
to close Antigravity first. The setup window says so and has a **Try again** button, which runs the same
installation, update, repair or uninstall once more with your answers. `Uninstall.cmd` removes it; see
[Uninstall](#uninstall) for what it leaves behind.

It runs beside an installed Codex Auto Resume and never touches it: its own folder, registry entries,
Apps entry, Start Menu entry and notifications.

> There is one installation, and both routes converge on it. If you also run a source checkout,
> keep only one: separate state means two watchers, and two watchers could resume the same task
> twice. Setup detects that and refuses rather than creating the second one.

**Check for updates**, on the Dashboard's Diagnostics page, asks GitHub whether a newer release has
been published and offers to install it. The install runs in the setup program's window: once the
download is checked it shows the version it goes from and to and what is new in it, read from that download, and
installs only when you press **Update** (**Not now** installs nothing); then it shows how far it is and its log, and
"Updated to" with the first lines of what is new. Everything that ran before then runs again on the new version by
itself: the watcher - unless you had stopped it and it does not run at sign-in - with its notification-area icon,
and this Dashboard, which opens again in the new version. An update with `-Silent` starts the watcher again the same
way, and opens no window. It also looks for a newer *pre-release*: an
`-alpha` or `-beta` build published before its release is finished, and tested less than a release.
When there is one newer than both the version you have and the newest release, and no release to
offer first, it asks whether to install it - and **Not now** is the button Enter presses. Saying yes
installs that pre-release over the version you have, in the edition you have, after checking it
against the checksum published beside it, and keeps your settings, your pause, everything waiting
and the sign-in choice. Nothing else installs a pre-release: not the watcher, not the panel inside
Antigravity, not the plugin's tools, and
`scripts/bootstrap.ps1 -Update` still installs releases only. From
a command line, `-CheckOnly` prints the pre-release it found on a line of its own
(`prerelease: v<version>`), and `-Version <version>` installs it. Where GitHub's list cannot be read, the
answer says that pre-releases could not be checked, beside an answer about releases that does not depend on them;
where GitHub refused because the requests it allows a network (60 an hour, which a VPN or a shared connection uses up
for everyone on it) have run out, it says so and when the limit resets, and **Install another version...** says the
same. The command line prints `releases: rate-limited <reset>` or `releases: unread`.

Afterwards, change anything from **Start Menu → Antigravity Auto Resume**.

**Not in Settings > Apps, or not starting at sign-in?** Some packaged desktop apps, Claude desktop among them, give
every program they start a private view of the registry and of `%APPDATA%`, which Windows itself never reads. An
installation or an update run from inside one of them - the setup program or `Install.cmd` run by an agent there -
could leave the entry in Settings > Apps, the sign-in start, the notifications' name,
the link handler and the Start menu entry where Windows does not look. The setup programs, `Install.cmd`,
the update script's own repair steps and the Dashboard notice it and run again outside that app by themselves, and a
Dashboard that cannot get out refuses Repair, installing an update, **Install another version...** and a change to
**Run at Windows sign-in**, and says why. That answer rests on what the window was started from, so it can be wrong - a
tab of Windows Terminal, which is packaged too, can raise it; open the Dashboard from the Start menu and do it there. If it happened anyway, open the Dashboard from the Start menu - or, where the Start
menu has no entry, `AntigravityAutoResumeSettings.exe` in `%USERPROFILE%\.antigravity-auto-resume` from File Explorer - and choose
**Repair installation** on its Diagnostics page.

### The Antigravity plugin

The plugin is how a continuation reaches a conversation, and how you can inspect and configure the
product from inside Antigravity. The installer copies it into Antigravity's plugins folder,
Antigravity turns it on by default, and while the Antigravity desktop app runs it starts the
plugin's send relay and stops it again when the app closes. The relay sends exactly one message into
exactly one conversation when the watcher asks it to, and does nothing else: it keeps no schedule
and decides nothing. The token Antigravity hands the relay is used only to send that message, and is
never stored or logged; no private interface of the app is called. The plugin also carries:

- a passive `Stop` hook that only notes, in one small file, that a turn ended; it reads nothing of
  the conversation, and nothing in this version acts on the note;
- a local stdio MCP server (`mcp_config.json`, key `resume`) offering twenty tools over the
  same validated control layer the Dashboard uses, and a settings panel (an MCP App that opens in
  the side panel beside a conversation or as a full page from the left sidebar, without starting a
  model turn);
- a skill (`skills/antigravity-auto-resume/SKILL.md`) that tells Antigravity how to use those tools
  and, when they are not available, the command line.

You can switch the plugin off in Antigravity, under Customizations > Installed (Disable on its card),
like any plugin. Antigravity then stops the relay and the MCP server, and this product sends nothing
at all — every recovery keeps waiting under its own checks — and says so in the Dashboard. Switch it
on again and recoveries that are still due go on. Uninstalling this product removes the plugin's
folder. [docs/PLUGIN.md](PLUGIN.md) says exactly what is in the plugin and what it does.

### Installing another version

**Install another version...**, last in the Tools card of the Dashboard's Diagnostics page, installs a
version you choose, in the edition you choose, in place of the one you have: newer or older. Two
installations side by side are not possible - one watcher, one plugin, one
sign-in entry - so it always replaces the installation its window belongs to. It sends nothing into a
conversation, and nothing else offers it: not the watcher, not the panel inside Antigravity, not the
plugin's tools.

When you press it, it asks GitHub for this repository's whole list of releases, up to twenty pages of
thirty - it stops at the first page that is short, and the whole reading has
400 seconds - and asks nothing before that. It shows every version in each edition it was
published in, newest first. A version it cannot install
stays in the list, greyed, and says why: it is the version you have; no archive of that edition was
published under that number; there is no checksum to check it against; or your administrator's policy is set and that version does
not keep it ([below](#settings-an-administrator-manages)). If GitHub cannot be asked, its answer
cannot be read, or the list goes on past the twentieth page, it says so and lists nothing.
Nothing older than v0.1.0 is offered: its alpha and beta were published with *Check for updates* switched off,
so from either of them the Dashboard could not bring you back.

**Pre-releases too.** Pre-releases are offered as releases are, older and newer, in either edition: one
you pick by name and confirm is installed as a release would be, an older one with your state converted
first where it needs that. *Check for updates* still offers only the newest pre-release newer than both
the version you have and the newest release; this list is where you choose any other.

The page an update or **Install another version...** ends on stays until you close it, even when you minimize the
Dashboard under it. Only another update that is really running closes it.

Choosing a row and pressing **Install...** asks first, and **Not now** is the button Enter and Escape
press. The question says only what applies: that it is a pre-release, tested less than a release; that
it is older, so what came since is not in it, and a setting or a value it does not know reads as its
default there and is lost the next time it saves your settings; that your state is converted for it
first (below); and that the download is checked against its pinned digest or its
published checksum before anything runs.

Saying yes reads the list again - a version no longer offered as it was shown installs nothing - then
downloads that version's archive (and its `.sha256` where no digest is pinned for it), checks it and its
contents as every install does, and only then takes the install lock. A version that reads an older state gets the
state converted: it then asks the watcher to stop, waits up to a minute and never kills it, and converts the
state: a copy of the state as it is now is kept beside it, a continuation that may already have gone into its
conversation becomes final and is never sent again, a conversation that waited for you or whose continuation may
still be delivered is switched off, and Observe only, if it is on, becomes a pause. A watcher that does not stop
within the minute gets nothing installed and its state left as it was, but it was asked to stop and may
still do so afterwards, and nothing starts it again then: if the header says it is not running, press
**Start watcher**. A conversion that fails starts the watcher again and installs nothing. Then the version's own installer runs in the setup window, headed as an install of another version, with the download and the steps filling its bar, and ends with its exit code and its log; it keeps every record, your pause and the
sign-in choice. While all this runs, every action button on the page is greyed, **Start watcher**
included.

Where it installed and *Open the Dashboard* is ticked, the new Dashboard opens and this one closes, as after an update. Otherwise the window says whether the watcher now runs the version installed, and, where the state was
converted, how many continuations were made final and how many conversations were switched off. Close
the window and open it again so it runs the version installed. For an older version of the edition you
have, come back with *Check for updates* in that version, or with this version's setup program, from its release
page. If the installer fails after the state was converted, the state stays converted - it
sends less, never more - and the window says what stays; a copy of the state as it was is kept in the
state folder.

## What it looks like

When a task is interrupted, a card in the product's own design appears beside the notification
area, as **Antigravity Auto Resume**: which task stopped, why, and exactly which conversation it is.
Doing nothing resumes. **Don't resume** only ever cancels, and **Open Dashboard** only opens the
Dashboard's Pending page. Where a card must not be shown — the session is locked or remote, an
app is full screen, Do not disturb or Focus is on, a screen reader is running, or the card or the
notification-area icon is switched off — Windows' own notification appears instead, with the same
words and the same two buttons; once a card has been seen, a silent copy of it goes to Windows'
notification center, so the history is the same either way. Below is the card as the product
draws it, in the light and the dark theme, rendered off-screen from sample data;
[The notification](#the-notification) says what each line is.

<img src="images/notification-card.png" alt="The notification card in the light theme: Antigravity Auto Resume with a status light and a Usage limit chip, the task example-project, the line saying the usage limit was reached and the task will resume at 08:42, the conversation's exact identifier, and the buttons Don't resume and Open Dashboard" width="388">

The Start Menu opens the Dashboard, a standalone window that works with Antigravity closed: what the
watcher is doing, what is waiting and when it is next looked at, what finished and how, the
last week's numbers, the watcher's health, and the settings. The light in its header shows what
the watcher is doing. While it is running and recovery is on, the light is lit and blinks the
way the notification-area icon does: while the watcher watches, the dot slowly dims and comes back,
and once it is lit a small glow spreads from it and draws back in; it breathes the same way while the
watcher waits for a task's reset, turns a small arc while it checks a task that has come due, and blinks a little faster
while it recovers. Paused or stopped, it is plain grey; amber, blinking slowly for as long as it
lasts, means it needs you. The word beside it
always says which. **Theme**, under Settings > Appearance, draws the window, the popup and the
notification card light or dark; its default, *Use system setting*, follows the app mode Windows is
set to. **Theme in Antigravity**, beside it, is the settings panel's own: *Same as Theme* (the
default), *Antigravity's theme*, *Light* or *Dark* — when it follows Antigravity, it uses the light
or dark theme Antigravity reports to the panel. When the interface language or the theme changes - saved in the window, or Windows
switching between light and dark - the window closes and opens again by itself, on the same page
and in the same place, but never over changes you have not saved. **Reduce motion**, also under
Appearance, stops those animations, and Windows' own animation setting is always honoured; High
Contrast mode drops the shadows and tints, whatever the theme. It is a native window; there is no
local web server and nothing opens in a browser.

**Design**, under Appearance, draws the Dashboard, the popup, the notification card and the panel
inside Antigravity one of three ways; light or dark is still the Theme's. *Soft*, the default, is
raised, as described above. *Classic* is flat - white cards with a hairline
and a thin accent bar down their left edge, the current tab underlined - and its light breathes with
its glow. *Plain* is flat and grey, with smaller corners, and its light dims without a glow. Every
design moves alike - switches glide and the notification card rises in - and no design stops motion:
Reduce motion, above, does that. Both Design and Reduce motion are set in the Dashboard only: the
panel inside Antigravity draws in both and changes neither. The words, the layout and the sizes are the same in every design,
and the Pending and History lists stay plain rows in each. High Contrast replaces every design, and Reduce motion stops the
motion in each. Restoring the recommended settings puts the Design back to Soft. The popup in each design, in
the light theme:

| Soft | Classic | Plain |
| --- | --- | --- |
| <img src="images/tray-popup.png" alt="The popup in the Soft design: raised cards on a blue-grey canvas, a well for the counts, and the status light breathing with a soft glow" width="170"> | <img src="images/design-classic-popup.png" alt="The popup in the Classic design: flat white cards with a hairline and a thin accent bar down the card's left edge, and the status light breathing with its glow" width="170"> | <img src="images/design-plain-popup.png" alt="The popup in the Plain design: flat white cards in neutral greys with smaller corners, and the status light dimming and brightening with no glow" width="170"> |

The Dashboard's Overview and the notification card are pictured in each design too
(`docs/images/design-*.png`).

The window pictures on this page are captured from a scratch installation holding synthetic
records, in the light theme. They show what the windows look like; they do not show a real
recovery, and they are not evidence that one was observed in Antigravity.

<img src="images/dashboard-overview.png" alt="The Antigravity Auto Resume Dashboard overview: automatic recovery on, the watcher running, two recoveries waiting with the next check in a minute and a half, the last seven days' interruptions, continuations sent, recoveries and success rate, and the four most recently finished recoveries" width="680">

Each waiting recovery shows why it is waiting and when it is next checked, and **Why it is
waiting** lists the watcher's safety checks for the selected task as the watcher last recorded
them, with a sentence under them saying, in words, what the first check that did not
pass is waiting for: the Antigravity app, the plugin's send relay, the quota reset, and so on. The
**Timeline** of a recovery lists, after its journal, what delivery showed of each continuation: when
it was seen as a new turn in its conversation, that it was handed to the send relay and not seen yet, or
that its delivery is uncertain - watched for a day and never sent again. The
**Attempts** column shows what a task has used beside what it may have now - `3/4`, or `19/6` after
the limit was lowered, never cut down to the limit. The **Auto-resume** switch on each row turns automatic recovery off or on for that
task's conversation. The click carries the exact interruption and conversation the row was
drawn from, and a click that reaches a task which has since finished, disappeared or turned
out to belong to another conversation is refused and changes nothing; either way the switch sends
nothing. **Retry now** only asks the watcher to look again now — every check still applies, and
nothing is sent unless they all pass; a task waiting for its quota reset still waits for the reset time written in
its stop. If the watcher is not running Retry now says so. Retry now is not offered while recovery is paused or
switched off for that conversation - the pause and the row's switch already say why - nor on a task held for you or
postponed by you.
For a task waiting for its quota reset, Retry now and **Rescan** also ask for one quota reading (from
`agy usage --json`, which is taken at most once every 5 minutes); a reading that shows quota left lets the task go on
through every other check, and anything else changes nothing.
**Cancel** stops recovering that interruption and
everything that continues it: a record that was never sent is cancelled outright, one that may
already have been handed to the send relay is marked, and a finished one is
marked too, so no later failure of that task can start a new chain from it. A turn already
running in Antigravity is not stopped, and the confirmation says so. **Cancel all** does the same to
every waiting recovery, one exact record at a time; there is deliberately no way to retry them
all at once. **Rescan**, after Cancel
all, looks at every waiting recovery again by the watcher's own rules, once you confirm. One is retired - stopped as replaced by your own
work - only on proof: its exact stopped turn in the conversation's own record followed by a turn you started (a
continuation of this tool's never counts). One that is still its conversation's latest stop
is left waiting exactly as it was, under every check - the reset, a postponement, a hold, the
switches and the budgets - and the watcher is woken to look at whatever is due. Anything it cannot
decide stays as it is and is counted as unresolved, and a recovery that changed while it looked is
skipped. It sends nothing, writes nothing to Antigravity, gives no attempts back and brings nothing forward,
and it leaves cancelled, finished and in-flight recoveries and History as they are; the note beside the
buttons says how many were retired, rechecked, unresolved and changed meanwhile, and each one's
Timeline says which. Retry now checks one task, Rescan checks them all. **Turn off for this conversation** cancels its waiting recoveries and keeps
automatic recovery off for that conversation until you turn it back on — the Pending and History
pages then offer **Turn on for this conversation**. Each row also has a menu of its own,
on a right click, Shift+F10 or the menu key: **Postpone** holds that task back 30 minutes, an hour,
three hours or until 09:00 tomorrow, and only ever later - and, last under it, **Don't postpone** takes
a postponement you made away again, back to what the schedule says without it: an objection window's
time and a quota reset both stay, and Retry now never shortens a postponement;
**Let it continue** lets a task that waits
for you go on, after asking; and **How this conversation resumes** chooses one of the four ways
described under [Quiet hours and how a conversation resumes](#quiet-hours-and-how-a-conversation-resumes)
for that conversation alone. **Let this project resume** and **Hold this project for me** decide for
the project that task's conversation is filed under, as described under
[Observe only, and which conversations and projects resume](#observe-only-and-which-conversations-and-projects-resume).
Last, after a line, **Message for this conversation...** gives that conversation a
continuation message of its own, and **Add words for this time...** adds words of
yours to that task's next continuation alone, once - both as described under
[The continuation message](#the-continuation-message) - with **Change words for this time...** in its place
and **Remove words for this time** after it once the task has some.
None of them sends anything, each is refused if its row has since become another task, and the
notification-area popup offers the same menu on a right click on a task, with its last items
too, by the same rules. The two that are written there open the Dashboard on Pending with that task chosen
and the Dashboard's own dialog for it (the window that is open, if one is), and only if the task is still
waiting there; **Remove words for this time** takes them away at once, as in the Dashboard:

<img src="images/dashboard-pending.png" alt="The Pending page of the Dashboard: two conversations waiting, each with a state chip and an Auto-resume switch, the Why it is waiting checklist for the selected task, and Retry now, Cancel, Timeline, Turn off for this conversation and Cancel all buttons" width="680">

When a quota stop is waiting, **Why it is waiting** also says the day and time it resets, as written in the stop, and
which of Antigravity's two quota pools stopped it.

The Overview's **Waiting** card, **Why it is waiting** for a quota stop, the notification-area popup and the panel in
Antigravity also show your Antigravity quota as the watcher last read it, with how long ago: for each of the two pools,
each limit's length, how much of it is left and when it resets - "Antigravity usage, read 2m ago: Gemini: 5-hour 0%
left, resets 14:42 · weekly 38% left, resets 2027-01-18 13:00 · Claude and GPT: 5-hour 100% left · weekly 71% left". A
limit Antigravity says does not apply now is left out: while a pool's weekly limit is used up, its 5-hour one is not
counted. `get_status` returns the same reading with each limit's share used, not what is left. What is left is 100 minus
the whole share used, so 0% is said only once a limit is used up (99.6% used leaves 1%). On the Overview it is one line,
ending in "..." where the card is too narrow; the others say it whole. When the weekly limit of the pool that stopped a
task is used up, **Why it is waiting** also says the day and time it resets, and that a banked reset, if your account
has one, can be used in Antigravity - this product never knows whether it does and never uses one. A reset that has
already passed is not said that way: the reading is older than it. Nothing is read for this: the quota is read only when
a recovery needs it, or when you press Retry now or Rescan, and what is shown is the last reading, with the time it was
taken. Until there has been one, no line is shown.

**History** lists what has ended, and what is still waiting, newest first. A click on a column heading sorts by that
column and a second click reverses it; the row you had selected stays in view. The four lists above narrow it by
conversation, kind, outcome and date, and **Clear filters** shows everything again. **Custom...**, last in the date list,
opens a small window for a period of your own: the last hours or days, up to 999, or two dates with every day between
them, both included. Sorting and filters last while the window is open and are not a setting, and **Clear history**
clears every ended recovery, also the ones a filter hides.

<img src="images/settings-window.png" alt="The Continuation message section of the Dashboard's Settings page: the continuation language, the four message styles with Standard selected, and a Preview of the message sent for a usage limit" width="680">

While the watcher runs it also puts an icon in the notification area. It belongs to the watcher
process itself, so it appears when one starts and goes when it stops. Its mark alone says what the
watcher is doing - it wears no badge - so it is the same picture as the Dashboard's taskbar
button. Its tooltip says whether recovery is paused, how many recoveries
are waiting, how many are running in Antigravity and how long until the next check - or, until you have
seen it, that a recovery failed.

Every place that shows the version - a pill at the end of the Dashboard's page tabs (the number
alone, without its "v"; it is shown only where the tabs leave it room) and the Version row on its Diagnostics page,
which always has it - shows the version alone for the standard edition, and the icon's tooltip the product's
name alone.

The icon moves, in the mark it already has. While the watcher watches, the head - the bright dot at
the end of the ring - breathes, dimming and coming back every 4.4 seconds, and
after three breaths it sweeps along the ring and back, clockwise, at full
brightness: 3.52 seconds out, a moment at the far end, 3.52 seconds back and 1.54 at home. It never
breathes while it travels, and it never crosses the gap at the top of the ring. While a recovery is
in progress it sweeps out and back over and over, twice as quickly - once every 3.96 seconds -
without breathing. Paused, it is grey and still; when something needs you it turns amber and
breathes slowly in its place, every 5.6 seconds, for as long as it lasts; after a recovery fails it
turns red and sweeps out and back like a recovery, twice as quickly - once every 1.98 seconds -
blinking as it goes, every 1.2 seconds, and stays red until you have seen it: click the icon to open the popup, or bring the Dashboard to the
front. A recovery that starts afterwards clears it as well. Nothing moves under Reduce motion, Windows' animation setting, High Contrast or battery
saver, while the session is locked, or while Windows keeps the icon in the overflow flyout and the flyout is closed,
where nobody would see it; it moves while you have the flyout open. While the Dashboard is open, its taskbar button moves the same way and
stops for the same reasons.

<img src="images/status-light.png" alt="The status light breathing on a card: a dot that dims to about two thirds of its colour and comes back over 4.4 seconds, with a soft glow that grows out from under it as it brightens and is gone at the bottom of the breath" width="112">

While the watcher is watching, the light breathes: one cycle every 4.4 seconds, the dot dimming to
62% of its colour and back along a cosine, with a glow that rides that brightness and reaches 0.6 of
the dot's radius past its edge. It is the same light in the window, in the notification-area popup
and on the notification card. A recovery in progress breathes it every 2.8
seconds, attention every 5.6 and a failure every 1.2; waiting breathes as monitoring does and checking holds it lit and still; Reduce motion, Windows' animation setting and
High Contrast hold it still too.

<img src="images/icon-motion.png" alt="The notification-area icon's motion, drawn from the icon's own frames, on a light taskbar. From the left: watching, whose bright head breathes and then sweeps clockwise along the ring and back, at full brightness; recovering, sweeping out and back all the time; needing attention, amber, breathing slowly in its place; failed, red, sweeping out and back twice as quickly as recovering and blinking as it goes; paused, grey and still" width="360">

A single click on the icon opens a small popup beside it, and another click closes it: the
watcher's state, how many tasks are waiting and recovering, the next check, up to three waiting
tasks, each with its own **Auto-resume** switch bound to that task's exact interruption and conversation,
**Pause recovery** or **Resume recovery**, and **Open Dashboard**. A click anywhere else, or Esc,
closes it too. The popup runs inside the watcher process, on the icon's own thread, and goes
through the same control layer as every other surface; nothing in it can send a continuation.
A right click on the icon opens its menu, drawn in the popup's own design: a line that says how
the watcher is doing, **Open Dashboard**, **Open the popup** (the popup a click on the icon
opens, in the same place; it is missing where the icon has no popup to open), **Show what is waiting** while anything waits
or is being recovered, **Pause recovery** or **Resume recovery**, **Don't sleep after recoveries** (or hibernate, shut down)
while that power action is armed, and **Stop the watcher**. It opens at the pointer, light or dark
as the popup is, in the system's colours in High Contrast, and right to left in Arabic, Hebrew and Persian.
The arrow keys, Home and End move through it, Enter or an item's first letter chooses, and Esc, Alt,
a click anywhere else or switching to another window closes it; a screen reader reads it as a menu.
Where it cannot be drawn, Windows' own menu opens with the same items. A task's own menu in the popup is drawn
the same way, and its **Postpone** and **How this conversation resumes** open their choices beside them: the right
arrow, Enter, a click or resting the pointer opens them, and the left arrow or Esc closes them - the other way round in
Arabic, Hebrew and Persian. The popup and the menu take up a new
language or theme the next time they open, without restarting the watcher. The countdown only means the watcher looks again — nothing is sent because it
reaches zero. The icon is on by default and can be switched off on the Settings page.

<img src="images/tray-popup.png" alt="The notification-area popup: waiting, with the next check in a minute and a half and three waiting tasks, each with its kind of interruption, when it is next checked and its Auto-resume switch, and Pause recovery and Open Dashboard buttons" width="360">

Every window, the popup and the notifications follow the interface
language. The same popup in Korean, Japanese, Simplified Chinese and German:

<img src="images/tray-popup-ko.png" alt="The notification-area popup in Korean" width="190"> <img src="images/tray-popup-ja.png" alt="The notification-area popup in Japanese" width="190"> <img src="images/tray-popup-zh-CN.png" alt="The notification-area popup in Simplified Chinese" width="190"> <img src="images/tray-popup-de.png" alt="The notification-area popup in German" width="190">

## Please read this limitation first

This tool can only auto-resume a conversation while the Google Antigravity 2.0 desktop app **is running**,
with this product's plugin switched on.

The only way it sends is through the plugin's send relay, and Antigravity runs the relay only while the desktop app
runs and the plugin is on. There is **no supported way to send into a conversation with the app closed**: this
product never starts Antigravity, never runs `agy` to send or start a turn, and calls none of the app's private
interfaces (it runs only `agy usage --json`, hidden, to read the quota when a temporary stop waits for it). So while the app
is closed, or the plugin is switched off, a recovery whose reset has passed simply waits, and the Dashboard says which
of the two it waits for. Once the app runs with the plugin on, the recovery goes on by itself, under every check.

The conversation does not have to be open in the app's view: a continuation reaches the exact conversation whether it
is on screen or not. It is sent only into a conversation that is fully idle - no turn and no background task still
running - and a quota stop never before the reset time written in the stop itself has passed.

A continuation counts as delivered only when its marker shows in a new user turn of that exact conversation, read
from the conversation's own local record. The relay saying it accepted the message is not delivery. A send whose
outcome is uncertain is never sent again.

This is not unattended auto-resume with Antigravity closed, and this guide will not pretend otherwise.

## Project direction

> Keep the recovery engine small, local, conservative, and fail-closed. Spend complexity on making it
> easy to install and control, not on making the runtime do more.

The recovery engine is deliberately one small watcher. Everything else exists to see and
control it: a standalone Windows window, the Dashboard, the command line, the watcher's own
notification-area icon and the popup it opens, and Windows notifications. None of those can
recover anything by itself, and the watcher keeps running whether or not any of them is open. The
plugin's send relay is the one part that sends, and it sends only the one message the watcher asks for.

What the project still avoids: a separate tray process, a management web UI, a supervisor process, a
Windows service, a second recovery engine, and a second state database. The notification-area icon and
its popup are not an exception: the watcher owns both, so they cannot show a watcher that is not
there, and everything their menus, buttons and switches offer goes through the same control layer
as the other surfaces. Neither is the send relay: Antigravity starts and stops it, and it holds no state or schedule
of its own.

**Two editions.** The product is built from one repository as two editions with one version. The
**standard** edition is the one this guide describes: it keeps every one of the project's standards - what
[Safety model](#safety-model) and [Privacy](#privacy) promise among them - and what it gains keeps them too, each
addition off, or doing what the release before it did, until you change it. The **advanced** edition is the standard
one plus capabilities that break one of those standards on purpose, each off until you turn it on after reading
which it breaks. The releases so far carry the standard edition only; the advanced edition is planned for v0.1.2, once its
capabilities are judged again for Antigravity. Its code is left out of the standard edition's archive, and
`build/edition_audit.py` proves from the archive's own bytes, in every release build, that none of it is there. The
[roadmap](ROADMAP.md) says what each has, and what is still to come. [EDITIONS.md](EDITIONS.md) says what each edition
is, and [STANDARDS.md](STANDARDS.md) lists every standard by its id, with how it is held.

## Features

- Recovers Antigravity quota stops - the 5-hour and the weekly limit - and keeps Antigravity's two quota pools apart.
  Never retries a failure it cannot classify.
- Tracks the exact conversation UUID. Never "the latest", never a guessed conversation.
- Waits for the real reset time written in the stop, instead of sleeping a fixed number of hours.
- Verifies the desktop app is running, the plugin's relay is there and the conversation is fully idle - no turn and
  no background task still running - before sending anything.
- Never resumes the same interruption twice, including across a crash or a watcher restart.
- Durable pending state in SQLite that survives reboots.
- Handles several interrupted conversations independently.
- Bounded attempts, a global kill switch, and per-conversation control.
- Single-instance protection, optional per-user Windows autostart, and a conservative uninstall.
- Two ways to change a setting — the Dashboard from the Start Menu and the command line — both writing the same file
  through the same validator, so they cannot disagree.
- Twenty-two interface languages (see [Languages](#languages)). It follows Windows unless you choose one.
- Light and dark themes: the Dashboard and the popup follow Windows unless you choose one. High Contrast is always
  honoured.
- A continuation message you can shape: its language, a Minimal, Standard or Detailed style, or
  your own Custom words, with a Preview built by the same code the watcher sends with.
- A Dashboard that shows what the watcher is doing and why each task is waiting, with an
  Auto-resume switch per waiting task, and a popup from the notification-area icon with the
  same state, the next check and up to three waiting tasks.
- Windows notifications across the lifecycle: interruption detected, recovery starting, how it
  turned out, and when it stops for good. Each one has its own check box under one switch for
  them all, and the interruption notification can cancel that recovery or open the Dashboard.

## How it works

```
quota reached
  -> watcher reads Antigravity's local data (read-only) and sees the app's own "quota reached" record
  -> records the exact conversation UUID, the quota pool and the reset time in its own SQLite state
  -> waits until that reset time has passed
  -> checks the desktop app is running, the plugin's relay is there and the conversation is idle
  -> asks the relay to send one continuation into that exact conversation
  -> reads the conversation's own record for the continuation's marker in a new user turn
  -> the same conversation continues the original work
```

What the continuation says depends on two settings: **Continuation language**, which by default
follows the interface language, and **Message style**. *Standard*, the default, says why the task
stopped and asks the agent to retry ("The task was interrupted because the usage limit was reached.
Please retry."); *Minimal* only asks it to retry; *Detailed* also asks it to check the existing
conversation and the current state of the work and to carry on without repeating what is already
done; *Custom* sends your own words. The watcher adds one line after the message so it can recognise
the exact turn it starts. No style changes what is recovered; see [The continuation message](#the-continuation-message).

The turn the continuation starts runs on the conversation's own model, in the quota pool the conversation was using:
the relay never names a model. Because it is sent only after the reset, the turn draws on the refreshed quota, and the
product never spends AI credits on its own; with AI credit overages on, Antigravity does not stop at a quota at all,
so there is nothing to resume.

## Requirements

- Windows 10/11.
- The Google Antigravity 2.0 desktop app, running, with this product's plugin switched on (it is on by default once
  the setup program has copied it). Only conversations of the desktop app are recovered; conversations of the `agy`
  command line are not. Setup looks for the app first and stops, having changed nothing, where it finds none. An app
  installed in a folder of its own is found while it is open: open it, then run setup.
- Optional: Antigravity's `agy` command line, at its default place (`%LOCALAPPDATA%\agy\bin\agy.exe`) or on PATH.
  The product reads the quota with it; it does not install it. Without it, quota stops are still recovered after
  their reset, but temporary stops (rate limits, server errors, timeouts) are not. Setup's last page, **Diagnostics**
  and `doctor` say so where `agy` is not found.
- An installation from the setup program or the release archive, which brings its own runtime.

**Python is not required by either install route** — the installation brings its own runtime
(Python 3.14.10). Python 3.13 or newer is needed only if
you run the engine from a source checkout; see [Testing](#testing) for the versions CI runs.

## What is recovered, and what is not

Automatically recovered:

| Failure | Policy |
| --- | --- |
| Quota reached (the app's own error with HTTP 429 and `QUOTA_EXHAUSTED`, the 5-hour or the weekly limit) | Waits until the reset time written in that record has passed, for the pool that stopped it. If a live quota reading is at hand after that and still shows the pool empty, it waits for that pool's next reset; without a reading, the stop's own reset decides |
| Short rate limit (`RATE_LIMIT_EXCEEDED`, or a bare `RESOURCE_EXHAUSTED`) | Temporary: bounded backoff, then a live quota reading (below) |
| Server trouble (`UNAVAILABLE`, `INTERNAL`, an HTTP 5xx, model capacity exhausted, prefill queue overloaded) | Temporary: bounded backoff, then a live quota reading |
| Timeout (`DEADLINE_EXCEEDED`) | Temporary: bounded backoff, then a live quota reading |

The watcher reads the error code Antigravity itself records with the failed step, in the order the app's own
classifier uses. A temporary stop is continued the way the base program continued one, and only when all of these
hold:

- Antigravity has finished retrying it itself. A step the app still retries on its own is left alone, since a
  continuation from here could be the second.
- The engine's backoff has passed ([Retry timing](#settings)), and any wait the server asked for (its `RetryInfo`)
  counts as the least the first wait may be. A server wait of more than a day is left for a person.
- A live reading of that conversation's quota pool shows quota left. The reading is `agy usage --json`, run hidden
  (no console window, no shell, no input), at most once every 5 minutes, on a background thread so the watcher never
  waits for it. It reads the signed-in account's quota per pool and window, starts no conversation and no turn, and
  sends no prompt; only the per-pool numbers (available, reset time, the buckets' numbers) are kept, never its text.
  If `agy` is not installed or its reading fails, temporary stops are not continued; a quota stop still is, after
  its reset.

Never recovered — these need a person, or are not a stop:

- **AI credits and spending caps** (a prepaid balance or credits used up, a billing, project or user spend cap
  reached), **account verification and Terms of Service actions**, and **an expired sign-in**: a person must act, and
  a send could spend money.
- **A turn cut off by quitting or closing the desktop app** (killed or interrupted): Antigravity continues it by
  itself at its next start, so the product never sends into it.
- A conversation that is not fully idle: one still running a turn, or with a background task still running. A stop
  is taken up, and a send made, only when the conversation is idle with nothing left running.
- a turn you stopped yourself · a "0% left" display with no stop · a quota stop of the other pool · **any unknown
  error**.

Antigravity keeps two quota pools, one for Gemini models and one for Claude and GPT models, each with its own 5-hour
and weekly limit. The watcher records which pool a conversation was using and which pool stopped it, and continues
only when that pool has reset: a free other pool is never a reason to continue, and the conversation's model is never
switched. Where it cannot tell which pool stopped a conversation, it waits rather than guess.

Classification is structural: it reads the error record Antigravity writes for the stopped turn and the reset time in
it, never the conversation's words.

Recovery is bounded three times over: at most 4 attempts per interruption, it stops after 3
consecutive recoveries that produced no visible progress, and one task receives at most 6
continuations in total across every stop of it — a stop of our own recovery turn continues that
same chain instead of starting a fresh budget, and a usage limit after a turn that made progress does not count
toward the 6. The per-task limit accepts 1 to 10 and nothing outside
it. If you carry on in that conversation yourself, the old interruption is dropped rather than
replayed on top of your work.

## Managing it from Antigravity

Once installed, the plugin gives Antigravity a skill, twenty MCP tools and a settings panel. You
can ask in a conversation:

> "show auto resume status", "show pending auto resumes", "open auto resume settings", "turn auto
> resume off" and "turn auto resume back on", "cancel auto resume for this task", "postpone that
> recovery", "let that held recovery continue", "show auto resume statistics", "show the timeline
> for that recovery", "try that recovery now", "give that recovery its attempts back", "start the
> watcher", "clear auto resume history", "preview the auto resume message", "turn off the power
> action".

"Preview the auto resume message" uses `preview_recovery_message`, one of the plugin's twenty
tools. It is read-only: it shows the exact text the watcher would send for one kind of interruption,
under the current language and style or under ones named for the preview alone, and saves nothing
and sends nothing. Antigravity can change the interface language, the continuation language, the
message style (including switching it to Custom), and the theme and panel theme, but it cannot
write a Custom message: that text is sent into your conversations automatically, so it is written
only in the Dashboard, under Settings > Continuation message. Nor can it change Reduce motion or
the Design, which are set in the Dashboard; the panel inside Antigravity draws in both.

Per Antigravity's documentation, Antigravity asks you before running any MCP tool that has no
permission rule. Nine of the twenty tools — turning recovery back on, changing or restoring
settings, starting the watcher, cancelling a recovery, giving a recovery its attempts back, letting
a held recovery continue and clearing the history — also carry MCP's `destructiveHint` annotation;
the other eleven (six read-only tools and five that only pause, postpone, turn off the power
action, disable a conversation or move a check earlier) do not. The annotation is a hint, not a
lock. A watcher started through `start_watcher` keeps running after Antigravity closes. Where
Windows says Antigravity ends what its plugins start, both the reply (`ends_with_antigravity`) and
the panel say it stops when Antigravity closes, if not sooner, and point to starting Antigravity
Auto Resume from the Start menu once Antigravity has closed, or turning on **Run at Windows
sign-in** in the Dashboard.

The plugin's tools and skill are a thin front end over the same validated control layer the
Dashboard and the command line use: no tool sends a continuation or skips a safety check, and the
product keeps its state in `%USERPROFILE%\.antigravity-auto-resume\`, outside the plugin folder,
so updating or removing the plugin never loses a pending recovery.

### The settings panel inside Antigravity

`open_settings` serves the settings panel as an MCP App (`ui://antigravity-auto-resume/settings`,
one self-contained HTML page with no network and no external file). It declares two places in
Antigravity: the side panel beside a conversation (`aux_pane`) and a full page from the left
sidebar (`global`), and is never drawn inside the conversation itself.

- **Open by hand with no model turn.** You can open either place by hand; per Antigravity's
  documentation, the app calls `open_settings` with `{}` and starts no model turn. There is no
  "Open beside the chat" button here because the panel is already in the side panel or its own page.
- **Reads again on return.** When you come back to the panel, it reads `open_settings` again — at
  most once every 15 seconds and never while something is being edited — and keeps keyboard focus
  where it was.
- **Follows Antigravity's theme, and falls back to read-only.** When **Theme in Antigravity** is
  set to follow Antigravity, the panel tracks Antigravity's light or dark theme; if the app stops
  answering, the panel becomes read-only and says so.

See [docs/PLUGIN.md](PLUGIN.md) for the full list of twenty tools, the layout, the update and
removal lifecycle, and why Antigravity's own quota notice does **not** get a checkbox.

## Running it from source

For development, or if you would rather run it yourself. This is not a third way to install the
product — it is the engine on its own, with no settings window, no plugin and no bundled runtime,
and it needs **Python 3.13 or newer** on your PATH (CI runs it on 3.13, 3.14 and 3.15). Without the plugin
nothing can be sent, so a source checkout on its own only watches.

```bash
git clone https://github.com/songyb111-gachon/antigravity-auto-resume-windows.git
```

```bash
cd antigravity-auto-resume-windows
```

There is nothing to build. Verify your environment first:

```bash
python src/auto_resume.py doctor
```

`doctor` sends no message and opens none of Antigravity's files for writing; the only things it may
create are this tool's own state and log folders, the ownership marker in each, and its log
file, if they are missing. It reports Antigravity's home folder, whether the plugin's relay answers
and matches its identity, the Antigravity app version and source, whether `agy` is installed, the
compatibility status and data in force, what other people report about that version (a line of counts, or
"none yet"; it changes nothing), whether local conversation history is readable, the watcher
lock, AI-credits safety, the notification action protocol and start-at-sign-in.

It ends with a problem where Antigravity is running and the plugin's relay is not, after giving the relay 15 seconds to
start; where the compatibility data holds that version back; and where local conversation history is missing or cannot
be read although conversations are there. An app that is simply closed is no problem, and neither is a missing `agy`:
the line about each says what it means. Setup runs the same check at its end.

## Quick start

```bash
python src/auto_resume.py doctor
```

```bash
python src/auto_resume.py enable
```

```bash
python src/auto_resume.py run
```

`run` stays in the foreground and polls. Leave it running in a terminal while you work.

Check what it is doing:

```bash
python src/auto_resume.py status
```

```bash
python src/auto_resume.py pending
```

```bash
python src/auto_resume.py logs
```

Stop it:

```bash
python src/auto_resume.py disable
```

```bash
python src/auto_resume.py stop
```

`disable` is the kill switch: it immediately prevents any further resume while keeping your pending
records. `stop` asks a running watcher process to exit.

## Commands

| Command | What it does |
|---|---|
| `doctor` | Environment check that sends nothing: the desktop app, the plugin's relay, Antigravity's local data. |
| `enable [conversation-id]` | Turn auto-resume on globally, or for one conversation. |
| `disable [conversation-id]` | Kill switch: stop all automatic resumes, or just one conversation. |
| `status` | Enablement, watcher state, autostart, the relay, and record counts. |
| `pending` | Interruptions waiting to resume (`--all`, `--json`). |
| `cancel <conversation-id>` | Cancel pending resumes for one conversation and disable it. |
| `logs` | Recent log lines (`-n N`). |
| `run` | Run the watcher in the foreground (`--once`, `--poll N`). |
| `stop` | Ask a running watcher to exit. |
| `install` | Create the owned directories and state (`--startup`). |
| `uninstall` | Remove autostart and owned state/logs (`--keep-logs`, `--keep-state`). |
| `compat` | Antigravity Desktop facts, read now and written nowhere: conversation folder, relay, app version, compatibility data and `agy` presence (`--json`; `--live` is kept from before and changes nothing; `--import FILE` to validate a compatibility data file and keep it only if it passes). |
| `diagnostics` | Write one redacted diagnostics file, to read before you share it (`--out`); it includes this PC's own compatibility report, under `compatibility_report`. |
| `downgrade-state --to N` | Rewrite the state file for an older schema, 2 to 5 - the schemas of the Codex Auto Resume releases this product started from; every release of this product so far reads schema 6, so nothing of this product's own needs it yet. Stop the watcher first, or use `--stop-watcher`, which asks the watcher to stop instead, waits up to a minute and never kills it, and says what it did on one line. A continuation that may already have gone out is marked final, and a conversation that waited for you to say so, or whose continuation may still be delivered, is switched off. *Install another version...* uses it. |


Global options: `--home` (where this tool keeps its own state), `--antigravity-home` (Antigravity's data folder; else
the `ANTIGRAVITY_HOME` variable, else `.gemini\antigravity` in your profile), `--agy-exe` (the `agy` that reads the quota;
else the `ANTIGRAVITY_AUTO_RESUME_AGY_EXE` variable, else its default place, else PATH), `--quiet`. They go before the
command and hold for that command alone.

By default, stops up to 6 hours old at the moment you run `enable` are still eligible. Change it with
`enable --lookback-hours N`.

## The notification

When the watcher records an interruption, it shows one notification naming the task. It
appears as a card in the product's own design beside the notification area, with the
same words and the same buttons as Windows' notification, and the same notification is added to
Windows' notification center silently once the card has been seen. Windows' own notification is
shown instead whenever a card must not be: with **Show notifications as a card beside the
notification area** off (Settings > General > Windows), with Do not disturb or Focus on, over a
full-screen app, on a locked or remote session, while a screen reader runs, or when the
notification-area icon is off.

```
Payment retry refactor
Antigravity usage limit reached. This task will resume at 05:56.
example-project  ·  Conversation: 0a1b2c3d-0109-7000-8000-000000000109
                         [Don't resume]   [Open Dashboard]
```

The first line is the conversation title, or the project, or the working folder's name, or
a plain "Antigravity task". The **exact conversation UUID is always shown**: titles repeat, identity must not.

Three lines, not four: Windows renders at most three and drops the rest, so the reason comes
before the identifiers rather than after them.

Those names are for display only. Recovery never resolves a conversation by title, project or recency.

Doing nothing resumes — that is the default. **Don't resume** cancels the
auto-resume for that one interruption and whatever continues it, and nothing else. **Open
Dashboard** opens the Dashboard on its Pending page and does nothing more.

A click on the notification itself - the card's face, or the body of Windows' own
notification - opens the Dashboard on the page the notification is about: the page its **Open
Dashboard** button opens, or, for a notification without that button, Pending while a continuation is
being sent, History once it has ended, Settings for the power action's, and otherwise the Overview. The card then goes, as a click always made it go; a right
click only puts it away, and the buttons do what they always did.

A notification goes away by itself after a while. **Keep on screen until clicked**, under Settings >
General > Notifications, lists each kind of notification - an interruption detected, a recovery
starting, resumed, could not resume, stopped trying, cancelled, a conversation that needs you, tasks
waiting after a long sleep, the watcher's memory, and the power action after usage-limit recoveries -
and a kind ticked there stays on screen until
you click it or a newer notification needs its place (at most three cards stack, and the oldest is pushed
out): the card stays beside the notification area, and Windows' own notification stays as a
reminder until you close it, with a button to close it where it has none. None is ticked at first.

A conversation can ask more of you first (see
[Quiet hours and how a conversation resumes](#quiet-hours-and-how-a-conversation-resumes)), and the
notification then says so instead of promising a resume: an interruption that waits for you says it
waits for you to let it continue, from the Dashboard, and one in a conversation that only notifies
says nothing is resumed automatically. A conversation with a chance to object gets one more
notification, just before its continuation would be sent: "Continuing at 14:07 unless you stop it",
with the same two buttons. Neither button can ever make anything be sent.

This is the only point where a control can be offered at the time it matters. By the time a quota
stop appears in Antigravity, that turn has already ended, and this product adds nothing to the app's
own window; the watcher, however, is running.

A related choice is offered in two more places, each bound to the exact interruption and
conversation it is shown beside: an **Auto-resume** switch on each task in the notification-area popup, and the
**Auto-resume** column on the Dashboard's Pending page. Rather than cancelling one interruption,
that switch turns automatic recovery off for the task's conversation until it is switched
back on. A click that reaches a task which has since finished, disappeared or turned out to belong
to a different conversation is refused and changes nothing. None of the three sends anything: they
change whether the watcher may, and the watcher still checks everything before it does.

Details worth knowing:

- The buttons need a handler, so `install` registers a per-user `antigravity-auto-resume:` URL protocol
  under `HKCU\Software\Classes`. `uninstall` removes it again, and only when it points at this
  installation.
- That protocol accepts exactly two actions: cancelling one resume, and opening one page of the
  Dashboard from a fixed list. A hostile or mistyped URI can only ever *stop* a resume or open a
  window, never cause one, and the interruption id must match a real record.
- The notification shows labels, a local time and the conversation UUID — never prompt text, error text,
  or account data. The kind of interruption is the product's own label for the classified
  category, not the error text. Display names come from the conversation's title as Antigravity lists it;
  no prompt or reply is read for them.
- Notifications are in the interface language.
- It is best effort. If it cannot be shown, the resume still happens exactly as it would have.
- They are attributed to **Antigravity Auto Resume**, with this project's own icon, not to PowerShell
  or Python. That takes two
  registrations, not one: an AppUserModelID under `HKCU\Software\Classes\AppUserModelId` supplies
  the name and icon, and a Start Menu shortcut carrying the same id is what makes Windows draw
  the toast at all. Without the shortcut the platform accepts the notification, logs it, and
  files it in the notification centre without ever showing it. That was measured, not assumed.

Three more notifications follow the first: recovery starting, how it turned out, and recovery
stopping for good. Each is raised once, from the state change itself, so what the notification
says and what the record holds can never disagree. An uncertain submission is reported as
uncertain rather than as a failure that will be retried, because it is the one outcome that is
deliberately never resent.

Turn any of them off in the Dashboard or from the command line. Doing so
changes nothing about whether a task is recovered.

### When a conversation needs you

The watcher can also tell you about a conversation it will never resume, because only
you can move it on. This is off by default: turn on **When a conversation needs you** under
Settings > General > Notifications. Its kinds, its time and its sound stand under it, and can be changed
while it is on. Then:

- Antigravity's terminal errors that are never retried - sign-in, permission, policy, invalid
  request, and other terminal failures (permission shares the policy check box) - raise one
  notification with their kind in a word and one next step. One check box per kind picks which
  are told. A turn you stopped yourself is never told.
- With **When a turn has not moved for** set to a time from 10 minutes to 2 hours, or one of your
  own, a conversation whose latest turn is still in progress and has recorded nothing new for that
  long while Antigravity runs raises one too:
  "Nothing new in this turn for 20 minutes. Look at it in Antigravity." That is all it
  knows. It reads only when the turn's newest step was recorded, never what any
  step says, so it never says why; the turn may simply still be working. A turn cut by the app
  itself (when Antigravity closed or restarted) is never reported.

Each is told once, however often the watcher looks and across restarts, only for a conversation
whose automatic recovery is on and while recovery is not paused, and never for a failure more than
a week old. Nothing is resumed, sent or recorded as a recovery for any of them. The notification's
one button, **Open Dashboard**, opens the Dashboard's Settings page, which is where a kind is
switched off; the notification itself changes no setting. **Play a sound for these** gives these
notifications Windows' reminder sound. They are then always Windows' own notification, even with
the card on, because the card makes no sound, and Do not disturb holds them back as it holds back
any notification. Without it they make no sound.

## Settings

Everything configurable lives in one place and is reachable three ways:

- **Start Menu → Antigravity Auto Resume** — the Dashboard's Settings page. It works with Antigravity
  closed, the plugin switched off, no network, no sign-in and no system Python, because
  configuration matters most exactly when the thing it configures is unavailable.
- **Inside Antigravity** — the settings panel (opened beside a conversation or from the plugins
  sidebar) and the `update_settings` tool, for every user-facing setting except Custom message text,
  project lists and Windows-only preferences (which stay in the Dashboard).
- **The command line** — for scripting and for repair.

All three write the same file through the same validator, so a value set in one is the value the
others show. Nothing needs hand-editing: a hand-written settings file is validated on read, so a
bad value is replaced by the safe default rather than half-applied.

The Settings page is split into five sections:

| Section | What is in it |
| --- | --- |
| General | Interface language, starting at Windows sign-in, the notification-area icon, keeping this PC awake while a task waits, the watcher's memory guard and a status file for other tools, and which notifications appear - also when a conversation needs you |
| Automatic recovery | Which classified kinds of interruption are recovered, one check box each, and Observe only |
| Continuation message | The language and style of the message sent into the conversation, your own Custom message, and a Preview of the exact text |
| Appearance | The theme - Use system setting, Light or Dark - Theme in Antigravity (the panel's own), the Design - Soft, Classic or Plain - and Reduce motion |
| Advanced | Attempts per interruption, when to give up after recoveries that produce nothing, continuations per task, retry timing, quiet hours, how a conversation resumes, what a conversation seen for the first time gets, which projects may resume, the Custom retry waits and jitter, a time ceiling, the task-changed and context-cost guards, what waits after a long sleep, and waiting for an internet connection |

Every kind of interruption the watcher recovers has a check box, ticked by default.

A switch turns on or off something that runs - notifications, the notification-area icon, Reduce
motion, starting at sign-in, automatic recovery for one conversation - and a check box picks which
items of a list apply: the kinds of interruption above, and which notifications appear.

You cannot switch off a safety property, because none of them is a setting. There is no option
that retries an unclassified failure, resolves a conversation by title, resends an uncertain
submission, sends before the reset, uses the other quota pool or forces a send — by design, not by omission.

### Values of your own: Custom... and Unlimited

Every drop-down of a value - a wait, a time of day, the days quiet hours start on, a
number of hours, megabytes or tokens - ends in **Custom...**. It takes a value of your own besides the list, and says
the range it may be in:

| Setting | Custom... takes |
| --- | --- |
| Quiet hours from, Quiet hours until | any minute of the day, 00:00 to 23:59 |
| Quiet hours on | any days you tick, Monday to Sunday |
| Custom timing: first wait | 5 seconds to 2 hours |
| Custom timing: second to fifth wait | 15 minutes to 6 hours, in whole minutes |
| Stop a task that keeps failing after | 15 minutes to 7 days, in whole minutes |
| Tokens a conversation has used (Hold above) | 10,000 to 10,000,000, in whole thousands |
| When a turn has not moved for | 5 minutes to 7 days, in whole minutes |
| Ask me after a sleep longer than | 5 minutes to 7 days, in whole minutes |
| Keep it awake for at most | 15 minutes to 7 days, in whole minutes - or **Unlimited** |
| Too much memory is more than | 128 to 16384 MB |

In the Dashboard, Custom... opens a small dialog - a number and its unit, the hour and the minute, or
the seven days - and **Use this value** asks the settings' own validator before the drop-down shows
the value; one it does not take is said so in the dialog, with the range, and nothing changes. A value is kept in its
shortest exact form - 60 minutes is kept as 1 hour, and days
that one of the choices names are that choice - so no two stored values mean the same thing.

**Period** on the Statistics page - Last 7 days, Last 30 days, All time - has no Custom...: it only says
how far back that page counts, it is not a setting, and nothing of it is kept, so the window opens at
Last 7 days each time.

**Unlimited** is there only where the limit is yours alone: how long this PC is kept awake while a task
waits, which it then is for as long as any task waits - and let go, as always, when none does, when
recovery is paused and when the watcher stops. Every other such list already starts with **Off**,
which is no limit, and a second word for it would be two ways to one result. No bound that keeps
recovery safe has Unlimited or a value past it: a retry wait stays between its list's first and last,
the attempt budgets stay numbers in their ranges, and the watcher's own floor - one continuation per
conversation every 15 minutes, five in any 24 hours - is not a setting at all.

A settings file written before still loads as it was. A version before this one reads a value of your
own as that setting's default.

### Quiet hours and how a conversation resumes

Two settings, under Advanced, can hold a recovery back. Both are off by default,
where the watcher resumes as soon as every check passes, and neither can make anything be sent sooner or skip a
check.

**Quiet hours** - from, until, and on which days they start, each a choice or, with Custom..., any
minute and any days - make a recovery that falls due in them wait until they end. Hours that run past midnight belong to the day they start on, and the times are
your clock's, across a change to or from summer time. Time spent in quiet hours does not count toward
giving up on a usage limit that never lifts. *Why it is waiting* says "Quiet hours until 08:00".

**Before resuming a conversation** says how much a conversation without a choice of its own asks
first, for interruptions detected from then on; a task's row menu chooses for its conversation alone:

| Choice | What happens |
| --- | --- |
| Resume automatically | Every check, then the continuation. The default. |
| After a chance to object | When everything else would let the continuation go, a notification says when it will, and it goes only once **Time to object** - 1 to 60 minutes, 5 by default - has passed. Don't resume stops it. Postponing a task before its window opens only holds it back - the window still opens after - and one postponed while its window is open goes at the time you chose; **Don't postpone** brings it back to the window's time, never sooner. |
| Ask me first | Nothing is sent until you choose **Let it continue** on its row, in the Dashboard or the popup. |
| Only notify me | The same, and the notification says nothing is resumed automatically. |

Choosing Ask me first or Only notify me for a conversation also holds what it has waiting. Choosing a
way that asks less lets nothing go that already waits for you: each such task still needs its own
**Let it continue**. A postponement or quiet hours still apply after it.

### Observe only, and which conversations and projects resume

Three more settings can hold recovery back. Each is off by default, and none can make anything be sent sooner or
skip a check.

**Observe only**, under Automatic recovery, lets the watcher do everything but send. Every check still
runs, and a recovery that would have been sent is shown as such: its row in Pending and History says
"would have been sent" and when, *Why it is waiting* says every check but Observe only passed, and its
timeline records it once each time it comes to that. The Overview says observe only where it says
recovery is on, and so does the popup. Nothing is claimed and nothing is sent: the watcher refuses on
the setting, and the recovery state it keeps has a switch of its own, written from the setting, that
refuses every send by itself. Turn it off to let recovery send again.

**A conversation seen for the first time**, under Advanced, is resumed like the others by default.
**Only notify me** gives a conversation this product has never seen that choice as its own when its
first interruption is detected, so nothing is sent for it until you let a task continue or change how
it resumes from its task's row. A conversation already seen keeps what it had.

**Projects that may resume**, under Advanced, is every project by default. **Only projects let resume**
lets a task resume without you only when its project was set with **Let this project resume** on a
task's row; **Every project but those held** lets every project resume but those set with **Hold this
project for me**. Hold this project for me under the default also switches to the second. A task of any
other project - or of one whose project cannot be read - waits for you when it is detected, as Only
notify me does, and is never dropped: **Let it continue** lets it go. Holding a project from a row also
holds what that project has waiting; letting one resume lets nothing go that already waits for you.
A project is the one Antigravity files the conversation under, or else the folder it works in, and only a
64-digit digest of it is kept in the settings: never a name or a path. At the default the project
is not even read for this.

### Custom waits, a time ceiling and two guards

Advanced has four more things. Each is off, or unused, by default. None can send anything sooner or skip a check:
each can only make a recovery wait longer, stop sooner or wait for you.

**Retry timing** gains **Custom**: five waits you pick from lists - or, with Custom..., of your own
within each list's range - for a task that fails with a temporary error. The first comes before the task's first continuation, the second after a continuation
of the same task failed again, and so on, and the fifth is used for every attempt after it. The first
may be as short as 5 seconds; each later one starts at 15 minutes, which is the watcher's own floor
and not a setting - whatever is chosen, one conversation gets a continuation at most every 15 minutes
and at most five times in any 24 hours. A line under the waits says what the chosen timing comes to if
each continuation fails at once - for Normal, 5 seconds and then about 15 minutes each. **Add up to a fifth to each
wait** (jitter) lengthens every wait of a temporary failure by a random amount of up to a fifth, and never shortens one.

**Stop a task that keeps failing after** is off by default. From 1 to 24 hours - or a time of your own
from 15 minutes to 7 days - it stops a task whose
temporary failures have gone on for longer than that, measured from its first failure to its latest
less the time it waited for anything but its own retries: time spent paused, postponed, in an
objection window, in quiet hours or waiting for the app never counts, while the retry waits and the
15 minutes between two continuations do. It stops the task the way
running out of attempts does - **Give attempts back** gives the time back too - and does not touch
usage limits.

**If the task changed while it waited** - the task-changed guard - compares, just before a
continuation is sent, the newest turn's model and the git branch or commit of its
folder with what they were when it stopped; approval mode is not checked. The branch or commit is
the folder's `.git/HEAD`, read as a file; git is never run. **Hold it for me** keeps a task that
changed waiting for you - **Let it continue** lets it go, and only a further change holds it
again - and **Resume, and tell me** sends it and says on its notification that the task changed.
A folder that could be read when the task stopped and cannot be read now counts as changed, and a
folder given as a network share path is not read at all. Only a digest of them is kept. It applies
to interruptions detected after it is chosen.

**Tokens a conversation has used** - the context-cost guard - reads the conversation's own token count when an
interruption is detected, where Antigravity keeps one as a number. **Show them in
Pending** puts the count beside the task; **Hold above** 100,000 to 1,000,000 - or a count of your
own - also keeps a task whose
conversation has used more waiting for you from the start. Where no such count is kept, the guard
does nothing. It applies to interruptions detected after it is chosen.

When **Attempts per interruption**, **Stop after this many turns without progress** or
**Continuations per task** is set above 8, 5 or 8, a notice under them says so: a task that keeps failing can then
be continued many times, and every continuation uses your Antigravity quota.

### Sleep, keeping this PC awake, and the internet

Three more things, each off by default. Off, the watcher asks Windows nothing for them; on, none of them sends
anything, skips a check or makes a recovery go sooner than its time.

**Ask me after a sleep longer than**, under Advanced - 30 minutes to 12 hours, or a time of your own -
holds, for you, every
waiting recovery that fell due while this PC slept for longer than that. One notification says how
long it slept and how many tasks wait, with one button, **Open Dashboard**, at Pending; each task's
**Let it continue** lets it go, and **Cancel** stops it. *Why it is waiting* says it fell due
while the PC slept. How long the PC slept is measured between two of the watcher's looks, from the
clock and from Windows' own count of the time the PC was awake, so a look that comes before Windows
says the PC has woken still sees the sleep. A task whose time had not come by the wake is not held.

**Keep this PC awake while a task waits**, under General > Windows - **On mains power only** or
**Always** - asks Windows not to let the PC sleep on its own while a task waits, for at most the hours
chosen under **Keep it awake for at most** (6 by default; a time of your own, or Unlimited) each time
tasks start waiting. It is a
request the watcher makes and takes back, the kind `powercfg /requests` lists: when nothing waits,
when the hours are up, when recovery is paused and when the watcher stops, and Windows ends it with
the watcher in any case. The display may still turn off, closing the lid or choosing Sleep still
sleeps the PC, and no setting of Windows is changed. On mains power only lets it sleep on battery as
usual. While it keeps the PC awake, the Overview says so and since when, on the line under Waiting; a line longer
than the card ends in an ellipsis, and its whole text is its tooltip and Diagnostics' **While tasks wait**.

While either of the two is on, the watcher also listens for the PC waking and looks again at once,
forgetting what it last read of the Antigravity app, instead of waiting for its next look.

**Wait for an internet connection**, under Advanced, asks Windows - its Network List Manager, which
answers from what Windows already knows, sending nothing - whether this PC is connected to the
internet just before reading quota or sending a recovery that is due. While Windows reports no
connection the recovery waits and looks again every minute; *Why it is waiting* says "No internet (Windows reports)",
and so does its row in the popup.
Behind some proxies Windows reports no internet where there is, which is why it is off by default.
When Windows cannot be asked or does not answer, the recovery goes on as if it were connected.

### Sleep, hibernate or shut down when usage-limit recoveries finish

The watcher can put this PC to sleep, hibernate it or shut it down once every
usage-limit recovery has ended - after a task left running overnight, say. It is off by default, and
only the Dashboard turns it on: the last card under Settings > General, **When usage-limit recoveries
finish**. Choose **Then** (Sleep, Hibernate or Shut down), **When** (Every recovery succeeded, Each one
succeeded or was handed over to you, or Each one ended, however it ended), **How often** (Once, for
the next usage limit, or Every time) and **Warn me first for** (2 to 30 minutes, 5 by default), then
turn on the card's switch, as any other setting is turned on. A confirmation repeats the choices, and its
default button is Cancel; the switch stays off unless you answer **Turn on**. The card applies at once;
Save does not change it. An action Windows will not do here is left out of Then, with a line
saying why: Hibernate while it is off in Windows (this product never turns it on), Sleep while Windows
reports no sleep state a program may start, and all three while this account does not hold Windows'
shut-down privilege. All three are left out too while the environment variable `ANTIGRAVITY_AR_NO_POWER_ACTION` is set,
to anything: the card says so in one line, and a watcher started with it ends an action armed earlier as unavailable
instead of starting its countdown.

**What counts.** Only recoveries from a usage limit start it and decide it. The recoveries that count are the usage
limits waiting when it was turned on and every one detected after, the next limit a recovered task runs into included.
**Once** is spent on them, and turns itself off if no usage limit comes within a day; **Every time** starts again after
each such batch.

**When it acts.** At each look, in this order: a stop pressed on its notice ends the batch, and nothing
happens; a pause, Observe only or an administrator's `DisablePowerAction` holds it; every recovery of
the batch has ended, and none still waits, runs or is followed for a continuation that may still
arrive (up to a day); they ended as **When** says, or the batch ends without the action (a Once says so
in a notification); Antigravity's conversation summaries agree with recent transcripts, the watcher
checks whether the desktop app runs and its relay answers, no turn is running in Antigravity, and
neither pending relay requests nor queued steps are waiting; for Shut down, nobody else is signed in to this PC;
and nobody has used this PC for 2 minutes. The card's second line says what it waits for. Then a
notification says when it will happen, with **Don't sleep** (or Don't hibernate, Don't shut down) and
**Open Dashboard**, and the card shows the same time. Any input, a pause, a gap between the watcher's
looks or anything above stopping being true ends the countdown, and a new one starts once all of it
holds again. A batch whose recoveries ended more than an hour before the watcher saw them - after a
restart, say - ends without the action. When the time is up, the watcher first records the batch as
done, then says so in a last notification and asks Windows once. Windows may refuse - a shut down asks
every program, and any of them may decline - and then a notification says so, nothing is tried again,
and the card says Windows refused.

**Turning it off.** The card's switch, which asks nothing; **Don't sleep after recoveries** (or hibernate, shut down)
in the notification-area icon's menu while it is on; or the notice's button, for that batch. None of them can turn it
on. Pausing recovery is not one of
them: it holds the power action and ends a countdown, and once you resume it acts as before. Its notices are
shown whatever the notification switches say, since they are how you stop it, though Windows' Do not
disturb may still hide them.

**What it does not check.** Only Antigravity is checked: other programs, downloads,
playback and unsaved work are not, so save your work before choosing Shut down. It sends nothing into a
conversation, changes no Windows setting, starts no program and needs no administrator. Sleep and hibernate
leave Windows' wake timers as they are, and a shut down forces no program closed. What it keeps is one
file, `config\power-action.json`: ids, times and closed words, never a title or a path.

**View logs...**, under the card's *Last time* line, opens the Log window already searched for the power action's own
lines.

### The watcher's memory, how it stopped, and a status file

The watcher asks Windows, after every check, how much memory its own process has
committed, and keeps the most it has used; Diagnostics shows it as **Peak memory**, with what it holds now -
read only as the Dashboard asks, and left out while the watcher is not running or Windows does not say -
as **Current memory** under it. That is all that happens at the defaults. **When the watcher uses too much memory**, under General > Windows, is off by
default. **Warn me** says so once, with one button that opens Diagnostics, and the watcher goes on.
**Warn me, then stop the watcher** also stops it - after the check it is in has ended, never during
one, so never while a continuation is being sent - the same way a Stop does, and Windows' own
notification says so, with one button that opens the Overview. Nothing waiting is lost, and nothing
starts the watcher again on its own: sign-in's launcher does not, and there is no other process that
would. Start it again from the Dashboard or the Start Menu when you are ready. The limit is
**Too much memory is more than**, 256 to 2048 MB - or, with Custom..., any from 128 to 16384 - 1024 by
default.

A watcher that stops on purpose - a Stop, an upgrade, the memory guard - says so as it goes. One that
is gone without having said so, in this same Windows sign-in, is shown as **stopped unexpectedly at**
the time it was last seen, in Diagnostics; one the memory guard stopped is
shown as **stopped by the memory guard at** its time. The Overview's Right now says the same without
the time, which its Last check, just under it, gives. A watcher that ended with an
earlier sign-in, or before Windows last started, is only **not running**: Windows ends it
then, which is no surprise.

**Write a status file for other tools**, under General > Windows, off by default, has the watcher write
`status.json` in its settings folder (`config\`) after every check and once more as it stops: whether
it runs, whether recovery is on, paused or observing only, the current Desktop compatibility and relay
gate word, how many recoveries are pending at each state, when
the next is looked at, and the last quota reading (`usage`: when it was taken and, for each of
Antigravity's two pools and each window, how much is used, the window's length and when it resets,
or `null` while none was read). It holds no conversation or record id, no
name or title and no path, is written whole or not at all, and nothing in this product reads it: it
is there for a status bar or a script of your own, which can read it without a port, a server or a
question to this product. A file that says `running` and has not changed for minutes belongs to a
watcher that is gone. Turned off, the file is removed.

### Diagnostics: the log, the state folder, and Show me what happens

The Diagnostics page has three more things, each asked only when you look, and none of
which changes anything.

**Reported by others**, on the Desktop card under the Desktop version, says how many of the reports other people
filed for this exact Antigravity Desktop version saw a recovery work, saw one fail, or saw neither; a report that saw
both is counted in each, and says so. It reads **none yet** when nobody has reported that version, **could not be read**
when the counts that came with this release cannot be, and a dash when the Desktop's version is not known. The counts are
a file that comes with the release and are never fetched, so **Refresh compatibility data** does not touch them; this
release ships with no reports in it. They are other people's reports, not checks made on this computer, and they change
nothing here: the watcher never reads them. The same line is in `doctor` and `compat`, and the settings panel
points to it without carrying a number.

**Worked here**, directly under it, says what this computer's own recoveries on this exact Desktop version came to:
recovered, failed, or neither (one that was never delivered included). It is counted from this product's records and
log, as the report below counts them, leaves out what **Clear history** removed, and is sent nowhere. It reads **none
yet** when nothing was recovered on that version, and a dash when that cannot be said - the log is what names the
version, so a recovery it does not place on one version is not counted, and is not called none. It is not a check and
changes no verdict, and no tool hands it to Antigravity; the diagnostics export carries it. **Send route**, under the
relay line, says how a continuation reaches Antigravity: through the plugin this product installs there, the one way
it has.

**Compatibility report from this PC...**, in the Tools card, writes a report from this product's own records of how
recoveries went here, one block for each Antigravity Desktop version the log names: how many records, how many were
delivered, and whether they worked, failed or neither, with the times, the states and the checks that were seen to
pass. It also says which Desktop is in use now and how many records it left out (hidden with Clear history, carried
another way, or not placeable on one version). It holds no conversation text, id, path or name, checks itself before it
is shown, and is shown whole with its SHA-256. **Copy report** puts it on the clipboard, **Write again** reads the
records again. It only reads, it sends nothing, and it does not say anything about a version the log does not name: a
report cannot be written before the watcher has written records, or before the log names a Desktop version.

**Search the log...** opens this product's own log - the one Open logs folder shows - with a search box:
the lines that hold what you type, or every line, newest last, looked at again every five seconds while
it is open. The log is written from a fixed table of messages, so it holds reason codes, conversation
ids and times and never a prompt, a reply or an error's text; `errors.log`, which keeps exception
messages as they were raised, is not read here.

**State folder**, under Health, says who Windows lets open the folder that holds the settings, the
pending tasks and the logs: **only your account can open it** - with Windows itself and the
computer's administrators, as every user folder has - or **other accounts on this PC can open it**,
with a sentence saying what that means, or **not checked** when Windows could not be asked. It reads
the folder's access list and changes nothing. Where the installer puts it, `.antigravity-auto-resume` in your
user folder, it is your account's alone, and the sentence says to install it there. A folder elsewhere
may not be, even one inside your user folder.

**Show me what happens** plays a recovery with made-up words, and sends nothing. A made-up task - an
example conversation whose ids are all zeros - waits on Pending for a minute, counting down, then shows
in History as recovered and goes a minute later; while the watcher runs, its icon also shows the card
an interruption gets, titled Demo, whose buttons do nothing. None of it is read from or written to the
recovery state, no action is offered on the made-up rows, and the card is never a Windows notification,
so nothing of it is left in Windows' notification center. The watcher's icon hears the request through
a Windows event of its own, which can ask for that card and nothing else.

**Install another version...**, after it, installs a release or pre-release of either edition in place
of the one you have; [Installing another version](#installing-another-version) says what it asks and
what it changes.

**Check why a failure was not taken up...**, last, asks the watcher's own rules why a stopped turn was
not continued, and shows the answer with a Copy button - the most likely reason first, in plain words.
Then the Antigravity Desktop version, relay state and `agy` presence; how each conversation of the last
72 hours has its latest turn recorded and whether it would be
taken up, or why not (before the look-back window, a newer turn, a kind
it does not recover); for one it would take up, anything else that holds it (automatic recovery or the
conversation switched off, that kind switched off in Settings, a record it already has, the watcher not
running, the plugin's relay not there); the last quota reading, a line for each of the two pools, as the share of each
limit used; how notices reach you; and the watcher's last reasons from its log, which says
once per turn why a stopped turn was not taken up. It only reads: nothing of any conversation's words, and conversations
appear as aliases valid only in that answer. Export diagnostics... includes the same check.

### Settings an administrator manages

An administrator can set seven values under `Software\Policies\AntigravityAutoResume` - in
`HKEY_LOCAL_MACHINE` for everyone who uses the PC, or in `HKEY_CURRENT_USER` for one person. This
product reads them and never writes them, and each can only hold recovery back. A PC nobody manages
has none, and then nothing is different.

| Value | Type | What it does |
| --- | --- | --- |
| `DisableAutoResume` | DWORD, not 0 | Recovery is paused, and Resume is refused while the value is set. |
| `ForceObserveOnly` | DWORD, not 0 | Observe only is on: every check runs, and nothing is sent. |
| `DisableUpdateCheck` | DWORD, not 0 | The Dashboard's **Check for updates** and **Install another version...** are greyed and ask nothing. |
| `DisableStatusFile` | DWORD, not 0 | Keeps **Write a status file for other tools** off, and the watcher removes the file it wrote. |
| `MaxRecoveryAttempts` | DWORD, 1 to 20 | The most attempts per interruption: a ceiling on that setting. |
| `DisablePowerAction` | DWORD, not 0 | The power action after usage-limit recoveries is off and cannot be turned on; one turned on before stays, and does nothing. |
| `QuietHours` | String | Quiet hours that hold whatever else is set, as `22:00-07:00`, or with the days they start on: `22:00-07:00 weekdays` (or `weekends`, `every_day`). Times are on the hour or the half hour. |

Both places are read, and every restriction either one makes holds: a switch set in either is set, the
lower ceiling is the ceiling, and quiet hours set in either place hold, beside any quiet hours of your
own. A value of the wrong type, out of its range or not in its form is ignored, as if it were not there.
A value that is there and cannot be read - access is denied, say, to it or to the whole key - is never
taken for one that is not there: it holds the most it could. A switch is set, the ceiling is 1, and quiet
hours whose times cannot be read send nothing at any hour, as `ForceObserveOnly` does.
The watcher reads them at every check, the Dashboard whenever it reads the settings.

What a value decides is drawn greyed, with **Set by your administrator** under it, in the Dashboard's
Settings. **Attempts per interruption** under `MaxRecoveryAttempts` is the
exception: it stays yours to change up to the ceiling, which it will not go past, with **Your administrator
allows at most** and the ceiling under it. The Overview says **managed by your administrator** beside
Automatic recovery - or **paused by your administrator** - and Diagnostics names the values in force. A change to a setting a value decides is refused, except a number of attempts within the
ceiling. Your own choices stay in the settings file: nothing a value holds is written there, and they
apply again once the value is removed. A pause is the one exception: removing `DisableAutoResume` does
not resume recovery on its own - resuming is yours to do, as after an upgrade.

These values are a statement this product obeys, not a lock. It is installed for one person, in their
own folder, and someone who can change its program files can change what it does; a copy run from a
source checkout reads no values at all. `DisableUpdateCheck` turns off the Dashboard's check and its
list of versions, not a `bootstrap.ps1` you run yourself.

### Languages

The interface speaks English, 한국어, 日本語, 简体中文, 繁體中文, Español, Deutsch, Français,
Português (Brasil), Русский, Italiano, Türkçe, Polski, Українська, Tiếng Việt, Bahasa Indonesia,
العربية, עברית, فارسی, Čeština, Magyar and ไทย. **Interface language** defaults to *System*, which follows the first language
Windows lists - in any region, Portuguese from Portugal included, and Chinese by its script - and
falls back to English for a language this product does not ship. Arabic, Hebrew and Persian are written right
to left, and in each every surface is mirrored - the Dashboard and its dialogs, the setup window,
the popup and the notification card - while a version, an id, a time or a path
keeps its own order. Thai is set in Leelawadee UI, the face Windows sets it in. Each language is named in itself in the two language
lists, after *System* (or *Same as the interface*); about ten show and the rest scroll, and typing
a letter goes to the next language that begins with it. A language you choose wins over Windows
and is kept across restarts, repairs and updates. The
`ANTIGRAVITY_AUTO_RESUME_LANG` environment variable replaces what Windows reports, so it decides the
language only while the setting is *System*. A new language shows at once: the Dashboard reopens
itself in it, and the popup, the menu and notifications use it from the
next time they appear.

### Text size and screen readers

The Dashboard, the notification-area popup and the notification card
draw their text at Windows' text size - Settings > Accessibility > **Text size** ("Make text bigger"),
which they read and never change. Each is drawn that much larger as a
whole - the words and everything that holds them, as a larger display scale draws them - which is what
keeps any of it from being cut: each is laid out at every size as it is at every display scaling. None
is made larger than the screen it opens on holds - the Dashboard at its narrowest and its tallest dialog,
the popup whole, a card within half the screen each way - and there it is drawn at the largest size that
fits. The Dashboard takes the size as it opens, and the popup and a card each time they appear.

Every control a person can act on in the Dashboard has a name a screen reader says, in every language.
The popup draws itself, so Windows alone could tell a screen reader nothing of what is in it; it
tells Narrator and other screen readers its counts, each task's row and its switch, the notes under
them and its two buttons - each by name, role and state, where it is, and where the keyboard is as it
moves. Pressing a switch or a button from a screen reader is exactly a click on it, on what was drawn.
Every focus ring stands at least 3:1 off what it is drawn on, in every design and theme.

### The continuation message

When the watcher resumes a task it sends the conversation one short message, followed by one line it uses to
recognise the exact turn it started. **Continuation language** decides the language of that message
(by default, the interface language) and **Message style** its words:

| Style | What it says |
| --- | --- |
| Minimal | Only asks the agent to retry |
| Standard (default) | Says why the task stopped, then asks the agent to retry |
| Detailed | Also asks the agent to check the work so far and not to repeat what is already done |
| Custom | Your own words |

A **Custom** message is sent as you typed it, with its placeholders filled in, and is never
translated or reworded. You can
write one message for every interruption, or one for each kind; an empty one falls back to the
message for every interruption, then to Standard. It may use `{reason}`, `{category}`,
`{attempt}`, `{max_attempts}` and `{reset_time}` and nothing else — a placeholder that would put
your prompt, the reply, a title, a path, your account or a token into the message is refused by
name — and it is at most 2000 characters. **Preview** shows the exact text that would be sent for
each kind of interruption, built by the same code the watcher sends with.

One conversation can have a message of its own: **Message for this conversation...** on
its task's row in the Dashboard's Pending page. It is sent instead of the continuation message every
time that conversation is continued, whatever the style - for that conversation alone, and only for
an interruption that is recovered. It is a Custom message in every other way: the same placeholders,
the same 2000 characters, sent exactly as typed, and the dialog's own Preview shows what it will say.
One that fills in to nothing is not used, and that conversation gets its style's message. At most 50
conversations can have one; **Remove message**, or Restore defaults, takes it away. The settings file
keeps it beside the conversation's id, and the diagnostics bundle records only that one is set.

#### Words for this time

One waiting task can carry words of yours for its next continuation alone: **Add
words for this time...** on its row in the Dashboard's Pending page. When that task's limit lifts and
it is continued, the words are sent once, after the continuation message it would send anyway, with one
blank line between. They start, speed up and skip nothing: the task is continued exactly when it would
be without them, and every check still applies. Once the continuation that carries them is handed to
the send relay they are deleted, whatever then becomes of it - only when the relay never started
the request (withdrawn, expired, or refused before launch) are
they kept for the next try - and they are deleted too when the task ends without a send: recovered
another way, cancelled, expired or superseded. They go to that one task alone, never to another task of
the same conversation, and never twice. They are a Custom message in every other way: the same
placeholders, the same 2000 characters, sent exactly as typed, and the dialog's Preview shows the next
continuation with them. The task's *Why it is waiting* note says it has some; **Change words for this
time...** and **Remove words for this time** on the same menu change them or take them away. They are
kept in `config/once-words.json` beside the state, never in the settings, and the diagnostics bundle
records only how many there are.

Custom message text can only be written in the Dashboard - neither the Custom messages, nor a conversation's
own, nor the words for this time can be set any other way: words sent automatically into your conversations must not
be something a model can be talked into changing.

Nothing about the message changes what is recovered. The style and the text choose words for a
recovery the watcher has already decided to make.

## Windows startup

Optional, per-user, and never required:

```bash
python src/auto_resume.py install --startup
```

This writes a single value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. It needs no
administrator rights, touches nothing system-wide, and creates no service or scheduled task. It runs the
watcher with `pythonw.exe` so no console window appears, and it always pins the home directory that is
actually in effect so the autostarted watcher uses the same state and the same single-instance lock.

Running `install --startup` repeatedly does not create duplicate entries.

Consider running in the foreground for a while first, and enabling autostart only once you have seen a
real resume happen.

## Uninstall

Remove it from Windows **Settings > Apps**, run the setup program again and choose **Remove**, or run
`Uninstall.cmd` from a release archive.
`Uninstall.cmd` keeps your settings and pending recoveries by default (it deletes its main and
error logs; `logs\launcher.log` stays), so reinstalling picks them up; `Uninstall.cmd -Purge` deletes those too, or you can delete the installation folder
(by default `%USERPROFILE%\.antigravity-auto-resume\`) yourself. It also removes this product's plugin folder from
Antigravity's plugins folder, and with it the send relay, the skill, the tools and the panel, so
nothing can be sent once it has run. Settings > Apps and
`winget uninstall` (`-Silent` for no questions) run the same uninstaller, which also removes the installation's entry
in Add or remove programs and the uninstaller kept for it - each only while it names this installation; an entry of
that name that names another is left as it is. An uninstall that a file in use or a restart stopped half way can be
run again to its end, and so can an installation. Installing again with `Install.cmd` after an uninstall that kept
your settings leaves **Run at Windows sign-in** off where you had turned it off.

From a source checkout, the same command-line tool also deletes this tool's own state and logs
(`--keep-logs` keeps the logs; `--keep-state` keeps settings and pending recoveries):

```bash
python src/auto_resume.py uninstall
```

```bash
python src/auto_resume.py uninstall --keep-logs
```

Uninstall is deliberately conservative:

- It asks the watcher to stop first. If a watcher is still running, **or if it cannot verify
  whether one is running**, it aborts before removing anything.
- `Uninstall.cmd`, Settings > Apps and the setup program's Remove ask an open Dashboard to close
  first, as an update does, and before removing anything check that nothing of this installation still holds its
  files. If something does - a Dashboard with unsaved Settings changes, one that would not close, or a program
  still running from the installation - they stop with nothing removed and say what to close.
- It removes the sign-in autostart value, the notification identity and the Add or remove programs
  entry only while they belong to **this** installation. A value that starts a different copy of the tool is reported and
  kept, never silently removed. The Start Menu entry is kept while the notification identity
  belongs to a different installation; if no notification identity is registered at all, the
  entry at its fixed location is removed without an ownership check. A shortcut on the Desktop goes whichever answer
  you give about keeping your data, but only while its target is inside this installation.
- It deletes only inside directories it can prove it owns. The source command requires this
  tool's provenance marker (`.owned-by-antigravity-auto-resume`) in each directory it deletes from;
  `Uninstall.cmd` requires the marker at the installation root or in `config/`, or a
  `runtime.json` that names that very directory. A directory that merely contains folders called
  `app`, `runtime`, `config` or `logs` is refused and reported, and nothing in it is deleted.
- The source command deletes only its own file names inside its own directories, so unrelated
  files there survive. `Uninstall.cmd` removes the program folders `app\` and `runtime\` whole,
  and with `-Purge` also the rest of `config\` and `logs\`.
- In Antigravity's plugins folder `Uninstall.cmd` removes only this product's own plugin folder, and nothing else of
  Antigravity's. The source command does not touch the plugin.
- None of them deletes an Antigravity conversation, an Antigravity file, a user repository or a
  parent directory itself.
  It also removes the empty folder Antigravity keeps for the plugin's data, if it is empty. While Antigravity runs
  the plugin's relay or its tools' server from the installed files, the uninstaller stops before removing the program, keeps the runtime so it can be
  run again, and asks you to close Antigravity first.

## Safety model

What it writes itself while running: its own `config/` and `logs/`, and the request and result files it exchanges
with the plugin's send relay in its own `relay\` folder (plus the bytecode cache
Python writes inside its own program folder). Turning start-at-sign-in on or off from the
settings changes the per-user Run value, and Windows keeps the notifications it shows in its
notification history. One thing it writes elsewhere, and only when asked: **Export
diagnostics...** on the Diagnostics page, and `diagnostics` on the command line, write one
redacted JSON bundle to a path you choose (ids replaced by aliases; paths, the Windows user name
and anything shaped like an e-mail address removed); it sends nothing and refuses to overwrite an
existing file. What it asks Antigravity to do: through its own plugin's send relay, send one continuation message
into one exact conversation. Installing copies the plugin's folder into Antigravity's plugins folder and writes no
setting of Antigravity's; uninstalling removes that folder. Installing also writes the entry in Add or remove programs - one per-user key under
`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall`, `AntigravityAutoResume` - and keeps a copy of the
installer's own uninstall in the installation (`uninstall\install.ps1`) for the
entry to name; uninstalling removes the entry, only while it names this installation.

Design rules enforced in code:

- **No network code.** Nothing in the recovery runtime imports a networking module, and a test
  fails if an import line in a tracked Python file under `src/` or `scripts/` names one of the
  common networking modules (`socket`, `ssl`, `http`, `urllib.request` and others), so the
  watcher opens no connection of its own. What does reach the network, and through what, is listed under [Privacy](#privacy).
- **Opens no Antigravity file for writing.** Antigravity's databases and conversation records are opened read-only,
  and none of Antigravity's settings, databases or conversation files is opened for writing. A send is asked of
  Antigravity itself, through the relay Antigravity runs.
- **Never starts Antigravity, never runs `agy` to send or start a turn, calls no private interface.** The only
  program of Antigravity's it runs is `agy usage --json`, hidden, to read the quota when a temporary stop waits for
  it; that reading starts no turn and sends no prompt. The token Antigravity gives the relay is used only to send the
  one message, and is never stored or logged.
- **Fail closed.** An unknown quota pool, an unknown reset time, no relay, a conversation that may be running a turn,
  or any ambiguity results in waiting, never in sending.
- **Checked again at the last moment.** Immediately before sending, it re-reads the record and
  checks that it is still valid and allowed, that the desktop app is running, that the conversation is fully idle, and that
  the reset time has passed. The
  reservation is one SQLite write transaction, so only one watcher can reserve a given
  interruption, and only one watcher at a time can run against the same state directory
  within a Windows session.
- **Exact conversation only.** Conversation ids are validated as canonical UUIDs and passed as separate argv
  elements. No Python code uses `shell=True`, `os.system`, `eval` or `exec`, and every Python
  subprocess gets an argument list.
- **Only what it can classify.** A failure it cannot classify is not retried, and neither is any
  category listed as never recovered under
  [What is recovered, and what is not](#what-is-recovered-and-what-is-not).
- **Values are data, not script.** Windows PowerShell runs the installer and the uninstaller. The tool's own code also
  uses it, each time with a fixed script, to raise notifications and create the Start Menu shortcut. Values such
  as a conversation title or a folder name reach those scripts as environment variables, which the
  scripts read as plain text and do not run.
- **No duplicate resume.** The interruption is durably reserved before the relay is asked to send. If the outcome of
  a send is uncertain, it is never resent: the watcher keeps
  checking for up to 24 hours whether the message arrived, and marks it resumed if it did.
- **Logs are built from codes, not from content.** Engine events are logged from a fixed message
  table as reason codes, timestamps and identifiers, with any other detail masked, so no prompt
  text, Antigravity error text or account identifier is written through it. The main log also records
  its own state directory, a path that, at the default location, contains your Windows user name.
  Tracebacks go to a separate rotating `errors.log`, which also contains local paths. The launcher
  writes its own exception messages to `logs\launcher.log`.
- **Settings are policy only.** No setting can switch off a safety property; see
  [Settings](#settings).
- **Never used:** GUI automation, mouse or keyboard simulation, OCR, screen scraping, accessibility-API
  clicking, binary patching, DLL injection, process-memory manipulation, credential extraction. The popup answers a
  screen reader's questions about its own window (Text size and screen
  readers); it asks nothing of any other window.

## Privacy

Nothing is sent to this project: there is no telemetry, analytics, crash reporting or automatic
update check, and no server of this project's to receive
them. The tool itself transmits none of your prompts, the assistant's replies, tool input or
output, file contents, account identifiers, credentials or error text anywhere. The recovery runtime (`src/`, `scripts/*.py`) imports no
networking module, and a test fails if an import line in a tracked Python file under `src/` or
`scripts/` names one of the common networking modules (`socket`, `ssl`, `http`,
`urllib.request` and others).

What this tool causes to reach the network, as far as has been checked, goes to Google, through Antigravity, and to
GitHub:

- **Google, through Antigravity.** The resumed turn runs in the desktop app under your own Antigravity
  settings and sends that conversation to Google, as any turn you start does, with the continuation message in it.
  The relay hands the message to Antigravity on this PC; it opens no connection of its own.
- **GitHub, when installing.** You download the setup program or the release archive from GitHub yourself; nothing is
  uploaded, but GitHub sees the request, as with any download. After that, the setup program and `Install.cmd`
  download nothing.
- **GitHub, when you ask.** *Check for updates* on the Diagnostics page asks github.com which
  release is newest, with one `HEAD` request that reads no page. It then reads
  GitHub's list of this repository's ten newest releases from api.github.com, with one `GET` that
  carries nothing about your machine, for a newer pre-release, which it only offers. *Install another
  version...* on the same page reads that list too, all of it, with up to twenty `GET` requests of thirty
  releases each to one more api.github.com address, when you press it and again when you confirm a
  version; then it downloads only the archive you confirmed, and its `.sha256` where no digest is pinned.
  Whether an administrator's policy is set it reads from this PC's registry, and sends nowhere. None of
  it happens unless you ask for it.

Antigravity's local data is opened read-only. Recovery decisions come from Antigravity's structured
records - the conversation summaries database and the error record of the stopped turn, with its reset time - not
from what was said in the conversation, but one read does pass over conversation content: to confirm its own message
arrived, it reads the conversation's new user turns in the conversation's own local record for its own marker. That
content is handled in memory and discarded; none of it is stored, and the main log does not record it.

Its own records live in the installation folder (by default `%USERPROFILE%\.antigravity-auto-resume\`).
Elsewhere it leaves a Start Menu shortcut, a Desktop shortcut if you asked for one, a sign-in entry, the Windows
registrations its notifications need, and its plugin folder in Antigravity's plugins folder; `Uninstall.cmd`
removes those that belong to this installation. Separately, Windows' notification history keeps
the notifications it showed, and each resumed conversation keeps the continuation message and
its marker as part of the conversation.

A Custom continuation message is stored only in the local settings file in the installation folder.
Like every continuation, though, what it says is sent into the resumed conversation, becomes part
of it and reaches Google with it, so do not write anything there you would not put in that
conversation. The interface translations are local files installed with the product; choosing or
changing a language makes no network request. [PRIVACY.md](PRIVACY.md) has the details.

## Known limitations

- Only while the Antigravity desktop app runs, with the plugin switched on, can a conversation be auto-resumed. With
  the app closed, a recovery waits.
- Windows only: it works with the Google Antigravity 2.0 desktop app, on Windows 10/11. Conversations of the `agy`
  command line are not recovered.
- Only quota stops, short rate limits, server errors and timeouts are recovered, and the temporary ones only with
  `agy` installed to read the quota. Every other failure is left alone.
- Antigravity updates are survivable but not guaranteed. A change to the records this tool reads, or to how the
  plugin's relay sends, still stops it: it refuses rather than guessing.
- If the watcher process dies in the narrow window after reserving but before the send result is known,
  that interruption is deliberately left unresumed rather than risking a duplicate.
- How a quota stop is recorded and that the relay's send lands in exactly that conversation were measured on this
  product's maintainer's PC with throwaway conversations. There the installed app recorded a real weekly stop with its
  reset, and continued that conversation once, 76 seconds after it (2026-12-21). A 5-hour stop of
  the Gemini pool was recorded with its reset too (2026-12-25). A stop of the Claude and GPT pool is recognised from the
  app's own records, and has not been seen.
- The settings panel, the tools and the skill were seen working in Antigravity Desktop 2.38.0. Antigravity asked before
  each of the four tools the model ran there, those that only read included; another version may ask differently. A
  panel that stays open reads again when you come back to it, and one in a conversation you open again reads at once; none
  changes while you look at it.
- A message handed to Antigravity cannot be taken back, so **Don't resume**, **Cancel** and **Pause** stop only what has
  not been handed over yet: a request the relay has not taken is withdrawn, and one it has taken is left to arrive.
- The notification-area popup has not been exercised with a real click on its icon in Explorer.
- No translation has been reviewed by a native speaker: tests check that each one is complete, keeps its
  placeholders and is current, and wording is not checked.

## Testing

Run the automated suite:

```powershell
$env:PYTHONPATH = 'src'
python -m unittest discover -s tests
```

These tests use fakes and temporary directories. They never contact the Antigravity app and never send a
message to any conversation, so they are safe to run anywhere and are what CI runs. CI runs every one
of them on Python 3.13, 3.14 and 3.15, each of which has to pass, and each job takes the newest release of
its line there is, so the source is always tested on the newest Python.

There is also an opt-in, read-only check against your real Antigravity. It sends no message to any conversation and
prints no path, name, id or text of what it reads; the one program it starts is `agy usage --json`, as the watcher does:

```powershell
$env:ANTIGRAVITY_AR_LIVE = '1'; $env:PYTHONPATH = 'src'; python -m unittest tests.test_integration_live
```

What a person does on a real machine is the procedure in [LIVE_ACCEPTANCE.md](LIVE_ACCEPTANCE.md). The same variable
also switches on `advanced/tests/test_integration_live.py`, which still reads a Codex home; it belongs to the advanced
edition, which is planned for v0.1.2 ([roadmap](ROADMAP.md)).

## Security

See [SECURITY.md](SECURITY.md) for the full model, the review process, and the issues that were
found and fixed. In short: the recovery runtime has no network code and reads no credentials or tokens;
it reads Antigravity's data read-only, opens none of Antigravity's files for writing, and sends only through its own
plugin's relay, which Antigravity starts and stops; what reaches Google is
Antigravity's own traffic; it fails closed; and uninstall is conservative. The shipped code downloads nothing on its
own: the only downloads are the ones you ask for - the release you install, and an update or another version from the
Dashboard - each checked before it is installed.
Release archives carry a GitHub build provenance attestation, and
[docs/VERIFY.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/VERIFY.md)
shows how to check a download yourself. Releases are built and published by separate jobs, with commit-pinned
actions and reproducible executables. Nothing
this project builds is Authenticode-signed; the bundled Python interpreter keeps the Python
Software Foundation's signature.

The engine it is built on went through three adversarial review rounds plus mutation testing, a crash-window matrix,
and a cross-process race test. Confirmed issues were fixed and covered by regression tests.

If you find a security issue, please open an issue on this repository. Do not paste
credentials, tokens, private conversation text or private repository content into a public
issue; diagnosing a problem does not need them.

## Documentation

| | |
| --- | --- |
| [docs/EDITIONS.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/EDITIONS.md) | The standard and the advanced edition: what each is, and how to choose and switch. |
| [docs/STANDARDS.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/STANDARDS.md) | Every rule the product keeps, by id, with how each is held and the tests that hold it. |
| [docs/PLUGIN.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/PLUGIN.md) | The Antigravity plugin: its send relay, skill, twenty MCP tools and settings panel, and how it is installed, switched off and removed. |
| [docs/VERIFY.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/VERIFY.md) | How to check that a downloaded archive is the one this project published, how to rebuild a release, and what those checks do and do not prove. |
| [docs/FEATURE_MATRIX.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/FEATURE_MATRIX.md) | Every capability this product claims, beside the evidence it has actually earned - what is tested through the real store and engine, what is only implemented, and what nobody has watched work. |
| [docs/LIVE_ACCEPTANCE.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/LIVE_ACCEPTANCE.md) | The acceptance a person runs on a real Windows machine against a real Antigravity before a release: each step, what a pass looks like, and what to write down. |
| [docs/COMPARISON.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/COMPARISON.md) | Other projects in this space, and every feature adopted, adapted, rejected or deferred — with the reason. |
| [docs/BRAND.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/BRAND.md) | The palette, the mark, and why each is what it is. |
| [docs/DEVELOPMENT.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/DEVELOPMENT.md) | How it was built. |
| [docs/ROADMAP.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/ROADMAP.md) | Where the project is heading, release by release: a planned direction, not a promise. |
| [CHANGELOG.md](CHANGELOG.md) | What each release changed. |
| [PRIVACY.md](PRIVACY.md) | What is read, what is stored, and what is sent anywhere. |
| [SECURITY.md](SECURITY.md) | The threat model and how to report a vulnerability. |
| [SUPPORT.md](SUPPORT.md) | Where to report each kind of problem, and what not to paste into a public issue. |
| [CONTRIBUTORS.md](CONTRIBUTORS.md) | Who built it, the tools that helped, and the people who reported, suggested and tested. |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Tests, the release build, fixture conventions, and the safety properties a change has to keep. |

## Development and credits

Built by **songyb111-gachon**, based on
[Codex Auto Resume v0.6.26](https://github.com/songyb111-gachon/codex-auto-resume-windows), whose engine,
Dashboard, notices, setup program and standards it keeps, with Antigravity's side measured and written anew.
AI development tools assisted with the work; they are tools, not human contributors or GitHub
accounts. See [CONTRIBUTORS.md](CONTRIBUTORS.md) for the full breakdown and
[docs/DEVELOPMENT.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/DEVELOPMENT.md)
for the development history.

Antigravity Auto Resume is unofficial: it is not made or endorsed by Google.

## License

MIT. See [LICENSE](../LICENSE).
