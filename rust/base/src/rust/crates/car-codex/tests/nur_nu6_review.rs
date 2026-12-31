//! Seat nur (a reproducing review of nu-a, nu-b and nu-c before beta.2): what NU6 (seat nu-a) takes as "the usage at
//! the failure's time" - the rate-limit snapshot `rollout::failure_scan` finds before a failed turn whose error tag this
//! version does not know, and the live reading `failures::reading_spent` reads.
//!
//! `failure_scan` keeps the newest snapshot of each bucket anywhere in the last MAX_SCAN_BYTES before the failure,
//! whatever turn wrote it (`rollout.rs` `read_scan`); for v0.6.26's usage limit that only chose a reset - the tag itself
//! said it was a limit. For NU6 the snapshot IS the evidence. Each test is a scratch file of this process's own.

use std::path::PathBuf;

use car_codex::rollout;
use car_machine::json::{Map, Value};
use car_policy::classify::failures;

const DONE: i64 = 1_788_628_000;
const LATER: i64 = DONE + 5 * 86_400;

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-nur-nu6-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    folder
}

fn snapshot(bucket: &str, used: i64, reset: i64) -> String {
    format!(
        "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"rate_limits\":{{\"limit_id\":\"{bucket}\",\
         \"primary\":{{\"used_percent\":{used},\"resets_at\":{reset}}}}}}}}}"
    )
}

fn complete(turn: &str, error: bool) -> String {
    let error = if error {
        ",\"error\":{\"codex_error_info\":\"weekly_limit_reached\"}"
    } else {
        ""
    };
    format!(
        "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_complete\",\"turn_id\":\"{turn}\"{error}}}}}"
    )
}

/// The snapshot `failure_scan` hands `snapshot_spent` for the failed turn `failed`, the file being `lines`.
fn scanned(name: &str, lines: &[String], failed: &str) -> Map {
    let folder = scratch(name);
    let path = folder.join("rollout.jsonl");
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(&path, &text).expect("the file");
    let found = rollout::failure_scan(
        &path.to_string_lossy(),
        &Value::from(text.len() as i64),
        failed,
        &Value::from(DONE),
    )
    .expect("a scan");
    let _ = std::fs::remove_dir_all(&folder);
    found
}

/// FINDING (FIX): a 100 % snapshot written before an EARLIER turn that then completed without any error is no evidence
/// that the window was spent when the later turn failed - the turn after it ran - yet it corroborates the unknown tag
/// as a usage limit, and the conversation waits for that window's reset (here five days) before a continuation is sent.
// Seat nufix: fixed (`read_scan` forgets the snapshots a turn completed without error ran past); runs by default.
#[test]
fn a_snapshot_a_later_successful_turn_contradicts_is_not_a_spent_window() {
    let lines = vec![
        snapshot("codex", 100, LATER),
        complete("turn-that-ran-on", false),
        complete("turn-that-failed", true),
    ];
    let found = scanned("contradicted", &lines, "turn-that-failed");
    assert!(
        !failures::snapshot_spent(&found),
        "an earlier turn's 100 % snapshot, contradicted by a turn that ran after it, corroborates: {found:?}"
    );
    // Only the failed turn's own snapshot speaks (C9), even after another failure.
    let own = vec![
        snapshot("codex", 100, LATER),
        complete("turn-that-ran-on", false),
        snapshot("codex", 100, LATER),
        complete("turn-that-failed", true),
    ];
    assert!(failures::snapshot_spent(&scanned(
        "own",
        &own,
        "turn-that-failed"
    )));
    let errored = vec![
        snapshot("codex", 100, LATER),
        complete("turn-that-failed-before", true),
        complete("turn-that-failed", true),
    ];
    assert!(!failures::snapshot_spent(&scanned(
        "errored",
        &errored,
        "turn-that-failed"
    )));
}

/// FINDING (NOTE): the spent window may be any bucket's - another model's (`limit_id`) - not the one the failed turn
/// ran on; v0.6.26's reading itself says the blocking bucket is not attributed
/// (`one_or_more_exposed_windows_exhausted_blocking_bucket_not_attributed`). Shown for both sources.
// Seat nufix: fixed (only the codex bucket corroborates, in the snapshot and in the reading); runs by default.
#[test]
fn a_spent_window_of_another_bucket_is_not_this_turns_usage() {
    let lines = vec![
        snapshot("codex", 20, LATER),
        snapshot("codex_other_model", 100, LATER),
        complete("turn-that-failed", true),
    ];
    let found = scanned("other-bucket", &lines, "turn-that-failed");
    let mut reading = Map::new();
    reading.insert(
        "windows".into(),
        Value::Array(vec![
            Value::Object(
                [
                    ("bucket", Value::from("codex")),
                    ("window", Value::from("primary")),
                    ("used_percent", Value::from(20)),
                    ("window_minutes", Value::from(300)),
                    ("reset_at", Value::from(LATER)),
                ]
                .into_iter()
                .map(|(key, value)| (key.into(), value))
                .collect(),
            ),
            Value::Object(
                [
                    ("bucket", Value::from("other")),
                    ("window", Value::from("primary")),
                    ("used_percent", Value::from(100)),
                    ("window_minutes", Value::from(10_080)),
                    ("reset_at", Value::from(LATER)),
                ]
                .into_iter()
                .map(|(key, value)| (key.into(), value))
                .collect(),
            ),
        ]),
    );
    let read = failures::reading_spent(&Value::Object(reading), DONE as f64);
    assert!(
        !failures::snapshot_spent(&found) && read.is_none(),
        "another bucket's spent window corroborates: snapshot {found:?}, reading {read:?}"
    );
    // Seat nufix: and another bucket's spent window never hides the codex window's own: at 95 % it still asks the
    // live reading, as it would alone.
    let high = vec![
        snapshot("codex", 95, LATER),
        snapshot("codex_other_model", 100, LATER),
        complete("turn-that-failed", true),
    ];
    let found = scanned("other-bucket-high", &high, "turn-that-failed");
    assert!(
        failures::snapshot_high(&found) && !failures::snapshot_spent(&found),
        "the codex window at 95 % is what the scan says: {found:?}"
    );
}

#[test]
fn a_previous_failure_cannot_trigger_a_live_usage_read() {
    let lines = [
        snapshot("codex", 95, LATER),
        complete("first", true),
        complete("second", true),
    ];
    assert!(!failures::snapshot_high(&scanned("high", &lines, "second")));
}
