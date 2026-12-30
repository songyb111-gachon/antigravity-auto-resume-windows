# Published Windows stores

These are synthetic homes written by the Python releases. Work on copies. Opening
a live SQLite file can create sidecars even when the reader changes no rows.

| Tag | Core records | Core schema / PRAGMA user_version | Settings config_version | Extra store |
| --- | ---: | --- | ---: | --- |
| v0.1.0 | 35 | 6 / 6 | 2 | none in this sample |
| v0.1.1 | 35 | 6 / 6 | 2 | none in this sample |
| v0.1.2 | 36 | 6 / 6 | 2 | home-config/advanced/advanced.sql, user_version 10 |
| v0.1.3 | 36 | 6 / 6 | 2 | home-config/advanced/advanced.sql, user_version 10 |
| v0.1.4 | 36 | 6 / 6 | 2 | home-config/advanced/advanced.sql, user_version 10 |

## Reproduce

Run from `rust` on Windows with Git tags and Python 3.13 available. Pick fresh
output directories. The generator refuses to replace an existing directory.

```powershell
foreach ($tag in 'v0.1.0','v0.1.1','v0.1.2','v0.1.3','v0.1.4') {
    python -B fixtures/published/make_published.py --python python --tag $tag --out "target/scratch/check/$tag"
}
cargo test --offline -j 3 -p app-antigravity --test published
```

`plugins.json` holds the SHA-256 of every file of every published plugin, the two pre-releases included, in each
edition it was published in: the tag's tree, the release's own step on it (`declare_mcp_server` writes the edition into
the manifest), then the tag's own `install_antigravity_plugin` for the example home, into a scratch folder.
`antigravity-plugin/tests/published.rs` holds `src/published.rs` to it. Pick a fresh file:

```powershell
python -B fixtures/published/make_published.py --plugins --out target/scratch/check/plugins.json
```

Each run archives the tag's source and plugin with `git --no-optional-locks archive`.
The worker imports from that archive in a temporary home under `target/scratch`.
Only the samples from v0.1.2 on put the advanced package beside the standard package, as
edition detection requires. Time, UUIDs, token generation and relay PID are fixed.
The worker of a sample opens no conversations and runs no setup, watcher, plugin update or CLI.

The repository tracks no database and no folder named `config` or `logs`
(`tests/test_repo_hygiene.py`: such files would be somebody's own state). So
each store is kept as its dump: two identifying pragmas as comments, then
Python's `Connection.iterdump()` after closing the writers. The generator
restores every dump and refuses one that does not give the same dump again.
`config` is kept as `home-config`, `logs` as `home-logs`. A home as the release
left it, with its databases:

```powershell
python -B fixtures/published/make_published.py --home --tag v0.1.2 --out target/scratch/home
```

Compare two fresh directories by relative name and bytes. Git keeps every
fixture byte for byte (`.gitattributes` here). The generator rejects sidecars,
host paths in UTF-8 or either UTF-16 byte order, and trees of 1,000,000 bytes or more.

## What to preserve

* `state.sql` is the store that comes from `Store(migrate=True)`. The generator uses
  `set_enabled`, `set_thread_enabled`, `set_thread_tier` and `enrol_conversation`
  for consent and exceptions. It calls `register` with `ids.interruption_id`,
  then `reserve_detailed`, `correlate`, `update`, `release_claim` and the
  schedule, cancellation, budget and rescan methods. SQL is only used to read.
* After reopening, `facts.json` lists the readers in `fn`. Look up a scenario in
  `store.named_records`, then match its interruption ID in `store.records.items`.
  Each item combines `Store.all_records` with `machine.describe`. Keep thread,
  turn, ordinal, timestamps, home, both pools, marker, retry schedule, gates,
  holds and budgets. A due poll has passed its retry time. It still needs its
  gates checked. Unknown usage or pool supplies no permission to send.
* Keep the submission time and attempt even when delivery is uncertain.
  `chain_parent` has a correlated completed turn and a recovered outcome.
  `chain_child` carries the parent's identity and continuation count. In 0.1.0
  the recovery turn itself identifies the child. Later tags accept a separate
  `user_turn_id` at registration. The event list includes both rescan retirements
  and a recheck. Hidden history and disabled threads still have records.
* `Paths.claim_home` and `ensure` write ownership markers. `config.save_settings`
  and `load_settings` cover preferences. `OnceWords.put`, `RelaySeen.look` and
  `Store.ask_usage_check` write the other config files. 0.1.2 includes global,
  category and conversation wording. Its `AdvancedState` uses `move`, `set_option`,
  `set_wording`, `set_global_hourly`, `set_keep_on`, `record_pool_switch`,
  `add_prompt`, `add_record` and `change_prompt`. One prompt waits for a turn,
  another is ready with a waiting record. Neither has a launch claim.
* `relay.request_send` stops at the first receipt poll. The tag's sidecar
  `Relay.beat` and `handle` write heartbeat, sent and expired receipts, events
  and claim files. The store checks are real. Desktop liveness, idle state,
  failure matching, plugin enablement and the child process are simulated.
  A sent receipt alone cannot establish delivery. `plugin/` holds the tag's
  manifest and the documents from `render_plugin_commands`.

## Limits of the releases

All 26 writable states survive a checked reopen. The 27th, `resumed`, is a
legacy read-only value in `domain/vocabulary.py` and `domain/states.py`.
No tag exposes a rescan import. `Store.rescan_apply` requires an existing row
and supports retired, rechecked or unresolved. The older two tags lack
`cli_sessions.home_key`, so they receive the same synthetic CLI digest as an
input to `register`. Only 0.1.2 computes it through that advanced function.
All three setup scripts remove the copy journal after a successful install
(`build/install/install.ps1`, `Remove-OwnedItem $Journal`). There is no
interrupted-install journal in these homes. Setup was never run.

## Measured compatibility

All three core stores report `readable_from() == 5` and application_id
1128334853. Comparing every `PRAGMA table_info` tuple found identical names,
order, types, constraints and defaults. There are 57 interruption columns,
5 settings, 3 threads, 12 events, 17 watcher_status and 5 notices columns.
SQLite also maintains sqlite_sequence. The schema is in each state.sql.

The category defaults to usage_limit. Home and pool keys and chain_origin_id
default to empty strings. The explicit numeric defaults are zero for recovery
attempts, no-progress count, user participation flags, legacy, withdrawal
deletion and failures, chain start and count, budget resets, retry-now count,
usage-unavailable seconds, settings.observe_only and events.flags. Other
columns have no explicit default. Loading settings from empty homes also gave
the same 71 values, including four recovery attempts, automatic tier, normal
retry timing, standard wording and system theme.

For each direction below, restore only state.sqlite to a fresh directory, dump it,
import the reader tag in isolation and use `Store(directory, migrate=True,
check=True)`. Read all records, close, and compare both pragmas and all dump
lines. These measurements cover the core database only.

| Writer | Reader | Rows read | migrated_from | Changed fields or schema |
| --- | --- | ---: | --- | --- |
| 0.1.0 | 0.1.2 | 35 | None | none |
| 0.1.1 | 0.1.1 | 35 | None | none |
| 0.1.2 | 0.1.0 | 36 | None | none |
