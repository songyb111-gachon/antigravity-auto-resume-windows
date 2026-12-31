//! The repeat check over a whole Rust watcher, advanced edition (v0.6.28 stages 3 and 4): the standard edition's
//! (src/rust/crates/car-harness/tests/repeat/host.rs) over this edition's exports and plug, with this edition's commands.
//!
//! Its own harness (`harness = false`), as the standard edition's: it opens no window and takes no argument of its own.

mod armed;
#[path = "armed/cards.rs"]
mod cards;
#[path = "../../car-adv-host/tests/common/mod.rs"]
mod common;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/host.rs"]
mod host;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/meter.rs"]
mod meter;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/world.rs"]
mod world;

use host::{Command, command};

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

/// This edition's commands that only read, and those that end where they began. Not here: what answers only with a
/// capability on that reaches a network, an account's sign-in or a real Codex (see armed/mod.rs).
const COMMANDS: &[Command] = &[
    command("advanced-list", &["{}"]),
    command("advanced-words", &[r#"{"locale": "en"}"#]),
    command(
        "advanced-statement",
        &[r#"{"capability": "keep_going", "locale": "en"}"#],
    ),
    command("advanced-rules", &["{}"]),
    command("advanced-samples", &["{}"]),
    command("advanced-wordings", &[r#"{"capability": "usage_wrap_up"}"#]),
    command(
        "advanced-watch-log",
        &[r#"{"capability": "subagent_parent"}"#],
    ),
    command("advanced-resets", &["{}"]),
    command("advanced-keep-going", &["{}"]),
    command("advanced-prompts", &["{}"]),
    command("advanced-report-job", &[r#"{"job": "none"}"#]),
    command("advanced-conversations", &["{}"]),
    command("advanced-power-tasks", &["{}"]),
    command("advanced-accounts", &["{}"]),
    command("advanced-analytics", &[r#"{"days": 7}"#]),
    command("advanced-courier", &["{}"]),
    command("advanced-api", &["{}"]),
    command("advanced-remote-pair-state", &["{}"]),
    command("advanced-fleet", &["{}"]),
    command(
        "advanced-ceiling",
        &[
            r#"{"global_hourly": 3, "generation": "{generation}"}"#,
            r#"{"global_hourly": 4, "generation": "{generation}"}"#,
        ],
    ),
    command(
        "advanced-option",
        &[
            r#"{"capability": "usage_meter", "key": "poll_minutes", "value": 10, "generation": "{generation}"}"#,
            r#"{"capability": "usage_meter", "key": "poll_minutes", "value": 5, "generation": "{generation}"}"#,
        ],
    ),
    command(
        "advanced-rule-add",
        &[
            r#"{"tag": "brandNewVariant", "status_from": 500, "status_to": 599, "category": "stream_interrupted", "generation": "{generation}"}"#,
            r#"advanced-rule-remove {"rule": "{made}", "generation": "{generation}"}"#,
        ],
    ),
    command(
        "advanced-keep-going-set",
        &[r#"{"thread_id": "{thread}", "count": 3, "generation": "{generation}"}"#],
    ),
    command(
        "advanced-keep-going-stop",
        &[r#"{"thread_id": "{thread}", "generation": "{generation}"}"#],
    ),
    command(
        "advanced-reset-add",
        &[
            r#"{"kind": "message", "bucket": "codex", "minutes": 300, "ordinal": 2, "thread_id": "{thread}", "words": "carry on", "generation": "{generation}"}"#,
            r#"advanced-reset-cancel {"rule": "{made}", "generation": "{generation}"}"#,
        ],
    ),
    command(
        "advanced-prompt-add",
        &[
            r#"{"thread_id": "{thread}", "words": "later", "trigger": "at_time", "at": {later}, "generation": "{generation}"}"#,
            r#"advanced-prompt-edit {"prompt": "{made}", "words": "later on", "trigger": "at_time", "at": {later}, "generation": "{generation}"}"#,
            r#"advanced-prompt-cancel {"prompt": "{made}", "generation": "{generation}"}"#,
        ],
    ),
    command(
        "advanced-fleet-save",
        &[r#"{"alias": "check", "folder": "{scratch}", "generation": "{generation}"}"#],
    ),
    command(
        "advanced-analytics-csv",
        &[r#"{"days": 7, "path": "{scratch}\\usage.csv", "replace": true}"#],
    ),
    command(
        "advanced-send-now",
        &[r#"{"interruption_id": "{waiting}"}"#],
    ),
    command("advanced-early-check", &["{}"]),
    command(
        "advanced-keep-on",
        &[
            r#"{"capability": "usage_meter", "keep_on": true, "generation": "{generation}", "confirmed": true}"#,
            r#"{"capability": "usage_meter", "keep_on": false, "generation": "{generation}", "confirmed": true}"#,
        ],
    ),
    command(
        "advanced-wording",
        &[
            r#"{"capability": "usage_wrap_up", "key": "words", "words": "wrap it up", "generation": "{generation}"}"#,
            r#"{"capability": "usage_wrap_up", "key": "words", "words": null, "generation": "{generation}"}"#,
        ],
    ),
    command(
        "advanced-reset-go-on",
        &[r#"{"rule": 1, "generation": "{generation}"}"#],
    ),
    command("advanced-credit-now", &["{}"]),
    command(
        "advanced-prompt-go-on",
        &[r#"{"prompt": 1, "generation": "{generation}"}"#],
    ),
    command("advanced-prompt-follow", &[r#"{"prompt": 1}"#]),
    command(
        "advanced-prompts-clear-done",
        &[r#"{"prompts": [1], "generation": "{generation}"}"#],
    ),
    command("advanced-report-build", &[r#"{"login": "someone"}"#]),
    command("advanced-report-check", &[r#"{"sha256": "none"}"#]),
    command(
        "advanced-report-save",
        &[r#"{"sha256": "none", "path": "{scratch}\\report.json"}"#],
    ),
    command(
        "advanced-report-send",
        &[r#"{"sha256": "none", "writes": 1, "word": "none"}"#],
    ),
    command(
        "advanced-headless-stop",
        &[r#"{"interruption_id": "{waiting}"}"#],
    ),
    command("advanced-chat-read", &[r#"{"thread_id": "{thread}"}"#]),
    command(
        "advanced-chat-send",
        &[r#"{"thread_id": "{thread}", "words": "hello", "generation": "{generation}"}"#],
    ),
    command(
        "advanced-chat-cancel",
        &[r#"{"thread_id": "{thread}", "generation": "{generation}"}"#],
    ),
    command(
        "advanced-steer",
        &[r#"{"thread_id": "{thread}", "words": "hello", "generation": "{generation}"}"#],
    ),
    command(
        "advanced-power-tasks-arm",
        &[
            r#"{"threads": ["{thread}"], "action": "sleep", "grace_minutes": 5, "failed": "wait", "interrupted": "wait", "generation": "{generation}"}"#,
        ],
    ),
    command("advanced-account", &["{}"]),
    command("advanced-account-switch", &["{}"]),
    command("advanced-account-restart", &[r#"{"now": true}"#]),
    command("advanced-accounts-add", &["{}"]),
    command("advanced-accounts-save", &["{}"]),
    command("advanced-accounts-read", &["{}"]),
    command("advanced-accounts-switch", &[r#"{"id": "none"}"#]),
    command("advanced-accounts-delete", &[r#"{"all": true}"#]),
    command(
        "advanced-courier-save",
        &[
            r#"{"channel": "ntfy", "url": "https://ntfy.example.com/check"}"#,
            r#"{"channel": "webhook", "url": "https://example.com/hook", "token": "abcdef"}"#,
            r#"{"channel": "telegram", "token": "123456789:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}"#,
            r#"{"channel": "telegram", "pair": true}"#,
        ],
    ),
    command("advanced-courier-test", &[r#"{"channel": "ntfy"}"#]),
    command("advanced-courier-forget", &[r#"{"channel": "webhook"}"#]),
    command("advanced-feed-refresh", &["{}"]),
    command("advanced-api-token-new", &["{}"]),
    command("advanced-remote-pair-start", &["{}"]),
    command("measure", &[r#"{"measurement": "MH", "may_spend": false}"#]),
    command(
        "measure-verdict",
        &[r#"{"measurement": "MH", "verdict": "pass", "note": "none"}"#],
    ),
    // Last of all (host.rs TURNS_OFF): one off and on again, then every one off.
    command("advanced-disarm", &[r#"{"capability": "usage_meter"}"#]),
    command(
        "advanced-arm",
        &[
            r#"{"capability": "usage_meter", "state": "armed", "revision": 2, "generation": "{generation}", "engine_version": "codex-cli 0.153.4", "warnings": ["unmeasured"], "keep_on": false}"#,
        ],
    ),
    command("advanced-disarm-all", &["{}"]),
];

fn main() {
    if let Some(code) = host::as_codex() {
        std::process::exit(code);
    }
    cards::install();
    host::all("advanced", COMMANDS, &[], &|| {
        armed::arm(&[], &host::said);
    });
}
