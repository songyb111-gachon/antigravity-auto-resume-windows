//! v0.6.27 beta.3, seat nu11r (the reproducing reviewer of NU11-13; plans/v0627-rust/REVIEW-nu11.md): car-codex's
//! reproductions. Each test names its finding and FAILS on the tree it was written against (6e0f51082); it passes once
//! the finding is fixed (or the design is amended and the test with it).
//!
//! NU11R-2 - NU11-13-DESIGN 2.3 moves `thread_turns.rollout_end_byte_offset` to optional because "only a hint reads it":
//! "Without it the hint is None and the usage-limit policy reads the usage or polls", and nothing else changes. The same
//! `LocalSource::hint` also answers `failure_snapshot` (NU6), which car-engine `detect.rs` `corroborated` reads to DECIDE
//! whether a failure with an error tag this version does not know is taken up as a usage limit at all. Without the
//! column that decision input is always "unknown", so the take-up silently stops - a decision degrades, not a hint.
//! A home is a scratch folder of this process's own, removed at the end; nothing else of the machine is read.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use car_codex::chains::ChainMemory;
use car_codex::source::LocalSource;
use car_policy::classify::failures;
use car_policy::settings::os::Os;

const A: &str = "0a1b2c3d-0001-7000-8000-00000000000a";
const T: &str = "0a1b2c3d-0001-7000-8000-0000000000c1";
const DONE: i64 = 1_788_628_000;
/// An error tag this version does not know (NU6's case).
const NEW_TAG: &str = "{\"codexErrorInfo\":\"weeklyLimitReached\"}";

/// The questions about a path the reader asks of Windows, answered by the standard library.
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

fn put(folder: &Path, name: &str, statements: &[String]) {
    let connection = rusqlite::Connection::open(folder.join(name)).expect("a database");
    for statement in statements {
        connection.execute_batch(statement).expect("a statement");
    }
}

/// A failed turn of a desktop conversation whose error tag this version does not know, with the codex window spent in
/// the snapshot Codex wrote before the turn's own task_complete (and a later turn's snapshot after the turn's end) -
/// in a history WITH the byte bound (`bound`) or without that column at all.
fn unknown_tag_spent(name: &str, bound: bool) -> (PathBuf, LocalSource) {
    unknown_tag_failure(name, bound, false, 0)
}

/// The same failed turn, its codex window spent either before its own task_complete (`late` false) or only in a
/// snapshot written AFTER that end, a later turn's (`late` true), which must never speak for it (seat nufix2).
/// `later` bytes of other turns' lines (no snapshot, no task_complete) follow the turn's end.
fn unknown_tag_failure(
    name: &str,
    bound: bool,
    late: bool,
    later: usize,
) -> (PathBuf, LocalSource) {
    let folder =
        std::env::temp_dir().join(format!("car-codex-nu11r-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("sessions")).expect("a scratch folder");
    let path = folder.join("sessions").join(format!("rollout-{A}.jsonl"));
    let mut text = format!(
        "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{A}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\",\"thread_source\":\"user\"}}}}\n"
    );
    let spent = format!(
        "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"rate_limits\":{{\"limit_id\":\"codex\",\"primary\":{{\"used_percent\":100.0,\"resets_at\":{}}}}}}}}}\n",
        DONE + 3600
    );
    if !late {
        text.push_str(&spent);
    }
    text.push_str(&format!(
        "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_complete\",\"turn_id\":\"{T}\",\"error\":{{\"codex_error_info\":\"weekly_limit_reached\"}}}}}}\n"
    ));
    let end = text.len();
    if late {
        text.push_str(&spent);
    }
    let filler = "{\"type\":\"response_item\",\"payload\":{\"type\":\"other\"}}
";
    while text.len() < end + later {
        text.push_str(filler);
    }
    std::fs::write(&path, text).expect("a rollout");
    put(
        &folder,
        "state_5.sqlite",
        &[
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, source TEXT, thread_source TEXT, archived INTEGER, history_mode TEXT)".to_owned(),
            format!(
                "INSERT INTO threads VALUES ('{A}', '{}', 'vscode', 'user', 0, 'paginated')",
                path.to_string_lossy().replace('\'', "''")
            ),
        ],
    );
    let (column, value) = if bound {
        (", rollout_end_byte_offset INTEGER", format!(", {end}"))
    } else {
        ("", String::new())
    };
    put(
        &folder,
        "thread_history_1.sqlite",
        &[
            format!(
                "CREATE TABLE thread_turns (thread_id TEXT, turn_id TEXT, status TEXT, error_json TEXT, started_at INTEGER, \
                 completed_at INTEGER, rollout_ordinal INTEGER{column}, first_user_item_id TEXT)"
            ),
            "CREATE TABLE thread_items (thread_id TEXT, turn_id TEXT, item_id TEXT, item_type TEXT, item_json TEXT)"
                .to_owned(),
            format!(
                "INSERT INTO thread_turns VALUES ('{A}', '{T}', 'failed', '{}', {}, {DONE}, 5{value}, NULL)",
                NEW_TAG.replace('\'', "''"),
                DONE - 100
            ),
        ],
    );
    put(
        &folder,
        "queue_1.sqlite",
        &["CREATE TABLE queued_items (id TEXT, thread_id TEXT, payload_json TEXT)".to_owned()],
    );
    let source = LocalSource::new(
        Arc::new(StdOs),
        &folder.to_string_lossy(),
        Some(Arc::new(Mutex::new(ChainMemory::new(None, true)))),
    )
    .expect("a reader");
    (folder, source)
}

/// NU11R-2: what NU6 decides from (`failures::snapshot_spent` / `snapshot_high` of `failure_snapshot`) is the same
/// whether or not the history has the byte-bound column - as design 2.3 says of the only column it makes optional.
#[test]
fn nu11r_2_the_hint_column_s_absence_changes_no_decision_input_of_nu6() {
    let (with_folder, with_column) = unknown_tag_spent("nu6-with", true);
    let with = with_column.failure_snapshot(A, T).expect("a hint");
    let _ = std::fs::remove_dir_all(&with_folder);
    // The reproduction is meaningful: with the column, NU6 corroborates this failure as a spent codex window.
    assert!(
        failures::snapshot_spent(&with),
        "with the column the snapshot is spent: {with:?}"
    );
    let (without_folder, without_column) = unknown_tag_spent("nu6-without", false);
    let without = without_column.failure_snapshot(A, T).expect("a hint");
    let _ = std::fs::remove_dir_all(&without_folder);
    assert_eq!(
        (
            failures::snapshot_spent(&without),
            failures::snapshot_high(&without)
        ),
        (
            failures::snapshot_spent(&with),
            failures::snapshot_high(&with)
        ),
        "NU11R-2: without rollout_end_byte_offset NU6's corroboration input is lost ({without:?}), so an unknown-tag \
         usage limit is no longer taken up - design 2.3 says only the hint degrades"
    );
}

/// Seat nufix2 (NU11R-2's fix): without the column the snapshot is read up to the end of the turn's own task_complete
/// and never past it - a spent window written only after that end (a later turn's) does not corroborate the failure,
/// with the column or without it.
#[test]
fn nufix2_a_snapshot_after_the_turn_s_own_end_never_speaks_for_it_with_or_without_the_column() {
    for bound in [true, false] {
        let (folder, source) = unknown_tag_failure(&format!("nu6-late-{bound}"), bound, true, 0);
        let hint = source.failure_snapshot(A, T).expect("a hint");
        let _ = std::fs::remove_dir_all(&folder);
        assert!(
            !failures::snapshot_spent(&hint) && !failures::snapshot_high(&hint),
            "a later turn's snapshot spoke for the failure (column {bound}): {hint:?}"
        );
    }
}

/// Seat nufix2 (NU11R-2's fix): the usage-limit reset hint keeps design 2.3's degradation - without the column it is
/// the unknown hint, whatever the file holds.
#[test]
fn nufix2_the_reset_hint_without_the_column_is_still_none() {
    let (folder, source) = unknown_tag_failure("reset-without", false, false, 0);
    let hint = source.reset_hint(A, T).expect("a hint");
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(hint, car_codex::payload::unknown_reset());
}

/// Seat nufix2 (NU11R-2's fix): where more than the scan's 8 MiB of later lines follow the failed turn, the bytes read
/// without the column are still the turn's own (found by its task_complete), not the file's last 8 MiB: the same
/// decision input as with the column.
#[test]
fn nufix2_a_turn_followed_by_more_than_the_scan_window_decides_the_same_without_the_column() {
    let later = car_codex::values::MAX_SCAN_BYTES + 1024 * 1024;
    let mut answers = Vec::new();
    for bound in [true, false] {
        let (folder, source) =
            unknown_tag_failure(&format!("nu6-far-{bound}"), bound, false, later);
        let hint = source.failure_snapshot(A, T).expect("a hint");
        let _ = std::fs::remove_dir_all(&folder);
        answers.push((
            failures::snapshot_spent(&hint),
            failures::snapshot_high(&hint),
        ));
    }
    assert!(
        answers[0].0,
        "with the column the far turn's window is spent"
    );
    assert_eq!(answers[1], answers[0]);
}
