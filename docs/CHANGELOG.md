# Changelog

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
