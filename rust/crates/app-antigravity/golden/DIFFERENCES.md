# Differences from Python 0.1.2

Transcripts with edited or retried messages, and a stop left over from what they replaced, are compared with Python 0.1.3
(`export_rewind.py`, 900 transcripts): no difference.

The model and quota that a stop itself names in the scan, and the Orchestrator ids that nothing is sent on with, are
compared with the Python that followed 0.1.3 (its second outside fix): no difference. The check before a send and the
relay follow the same rule by their own tests, with no recorded answers: the model of the stop while that stop is the
conversation's latest, else the model that answered last (`modelchoice._stopped_model`). They are stricter in two things:

- Steps that cannot be read leave the model and its quota unknown. Python then takes the model that answered last, but those steps can hold a stop on another one. So does a newest error step whose bytes are no message.
- The relay compares the model that is left with the conversation once more, right before the start. Python's relay looks only at the form of the chosen id.

The other differences:

- When a running Desktop cannot be opened, host_proc::antigravity::discover returns Unknown. Two distinct signed copies give Ambiguous. Python can fall back to the default folder in either case. Its version cannot establish which running app would receive the message.
- models::pool_room requires the requested room even in an idle window with no reset time. Python accepts any positive remainder there. A small remainder cannot establish enough room for the requested work.

Counts refer to the exported cases. Some checks count fields or projections, so their totals overlap.

- Error payloads with a private number key (2) are damaged because the key can be mistaken for a JSON number.
- An oversized error model (1) cannot select the pool for a send.
- File request times (4) remain unknown when blank, malformed or nonfinite because zero is a possible timestamp.
- Incomplete delivery history (46) cannot establish that no matching input or later turn exists.
- Unknown planner status (2) cannot prove completion.
- An impossible quota fraction (44) is an unreadable reading: it opens nothing by itself. A stop's own reset that has passed still opens the pool, as after any reading that failed. Python takes the number at its word.
- Conflicting resets (208 evidence checks, 2 combinations) hold the pool until the latest of them has passed, also against a good reading. After that every stop's own reset has passed, whichever stop was the newest, and the pool opens like after an agreed one. **Here Rust allows what Python does not**: Python waits for a live reading, for good where an old conversation holds a stop without a time and `agy` cannot be read. The rule kept is the maintainer's of 2026-12-13, only after the reset written in the stop. This is said of the quota that stopped. The other quota, which a chosen model sends on, is judged by the live reading alone, as in Python (`_quota_now`), whatever stops it had.
- Unknown readiness (593 checks) stays unknown where Python returns a negative readiness flag without establishing exhaustion.
- Unreadable version numbers (1) cannot prove compatibility outside the supported integer range.
- A NUL in a workspace (7) cannot be passed as a Windows path.
- Ambiguous Windows case folds (455) cannot establish that two directories are the same.
- CLI run failure words (39) distinguish a moved stop from an exception or a late guard. Neither implementation writes a prompt.
- A noninteger nesting depth (42 projections) cannot establish which conversation owns a stop.
- Missing idle or killed flags (149 fields) remain unknown. This keeps 19 possibly running conversations busy and excludes 2 possible stalls.
- Judging a stop needs the newest step (14), a known flag (48) and at least as many steps as turns (22) to pass the final check.
- A time before 2000 (33 judgments) cannot identify a current turn. This changes 8 passed-over results.
- Uncertain summaries (13 passed-over results) require another look before classifying a stop.
- Invalid JSON requests (19) fail at the document boundary even if Python can read a nonfinite number.
- A receipt with a 30-digit exit code (1) cannot describe a child process.
- The watcher checks the conversation and short marker before publishing (286 preflight refusals). The Python fixture calls the inner send function directly.
- A fault releasing the guard (10 cases) preserves the specific earlier reason. In one case an existing attempt makes the outcome unclear.
- Rust retains request and attempt markers because a relay can wake holding a copy. Read-only creation protects them from the Python sidecar's age sweep.
- A legacy relay can erase its own claim after an hour. On that route a withdrawal cannot rule out an earlier send, and a negative reply can only within half an hour of the request. A routed refusal or withdrawal has no age limit.
- A backward or invalid clock during withdrawal cannot establish the order of the claim and the request.
- Model switches require a matching relay capability, a recognized pool and the reserved choice. An unsupported or changed choice must never spend the default pool. The chosen id needs a pool by its prefix. The model that is left needs only a known quota, so an Orchestrator can be left and never chosen, as in Python.
- A message of the edition's own that names a model is refused by the relay. Python's relay would send it, though nothing there writes one.
- The request folders are read for what still waits (`raw_pending`). Python always answers 0. A request that cannot be read, one from later than now or one of another home leaves the reader's count unknown, since it may be a message that is still on its way; the shared engine then goes by its own records, as Python does with its 0. A file no relay takes, and a request that has run out, count for nothing.
- A listed conversation with a damaged row, or more than 20,000 of them, leaves what runs and what waits unknown.
- The binding of a message needs a picture that did not change while it was read.
- A folder name with a capital letter newer than Unicode 16 (48 letters) can get another project key.
- A subagent whose named parent row is missing leaves whether an `agy` holds it open unknown (after probing the named parent's lock) instead of closed. Python returns false when the parent row is absent.
- An unreadable desktop history still refuses a CLI send on a live reading alone, because that unread desktop database could hold a quota stop newer than the reading. Python only blocks `ai_credits_safe` on `extra_unread` (`agy`'s own store).
- A chosen-model send also verifies `pool_room(minimum)` against the fresh live reading and checks non-finite timestamps fail-closed.
- A program file Windows cannot judge (not a program at all, or damaged) leaves its signature unknown instead of "not signed". Either way its version counts for nothing, so no send opens on it.
- An error step that nobody can read holds a quota while it may be a newer stop than all that can be read: one with an earlier step time than a stop of that quota, in its own conversation or another, holds nothing. Python passes over it always (12 of 560 comparisons in `stops.json`). A conversation of more than 1,000 errors counts as holding one. `agy`'s gate goes by the same rule. Bytes that were cut or are no message count as such a step, like a payload that is too large.

- Early reset needs an identified record, a known blocked pool and stop time, and a positive reading taken after the probe began and at or after the stop. The two readings themselves as well as their looks must be five minutes apart. Python counts look times and accepts a missing stop time or pool (11 probe events in `early.json` are held as unknown). An inaccessible Pending collection has an unknown waiting count instead of zero.
- Reset messages keep an unknown adoption or count separate from a count that is not due, and an unknown conversation setting cannot hand a message to core. A reading older than the last one, or a missing reset time on a partly spent open window, cannot establish a new reset. Unknown families, impossible counters and unreadable bucket contents cannot open an occasion. A record with a launch or a sent time cannot become waiting without a proved release. These checks account for 37 stricter projections in `resets.json`.
- Capacity retry requires a known admitted record and chain start; a same-pool fallback needs a known current pool, current model and switch ledger, so an unknown model cannot overwrite a person's own choice. Unknown attempt counts and capacity flags remain unknown rather than zero or false (6 stricter projections in `capacity.json`). Both capabilities share the exact model listing and paid-use guard; fallback does not count a spent quota as a pool-switch stand-aside.
- A queue or Chat message cannot be handed when the conversation setting is unreadable (2 cases in `messages.json`); neither an ambiguous validation nor an unknown ordering, record or launch can prove it is safe to send. A held first prompt still occupies its queue when watched, and a known pending wrap-up or recovery takes precedence over ordinary messages. Unknown delivery ends a repeating series. A series whose count was lowered to what was sent already is over at once, where Python sends one more when it is not late.
- Wake planning keeps missing times and unreadable sources distinct. A known occasion in another conversation can still be counted. An alternate pool cannot wake for a held recovery, a pick of the wrong pool, or before the person's postponement, and an unreadable permission cannot keep a timer set. Six stricter projections occur in `wake.json`.
- Anchor requires actual fraction readings for a full idle window, fresh timestamps, a known switch ledger and daily counter, and explicit observe-only and guard answers before reservation. Neither a future start stamp nor an unreadable running turn establishes an idle pool (6 stricter projections in `anchor.json`). The actual fractional reset time is checked before recording its integer stamp. A failed or unverified launch consumes its occasion. Every bucket that names a window has to call it idle, and the pool itself has to be available; Python goes by the last bucket. A first look older than half an hour (a PC that slept in between) no longer counts as one of the two, and a time of day passed that long ago is over.
- Power follows only a newer user-input ordinal, including a recovery's named input. A supersession without a proved newer input, an unknown interruption state, an unreadable pending failure, or ambiguous cutoff times leave the task unknown. Unknown task or queue evidence cannot meet the power gate (5 stricter projections in `power.json`, and 4 in the earlier `adv013_turns.json`). The existing transcript projection and `turns::judge` are reused; the chain walker is shared by the old and new entry points.

## `agy`

- A stop without a readable time holds until its own reset. A newer stop whose time is known must still be older than the reading. Python's unknown time drops that second check.
- A reading must name both windows of the pool. Python's `_quota_now` asks only for `available`.
- An earlier claim on the same stop whose end is unknown answers `cli_run_refused`, and nothing is sent.
- `agy usage` may take 90 seconds (Python 30). After one failure it is asked again after 60 seconds, and after a second in a row after 300 (Python 300 each time), counted from the end of the try that failed. Meanwhile the reason of the failure is told, where Python says `agy_reading_pending`. It survives a restart.
- The last good reading is kept through a failure and shown for up to 20 minutes with its age. No send goes by one older than 300 seconds, and a send always asks anew.
- A run gets `USERPROFILE` set to the profile it was opened with. The rest of the environment is the product's own, as in Python.
- `Usage.paid` means that our run keeps AI credits off, from the version measured to obey its settings. It does not say what the person's own setting is.
- The scan reports a conversation of `agy` that also has a history on the desktop as unread (`two_histories`). Python leaves it out.

## Advanced readings (adv013)

- Keep going uses the measured `update_steps` plan and known turn progress; unknown plan/turn/timestamps or admission never authorize a send. Its count and ordinal are reserved before launch (even if delivery is unconfirmed), because only a marker proves arrival; Codex counts at the queue's receipt. An edited message gives turn numbers out again, so a lower number that ended later is a new turn. No Codex-specific active-goal reader is assumed.
- Subagent follow-ups require `parent::Telling::Now` and a confirmed failed child or a child known to be interrupted, and unknown outcomes never become failures. The unmeasured route needs two whole, consistent looks; mentions are reserved with the actual parent claim, since no receipt can prove which words went.
- Parallel dispatch is capped at two on Antigravity, as only two concurrent sends were measured. An option or count that cannot be read leaves one at a time, as in Codex; an unread claim census starts nothing. A send that starts alone is an ordinary one and spends none of the capability's count. An ended wait with unknown delivery blocks that conversation and trips off parallel dispatch before the next serial claim. Daily, pace and capability units are reserved before each launch.
- Longer messages use the measured 30,000-character marked payload (29,956 with the short Antigravity marker) and count the actual Windows launcher path, prefix, model, conversation and escaped argument including NUL. Codex reserves 600 units for its different arguments; the actual Antigravity line determines fit. The advanced relay needs a 30,000-character and 128-KiB UTF-8 JSON bound; the standard 4,096 / 64-KiB bounds stay in force. Words that begin with `-` go with one space before them, as the standard edition's do: `agentapi` has no end-of-options mark.
- Steer requires the measured `NextInvocation` setting and the same running turn; a current tool receives the line after its invocation, an answer receives it only after explicitly acknowledging the wait, and the product never changes the setting. Unlike Codex IPC, only the exact marker makes delivery seen; an ended relay child leaves it unconfirmed, which is never sent again and holds no place.
- Compact-then-continue is manual only: the person's `/compact` leaves a user input, type-23 checkpoint(s), reason 9, known idle and nothing after it. A prior context-window failure must be established separately (none was measured); no guessed error or headless compaction is admitted. A `/compact` that the person interrupted is waited past, as in Codex, but one with other work in its turn does not count. A newer person input ends it, and a claimed compaction consumes the failure even when delivery is unknown.
- The added pair order leaves the original reset and chat/queue gates in place. Child lines compose into one eligible automatic continuation; a person's Reset, Queue or Chat text stays verbatim, so a child notice must be reconsidered at a later eligible event. A failed composition lets the primary continue and leaves the child unmentioned. An offer that cannot be read holds every other one that it could have gone before. Keep-going stands aside to a person's due message, which ends its current series if it arrives as new input.

- A power task needs a stable picture, known summary flags, a matching last user input and readable ordered steps. A newer database turn missing from the transcript can hide more work. An error may be absent from the transcript, but cannot then confirm a normal end. The chat page's display status is never evidence for power.
- Chat refuses unknown visibility and changing files. Missing annotations in a damaged summary cannot prove that the person may see the conversation. The ordinary transcript parser's depth and reserved-key restrictions also apply to chat and counts.
- A token cursor includes the Windows file identity. Python checks shrinkage and the root, which miss a replacement of equal or greater length. A file changed during a read gives no counts or cursor. A partial desktop list cannot exclude duplicate CLI copies. An unreadable file in a complete list shadows only its own twin.
- A nonfinite time or fraction, a fraction above one, or an invalid model choice cannot establish an idle window or an occasion to use it. The caller supplies local calendar conversion and the last recorded stamps. Wrap-up keys require a valid conversation ID so damaged rows cannot name a continuation.
- `wrapup::switch` goes through `switching::decide`: it too needs `credits_safe == Some(true)`, and the room asked for even in an idle window.
- A bucket that gives an amount instead of a share never shows that the window of a wrap-up was renewed, since an amount does not say how much of the window is used.
- `switching::decide` and `switching::recheck` require `credits_safe == Some(true)` (deferring with `ai_credits_not_safe` before listing or returning `false` on any doubt) so paid use is never switched on. Python's `poolswitch.py` has no credit check of its own and relies on `usage.ai_credits_spend_prevented` on Desktop and `CliBackend.credits_safe` / `_quota_now` / `_settings` on `agy`.
- `plan::newest` and `plan::has_progress` (for `keep_going`, against v0.6.26, since no Python here reads a plan): the plan is the input of the newest `update_steps` call, and a call that was cut off or is of another shape is unreadable. A done answer with words and a done `run_command`, `write_file` or `edit_file` call are progress; no MCP call was observed, so other tool calls remain unknown where v0.6.26 counts MCP calls. A plan call with a key twice is unreadable.
- `antigravity_io::reader::history::outcome` (`TurnEnd.progress` and `TurnEnd.only_compacted`): `progress` is `Known(true)` only for a `DONE` planner response and `Known(false)` only for an ended turn in a whole, ordered history whose steps and transcript contain only types 14, 17, 23 and 101; tool calls, non-DONE answers, running turns and partial histories stay unknown (Python's `turn_observation` returns `bool(planner_turns)` for any planner row and `False` otherwise). `only_compacted` is `Known(true)` for a whole, ended `/compact` turn (one or more type-23 steps after the message, nothing else, no transcript answer or error) and `Known(false)` when whole with a step 15, 17 or 132 (Python's `AntigravitySource.turn_observation` omits `compaction_only`). Such a turn counts as completed, not as running for good as in Python, once a later message follows it or the list shows it at rest with termination reason 9. While the list says that the conversation works, the last turn's `progress` is unknown even after an error.
- `settings::queued_delivery` and `antigravity_io::data::settings::queued_delivery` (no Python reader): absent `userSettings` or `queuedMessageDeliveryStrategy` answers `WhenIdle` only in a valid JSON object with no duplicate keys; missing files, links, oversized files, non-objects and unknown values answer `Unknown`.
- `parent::of` (for `subagent_parent`, against v0.6.26): a parent is told only where the list is whole and every child of it is known to be at rest. A child that the app may take up again (`killed`, cut off) leaves that unknown.

## Plugin folder and relay memory (rows 13, 15, 16)

- Removing the Antigravity plugin (`antigravity_plugin::remove_antigravity_plugin`, `plug-inst`) requires either the installer's `.resume-owner`/`.resume-files.json` proof or a byte-exact match against a published Python plugin (`0.1.0-alpha`, `0.1.0-beta`, `0.1.0` to `0.1.4`, each in the editions it was published in; `antigravity-plugin/src/published.rs`). Python accepts any folder whose `plugin.json` names `antigravity-auto-resume`. `plug-inst` also refuses an Antigravity payload whose `sidecar.json` edition disagrees with the presence of `skills/antigravity-auto-resume-advanced/SKILL.md`, and deletes empty `sidecar_data` through a verified non-reparse directory handle while pinning its parents.
- `plug-inst` refuses a home, state or plugin path with `~` in a folder name (it can be a short 8.3 name), and one below a junction or link anywhere up to the drive. Python looks for links only at `.gemini`, `config` and `plugins`. The plugin step of setup and removal fails there and changes nothing.
- `plug-inst` prepares and keeps its copies in the app's state folder and moves them, so that folder has to be on the drive of `.gemini`. Python prepares them inside the plugins folder and works with an app folder on any drive. On another drive the plugin step fails with "different volumes" and changes nothing.
- `host_proc` refuses a running Antigravity or language server whose file was changed in any way after the program started, the time of its last change included. Windows sometimes moves that time by itself, and no stamp tells that from an update that kept the old times. Python does not look. A person sees Antigravity's relay as not on, and nothing is sent through it, until Antigravity is started again.
- `antigravity_io::relay::plugin::plugin_copy` rejects paths containing `..` as unreadable (`forbidden::is_forbidden`), checks local bound paths via `bound_home`, and compares product directories by Windows `FileId`. It never returns a looser answer than Python.
- `antigravity_io::relay::seen::read_relay_seen` rejects duplicate JSON keys and nonfinite JSON numbers (`NaN`/`Infinity`) at the document boundary where Python's `json.loads` accepts them; `write_relay_seen` pins every parent directory against non-local links and refuses a link or directory at the target before replacing it atomically. Valid documents match Python's `write_json_atomic` output byte for byte.
- `doctor` says that Antigravity seems to run where Windows does not say which program it is, and counts that as a problem. Python calls it closed.

## Rescan

- `rescan::judge` stays unresolved (`projection_stale`) when the cross-file read did not stand still (`history_settled != Some(true)`) or when an incomplete transcript is paired with a fresh summary flag, rejects duplicate or oversized (> 1,000,000) database step indices as `unreadable`, and fails closed to `out_of_time` if an active deadline has a missing or non-finite clock (5 stricter projections in `rescan.json`). Python's `_desktop_judge` does not check cross-file stability, ignores duplicate step indices, and lets IEEE `NaN > deadline` evaluate false.

## The shared engine with our answers (`aar-product`, 2027-01-01)

- The store has the index `sqlite5_one_open_reservation`, which the published stores do not have. No data and no answer changes, and the published Python opens such a store.
- The hidden setting `start_with_codex` is written under the app's name, `start_with_app`, and read under both. A Python version after a way back finds no value and takes its default, off. No screen offers it (`NOT_YET_OFFERED`).
- A failure that is no used-up limit goes on by a reading taken after the watcher first asked about that failure (`aar-product/src/rules.rs` `FirstAsked`). Python takes one from after the failure was found; the first question comes after that, so ours is the same or a moment later. After a restart both start with a new reading.
- An `agy` reading of 5 to 20 minutes ago that says nothing is left holds its pool until the next reading came or failed, as in Python. One that says something is left opens nothing at that age, where Python lets a passed reset open the pool with it: here the passed reset opens it alone (`antigravity-cli/src/reader.rs` `Glance::fresh`).
- The person edits a message that stopped and tries again: the new attempt has the old step numbers and another time. While the app's files do not tell the same yet, which of the two stands is unknown, and nothing is sent (`reader/notes.rs`).
- The word kept for a refusal by the relay before anyone took the request is the same as in Python; the words the watcher keeps in memory about the relay's last answer also name the relay (its pid and start), so an answer of a relay that ended is not held against the next one.

## Published engine tests

- Python falls back to the folder of `agy` when the product folder is missing. Rust requires the state folder and profile to exist before it accepts a program (`antigravity-cli/src/process.rs`, `Program::found`). A missing state folder cannot hold the shared reading and its lock.
- Python lets a quota child run without a job if Windows refuses the job. Rust starts it suspended and refuses an uncontained run (`antigravity-cli/src/job.rs`). Otherwise an updater could outlive the read or open a window.
- Python can forward a flat legacy snapshot when its caller names no pool. The standard Rust product has two pools. An unnamed pool cannot establish that a reset belongs to this conversation (`app-antigravity/src/quota.rs`, `pool_ready`, and `car-appjoin/src/usage.rs`, `Stopped::of`). A reset alone must never open the other pool.

## Commands

- 0.1.4 starts any `agy.exe` it finds or is told of. Rust starts one only while Windows trusts its signature and the signer is Google LLC (`aar-bin/src/finder.rs`), and asks again before every start (`antigravity-cli/src/process.rs`). One that is found and not trusted is told as not found: the health check has no word for it, and for the person the outcome is the same, since a temporary error is not continued without a reading.
- `downgrade-state` of 0.1.4 can write the schemas 2 to 5 of Codex Auto Resume. No version of this product ever had a store below schema 6, so Rust offers none (`car-store/src/downgrade.rs`).
