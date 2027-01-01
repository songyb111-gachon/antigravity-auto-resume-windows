# MCP differences: Rust shared core vs Antigravity Auto Resume 0.1.4

Held against `golden/mcp_014.json` by `tests/mcp_words.rs`. Every row names the core `file:line` (paths under `rust/base/src/rust/crates/` unless prefixed with `rust/crates/`), the Python 0.1.4 value, the Rust core value, and one verdict (`must be ours before a release`, `harmless`, or `Rust is right`), grouped by what would mend it.

## a names row

| Path | Core `file:line` | Python 0.1.4 | Rust core | Verdict |
|---|---|---|---|---|
| `get_status_initial.result.structuredContent.watcher.engine_state` | `car-control/src/status/observed.rs:32` | `"unknown"` | `<absent>` | Rust is right |
| `get_status_paused.result.structuredContent.watcher.engine_state` | `car-control/src/status/observed.rs:32` | `"unknown"` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.status.watcher.engine_state` | `car-control/src/status/observed.rs:32` | `"unknown"` | `<absent>` | Rust is right |

## a catalog key

| Path | Core `file:line` | Python 0.1.4 | Rust core | Verdict |
|---|---|---|---|---|
| `initialize.result.instructions` | `car-control/src/mcp/words.rs:22` | "Manage Antigravity Auto Resume, which recovers the exact Antigravity conversation an interruption stopped. Use open_settings when the user wants to see or change how it behaves. Identify a pending recovery only by the exact interruption id from list_pending; never by title, project or recency. There is no way to retry an unclassified failure or to force a send, and asking for one is not an oversight to work around." | "Manage Antigravity Auto Resume, which recovers the exact Antigravity task an interruption stopped. Use open_settings when the user wants to see or change how it behaves. Identify a pending recovery only by the exact interruption id from list_pending; never by title, project or recency. There is no way to retry an unclassified failure or to force a send, and asking for one is not an oversight to work around." | harmless |
| `start_watcher_running_ends.result.content[0].text` | `car-control/src/mcp/words.rs:30` | "The watcher is running. It was started from inside Antigravity, which ends what its plugins start, so it stops when Antigravity closes, if not sooner. Once Antigravity has closed, open Antigravity Auto Resume from the Start menu and start it there, or turn on Run at Windows sign-in in the Dashboard so it starts with Windows." | "The watcher is running. Windows will stop the watcher when its job ends. Open Antigravity Auto Resume from the Start menu to start it separately, or turn on Run at Windows sign-in." | harmless |
| `start_watcher_running_unknown_job.result.content[0].text` | `car-control/src/mcp/words.rs:44` | "The watcher is running. It was started from inside Antigravity, and Windows would not say whether Antigravity ends what its plugins start, so it may stop when Antigravity closes. If it does, open Antigravity Auto Resume from the Start menu and start it there, or turn on Run at Windows sign-in in the Dashboard so it starts with Windows." | "The watcher is running. Windows did not report whether the watcher will stop when its job ends. If it stops, open Antigravity Auto Resume from the Start menu to start it separately." | harmless |
| `tools_list.result.tools[cancel_recovery].description` | `car-control/src/mcp/words.rs:177` | "Stop recovering one exact interruption and anything that continues it. Identify it by the interruption id from list_pending - never by title, project or recency. A continuation already running in Antigravity is not stopped. Cancelling only ever reduces automation." | "Stop recovering one exact interruption and its continuations. Use its interruption id from list_pending, never a title, project or recency. This does not stop a running task." | harmless |
| `tools_list.result.tools[enable_conversation_recovery].description` | `car-control/src/mcp/words.rs:208` | "Let automatic recovery run again for one exact conversation. Nothing is sent by this; every check still applies. This turns automation back on, so the user must have asked for it." | "Let automatic recovery run again for one exact conversation. Ask the user first. Nothing is sent by this and all checks still apply." | harmless |
| `tools_list.result.tools[release_hold].description` | `car-control/src/mcp/words.rs:195` | "Let one exact recovery that waits for a person continue - one whose conversation asks first or only notifies (its hold in list_pending). Identify it by its interruption id and its thread id from the same row. Nothing is sent by this; the watcher still runs every check, and a postponement or quiet hours still apply. This lets automation run again for that recovery, so the user must have asked for it." | "Let one held recovery continue. Use its interruption id and thread id from the same row of list_pending. Ask the user first. Nothing is sent by this and all checks still apply." | harmless |
| `tools_list.result.tools[resume_auto_recovery].description` | `car-control/src/mcp/words.rs:164` | "Undo a global pause. Recovery then continues under every usual check. This turns automation back on, so the user must have asked for it." | "Undo a global pause. This turns automation back on. Ask the user first." | harmless |
| `tools_list.result.tools[start_watcher].description` | `car-control/src/mcp/words.rs:82` | "Start the watcher if it is not running. Nothing is recovered while it is stopped, so this is the fix when the status says it is not running. It starts the same process the installer starts and decides nothing about any interruption. It keeps running after Antigravity closes. Where Windows says Antigravity ends what its plugins start, it would stop when Antigravity closes, if not sooner; the reply reads that each time and says so, with the way out: start it from Antigravity Auto Resume in the Start menu once Antigravity has closed, or at Windows sign-in." | "Start the watcher if it is stopped. This does not decide whether to continue any task. To run it independently of this server, start it from Antigravity Auto Resume in the Start menu or at Windows sign-in." | harmless |
| `tools_list.result.tools[update_settings].inputSchema.properties.context_guard.description` | `car-control/src/mcp/words.rs:94` | "Antigravity's token count for a conversation, where it keeps one: off (the default, nothing is read), show (on Pending), or above_100k to above_1m (also hold a recovery whose conversation has used more, for a person). Or a number of its own after above_, from 10000 to 10000000, in whole thousands (above_300k, or above_300000)." | "Antigravity's token count for a conversation, where Antigravity keeps one: off (the default, nothing is read), show (on Pending), or above_100k to above_1m (also hold a recovery whose conversation has used more, for a person). Or a number of its own after above_, from 10000 to 10000000, in whole thousands (above_300k, or above_300000)." | harmless |

## code

| Path | Core `file:line` | Python 0.1.4 | Rust core | Verdict |
|---|---|---|---|---|
| `cancel_recovery_observing.result.content[0].text` | `car-control/src/actions/cancel.rs:84` | "Cancelled; a continuation already handed to Antigravity is not taken back, and one already running is not stopped." | "Cancellation requested; a continuation may already have started." | harmless |
| `cancel_recovery_observing.result.structuredContent.message` | `car-control/src/actions/cancel.rs:84` | "cancelled; a continuation already handed to Antigravity is not taken back, and one already running is not stopped" | "cancellation requested; a continuation may already have started" | harmless |
| `get_status_initial.result.structuredContent.desktop.quota_found` | `rust/crates/aar-product/src/compat.rs:157` | `<absent>` | `false` | harmless |
| `get_status_initial.result.structuredContent.desktop.relay_word` | `rust/crates/aar-product/src/compat.rs:156` | `<absent>` | `"app_closed"` | harmless |
| `get_status_initial.result.structuredContent.desktop.version_source` | `rust/crates/aar-product/src/compat.rs:169` | `null` | `"none"` | harmless |
| `get_status_initial.result.structuredContent.settings.codex_exe` | `car-policy/src/settings/products.rs:43` | `null` | `<absent>` | Rust is right |
| `get_status_initial.result.structuredContent.settings.custom_message_network_transient` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `get_status_initial.result.structuredContent.settings.custom_message_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `get_status_initial.result.structuredContent.settings.recover_network_transient` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `get_status_initial.result.structuredContent.settings.recover_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `get_status_initial.result.structuredContent.settings.start_with_app` | `car-policy/src/settings/products.rs:40` | `<absent>` | `false` | Rust is right |
| `get_status_initial.result.structuredContent.settings.start_with_codex` | `car-policy/src/settings/products.rs:40` | `false` | `<absent>` | Rust is right |
| `get_status_initial.result.structuredContent.watcher.compatibility.version_source` | `rust/crates/aar-product/src/compat.rs:169` | `null` | `"none"` | harmless |
| `get_status_paused.result.structuredContent.desktop.quota_found` | `rust/crates/aar-product/src/compat.rs:157` | `<absent>` | `false` | harmless |
| `get_status_paused.result.structuredContent.desktop.relay_word` | `rust/crates/aar-product/src/compat.rs:156` | `<absent>` | `"app_closed"` | harmless |
| `get_status_paused.result.structuredContent.desktop.version_source` | `rust/crates/aar-product/src/compat.rs:169` | `null` | `"none"` | harmless |
| `get_status_paused.result.structuredContent.settings.codex_exe` | `car-policy/src/settings/products.rs:43` | `null` | `<absent>` | Rust is right |
| `get_status_paused.result.structuredContent.settings.custom_message_network_transient` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `get_status_paused.result.structuredContent.settings.custom_message_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `get_status_paused.result.structuredContent.settings.recover_network_transient` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `get_status_paused.result.structuredContent.settings.recover_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `get_status_paused.result.structuredContent.settings.start_with_app` | `car-policy/src/settings/products.rs:40` | `<absent>` | `false` | Rust is right |
| `get_status_paused.result.structuredContent.settings.start_with_codex` | `car-policy/src/settings/products.rs:40` | `false` | `<absent>` | Rust is right |
| `get_status_paused.result.structuredContent.watcher.compatibility.version_source` | `rust/crates/aar-product/src/compat.rs:169` | `null` | `"none"` | harmless |
| `open_settings.result.structuredContent.schema[codex_exe]` | `car-policy/src/settings/products.rs:43` | `{"name":"codex_exe","default":null,"type":"string","group":"advanced"}` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.settings.codex_exe` | `car-policy/src/settings/products.rs:43` | `null` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.settings.custom_message_network_transient` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.settings.custom_message_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.settings.recover_network_transient` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.settings.recover_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.settings.start_with_app` | `car-policy/src/settings/products.rs:40` | `<absent>` | `false` | Rust is right |
| `open_settings.result.structuredContent.settings.start_with_codex` | `car-policy/src/settings/products.rs:40` | `false` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.status.desktop.quota_found` | `rust/crates/aar-product/src/compat.rs:157` | `<absent>` | `false` | harmless |
| `open_settings.result.structuredContent.status.desktop.relay_word` | `rust/crates/aar-product/src/compat.rs:156` | `<absent>` | `"app_closed"` | harmless |
| `open_settings.result.structuredContent.status.desktop.version_source` | `rust/crates/aar-product/src/compat.rs:169` | `null` | `"none"` | harmless |
| `open_settings.result.structuredContent.status.settings.codex_exe` | `car-policy/src/settings/products.rs:43` | `null` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.status.settings.custom_message_network_transient` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.status.settings.custom_message_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.status.settings.recover_network_transient` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.status.settings.recover_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.status.settings.start_with_app` | `car-policy/src/settings/products.rs:40` | `<absent>` | `false` | Rust is right |
| `open_settings.result.structuredContent.status.settings.start_with_codex` | `car-policy/src/settings/products.rs:40` | `false` | `<absent>` | Rust is right |
| `open_settings.result.structuredContent.status.watcher.compatibility.version_source` | `rust/crates/aar-product/src/compat.rs:169` | `null` | `"none"` | harmless |
| `reset_recovery_budget_ok.result.content[0].text` | `car-control/src/actions.rs:212` | "Attempts restored; it is waiting again. Nothing was sent." | "Attempts restored; it is waiting again. Nothing was sent. Note: every safety check still applies." | harmless |
| `reset_recovery_budget_ok.result.structuredContent.note` | `car-control/src/actions.rs:212` | `null` | `"every safety check still applies"` | harmless |
| `resources_read.result.contents[0].text_len` | `car-control/src/mcp/panel.rs:607` | `815444` (only 0.1.4 catalog keys embedded in `window.__ANTIGRAVITY_AUTO_RESUME_STRINGS__`) | `836314` (+20,870 chars: embeds full `car-words` base catalog including 115 `left-out.txt` Codex keys such as `check.codex`, `homes.*`, `panel.start_ends_with_codex`) | must be ours before a release |
| `restore_default_settings.result.structuredContent.settings.codex_exe` | `car-policy/src/settings/products.rs:43` | `null` | `<absent>` | Rust is right |
| `restore_default_settings.result.structuredContent.settings.custom_message_network_transient` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `restore_default_settings.result.structuredContent.settings.custom_message_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `restore_default_settings.result.structuredContent.settings.recover_network_transient` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `restore_default_settings.result.structuredContent.settings.recover_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `restore_default_settings.result.structuredContent.settings.start_with_app` | `car-policy/src/settings/products.rs:40` | `<absent>` | `false` | Rust is right |
| `restore_default_settings.result.structuredContent.settings.start_with_codex` | `car-policy/src/settings/products.rs:40` | `false` | `<absent>` | Rust is right |
| `tools_list.result.tools[restore_default_settings].description` | `car-control/src/mcp/tools.rs:342` | "Reset every setting to its recommended value. Pending recoveries are not affected." | "Restore the recommended settings. Your saved message and pending recoveries are kept." | Rust is right |
| `update_settings_dashboard_custom_msg.result.content[0].text` | `car-control/src/mcp/server.rs:519` | "unrecognized tool arguments" | "not changeable from Antigravity: custom_message" | Rust is right |
| `update_settings_dashboard_exe.result.content[0].text` | `car-control/src/mcp/server.rs:519` | "unrecognized tool arguments" | "not changeable from Antigravity: codex_exe" | Rust is right |
| `update_settings_ok.result.structuredContent.settings.codex_exe` | `car-policy/src/settings/products.rs:43` | `null` | `<absent>` | Rust is right |
| `update_settings_ok.result.structuredContent.settings.custom_message_network_transient` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `update_settings_ok.result.structuredContent.settings.custom_message_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `null` | `<absent>` | Rust is right |
| `update_settings_ok.result.structuredContent.settings.recover_network_transient` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `update_settings_ok.result.structuredContent.settings.recover_stream_interrupted` | `car-policy/src/settings/products.rs:44` | `true` | `<absent>` | Rust is right |
| `update_settings_ok.result.structuredContent.settings.start_with_app` | `car-policy/src/settings/products.rs:40` | `<absent>` | `false` | Rust is right |
| `update_settings_ok.result.structuredContent.settings.start_with_codex` | `car-policy/src/settings/products.rs:40` | `false` | `<absent>` | Rust is right |
