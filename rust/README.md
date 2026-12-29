# The Rust workspace

Antigravity Auto Resume moves from Python to Rust here. The program people run is still the Python one; nothing in this folder is built into a release yet.

| Crate | What it does |
|---|---|
| `app-contract` | The boundary between the shared core and one application: typed facts, answers and tables. Shared by every Auto Resume app and taken unchanged (`BASE.json`). |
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

Tests, from this folder: `cargo test --offline`, and the long ones with `-- --ignored`. No test opens a real installation or a real conversation: they build their own files under `target/scratch`.
