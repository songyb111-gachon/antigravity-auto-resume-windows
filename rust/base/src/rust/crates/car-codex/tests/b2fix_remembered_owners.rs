//! b2fix (beta.2 review): NU5's unknown labels come back every minute over the last day's failed turns
//! (`LocalSource::passed_over_remembered`). Each failed turn's owner - a threads scan with `instr(rollout_path, ?)` and
//! a chain - is looked up once in the reader's life and remembered; the answer is `passed_over`'s, turn for turn. A home
//! is a scratch folder of this process's own, removed at the end; nothing else of the machine is read.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use car_codex::chains::ChainMemory;
use car_codex::source::LocalSource;
use car_codex::unknown;
use car_machine::json::{Map, Value};
use car_policy::settings::os::Os;

const SINCE: i64 = 1_788_600_000;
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
    let folder =
        std::env::temp_dir().join(format!("car-codex-b2fix-{}-{name}", std::process::id()));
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

fn id(n: u32) -> String {
    format!("0a1b2c3d-0001-7000-8000-{n:012x}")
}

/// A conversation `thread` whose latest turn `turn` failed at `done`, marked `thread_source`.
fn conversation(folder: &Path, thread: &str, turn: &str, thread_source: &str, done: i64) {
    let path = folder
        .join("sessions")
        .join(format!("rollout-{thread}.jsonl"));
    std::fs::write(
        &path,
        format!(
            "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{thread}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\",\"thread_source\":\"{thread_source}\"}}}}
             {{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_complete\",\"turn_id\":\"{turn}\"}}}}
"
        ),
    )
    .expect("a rollout");
    put(
        folder,
        "state_5.sqlite",
        &[format!(
            "INSERT INTO threads VALUES ('{thread}', '{}', 'vscode', '{thread_source}', 0, 'paginated')",
            path.to_string_lossy().replace('\'', "''")
        )],
    );
    put(
        folder,
        "thread_history_1.sqlite",
        &[format!(
            "INSERT INTO thread_turns VALUES ('{thread}', '{turn}', 'failed', '{{\"codexErrorInfo\":\"usageLimitExceeded\"}}', {}, {done}, 5, 100, NULL)",
            done - 100
        )],
    );
}

fn home(name: &str) -> (PathBuf, LocalSource) {
    let folder = scratch(name);
    put(
        &folder,
        "state_5.sqlite",
        &["CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, source TEXT, thread_source TEXT, archived INTEGER, history_mode TEXT)".to_owned()],
    );
    put(
        &folder,
        "thread_history_1.sqlite",
        &[
            "CREATE TABLE thread_turns (thread_id TEXT, turn_id TEXT, status TEXT, error_json TEXT, started_at INTEGER, completed_at INTEGER,          rollout_ordinal INTEGER, rollout_end_byte_offset INTEGER, first_user_item_id TEXT)".to_owned(),
            "CREATE TABLE thread_items (thread_id TEXT, turn_id TEXT, item_id TEXT, item_type TEXT, item_json TEXT)".to_owned(),
        ],
    );
    put(
        &folder,
        "queue_1.sqlite",
        &["CREATE TABLE queued_items (id TEXT, thread_id TEXT, payload_json TEXT)".to_owned()],
    );
    for n in 1..=3 {
        conversation(
            &folder,
            &id(n),
            &id(100 + n),
            "brand_new_source",
            DONE + i64::from(n),
        );
    }
    conversation(&folder, &id(4), &id(104), "user", DONE + 4);
    let source = LocalSource::new(
        Arc::new(StdOs),
        &folder.to_string_lossy(),
        Some(Arc::new(Mutex::new(ChainMemory::new(None, true)))),
    )
    .expect("a reader");
    (folder, source)
}

fn plain(source: &LocalSource) -> Map {
    source
        .passed_over(
            &Value::from(SINCE),
            &Value::from(SINCE),
            false,
            &BTreeSet::new(),
            None,
            None,
        )
        .expect("a read")
}

fn remembered(source: &LocalSource) -> Map {
    source
        .passed_over_remembered(&Value::from(SINCE), &Value::from(SINCE), &BTreeSet::new())
        .expect("a read")
}

fn rows(read: &Map) -> Vec<Value> {
    match read.get("passed") {
        Some(Value::Array(rows)) => rows.clone(),
        _ => Vec::new(),
    }
}

#[test]
fn the_second_look_scans_no_owner_again_and_answers_the_same() {
    let (folder, source) = home("again");
    let first = remembered(&source);
    assert_eq!(source.owners_looked_up(), 4, "one lookup per failed turn");
    assert_eq!(first, plain(&source), "the first look is passed_over's");
    let counted = unknown::newest(&rows(&first)).expect("an unknown label");
    assert_eq!(
        (counted.label.word.as_str(), counted.count),
        ("brand_new_source", 3)
    );
    let second = remembered(&source);
    assert_eq!(
        source.owners_looked_up(),
        4,
        "the second look looks nothing up again"
    );
    assert_eq!(second, first, "and answers the same");
    // A turn failing since is looked up once, the others still remembered; the answer is still passed_over's.
    conversation(&folder, &id(5), &id(105), "brand_new_source", DONE + 5);
    let third = remembered(&source);
    assert_eq!(source.owners_looked_up(), 5);
    assert_eq!(third, plain(&source));
    assert_eq!(
        unknown::newest(&rows(&third)).map(|found| found.count),
        Some(4)
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_change_of_the_plug_sets_looks_everything_up_again() {
    let (folder, mut source) = home("scope");
    remembered(&source);
    assert_eq!(source.owners_looked_up(), 4);
    source.session_kinds.insert("brand_new_source".to_owned());
    let widened = remembered(&source);
    assert_eq!(
        source.owners_looked_up(),
        8,
        "nothing remembered under other sets"
    );
    assert_eq!(widened, plain(&source));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_newer_turn_since_is_seen_at_once() {
    let (folder, source) = home("newer");
    remembered(&source);
    put(
        &folder,
        "thread_history_1.sqlite",
        &[format!(
            "INSERT INTO thread_turns VALUES ('{}', '{}', 'completed', NULL, {}, {}, 6, 200, NULL)",
            id(1),
            id(201),
            DONE + 50,
            DONE + 60
        )],
    );
    let after = remembered(&source);
    assert_eq!(
        after,
        plain(&source),
        "the newer turn is the query's, never remembered"
    );
    assert_eq!(
        unknown::newest(&rows(&after)).map(|found| found.count),
        Some(2)
    );
    let _ = std::fs::remove_dir_all(&folder);
}
