# The Rust workspace

Antigravity Auto Resume moves from Python to Rust here. The program people run is still the Python one; nothing in this folder is built into a release yet.

| Crate | What it does |
|---|---|
| `aar-product` | Standard desktop parts for the shared engine. See the [product notes](product/README.md). |
| `app-contract` | The boundary between the shared core and one application: typed facts, answers and tables. Re-exported from `car_machine::app` in `base`. |
| `app-antigravity` | What there is to know about Antigravity, as pure functions: stops, quota pools, the proof that a message arrived, the relay's rules, the conversations of `agy`. It opens no file. |
| `antigravity-io` | The files: conversations read, the relay's requests written and answered, the usage reading. |
| `antigravity-cli` | The `agy` command: found, asked for the usage left, one conversation continued once. |
| `host-proc` | Which running program is Antigravity and which process is its relay, asked of Windows. |
| `antigravity-look` | Counts what the watcher can read in explicitly named folders, without starting either app. |
| `antigravity-plugin` | Runs the relay sidecar inside the desktop plugin and prepares the plugin files. |
| `product-names` | The names shared by the product and its installers. |
| `plug-inst` | Puts the plugin folder in place whole, or leaves the one that was there. |

`crates/app-antigravity/tests/golden/` holds answers recorded from the Python program (`golden/export*.py` makes them again), and the Rust answers have to be the same.

`fixtures/published` holds fixtures from published releases for comparisons across versions.

### Relay consent and locking

The watcher reserves the conversation first. It holds the state writer while publishing the request, then releases it before waiting for the result. The relay takes the request by rename, marks its ID and closes the file before asking for the same SQLite writer. Pause, Cancel and the conversation switch use that writer too.

The relay waits up to 3 seconds for `BEGIN IMMEDIATE` on the existing `config/state.sqlite`. It reads the switches and the claim again and counts the conversation's open claims itself: the index of open reservations can only refuse, for a watcher in Python keeps none. Then it checks the desktop stop. The read-only advanced ledger probe can wait up to one second within the same four-second hold. Only the watcher may create state or rebuild an index. The relay neither takes the watcher mutex nor waits for the watcher while holding the writer. No desktop read transaction survives into spawn.

The relay budgets 4 seconds under the writer for evidence and launch checks. A slow reader is joined after rollback on timeout. A late model check cannot authorize a start. The reservation marker and child start are inside consent. Rollback precedes the child wait and receipt write, so neither end holds a writer while waiting for the other. Windows scheduling, synchronous file calls and process creation can overrun the budget. Releasing a lock in the middle of spawn would let a cancellation overtake the launch.

### Read-only inspection

```
antigravity-look --desktop DIR --now UNIX_SECONDS [--cli DIR] [--product DIR] [--plugins DIR] [--programs DIR]
```

Pass the two stores directly. The product directory contains `relay` and `config`, the plugins directory contains the plugin folder, and the programs argument stands for LOCALAPPDATA. Omitted directories are never discovered. Without the product folder the relay says `not asked`. Only a plain workspace inside its store can supply a Git HEAD. A workspace path or a plugin binding cannot authorize a read elsewhere.

The single JSON document contains counts and fixed words. `counts.running` and `counts.queued` describe rows and steps since the start of the supported history range (2000). `activity` applies the watcher's additional checks. A null count means the reader lacks evidence, including process or lock observations. `open` reports the backend's loaded state. `ready` refers only to quota. Both stores spend the same pools. No live quota or CLI version is requested. A conflicting reset can overlap another count.

The Python reference is `crates/antigravity-look/golden/look_python.py` with the same arguments and both source trees on PYTHONPATH. Run `cargo test --offline -j 3 -p antigravity-look` for comparisons excluding `took` (milliseconds). Only the live WAL case allows shared-memory reader marks to change.

Build from this folder with the same product selected for the libraries and build scripts. Do not pass `--target`.

```powershell
$env:CAR_PRODUCT_NAMES = (Resolve-Path product/names.rs).Path
$env:RUSTFLAGS = '-C target-feature=+crt-static -C link-arg=/Brepro -C link-arg=/PDBALTPATH:%_PDB% --cfg car_product_file'
$env:CARGO_NET_OFFLINE = 'true'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
cargo test --workspace -j 3
```

The host signature test requires a Windows-signed explorer.exe test fixture in `HOST_SIGNED_TEST_EXE`. No test opens a real installation or a real conversation: they build their own files under `target/scratch`.

The settings page (`crates/aar-product/assets/panel`) is tested in Node by the published app's own panel tests and by `test_join.py`: `python -B crates/aar-product/tests/panel/run.py [module]`.
