//! v0.6.27 beta.3 (seat nu12a; NU11-13-DESIGN 2.3): a history column only a hint reads stops being required.
//! `thread_turns.rollout_end_byte_offset` bounds the reset hint's scan of the rollout file and decides nothing; a
//! history database without it is as supported as one with it, and a usage limit's hint is then none - the answer for any
//! record without a hint, which the usage-limit policy reads from the usage or polls for. Every column that decides
//! something (eligibility, the marker turn, a settle) stays required. A home is a scratch folder of this process's own,
//! removed at the end; nothing else of the machine is read.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use car_codex::chains::ChainMemory;
use car_codex::compat::probes::source_checks;
use car_codex::errors::{Error, Result};
use car_codex::paths::{self, DB_KINDS};
use car_codex::source::LocalSource;
use car_codex::system::System;
use car_machine::json::Value;
use car_policy::classify::failures;
use car_policy::settings::os::Os;

const A: &str = "0a1b2c3d-0001-7000-8000-00000000000a";
const T: &str = "0a1b2c3d-0001-7000-8000-0000000000c1";
const DONE: i64 = 1_788_628_000;

/// The reader's questions about a path, answered by the standard library.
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
    fn resolve(&self, text: &[u16]) -> std::result::Result<Vec<u16>, &'static str> {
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

/// What the compat probes ask of Windows: nothing of this machine.
struct Stand;

impl System for Stand {
    fn env(&self, _name: &str) -> Option<String> {
        None
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> Result<Value> {
        Err(Error::Os)
    }
    fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
        Err(None)
    }
    fn own_pid(&self) -> i64 {
        i64::from(std::process::id())
    }
    fn monotonic(&self) -> f64 {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64()
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

/// The columns of each table the reader requires, written out here on purpose: the list is the contract this seat
/// changes by exactly one name.
const THREADS: [&str; 6] = [
    "id",
    "rollout_path",
    "source",
    "thread_source",
    "archived",
    "history_mode",
];
const TURNS: [&str; 8] = [
    "thread_id",
    "turn_id",
    "status",
    "error_json",
    "started_at",
    "completed_at",
    "rollout_ordinal",
    "first_user_item_id",
];
const ITEMS: [&str; 5] = ["thread_id", "turn_id", "item_id", "item_type", "item_json"];
const QUEUE: [&str; 3] = ["id", "thread_id", "payload_json"];
const OFFSET: &str = "rollout_end_byte_offset";

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("car-codex-nu12a-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("sessions")).expect("a scratch folder");
    folder
}

fn put(folder: &Path, name: &str, statements: &[String]) {
    let connection = rusqlite::Connection::open(folder.join(name)).expect("a database");
    for statement in statements {
        connection.execute_batch(statement).expect("a statement");
    }
}

fn text(each: &[String]) -> Vec<&str> {
    each.iter().map(String::as_str).collect()
}

fn table(name: &str, columns: &[&str]) -> String {
    format!("CREATE TABLE {name} ({})", columns.join(", "))
}

/// The columns of a table with `gone` taken out (renamed `zz_...`, as a Codex that renamed it would leave it).
fn without(columns: &[&str], gone: Option<&str>) -> Vec<String> {
    columns
        .iter()
        .map(|each| {
            if Some(*each) == gone {
                format!("zz_{each}")
            } else {
                (*each).to_owned()
            }
        })
        .collect()
}

/// A home whose three databases hold the whole required schema, except `gone` (a column of `kind`'s table) - and the
/// byte bound only where `bound`. The newest generation of each, the projection table beside the turns.
fn home(name: &str, bound: bool, gone: Option<(&str, &str)>) -> (PathBuf, LocalSource) {
    let folder = scratch(name);
    let pick = |kind: &str, columns: &[&str]| -> Vec<String> {
        let target = gone.filter(|(which, _)| *which == kind).map(|(_, c)| c);
        without(columns, target)
    };
    let threads = pick("threads", &THREADS);
    let mut turns = pick("turns", &TURNS);
    if bound {
        turns.push(OFFSET.to_owned());
    }
    let items = pick("items", &ITEMS);
    let queue = pick("queue", &QUEUE);
    put(
        &folder,
        "state_5.sqlite",
        &[table("threads", &text(&threads))],
    );
    put(
        &folder,
        "thread_history_1.sqlite",
        &[
            table("thread_turns", &text(&turns)),
            table("thread_items", &text(&items)),
            "CREATE TABLE thread_history_projection_state (thread_id TEXT PRIMARY KEY, next_rollout_byte_offset INTEGER)"
                .to_owned(),
        ],
    );
    put(
        &folder,
        "queue_1.sqlite",
        &[table("queued_items", &text(&queue))],
    );
    let source = LocalSource::new(
        Arc::new(StdOs),
        &folder.to_string_lossy(),
        Some(Arc::new(Mutex::new(ChainMemory::new(None, true)))),
    )
    .expect("a reader");
    (folder, source)
}

/// A usage limit of a desktop conversation: its error in Codex's history and its rollout - the snapshot (100 %, a reset
/// an hour after) and the task_complete with its usage-limit error - ending where the turn ends. The row names its
/// columns, so it is the same with the byte bound (`Some(end)` of the file) or without the column.
fn usage_limit(name: &str, bound: bool) -> (PathBuf, LocalSource) {
    let (folder, source) = home(name, bound, None);
    let path = folder.join("sessions").join(format!("rollout-{A}.jsonl"));
    let mut text = format!(
        "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{A}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\",\"thread_source\":\"user\"}}}}\n"
    );
    text.push_str(&format!(
        "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"rate_limits\":{{\"limit_id\":\"codex\",\"primary\":{{\"used_percent\":100.0,\"resets_at\":{}}}}}}}}}\n",
        DONE + 3600
    ));
    text.push_str(&format!(
        "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_complete\",\"turn_id\":\"{T}\",\"error\":{{\"codex_error_info\":\"usage_limit_exceeded\"}}}}}}\n"
    ));
    let end = text.len();
    std::fs::write(&path, text).expect("a rollout");
    put(
        &folder,
        "state_5.sqlite",
        &[format!(
            "INSERT INTO threads (id, rollout_path, source, thread_source, archived, history_mode) \
             VALUES ('{A}', '{}', 'vscode', 'user', 0, 'paginated')",
            path.to_string_lossy().replace('\'', "''")
        )],
    );
    let (names, values) = if bound {
        (", rollout_end_byte_offset", format!(", {end}"))
    } else {
        ("", String::new())
    };
    put(
        &folder,
        "thread_history_1.sqlite",
        &[format!(
            "INSERT INTO thread_turns (thread_id, turn_id, status, error_json, started_at, completed_at, rollout_ordinal{names}) \
             VALUES ('{A}', '{T}', 'failed', '{{\"codexErrorInfo\":\"usageLimitExceeded\"}}', {}, {DONE}, 5{values})",
            DONE - 100
        )],
    );
    (folder, source)
}

fn check(home: &Path, name: &str) -> String {
    match source_checks(&Stand, &home.to_string_lossy()).get(name) {
        Some(Value::Str(word)) => word.as_str().unwrap_or("").to_owned(),
        other => panic!("no check {name}: {other:?}"),
    }
}

fn nothing() -> BTreeSet<String> {
    BTreeSet::new()
}

#[test]
fn the_required_columns_are_the_decision_columns_and_the_hint_column_is_optional() {
    // The contract, written out: eight turn columns decide (the failure and its settle, the marker turn, the order),
    // and the byte bound is the one column in `optional`, nowhere in `tables`.
    let history = paths::kind("history").expect("history");
    let turns = history
        .tables
        .iter()
        .find(|(name, _)| *name == "thread_turns")
        .expect("thread_turns")
        .1;
    assert_eq!(turns, &TURNS[..], "the required turn columns");
    assert!(!turns.contains(&OFFSET));
    let items = history
        .tables
        .iter()
        .find(|(name, _)| *name == "thread_items")
        .expect("thread_items")
        .1;
    assert_eq!(items, &ITEMS[..]);
    assert_eq!(history.optional, &[("thread_turns", &[OFFSET][..])][..]);
    let state = paths::kind("state").expect("state");
    assert_eq!(state.tables, &[("threads", &THREADS[..])][..]);
    assert!(state.optional.is_empty());
    let queue = paths::kind("queue").expect("queue");
    assert_eq!(queue.tables, &[("queued_items", &QUEUE[..])][..]);
    assert!(queue.optional.is_empty());
    // no optional column is also a required one
    for kind in &DB_KINDS {
        for (table, columns) in kind.optional {
            let required = kind
                .tables
                .iter()
                .find(|(name, _)| name == table)
                .map_or(&[][..], |(_, each)| *each);
            for column in *columns {
                assert!(!required.contains(column), "{column} is both");
            }
        }
    }
}

#[test]
fn codex_connections_are_read_only_even_without_the_query_only_guard() {
    let (folder, _) = home("read-only", true, None);
    for file in [
        "state_5.sqlite",
        "thread_history_1.sqlite",
        "queue_1.sqlite",
    ] {
        let db = car_codex::sql::connect(&folder.join(file)).unwrap();
        for (pragma, expected) in [("query_only", 1), ("trusted_schema", 0)] {
            let value: i64 = db
                .pragma_query_value(None, pragma, |row| row.get(0))
                .unwrap();
            assert_eq!(value, expected, "{file}: {pragma}");
        }
        // Check the URI's mode independently on this writable fixture.
        db.execute_batch("PRAGMA query_only=OFF").unwrap();
        let refused = db
            .execute_batch("CREATE TABLE probe (n INTEGER)")
            .unwrap_err();
        assert_eq!(
            refused.sqlite_error_code(),
            Some(rusqlite::ErrorCode::ReadOnly)
        );
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_offset_without_a_conversation_is_no_projection() {
    let (folder, _) = home("projection-no-id", true, None);
    put(
        &folder,
        "thread_history_1.sqlite",
        &[
            "DROP TABLE thread_history_projection_state".to_owned(),
            "CREATE TABLE thread_history_projection_state(next_rollout_byte_offset INTEGER)"
                .to_owned(),
        ],
    );
    let answer = check(&folder, "projection_table");
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(answer, "FAIL");
}

#[test]
fn a_history_without_the_hint_column_is_supported_and_compat_passes() {
    let (folder, source) = home("compat-no-column", false, None);
    assert_eq!(check(&folder, "history_schema"), "PASS");
    assert_eq!(check(&folder, "projection_table"), "PASS");
    assert_eq!(check(&folder, "state_schema"), "PASS");
    assert_eq!(check(&folder, "queue_schema"), "PASS");
    assert!(source.resolve("history").is_ok());
    let _ = std::fs::remove_dir_all(&folder);
    // with the column, as before
    let (folder, source) = home("compat-column", true, None);
    assert_eq!(check(&folder, "history_schema"), "PASS");
    assert!(source.resolve("history").is_ok());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_history_without_a_decision_column_is_still_refused() {
    // Every required column of every database, taken away in turn: the reader refuses that database and the probe says
    // FAIL for it - and only the byte bound's absence does not.
    let cases: Vec<(&str, &str, &str, &str)> = THREADS
        .iter()
        .map(|each| ("threads", *each, "state", "state_schema"))
        .chain(
            TURNS
                .iter()
                .map(|each| ("turns", *each, "history", "history_schema")),
        )
        .chain(
            ITEMS
                .iter()
                .map(|each| ("items", *each, "history", "history_schema")),
        )
        .chain(
            QUEUE
                .iter()
                .map(|each| ("queue", *each, "queue", "queue_schema")),
        )
        .collect();
    assert_eq!(cases.len(), 6 + 8 + 5 + 3);
    for (which, column, kind, probe) in cases {
        let (folder, source) = home(
            &format!("gone-{which}-{column}"),
            true,
            Some((which, column)),
        );
        assert!(
            source.resolve(kind).is_err(),
            "{which}.{column} missing, {kind} read"
        );
        assert_eq!(check(&folder, probe), "FAIL", "{which}.{column} missing");
        let _ = std::fs::remove_dir_all(&folder);
        // and no byte bound as well: the decision column's absence still refuses
        let (folder, source) = home(
            &format!("gone-nobound-{which}-{column}"),
            false,
            Some((which, column)),
        );
        assert!(source.resolve(kind).is_err(), "{which}.{column}, no bound");
        assert_eq!(check(&folder, probe), "FAIL", "{which}.{column}, no bound");
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[test]
fn a_usage_limit_without_the_column_is_found_and_its_hint_is_none() {
    // v0.6.26 refuses the whole history (a blocked product); now the record is detected and its hint is none.
    let (folder, source) = usage_limit("recovers", false);
    let found = source
        .latest_failures(&Value::from(DONE - 1000), &nothing(), false, false)
        .expect("failures");
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].get("category"),
        Some(&Value::from(failures::USAGE_LIMIT))
    );
    assert_eq!(found[0].get("turn_id"), Some(&Value::from(T)));
    let hint = source.reset_hint(A, T).expect("a hint, not a refusal");
    assert_eq!(hint.get("reset_at"), Some(&car_machine::json::NULL));
    assert_eq!(hint.get("limit_type"), Some(&Value::from("unknown")));
    assert_eq!(hint.get("uncertain"), Some(&Value::Bool(true)));
    // the unknown-failure reading is the same: none
    let snapshot = source.failure_snapshot(A, T).expect("a hint");
    assert_eq!(snapshot.get("reset_at"), Some(&car_machine::json::NULL));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_hint_without_the_column_is_the_hint_of_a_turn_whose_column_holds_none() {
    // "as for any record without a hint": the same answer as a database with the column and no value in it.
    let (folder, source) = usage_limit("same-none", false);
    let without_column = source.reset_hint(A, T).expect("a hint");
    let _ = std::fs::remove_dir_all(&folder);
    let (folder, source) = usage_limit("same-null", true);
    put(
        &folder,
        "thread_history_1.sqlite",
        &["UPDATE thread_turns SET rollout_end_byte_offset=NULL".to_owned()],
    );
    let null_value = source.reset_hint(A, T).expect("a hint");
    assert_eq!(without_column, null_value);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_history_with_the_column_reads_its_hint_as_before() {
    let (folder, source) = usage_limit("with-column", true);
    let hint = source.reset_hint(A, T).expect("a hint");
    assert_eq!(hint.get("reset_at"), Some(&Value::from(DONE + 3600)));
    assert_eq!(hint.get("limit_type"), Some(&Value::from("codex:primary")));
    let found = source
        .latest_failures(&Value::from(DONE - 1000), &nothing(), false, false)
        .expect("failures");
    assert_eq!(found.len(), 1);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn only_the_hint_reads_the_column() {
    // car-codex names the column in paths.rs (the list) and in source/mod.rs (END_OFFSET, its one const); since
    // source.rs became a folder (cb6d661b4) `hint` lives in source/failed.rs, the only file that reads END_OFFSET, and
    // only inside `hint`.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut named = Vec::new();
    let mut reading = Vec::new();
    for entry in walk(&src) {
        let text = std::fs::read_to_string(&entry).expect("a source file");
        let name = entry
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if text.contains(OFFSET) {
            named.push(name.clone());
        }
        if text.contains("END_OFFSET") {
            reading.push(name);
        }
    }
    named.sort();
    reading.sort();
    assert_eq!(
        named,
        ["paths.rs", "source/failed.rs", "source/mod.rs"],
        "who names the column"
    );
    assert_eq!(
        reading,
        ["source/failed.rs", "source/mod.rs"],
        "who reads END_OFFSET"
    );
    let module = std::fs::read_to_string(src.join("source").join("mod.rs")).expect("source/mod.rs");
    for (number, line) in module.lines().enumerate() {
        let reads = line.contains(OFFSET) || line.contains("END_OFFSET");
        assert!(
            !reads || line.trim_start().starts_with("//") || line.starts_with("const END_OFFSET"),
            "source/mod.rs line {} reads the column: {line}",
            number + 1
        );
    }
    let source =
        std::fs::read_to_string(src.join("source").join("failed.rs")).expect("source/failed.rs");
    let start = source.find("    fn hint(").expect("hint");
    let end = source[start..]
        .find("\n    }\n")
        .map(|at| start + at)
        .expect("hint's end");
    let mut offset = 0;
    for (number, line) in source.lines().enumerate() {
        let here = offset;
        offset += line.len() + 1;
        let reads = line.contains(OFFSET) || line.contains("END_OFFSET");
        let allowed = line.trim_start().starts_with("//");
        assert!(
            !reads || allowed || (here > start && here < end),
            "source/failed.rs line {} reads the column outside hint: {line}",
            number + 1
        );
    }
}

fn walk(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            found.extend(walk(&path));
        } else if path.extension().is_some_and(|each| each == "rs") {
            found.push(path);
        }
    }
    found
}
