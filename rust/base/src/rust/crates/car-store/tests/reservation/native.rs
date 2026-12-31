//! Schema and SQL of the native Codex join, recorded on 8693b21f1.
use super::*;
use crate::value::{set, string, text_of};
use car_policy::classify::gates::{GATES, Limits, RESENDABLE, Vector, pass};
use car_policy::plug::{Alternative, Answer, Guarded, Hook, Ledger, Plug, Point};
use rusqlite::Connection;

thread_local! {
    static SQL: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn trace(event: TraceEvent<'_>) {
    if let TraceEvent::Profile(stmt, _) = event {
        SQL.with_borrow_mut(|sql| {
            sql.push(stmt.sql().split_whitespace().collect::<Vec<_>>().join(" "))
        });
    }
}

fn schema(db: &Connection) -> String {
    let mut query = db
        .prepare("SELECT sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY name")
        .unwrap();
    query
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(|s| s.unwrap().split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

fn open(home: &Path) -> Store {
    Store::open(home, Arc::new(StdLinks)).unwrap()
}

#[test]
fn schema_five_opens_without_a_writer_or_an_advanced_ledger() {
    let folder = scratch("schema");
    let store = open(&folder);
    assert_eq!(store.schema_version().unwrap(), 5);
    let db = Connection::open(&store.path).unwrap();
    drop(store);
    let shape = schema(&db);
    assert_eq!(shape, include_str!("native_schema.txt").trim_end());
    std::fs::create_dir_all(folder.join("advanced/advanced.sqlite")).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    drop(open(&folder));
    db.execute_batch("ROLLBACK").unwrap();
    let store = open(&folder);
    store.set_enabled(true, NOW).unwrap();
    store
        .register(&record(0, "server_5xx"), NOW, &Register::default())
        .unwrap();
    assert!(store.reserve(&key(0), NOW, &Claim::default()).unwrap());
    assert!(store.submission_guard(&key(0), |allowed| allowed).unwrap());
    assert_eq!(schema(&db), shape);
    drop((store, db));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_existing_owner_is_neither_validated_nor_rewritten() {
    let folder = scratch("untouched");
    let store = open(&folder);
    let db = Connection::open(&store.path).unwrap();
    drop(store);
    // Open once as a previous build which maintained the index.
    drop(indexed(&folder));
    db.execute(
        "INSERT INTO sqlite5_one_open_reservation VALUES (?,'plug','old',7)",
        [THREAD],
    )
    .unwrap();
    let store = open(&folder);
    store.set_enabled(true, NOW).unwrap();
    store
        .register(&record(0, "server_5xx"), NOW, &Register::default())
        .unwrap();
    assert!(store.reserve(&key(0), NOW, &Claim::default()).unwrap());
    assert!(store.submission_guard(&key(0), |allowed| allowed).unwrap());
    assert!(
        store
            .release_claim(&key(0), "waiting_retry", "test", NOW, None, "engine")
            .unwrap()
    );
    assert_eq!(
        db.query_row(
            "SELECT owner,generation FROM sqlite5_one_open_reservation WHERE thread_id=?",
            [THREAD],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        )
        .unwrap(),
        ("old".into(), 7)
    );
    drop((store, db));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn core_claim_release_and_resend() {
    let folder = scratch("core");
    let mut s = open(&folder);
    s.set_enabled(true, NOW).unwrap();
    s.register(&record(0, "server_5xx"), NOW, &Register::default())
        .unwrap();
    s.connection
        .as_mut()
        .unwrap()
        .trace_v2(TraceEventCodes::SQLITE_TRACE_PROFILE, Some(trace))
        .unwrap();
    assert!(s.reserve(&key(0), NOW, &Claim::default()).unwrap());
    assert!(s.submission_guard(&key(0), |allowed| allowed).unwrap());
    assert!(
        s.release_claim(&key(0), "waiting_retry", "test", NOW, None, "engine")
            .unwrap()
    );
    assert!(s.reserve(&key(0), NOW, &Claim::default()).unwrap());
    let mut change = Map::new();
    set(&mut change, "state", string("submission_unknown"));
    set(&mut change, "last_error", string(RESENDABLE[0]));
    s.update(&key(0), &change, &Default::default()).unwrap();
    let mut vector = Vector::default();
    for name in GATES {
        vector.set(name, pass());
    }
    let claim = Claim {
        plugged: true,
        carried: [Point::Schedule].into_iter().collect(),
        gates: Some(vector),
        limits: Some(Limits {
            max_no_progress: 5.0,
            max_chain_continuations: 10.0,
            max_recovery_attempts: 4.0,
            max_chain_seconds: None,
            managed_max_recovery_attempts: None,
        }),
        resend: Some((30.0, 300.0)),
        ..Claim::default()
    };
    assert!(s.reserve(&key(0), NOW + 60.0, &claim).unwrap());
    assert!(s.submission_guard(&key(0), |allowed| allowed).unwrap());
    assert!(!s.reserve(&key(0), NOW + 120.0, &claim).unwrap());
    let actual = SQL.take().join("\n");
    assert_eq!(actual, include_str!("native_core.txt").trim_end());
    drop(s);
    std::fs::remove_dir_all(folder).unwrap();
}

struct Edition(bool);
impl Plug for Edition {
    fn claim_ledger(
        &self,
        ledger: &mut dyn Ledger,
        row: &Value,
        _: f64,
        _: &[Point],
    ) -> Hook<Alternative> {
        let Value::Object(row) = row else {
            panic!("record")
        };
        let phase = text_of(row, "phase").unwrap();
        if self.0 {
            if phase == "claim" {
                ledger
                    .execute("ATTACH ':memory:' AS advanced", &[])
                    .unwrap();
                ledger
                    .execute("CREATE TABLE advanced.spend(n INTEGER)", &[])
                    .unwrap();
                ledger
                    .execute("INSERT INTO advanced.spend VALUES(1)", &[])
                    .unwrap();
            } else {
                assert_eq!(
                    ledger.execute("SELECT n FROM advanced.spend", &[]).unwrap(),
                    [vec![Value::from(1)]]
                );
            }
        }
        ledger
            .execute(
                if phase == "claim" {
                    "SELECT 1"
                } else {
                    "SELECT 2"
                },
                &[],
            )
            .unwrap();
        Ok(Answer::Defer)
    }
}

fn plug(attached: bool) {
    let folder = scratch("plug");
    let mut s = open(&folder);
    s.set_enabled(true, NOW).unwrap();
    let mut row = Map::new();
    set(&mut row, "record_id", string("rec-1"));
    set(&mut row, "thread_id", string(THREAD));
    let ledger = Guarded::new(Box::new(Edition(attached)));
    s.connection
        .as_mut()
        .unwrap()
        .trace_v2(TraceEventCodes::SQLITE_TRACE_PROFILE, Some(trace))
        .unwrap();
    assert!(s.reserve_record(&row, NOW, &ledger, None).unwrap().0);
    assert!(s.record_guard(&row, &ledger, NOW, |ok| ok).unwrap());
    s.set_enabled(false, NOW).unwrap();
    assert!(!s.record_guard(&row, &ledger, NOW, |ok| ok).unwrap());
    let actual = SQL.take().join("\n");
    let expected = if attached {
        include_str!("native_attached.txt")
    } else {
        include_str!("native_generic.txt")
    };
    assert_eq!(actual, expected.trim_end());
    drop(s);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn attached_ledger() {
    plug(true)
}

#[test]
fn generic_ledger() {
    plug(false)
}
