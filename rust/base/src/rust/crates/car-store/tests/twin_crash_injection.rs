//! Rust twins of what the core proxy cannot carry from tests/test_store.py and tests/test_state_readable_from.py
//! (docs/rust/LEDGER-DIFFS-REVIEW.md B1-B4, B6): the tag's tests replace the reference store's `_connection` with one that
//! crashes at a chosen statement, patch `store.sqlite3.connect`, patch `Store._read_settings`, or trace the
//! connection's statements, and car-store's own connection is none of those objects. Here the crash is injected at
//! the closest seam car-store has, SQLite itself: a trigger another connection adds while the store is open, whose body
//! names a function no connection has, so the statement it fires on fails with an OperationalError (not an
//! IntegrityError, which the owner link's UPDATE tolerates as the reference does) after the transaction's earlier
//! statements have run. Whatever the failing statement, the state is the one before: every row, every event, the
//! schema, `user_version` and `application_id`.
//!
//! - CrashInjectionTests `test_T19_register_with_a_parent_is_all_or_nothing` and `test_T19_reserve_is_all_or_nothing`
//! - MigrationTests `test_T19_T37_a_crash_during_migration_leaves_the_old_schema_or_the_new`
//! - MarkTests `test_a_mark_written_in_a_transaction_goes_with_it` (the settings row made invalid, so the opening's
//!   own `read_settings` refuses after `write_mark`)
//! - test_plug_points LedgerTests `test_the_standard_editions_claim_runs_no_statement_it_did_not_run`, at the claim's
//!   seam: a claim that is not `plugged` (the NULL plug's, the standard edition's) never asks the ledger, so it takes
//!   no `SAVEPOINT claim_ledger`; a plugged one asks it once. That the engine passes `plugged: !plug.is_null()` is held
//!   by car-engine/tests/twin_standard_edition_asks_nothing.rs.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Alternative, Answer, Guarded, Hook, Ledger, Plug, Point};
use car_store::claims::Claim;
use car_store::downgrade::downgrade_state;
use car_store::records::Register;
use car_store::schema::{MARK_VALUE, SCHEMA_VERSION};
use car_store::session::Links;
use car_store::{Options, Store};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const NOW: f64 = 1_700_000_100.0;

fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!(
        "car-store-crash-{}-{}-{name}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn key(index: u8) -> String {
    format!("{:02x}", index + 1).repeat(32)
}

fn turn(index: u8) -> String {
    format!("0a1b2c3d-0002-7000-8000-{:012}", index)
}

fn record(index: u8) -> Map {
    let mut map = Map::new();
    let mut put = |name: &str, value: Value| {
        map.insert(Str::new(name), value);
    };
    put("thread_id", Value::from(THREAD));
    put("turn_id", Value::from(turn(index)));
    put("completed_at", Value::Float(110.0));
    put("started_at", Value::Float(105.0));
    put("ordinal", Value::from(i64::from(index)));
    put("interruption_id", Value::from(key(index)));
    put("reset_at", Value::Null);
    put("limit_type", Value::from("x"));
    put("uncertain", Value::Bool(false));
    put("category", Value::from("server_5xx"));
    map
}

struct StdLinks;

impl Links for StdLinks {
    fn is_symlink(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
    }
}

fn options(migrate: bool) -> Options {
    Options {
        migrate,
        check: true,
        clock: Box::new(|| NOW),
        links: Arc::new(StdLinks),
    }
}

fn raw(home: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(home.join("state.sqlite")).unwrap()
}

/// Everything a transaction here may write: the records, the journal (its ids aside), the schema and both header
/// fields.
#[derive(Debug, PartialEq)]
struct Snapshot {
    records: Vec<Vec<rusqlite::types::Value>>,
    events: Vec<Vec<rusqlite::types::Value>>,
    schema: Vec<(String, Option<String>)>,
    user_version: i64,
    application_id: i64,
}

fn rows(
    connection: &rusqlite::Connection,
    sql: &str,
    skip: usize,
) -> Vec<Vec<rusqlite::types::Value>> {
    let mut statement = connection.prepare(sql).unwrap();
    let width = statement.column_count();
    statement
        .query_map([], |row| {
            (skip..width)
                .map(|at| row.get::<_, rusqlite::types::Value>(at))
                .collect()
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn snapshot(home: &Path) -> Snapshot {
    let connection = raw(home);
    let schema = {
        let mut statement = connection
            .prepare("SELECT name, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name")
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let pragma = |name: &str| -> i64 {
        connection
            .query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
            .unwrap()
    };
    Snapshot {
        records: rows(
            &connection,
            "SELECT * FROM interruptions ORDER BY interruption_id",
            0,
        ),
        events: rows(&connection, "SELECT * FROM events ORDER BY event_id", 1),
        schema,
        user_version: pragma("user_version"),
        application_id: pragma("application_id"),
    }
}

/// The crash: a trigger on `on` whose body calls a function no connection has.
fn inject(home: &Path, on: &str) {
    raw(home)
        .execute_batch(&format!(
            "CREATE TRIGGER crash_injected {on} BEGIN SELECT crash_injected_here(); END;"
        ))
        .unwrap();
}

fn remove_injection(home: &Path) {
    raw(home)
        .execute_batch("DROP TRIGGER IF EXISTS crash_injected")
        .unwrap();
}

/// Where a write can be cut: before its first row, after a row, after an owner's link, at the journal's line.
const CRASH_POINTS: [&str; 5] = [
    "BEFORE INSERT ON interruptions",
    "AFTER INSERT ON interruptions",
    "BEFORE UPDATE ON interruptions",
    "AFTER UPDATE ON interruptions",
    "AFTER INSERT ON events",
];

/// `all_or_nothing(build, operation)`: the operation run whole changes the state; cut at each point it raises, leaves
/// the state as before, and the state still opens. Returns the whole run's state.
fn all_or_nothing(
    name: &str,
    build: &dyn Fn(&Path),
    operation: &dyn Fn(&Store) -> car_store::Result<()>,
) -> (PathBuf, Snapshot) {
    let whole = scratch(&format!("{name}-whole"));
    build(&whole);
    let before = snapshot(&whole);
    let store = Store::open_with(&whole, options(false)).unwrap();
    operation(&store).expect("the whole operation");
    drop(store);
    let after = snapshot(&whole);
    assert_ne!(before, after, "{name}: the operation must change something");
    let mut cut = 0;
    for point in CRASH_POINTS {
        let home = scratch(&format!("{name}-cut"));
        build(&home);
        let store = Store::open_with(&home, options(false)).unwrap();
        inject(&home, point);
        let result = operation(&store);
        drop(store);
        remove_injection(&home);
        let found = snapshot(&home);
        if result.is_err() {
            cut += 1;
            assert_eq!(found, before, "{name}: cut at {point}");
        } else {
            // The point is one this operation never reaches: the whole run.
            assert_eq!(found, after, "{name}: {point} not reached");
        }
        assert!(
            Store::open_with(&home, options(false)).is_ok(),
            "{name}: the state still opens"
        );
        let _ = std::fs::remove_dir_all(&home);
    }
    assert!(cut >= 2, "{name}: cut at {cut} points only");
    (whole, after)
}

fn get<'a>(row: &'a Map, name: &str) -> &'a Value {
    row.get(name).unwrap_or(&car_machine::json::NULL)
}

#[test]
fn a_register_with_a_parent_is_all_or_nothing() {
    // A continuation that was claimed and never correlated, deep into its chain; its failed turn's child registered.
    let build = |home: &Path| {
        let store = Store::open_with(home, options(false)).unwrap();
        assert!(
            store
                .register(&record(0), NOW, &Register::default())
                .unwrap()
        );
        drop(store);
        raw(home)
            .execute(
                "UPDATE interruptions SET state='submission_unknown', submitted_at=?1, last_claim_at=?1, \
                 chain_continuations=2, recovery_attempts=2 WHERE interruption_id=?2",
                rusqlite::params![NOW + 1.0, key(0)],
            )
            .unwrap();
    };
    let register = |store: &Store| {
        let options = Register {
            state: "waiting_backoff".into(),
            next_retry_at: Some(NOW + 60.0),
            owner_id: Some(key(0)),
            failed_turn_progress: Value::Bool(false),
            ..Register::default()
        };
        store.register(&record(1), NOW + 10.0, &options).map(|_| ())
    };
    let (home, _) = all_or_nothing("register", &build, &register);
    let store = Store::open_with(&home, options(false)).unwrap();
    let child = store.get(&key(1)).unwrap().expect("the child");
    let parent = store.get(&key(0)).unwrap().expect("the parent");
    assert_eq!(get(&child, "parent_interruption_id"), &Value::from(key(0)));
    assert_eq!(get(&child, "state"), &Value::from("waiting_backoff"));
    assert_eq!(
        get(&parent, "recovery_turn_id"),
        &Value::from(turn(1)),
        "the owner linked to its turn"
    );
    drop(store);
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn a_reserve_is_all_or_nothing() {
    let build = |home: &Path| {
        let store = Store::open_with(home, options(false)).unwrap();
        assert!(
            store
                .register(&record(0), NOW, &Register::default())
                .unwrap()
        );
        store.set_enabled(true, NOW).unwrap();
    };
    let reserve = |store: &Store| {
        let (claimed, gate, _) = store.reserve_detailed(&key(0), NOW + 10.0, &Claim::default())?;
        assert!(claimed || gate.is_none(), "refused by {gate:?}");
        Ok(())
    };
    let (home, _) = all_or_nothing("reserve", &build, &reserve);
    let store = Store::open_with(&home, options(false)).unwrap();
    let row = store.get(&key(0)).unwrap().expect("the record");
    assert_eq!(get(&row, "state"), &Value::from("submitting"));
    assert_eq!(get(&row, "attempt_count"), &Value::from(1i64));
    assert_eq!(get(&row, "last_claim_at"), &Value::Float(NOW + 10.0));
    drop(store);
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn a_crash_during_migration_leaves_the_old_schema_or_the_new() {
    if car_store::SCHEMA_VERSION > 5 {
        return;
    }
    // A state put back to schema 4 holds a record; its migration to 5 adds columns, journals "migrated", then sets
    // user_version 5, all in the opening's one transaction. Cut at the journal's line - after the columns were added -
    // it is still schema 4, as it was.
    let build = |home: &Path| {
        let store = Store::open_with(home, options(false)).unwrap();
        assert!(
            store
                .register(&record(0), NOW, &Register::default())
                .unwrap()
        );
        drop(store);
        downgrade_state(home, 4, &StdLinks).expect("put back to 4");
    };
    let home = scratch("migration");
    build(&home);
    let before = snapshot(&home);
    assert_eq!(before.user_version, 4);
    inject(&home, "AFTER INSERT ON events");
    let refused = Store::open_with(&home, options(true));
    assert!(refused.is_err(), "the crash reached the opening");
    remove_injection(&home);
    assert_eq!(snapshot(&home), before, "the old schema, as it was");
    // And the state, opened again, migrates whole: the new schema.
    let store = Store::open_with(&home, options(true)).expect("migrates");
    assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
    assert!(store.get(&key(0)).unwrap().is_some());
    drop(store);
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn a_mark_written_in_the_openings_transaction_goes_with_it() {
    let home = scratch("mark");
    let store = Store::open_with(&home, options(false)).unwrap();
    assert!(
        store
            .register(&record(0), NOW, &Register::default())
            .unwrap()
    );
    drop(store);
    // Unmarked (as an older version leaves it), and a settings row the opening's own read refuses after the mark.
    raw(&home)
        .execute_batch(
            "PRAGMA application_id=0; PRAGMA ignore_check_constraints=ON; UPDATE settings SET poll_seconds=1;",
        )
        .unwrap();
    let before = snapshot(&home);
    assert_eq!(before.application_id, 0);
    let refused = Store::open_with(&home, options(true))
        .err()
        .expect("the opening fails");
    assert_eq!(refused.message(), "Invalid settings");
    assert_eq!(snapshot(&home), before, "no mark left behind");
    // The control: with the settings valid the same opening marks it.
    raw(&home)
        .execute_batch("UPDATE settings SET poll_seconds=30;")
        .unwrap();
    drop(Store::open_with(&home, options(true)).expect("opens"));
    assert_eq!(snapshot(&home).application_id, MARK_VALUE);
    let _ = std::fs::remove_dir_all(home);
}

/// A plug whose claim ledger holds every claim, and counts each time it is asked.
struct Holding(Arc<Mutex<usize>>);

impl Plug for Holding {
    fn wants(&self, point: Point) -> Result<bool, car_policy::plug::HookFailed> {
        Ok(point == Point::ClaimLedger)
    }
    fn claim_ledger(
        &self,
        _connection: &mut dyn Ledger,
        _record: &Value,
        _now: f64,
        _carried: &[Point],
    ) -> Hook<Alternative> {
        *self.0.lock().unwrap() += 1;
        Ok(Answer::Is(Alternative::Hold))
    }
}

#[test]
fn the_standard_editions_claim_never_asks_a_ledger() {
    let asked = Arc::new(Mutex::new(0));
    let ledger = Guarded::new(Box::new(Holding(Arc::clone(&asked))));
    for plugged in [false, true] {
        let home = scratch(&format!("ledger-{plugged}"));
        let store = Store::open_with(&home, options(false)).unwrap();
        assert!(
            store
                .register(&record(0), NOW, &Register::default())
                .unwrap()
        );
        store.set_enabled(true, NOW).unwrap();
        *asked.lock().unwrap() = 0;
        let claim = Claim {
            plugged,
            ..Claim::default()
        };
        let (claimed, gate, _) = store
            .reserve_ledgered(&key(0), NOW + 10.0, &claim, Some(&ledger))
            .unwrap();
        if plugged {
            assert_eq!(
                *asked.lock().unwrap(),
                1,
                "a plugged claim asks its ledger once"
            );
            assert!(!claimed);
            assert_eq!(gate.as_deref(), Some("submission_safe"));
        } else {
            assert_eq!(
                *asked.lock().unwrap(),
                0,
                "NULL's claim asks no ledger: no savepoint"
            );
            assert!(claimed, "the claim there always was");
        }
        drop(store);
        let _ = std::fs::remove_dir_all(home);
    }
}
