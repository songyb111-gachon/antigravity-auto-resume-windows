//! Seat nu-c (COVERAGE.md T2 #1, found by tests/rustdiff/diffs_store_ledger.py): what a plug's ledger meets when it runs
//! a statement on the claim's handle, as `sqlite3.Connection.execute` answers it in v0.6.26's `_LedgerConnection` -
//! a statement the authorizer refuses raises `DatabaseError` (SQLITE_AUTH), not `OperationalError`; an empty text or a
//! comment is no rows; anything after the first statement but white space and comments is `ProgrammingError`, the rest
//! never prepared (so neither its refusal nor its syntax error answers), and a NUL is `ProgrammingError`; an ATTACH the
//! authorizer lets on is let on once.

use std::sync::{Arc, Mutex};

use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Alternative, Answer, Guarded, Hook, Ledger, Plug, Point};
use car_store::Store;
use car_store::session::Links;

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const NOW: f64 = 1_700_000_100.0;

struct NoLinks;

impl Links for NoLinks {
    fn is_symlink(&self, _path: &std::path::Path) -> bool {
        false
    }
}

/// What one statement answered: its rows, or the class it raised.
type Ran = Result<Vec<Vec<Value>>, &'static str>;

/// A ledger that runs its statements and writes down each answer: `Ok(rows)` or the class raised.
struct Runs {
    statements: Vec<String>,
    seen: Arc<Mutex<Vec<Ran>>>,
}

impl Plug for Runs {
    fn claim_ledger(
        &self,
        connection: &mut dyn Ledger,
        _record: &Value,
        _now: f64,
        _carried: &[Point],
    ) -> Hook<Alternative> {
        let mut seen = self.seen.lock().expect("the log");
        for statement in &self.statements {
            seen.push(
                connection
                    .execute(statement, &[])
                    .map_err(|failed| failed.0),
            );
        }
        Ok(Answer::Defer)
    }
}

fn ran(name: &str, statements: &[&str]) -> Vec<Ran> {
    let folder = std::env::temp_dir().join(format!(
        "car-v0627-nu-c-ledger-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let own = folder
        .join("own.sqlite")
        .to_string_lossy()
        .replace('\'', "''");
    let statements: Vec<String> = statements
        .iter()
        .map(|each| each.replace("{own}", &own))
        .collect();
    let store = Store::open(&folder, Arc::new(NoLinks)).expect("a store");
    store.set_enabled(true, NOW).expect("recovery on");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let plug = Guarded::new(Box::new(Runs {
        statements,
        seen: Arc::clone(&seen),
    }));
    let mut record = Map::new();
    record.insert(Str::new("record_id"), Value::from("rec-1"));
    record.insert(Str::new("thread_id"), Value::from(THREAD));
    let claimed = store
        .reserve_record(&record, NOW, &plug, None)
        .expect("the claim");
    assert!(claimed.0, "{claimed:?}");
    drop(store);
    let _ = std::fs::remove_dir_all(&folder);
    seen.lock().expect("the log").clone()
}

fn one(value: i64) -> Ran {
    Ok(vec![vec![Value::from(value)]])
}

#[test]
fn a_refused_statement_is_a_database_error() {
    let found = ran(
        "refused",
        &[
            "SELECT * FROM notices",
            "DELETE FROM interruptions",
            "BEGIN",
            "PRAGMA query_only = 1",
            "ATTACH 'file:x?mode=memory' AS uri",
            "SELEC 1",
            "SELECT 1",
        ],
    );
    assert_eq!(
        found,
        vec![
            Err("DatabaseError"),
            Err("DatabaseError"),
            Err("DatabaseError"),
            Err("DatabaseError"),
            Err("DatabaseError"),
            Err("OperationalError"),
            one(1),
        ]
    );
}

#[test]
fn one_statement_at_a_time_as_python_judges_it() {
    let found = ran(
        "one",
        &[
            "",
            "   -- a comment",
            "/* only this */",
            "SELECT 1;",
            "SELECT 1; -- and a comment",
            "SELECT 1 /* inside */ ; /* after */",
            "SELECT 1;;",
            "SELECT 1; SELEC 2",
            "SELECT 1; DELETE FROM interruptions",
            "SELECT 1; SELECT 2",
            "SELECT 1\0",
            "DELETE FROM interruptions\0",
        ],
    );
    assert_eq!(
        found,
        vec![
            Ok(Vec::new()),
            Ok(Vec::new()),
            Ok(Vec::new()),
            one(1),
            one(1),
            one(1),
            Err("ProgrammingError"),
            Err("ProgrammingError"),
            Err("ProgrammingError"),
            Err("ProgrammingError"),
            Err("ProgrammingError"),
            Err("ProgrammingError"),
        ]
    );
}

#[test]
fn an_attach_let_on_is_let_on_once() {
    let found = ran(
        "attach",
        &[
            "ATTACH '{own}' AS own",
            "CREATE TABLE own.t (n INTEGER)",
            "INSERT INTO own.t VALUES (3)",
            "SELECT n FROM own.t",
            "ATTACH '{own}' AS again",
            "SELECT 1; ATTACH ':memory:' AS probe",
            "ATTACH ':memory:' AS probe",
        ],
    );
    assert_eq!(
        found,
        vec![
            Ok(Vec::new()),
            Ok(Vec::new()),
            Ok(Vec::new()),
            one(3),
            Err("DatabaseError"),
            Err("ProgrammingError"),
            Ok(Vec::new()),
        ]
    );
}

#[test]
fn the_ledger_can_read_the_store_application_id() {
    assert_eq!(
        ran("application-id", &["PRAGMA main.application_id"]),
        [one(car_store::schema::MARK_VALUE)]
    );
}

#[test]
fn a_failed_errand_check_skips_the_body_and_leaves_the_next_guard_usable() {
    let folder = std::env::temp_dir().join(format!("car-errand-check-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let store = Store::open(&folder, Arc::new(NoLinks)).unwrap();
    store.set_enabled(true, NOW).unwrap();
    let mut calls = 0;
    let failed = store.errand_guard(Some(&mut || Err("RuntimeError")), |_| calls += 1);
    let permitted = store.errand_guard(None, |permitted| permitted);
    drop(store);
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(matches!(
        failed,
        Err(car_store::errors::Error::Python("RuntimeError", _))
    ));
    assert_eq!(calls, 0);
    assert!(permitted.unwrap());
}
