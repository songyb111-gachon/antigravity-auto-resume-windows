//! car-store on its own, in scratch folders: the cases the differential harness (tests/rustdiff/diffs_store.py)
//! runs against the reference, kept here as table tests so `cargo test` holds them without a Python.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use car_machine::json::{Map, Str, Value};
use car_store::claims::Claim;
use car_store::records::Register;
use car_store::schema::{MARK_VALUE, SCHEMA_VERSION};
use car_store::session::Links;
use car_store::{Kind, Options, Store};

#[path = "store/retry.rs"]
mod retry;

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const NOW: f64 = 1_700_000_100.0;

fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!(
        "car-store-test-{}-{}-{name}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn key(index: u8) -> String {
    format!("{:02x}", index + 1).repeat(32)
}

fn record(index: u8, category: &str) -> Map {
    let mut map = Map::new();
    let mut put = |name: &str, value: Value| {
        map.insert(Str::new(name), value);
    };
    put("thread_id", Value::from(THREAD));
    put(
        "turn_id",
        Value::from(format!("0a1b2c3d-0002-7000-8000-{:012}", index)),
    );
    put("completed_at", Value::Float(110.0));
    put("started_at", Value::Float(105.0));
    put("ordinal", Value::from(i64::from(index)));
    put("interruption_id", Value::from(key(index)));
    put("reset_at", Value::Null);
    put("limit_type", Value::from("x"));
    put("uncertain", Value::Bool(false));
    put("category", Value::from(category));
    map
}

/// std's own reading of a link: car-platform's probe is the product's, and these folders hold no junction.
struct StdLinks;

impl Links for StdLinks {
    fn is_symlink(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
    }
}

fn pinned(migrate: bool) -> Options {
    Options {
        migrate,
        check: true,
        clock: Box::new(|| NOW),
        links: Arc::new(StdLinks),
    }
}

#[test]
fn a_fresh_state_is_schema_5_and_marked_by_the_watcher() {
    let home = scratch("fresh");
    let store = Store::open_with(&home, pinned(false)).expect("opens");
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    assert_eq!(
        store.pragma("application_id").unwrap(),
        Value::from(MARK_VALUE)
    );
    assert_eq!(
        store.pragma("busy_timeout").unwrap(),
        Value::from(10_000i64)
    );
    assert_eq!(store.pragma("foreign_keys").unwrap(), Value::from(1i64));
    assert_eq!(store.pragma("synchronous").unwrap(), Value::from(2i64));
    assert_eq!(store.pragma("journal_mode").unwrap(), Value::from("delete"));
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn ambiguous_parent_stops_child_without_confirming_delivery() {
    for (cancel, paused, budget) in [(true, false, 3.), (false, false, 3.), (false, true, 4.)] {
        let home = scratch("ambiguous");
        let store = Store::open_with(&home, pinned(false)).unwrap();
        store.set_enabled(true, NOW).unwrap();
        store
            .register(&record(0, "server_5xx"), NOW, &Register::default())
            .unwrap();
        let db = rusqlite::Connection::open(home.join("state.sqlite")).unwrap();
        db.execute("UPDATE interruptions SET last_error='duplicate_marker', cancel_requested=?, no_progress_count=2, last_claim_at=?", rusqlite::params![cancel, NOW]).unwrap();
        drop(db);
        if paused {
            store.set_enabled(false, NOW + 0.5).unwrap();
        }
        let opts = Register {
            owner_id: Some(key(0)),
            failed_turn_progress: false.into(),
            limits: Some(car_policy::classify::gates::Limits {
                max_no_progress: budget,
                max_chain_continuations: 6.,
                max_recovery_attempts: 4.,
                max_chain_seconds: None,
                managed_max_recovery_attempts: None,
            }),
            ..Register::default()
        };
        assert!(
            store
                .register(&record(1, "server_5xx"), NOW + 1.0, &opts)
                .unwrap()
        );
        let child = store.get(&key(1)).unwrap().unwrap();
        assert_eq!(child["no_progress_count"], Value::from(3i64));
        if paused {
            let (granted, _, why) = store
                .reserve_detailed(&key(1), NOW + 1000., &Claim::default())
                .unwrap();
            assert!(!granted);
            assert_eq!(why.as_deref(), Some("paused"));
        } else {
            let stopped = if cancel {
                "cancelled"
            } else {
                "no_progress_exhausted"
            };
            assert_eq!(child["state"], Value::from(stopped));
        }
        assert_eq!(
            store.get(&key(0)).unwrap().unwrap()["recovery_turn_id"],
            Value::Null
        );
        drop(store);
        std::fs::remove_dir_all(home).unwrap();
    }
}

#[test]
fn hunt_restoring_starts_a_visible_wait_without_the_old_outcome() {
    use car_store::records::Update;
    let home = scratch("restore");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    let id = key(0);
    store
        .register(&record(0, "server_5xx"), NOW, &Register::default())
        .unwrap();
    let fail = |at| {
        let changes = Map::from([
            ("state".into(), Value::from("retry_budget_exhausted")),
            ("outcome_at".into(), Value::Float(at)),
        ]);
        store.update(&id, &changes, &Update::default()).unwrap();
    };
    fail(NOW);
    store.hide_history(NOW + 1., "gui").unwrap();
    assert!(store.history(false, 10).unwrap().is_empty());
    assert!(store.restore_budget(&id, NOW + 2., "gui", 3).unwrap());
    let row = store.pending().unwrap().pop().unwrap();
    assert_eq!(
        (&row["history_hidden_at"], &row["outcome_at"]),
        (&Value::Null, &Value::Null)
    );
    fail(NOW + 3.);
    assert_eq!(
        store.history(false, 10).unwrap()[0]["outcome_at"],
        Value::Float(NOW + 3.)
    );
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn hunt_a_switch_cannot_undo_another_connections_cancellation() {
    let home = scratch("bound");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    let other = Store::open_with(&home, pinned(false)).unwrap();
    store
        .register(&record(0, "server_5xx"), NOW, &Register::default())
        .unwrap();
    let id = key(0);
    assert!(
        store
            .set_bound_enabled(&id, THREAD, true, "gui")
            .unwrap()
            .is_some()
    );
    other.cancel_thread(THREAD, NOW + 1., "gui").unwrap();
    let stale = store.set_bound_enabled(&id, THREAD, true, "gui").unwrap();
    assert!(!other.thread_enabled(THREAD).unwrap());
    assert!(stale.is_none());
    drop(other);
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn hunt_latest_outcome_can_be_older_than_two_hundred_detections() {
    let home = scratch("recent");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    for i in 0..=200 {
        store
            .register(
                &record(i, "server_5xx"),
                NOW + f64::from(i),
                &Register::default(),
            )
            .unwrap();
    }
    for i in [197, 198, 199, 200, 0] {
        let changes = Map::from([
            ("state".into(), Value::from("retry_budget_exhausted")),
            (
                "outcome_at".into(),
                Value::Float(NOW + if i == 0 { 400. } else { f64::from(i) }),
            ),
        ]);
        store
            .update(&key(i), &changes, &Default::default())
            .unwrap();
    }
    let recent = store.recent_outcomes().unwrap();
    assert_eq!(recent.len(), 4);
    assert_eq!(recent[0]["interruption_id"], Value::from(key(0)));
    assert_eq!(recent[1]["interruption_id"], Value::from(key(200)));
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn registration_rechecks_the_tier_changed_after_detection() {
    let home = scratch("tier");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    store.set_enabled(true, NOW).unwrap();
    for (index, tier, hold) in [(0, "ask_first", "ask"), (1, "notify_only", "notify_only")] {
        store
            .set_thread_tier(THREAD, &Value::from("automatic"), NOW, "gui")
            .unwrap();
        let detected = Register::default();
        assert_eq!(store.thread_tier(THREAD).unwrap(), Value::from("automatic"));
        store
            .set_thread_tier(THREAD, &Value::from(tier), NOW, "gui")
            .unwrap();
        assert!(
            store
                .register(&record(index, "server_5xx"), NOW, &detected)
                .unwrap()
        );
        assert_eq!(
            store.get(&key(index)).unwrap().unwrap().get("hold"),
            Some(&Value::from(hold))
        );
        assert!(
            !store
                .reserve_detailed(&key(index), NOW + 10.0, &Claim::default())
                .unwrap()
                .0
        );
    }
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn one_claim_then_possibly_sent() {
    let home = scratch("claim");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    store.set_enabled(true, NOW).unwrap();
    assert!(
        store
            .register(&record(0, "server_5xx"), NOW, &Register::default())
            .unwrap()
    );
    assert!(
        !store
            .register(&record(0, "server_5xx"), NOW, &Register::default())
            .unwrap()
    );
    let claim = Claim::default();
    assert_eq!(
        store.reserve_detailed(&key(0), NOW + 10.0, &claim).unwrap(),
        (true, None, None)
    );
    assert_eq!(
        store.reserve_detailed(&key(0), NOW + 11.0, &claim).unwrap(),
        (
            false,
            Some("submission_safe".into()),
            Some("possibly_sent".into())
        )
    );
    // A kind core never recovers alone is refused by the NULL plug's claim.
    assert!(
        store
            .register(&record(1, "unknown"), NOW, &Register::default())
            .unwrap()
    );
    let (granted, gate, _) = store.reserve_detailed(&key(1), NOW + 12.0, &claim).unwrap();
    assert!(!granted);
    assert_eq!(gate.as_deref(), Some("submission_safe"));
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn an_existing_file_is_not_a_copy_of_the_state_being_upgraded() {
    if car_store::SCHEMA_VERSION > 5 {
        return;
    }
    use car_store::session::{utc_stamp, wall_clock};
    let home = scratch("forensic");
    drop(Store::open_with(&home, pinned(true)).unwrap());
    car_store::downgrade::downgrade_state(&home, 4, &StdLinks).unwrap();
    let start = wall_clock();
    // Cover a change of second while the store opens.
    for offset in 0..30 {
        let stamp = utc_stamp(start + f64::from(offset));
        let backup = home.join(format!("state.v4-backup-{stamp}.sqlite"));
        std::fs::write(backup, b"unrelated").unwrap();
    }
    let refused = Store::open_with(&home, pinned(true)).is_err();
    let old = rusqlite::Connection::open(home.join("state.sqlite")).unwrap();
    let version: i64 = old
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    drop(old);
    std::fs::remove_dir_all(home).unwrap();
    assert!(refused);
    assert_eq!(version, 4);
}

#[test]
fn state_text_refuses_every_control_character() {
    for c in (0_u8..=31).chain(127..=159) {
        let value = Value::from(format!("a{}b", char::from(c)));
        assert!(
            car_store::validate::short_text(&value, "last_error", 240, true).is_err(),
            "{c}"
        );
    }
}

#[test]
fn an_older_schema_waits_for_the_watcher_and_a_newer_one_is_refused() {
    let home = scratch("versions");
    drop(Store::open_with(&home, pinned(false)).unwrap());
    let path = home.join("state.sqlite");
    let set = |sql: &str| {
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch(sql).unwrap();
    };
    let next = SCHEMA_VERSION + 1;
    let version = "PRAGMA user_version";
    set(&format!("{version}={next}; PRAGMA application_id=0;"));
    let open = |migrate| Store::open_with(&home, pinned(migrate));
    let refused = open(false).err().expect("refused");
    assert_eq!(refused.kind(), Some(Kind::StateFromNewerVersion));
    set(&format!("{version}={SCHEMA_VERSION};"));
    assert!(
        open(true).is_ok(),
        "a current state opens and is marked again"
    );
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn interrupted_first_creation_leaves_a_state_that_can_still_open() {
    let home = scratch("interrupt");
    std::fs::create_dir_all(&home).unwrap();
    // Simulate a journal the first creator cannot write.
    let obstacle = car_machine::pyfile::sole(&home.join("state.sqlite-journal")).unwrap();
    drop(Store::open_with(&home, pinned(false)));
    drop(obstacle);
    let again = Store::open_with(&home, pinned(false)).expect("opens after the interruption");
    assert_eq!(again.schema_version().unwrap(), SCHEMA_VERSION);
    drop(again);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn an_empty_existing_file_is_never_reset() {
    let home = scratch("empty");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("state.sqlite"), b"").unwrap();
    let refused = Store::open_with(&home, pinned(false))
        .err()
        .expect("refused");
    assert_eq!(
        refused.message(),
        "Existing state is empty or uninitialized; refusing to reset"
    );
    std::fs::remove_dir_all(home).unwrap();
}

/// test_store `a_row_with_a_column_this_version_does_not_know_is_a_record_schema_error`: a column another
/// connection adds AFTER the store is open is in the next row a read gives (SQLite re-prepares the statement
/// on its first step), so every read of a record fails closed with the record-schema error.
#[test]
fn a_column_added_after_the_store_opened_is_a_record_schema_error() {
    let home = scratch("newcolumn");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    store.set_enabled(true, NOW).unwrap();
    assert!(
        store
            .register(&record(0, "server_5xx"), NOW, &Register::default())
            .unwrap()
    );
    // Read once first, so the store's connection has prepared every statement on the old schema.
    assert!(store.get(&key(0)).unwrap().is_some());
    let other = rusqlite::Connection::open(home.join("state.sqlite")).unwrap();
    other
        .execute_batch("ALTER TABLE interruptions ADD COLUMN from_a_newer_version TEXT")
        .unwrap();
    let reads: [(&str, Result<usize, car_store::Error>); 4] = [
        (
            "get",
            store.get(&key(0)).map(|row| usize::from(row.is_some())),
        ),
        ("all_records", store.all_records().map(|rows| rows.len())),
        ("pending", store.pending().map(|rows| rows.len())),
        ("history", store.history(true, 100).map(|rows| rows.len())),
    ];
    for (name, read) in reads {
        let refused = read.err().unwrap_or_else(|| panic!("{name} read the row"));
        assert_eq!(refused.message(), "Invalid record schema", "{name}");
        assert_eq!(refused.kind(), Some(Kind::RecordSchemaMismatch), "{name}");
    }
    drop(other);
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

/// A probe that holds every path to be a junction: a name surrogate that `is_symlink` (CPython's, symbolic links only)
/// is not.
struct JunctionEverywhere;

impl Links for JunctionEverywhere {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
    fn is_name_surrogate(&self, _path: &Path) -> bool {
        true
    }
}

/// F1 (AUDIT-v0628): a state folder that is a junction is refused as a symbolic link is - v0.6.26 opened it and wrote
/// the state through it - and nothing is made there.
#[test]
fn a_state_folder_that_is_a_junction_is_refused() {
    let home = scratch("junction");
    std::fs::create_dir_all(&home).unwrap();
    let options = Options {
        migrate: false,
        check: true,
        clock: Box::new(|| NOW),
        links: Arc::new(JunctionEverywhere),
    };
    let refused = Store::open_with(&home, options).err().expect("refused");
    assert!(
        refused
            .to_string()
            .contains("State paths must not be symbolic links"),
        "{refused}"
    );
    assert!(!home.join("state.sqlite").exists(), "nothing was written");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn retry_after_wake_is_independent_of_the_journal() {
    let home = scratch("retry-receipt");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    store.set_enabled(true, NOW).unwrap();
    assert!(
        store
            .register(&record(0, "server_5xx"), NOW, &Register::default())
            .unwrap()
    );
    let id = key(0);
    let at = NOW + 2.0;
    assert!(store.request_retry_now(&id, at, "gui").unwrap().0);
    drop(store);
    let db = rusqlite::Connection::open(home.join("state.sqlite")).unwrap();
    db.execute_batch("DELETE FROM events").unwrap();
    drop(db);
    let store = Store::open_with(&home, pinned(false)).unwrap();
    let found = (
        store.retried_at(&id, at).unwrap(),
        store.retried_at(&id, at + 1.0).unwrap(),
    );
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
    assert_eq!(found, (true, false));
}

/// Preserve damaged receipts, initialize empty ones and bound the answer history.
#[test]
fn answered_requests_survive_a_broken_or_an_empty_receipts_file() {
    let home = scratch("receipts");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    store.set_enabled(true, NOW).unwrap();
    assert!(
        store
            .register(&record(0, "server_5xx"), NOW, &Register::default())
            .unwrap()
    );
    let receipts = home.join("usage-answers.sqlite");
    let id = key(0);
    let broken = b"not a database, and long enough to be read as one";
    for (round, before) in [&b"x"[..], broken, b""].into_iter().enumerate() {
        std::fs::write(&receipts, before).unwrap();
        let at = NOW + round as f64;
        assert!(store.ask_usage_check(&id, at, "retry").unwrap());
        assert!(!store.usage_check_done(&id, at, at).unwrap_or(false));
        store.usage_not_checked(&id, at, "busy").unwrap();
        assert_eq!(store.usage_check_asked(&id), None, "round {round}");
        if !before.is_empty() {
            assert_eq!(std::fs::read(&receipts).unwrap(), before);
        }
    }
    let db = rusqlite::Connection::open(&receipts).unwrap();
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<3000)
         INSERT INTO answers SELECT 'old-'||i, 'x' FROM n",
    )
    .unwrap();
    assert!(store.ask_usage_check(&id, NOW + 9.0, "retry").unwrap());
    store.usage_not_checked(&id, NOW + 9.0, "busy").unwrap();
    let held: i64 = db
        .query_row("SELECT count(*) FROM answers", [], |row| row.get(0))
        .unwrap();
    assert_eq!(held, 1000);
    // A request's lock is there only while it is used: none is left, however many were asked.
    let left: Vec<_> = std::fs::read_dir(home.join("usage-checks"))
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert!(left.is_empty(), "{left:?}");
    drop((db, store));
    std::fs::remove_dir_all(home).unwrap();
}

/// Which folder the default home was is written when it changes, and never at another start.
#[test]
fn the_default_homes_folder_is_noted_once() {
    let home = scratch("default-home");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    let file = home.join("default-home.txt");
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    store.note_default_home(&first).unwrap();
    let said = std::fs::read_to_string(&file).unwrap();
    assert_eq!(said, format!("0 {first}\n"));
    std::fs::remove_file(&file).unwrap();
    std::fs::write(&file, &said).unwrap();
    let made = std::fs::metadata(&file).unwrap().modified().unwrap();
    store.note_default_home(&first).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), made);
    store.note_default_home(&second).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 2);
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

/// A line of another shape is a later version's: its file is left as it is, and nothing is noted.
#[test]
fn a_later_versions_note_of_the_default_home_is_not_written_over() {
    let home = scratch("default-later");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    let file = home.join("default-home.txt");
    let said = format!("0 {} v2\n\n5 {}\n", "a".repeat(64), "b".repeat(64));
    std::fs::write(&file, &said).unwrap();
    let _ = store.note_default_home(&"c".repeat(64));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), said);
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_new_tier_follows_a_withdrawal_or_an_exhausted_budget_back_to_waiting() {
    use car_store::claims::Withdrawn;
    let home = scratch("reversible");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    store.set_enabled(true, NOW).unwrap();
    for i in 0..3 {
        store
            .register(&record(i, "server_5xx"), NOW, &Register::default())
            .unwrap();
    }
    let db = car_store::session::connect(&store.path).unwrap();
    db.execute(
        "UPDATE interruptions SET state='retry_budget_exhausted' WHERE interruption_id=?1",
        [key(0)],
    )
    .unwrap();
    db.execute(
        "UPDATE interruptions SET state='withdrawn_unconfirmed', submitted_at=?1, withdrawn_at=?1,
        withdraw_reason='paused', withdraw_deleted=1 WHERE interruption_id<>?2",
        rusqlite::params![NOW, key(0)],
    )
    .unwrap();
    let tier = Value::from("ask_first");
    store
        .set_thread_tier(THREAD, &tier, NOW + 1., "gui")
        .unwrap();
    assert!(store.restore_budget(&key(0), NOW + 2., "gui", 3).unwrap());
    for i in [1, 2] {
        assert!(
            store
                .release_withdrawn(
                    &key(i),
                    NOW + 301.,
                    &Withdrawn {
                        window: 300.,
                        later_turn: false,
                        marker_rows: 0,
                        row_present: false,
                        fresh: true,
                        target: "waiting_retry".into(),
                        next_retry_at: None,
                    }
                )
                .unwrap()
        );
    }
    for i in 0..3 {
        assert_eq!(
            store.get(&key(i)).unwrap().unwrap()["hold"],
            Value::from("ask")
        );
        assert!(
            !store
                .reserve(&key(i), NOW + 400., &Claim::default())
                .unwrap()
        );
    }
    // An approval survives a new attempt under the same tier.
    assert!(
        store
            .release_hold(&key(1), THREAD, NOW + 401., "gui")
            .unwrap()
            .0
    );
    assert!(
        store
            .reserve(&key(1), NOW + 402., &Claim::default())
            .unwrap()
    );
    store
        .set_thread_tier(THREAD, &tier, NOW + 403., "gui")
        .unwrap();
    assert_eq!(store.get(&key(1)).unwrap().unwrap()["hold"], Value::Null);
    drop(db);
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

fn uncertain(store: &Store) {
    store.set_enabled(true, NOW).unwrap();
    store
        .register(&record(0, "server_5xx"), NOW, &Register::default())
        .unwrap();
    assert!(
        store
            .reserve(&key(0), NOW + 10., &Claim::default())
            .unwrap()
    );
    store
        .update(
            &key(0),
            &Map::from([("state".into(), Value::from("submission_unknown"))]),
            &Default::default(),
        )
        .unwrap();
}

#[test]
fn a_conversation_cancel_reaches_an_uncertain_submission_still_followed() {
    let home = scratch("cancel-followed");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    uncertain(&store);
    store.cancel_thread(THREAD, NOW + 11., "gui").unwrap();
    store
        .set_thread_enabled(THREAD, true, "gui", Some(NOW + 12.))
        .unwrap();
    let row = store.get(&key(0)).unwrap().unwrap();
    assert_eq!(row["state"], Value::from("submission_unknown"));
    assert!(car_machine::pyval::truthy(&row["cancel_requested"]));
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn history_keeps_the_last_instant_of_follow_up() {
    let home = scratch("follow-boundary");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    uncertain(&store);
    let through = NOW + 10. + car_store::actions::UNKNOWN_WINDOW;
    assert_eq!(
        store.hide_history(through, "gui").unwrap()["kept"],
        Value::from(1)
    );
    assert_eq!(
        store.hide_history(through + 1., "gui").unwrap()["hidden"],
        Value::from(1)
    );
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_resume_preserves_the_take_back_of_the_previous_period() {
    let home = scratch("pause-between-looks");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    uncertain(&store);
    store.set_enabled(false, NOW + 11.).unwrap();
    store.set_enabled(true, NOW + 11.).unwrap();
    drop(store);
    let store = Store::open_with(&home, pinned(false)).unwrap();
    assert_eq!(
        store.get(&key(0)).unwrap().unwrap()["withdraw_reason"],
        Value::from("paused")
    );
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[path = "store/stop_memory.rs"]
mod stop_memory;
