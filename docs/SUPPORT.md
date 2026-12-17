# Support

Something not working? Open an
[issue](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/issues).

Not sure it is a bug — how something works, whether a stop should be recoverable, whether
your setup is supported? Start a
[discussion](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/discussions)
instead. Either is fine, and neither is the wrong door; nothing gets closed for being asked in
the other one.

Antigravity Auto Resume is an unofficial tool, not made or endorsed by Google: report a problem
with it here, not to Google.

Please **do not** include credentials or tokens, whole private conversations, private repository
contents, or unredacted logs. Nothing in this tool needs any of that to be diagnosed, and an
issue is public.

## Before you report

Run the built-in check and paste its output. None of the checks below asks Antigravity to change
anything, and none prints conversation content. The terminal commands do print local paths, which
contain your Windows user name; redact it if you would rather not publish it.

**Start Menu → Antigravity Auto Resume** opens the window: Overview, Pending, History, Statistics,
Diagnostics and Settings. Overview shows the watcher state, the Desktop relay state and what is pending;
Diagnostics shows the product version, the Antigravity Desktop version (and where it was read), its
compatibility word and data in force, the Desktop relay state, whether the Quota CLI (`agy`) was found,
and any problem with the installed Antigravity plugin copy.
**Diagnostics → Export diagnostics...** writes one JSON file to a location you choose: the versions,
your settings, every record's state, reason and the checks it is waiting on, the content-free
journal, and the last 300 lines of each log. Conversation and interruption ids become aliases that
mean nothing outside that file, and paths, your Windows user name and e-mail-shaped text are
removed. Read it, then attach it instead of raw logs. `python src/auto_resume.py diagnostics`
writes the same file. Say in a report whether the Antigravity desktop app was running and whether
this product's plugin was on in Antigravity (Customizations > Installed, Disable on its card).
The terminal commands below are for a source checkout.

From a terminal, if you installed from source:

```bash
python src/auto_resume.py doctor
```

```bash
python src/auto_resume.py status
```

`doctor` reports Antigravity's conversation folder, the Desktop relay state and identity, the
Antigravity Desktop version (and where it was read), whether `agy` was found, the compatibility word
and data in force, whether local history is readable, the watcher lock, credit safety, the
notification action registration and sign-in autostart. An app that is closed and a missing `agy` are
said there and are no problem; a running app without its relay is. `status` adds enablement, the watcher state
and record counts.

## What to include

Whichever of these apply:

| Problem | Useful to include |
| --- | --- |
| **Install, upgrade or repair failed** | The setup window's last page (the exit code and the log) or the full `Install.cmd` output, your Windows version, and whether the Antigravity app was open |
| **A stop was recovered that should not have been** | The failure category shown in `pending` or the log line, and what you expected instead |
| **A quota stop was missed** | What Antigravity showed you, and the log lines around that time |
| **A conversation kept waiting after the reset** | Whether the Antigravity desktop app was running, and whether this product's plugin was on — see the note below |
| **Notifications not appearing** | Whether Windows shows them for other apps, and whether **Antigravity Auto Resume** appears under Settings → Notifications |
| **Window problems** | What you clicked, what happened, and your display scaling (100%, 125%, 150%…) |
| **The plugin is missing in Antigravity** | Whether the folder `%USERPROFILE%\.gemini\config\plugins\antigravity-auto-resume\` exists, and whether Antigravity lists the plugin under Customizations > Installed |

Log files are in `%USERPROFILE%\.antigravity-auto-resume\logs\` by default. They record state names, reason
codes and conversation UUIDs, not conversation content. They also contain local paths with your
Windows user name, and `errors.log` holds full tracebacks — so read before pasting, and redact
anything you would rather not publish.

## Known behaviour that is not a bug

**A conversation waits while Antigravity is closed.** The continuation is sent through this
product's plugin, whose send relay Antigravity itself starts and stops, so nothing can be sent while
the Antigravity desktop app is not running. This tool never starts Antigravity and never runs `agy`
to send or start a turn; it runs only `agy usage --json`, hidden, to read the quota.
The watcher waits until you start the app again, then continues on its own; the conversation does not
have to be open in the app's view. It also waits until that conversation is fully idle, with no turn
and no background task still running. If
you switched the plugin off in Antigravity, nothing is sent, and the window says so. This is
documented in the [README](../README.md#please-read-this-limitation-first), and the full guide has
the measurements behind it.

**An unclassified failure is never retried.** If Antigravity stopped in a way this tool cannot name,
it deliberately does nothing. That is the core design choice, not an oversight — but if you think a
stop *should* be classifiable, please report it with what Antigravity showed.

**It does not resume before the reset.** A continuation is sent only after the reset time written in
the stop itself has passed, so the turn uses the refreshed quota and never spends AI credits. With AI
credit overages on, Antigravity does not stop at all, so there is nothing to resume.

**A rate limit, server error or timeout is not continued at once, or at all without `agy`.** Such a
temporary stop is continued only after Antigravity has finished retrying it itself, after a bounded
wait, and only when a live reading of the conversation's quota (`agy usage --json`, taken at most once
every 5 minutes) shows quota left. If Antigravity's `agy` command line is not installed, or its reading
fails, temporary stops wait for you; quota stops are still continued after their reset. Errors about
AI credits or spending caps, account verification, the Terms of Service or an expired sign-in are
never continued: a person must act. Nor is a turn cut off by closing the desktop app: Antigravity
continues that one by itself at its next start.

**A recovery stopped after a few attempts.** Recovery is bounded. A usage limit has no limit on
recovery attempts; it is limited instead by the cap every recovery is under, five sends per
conversation in any 24 hours, at least 15 minutes apart. Recovery stops, by default, after three
recoveries in a row on the same conversation that were followed by neither a reply nor a completed
turn. Whatever the individual stops were, one conversation also receives at most six continuations in
total, by default, across its whole chain; reaching that cap stops the record as out of attempts,
with the reason `chain_cap`. The no-progress count and the continuations-per-task cap are settings;
the send cap and the 15 minutes are not. A send whose delivery cannot be confirmed is never repeated.
An interruption stopped by any of those counts can be given its attempts back with **Give attempts
back** on the window's History page. It can be done three times for one conversation; after that the
button goes quiet and the conversation has to be continued in Antigravity by hand.
A temporary stop also gets at most four attempts per interruption. A usage-limit recovery also stops
as failed after five relay attempts that never started a send (withdrawn, expired, or refused before
launch); an attempt whose result is uncertain is never sent again.

**Windows warns about the installer, or blocks it.** Nothing this project builds is
Authenticode-signed: not the setup program, the file most people run, not `Install.cmd` or
`Uninstall.cmd`, not the PowerShell scripts, and not the two small programs in the release -
`AntigravityAutoResumeSettings.exe` (the settings window) and `antigravity-auto-resume-mcp.exe`
(still shipped in the release because published setup scripts require the file; Antigravity does
not run it). When SmartScreen says *Windows protected your PC*, choose
**More info**, then **Run anyway**, once you have checked the file as described below. A `.cmd` file
cannot carry an embedded signature. SmartScreen may also warn when you run them from a ZIP you
downloaded and extracted with Explorer, because the extracted files keep the download's mark of
the web, and Smart App Control, where it is on, may block the unsigned programs. The process
that runs at sign-in — and the process Antigravity runs for the plugin's send relay and MCP
server — is the bundled `pythonw.exe`, which keeps the Python Software Foundation's
signature, as do `python.exe` and the interpreter's DLLs and extension modules (its two Visual
C++ runtime DLLs are signed by Microsoft). Before you allow anything, check the archive
as described in
[Verifying a release](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/VERIFY.md).

**The watcher will not start, or its state reads `unknown`.** If the log says
`named_object_squatted`, another program running with fewer rights than you created the
watcher's lock or its stop signal first. The watcher refuses to run under an object that
program controls, rather than let it fake a running watcher or stop the real one. Signing out and
back in ends every program in your session, which clears it; if it comes back, report it with those
log lines.

## Security issues

[SECURITY.md](SECURITY.md) says how to report one: privately through the repository's security advisories on GitHub,
or as an issue like any other when it is not sensitive. Read it first: it sets out what the tool is
allowed to touch, which is usually enough to tell a finding from expected behaviour.
