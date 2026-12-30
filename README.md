<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-motion-dark.png">
    <img src="assets/logo-motion.png" alt="Antigravity Auto Resume" width="96">
  </picture>
</p>

<h1 align="center">Antigravity Auto Resume</h1>

<p align="center"><b>Automatically continue the exact same Google Antigravity conversation on Windows after its quota resets.</b></p>

<p align="center">
<a href="https://github.com/songyb111-gachon/antigravity-auto-resume-windows/actions/workflows/test.yml"><img src="https://github.com/songyb111-gachon/antigravity-auto-resume-windows/actions/workflows/test.yml/badge.svg" alt="tests"></a>
<a href="https://github.com/songyb111-gachon/antigravity-auto-resume-windows/releases"><img src="https://img.shields.io/github/v/release/songyb111-gachon/antigravity-auto-resume-windows?include_prereleases&label=release" alt="latest release"></a>
<a href="#install"><img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078d4" alt="platform: Windows 10/11"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green" alt="license: MIT"></a>
<a href="https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/GUIDE.md#languages"><img src="https://img.shields.io/badge/languages-22-0891b2" alt="languages: 22"></a>
</p>

<p align="center"><sub>The app speaks twenty-two languages: English · 한국어 · 日本語 · 简体中文 · 繁體中文 · Español · Deutsch · Français · Português (Brasil) · Русский · Italiano · Türkçe · Polski · Українська · Tiếng Việt · Bahasa Indonesia · العربية · עברית · فارسی · Čeština · Magyar · ไทย</sub></p>

<p align="center">
<img src="docs/images/readme-motion.png" alt="The Antigravity Auto Resume Dashboard at work, drawn by the product's own code from synthetic sample data: the Overview with two recoveries waiting; the pointer opens Pending, right-clicks a waiting conversation to open its menu and closes it, presses Retry now while the header's light shows work in progress, scrolls Why it is waiting to its last check, opens the conversation's Timeline and closes it, then opens History, Statistics and Diagnostics, opens Settings and scrolls; it changes the interface language to Korean, saves, and the window opens again in Korean, where the pointer pauses recovery and resumes it" width="750"><br>
<sub>The exact conversation, by UUID · the reset time Antigravity records · fails closed · no telemetry · unofficial: not made or endorsed by Google</sub>
</p>

Antigravity stops mid-conversation at its quota and says when the quota resets. You are asleep
when it does, and in the morning the conversation is exactly where it stopped.

**Typical use:** the Google Antigravity 2.0 desktop app on Windows, left working overnight or on a
long task, reaches its quota - the 5-hour limit or the weekly one - and should carry on in the same
conversation once the quota resets.

Antigravity Auto Resume waits for the reset time written in the stop itself, not a fixed number of
hours, checks that continuing is genuinely safe, and sends one continuation message to **that exact
conversation** through its own Antigravity plugin - found by its conversation UUID, never guessed as
"the latest", and never by typing into the Antigravity window.

It resumes only a stop it can name, by the error code Antigravity itself records: the quota stop
(after the reset time written in it), and three temporary kinds - a short rate limit, server
trouble (an unavailable or overloaded server, a 5xx) and a timeout. A temporary stop is continued
only once Antigravity has finished retrying it itself, after a bounded wait, and only when a live
reading of that conversation's quota shows quota left. Errors about AI credits or spending caps,
account verification, the Terms of Service or an expired sign-in are never continued: a person
must act, and a send could spend money.
**It deliberately does not retry everything**, and it fails closed: when unsure it waits rather
than sends, and never resends a message that may already have been delivered. Antigravity counts
Gemini models and Claude/GPT models against separate quotas; it waits for the one that stopped the
conversation, never continues it because the other one is free, and never switches its model.

Antigravity Auto Resume is an unofficial tool: it is not made or endorsed by Google.

This page is the short version. **[The full guide](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/GUIDE.md)** has everything else: every
setting, the notification, the command line, the safety model and privacy in full.

|  |  |
| --- | --- |
| **Recovers** | Antigravity quota stops - the 5-hour limit and the weekly one - once the reset time recorded in the stop has passed; and short rate limits, server errors and timeouts, once Antigravity has stopped retrying them and a live quota reading shows quota left |
| **Never touches** | AI credits and spending caps · account verification and Terms of Service actions · an expired sign-in · a turn cut off by closing the app · a conversation that is not fully idle · user cancellation · permission · approval · content policy · invalid requests · context length · anything unclassified |
| **Identity** | the exact conversation UUID only — never "the most recent one", never a title or a folder name |
| **AI credits** | never spent on its own: it sends only after the reset, so the turn uses the refreshed quota; with AI credit overages on, Antigravity does not stop, so there is nothing to resume |
| **Configure it** | the Dashboard from the Start Menu, a settings panel and tools inside Antigravity, or the command line |
| **Languages** | English · 한국어 · 日本語 · 简体中文 · 繁體中文 · Español · Deutsch · Français · Português (Brasil) · Русский · Italiano · Türkçe · Polski · Українська · Tiếng Việt · Bahasa Indonesia · العربية · עברית · فارسی · Čeština · Magyar · ไทย |
| **Privacy** | no telemetry, no analytics, no automatic update check. You download the setup program or the release archive from GitHub over HTTPS; *Check for updates* asks GitHub which release is newest, and reads its list of releases on api.github.com for a newer pre-release, only when you press it, sending nothing about your machine; *Install another version...* reads that whole list there when you open it and again when you confirm a version, and downloads only the version you confirmed. The watcher has no network code; the resumed turn and what the plugin's tools return into a conversation go out through Antigravity, as Antigravity's traffic always does, and the quota reading is Antigravity's own `agy` CLI asking Google, as the app does |

> [!IMPORTANT]
> **One honest limitation, up front.** The Antigravity desktop app has to be running, with this
> product's plugin on, for a continuation to be sent. If the app is closed when the quota resets,
> the conversation waits, and it continues on its own once you start Antigravity again.
> [Why](#please-read-this-limitation-first).

## Install

**Windows 10/11. No Python needed. No administrator rights.**

It comes in two editions, of which you install one. **Standard**, the default and the one the routes
below install, keeps every one of the project's standards - every promise on this page among them.
**Advanced** adds capabilities that each depart from at least one of those standards on purpose, every
one off until you turn it on in the Dashboard's **Advanced features** page; take the files with
`Advanced` in their name. An update stays in your edition, and installing the other one over it
switches, keeping your settings and everything waiting.
[docs/EDITIONS.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/EDITIONS.md) says what each capability does and where it stands.

### With the setup program (recommended)

Download `AntigravityAutoResume-Setup-vX.Y.Z.exe` - the link is at the top of every
[release page](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/releases/latest) - and double-click it.
A setup window installs it for your Windows account only, with nothing to unzip. Run over an older version it
shows what is new before it updates, then restarts the watcher and reopens any Dashboard you had open; run over
the same version it offers **Repair** or **Remove**. It is not code-signed: if Windows says
*Windows protected your PC*, choose **More info**, then **Run anyway**.
[docs/VERIFY.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/VERIFY.md#before-you-run-a-downloaded-setup-program)
shows how to check it first.

<p align="center"><img src="docs/images/install-motion.png" alt="The setup window installing Antigravity Auto Resume, drawn by the window's own code: the Welcome page, Next, the choices before it installs, Install, the steps of the installation one after another as the bar fills, and the finished page with the watcher running and Open the Dashboard ticked" width="450"></p>

<details>
<summary><b>From the release archive</b></summary>

1. Download `AntigravityAutoResume-vX.Y.Z-win-x64.zip` from the
   [latest release](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/releases/latest).
2. Check it before you extract it, in PowerShell, in the folder you downloaded it to:

   ```powershell
   (Get-FileHash .\AntigravityAutoResume-vX.Y.Z-win-x64.zip -Algorithm SHA256).Hash
   ```

   The value must match the `.sha256` file published beside the archive and the digest for that
   version in [`scripts/release.json`](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/scripts/release.json).
   [docs/VERIFY.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/VERIFY.md) has the full check.
3. Extract it and run `Install.cmd`.

</details>

### Either way

Every route ends at the same installation, by default in `%USERPROFILE%\.antigravity-auto-resume`.
Running any of them again upgrades or repairs it, and keeps anything already waiting to resume.
It also copies this product's plugin into Antigravity's plugins folder
(`%USERPROFILE%\.gemini\config\plugins\antigravity-auto-resume\`); Antigravity turns it on by default
and starts its send relay, and the plugin also carries a skill, twenty MCP tools and a settings panel.
It runs beside an installed Codex Auto Resume and never touches it.

## First steps

- There is nothing to set up: the recommended settings are on from the start.
- To see that it works, open **Start Menu → Antigravity Auto Resume**. Overview should say the watcher is running, and
  Diagnostics should show the Antigravity Desktop version it found and the relay as on once Antigravity is running.
  **Show me what happens**, on Diagnostics, plays a made-up recovery that touches no conversation. Nothing else shows
  until a conversation really stops at its quota.
- When a conversation stops at its quota, a notification names it, as a card beside the notification
  area (or Windows' own notification where a card must not show). Doing nothing resumes it,
  **Don't resume** cancels only that one, and **Open Dashboard** shows what is waiting.
- The notification-area icon shows what the watcher is doing; click it to see what is waiting or
  to pause recovery.
- Change anything from **Start Menu → Antigravity Auto Resume**, open the settings panel inside
  Antigravity (beside a conversation or from the plugins sidebar), or ask Antigravity ("show auto
  resume status", "open auto resume settings", "pause auto resume"). To stop every send from inside
  Antigravity, switch the plugin off there (Customizations > Installed, Disable on its card); the product then sends
  nothing and says so.

## What it looks like

The status light breathes wherever it is shown - on the card, in the Dashboard, in the panel inside
Antigravity and on the notification-area icon - and the pictures below breathe with it.

<p align="center">
<img src="docs/images/notification-card-motion.png" alt="The notification card as the product shows it, drawn by its own code from sample data: example-project, quota reached, this conversation will resume at 08:42; it stands above the right end of a taskbar, drawn plainly, over the product's icon in its notification area, breathing as the watcher does; the card fades out and, a moment later, rises in again from just above the taskbar" width="388" align="bottom">
<img src="docs/images/tray-popup-motion.png" alt="The right end of a taskbar, drawn plainly, with the product's icon in its notification area, and what it opens, drawn by the product's own code from sample data: a mouse pointer comes to the icon and rests on it, and the icon's hover card appears, waiting with the next check in a minute and a half; a click, with a ring where it lands, takes the card away and opens the popup above the taskbar: waiting, with two waiting conversations, each with its kind of interruption, when it is next checked and its Auto-resume switch, and Pause recovery and Open Dashboard buttons; its status light breathes; the pointer turns the first conversation's Auto-resume switch off and on again, then the second's, then clicks on the taskbar elsewhere, which closes the popup, and leaves" width="360" align="bottom"><br>
<sub>Left: the notification card, as the product draws it · right: what opens when you click the notification-area icon</sub>
</p>

<details>
<summary><b>The Dashboard and the icon, still</b></summary>

<p align="center">
<img src="docs/images/notification-card.png" alt="The notification card in the light theme: Antigravity Auto Resume with a cyan status light and a quota chip, the conversation example-project, the line quota reached, this conversation will resume at 08:42, the conversation's exact identifier, and the buttons Don't resume and Open Dashboard" width="388">
</p>

The Dashboard from the Start Menu, drawn from synthetic sample data (the conversations in these
pictures are examples, not anybody's work):

<img src="docs/images/dashboard-overview.png" alt="The Antigravity Auto Resume Dashboard overview: automatic recovery on, the watcher running, two recoveries waiting with the next check in a minute and a half, the last seven days' interruptions, continuations sent, recoveries and success rate, and the four most recently finished recoveries" width="680">

<img src="docs/images/dashboard-pending.png" alt="The Pending page of the Dashboard: two conversations waiting, one for the quota reset and one with a retry scheduled, each with a state chip and an Auto-resume switch, the Why it is waiting checklist for the selected conversation, and Retry now, Cancel, Timeline, Turn off for this conversation and Cancel all buttons" width="680">

<img src="docs/images/settings-window.png" alt="The Continuation message section of the Dashboard's Settings page: the continuation language, the four message styles with Standard selected, and a Preview of the message sent for a quota stop" width="680">

The settings panel inside Antigravity (folded here, it is used less than the Dashboard), rendered from the exact resource the plugin serves, not a photograph of the Antigravity window:

<img src="docs/images/settings-panel.png" alt="The Antigravity Auto Resume compact panel: a status card saying two recoveries are waiting, the two waiting conversations each with an Auto-resume switch, the interface language, the recovered failure categories, Limits and Notifications folded away, the continuation language and message style, and a Preview of the Standard message for a quota stop" width="388">

The notification-area icon, moving:

<img src="docs/images/icon-motion.png" alt="The notification-area icon's motion, drawn from the icon's own frames, on a light taskbar. From the left: watching, whose bright head breathes and then sweeps clockwise along the ring and back, at full brightness; recovering, sweeping out and back all the time; needing attention, amber, breathing slowly in its place; failed, red, sweeping out and back twice as quickly as recovering and blinking as it goes; paused, grey and still" width="360">

</details>

[The full guide](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/GUIDE.md#what-it-looks-like) shows every part in every theme and language.

## Please read this limitation first

This tool sends a continuation only while the Google Antigravity desktop app is running, with this
product's plugin on. The send goes through the plugin's send relay, which Antigravity itself starts
and stops; the relay sends exactly one message into exactly one conversation when the watcher asks,
and does nothing else. This tool never starts Antigravity, never runs `agy` to send or start a turn,
and never calls the app's private interfaces; it runs only `agy usage --json`, hidden, to read the
quota when a temporary stop waits for it. So if the app is closed when the quota resets, the conversation waits,
and it continues on its own once you start Antigravity again. The conversation does not have to be
open in the app's view, but it is sent to only when it is fully idle: no turn and no background
task still running. A send counts as
delivered only when the product's marker shows in a new user turn of that exact conversation, read
from the conversation's own local record; a send it cannot confirm is never repeated. Only desktop
app conversations are resumed: conversations of the `agy` command line are not.
[The full guide](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/GUIDE.md#please-read-this-limitation-first) has the measurements
behind it.

## Safety and privacy

It resumes only the exact conversation that stopped, by its UUID, and only for a stop it can name;
anything unclassified is left alone, and whenever it cannot be sure, it waits rather than sends. It
reads Antigravity's own local data read-only - the conversation summaries and the conversation's
step records - and never writes Antigravity's settings. The token Antigravity gives the send relay
is used only to send, never stored or logged. It never resends a message that may already have been
delivered, and it never spends AI credits on its own: a stop about credits or a spending cap is left
to you. The watcher itself has no network code and nothing is sent to this project: the resumed
turn goes out through Antigravity, and you download the release from GitHub.
[PRIVACY.md](docs/PRIVACY.md) says what is read, stored and sent, and [SECURITY.md](docs/SECURITY.md)
gives the threat model and how to report a vulnerability.

## Requirements

- Windows 10/11 and the Google Antigravity 2.0 desktop app, running, with this product's plugin on
  (Antigravity turns it on by default). Setup stops where it does not find the app; one installed in a folder of its own
  is found while it is open.
- Optional: Antigravity's `agy` command line, at its default place (`%LOCALAPPDATA%\agy\bin\agy.exe`) or on PATH. It
  is used only to read the quota (`agy usage --json`). Without it a quota stop is still continued after its reset; a
  short rate limit, server error or timeout is not, and setup and Diagnostics say so.
- No Python for either install route; the installation brings its own runtime. Python 3.13 or newer
  is needed only to run it from a source checkout.

## Uninstall

Remove it from Windows **Settings > Apps**, run the setup program again and choose **Remove**, or run
`Uninstall.cmd` from a release archive. By default your settings and pending recoveries are kept, so
reinstalling picks them up; `Uninstall.cmd -Purge` deletes them too. It removes only what it can
prove is its own: directories it can show it owns (by its provenance marker), among them its plugin
folder in Antigravity's plugins folder, and Windows registrations that belong to this installation.

## Learn more

| | |
| --- | --- |
| **[The full guide](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/GUIDE.md)** | Everything above in full, and every setting, the notification, the command line, the safety model, privacy and testing. |
| [docs/VERIFY.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/VERIFY.md) | How to check a downloaded archive is the one this project published, and how to rebuild a release. |
| [docs/FEATURE_MATRIX.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/FEATURE_MATRIX.md) | Every capability this product claims, beside the evidence it has actually earned. |
| [docs/PLUGIN.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/PLUGIN.md) | The Antigravity plugin: its send relay, skill, twenty MCP tools and settings panel, and how it is installed, switched off and removed. |
| [docs/COMPARISON.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/COMPARISON.md) | Other projects in this space, and what each does better than this one. |
| [docs/ROADMAP.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/ROADMAP.md) | Where the project is heading, release by release: a planned direction, not a promise. |
| [docs/EDITIONS.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/EDITIONS.md) | The standard and the advanced edition: what each is, what each advanced capability does and where it stands, and how to choose and switch. |
| [docs/STANDARDS.md](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/STANDARDS.md) | Every rule the product keeps, by id, with how each is held and the tests that hold it. |
| [PRIVACY.md](docs/PRIVACY.md) | What is read, what is stored, and what is sent anywhere. |
| [SECURITY.md](docs/SECURITY.md) | The threat model and how to report a vulnerability. |
| [SUPPORT.md](docs/SUPPORT.md) | Where to report each kind of problem, and what not to paste into a public issue. |
| [CONTRIBUTING.md](docs/CONTRIBUTING.md) | Tests, the release build, the safety properties a change has to keep, and [how to send a compatibility report](docs/CONTRIBUTING.md#sending-a-compatibility-report). |
| [CHANGELOG.md](docs/CHANGELOG.md) | What each release changed. |
| [CONTRIBUTORS.md](docs/CONTRIBUTORS.md) | Who built it, the tools that helped, and the people who reported, suggested and tested. |

## Credits and license

Built by **songyb111-gachon** with the assistance of AI development tools; [CONTRIBUTORS.md](docs/CONTRIBUTORS.md)
has the full breakdown. Thanks to everyone who reported a problem, suggested a feature, tested a fix or sent
one - [@WatchKitty](https://github.com/WatchKitty) among them;
[CONTRIBUTORS.md](docs/CONTRIBUTORS.md) says what each of them helped with, and the [changelog](docs/CHANGELOG.md)
names them beside the changes it led to.

Antigravity Auto Resume is based on
[Codex Auto Resume v0.6.26](https://github.com/songyb111-gachon/codex-auto-resume-windows), and the people who
helped that app have [a list of their own](docs/CONTRIBUTORS.md#people-who-helped-codex-auto-resume). Google and
Antigravity are Google's names; this project is not made or endorsed by Google.

MIT. See [LICENSE](LICENSE).
