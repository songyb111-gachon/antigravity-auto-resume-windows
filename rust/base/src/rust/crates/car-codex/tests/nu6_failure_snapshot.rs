//! v0.6.27 beta (seat nu-a; NO-UPKEEP-PLAN NU6): the rate-limit snapshot before a failed turn whose error tag this
//! version does not know (`LocalSource::failure_snapshot`, `rollout::failure_scan`), read the way v0.6.26 reads a
//! usage limit's reset hint - and that hint itself unchanged. A home is a scratch folder of this process's own, removed
//! at the end; nothing else of the machine is read.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use car_codex::chains::ChainMemory;
use car_codex::rollout;
use car_codex::source::LocalSource;
use car_machine::json::Value;
use car_policy::classify::failures;
use car_policy::settings::os::Os;

const A: &str = "0a1b2c3d-0001-7000-8000-00000000000a";
const T: &str = "0a1b2c3d-0001-7000-8000-0000000000c1";
const DONE: i64 = 1_788_628_000;

/// The questions about a path the reader asks of Windows, answered by the standard library (the harness answers them
/// with car-platform's).
struct StdOs;

impl Os for StdOs {
    fn is_symlink(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
    }
    fn is_junction(&self, _path: &Path) -> bool {
        false
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        String::from_utf16_lossy(text)
            .to_lowercase()
            .encode_utf16()
            .collect()
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        let plain = String::from_utf16_lossy(text);
        let found = std::fs::canonicalize(&plain).map_or(plain, |each| {
            let shown = each.to_string_lossy().into_owned();
            shown
                .strip_prefix("\\\\?\\")
                .map_or(shown.clone(), str::to_owned)
        });
        Ok(found.encode_utf16().collect())
    }
}

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("car-codex-nu6-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("sessions")).expect("a scratch folder");
    folder
}

fn put(folder: &Path, name: &str, statements: &[&str]) {
    let connection = rusqlite::Connection::open(folder.join(name)).expect("a database");
    for statement in statements {
        connection.execute_batch(statement).expect("a statement");
    }
}

fn home(name: &str) -> (PathBuf, LocalSource) {
    let folder = scratch(name);
    put(
        &folder,
        "state_5.sqlite",
        &[
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, source TEXT, thread_source TEXT, archived INTEGER, history_mode TEXT)",
        ],
    );
    put(
        &folder,
        "thread_history_1.sqlite",
        &[
            "CREATE TABLE thread_turns (thread_id TEXT, turn_id TEXT, status TEXT, error_json TEXT, started_at INTEGER, completed_at INTEGER, \
         rollout_ordinal INTEGER, rollout_end_byte_offset INTEGER, first_user_item_id TEXT)",
            "CREATE TABLE thread_items (thread_id TEXT, turn_id TEXT, item_id TEXT, item_type TEXT, item_json TEXT)",
        ],
    );
    put(
        &folder,
        "queue_1.sqlite",
        &["CREATE TABLE queued_items (id TEXT, thread_id TEXT, payload_json TEXT)"],
    );
    let source = LocalSource::new(
        Arc::new(StdOs),
        &folder.to_string_lossy(),
        Some(Arc::new(Mutex::new(ChainMemory::new(None, true)))),
    )
    .expect("a reader");
    (folder, source)
}

/// A failed turn of a desktop conversation: its error in Codex's history, and its rollout - the snapshot (a used
/// percent and a reset, or none) and its task_complete (with an error object, or none) - ending at the turn's end.
fn failed(
    name: &str,
    error_json: &str,
    used: Option<(f64, i64)>,
    ended: Option<&str>,
) -> (PathBuf, LocalSource) {
    let (folder, source) = home(name);
    let path = folder.join("sessions").join(format!("rollout-{A}.jsonl"));
    let mut text = format!(
        "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{A}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\",\"thread_source\":\"user\"}}}}\n"
    );
    if let Some((percent, reset)) = used {
        text.push_str(&format!(
            "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"rate_limits\":{{\"limit_id\":\"codex\",\"primary\":{{\"used_percent\":{percent},\"resets_at\":{reset}}}}}}}}}\n"
        ));
    }
    match ended {
        Some(error) => text.push_str(&format!(
            "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_complete\",\"turn_id\":\"{T}\",\"error\":{error}}}}}\n"
        )),
        None => text.push_str(&format!(
            "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_complete\",\"turn_id\":\"{T}\"}}}}\n"
        )),
    }
    let end = text.len();
    text.push_str("{\"type\":\"event_msg\",\"payload\":{\"type\":\"token_count\",\"rate_limits\":{\"limit_id\":\"codex\",\"primary\":{\"used_percent\":100,\"resets_at\":1799999999}}}}\n");
    std::fs::write(&path, text).expect("a rollout");
    put(
        &folder,
        "state_5.sqlite",
        &[&format!(
            "INSERT INTO threads VALUES ('{A}', '{}', 'vscode', 'user', 0, 'paginated')",
            path.to_string_lossy().replace('\'', "''")
        )],
    );
    put(
        &folder,
        "thread_history_1.sqlite",
        &[&format!(
            "INSERT INTO thread_turns VALUES ('{A}', '{T}', 'failed', '{}', {}, {DONE}, 5, {end}, NULL)",
            error_json.replace('\'', "''"),
            DONE - 100
        )],
    );
    (folder, source)
}

const NEW_TAG: &str = "{\"codexErrorInfo\":\"weeklyLimitReached\"}";

#[test]
fn two_copies_in_one_user_message_are_ambiguous_too() {
    let (folder, source) = failed("two-proofs", NEW_TAG, None, None);
    let marker = "[codex-auto-resume:1234567890abcdef]";
    for (content, count) in [
        (format!(r#"{{"type":"text","text":"{marker}"}}"#), 1),
        (
            format!(r#"{{"type":"text","text":"{marker} {marker}"}}"#),
            2,
        ),
        (
            format!(r#"{{"type":"text","text":"{marker}"}},{{"type":"text","text":"{marker}"}}"#),
            2,
        ),
    ] {
        put(
            &folder,
            "thread_history_1.sqlite",
            &[
                "DELETE FROM thread_items",
                &format!(
                    r#"INSERT INTO thread_items VALUES ('{A}', '{T}', 'item', 'userMessage', '{{"type":"userMessage","content":[{content}]}}')"#
                ),
            ],
        );
        let rows = source.marker_rows(A, marker).unwrap();
        assert_eq!(rows.len(), count);
        assert_eq!(
            source.turn_markers(A, T, &[marker.into()]).unwrap().len(),
            count
        );
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn ambiguous_proof_stops_reading_before_a_bad_tail() {
    let (folder, source) = failed("bound", NEW_TAG, None, None);
    let marker = "[codex-auto-resume:1234567890abcdef]";
    let row = |body: &str| {
        format!("INSERT INTO thread_items VALUES ('{A}', '{T}', 'item', 'userMessage', {body})")
    };
    let good = row(&format!(
        r#"'{{"type":"userMessage","content":[{{"type":"text","text":"{marker}"}}]}}'"#
    ));
    let meta = row(&format!(
        r#"'{{"type":"userMessage","metadata":"{marker}","content":[]}}'"#
    ));
    put(
        &folder,
        "thread_history_1.sqlite",
        &[
            &meta,
            &meta,
            &good,
            &good,
            &row(&format!("CAST('{marker}' || X'FF' AS TEXT)")),
        ],
    );
    assert_eq!(
        source.turn_markers(A, T, &[marker.into()]).unwrap().len(),
        2
    );
    assert_eq!(source.marker_rows(A, marker).unwrap().len(), 2);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn unreadable_matched_message_defers_ownership() {
    let (folder, source) = failed("opaque", NEW_TAG, None, None);
    let marker = "[codex-auto-resume:1234567890abcdef]";
    for body in [
        format!("{{{marker}"),
        format!(r#"{{"type":"userMessage","content":"{marker}"}}"#),
        format!("{marker}{}", "x".repeat(1048576)),
    ] {
        put(
            &folder,
            "thread_history_1.sqlite",
            &[
                "DELETE FROM thread_items",
                &format!(
                    "INSERT INTO thread_items VALUES ('{A}', '{T}', 'item', 'userMessage', '{body}')"
                ),
            ],
        );
        assert!(source.turn_markers(A, T, &[marker.into()]).is_err());
        assert!(source.marker_rows(A, marker).is_err());
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_marker_in_metadata_cannot_identify_a_parent() {
    let (folder, source) = failed("metadata", NEW_TAG, None, None);
    let marker = "[codex-auto-resume:1234567890abcdef]";
    put(
        &folder,
        "thread_history_1.sqlite",
        &[&format!(
            r#"INSERT INTO thread_items VALUES ('{A}', '{T}', 'item', 'userMessage', '{{"type":"userMessage","metadata":"{marker}","content":[]}}')"#
        )],
    );
    let found = source.turn_markers(A, T, &[marker.into()]).unwrap();
    std::fs::remove_dir_all(folder).unwrap();
    assert!(found.is_empty());
}

fn limit(hint: &car_machine::json::Map) -> String {
    match hint.get("limit_type") {
        Some(Value::Str(word)) => word.as_str().unwrap_or("").to_owned(),
        _ => String::new(),
    }
}

#[test]
fn an_unknown_tag_reads_the_snapshot_codex_wrote_before_its_failure() {
    // spent: 100 % with a reset after the failure - the window, its reset, and the rules call it spent
    let (folder, source) = failed(
        "spent",
        NEW_TAG,
        Some((100.0, DONE + 3600)),
        Some("{\"codex_error_info\":\"weekly_limit_reached\"}"),
    );
    let hint = source.failure_snapshot(A, T).expect("a hint");
    assert_eq!(hint.get("reset_at"), Some(&Value::from(DONE + 3600)));
    assert_eq!(limit(&hint), "codex:primary");
    assert!(failures::snapshot_spent(&hint));
    // the usage limit's own hint is not read for it: the unknown hint, as v0.6.26 answers
    let usage = source.reset_hint(A, T).expect("a hint");
    assert_eq!(usage.get("reset_at"), Some(&car_machine::json::NULL));
    assert_eq!(limit(&usage), "unknown");
    // only what comes before the turn's end is read: the 100 % after it is a later turn's
    let _ = std::fs::remove_dir_all(&folder);

    // 95 %: the codex window high enough to ask the live usage, not spent
    let (folder, source) = failed("high", NEW_TAG, Some((95.0, DONE + 3600)), Some("{}"));
    let hint = source.failure_snapshot(A, T).expect("a hint");
    assert!(!failures::snapshot_spent(&hint));
    assert!(failures::snapshot_high(&hint));
    let _ = std::fs::remove_dir_all(&folder);

    // 100 % whose reset went by before the failure, 80 %, no snapshot, a task_complete with no error, an error no
    // object: nothing to corroborate with
    for (name, used, ended) in [
        ("old", Some((100.0, DONE - 1)), Some("{}")),
        ("low", Some((80.0, DONE + 3600)), Some("{}")),
        ("none", None, Some("{}")),
        ("noerror", Some((100.0, DONE + 3600)), None),
        ("texterror", Some((100.0, DONE + 3600)), Some("\"weekly\"")),
    ] {
        let (folder, source) = failed(name, NEW_TAG, used, ended);
        let hint = source.failure_snapshot(A, T).expect("a hint");
        assert!(!failures::snapshot_spent(&hint), "{name}");
        assert!(!failures::snapshot_high(&hint), "{name}");
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[test]
fn a_known_tag_keeps_its_own_hint_and_is_never_read_as_unknown() {
    // a usage limit Codex named: the reset hint as v0.6.26 reads it, and no unknown-tag snapshot
    let (folder, source) = failed(
        "usage",
        "{\"codexErrorInfo\":\"usageLimitExceeded\"}",
        Some((100.0, DONE + 3600)),
        Some("{\"codex_error_info\":\"usage_limit_exceeded\"}"),
    );
    let usage = source.reset_hint(A, T).expect("a hint");
    assert_eq!(usage.get("reset_at"), Some(&Value::from(DONE + 3600)));
    assert_eq!(limit(&usage), "codex:primary");
    assert_eq!(
        limit(&source.failure_snapshot(A, T).expect("a hint")),
        "unknown"
    );
    let _ = std::fs::remove_dir_all(&folder);
    // a temporary kind and a terminal one: neither hint
    for (name, error) in [
        ("transient", "{\"codexErrorInfo\":\"serverOverloaded\"}"),
        ("terminal", "{\"codexErrorInfo\":\"badRequest\"}"),
        (
            "status",
            "{\"codexErrorInfo\":{\"somethingNew\":{\"httpStatusCode\":503}}}",
        ),
    ] {
        let (folder, source) = failed(name, error, Some((100.0, DONE + 3600)), Some("{}"));
        assert_eq!(
            limit(&source.failure_snapshot(A, T).expect("a hint")),
            "unknown",
            "{name}"
        );
        assert_eq!(
            limit(&source.reset_hint(A, T).expect("a hint")),
            "unknown",
            "{name}"
        );
        let _ = std::fs::remove_dir_all(&folder);
    }
    // ids that are no ids, and a turn the history does not hold
    let (folder, source) = failed("ids", NEW_TAG, Some((100.0, DONE + 3600)), Some("{}"));
    assert_eq!(
        limit(&source.failure_snapshot("x", T).expect("a hint")),
        "unknown"
    );
    assert_eq!(
        limit(&source.failure_snapshot(A, "y").expect("a hint")),
        "unknown"
    );
    assert_eq!(
        limit(
            &source
                .failure_snapshot(A, "0a1b2c3d-0001-7000-8000-0000000000c2")
                .expect("a hint")
        ),
        "unknown"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_scan_of_a_damaged_rollout_is_the_unknown_hint() {
    let folder = scratch("damaged");
    let file = folder.join("sessions").join("one.jsonl");
    let text = file.to_string_lossy().into_owned();
    for body in ["", "not json\n", "{\"type\":\"event_msg\"}\n", "[1,2]\n"] {
        std::fs::write(&file, body).expect("a file");
        let hint = rollout::failure_scan(
            &text,
            &Value::from(body.len().max(1) as i64),
            T,
            &Value::from(DONE),
        )
        .expect("a hint");
        assert_eq!(limit(&hint), "unknown", "{body:?}");
    }
    let missing = folder.join("missing").to_string_lossy().into_owned();
    assert_eq!(
        limit(
            &rollout::failure_scan(&missing, &Value::from(10), T, &Value::from(DONE))
                .expect("a hint")
        ),
        "unknown"
    );
    // an end no positive whole number
    for end in [
        Value::from(0),
        Value::from(-5),
        Value::from("10"),
        Value::Null,
    ] {
        assert_eq!(
            limit(&rollout::failure_scan(&text, &end, T, &Value::from(DONE)).expect("a hint")),
            "unknown"
        );
    }
    let _ = BTreeSet::<String>::new();
    let _ = std::fs::remove_dir_all(&folder);
}
