# The standard home across the Python and Rust builds

Paths are relative to the product home. C means `config/`, R means `relay/`.
Rust references start at `base/src/rust/crates/car-<crate>/src` for shared crates and
`crates/<crate>/src` for product crates. The table is a source inventory, not a live installation test.
Python names come from `config.py:86-135,239-264`, `store/schedule.py:169-200`,
`antigravity/relay.py:109,181-254` and `sidecars/relay/run_relay.py:109,337`.

| Python file or folder | Rust reader or owner | Compatibility |
|---|---|---|
| Home, C, `logs/`, C`advanced/` and their `.owned-by-antigravity-auto-resume` markers | config/paths.rs:462,485,609,680 | Same names. The installation marker and state ownership are distinct checks. |
| C`state.sqlite`, `-wal`, `-shm`, `-journal` | watcher/app.rs:547, store/session/opening.rs:82-112 | SQLite owns sidecars. Same application ID 1128334853, schema 6, six application tables including notices and watcher heartbeat. Extra Rust table below. |
| C`state.v*-backup-*.sqlite`, `state.sqlite.restoring` | store/session.rs:335, store/pick.rs:77,146 | SQLite backup and staging names. No normal startup import of arbitrary backups. Rust also locks `.state-new.lock` for initial publication (store/schema.rs:163). |
| C`advanced/advanced.sqlite` and sidecars | store/reservations.rs:137-185 | Read-only projection of outstanding reservations. No standard writer. Other advanced files and `accounts/` have no standard state reader (config/paths.rs:609,627). |
| C`settings.json`, `settings.*.json.tmp`, `settings.unreadable-*.json` | policy/settings/reading.rs:43, control/aside.rs:195 | JSON version 2. Temporary files and set-aside copies are not settings inputs. See key differences below. |
| C`usage-checks/<id>`, `early` | store/schedule.rs:314-357,595 and schedule/requests.rs:27-55 | ASCII time, optional rescan source. Rust adds a source and nonce to ordinary requests, a publication lock and temporary file. Python reads the first word for time. Same early timestamp. Rust also tracks acknowledgements in `usage-answers.sqlite` (store/schedule/requests.rs:91, product/names.rs:139). |
| C`once-words.json`, `failure-seen.json`, `power-action.json` | control/oncewords.rs:4, seen.rs:160, power.rs:177 | Same JSON names for one-off wording, acknowledgement and an armed action. |
| C`status.json`, `selfcheck.json` | watcher/health.rs:156, app.rs:809,846 | Status is output for other tools, not recovery input. Same JSON self-check read back at startup. |
| C`relay-seen.json`, `desktop-compat.json` | antigravity-io/relay/seen.rs:14-19, compat.rs:24 | Same JSON formats. Readers available in the product libraries. |
| C`compatibility.json`, `compat-cache.json`, `split-chains.json` | config/paths.rs:367-372, watcher/join/maker.rs:188,236 | Legacy Codex paths. No standard Antigravity recovery reader identified. |
| C`strings-cache.json`, `edition-left.txt`, `sign-in-left.txt`, `reopen-after-update-*.txt`, `update-unsaved-*.txt` | config/paths.rs:523-594 | UI and installer files. No standard recovery reader. Same applies to abandoned temporary replacements. |
| `logs/auto-resume.log` and rotations, `errors.log`, `antigravity-start.log`, `launcher.log` | config/logbook.rs:282,372, control/diagnostics.rs:31-36 | Text logs, same base names. Diagnostics reads tails. No dispatch input or byte equality promise. |
| R`heartbeat.json`, `stop.json` | antigravity-io/relay/mod.rs:127, antigravity-plugin/stop.rs:35 | Same heartbeat and wake hint. Rust advertises additional capabilities in `takes` (app-antigravity/relay/document.rs:161). |
| R`requests/<id>.json` | antigravity-io/relay/worker.rs:355, app-antigravity/relay/document.rs:134-138,272 | Same v2 envelope. Rust also uses `requests_bound/` when advertised. Python only takes `requests/`. |
| R`claims/<id>` and attempt markers, `results/<id>.json` | antigravity-io/relay/traces.rs:31-47, worker.rs:175-211,266 | Same claim names and JSON receipts. A receipt alone cannot prove a conversation turn. |
| R`relay.jsonl` | antigravity-io/relay/worker.rs:215 | Append-only event lines. No recovery reader. |
| `*.json.lock`, home locks outside this tree under `antigravity-auto-resume/homes/` | policy/settings/mod.rs:503, platform/names.rs:83-111, homelock.rs:231 | Lock names, not serialized consent. Path digest and `id-*.lock` identify the home. |
| `antigravity-auto-resume.ico`, `runtimes/chosen.json`, runtime manifests, install journal | watcher/app.rs:767, config/paths.rs:482 | Icon and installation metadata. No Python runtime selection or setup journal replay in the joined engine. |

## Measured differences

* The only extra dump statements on opening are `sqlite5_one_open_reservation` and
  its 3, 3, 4, 4 and 4 rows in release order. Rust derives them to serialize competing
  senders (store/reservations.rs:13-34,92-104). Python ignores the table.
* Re-enabling marks two submitting rows, one queued row and one uncertain
  submission with `withdraw_reason=paused`. Python keeps the value. Rust refuses
  a late launch after the pause (store/policy.rs:431-436, claims/release.rs:61-63).
  The new recovered, cancelled and waiting rows match independent Python writes.
* The five samples have defaults for `codex_exe`, the network and stream recovery
  switches and their two message fields. Rust omits these historical fields and
  adds `start_with_app=false` alongside `start_with_codex=false`. Python reads the
  original defaults back. A nondefault switch or wording can be lost. Neither
  writer preserves arbitrary unknown keys. Display loading falls back on broken
  JSON, but the shared config adapter raises and the watcher keeps its last settings
  (watcher/app/switches.rs:78-93, Python runtime/app.py:242-255).
