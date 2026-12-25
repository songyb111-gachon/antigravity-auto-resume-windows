# Accepting a release on a real machine

The automated suite proves that the engine does what its tests say, against an
Antigravity-shaped SQLite and transcript home the tests build themselves. It never starts
Antigravity Desktop, never sends a continuation through the plugin relay and never watches
one arrive. Everything in this document is the other half: what a person does on a real
Windows machine, against a real Antigravity Desktop installation, before a release is
published — and what they write down afterwards, so that months later anyone can tell a
step that was performed from a step that was described.

Each step below says what it proves, exactly what to do, what a pass looks like, and what
to record. Each one ends in a single JSON file under `docs/evidence/live/`, in the schema
this document defines, and `python scripts/live_evidence.py` refuses the shapes that make
a record of a procedure indistinguishable from a record of nothing.

An empty `docs/evidence/live/` is not a pass. It means nothing has been accepted yet.

## Before you start

- **A real machine and a real Antigravity Desktop.** A Windows machine you are willing to
  install on, and Google Antigravity 2.0 Desktop signed in. A virtual machine is fine and
  is the better choice, because the last step here uninstalls the product and step 13
  installs over an existing copy. The `agy` CLI (`%LOCALAPPDATA%\agy\bin\agy.exe` or on
  `PATH`) is optional for a quota stop, which carries its own reset timestamp, and is
  required for temporary-error recovery and for manual quota checks (**Retry now** and
  **Rescan** on a waiting quota reset), which read live pool availability from
  `agy usage --json`.
- **AI-credit safety first.** Before starting any turn, open Antigravity Desktop's
  **Settings → Models & Usage → Model Credits** and confirm **Enable AI credit overages**
  is **OFF** (`Never`). This procedure must never ask you to turn AI credits to `Always`,
  to spend credits, or to manufacture a stop by editing Antigravity's files. The product
  cannot read that setting locally and protects credits by sending a quota-stop
  continuation only after the stop's own `quotaResetTimeStamp` has passed.
- **A disposable conversation.** This procedure makes the product send real messages into
  a real desktop conversation. Start a new conversation in Antigravity Desktop, do the
  whole acceptance in it, and never point any of it at work you care about.
- **The release candidate.** The archive built for the version you are accepting
  (`AntigravityAutoResume-vX.Y.Z-win-x64.zip`), its setup program
  (`AntigravityAutoResume-Setup-vX.Y.Z.exe`), and the `.sha256` files published beside
  them. The version in `plugin/plugin.json` is the version every evidence file has to
  claim, so accept a build whose manifest already says the number that is about to be
  released. Once a final release exists, step 13 upgrades from the last published final
  release (`releases/latest`); before the first final, step 13 reinstalls the candidate
  over itself or upgrades from the latest pre-release.
- **The 0.1.0 standard edition ships alone.** Additional surface and integration checks
  for 0.1.0 belong inside these steps; read
  [The 0.1.0 standard edition checklist](#the-010-standard-edition-checklist) before
  step 3.
- **Time.** One step waits for a quota reset that may be hours away, and one step cannot
  be reached at all until a real quota stop happens on your account. Both are described
  below.
- **Write each file as you finish its step**, not at the end. The whole reason this
  document exists is that evidence written from memory is a description of what should
  have happened.

Nothing here asks you to record what a conversation said. The schema has no field for a
prompt, a reply, a title, a project, a workspace, a path or a person, the validator
refuses a field that looks like one, and ids are written only as the aliases the
diagnostics export uses. A step that seems to need conversation content is a step that has
been misread: what is being accepted is that the product moved a record through the states
it claims, not what anybody was working on.

## What needs a real interruption, and what does not

Three different answers, and the difference is the honest part of this document.

**A quota stop cannot be summoned.** There is no safe way to ask Google to say you are out
of quota, and manufacturing one — editing Antigravity's SQLite databases or transcripts,
or pointing the watcher at a home we wrote ourselves — would test our reading of a file we
had just written. Never turn on AI credit overages and never edit Antigravity's files to
stage one. `interruption-detected` is accepted with `category` recorded as `usage_limit`
only when a real quota stop happened on your account. Until then, run the rest of the
acceptance on an induced transient failure (if your `agy` CLI is installed so the live
quota gate can pass) and record the quota-stop half as `blocked`, with a note. It is
better to ship a release saying the quota-stop path has not yet been watched end to end
than to ship one saying it passed because a fixture said so.

What has been measured so far (on Antigravity Desktop 2.38.0): a weekly quota stop in the
`gemini` pool writes a `step_type` 17 (`CORTEX_STEP_TYPE_ERROR_MESSAGE`) row in
`conversations\<uuid>.db` (`steps.step_payload` field 24.3 `CortexErrorDetails`: HTTP 429,
`RESOURCE_EXHAUSTED`, `ErrorInfo.reason` `QUOTA_EXHAUSTED`, and
`metadata.quotaResetTimeStamp`), with no row in `transcript_full.jsonl`, and the plugin's
passive `Stop` hook fires on it. After that stop's reset the installed 0.1.1 continued the
conversation once (Desktop 2.42.0, 2026-12-21), read afterwards in its records. A 5-hour stop
of the `gemini` pool writes the same record, its reset the 5-hour window's (Desktop 2.42.0,
2026-12-25). A `claude_gpt`-pool quota stop is **not yet measured on a live Desktop**. If you hit one during
acceptance, record the `pool` and note the window (5-hour vs weekly) and whether the hook
fired in `interruption-detected`'s `note`.

**A transient interruption can be induced, with two Antigravity limits to know up front.**
Start a turn in the disposable conversation and take the network away while it is running
— flight mode, or disabling the adapter — long enough for Antigravity Desktop's own
in-process retries to give up and write a `step_type` 17 error step, then restore the
network. Do **not** quit Antigravity Desktop mid-turn to simulate a failure: on Desktop
2.38.0 the language server resumes a cut-off turn by itself at the next start, so the
engine intentionally refuses cut-off turns and never sends into them. What category the
watcher gives the induced failure is part of the evidence rather than something to assume:
the Antigravity classifier recovers `server_5xx` (HTTP 5xx, gRPC 13/14, or capacity
exhaustion), `rate_limit_transient` (429/gRPC 8 with `RATE_LIMIT_EXCEEDED`, or bare gRPC
8), and `timeout` (gRPC 4 `DEADLINE_EXCEEDED`); any error code outside that table
classifies as `unknown` and is refused, which is a pass for the engine and a `blocked` for
every step downstream of it. Continuing a temporary error also requires `agy usage --json`
to report quota remaining in that conversation's pool (`gemini` or `claude_gpt`); without
`agy` installed, a temporary error stays waiting (`usage_unknown`) and sends nothing.

**Everything else needs no interruption at all**, or needs only the record the induced
failure produced. Install, the watcher and its icon, the Dashboard, cancel, retry now,
giving attempts back, pause and resume, the upgrade path, repair and uninstall are all
reachable in one sitting. Giving attempts back needs a record that has used up its budget,
which is why **Attempts per interruption** is set to 1 before the failure is induced.

## The steps at a glance

| Step | What it proves | `observed` must record | Needs a real interruption |
| --- | --- | --- | --- |
| `install-verify` | The archive is the one this project published, checked before anything is extracted | `archive_sha256_matches_published`, `archive_sha256_matches_pin`, `attestation` | No |
| `install-run` | Installing ends at one installation, with the Antigravity plugin installed and its relay reachable | `route`, `setup_exit_code`, `install_root`, `plugin_installed`, `relay_reachable` | No |
| `watcher-starts` | A watcher is running and says so where you can see it | `watcher_running`, `tray_icon_present`, `tooltip_reports` | No |
| `interruption-detected` | A real failure is seen, classified with its quota pool and scheduled | `category`, `code`, `pool`, `thread`, `record` | Yes |
| `continuation-exact-thread` | The relay sent the continuation to that conversation alone and the marker proved delivery | `thread`, `record`, `relay_outcome`, `marker_confirmed`, `other_threads_touched` | Yes |
| `follows-its-turn` | The engine watched the turn its own continuation started | `record`, `marker_matched_turns`, `turn_status`, `code` | Yes |
| `outcome-recorded` | The outcome is read from that turn and written down | `record`, `code`, `outcome_at_recorded` | Yes |
| `dashboard-shows-it` | The window shows that record in the same words everything else uses | `pages_seen`, `code_shown`, `agrees_with_command_line` | Yes |
| `cancel` | Cancel stops one task and is honest that an accepted relay send cannot be taken back | `code_before`, `code_after`, `relay_request`, `confirmation_named_the_conversation` | Yes |
| `retry-now` | Retry now is a re-check and never a send | `code_before`, `code_after`, `continuation_sent` | Yes |
| `give-attempts-back` | Giving attempts back is explicit, limited, and sends nothing | `code_before`, `code_after`, `budget_resets`, `continuation_sent` | Yes |
| `pause-resume` | Pause holds waiting recoveries without sending; resume picks them up again | `code_while_paused`, `overlay_while_paused`, `code_after_resume`, `continuation_sent_while_paused` | Yes |
| `upgrade-keeps-decisions` | An upgrade repairs registrations and decides nothing | `paused_before`, `paused_after`, `startup_entry_before`, `startup_entry_after` | No |
| `repair` | Repair says which of five things happened and changes no decision | `outcome`, `paused_unchanged`, `startup_entry_unchanged` | No |
| `uninstall` | Uninstall removes what it owns (including the Antigravity plugin) and keeps what it cannot prove is its | `route`, `watcher_stopped`, `startup_entry`, `plugin_removed`, `state_kept` | No |

The nine steps that say **Yes** can share a detected interruption while its state allows it.
Induce one transient failure with **Attempts per interruption** at 1 and it carries
`interruption-detected` through `pause-resume`; induce a second when a step consumes the
first, which `cancel` does.

## The evidence schema

One file per step, UTF-8 JSON, under `docs/evidence/live/`. Name it after the step —
`docs/evidence/live/cancel.json` — or add a suffix when a step is recorded more than
once; the `step` field is what counts, not the file name. `README.md` is skipped, and a
file whose name begins with `example` is read as an example of the shape and counts
towards nothing.

| Field | Required | What it holds |
| --- | --- | --- |
| `format` | Yes | `antigravity-auto-resume-live-acceptance/1` |
| `step` | Yes | One of the step ids in the table above |
| `verdict` | Yes | `pass`, `fail` or `blocked` |
| `recorded_at` | Yes | ISO-8601 date, or date and time with an offset |
| `product_version` | Yes | The version in `plugin/plugin.json`, which must be the version being accepted |
| `antigravity_version` | Yes | The Antigravity Desktop file version (three or four numbers, e.g. `2.38.0`), as shown in Antigravity Desktop and on the Dashboard's Diagnostics page |
| `windows_build` | Yes | The Windows build, as `winver` or `[System.Environment]::OSVersion.Version` gives it |
| `agy_version` | No | What `agy --version` printed, where `agy` was installed and used for the step |
| `observed` | Yes | An object of machine values: what was seen, in the product's own vocabulary |
| `note` | Only when the verdict is not `pass` | What happened instead, or what could not be reached |

The rules the validator enforces, and why each one is there:

- **A `pass` records the values its step names.** Every key in that step's row of the
  table above has to be present and not null. A pass that records nothing is a
  formality, and a formality in a file is worse than an empty directory, because it
  looks like an answer.
- **Ids are aliases.** `thread` and `record` take the shape `diagnostics.py` writes —
  `thread-1a2b3c4d`, `record-9f8e7d6c` — and a raw UUID anywhere in the file (including
  Antigravity conversation UUIDs and `<uuid>-<step>` error ids) is refused. Export
  diagnostics on the Diagnostics page, or run `auto_resume diagnostics`, and copy the
  aliases from that bundle: they hold together inside one bundle, which is what lets a
  reader follow one recovery through several evidence files written from it.
- **No paths, no addresses, no names.** Where something is installed is recorded as
  `default` or `custom`. Any Windows drive path, UNC path, tilde path or bare backslash
  fragment is refused. There is no field for who ran the acceptance; a procedure is
  accepted by a machine and a version, not by a person's name in a public file.
- **Times are text.** ISO-8601, never an epoch — partly because a reader should not have
  to convert one, and partly because a long run of digits is exactly what a leaked id
  looks like.
- **Digests and markers are recorded as whether they matched**, not as themselves. A
  SHA-256, an interruption id, a relay request id and a delivery marker's hex token are
  all long hexadecimal runs, and no rule can tell them apart by looking.
- **Codes come from the product.** `code`, `code_before`, `code_after`, `code_shown`,
  `code_while_paused` and `code_after_resume` are public codes; `category` is a failure
  category; `pool` is a quota pool (`gemini`, `claude_gpt`, `unknown`); `relay_outcome` is
  a relay/send outcome (`accepted`, `withdrawn`, `expired`, `refused:*`, `unknown`);
  `turn_status` is a turn status; `overlay_while_paused` is an overlay. The validator
  reads every vocabulary out of the product, so a value renamed in code stops validating
  here rather than quietly meaning nothing.
- **A `fail` or a `blocked` needs a note.** A step that did not pass is only useful if it
  says what happened instead, or which part of it could not be reached.

An example of the shape, which records nothing that happened, is at
[`evidence/live/example.json`](evidence/live/example.json).

## The validator

```powershell
python scripts/live_evidence.py
```

It reads every file in `docs/evidence/live/` and exits

- **0** when every step has evidence and every verdict is `pass`;
- **1** when something was refused — it prints each refusal as a sentence naming the file
  and what is wrong;
- **2** when nothing is wrong and this is still not a pass: the directory is empty, a step
  has no evidence yet, or a verdict is `fail` or `blocked`.

Exit 2 is deliberately not exit 0 and deliberately not exit 1. A caller that reads an
empty directory as success says a release passed a procedure nobody ran; one that reads
it as failure says somebody ran it badly. Neither is what happened.

What the validator cannot do is check that any of this took place. It was not there. It
checks that a file is shaped like evidence, written in the product's own vocabulary, free
of anything that should never be committed, and not contradicted by another file. The
verdict is yours.

## The steps

### 1. The archive is the one this project published — `install-verify`

**Proves.** That what you are about to run is the published build, checked before it is
extracted, which is the only moment the check is worth anything.

**Do.** Download `AntigravityAutoResume-vX.Y.Z-win-x64.zip` and the `.sha256` beside it
(and `AntigravityAutoResume-Setup-vX.Y.Z.exe` with its `.sha256` if you install through
the setup program). Do not extract or run either yet. Follow [`VERIFY.md`](VERIFY.md):
hash the archive, compare it with the `.sha256`, compare it with the digest pinned for
that version in `scripts/release.json` on `main`, and — with the GitHub CLI — verify the
build attestation with `--signer-workflow` and `--source-ref`, because without them any
workflow run in the repository is accepted.

**A pass.** Every comparison you made agreed. A pre-release or a version published minutes
ago has no `release.json` pin; record that as `"not-published-yet"` rather than as a
match, because a pin that does not exist is not a check that passed.

**Record.** `archive_sha256_matches_published` and `archive_sha256_matches_pin` as `true`,
`false` or `"not-published-yet"`; `attestation` as `"verified"`, `"absent"` or
`"failed"`. Never the digest itself.

### 2. Installing ends at one installation — `install-run`

**Proves.** That the archive installs, renders and copies the Antigravity plugin from the
files it carries without editing Antigravity's `config.json`, starts its send-relay
sidecar under Antigravity Desktop, and leaves one installation behind.

**Do.** Run the setup program, `AntigravityAutoResume-Setup-vX.Y.Z.exe`, or extract the
archive and run `Install.cmd`. Let it finish. Then open Antigravity Desktop, check
**Customizations → Installed** to confirm **Antigravity Auto Resume** is listed and
enabled at the version being accepted, and open **Start Menu → Antigravity Auto Resume →
Diagnostics** (or run `auto_resume compat`) to confirm the Desktop relay reads
`on and reachable` and the Antigravity Desktop version matches your installed app.

**A pass.** Setup ended with exit code 0, the installation is in one place — by default
`%USERPROFILE%\.antigravity-auto-resume` — the Antigravity plugin is installed in
`%USERPROFILE%\.gemini\config\plugins\antigravity-auto-resume` and enabled in Antigravity
Desktop, and the Desktop relay heartbeat is fresh (`on and reachable`). An exit code of 2
means everything asked for was done but a running watcher could not be confirmed; that is
its own answer and is not a pass for this step, so record it and carry on to the next one,
which looks at the watcher directly.

**Record.** `route` as `"setup"`, `"Install.cmd"` or `"bootstrap"`; `setup_exit_code` (0
for a pass); `install_root` as `"default"` or `"custom"`; `plugin_installed` (`true` for a
pass); `relay_reachable` (`true` for a pass).

### 3. A watcher is running, and says so where you can see it — `watcher-starts`

**Proves.** That the watcher starts, that the notification-area icon belongs to the
watcher process itself rather than to a claim about it, and that its tooltip reports the
four things it promises.

**Do.** Open **Start Menu → Antigravity Auto Resume**; the Overview says whether a watcher
is running. Find the icon in the notification area, hover for the tooltip, and right-click
it for its menu. A single left click opens the small popup window, which is checked under
[The 0.1.0 standard edition checklist](#the-010-standard-edition-checklist). Then stop the
watcher from that menu and watch the icon disappear; start it again from the window.

**A pass.** The icon is there while a watcher runs and gone once it is stopped — that is
the property worth checking, because an icon that survives its watcher is an icon that
lies. The tooltip says whether recovery is paused, how many recoveries are waiting, how
many are running, and how long until the next check. The countdown reaching zero means the
watcher looks again, and nothing else.

**Record.** `watcher_running`; `tray_icon_present`; `tooltip_reports` as the list of what
the tooltip actually named, from `"paused"`, `"waiting"`, `"running"` and `"next_check"`.

### 4. A real failure is seen, classified and scheduled — `interruption-detected`

**Proves.** That a real interrupted turn, written by Antigravity Desktop and not by us, is
detected from `conversations\<uuid>.db` (`steps.step_payload` field 24.3
`CortexErrorDetails`), given a category and quota pool, and scheduled — and that the
notification names this product rather than whatever process raised it.

**Do.** First confirm **Enable AI credit overages** is OFF (`Never`) in Antigravity
Desktop. Then set **Attempts per interruption** to 1 on the Settings page, so the record
this produces reaches its budget in one continuation; that setting accepts 1 to 20, and
**Continuations per task** — 1 to 10, six by default — is the separate cap on a whole
chain. In the same visit, make the continuation-message checks under
[The 0.1.0 standard edition checklist](#the-010-standard-edition-checklist), and leave
**Message style** on the style you mean to accept with — Standard, the default, unless you
are accepting a Custom message on purpose. Then, in the disposable conversation, start a
turn that will run for a while and take the network away until Antigravity Desktop stops
with an error step (do not quit Antigravity Desktop mid-turn). Put the network back. Watch
the Pending page, or run `auto_resume pending`.

If a real quota stop has happened on your account instead, that is the stronger evidence
and this is the step to record it in: everything else follows the same path, and the
engine waits until the stop's own `quotaResetTimeStamp` has passed before sending.

**A pass.** A recoverable record appears with a category the engine chose from
Antigravity's `CortexErrorDetails` (`usage_limit`, `server_5xx`, `rate_limit_transient`,
or `timeout`), the quota pool of the stopped model (`gemini` or `claude_gpt`), and a
public code that says what it is waiting for. An `unknown` or terminal failure (including
credits/spend, verification/ToS, sign-in, or a turn cut off by quitting the app) is
correctly excluded from registration and retrying, so it produces no Pending row. In that
case record this step and its downstream steps as `blocked`, with the observed
classification and a note that no recoverable record was registered. Do not invent a
record alias for an excluded failure.

**Record.** `category` (a failure category — `usage_limit`, a transient one, a terminal
one or `unknown`); `code` (the public code shown); `pool` (`gemini`, `claude_gpt` or
`unknown`); `thread` and `record` as aliases from a diagnostics export; say in the step's
`note` whether you saw the toast, and for a real quota stop note whether it was a 5-hour
or weekly limit and whether the passive `Stop` hook fired (both still unmeasured in live
Desktop).

### 5. The continuation reached that conversation and no other — `continuation-exact-thread`

**Proves.** The guarantee the whole product rests on: a conversation is identified by its
exact UUID, the plugin relay sends `agentapi send-message --as-user` without `--model`
into that conversation alone, and delivery counts only when the marker appears verbatim in
`transcript_full.jsonl`.

**Do.** Leave Antigravity Desktop running with the plugin relay reachable (the disposable
conversation does not have to stay open in the app's view, though it may be; Desktop must
be running) and let the schedule come round — for a quota stop, after the stop's own reset
time has passed; for a temporary error, after `agy usage --json` confirms quota remaining
in that pool. Watch the record move through `submitted`. Then look in Antigravity Desktop:
the continuation appears in that conversation on its own model, ending with
`[antigravity-auto-resume:<16 hex>]`. Look at any other conversation in the sidebar and
confirm nothing arrived there.

**A pass.** The relay accepted the request (`accepted`), the marker appeared verbatim in a
new `USER_INPUT` (`USER_EXPLICIT`) row of that conversation's `transcript_full.jsonl`
(confirmed by the record correlating to that turn, never by the relay receipt alone), and
no other conversation received anything. If the relay returned `withdrawn`, `expired`,
`refused:*` or `unknown`, record that outcome and mark the step `fail` or `blocked`.

**Record.** `thread` and `record` as aliases; `relay_outcome` (`"accepted"` for a pass, or
`"withdrawn"`, `"expired"`, `"refused:<reason>"`, `"unknown"` when it did not pass);
`marker_confirmed` (`true` for a pass); `other_threads_touched` (0 for a pass). Never
record the marker's hex digits themselves.

### 6. The engine watched the turn its own continuation started — `follows-its-turn`

**Proves.** That the engine does not read the conversation for signs that a recovery
worked: each continuation carries `[antigravity-auto-resume:<16 hex>]` built from the
interruption's own id, the turn it started is the `transcript_full.jsonl` slice holding
that marker (verified against `conversations\<uuid>.db` step order), and the outcome is
read from that turn and no other.

**Do.** While the continuation runs, start a turn of your own in the same conversation —
type something ordinary and send it. That is the exact situation a naive reader gets
wrong: a turn you started could be read as the recovery working. Then export diagnostics
and read the record's `turn_started_at` and `recovery_turn_status`, or run
`auto_resume pending` and read the state beside the code.

**A pass.** The record names one turn, and it is the turn its own continuation started —
not yours. The window shows `turn_running` and then `turn_finishing`; your turn changes
neither. If a person's turn arrived first and the engine calls the record `handed_over`
without a marker-matched recovery turn, that is correct conservative behavior but does
not prove correlation. Record this step as `blocked`, including the observed zero
matches; do not record one match merely to satisfy a pass.

**Record.** `record` as an alias; `marker_matched_turns` as the number of turns the marker
matched (1); `turn_status` (a turn status — `inProgress`, `completed`, `failed`,
`interrupted` or `other`); `code`.

### 7. The outcome is read from that turn and written down — `outcome-recorded`

**Proves.** That the record reaches one of the outcomes the engine defines, that the
outcome is stored with a time, and that an outcome which could not be established is
called unverified rather than success.

**Do.** Let the recovery turn finish. Read the record on the History page and in a
diagnostics export.

**A pass.** The public code is one of `recovered`, `no_progress`, `handed_over`,
`recovery_failed`, `stopped_by_user` or `outcome_unverified`, an outcome time is stored,
and the History row says the same thing as the export. `outcome_unverified` is a pass for
this step: it is the product declining to guess.

**Record.** `record` as an alias; `code`; `outcome_at_recorded` as `true` when an outcome
time is stored; the reason, when the record shows one, in the `note`.

### 8. The window shows it, in the same words — `dashboard-shows-it`

**Proves.** That the Dashboard reads the same control layer as everything else and
agrees about a stable record — and that a part which cannot be read is shown as
unreadable rather than as empty. Snapshots taken at different times can differ while
a recovery changes state.

**Do.** Open the window and visit Overview, Pending, History, Statistics and Diagnostics.
Find the record from the steps above on History, open its Timeline, and compare its code
with `auto_resume pending --all` in a terminal. On Diagnostics, also check the Desktop
compatibility card under
[The 0.1.0 standard edition checklist](#the-010-standard-edition-checklist). Then, with
the window open, stop the watcher and look at the pages again.

**A pass.** The same code in the window and on the command line. The Timeline shows the
chain in the same words the lists use. Stopping the watcher leaves the local store
readable: existing records remain visible and the watcher is shown as stopped. Only
an actual read failure should be shown as unreadable; an empty readable list is empty.

**Record.** `pages_seen` as the list of pages you opened; `code_shown`;
`agrees_with_command_line` as `true` or `false`.

### 9. Cancel stops one task and everything that continues it — `cancel`

**Proves.** That cancelling reduces automation immediately, that it names the conversation
it is about, and that it is honest that Antigravity has no external queue to take an
already-accepted send back from.

**Do.** Induce a second interruption (step 4 again) so there is something waiting, and
cancel it from the Pending page while it is still waiting. Read the confirmation before
you accept it. Then check the record on History.

**A pass.** The confirmation names the conversation it is about — the lists refresh every
five seconds, so a confirmation that named nothing could be answered about a record that
had moved underneath it. A record cancelled before dispatch becomes `cancelled` with no
relay request sent (`not-sent`). Because Antigravity has no external queue table, only an
unclaimed relay drop file can be withdrawn (`withdrawn`); if a send was already accepted
by Antigravity, the confirmation states that a continuation already running in Antigravity
is not stopped (`already-running`).

**Record.** `code_before`; `code_after` (`cancelled`); `relay_request` as `"not-sent"`,
`"withdrawn"` or `"already-running"`; `confirmation_named_the_conversation`.

### 10. Retry now is a re-check — `retry-now`

**Proves.** That Retry now brings the schedule forward, wakes the watcher and, on a
recovery waiting for a quota reset, asks the watcher to read quota once through
`agy usage --json`, and does nothing else: it does not send, does not skip the live-relay
and idle-conversation requirement, does not open a usage window and does not skip
revalidation.

**Do.** On a waiting record, press **Retry now** and read the note the page shows
afterwards. The button is offered only where it can do something — not on a recovery of
another kind whose schedule is still ahead, not while recovery is paused, not on a
conversation that is switched off, and not on a held or postponed one; on a quota stop
whose reset is still ahead it asks the watcher to read quota once; confirm it is disabled
in one of those situations too.

**A pass.** The check happens at once and the record either moves on or goes back to
waiting for the same reason. Nothing is sent because the button was pressed.

**Record.** `code_before`; `code_after`; `continuation_sent` as `false`; and in the `note`
a short machine value describing where you found the button disabled, such as
`"disabled-while-paused"`.

### 11. Giving attempts back is explicit, limited, and not a send — `give-attempts-back`

**Proves.** That an exhausted recovery re-enters the wait its kind of failure needs rather
than being sent again, that it does not switch a conversation back on, and that it stops
after three.

**Do.** With **Attempts per interruption** at 1, let a record reach `exhausted`. Turn that
conversation off with **Turn off for this conversation**, then press **Give attempts back**
on History and read what it says. A successful reset changes `exhausted` to a waiting
state, so the button becomes disabled immediately; repeatedly clicking it cannot test
the three-reset limit. That limit requires additional genuine failures and exhaustion
in the same recovery chain, with the conversation explicitly re-enabled between runs.
After the third reset, let the same chain genuinely exhaust again and verify a fourth
reset is refused. Never edit state or fabricate failures to arrange this. If those
conditions cannot be reached, record the step as `blocked` with the reset count actually
observed, even if its first-reset behavior worked.

**A pass.** The record re-enters waiting and every check runs again from the top. Because
the conversation is off, the message says so and says that nothing will run until you
switch it on. After three resets for one task the button is disabled and a note says to
continue that task in Antigravity yourself.

**Record.** `code_before` (`exhausted`); `code_after` (the waiting code it re-entered);
`budget_resets` as the number of resets the record had used when the button went quiet
(3); `continuation_sent` as `false`; and in the `note` whether the message said
the conversation was switched off.

### 12. Pause holds waiting recoveries, and resume picks up again — `pause-resume`

**Proves.** That pausing stops the watcher from dropping any new relay request, that a
paused waiting record says it is paused rather than having its state rewritten, and that
resuming brings it back into the ordinary schedule.

**Do.** With a record waiting, pause recovery (from the notification-area menu or the
Dashboard) and let at least one check interval pass while confirming nothing is sent.
Because Antigravity has no external queue table, pausing cannot take back a continuation
that the relay has already handed to Antigravity; it blocks any pending send at the launch
guard (`refused:consent`) before a relay request file is written. Then resume recovery and
watch the same record be picked up at the next check.

**A pass.** The waiting record keeps its code and carries the `paused` overlay beside it
rather than having its state rewritten — a sent record is never shown as paused, because
that would be a promise nothing can keep. Nothing is sent while paused. After resuming,
the record is checked again on the next tick.

**Record.** `code_while_paused`; `overlay_while_paused` (`paused`); `code_after_resume`;
`continuation_sent_while_paused` as `false`.

### 13. An upgrade repairs; it does not decide — `upgrade-keeps-decisions`

**Proves.** That reinstalling or upgrading over an existing installation preserves a pause
the owner chose, a sign-in entry the owner removed, and every saved setting.

**Do.** Pause recovery, and turn off start-at-sign-in on the Settings page. Confirm the
Run value is gone (`Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run`).
Then install the candidate archive or setup program over the installation — over the last
published final release (`releases/latest`) once one exists, or over the current copy /
pre-release before the first final — and look again. Read Settings afterwards:
**Interface language**, **Theme**, **Message style** and any Custom message should be what
they were before the upgrade; put anything else in the note.

**A pass.** Recovery is still paused after the upgrade, and no sign-in entry was added.
An entry that is already this installation's is re-registered, which repairs its path
after the runtime moves; that is not the same as adding one.

**Record.** `paused_before` and `paused_after` as booleans; `startup_entry_before` and
`startup_entry_after` as `"ours"`, `"other"` or `"absent"`.

### 14. Repair says which of five things happened — `repair`

**Proves.** That **Repair installation** re-registers what is broken, reports one of five
outcomes rather than a shrug, and changes no decision.

**Do.** On the Diagnostics page, press **Repair installation** and read what it reports.
Check the pause switch and the sign-in entry afterwards.

**A pass.** It reports exactly one of: it finished (`done`); it is still working
(`running`); another installation or repair is already running (`busy`); this installation
is missing the files setup is made of (`incomplete`); or it failed (`failed`). The pause
switch and the sign-in entry are what they were before.

**Record.** `outcome` as `"done"`, `"running"`, `"busy"`, `"incomplete"` or `"failed"`;
`paused_unchanged`; `startup_entry_unchanged`.

### 15. Uninstall removes what it owns — `uninstall`

**Proves.** That uninstall stops the watcher first, removes the Antigravity plugin folder
and only what it can prove is its own, and keeps settings and pending recoveries unless
asked to delete them. Do this last: after it, the earlier steps need an installation
again.

**Do.** Uninstall through **Settings → Apps**, the setup program's **Remove**, or
`Uninstall.cmd` from the release archive. If Antigravity Desktop still holds the plugin
files open, confirm the uninstaller asks you to close Antigravity rather than deleting
part way, then close Antigravity and run uninstall again. Watch the notification-area icon
go. Afterwards, check the Run value, the Start Menu entry,
`%USERPROFILE%\.gemini\config\plugins\antigravity-auto-resume`, and whether `config/`
survived. If you have time for the refusal as well, point the installation home at a
directory that merely contains folders called `app`, `runtime`, `config` and `logs` and
confirm it is refused and reported rather than deleted.

**A pass.** The watcher was asked to stop and stopped — if it cannot be confirmed stopped,
uninstall aborts before removing anything, which is also a pass and is recorded as such.
The sign-in entry is removed only while it is this installation's; one that starts another
copy is reported and kept. The Antigravity plugin folder is removed, and settings and
pending recoveries survive a plain uninstall.

**Record.** `route` as `"apps"` (Settings > Apps), `"setup"` (the setup program's Remove),
`"Uninstall.cmd"` or `"source"`; `watcher_stopped`; `startup_entry` as `"removed"`,
`"kept-not-ours"` or `"absent"`; `plugin_removed`; `state_kept`; and in the `note` the
number of directories it refused to delete from and anything Antigravity left behind
outside the deleted plugin folder (still unmeasured when deleted outside Customizations).

## The 0.1.0 standard edition checklist

The 0.1.0 release ships the standard edition only. The checks below cover the standard
edition's surfaces and Antigravity-specific integrations that do not have steps of their
own; the validator knows none of them — an `observed` key a step does not list is refused
— so write each result as a short sentence of plain machine words in the `note` of the
step named beside it (a `pass` may carry a note), or in the Result column here with the
date, the Antigravity Desktop version and the Windows build. Until a check is run its
result says *not run*; one that could not be reached honestly says *not reached* and why.

Everything above still holds. Use only the disposable conversation with AI credit overages
OFF (`Never`). Do not manufacture a quota stop, and do not edit Antigravity's databases or
this product's state to reach a situation; where one cannot be reached honestly, write
that it was not seen. Click and type yourself — none of this may be driven by UI
automation — and write down no text a conversation contained, no Custom message you typed,
and no screenshot.

| Check | Do it during | Where it is written | Result |
| --- | --- | --- | --- |
| A real recovery, end to end, on 0.1.0 | Steps 4 to 7 | `interruption-detected` to `outcome-recorded` | not run |
| The settings panel, the tools and the skill inside Antigravity | Step 2 | `install-run` | not run |
| Whether Antigravity asks you before a tool that changes something runs | Step 2 | `install-run` | not run |
| Interface language, and that it survives a restart | Step 3 | `watcher-starts` | not run |
| The notification-area popup | Step 3 | `watcher-starts` | not run |
| Continuation message styles, Preview, and Custom refusal/fallback | Step 4 | `interruption-detected` | not run |
| A notification's Open Dashboard, and the kind of interruption it names | Step 4 | `interruption-detected` | not run |
| The continuation that arrived is the one Preview showed | Step 5 | `continuation-exact-thread` | not run |
| Header activity states and Reduce motion | Step 8 | `dashboard-shows-it` | not run |
| Desktop compatibility card and refresh | Step 8 | `dashboard-shows-it` | not run |
| The window's own dialog, scroll bars, and stale-click refusal | Step 9 | `cancel` | not run |
| Pending's Auto-resume switch and Rescan | Step 10 | `retry-now` | not run |
| Cancel all | After step 12 | `upgrade-keeps-decisions` | not run |
| Updating an installed copy through Check for updates | After the next release is published | This table | not run |

**A real recovery — steps 4 to 7, noted in `interruption-detected` to `outcome-recorded`.**
A real interruption on the release being accepted — a real quota stop on your account, or
an induced transient failure with `agy` installed — detected with its pool (`gemini` or
`claude_gpt`), continued through the Antigravity plugin relay into that conversation alone
without passing `--model`, ending in `[antigravity-auto-resume:` and sixteen hexadecimal
digits, followed to the turn its own continuation started, and given an outcome. *A pass:*
the four steps pass and no credit overage was spent.

**The settings panel, the tools and the skill inside Antigravity — step 2, noted in
`install-run`.** Nothing of this has been seen on a real Desktop: the plugin was written from
Antigravity's documentation, and only a throwaway probe plugin was ever opened there. With
the plugin installed and switched on (Customizations > Installed), start Antigravity and open
the disposable conversation. Open the panel from the left sidebar as a full page, and
beside the conversation. Ask in the conversation to "show auto resume status", then to
"open auto resume settings". Change Antigravity's theme between light and dark with the panel
open. Then switch the plugin off and on again on its card. *A pass:* both places open the
panel with no model turn; the status the conversation gives and the panel agree with the
Dashboard; the panel follows the theme change; with the plugin off the panel and tools are
gone and the Dashboard says nothing is sent, and with it on again they come back. Note which
of the two places opened, the Desktop version, and anything that did not appear.

**Whether Antigravity asks you before a tool that changes something runs — step 2, noted in
`install-run`.** In the same conversation ask it to "pause auto resume", then to "turn auto
resume back on" (a tool carrying MCP's `destructiveHint`). This takes one short turn, which
draws on the quota and never on AI credits, so check again that AI credit overages are OFF.
*A pass:* you write down whether Antigravity asked you first for each of the two, and what it
showed; either answer is a result. Leave recovery turned on at the end.

**Interface language — step 3, noted in `watcher-starts`.** If
`ANTIGRAVITY_AUTO_RESUME_LANG` is set in your environment it overrides the setting, so
remove it first. On **Settings → General**, set **Interface language** to a language
Windows is not using and save; the window closes and opens again by itself, in that
language and on the same section. Open the popup, and hover over the icon. Then stop the
watcher from the menu, start it again from the window, and sign out and back in. Set it
back to **System** at the end. *A pass:* the window reopened once, in the chosen language,
everything opened after the change speaks it, the choice is still there after the watcher
restart and the sign-in, and **System** brings back the first language Windows lists.

**The notification-area popup — step 3, noted in `watcher-starts`.** Click the icon once:
a small window opens beside it. Click the icon again: it closes. Open it and click
somewhere else: it closes, and that click does not reopen it. Open it and press Esc: it
closes. Press its **Open Dashboard**. Then, with the watcher running, restart Windows
Explorer from Task Manager. *A pass:* each of those behaves as described, **Open
Dashboard** opens the window and changes nothing, and the icon comes back by itself after
Explorer restarts and still opens the popup on one click.

**Continuation message styles, Preview, and Custom message — step 4, noted in
`interruption-detected`.** On **Settings → Continuation message**, choose **Minimal**,
then **Standard**, then **Detailed**, and for each one open **Preview** for a usage limit
and for one transient kind, without saving. Leave the page without saving and open it
again. Then choose **Custom**, type a short, neutral sentence containing `{reason}` and
save it; replace `{reason}` with `{title}` and save again; set **Use the message for** to
**Each kind of interruption separately**, leave one kind empty and preview that kind, then
clear the global message too and preview again. *A pass:* Preview changes with each
unsaved choice and says the watcher adds one line after the text; leaving without saving
keeps the stored style; `{reason}` saves and fills in; `{title}` is refused by name,
*Not saved*, keeping the first; Preview falls back to the global message then Standard.
Note the outcomes, never the words. Restore the style you are accepting with before
inducing the failure.

**A notification's Open Dashboard — step 4, noted in `interruption-detected`.** When the
interruption's notification appears, read it without pressing **Don't retry** or **Don't
resume**. Press **Open Dashboard**. *A pass:* a transient interruption's notification
names the kind of interruption, and the button opens the Dashboard on the Pending page
with the record still waiting and nothing cancelled. If no notification appeared, say so.

**The continuation that arrived is the one Preview showed — step 5, noted in
`continuation-exact-thread`.** Before the schedule comes round, open Preview for this
record's kind of interruption. When the continuation appears in the conversation, compare
the two by eye. *A pass:* it reads as Preview showed, followed by the watcher's one line.
Note whether they matched, never the words.

**Header activity states and Reduce motion — step 8, noted in `dashboard-shows-it`.**
Watch the word beside the status light at the top of the popup as the steps go by (the
Dashboard's header keeps its own headline — *Watching for interruptions*, *Automatic
recovery paused*, *Watcher not running* — and its light follows the same rule):
*Monitoring* with nothing waiting, *Waiting* while a task waits for its time, *Checking*
as one comes due, *Recovering* while the continuation runs in Antigravity, *Paused* while
recovery is paused, and *Needs your attention* once the watcher is stopped in this step.
Then turn on **Settings → Appearance → Reduce motion**. *A pass:* each word matches what
Pending and the command line say is happening; with Reduce motion on nothing in the window
or the popup breathes or pulses, and turning it off brings the motion back. Note the
states you saw.

**Desktop compatibility card and refresh — step 8, noted in `dashboard-shows-it`.** On
Diagnostics, read the Antigravity Desktop version, the compatibility verdict (bundled
`antigravity_compat.json` declares every readable Desktop version compatible), and press
the compatibility refresh button (`bootstrap.ps1 -Compatibility`). *A pass:* the card
names the running Google-signed `Antigravity.exe` version (or the default folder's if
closed) and reports one of `refreshed`, `refused`, `unavailable`, `incomplete`, `failed`
or `busy`, changing no setting and sending nothing. Note if your Antigravity Desktop is
installed outside `%LOCALAPPDATA%\Programs\Antigravity` (unmeasured live so far).

**The window's own dialog, scroll bars, and stale-click refusal — step 9, noted in
`cancel`.** Press **Cancel** on Pending, read the dialog and press **Close**; press
**Cancel** again and accept it. Open **Clear history** on History and dismiss it with Esc.
Make the window narrow enough for a sideways scroll bar and tall enough for a vertical
scroll bar, and scroll a multi-line Custom message box by dragging, wheel and keyboard. If
you can catch the short window between popup redraws, open the popup on the task, cancel
it on Pending, and click its switch in the popup at once. *A pass:* each dialog uses the
window's own material, opens centered with no second taskbar button, carries the action's
own words (never *Yes*/*No*), and dismisses on Esc; every scroll bar is the product's own
pill in its groove; if the stale click was caught, the popup refuses it without changing
the cancelled record (write *not seen* if the row redrew first).

**Pending's Auto-resume switch and Rescan — step 10, noted in `retry-now`.** With the
record waiting, turn its **Auto-resume** switch off on Pending, then on again, checking
the popup each time. Also press **Rescan** on Pending and read its confirmation and
result. *A pass:* turning the switch off/on sends nothing, moves no schedule, leaves the
conversation enabled, and agrees with the popup; **Rescan** checks Desktop history and
reads Antigravity's quota once via `agy usage --json` for waiting quota resets, retiring
only records with proven newer user work and sending nothing. If `agy` triggers its
15-minute background update check, note whether any `PseudoConsoleWindow` flashed on
screen (open from Check 9).

**Cancel all — after step 12, noted in `upgrade-keeps-decisions`.** With one or more
records waiting and no remaining step needing them, press **Cancel all** on Pending and
read the confirmation before accepting it. *A pass:* the confirmation says anything
already handed to Antigravity is not taken back; the result counts what was waiting; each
record reads `cancelled` on History; no conversation was switched off; and there is no
button anywhere that retries everything.

**Updating an installed copy through Check for updates — after publication.** Once a
later final release is published on `releases/latest`, pause recovery on an installed copy, press **Check for updates** on Diagnostics,
and accept the offered release. *A pass:* the check names the new release, verifies its
archive before extracting, installs it, and keeps recovery paused.

The advanced edition's own checks are in [its checklist](#the-012-advanced-edition-checklist).

#### A-M8 · agy on Windows

- **Pre** — From a source checkout, give the measurement session the absolute path of the
  verified `agy.exe` and the expected SHA-256 from that verified copy. Keep both values
  local (`agy` updates itself in place on ordinary commands, so compute the SHA-256 right
  before the run).
- **Run** — Set `PYTHONPATH` to the checkout's `src` and `advanced/src` directories. In
  Python run `from antigravity_auto_resume_advanced.measure import run` followed by
  `run("am8", agy_path=agy_exe, agy_sha256=expected_sha256)` with the two local values.
- **App** — Antigravity Desktop may be open or closed. The probe invokes only `--version`
  and `--help`: it opens no conversation and sends nothing.
- **See** — The probe checks exit 0 on both calls, a version number on stdout, help on
  stderr, strict UTF-8 on both streams, and `CREATE_NO_WINDOW`. A missing binary or pin
  leaves a `blocked` verdict.
- **Record** — The probe writes `docs/evidence/live/measurement-am8.json`. The executable
  path, digest, and captured streams stay out of the record. Re-run the probe after
  correcting a blocked step.

## The 0.1.2 advanced edition checklist

0.1.2 is the first release with the advanced edition. The steps above are the standard
edition's acceptance; they hold for the advanced edition too while nothing in it is turned
on. The checks below are what the advanced edition asks besides. The validator knows none of
them, so each result is written in the Result column here, in plain machine words, with the
date, the Antigravity Desktop version and the Windows build. Until a check is run its result
says *not run*; one that could not be reached honestly says *not reached* and why, and is
never written as a pass.

Everything above still holds: a throwaway conversation only, AI credit overages OFF
(`Never`), no usage limit manufactured, no state edited, every click a person's, and no id,
path or text a conversation held written anywhere. The checks that make a turn in a
throwaway conversation, or need a real stop there, say so. Between
step 13 and step 14, change the installation step 13 left to the advanced edition, make the
checks, and change it back before step 14, so that steps 14 and 15 run on the standard
edition as written.

**Turning a capability on.** In the Dashboard, open **Advanced features** and choose the
capability. Read its statement and every warning it shows, since turning it on says you did,
then choose **Turn on** and answer yes. **Turn off** on the same capability, or **Turn every
advanced feature off**, turns it off. A capability that turned itself off says so under its
state, with the reason.

| Check | Costs a turn | Result |
| --- | --- | --- |
| The edition change, standard to advanced and back | no | not run |
| An installed 0.1.1 choosing the advanced edition in *Install another version...* (after publication) | no | not run |
| With nothing turned on, it is the standard edition | no | not run |
| Start with Antigravity | no | not run |
| Restart the watcher if it stops unexpectedly | no | not run |
| Usage meter, against Antigravity's own numbers | no | not run |
| Queue messages for later | 1 or 2 | not run |
| Send your own message when a limit resets | 1 | not run |
| Stop near a limit, with a recovery waiting | no | not run |
| Two that meet: a queued message and a waiting recovery in one conversation | 1 more | not run |
| Send now, on a recovery that waits for a reset | no | not run |
| Continue with another model when a limit is reached | 1 or 2 | not run |
| Notice a usage limit that lifts early | no | not run |
| Short retries when Antigravity is at capacity | no | not run |
| Recover `agy` CLI conversations: found, listed, and continued once | 1 | not run |
| Wake this PC for a reset | no | not run |
| Sleep or shut down after tasks you pick | 1 | not run |
| Send notices to your phone or inbox | no | not run |
| The status server, and Telegram's commands | no | not run |
| See your other PCs | no | not run |
| Usage and token analytics | no | not run |
| Compatibility report: read whole, and not sent | no | not run |
| Check for updates once a week, and another Python version | no | not run |

**The edition change.** Run the advanced setup program over the standard installation. It says
the edition changes before anything moves and asks; answer yes. Look at Settings and Pending.
Later, run the standard setup program over it the same way. *A pass:* each way the change is
said and asked before anything moves; settings, the pause and the waiting recoveries are what
they were; the window names the advanced edition with every capability off; after the change
back the **Advanced features** page is gone.

**0.1.1 choosing the advanced edition.** Once 0.1.2 is published: on an installed 0.1.1, press
**Install another version...** on Diagnostics and pick 0.1.2, advanced edition. It is 0.1.1's
own installer that downloads, checks and installs it. *A pass:* the list shows both editions
of 0.1.2, it says what it checked the archive against, and the result is the edition change
above.

**With nothing turned on.** Leave the watcher running for ten minutes. *A pass:* no notice, no
send and no `agy` that the standard edition would not have made, and the Dashboard's other
pages read as they did.

**Start with Antigravity.** Turn it on, stop the watcher from its icon, close Antigravity
completely and open it again; then close Antigravity once more. *A pass:* the watcher starts
within a minute of Antigravity opening and still runs after it closes. With the capability off
the same steps start no watcher.

**Restart the watcher.** Turn it on, and end the watcher's `pythonw.exe` in Task Manager (the
one under this installation's `runtime`). *A pass:* it runs again within about ten seconds.
Stop it from its icon: it stays stopped.

**Usage meter.** Turn it on and wait for the first reading. *A pass:* the icon's tooltip and
popup show the Gemini pool and the one Claude and GPT share, each with its two windows, within
a few percent of what Antigravity's own usage page shows at the same moment, with the same
reset times.

**Queue messages for later.** Costs a turn for each message. In the throwaway conversation
start a turn that takes about a minute, and while it runs queue a short message *after the turn
now running*; queue a second one for a time five minutes on. *A pass:* nothing arrives while
the turn runs; each message arrives once, exactly as written, with the marker under it; the
card says each was sent; a message taken back before its time never arrives.

**Your own message at a reset.** Costs one turn. With some of the five-hour window used, write
a message for the next five-hour reset of that pool. *A pass:* it arrives once, after the reset
the usage meter shows and not before it, exactly as written.

**Stop near a limit.** Needs the usage meter, and a recovery that waits: an induced transient
failure as step 4 describes is enough. Before its next try, set the five-hour stop percentage
below what the meter shows for that pool. *A pass:* the recovery does not go and Pending says
why; a message of your own goes all the same. Set the percentage back, and the recovery goes on
by its schedule.

**Two that meet.** Needs a recovery that waits, so it waits for a real stop. Queue a message in
the same conversation. *A pass:* the recovery's continuation goes first, then the message,
each once, and both cards say so while they wait.

**Send now.** Needs a recovery that waits for a usage reset, so it waits for a real stop.
Press **Send now...** on it. *A pass:* it says that it goes at the reset, and nothing is sent
before that.

**Continue with another model.** Needs a real stop at one quota's limit while the other has
enough left; it is never brought about for this check. Before it, pick a model for the other
quota on the card. *A pass:* the conversation goes on once, at once, with the model picked,
its history kept and no AI credits used; a notice says so; and after the first quota's reset
its next continuation is with the first model again, or stays where the card says *stay*.

**A limit that lifts early, and short retries at capacity.** Neither can be summoned. Where a
limit did lift early (a banked reset used by you counts), *a pass* is that the waiting
continuation went once, after two readings five minutes apart. Where Antigravity said it was at
capacity, *a pass* is that the retries came at the card's spacing and ended in one
continuation. Otherwise write *not reached*.

**Recover `agy` CLI conversations.** Needs a CLI conversation that really stopped at a usage
limit. *A pass:* with the capability on and its terminal closed, the stop is listed on Pending
under the conversation's name, and after the reset there is one continuation in that
conversation, with the same model, and no AI credits used. While the conversation is open in
a terminal, it waits and says so.

**Wake this PC.** With a recovery or a message of yours waiting for a reset, and **Allow wake
timers** on in Windows' power options, put the PC to sleep. *A pass:* it wakes shortly before
the reset. Note whether Antigravity took the message at once, and whether the PC is one that
sleeps the modern way: some of those do not wake, which is written as seen, not as a failure.

**Sleep or shut down after tasks.** Costs one turn, and puts the PC to sleep: save your work.
Start a turn in the throwaway conversation, pick it on the card with **Sleep**, and leave the
PC alone. *A pass:* nothing happens while the turn runs; a notice with the time and **Don't
sleep** comes after it ended; the PC sleeps when the time is up.

**Notices.** Set up one service on **Send notices to your phone or inbox** and press **Send a
test**. *A pass:* the test arrives; the next real notice you picked arrives with no
conversation title or words in it; **Forget** removes what was saved.

**The status server and Telegram's commands.** Turn the status server on and open the page from
its card. With a Telegram bot paired for notices, turn its commands on and send `/status`
and `/list`. *A pass:* the page and the bot name the waiting recoveries task 1, task 2 and so
on, never by a title; without the token the server answers nothing but the empty page; a
message from another chat gets no answer.

**Your other PCs.** Choose an empty folder outside Antigravity's and this product's own. *A
pass:* one small file appears in it within five minutes and holds no title, id, path or
account; a second PC's file, where there is one, is listed on the Overview.

**Usage and token analytics.** Turn it on and wait for its first numbers. *A pass:* the card
lists the projects worked in lately with their tokens, and *Save as CSV...* writes the same
numbers.

**The compatibility report.** Open it from its card and read it. *A pass:* it is the report the
Diagnostics page writes, with its SHA-256, and closing it without typing `send` sends
nothing.

**The weekly check and another Python.** Turn each on, press its button once, and go back to
the Python this program came with. *A pass:* the check says what **Check for updates** says;
the watcher runs on the chosen version and, after going back, on its own.

## The power action's checklist

The standard edition can sleep, hibernate or shut the PC down once every usage-limit
recovery has ended (`power.py` / `poweraction.py`). Before it acts it asks Antigravity
whether anything still runs: `AntigravitySource.activity()` reads the Desktop's local data
for a turn or a background task still running (work left over from before the Desktop last
started is ignored), for queued input (the product's own unfinished relay requests and
queued steps), and for whether the Desktop's history has caught up with its conversation
files. It is built from what was measured on Desktop 2.38.0, tested over synthetic homes,
and has never read a real Desktop with a real recovery. Where any of the three cannot be
read, `poweraction.judge_activity()` holds the action in waiting (*"Waiting: Antigravity's
state could not be read."*) instead of starting a countdown, so an unreadable Desktop never
puts the PC to sleep; a turn still running, queued input and history not yet recorded each
have their own waiting line.

No running watcher has made a power-down call yet, so these checks are the owner's, on the
owner's PC, and are never made by an agent or a script on its own. Each comes after steps
1 to 3, on the release being accepted, with nothing unsaved open. Write results in this
table in plain machine words with the date, the Antigravity Desktop version and the
Windows build; the validator knows none of them. The checks below are for the choice of
*Every recovery succeeded*; the card's other **When** choices (*Each one succeeded or was
handed over to you*, *Each one ended, however it ended*) are outside this checklist.

| Check | Do it during | Where it is written | Result |
| --- | --- | --- | --- |
| MP: what each action's availability says, and each available action made once | Before any check below | This table | not run |
| Armed card says what it waits for at each stage, and never says it is about to act while a turn runs | After a real quota stop recovers | This table | not run |
| Sleep, after a usage limit really recovered | When a usage limit happens | This table | not run |
| Hibernate, after a usage limit really recovered | When a usage limit happens, if Windows offers Hibernate | This table | not run |
| Shut down, after a usage limit really recovered | When a usage limit happens | This table | not run |
| The stop button on the countdown notice | During any of the three above | This table | not run |

**MP.** On the owner's PC, ask Windows, through the product's own port (`win/powerdown.py`),
whether Sleep, Hibernate and Shut down are each available and why not, then make each
available action once and note what the PC did — slept (S1 to S3, or on a Modern Standby
PC what it really did), hibernated, or shut down — and whether Windows refused. It also
notes whether this account holds the shut-down privilege. There is no harness for it in
this release: write the answers here by hand. *A pass:* each answer matches what the PC
did. Until MP passes, Sleep is offered only where Windows reports S1 to S3.

**Armed card says what it waits for.** Arm **Settings → General → When usage-limit
recoveries finish** (Once, Every recovery succeeded) before a real quota stop recovers, and
read the card's second line while the recovery runs and after it has finished. *A pass:*
the line names what it waits for at each stage (*a recovery still waits or runs*, *a turn
is still running in Antigravity*, *Antigravity has not finished recording a conversation*,
*input is queued*), never says it is about to act while a turn runs, and, if it ever says
*"Waiting: Antigravity's state could not be read."*, no countdown starts. Note any stage at
which it said that, since it means the activity check could not read a real Desktop.

**Each action.** It acts only on a usage limit,
which cannot be summoned, so each check waits for one to happen in a disposable
conversation (with AI credit overages OFF). Before it does, in **Settings → General → When
usage-limit recoveries finish**, choose the action under **Then**, *Every recovery
succeeded* under **When**, *Once* under **How often** and *2 minutes* under **Warn me
first for**, turn on the card's switch and answer **Turn on**. Let the recovery run and
the turn it started end, and leave the PC alone. *A pass:* the card's second line names
what it waits for at each stage and never says it is about to act while a turn runs; a
notice with the time and **Don't sleep** (or Don't hibernate, Don't shut down) comes once
nobody has used the PC for 2 minutes; when the time is up a last notice says it acts now,
and the PC sleeps, hibernates or shuts down; on the next start the card says *Last time*
and the time, and the *Once* is off. For Shut down, a program that asks to save may stop
it: then the card says Windows refused, and nothing is tried again.

**The stop button.** In one of the three, press the notice's **Don't sleep** (or its twin)
during the countdown. *A pass:* "The PC stays on this time" appears, the PC stays on, the
card says you stopped it and when, and no second countdown starts for that batch.

## What this procedure does not prove

- **That it works for anyone else.** One machine, one Antigravity Desktop version, one
  Windows build. The evidence files record all three (plus `agy_version` where used) so
  that a later reader knows exactly how narrow the claim is.
- **That the quota-stop path works today**, unless a real quota stop really happened on
  the day it was run (and for the pool and window that happened — 5-hour vs weekly,
  `gemini` vs `claude_gpt`). Read `interruption-detected`'s `category` and `pool` before
  you believe otherwise.
- **That nothing was misread.** The validator checks the shape of what was written, never
  its truth. Two people running the acceptance separately is worth more than any check a
  script can make.
- **That the release is safe to publish on its own.** This is the live half. The automated
  suite is the other half, and a release needs both.
