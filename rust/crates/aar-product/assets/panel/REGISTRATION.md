# Settings page registration

The rows `panel_*` and `mcp_*` of `rust/product/names.rs` give the shared engine what is listed here
(`tests/joined/control.rs`, `the_settings_page_is_offered_to_antigravity`).

Python paths start at `src/antigravity_auto_resume/mcp`. Rust paths start at
`rust/base/src/rust/crates/car-control/src/mcp` unless a crate is named.
Only `open_settings` opens the page. Both versions accept an empty object, reject extra properties,
and declare a read-only, idempotent, non-destructive, closed-world tool.

| Field | Antigravity 0.1.4 | Shared core 0.6.30 | Python | Rust |
|---|---|---|---|---|
| Resource URI and name | `ui://antigravity-auto-resume/settings`, `Antigravity Auto Resume settings` | Same with the product names table | tools.py:20,528-531 | tools.rs:15,688-694, product-names/src/antigravity.rs:75,251 |
| Listed and served `mimeType` | `text/html;profile=mcp-app` | `text/html+skybridge` | tools.py:23,531, server.py:234 | tools.rs:694, server.rs:503 |
| Tool `_meta.ui.resourceUri` | Resource URI above | `openai/outputTemplate` instead, plus `openai/toolInvocation/invoking` and `invoked`. Omit all three. | tools.py:202-211 | tools.rs:390-415 |
| Tool `_meta["com.google.antigravity/ui"].entrypoints` | `[{"type":"aux_pane","title":"Auto Resume"},{"type":"global","title":"Auto Resume"}]`. Manual side pane and full page, no file or thread entry. | `openai/ui.entrypoints` with type `thread` | tools.py:24-29,211 | tools.rs:417-422 |
| Tool visibility | No explicit `ui.visibility`, no extra UI metadata on the other tools | No explicit visibility either | tools.py:200-483 | tools.rs:389-681 |
| Resource content and security | Only `uri`, `mimeType`, `text`. One self-contained document. No CSP override, domains or permissions requested. Host default denies connections. | Also sends `_meta["openai/ui"]` with `availableDisplayModes` inline/fullscreen and `preferredDisplayMode` inline. Remove it. | server.py:226-235 | server.rs:483-524, tools.rs:16-19 |
| Tool result | Summary and snapshot in `structuredContent`, no `_meta` | Adds `_meta["openai/outputTemplate"]` | server.py:255-261,355-362 | server/tool.rs:23-48 |
| Host instructions and consent | Exact Antigravity conversation. Resume and enable require a user request. Preserve destructive hints. | Refers to Codex tasks and Codex asking first | server.py:211-217, tools.py:282-292,403-413 | server.rs:64, tools.rs:490-495,579-584 |
| Start | `start_watcher(on_its_own=True)`. If started, `ends_with_antigravity` is true, false or null. Warn on true or null unless exited. | `start_watcher()`, `ends_with_codex` and Codex job wording | tools.py:321-336, server.py:526-535 | tools.rs:514-523, server/tool.rs:337-358 |
| Settings descriptions | Antigravity context count, theme and panel theme | Codex wording. Use the product schema, which also excludes agent-created threads. | tools.py:90-93,138-190 | tools.rs:57,91-93,270-317, car-policy/src/settings/products.rs:37-50,107-126 and schema.rs:61-65 |
| Refused settings and preview | "not changeable from Antigravity" and "only language and style can be previewed from Antigravity" | Names Codex in both errors | server.py:390-407 | server/tool.rs:112-126,166 |
| Preview category enum and snapshot `reasons` | In order, `usage_limit`, `rate_limit_transient`, `timeout`, `server_5xx`. Keep the four string overrides, no custom text. | `RECOVERABLE` adds `network_transient` and `stream_interrupted`, which Antigravity cannot distinguish. Filter both lists. | tools.py:464-480, server.py:348, ../reasons.py:105-110 | tools.rs:641-672, server/snapshot.rs:41-42, car-policy/src/classify/vocab_gen.rs:22 |

## Snapshot read by the page

| Field | Antigravity only | Core only | Python | Rust |
|---|---|---|---|---|
| Top level | None | None. Both give `status`, `settings`, `schema`, `pending`, `reasons`, `endonyms`, `system_language`, plus `pending_error` and `pending_error_code` on failure. | server.py:331-353 | server/snapshot.rs:13-54 |
| `status.watcher.compatibility` | `home_found`, `version`, `version_source`, `relay`, `relay_reachable`, `agy_found`, `compatibility`, `compatibility_data.source`, `compatibility_data.sequence`. Python also carries `app` and mirrors the public object at `status.desktop`. The page reads neither the mirror nor `app`. | Codex summary has `status`, `overall`, `acting`, `source`, `sequence`, `cache`, `checked_at`, `capabilities.*.state`, `capabilities.*.reason`. The server adds `local`, unused by the page. Supply the public Desktop fields only. | server.py:316-329, ../control/wire.py:206-210,234-248 | server.rs:638-658, car-codex/src/compat/report.rs:558-596 |
| `status.watcher.usage` | Same keys. Supply `read_at` and `windows[]` with `bucket` identifying `gemini` or `claude_gpt`, `window_minutes`, `used_percent`, `reset_at`. | Core validation accepts `codex`, `premium`, `legacy`, `other`. Retain both product pools before serving. | server.py:318, ../control/wire.py:337-352, ../domain/usage.py:24-28, ../domain/pools.py:7-10 | ../status.rs:202,468-482, car-machine/src/domain/usage.rs:30, car-machine/src/vocab_gen.rs:428 |
| Reason-specific settings | No extra keys read | The unfiltered reason list makes the page look for `settings.custom_message_network_transient` and `settings.custom_message_stream_interrupted`. The product schema omits those editors and the corresponding `recover_*` switches. | ../settings.py:708-710, server.py:348 | server/snapshot.rs:41-42, car-policy/src/settings/products.rs:118-125 |

Use the product script for both key extraction and rendering, then apply `panel_names::own`.
Use the product CSS before filling brand tokens (panel.rs:15-17,220,273,659).

## Words

All 379 literal or prefix-selected keys exist in all 22 languages. Ten sentences that speak of the relay, of saved
accounts and of a credits stop come from `rust/product/words` (`tests/words.rs` holds them to the published app).
