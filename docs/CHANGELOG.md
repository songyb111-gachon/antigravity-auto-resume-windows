# Changelog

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
