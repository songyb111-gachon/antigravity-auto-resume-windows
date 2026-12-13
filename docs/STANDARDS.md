# The standards

These are the rules the product keeps, by id. The **standard edition** keeps every rule in families 0
and A to J. The **advanced edition** is the standard edition plus capabilities, each of which departs from
at least one of those rules on purpose. Every capability names the rules it departs from, and each is off
until a person turns it on in the Dashboard after reading what it does ([EDITIONS.md](EDITIONS.md)).
Family K holds the advanced edition's own rules, which every capability keeps and none departs from.

Each rule says how it is held:

- **tested** - a test fails if the rule is broken; the tests are named.
- **code** - the code holds it, but no test checks it yet.
- **docs** - promised in these documents; nothing mechanical checks it.
- **model** - an instruction to the model in the plugin's skill, which code cannot enforce.
- **planned** - not built yet.

The ids do not change, because capability statements, the registry and the other documents cite them. A
new rule takes the next number in its family, and a rule the owner changes says so, with the date. The
list was reconciled on 2026-09-23, and family K was added on 2026-09-28. The whole page was reworded at the owner's word on 2026-11-11, and each rule kept its meaning; a rule whose old sentence did not match the code says so. Nothing reads this file at run
time. `advanced/src/antigravity_auto_resume_advanced/standards.py` holds the ids as a count for each family, and
`advanced/tests/test_advanced_registry.py` reads this file and fails when the two differ or when a test
named here is not in the repository ([CONTRIBUTING.md](CONTRIBUTING.md) says how a rule is added or
changed).

## 0. The edition boundary

**0.1** The standard edition is the product as it is, and everything added to it keeps every standard. The advanced capabilities' code is left out of its archive and its setup program, and every release build proves it (K1).  
*tested*: `build/edition_audit.py`, `test_edition_audit.py`, `test_edition_build.py`, `test_edition.py`

**0.2** Everything the product already does keeps its existing constraints. The default never changes: the product never sends again when the first continuation may already have been delivered.  
*docs*

**0.3** The standard edition holds nothing these standards forbid. In the advanced edition, each capability that does such a thing is off until a person turns it on after being told what it does (K3, K4).  
*tested*: `test_advanced_arming.py`, `test_advanced_registry.py`

**0.4** Each edition has its own archive, setup program and pinned digest, under one build attestation. An installation updates within its edition. Changing edition is a deliberate reinstall (K2).  
*tested*: `test_edition_bootstrap.py`, `test_edition_installer.py`

**0.5** The standard edition never retries unknown failures or sign-in failures, sends into a conversation that is running a turn, picks a model for the continuation, recovers subagents, replays model, provider or permission settings, dispatches several tasks at once, or recovers an empty response. The advanced edition offers some of these as capabilities that say they depart from 0.5 (amended by the owner on 2026-12-13).  
*tested in part*: `test_antigravity_backend.py`, `test_antigravity_relay.py`, `test_antigravity_engine.py`, `test_recovery.py`, `test_failures.py`, `test_engine.py`, `test_control_continuation.py`

**0.6** The deciding line is that the engine stays small, local, conservative and fail-closed. Complexity is spent on install and control.  
*docs*

**0.7** The port to Antigravity replaces the implementation, not the behaviour. Exact conversation, one send, fail-closed and both editions are kept. Each difference from Codex Auto Resume v0.6.26 is forced by how Antigravity works or decided by the owner, and these standards say which (replaced by the owner on 2026-12-13: the rule it replaces was about Codex Auto Resume's Rust core).  
*docs*

## A. What it may send to Antigravity, and when

**A1** Only the watcher sends. Every message the watcher sends is handed on by Engine.dispatch: to core's backend, or, in the advanced edition, to the channel a capability that is on puts in its place, asked for once through the plug. The control layer, bridge, MCP server, popup and card have no send path.  
*tested*: `test_structural_invariants.py`, `test_control.py`, `test_mcp.py`, `test_tray_popup.py`, `test_notice_card.py`

**A2** There is one send channel: the send relay, a sidecar of this product's Antigravity plugin (F8), which runs `agentapi send-message --as-user <uuid> <text>`, never with `--model`, once for each request the watcher drops in the product's own `relay` folder. One function, AntigravityBackend.send in antigravity/transport.py, makes that request, and one call in the relay starts the process, as an argument list with shell=False and no window. Nothing else asks Antigravity to change a conversation (amended by the owner on 2026-11-10 and 2026-12-13).  
*tested*: `test_antigravity_relay.py`, `test_antigravity_backend.py`, `test_structural_invariants.py`

**A3** A conversation is identified by its exact canonical UUID. The product never uses --last, a title, a project, a folder or recency to identify one.  
*tested*: `test_structural_invariants.py`, `test_windows.py`, `test_mcp.py`

**A4** Each interruption carries one marker `[antigravity-auto-resume:<16 hex>]`, the first 16 of the interruption id's 64 hex digits, and delivery counts only when that marker is in a person's turn (a USER_INPUT row) of that conversation's full transcript; the relay's receipt only says the send was accepted. A marker of the whole id's `<64 hex>` is still found. The advanced edition's opt-in marker-free sending is its own capability. The recovery turn is the marker row's turn, never "the latest turn". Two markers, or a marker at or before the failed turn, is ambiguous (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_engine.py`, `test_antigravity_backend.py`, `test_antigravity_adapter.py`, `test_correlation.py`

**A5** The interruption is claimed durably (BEGIN IMMEDIATE, synchronous=FULL) before any process can accept the message. A crash after the claim never resends.  
*tested*: `test_engine.py`

**A6** The product never resends when delivery is uncertain. Only a proven "process never started" may be retried. A non-zero exit, unmatched receipt, timeout or exception after spawn becomes submission_unknown, is watched for 24 h and is never sent again.  
*tested*: `test_engine.py`, `test_windows.py`

**A7** The relay has no take-back. A request the relay has not claimed is withdrawn by deleting it, which is not a send. A request it may have claimed (no receipt, a timeout, a delete that fails) becomes submission_unknown and is never re-sent (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_relay.py`, `test_antigravity_backend.py`, `test_engine.py`

**A8** 13 gates run in a fixed order: consent, engine_compatible, single_owner, submission_safe, identity, known_failure, schedule, chain_budget, attempt_budget, no_progress_budget, thread_available, no_newer_user_work, usage. A gate never evaluated counts as a refusal. The store re-checks consent, submission_safe, schedule and budgets inside the claim transaction.  
*tested*: `test_engine.py`

**A9** A change between the claim and the send hands the claim back unsent. Such a change is a cancel, a pause, a conversation switched off, a superseded failure, history lag, a turn running in the conversation, a changed relay, our marker already there, or a lost home lock. Attempts are returned, and the claim time is kept for the caps (reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_antigravity_backend.py`, `test_correlation.py`

**A10** Inside the dispatch lock the watcher re-checks the relay's identity (its pid and start time), that the exact conversation is fully idle (A11), and usage (A12): each pool's newest stop with its own reset, and the live reading, from an answer at most 30 s old (amended by the owner on 2026-12-13).  
*tested partly*: `test_antigravity_backend.py`, `test_antigravity_quota.py`

**A11** The watcher sends only while the desktop app is running, into the exact conversation, and never while that conversation is still running a turn: it must be fully idle, its summary idle with no background task and without the app's own "not fully idle" mark (Check 8). With Antigravity, the conversation need not be open in the app's view: the send relay's message lands in exactly that conversation either way (Check 5). The app not running, or a state that cannot be told, waits, and nothing is sent on the off chance (amended by the owner on 2026-12-12 and 2026-12-13).  
*tested*: `test_antigravity_backend.py`, `test_antigravity_quota.py`, `test_engine.py`

**A12** The watcher never sends before the real reset time. For a quota stop the real reset is the one Antigravity wrote in the stop itself (`quotaResetTimeStamp`), the newest stop of the pool that stopped, and nothing lifts that wait before it passes: not a usage reading, "0% left" or the other pool's reset. After it, and for a stop on a temporary error, a live usage reading of that pool decides (C9): every window of the pool that binds must have quota left, and a window still empty waits for its own reset. Usage is read when a recovery is due or when a person asks for it (Retry now, Rescan). A reset that has not passed, a stop that cannot be read, two stops that cannot be ordered, or a reading that cannot be taken for a temporary stop changes nothing; a quota stop whose reset has passed is continued even where no reading can be taken (amended by the owner on 2026-10-24 and 2026-12-13).  
*tested*: `test_antigravity_quota.py`, `test_antigravity_engine.py`, `test_antigravity_adapter.py`, `test_engine.py`, `test_retry_now_usage.py`

**A13** Only classified kinds are recovered, each read from the stopped turn's own error step by the codes and reasons Antigravity itself defines, never from message text: a usage limit (429 with the reason QUOTA_EXHAUSTED and the reset time written in it), a short rate limit (RATE_LIMIT_EXCEEDED, or RESOURCE_EXHAUSTED with no reason), server trouble (MODEL_CAPACITY_EXHAUSTED, PREFILL_QUEUE_OVERLOADED, or with no reason INTERNAL, UNAVAILABLE or a 5xx) and a timeout (DEADLINE_EXCEEDED with no reason). The app must have finished with the step, and the conversation's turn must have ended in that error; a step the app still retries by itself is not a stop. A usage reading or "0% left" is never a stop (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_errors.py`, `test_antigravity_quota.py`, `test_failures.py`, `test_plug_points.py`

**A14** These are never retried: anything unclassified, user cancellation, permission, approval, content policy, invalid request, context length, 401/403, credits or a spend cap run out, a verification or terms-of-service stop, a sign-in stop, a reason or code no source names (another quota's name, a 429 with neither reason), a server wait longer than a day, a turn cut off when Antigravity closed (E6), and an error step whose evidence does not hold (a missing or malformed reset time, an error id that names another step, or a payload too large or too deep to read) (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_errors.py`, `test_antigravity_quota.py`, `test_recovery.py`, `test_failures.py`, `test_settings.py`, `test_plug_points.py`

**A15** Only the person's own conversations of the desktop app's own store are detected: a top-level conversation (no parent conversation, nesting depth 0) under a canonical UUID, not killed. Subagent conversations are never detected, and the `agy` command line's own store of conversations is never read (clarified on 2026-10-15; amended by the owner on 2026-10-28, issue #54, and on 2026-12-13).  
*tested*: `test_antigravity_adapter.py`, `test_antigravity_engine.py`, `test_engine.py`
<!-- A15 clarified, not changed, at the owner's word on 2026-10-15, after issue #27 (2026-10-13): the label is Codex's analytics classification, not a mark of whose a conversation is. -->

**A16** A failure is eligible only while it is the conversation's latest turn and happened after arming minus the look-back (default 6 h, at most 7 days). A stop's time is the time of the person's turn it stopped (reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_antigravity_quota.py`, `test_engine.py`

**A17** Newer human work wins. A later turn of the person's, in the step table, the summary's last user step or the transcript, supersedes the failure. A turn running in the conversation makes it wait. Antigravity has no queue, so nothing is taken back once the relay has sent it (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_quota.py`, `test_antigravity_engine.py`, `test_engine.py`, `test_recovery.py`

**A18** A summary row that has fallen behind the conversation's transcript blocks a new send. A missing summaries database blocks (reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_antigravity_adapter.py`, `test_engine.py`

**A19** One continuation is in flight per conversation, dispatched in sequence under one lock. There is no bulk retry. Cancel all and Rescan and reconcile act on the waiting recoveries one exact record at a time, and neither sends. (corrected to match the code on 2026-11-11)  
*tested for bulk actions; code for the in-flight gate*: `test_control_continuation.py`

**A20** Caps are engine constants, not settings. A conversation takes at most 5 claims in any 24 h, at least 15 min apart. There are at most 5 failed send launches. A usage chain unavailable for 7 days expires, never before its reset plus a day (reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_engine.py`

**A21** Budgets are settings with capped ranges: transient attempts 4 (1-20), recoveries in a row with no progress 3 (1-10), continuations per task chain 6 (1-10, never higher). A usage limit spends no attempt, and no continuation when the turn it ended had made progress (amended by the maintainer on 2026-12-11).  
*tested*: `test_engine.py`, `test_recovery.py`

**A22** Waits are bounded. A transient wait comes only from a preset ladder or from Custom's five waits, each picked from a closed list and never typed. A Retry-After or jitter only lengthens a wait. A rate limit's first wait is at least a minute.  
*tested*: `test_recovery.py`, `test_ladder_and_guards.py`

**A23** One failure is recovered once. The same Antigravity turn (one step of one conversation) under a new identity is refused. A chain child inherits its counters. It is created already stopped if its parent was cancelled or out of budget, or handed over by a person who joined before the recovery turn made any progress (amended by the owner on 2026-10-22; reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_store.py`, `test_recovery.py`

**A24** Attempts are given back only for exhausted records, at most 3 per task, and never for cancelled or possibly-sent ones. Giving them back sends nothing and never switches a conversation on.  
*tested*: `test_store.py`

**A25** Retry now moves the schedule and, for a recovery waiting for a usage reset, asks for one usage reading (A12). It sends nothing, skips no gate and opens no usage window (amended by the owner on 2026-11-10).  
*tested*: `test_mcp.py`, `test_store.py`

**A26** The continuation text has three sources: shipped templates, the Custom message, and the words a person added for one waiting interruption, which follow the text once. It is made only for a recoverable category and is decided before the claim. It cannot change what is recovered (amended by the owner on 2026-10-10).  
*tested*: `test_continuation.py`, `test_once_words_engine.py`
<!-- A26 amended at the owner's word, 2026-10-10: "대기 중인 메시지 중 하나를 골라서 이번 한번만 한도가 풀렸을 때 기존 재시도 메시지에 추가로 보내고 싶은 말을 보내고 싶은거야" - words for this time, added once to one waiting recovery's continuation. -->

**A27** The Custom message, a conversation's own message, and the words a person added for one waiting interruption are written only in the Dashboard. MCP update_settings refuses them and the preview tool takes no text. Each is at most 2000 characters and is sent exactly as typed. Placeholders come from a whitelist ({reason},{category},{attempt},{max_attempts},{reset_time}), and dangerous ones are refused by name. The text is re-checked on read, and text that fails the check is treated as not set (amended by the owner on 2026-10-10).  
*tested*: `test_continuation.py`, `test_mcp.py`, `test_conversation_message.py`, `test_once_words.py`
<!-- A27 amended at the owner's word, 2026-10-10: the words for this time are a Custom message in every way, kept in config/once-words.json beside the state. -->

**A28** A notification or card button does one of three things: it cancels one exact interruption (an opaque 64-hex id), stops the power action for one batch (named by that batch's opaque 16-hex id, which every batch end replaces), or opens one page from a fixed list. Anything else is ignored and logged. A button never causes a send (amended by the owner on 2026-10-03).  
*tested*: `test_notify.py`, `test_notice_card.py`, `test_cli.py`
<!-- A28 amended at the owner's word, 2026-10-03: "예, 버튼 넣기" - a stop button for one batch, named by that batch's nonce, on the power action's notice and card. -->

**A29** A switch click carries the exact interruption and conversation. A stale, finished or other-conversation click is refused and changes nothing. A switch sends nothing.  
*tested*: `test_control_continuation.py`, `test_tray_popup.py`

**A30** The send channel is accepted only while this product's relay shows a fresh heartbeat (written every 2 s, stale after 8 s), and each request is bound to that relay's pid and start time and to the conversation home. Off, stale or changed is refused. There is no version pin and no probe of Antigravity's interface (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_relay.py`, `test_antigravity_backend.py`

**A31** The send relay uses what Antigravity gives its sidecar only to run `agentapi send-message`: it never reads, stores or logs the app's CSRF token or `daemon\hub_*.json`, and the product never calls the language server's private RPC (no quota read through it) (added by the owner on 2026-12-12).  
*tested*: `test_antigravity_relay.py`

**A32** The product never causes Antigravity AI credits to be spent, and it neither reads nor changes the AI-credit setting, which cannot be read locally. After a quota stop it sends the continuation only once the reset written in the stop itself has passed, so the turn draws on the refreshed quota. After a temporary error it sends only while a live usage reading says the pool has quota left in every window that binds (A12), and a reading that cannot be taken sends nothing. With credit overages on, Antigravity does not stop at its quota, so nothing waits (added by the owner on 2026-12-13).  
*tested*: `test_antigravity_engine.py`, `test_antigravity_adapter.py`, `test_antigravity_quota.py`

**A33** Antigravity's two quota pools (Gemini, and Claude and GPT) are kept apart. Each interruption records the pool its conversation used and the pool that stopped. A wait lifts only on that pool's own reset or reading, never on the other pool's, and an unknown pool waits. The continuation never names a model, so it runs on the conversation's own model and pool. A 5-hour stop and a stop of the Claude and GPT pool are not measured yet: they are recovered only where they carry the measured stop's shape (added by the owner on 2026-12-13).  
*tested*: `test_antigravity_engine.py`, `test_antigravity_quota.py`, `test_antigravity_adapter.py`

## B. What it reads, and how

**B1** Antigravity's SQLite is opened read-only: mode=ro, PRAGMA query_only=ON, trusted_schema=OFF. The idle check opens the summaries database immutable, and only while its WAL and journal are empty and the file does not change during the read (reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_antigravity_adapter.py`, `test_antigravity_backend.py`

**B2** No Antigravity database, transcript or config file is ever opened for writing, and Antigravity's `config.json` is never edited. The one thing the product writes on Antigravity's side is its own plugin folder (B3). The WAL -shm update is disclosed (amended by the owner on 2026-12-13).  
*code*

**B3** Antigravity's state changes only through the send relay's `agentapi send-message` (A2) and, at install and uninstall, copying in and removing this product's own plugin folder (`~/.gemini/config/plugins/antigravity-auto-resume/`) and the empty folder Antigravity keeps for it under `sidecar_data`. The person turns the plugin on and off in Antigravity's Customizations (amended by the owner on 2026-12-13).  
*tested*: `test_installer_antigravity_plugin.py`, `test_antigravity_relay.py`

**B4** The product starts no Antigravity helper and speaks no Antigravity protocol: no language-server RPC. Its one request to Antigravity is A2's, through the relay, and its one `agy` command is the usage reading `agy usage --json` (C9) (replaced by the owner on 2026-12-13: the rule it replaces was about Codex's App Server).  
*tested*: `test_antigravity_relay.py`, `test_antigravity_adapter.py`, `test_antigravity_quota.py`

**B5** Optional columns are read only where they exist. Paths stay inside the Antigravity home, and a path of a sign-in or browser store is refused (B11) (reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_antigravity_adapter.py`

**B6** Antigravity's files are read only under its home. From `conversation_summaries.db`: ids, parent and depth, status, step counts, the last user step, the not-fully-idle and killed flags, title, workspace, project and times, and from a row's summary blob, at most 1 MiB, only whether its turn was killed or interrupted, how its turn ended, whether it is fully idle and how many background tasks run. From a conversation's `conversations\<uuid>.db`: each step's index, type and status, and for an error step only its payload, at most 1 MiB, of which only the code, status, step id, effect, reason, model, reset time and the server's wait are kept. From its `transcript_full.jsonl`, a line at a time and only up to 32 MiB (a larger one is not read at all, and its conversation waits): step indices, types, statuses, times, token counts, the model and our markers. Whether `presence\<uuid>.lock` exists. The Stop hook reads at most 1 MiB of what Antigravity hands it and keeps none of it. Of `agy usage --json` (C9) it reads at most 256 KiB and keeps only what B10 says. The compact `transcript.jsonl` is never trusted (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_adapter.py`, `test_antigravity_quota.py`, `test_antigravity_errors.py`, `test_antigravity_relay.py`

**B7** No query returns message content. A person's message is read only in the transcript, in memory, and only the markers in it are kept. Other rows come back only as indices, types, statuses, times and counts (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_adapter.py`

**B8** The product never reads a message or reply for a label. Labels come only from the conversation's title as Antigravity shows it in its sidebar (`conversation_summaries.title`) and the workspace folder's name, are one line of at most 72 chars, and never identify a conversation (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_engine.py`, `test_failures.py`

**B9** The raw error is classified and dropped, and only the category continues, and, for a code this version does not know, that code (a closed-shape tag, never a message) and how many in the last day, shown so a person can report it. Progress comes from lifecycle columns, a fixed item-type list and whether a message carries our marker, and from no other content (amended by the owner on 2026-11-23).  
*tested*: `test_failures.py`, `test_recovery.py`

**B10** From a quota stop the product keeps only the reset time, the pool (from the model name) and the stop's own time. From a live usage reading it keeps, for each pool, only each window's id, whether it binds, its remaining share and its reset time (replaced by the owner on 2026-12-13: the rule it replaces was about Codex's usage response).  
*tested*: `test_antigravity_quota.py`

**B11** The product never reads Antigravity's sign-in or browser stores (`app_storage.json`, Cookies, Local State, Local and Session Storage, IndexedDB, `daemon\hub_*.json`), a file whose name speaks of auth, OAuth, cookies, credentials, CSRF, tokens, secrets, passwords or API keys, authorization headers, the Credential Manager or process memory. A read of such a path is refused (reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_antigravity_adapter.py`, `test_antigravity_relay.py`

**B12** Whether a conversation can take a send comes only from the relay's heartbeat (pid and start time, fresh) and that conversation's summary row (fully idle, A11), read without locks. The app's locks are never taken. A stale, changed or unreadable state reads unknown (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_backend.py`

**B13** The product has no GUI automation, input simulation, UI Automation, OCR or screen capture, and nothing reads what another window shows or drives another window. About another window it asks Windows for facts: the class and program file name of the window in front, and the class of its focus, around a card being shown, and the class and visibility of the overflow flyout for the icon's motion. When the setup program opens the Dashboard again after a Repair or an update, it asks of the window in front its process, whether it is shown, minimised or topmost, and its class, and puts the Dashboard directly behind it, never activated. A maximised window asks the shell whether the taskbar hides itself and on which edges, and the card asks where the taskbar is. To find this program's own windows, opening one that is already open lists every top-level window's class, visibility, owner and program file, keeps none of it, and messages only this program's own windows. The run outside another app's private view (F6) asks Explorer's desktop shell (ShellExecute) or WMI to start this product's own program. When a wait of the window ends, it asks which window is under the pointer and that window's thread, and gives it its cursor only where it is one of this program's own. The popup and the icon's tooltip card answer screen readers about themselves. The one PrintWindow is in a build-only tool. (corrected to match the code on 2026-11-11; amended by the owner on 2026-11-13; amended by the owner on 2026-11-22; amended by the owner on 2026-11-23)  
*tested*: `test_surface_properties.py`

**B14** The product has no web stack: no browser control, WebView, listening socket, localhost server or second runtime. The window compiles against System, System.Drawing and System.Windows.Forms only.  
*tested*: `test_surface_properties.py`

**B15** Where the Compatibility Registry runs (family G), its probes read only the summaries and steps tables' column names, whether folders exist, and whether the summaries database holds any conversation (that a row exists, never a column of one); never a row's content (amended by the owner on 2026-11-23 and 2026-12-13).  
*planned*

**B16** Windows is asked only content-free questions. AppsUseLightTheme, TrayNotify and the notification-area icons' own settings (NotifyIconSettings) are read, never written. To find its own icon among them the product reads every entry's icon number and GUID and, for an entry that could be its own, the program path, and it keeps none of it. The power action asks four more questions. Whether this account holds SeShutdownPrivilege and which sleep states the PC offers are asked when the Dashboard shows the power action's card or turns it on, and while it is armed. How long ago the last input came (a time, never what it was, with no hook) and how many other sessions are signed in (a count, never a user name) are asked only while it is armed. About processes it asks Windows only for ids, parents, creation times and program file paths, never a command line, environment or memory. It asks of every process this account can open before it deletes a folder an update set aside, so as never to delete one a program runs from. It asks of this process's own ancestors, to tell whether it runs inside another app. It keeps none of it. It does not look for Antigravity's own processes: whether the app runs is told by the relay's heartbeat (A30). The watcher asks only whether `agy.exe` is at its default place or in an absolute folder of PATH (C9), and the relay only where the `agentapi` launcher is on its PATH and whether Antigravity's language server file exists. Windows' text size (TextScaleFactor, HKEY_CURRENT_USER\Software\Microsoft\Accessibility) and the administrator's policy values under Software\Policies\AntigravityAutoResume (HKEY_LOCAL_MACHINE and HKEY_CURRENT_USER) are read, never written (corrected to match the code on 2026-10-22; corrected to match the code on 2026-11-11; amended by the owner on 2026-11-13; amended by the owner on 2026-11-22; amended by the owner on 2026-11-23; amended by the owner on 2026-12-13: Codex's home suggestion, its app-and-server pairing and the layout file it kept went with Codex)  
*tested partly*: `test_power_action_windows.py`, `test_antigravity_quota.py`, `test_antigravity_relay.py`

**B17** The layers are fixed. The engine imports no sqlite3, ctypes or subprocess and reaches Antigravity only through its injected adapters. The UI and MCP never import Antigravity's readers. The domain layer is pure standard library. Only listed modules import subprocess (reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_layers.py`, `test_structural_invariants.py`

## C. Network

**C1** The standard edition has no network code at all: no file under src/ and no scripts/*.py imports a networking module. The advanced edition's network code does not run unless a person turns on the capability it belongs to (amended by the owner on 2026-11-10).  
*tested*: `test_privacy_claims.py`, `test_advanced_network_off.py`

**C2** Of the files the standard edition ships, scripts/bootstrap.ps1 is the one that reaches the network. build/ downloads the pinned Python while a release is built. What ships from build/, the install scripts and the setup program, reaches nothing. (corrected to match the code on 2026-11-11)  
*tested*: `test_privacy_claims.py`, `test_setup.py`

**C3** The product has no telemetry, analytics or crash reporting, and shipped files name no unexpected host. The shipped README's badges are pictures on img.shields.io, which a viewer that renders the README fetches and nothing in the product does; the shipped documents (the README and docs) are not scanned for hosts, on purpose. api.github.com is named for two addresses, both this repository's list of releases: the update check's ten newest, and the version picker's pages of thirty (amended by the owner on 2026-10-03 and 2026-11-23).  
*tested*: `test_privacy_claims.py`, `test_privacy_bare_hosts.py`

**C4** No network request happens on its own: there is no update polling, no schedule, nothing at start and no automatic compatibility refresh. (corrected to match the code on 2026-11-11)  
*tested*: `test_convergence.py`, `test_gui_update.py`

**C5** The update check runs only when a person presses the button. It sends one HEAD to a constant releases/latest URL and reads the version from the redirect under this exact repository, rebuilt from its integers. It also reads this repository's list of releases to find a newer pre-release, which it offers with a question and installs only on a yes. Once github.com has answered, it also refreshes the compatibility data as C7 says. The version picker (*Install another version...*) reads this repository's list of releases, up to twenty pages of thirty and no further than the oldest version it offers, each page within 60 seconds and all of it within 400, only when a person opens it and again when they confirm. It installs the version and edition they picked, a release or a pre-release, older or newer, only after that confirmation, which is the yes (amended by the owner on 2026-09-28 and 2026-10-03; corrected to match the code on 2026-10-22; amended by the owner on 2026-11-23).  
*tested*: `test_update_check.py`, `test_convergence.py`, `test_prerelease_offer.py`, `test_version_picker.py`, `test_gui_versions.py`

**C6** The setup download uses HTTPS and at most 5 redirects. Its URL is built from constants and the manifest version, or from a version in the list of releases, rebuilt from its integers. Its host is one of three GitHub hosts. Each redirect is checked against them before it is followed, and where the .NET request cannot be made the final host is checked after the download, which is disclosed. It fetches at most the archive and its .sha256 (amended by the owner on 2026-10-03; corrected to match the code on 2026-11-11)  
*tested*: `test_convergence.py`, `test_update_check.py`, `test_version_picker.py`

**C7** Compatibility refresh runs only on request. It is one GET to a constant raw.githubusercontent.com URL with no query, at most 256 KiB. PowerShell never parses or runs the answer, and the watcher and MCP tools never start the refresh.  
*tested*: `test_compat_bootstrap.py`, `test_compat_surfaces.py`

**C8** Requests carry no product-invented identifier. GitHub sees the IP, the time and PowerShell's User-Agent, which is disclosed.  
*tested for the constant URLs; no custom header exists in bootstrap.ps1*: `test_update_check.py`

**C9** On its own, the product reaches Google only through official `agy`: the usage reading `agy usage --json`, run hidden from the product's own folder when a recovery is due or when a person asks (Retry now, Rescan), at most once in 5 minutes, its answer used for 5 minutes and, while a newer one is taken, for at most 20. It starts no turn and spends no quota. `agy` may check for an update of itself while it runs, which is disclosed. No language-server RPC is called (A31). What else reaches Google is the continuation itself, which Antigravity sends as the person's turn in that conversation (C13) (amended by the owner on 2026-11-10 and 2026-12-13).  
*tested*: `test_antigravity_quota.py`, `test_antigravity_relay.py`

**C10** No telemetry switch is set for Antigravity, for none is measured. `agy usage --json` runs with the watcher's own environment, with no input and its errors discarded, and the one process the relay starts, `agentapi send-message`, runs with the environment Antigravity gave the relay, unchanged, its output discarded unread (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_relay.py`, `test_antigravity_quota.py`

**C11** The installer touches only this product's own plugin folder in Antigravity's config, by name, and only while it carries this product's ownership mark (amended by the owner on 2026-12-13).  
*tested*: `test_installer_antigravity_plugin.py`

**C12** Translations, the panel and the window fetch nothing. The MCP manifest declares no environment or network.  
*tested*: `test_l10n.py`, `test_mcp.py`, `test_plugin.py`

**C13** The continuation becomes the person's turn in that Antigravity conversation and goes to Google with it, and this is disclosed. No MCP tool or skill is offered inside Antigravity in the first release; when one is, whatever it returns goes to Google too (amended by the owner on 2026-12-13).  
*docs*

## D. Privacy and the data it keeps

**D1** Nothing goes to the developer: no prompts, replies, files, ids, credentials, raw errors, titles, paths or statistics.  
*docs*

**D2** State holds ids, enums, counters and times, and its text is bounded and free of control characters. State holds no prompt, reply or error text. Notifications show the conversation title, which is disclosed. (corrected to match the code on 2026-11-11)  
*tested*: `test_store.py`, `test_engine.py`

**D3** Logs are written from a fixed message table. Untrusted values that are not hex or digits are masked. The main log keeps exception class names and no more of an error, and tracebacks go to errors.log. The state directory path and the engine version appear in the logs, which is disclosed.  
*tested*: `test_engine.py`

**D4** The journal holds closed-vocabulary codes and integer flags only. It is bounded to 5,000 entries and 90 days, and it is never read to decide anything.  
*tested*: `test_store.py`, `test_surface_properties.py`

**D5** Diagnostics are exported only on request, to a chosen path, never overwriting, and nothing sends the export. Ids become per-file aliases. Paths, the user name and e-mail addresses are redacted. A Custom message is recorded as set, never quoted.  
*tested*: `test_diagnostics.py`

**D6** A notification holds up to 2 one-line labels of at most 72 chars plus the UUID, and no error or account text. It has at most 3 lines and is XML-escaped. The card shows what the toast shows.  
*tested*: `test_notify.py`

**D7** get_status carries the compatibility summary as codes only and no install path. It does return the settings, including the Custom text, read-only, which is disclosed (amended by the owner on 2026-10-22 and 2026-12-13).  
*tested*: `test_mcp.py`, `test_compat_surfaces.py`

**D8** Values that reach PowerShell travel as environment variables to constant scripts. PowerShell is run by its full System32 path.  
*tested*: `test_pwsh.py`, `test_gui_update.py`

**D9** Errors that reach a front end are static codes, and every refusal carries a code from one closed set.  
*tested*: `test_control.py`, `test_mcp.py`

**D10** Uninstall keeps settings and pending state by default. Purging is opt-in.  
*tested*: `test_installer.py`

**D11** The repository and its evidence use synthetic UUIDs and placeholder homes only, and live evidence is content-free.  
*tested*: `test_repo_hygiene.py`, `test_screenshots.py`, `test_live_evidence.py`

**D12** The language is never inferred from the IP, time zone, user name, country or keyboard layout. Only the first Windows UI language counts.  
*code*

**D13** Users are told never to paste credentials, conversations or unredacted logs into public issues.  
*docs*

## E. Failure behaviour

**E1** The product fails closed: unknown loaded state, unknown usage, an unavailable probe, a missing projection table, corrupted state or a compatibility evaluation that could not run all mean waiting or refusing, never sending.  
*tested*: `test_engine.py`, `test_compat_io.py`

**E2** The product would rather miss a resume than resume twice.  
*docs*

**E3** A corrupt, empty, symlinked or malformed state, a newer schema or an unknown record state fails closed and is never reset. Migration runs only under the watcher mutex, after a forensic copy, in one transaction.  
*tested*: `test_store.py`

**E4** While an older watcher still owns an older schema, only actions that reduce automation work.  
*tested*: `test_control_v3.py`

**E5** A settings file that holds no JSON, is larger than 4 MiB or cannot be read just now is never taken as the defaults. The watcher keeps the settings in force (with none, it builds no engine). A save is refused until the file reads again or Restore defaults sets it aside, and what only shows the settings shows the defaults. A value of the wrong type in a file that reads is taken as its default and refused on write. A gate vector that does not decode reads UNKNOWN. (amended by the owner on 2026-11-22)  
*tested*: `test_settings.py`, `test_control.py`, `test_settings_unreadable.py`, `test_settings_size.py`, `test_self_check_settings.py`

**E6** A turn that never finishes and produced nothing is outcome_unverified, never a success. A turn cut off when Antigravity closed or the PC restarted is never sent into: Antigravity resumes it itself at its next start (Check 8). Unreadable history never becomes "no progress" (amended by the owner on 2026-12-13).  
*tested*: `test_outcomes.py`, `test_antigravity_errors.py`, `test_antigravity_quota.py`

**E7** Uninstall stops before removing anything, registrations included, unless the watcher is definitely not running. A process whose path cannot be read is skipped, never killed.  
*tested*: `test_cli.py`

**E8** Stopping the watcher is always a request. An upgrade waits up to a minute and never kills. Force ends this product's own MCP launchers (by path) and a child the product itself started that overran its bound or did not bring the watcher up. The relay is Antigravity's child and is never ended by the product; it ends with the app or when the person turns the plugin off, and it ends its own `agentapi` child when that overruns its 20 s bound. Where the relay holds the product's files at an upgrade or uninstall, the setup program asks the person to quit Antigravity (corrected to match the code on 2026-11-11; amended by the owner on 2026-12-13).  
*tested*: `test_control.py`, `test_installer.py`, `test_upgrade_handover.py`, `test_antigravity_relay.py`, `test_installer_antigravity_plugin.py`

**E9** Bootstrap runs nothing from the archive until every check passes, and any failure deletes the download. For an older version the state is converted only after the archive passed every check, while nothing from the archive has run yet (amended by the owner on 2026-10-03).  
*tested*: `test_convergence.py`, `test_version_picker.py`

**E10** No skill ships inside Antigravity in the first release (C13). Where one does: if the download fails, the skill stops, and it uses no other source and no hand-assembled install (amended by the owner on 2026-12-13).  
*model*

**E11** Notifications, the tray and the failure-seen file never decide or delay a recovery. The card falls back to the toast when unsure. Turning notifications off changes nothing.  
*tested*: `test_notice_card.py`

**E12** A mutex, stop event or wake event planted by a lower-integrity process is refused. Taking over a running watcher's mutex is not covered, which is disclosed.  
*tested*: `test_named_objects.py`

**E13** An update check that could not ask never reads as "up to date". The check has four answers and four exit codes.  
*tested*: `test_gui_update.py`

**E14** A transient adapter, store or probe failure at logon defers the tick and never ends the watcher.  
*tested*: `test_cli.py`

## F. Footprint on the machine

**F1** The product needs no administrator rights and installs per user only. It adds no service, no scheduled task and nothing machine-wide.  
*tested*: `test_installer.py`

**F2** Every registry write is under HKCU. The writes are the Run value (only if chosen, removed only while it is ours), Software\Classes\antigravity-auto-resume, Software\Classes\AppUserModelId\AntigravityAutoResume.Watcher, and the one Software\Microsoft\Windows\CurrentVersion\Uninstall key that lists the installation in Add or remove programs. That key is AntigravityAutoResume, or AntigravityAutoResumeAdvanced for the advanced edition, never both. It is written only where the installer has kept an uninstaller for it to name, and replaced or removed only while it names this installation (amended by the owner on 2026-10-16; reworded for Antigravity at the owner's word on 2026-12-13).  
*tested per key; code that no other key is written*: `test_cli.py`, `test_notify.py`, `test_plugin.py`, `test_add_remove.py`

**F3** The product's own files are config/, logs/ and relay/ with a provenance marker, program files in the home (%USERPROFILE%\.antigravity-auto-resume, never AppData), a Start Menu shortcut, a Desktop shortcut only where a person asks for one, and diagnostics only where asked. Outside the installation directory are %LOCALAPPDATA%\antigravity-auto-resume\homes\ (empty lock files, one per watched Antigravity home, named by a hash of its path, and one by the folder's identity) and the plugin folder `~/.gemini/config/plugins/antigravity-auto-resume/`. Uninstall removes the plugin folder; -Purge removes the lock files, except those another installation holds (amended by the owner on 2026-11-05, 2026-11-13 and 2026-12-13).  
*tested*: `test_plugin.py`, `test_antigravity_relay.py`, `test_installer_antigravity_plugin.py`

**F4** Paths are confined: an owned directory that is a link or resolves outside the home (NTFS junctions included) is refused.  
*tested*: `test_cli.py`, `test_installer_ownership.py`

**F5** Nothing is destroyed without proven ownership. Per-user singletons are replaced by name and the marketplace is repointed without that proof, and both are disclosed.  
*tested*: `test_installer_ownership.py`

**F6** The processes the product starts are its own (the watcher, the settings window and the bundled Python behind them), `agy usage --json` for the usage reading (C9), hidden and one at a time, and PowerShell by its full path with constant scripts. It starts no Antigravity app and no Codex program. Antigravity starts the relay from the product's plugin, and the relay starts one `language_server.exe agentapi send-message` per request (A2). The Python code starts each as an argument list, and the C# programs give each one quoted command line. On a person's click the product also starts explorer.exe to show the logs folder, hands the guide link to the default browser, and starts a copy of its own setup program from a temporary folder to remove the installation. Inside another app's private view (a packaged app such as Claude desktop), the Dashboard opens again through Explorer's ShellExecute, or through WMI's Win32_Process.Create where Explorer does not answer, and the installer the setup programs run and bootstrap's repair branch run again through WMI's Win32_Process.Create (since v0.6.17); what runs again is this product's own program (corrected to match the code on 2026-10-22; corrected to match the code on 2026-11-11; amended by the owner on 2026-11-13 and 2026-12-13)  
*tested*: `test_structural_invariants.py`, `test_pwsh.py`, `test_antigravity_relay.py`, `test_antigravity_quota.py`

**F7** One instance runs, held by a per-user, per-state-directory mutex, a stop event and a per-Antigravity-home lock. A second watcher exits, the send gate requires the lock, and a second installation is refused (reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_engine.py`, `test_surface_properties.py`, `test_plugin.py`

**F8** The product has no resident helpers: one watcher process hosts the icon, popup and card, with no tray process, supervisor, service, web UI or second engine. The one exception is the send relay: a sidecar in this product's Antigravity plugin, which Antigravity itself starts and stops with the desktop app once the person turns the plugin on. It holds no state and no schedule, sends only what the watcher asks for (one message, into the conversation it names), and never starts anything else (amended by the owner on 2026-12-12 and 2026-12-13).  
*tested partly*: `test_tray_popup.py`, `test_antigravity_relay.py`

**F9** An upgrade or repair never switches recovery back on and never re-adds a removed sign-in entry (--keep-state). An older plugin never replaces a newer install without -Force.  
*tested*: `test_installer.py`, `test_plugin.py`, `test_update_check.py`

**F10** The sign-in launcher starts this installation or the recorded copy. When it finds neither, it starts nothing (amended by the owner on 2026-12-13).  
*tested*: `test_plugin.py`, `test_upgrade_handover.py`

**F11** No skill ships inside Antigravity in the first release (C13). Where one does, it runs bootstrap.ps1 only by its absolute path, after checking the manifest names this product (amended by the owner on 2026-12-13).  
*model*

**F12** An install is held by a named installer lock (including the bootstrap repair branch), a move-aside journal before the first move, rollback on failure, and the root claimed before the first write. State directories are never replaced.  
*tested*: `test_installer.py`, `test_convergence.py`, `test_installer_ownership.py`

**F13** The product uses the standard library only, on the bundled Python. A system Python never sets up a second installation.  
*tested partly*: `test_installer.py`, `test_layers.py`

**F14** The standard edition does not offer starting the watcher when Antigravity starts: a process started from inside the app ends with it (measured for the relay, Check 6), so the setting exists and is not offered. Only the send relay (F8) runs inside Antigravity, doing nothing on its own (amended by the owner on 2026-12-12 and 2026-12-13).  
*tested*: `test_start_with_codex.py`, `test_settings.py`

**F15** The power action is the watcher's own call of SetSuspendState or ExitWindowsEx(EWX_POWEROFF) with no force flag, after enabling SeShutdownPrivilege on its own token. It offers no action to an account that does not hold that privilege. It starts no process, task or service, needs no administrator, changes no Windows setting and never shuts down while another person is signed in.  
*tested*: `test_power_action_windows.py`

## G. The Compatibility Registry's authority

The first release ships no Compatibility Registry for Antigravity: the relay's fresh heartbeat (A30) is the engine gate. These rules bind the registry wherever it runs, and the verdicts they speak of are about the Antigravity desktop version (the owner, 2026-12-13).

**G1** Data can only restrict. A failed local check always wins (INCOMPATIBLE, or FAILED_HERE where the data vouched for the version), and both block every send.  
*tested*: `test_compat.py`, `test_compat_io.py`

**G2** Data may raise only a local PASS, only for an exact version, only to CHECKED or VERIFIED. That changes the word, not what is sent. Ranges only restrict.  
*tested*: `test_compat.py`

**G3** The gate sends on verified, checked or structurally_compatible. failed_here and incompatible block. Anything else is UNKNOWN, which sends nothing, and a failing evaluation fails closed.  
*tested*: `test_compat_io.py`

**G4** VERIFIED needs a cited evidence file recorded on that exact version from a real recovery that exercised the capability. CHECKED also needs evidence. URL citations are not accepted. The build refuses data the validator would refuse.  
*tested*: `test_compat.py`

**G5** Every write of compat-cache.json goes through the validator (controlcli compat-import). The validator refuses the whole document for an unknown format, malformed content, over 256 KiB (checked before parsing), a duplicate key, a non-finite number, excessive depth, a trust-granting range, requires_signature, rollback, a date more than 1 day ahead, or a newer product. A refusal leaves the cache untouched.  
*tested*: `test_compat.py`, `test_compat_io.py`

**G6** The cache is validated on every read. Expired or future-dated data keeps its restrictions and loses its trust. No clock lifts a restriction. A bad cache is ignored, never deleted.  
*tested*: `test_compat.py`, `test_compat_io.py`

**G7** The watcher's report is bound to the executable (path digest, size, mtime). Readers refuse one that is damaged, stale or about a changed binary.  
*tested*: `test_compat_io.py`

**G8** Everything shown to a person or model is a closed-list code, never document text. MCP reads codes only and cannot refresh or import.  
*tested*: `test_compat.py`, `test_compat_surfaces.py`

**G9** Every installed release takes the newest data on main whole. Behaviour tests read a frozen copy.  
*tested*: `frozen_registry.py`

**G10** With the bundled data, the gate decides what it decided before the registry existed.  
*tested*: `test_compat_characterization.py`

**G11** The data is unsigned. The signature slot is reserved and requires_signature is refused. The bounded worst case is recovery stopping for one build.  
*docs for the residual risk; tested for the refusal*: `test_compat.py`, `test_compat_io.py`

**G12** Capabilities without checks stay tier 'unsupported' (amended by the owner on 2026-12-13).  
*tested*: `test_compat.py`

**G13** Reports from others are shown apart, never raise a version to Verified or Checked, and change nothing the product does. The standard edition sends nothing for them.  
*tested*: `test_community_report.py`, `test_compat.py`, `test_compat_surfaces.py`

## H. User control

**H1** The defaults are recovery on, every recoverable category ticked, notifications, card and icon on, the Standard message in the interface language, and sign-in start unless -NoStartup. A fresh state starts disabled until setup enables it.  
*tested*: `test_settings.py`

**H2** Settings are policy only. No setting can retry unknown failures, resolve by title, resend an uncertain submission, force a send, skip revalidation or move an engine constant. Writes are strict: a bad value is refused, never clamped.  
*tested*: `test_engine.py`, `test_settings.py`

**H3** Three surfaces write one settings file through one validator, and only the Dashboard writes the Custom text. update_settings does not offer the engine path, look-back, tray icon, Reduce motion, card, Design or Custom text, and refuses them even if the schema is ignored.  
*tested*: `test_mcp.py`

**H4** Global pause is an immediate kill switch that keeps pending records. It is decided together with the hand-over to the relay: a request the relay has not claimed is withdrawn and the record returns to waiting with its attempt back. A pause over an uncertain submission ends it final (amended by the owner on 2026-12-13).  
*tested*: `test_antigravity_backend.py`, `test_engine.py`, `test_pause_unknown.py`

**H5** Switching a conversation off cancels what waits there, and a cancel is final. Re-enabling does not revive it, and budget restore refuses it.  
*tested*: `test_engine.py`, `test_store.py`

**H6** Cancel always works, covers the whole chain, withdraws a request the relay has not claimed and never stops a running turn (amended by the owner on 2026-12-13).  
*tested*: `test_store.py`, `test_antigravity_relay.py`

**H7** Doing nothing resumes a recovery. A setting can hold a recovery for the person in these cases: a conversation set to Ask me first or Only notify me; a project that Projects that may resume does not allow, or, under either list, one whose project cannot be read; a task the task-changed guard finds changed, set to Hold it for me; a conversation past the context-cost guard's Hold above; and what fell due during a sleep longer than Ask me after a sleep longer than. While Observe only is on, nothing is sent. Don't resume / Don't retry only cancels.  
*tested*: `test_notify.py`, `test_postpone_and_tiers.py`, `test_observe_and_admission.py`, `test_ladder_and_guards.py`, `test_power.py`

**H8** MCP tools that add automation or cannot be undone carry destructiveHint (resume, enable_conversation, update_settings, restore_default_settings, cancel_recovery, reset_recovery_budget, start_watcher, release_hold, clear_recovery_history). pause, conversation-off, retry_now, postpone and turn_off_power_action are unmarked. This is a request, not a lock.  
*tested*: `test_mcp.py`, `test_mcp_v3.py`, `test_postpone_and_tiers.py`

**H9** No MCP tool is offered inside Antigravity in the first release (C13). Where one is: if a marked tool is declined, the model does not run the matching command, never "forces" a resume, and does not work around a missing safety setting (amended by the owner on 2026-12-13).  
*model*

**H10** Clear history only hides rows. Hidden rows count for every cap and duplicate check, and anything that may still change is never hidden.  
*tested*: `test_store.py`

**H11** Switch commands accept only real JSON booleans, so the string "false" never turns automation or the Run value on.  
*tested*: `test_control.py`

**H12** Each recoverable category has its own switch, and a switched-off category is never recorded.  
*tested*: `test_engine.py`

**H13** An explicit interface-language choice wins over Windows and ANTIGRAVITY_AUTO_RESUME_LANG and survives restarts, repairs and updates. Motion stops under Reduce motion, Windows' animation setting, High Contrast, battery saver, a locked session and a closed overflow flyout (amended by the owner on 2026-10-22; reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_locale.py`, `test_tray_icon_motion.py`

**H14** The power action after usage-limit recoveries is off by default and armed only in the Dashboard, once or always. MCP, the icon and a notice may only turn it off or stop it for its batch, and a stop is honoured before anything else is looked at. It acts only when every usage-limit recovery of its batch has ended as the person chose, no recovery is open or followed, Antigravity's summaries have caught up, no Antigravity conversation is running or open, nobody has used the PC for two minutes and a notice's countdown has run out. Anything it cannot read means it does nothing, and it sends nothing (amended by the owner on 2026-12-13).  
*tested*: `test_power_action.py`, `test_power_action_watcher.py`, `test_power_action_control.py`, `test_cli.py`

## I. Release and supply chain

**I1** Releases are built by Actions from the tagged commit, after the full suite. The tag equals the manifest's version. A pre-release tag (-alpha or -beta, then numbered: -alpha.2, -beta.2 and so on) publishes a GitHub pre-release that is never the latest release.  
*tested*: `test_workflow_privilege.py`, `test_plugin.py`, `test_version_rule.py`

**I2** Two jobs are split by privilege. build has contents: read, does not persist its token, and runs repo code. publish runs no repo code and runs only on a tag push. A dispatch is a dry run. No expression is spliced into a run script.  
*tested*: `test_workflow_privilege.py`, `test_convergence.py`

**I3** Every Action is pinned to a full SHA, and Dependabot proposes but never auto-merges.  
*tested*: `test_workflow_pins.py`

**I4** A published version is never replaced. This is the workflow's rule, not GitHub immutability, which is disclosed.  
*tested*: `test_convergence.py`

**I5** Each released version's digest is pinned in scripts/release.json on main from the published file.  
*tested*: `test_convergence.py`

**I6** Bootstrap checks the SHA-256 against the pin, or against the sidecar where there is no pin, and says which. An unpinned -ArchivePath says "NOT checked". Before anything runs, it checks that the archive is this product at this version with no escaping entry. It never announces an unverified archive as verified.  
*tested*: `test_convergence.py`

**I7** Every archive from v0.5.4 on has a build provenance attestation, and users are told how to verify it. The product itself never checks it.  
*code*

**I8** Executables are reproducible (normalised PE timestamp and MVID, built twice with a refusal if they differ). The archive is deterministic (listed files, sorted, fixed timestamps; build/, tests/, config/, logs/ and state excluded).  
*tested*: `test_reproducible.py`, `test_surface_properties.py`

**I9** Archive entries are checked in build, and the checksum again in publish. The required-entry list equals what installed bootstraps need.  
*tested*: `test_convergence.py`, `test_installer.py`

**I10** The bundled Python is pinned by version and SHA-256.  
*tested for the version; code for the SHA-256*: `test_python_support.py`

**I11** The repository manifest declares only skills. The MCP server is added at build time beside its runtime.  
*tested*: `test_plugin.py`

**I12** Updates never go to an older version without -Force, go only to a version resolved under this exact repository, and install with --keep-state. A pre-release the update check offers is installed only when the person says yes to that offer, and the check never offers one older than what is installed. A version a person picks by name with *Install another version...* and confirms, a pre-release too, older or newer, follows the first sentence: older only with -Force, the confirmation being the yes. A pre-release is checked against its published .sha256 (amended by the owner on 2026-09-28 and 2026-10-03).  
*tested*: `test_update_check.py`, `test_prerelease_offer.py`

**I13** Nothing is Authenticode-signed, which is disclosed. Users are never asked to disable SmartScreen or Smart App Control.  
*docs*

**I14** A person runs the live acceptance before each release, and a release needs both halves.  
*docs; not met for every release*

**I15** Safety scans read the whole package through one scanner, imports point down or sideways, and module size ceilings only shrink.  
*tested*: `srcscan.py`, `test_layers.py`, `test_sizes.py`

**I16** English text changes reach every catalog or are marked reviewed. The Korean docs claim nothing the English do not. Every release keeps its changelog section.  
*tested*: `test_korean.py`, `test_privacy_claims.py`

**I17** A user-visible fix ships with its regression test, and a safety change with a test that fails without it. The repository's history is not rewritten. It was rewritten once, on 2026-09-27, to remove personal data from every commit.  
*docs*

## J. Presentation rules that are promises

**J1** Evidence levels are claimed only as earned. They form a closed set, every cited test exists, no row reads REAL ANTIGRAVITY VISUALLY TESTED, and PUBLISHED appears only where the published bytes were driven again (reworded for Antigravity at the owner's word on 2026-12-13).  
*tested for form only; the truth and the PUBLISHED rule are docs*: `test_feature_matrix.py`

**J2** Screenshots come from a generator and synthetic data, are never edited by hand, are not evidence of a recovery, and are regenerated when their inputs change.  
*tested*: `test_screenshots.py`

**J3** No network claim stands without a qualifier. PRIVACY names GitHub and its third parties. The README privacy row admits the download.  
*tested*: `test_privacy_claims.py`

**J4** The roadmap is a direction, not a promise. Limitations are stated up front: the Antigravity desktop app has to be running with this product's plugin on, and the real-world evidence is one run (reworded for Antigravity at the owner's word on 2026-12-13).  
*docs*

**J5** In live acceptance an empty directory is not a pass, a usage limit is never faked and state is never edited, every click is a person's, and the validator checks shape, not truth.  
*tested for shape only*: `test_live_evidence.py`

**J6** Approval prompts are never claimed.  
*docs*

**J7** States are never overstated. A public status is a pure function of the record, never of a setting. failed is final, never "retrying". Overlays apply only to unsent records. unknown never reads as running. outcome_unverified is not a success. "recovered" is used only when our own turn produced progress.  
*tested; the SKILL.md parts are model*: `test_labels_v3.py`, `test_outcomes.py`, `test_control.py`, `test_engine.py`

**J8** Statistics count one final outcome per record, include hidden rows, and show no success rate below five outcomes.  
*tested*: `test_store.py`

**J9** An uncertain submission is reported as uncertain, each notification is raised once, and a record born stopped is announced as stopped.  
*tested*: `test_engine.py`, `test_notice_card.py`

**J10** The countdown only means the watcher looks again. Retry now and budget restore replies keep the "every check still applies" caveat.  
*tested*: `test_tray_popup.py`, `test_control.py`, `test_mcp.py`

**J11** No skill ships inside Antigravity in the first release (C13). Where one does, the model reports only what the command printed, never states a digest itself, and says "removed completely" only after all four steps (amended by the owner on 2026-12-13).  
*model*

**J12** No colour appears without a word. Contrast is 7:1 for text, 4.5:1 for secondary text and accent, and 3:1 for the focus ring.  
*tested for contrast; docs for the rest*: `test_brand.py`, `test_focus_rings.py`

**J13** The compatibility words verified, checked and compatible send alike. Failed here and incompatible block. Unknown is never shown as compatible. Every surface says the gate's word.  
*tested*: `test_compat_surfaces.py`

**J14** The icon stays red until the failure is seen. It goes red only for a certain, unhidden, unseen failure after which nothing started: a failed recovery, one whose attempts ran out, or one handed over to the person. The seen time only moves forward. A sending whose arrival or outcome cannot be confirmed asks for attention instead (amended by the owner on 2026-10-29).
*tested*: `test_failure_seen.py`

## K. The advanced edition's own rules

**K1** The standard edition's archive and setup program hold no advanced code. The archive is built from trees that do not name advanced/. build/edition_audit.py proves it from the two archives' and the two setup programs' bytes in every release build, before anything is kept. No advanced path, file, name or marker is in any entry, a text file, a binary or a zip inside the zip. The standard archive built again from `git archive` with advanced/ deleted is the same file. Every standard entry is in the advanced archive unchanged, with two differences: the settings window, which each edition builds for itself, and the manifest's display name. The publish job checks the listings again.  
*tested*: `build/edition_audit.py`, `test_edition_audit.py`, `test_edition_build.py`, `test_edition.py`

**K2** Updates stay within an edition. An update, and a pre-release the update check offers, fetch the installed edition's archive and check it against the digest the installed copy pins for that edition and version where it has one, and otherwise against the .sha256 published beside it (today every pre-release and every advanced archive). A bootstrap or installer that meets the other edition refuses before anything moves unless the change was asked for and confirmed, and says it first. A change of edition is a reinstall that keeps settings and pending recoveries and starts every advanced capability off. Installing the same edition again over the state an uninstall kept is not a change of edition: like an update, it keeps what is on, what is kept on and every choice. After an uninstall that kept the data, the same edition installed again keeps the advanced edition's choices. Two events turn every capability off: entering the advanced edition from the standard edition, and installing it over advanced state that no uninstall of the advanced edition left (amended by the owner on 2026-10-18).  
*tested*: `test_edition_bootstrap.py`, `test_edition_installer.py`, `test_prerelease_offer.py`
<!-- K2 amended at the owner's word, 2026-10-18: "같은 판 재설치는 그대로 유지" -->

**K3** Arming happens only in the Dashboard. Arming.arm accepts the Dashboard as its actor and refuses every other. It takes one capability at a time, or one together with the capabilities it requires that are not on, in the same confirmation, with every statement involved shown and each confirmed as a single capability is, and a policy on any of them refuses the whole. It needs the statement revision, the generation, the warnings and, for on, the Antigravity version the Dashboard showed, each still holding. Turning a required capability off turns off first what requires it, and a capability whose requirement is not on is off. Every other surface (MCP, the icon, a card) may only turn capabilities off. No MCP tool arms, whatever a client sends, and the one-shot bridge never reaches the plug. A capability that needs another turns it on in the same confirmation, and turning the needed one off turns off what needs it, named first (amended by the owner on 2026-10-15; reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_advanced_arming.py`, `test_advanced_surfaces.py`
<!-- K3 amended at the owner's word, 2026-10-15: "다른 기능도 같이 켜져야 하거나 켜지게 하는 경우 있으면 둘 다 켜지게" -->

**K4** A capability is off by default, and it is advanced because it departs. Every capability starts off, entering the edition turns every one off, and a watched one never promotes itself. departs_from is never empty, and every id in it is a standard the standard edition keeps (0.1-0.7, A-J), so a capability that keeps every standard belongs in the standard edition.  
*tested*: `test_advanced_arming.py`, `test_advanced_registry.py`

**K5** Pause and consent precede every send. While paused no capability sends to Antigravity or starts it; answering what a person asks or directly tells it is not a send. Core puts a send to the plug only after the consent gate. A conversation switched off or a cancelled record is never put to it. A pause that commits after the pre-send look stops a route or channel at the launch guard. A pause stops a capability's process start before any WMI create and a compatibility report before it asks GitHub anything. Every gate, the durable claim and the pre-send look stay core's (amended by the owner on 2026-11-10; reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_plug_points.py`, `test_paused_residents.py`, `test_advanced_start_with_codex.py`, `test_advanced_marker_free.py`, `test_advanced_goal.py`, `test_advanced_report.py`

**K6** A failed measurement is a warning the person confirms, and only policy keys refuse. A measurement a route rests on that failed or has no pass for the Antigravity in force, a grade of FAILED_HERE, INCOMPATIBLE or UNKNOWN, or no Antigravity version known is shown in the statement and confirmed by arming, never a refusal. What refuses is ForbidAdvanced, AllowedCapabilities and ForceShadow (for on) under Software\Policies\AntigravityAutoResume, HKLM and HKCU, read and never written. Together they read as the stricter, and as the strictest where unreadable (the owner, 2026-09-26, replacing decision C7; reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_advanced_arming.py`, `test_advanced_goal.py`, `test_advanced_marker_free.py`

**K7** Tripwires switch a capability off, and re-arming is always possible. Five events turn one off: a new statement revision; a warning the person did not confirm that says what it stands on went wrong (failed here, a local check failed, incompatible, a measurement failed); one of its hooks raising; a send it paid for gone submission_unknown; and, for one that is on, a new Antigravity version. Whatever turned it off, the Dashboard can turn it on again with the statement as it then reads. A capability kept on (K8) is not turned off by these five. A resent continuation found twice turns off what sent it again: the once-more capability, or Keep on's Send again (amended by the owner on 2026-10-03; reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_advanced_arming.py`, `test_advanced_goal.py`, `test_advanced_marker_free.py`, `test_advanced_keep_on.py`, `test_advanced_once_more.py`

**K8** Keep on is set per capability and is off by default. It is set only in the Dashboard, for a capability that is on or watched, after its warning. Send again is set only with it, after its own warning. Kept on, K7's five are shown and do not turn the capability off: a new revision, an unconfirmed warning and a new Antigravity version are noted; a hook that raises costs that one record; a paid send gone submission_unknown is held as core holds one, or with Send again is sent once more under the once-more rules. An Antigravity version or a grade that cannot be read still holds it back (E1). Each is noted once, the most serious kept, until the person confirms again. The person's off, from any surface, always works and clears Keep on. The ceilings stay. ForbidAdvanced, AllowedCapabilities and ForceShadow read Keep on down first, and Send again applies only where AllowedCapabilities also admits the once-more capability (the owner, 2026-10-03; reworded for Antigravity at the owner's word on 2026-12-13).  
*tested*: `test_advanced_keep_on.py`
