//! The plug seam here is a real attached SQLite ledger. It deliberately
//! knows nothing about the index. A hold must still roll back everything.
use super::*;
use crate::value::{set, string, text_of};
use car_policy::plug::{Alternative, Answer, Guarded, Hook, Ledger, Plug, Point};
use rusqlite::Connection;

#[path = "children.rs"]
mod children;

const NEXT: &str = "0a1b2c3d-0001-7000-8000-000000000002";
const CAUSES: &[&str] = &[
    "usage_limit",
    "network_transient",
    "timeout",
    "rate_limit_transient",
    "server_5xx",
    "stream_interrupted",
    "reset_rules",
    "continuations",
    "prompts",
    "chat_messages",
];

fn path(home: &Path) -> PathBuf {
    home.join("advanced").join("advanced.sqlite")
}

struct Edition(PathBuf);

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
        if !ledger
            .execute("PRAGMA database_list", &[])
            .unwrap()
            .iter()
            .any(|r| r[1] == string("advanced"))
        {
            let file = self.0.to_string_lossy().replace('\'', "''");
            ledger
                .execute(&format!("ATTACH DATABASE '{file}' AS advanced"), &[])
                .unwrap();
        }
        let thread = &row["thread_id"];
        let phase = text_of(row, "phase");
        if phase == Some("launch") {
            return Ok(Answer::Defer);
        }
        if !ledger
            .execute(
                "SELECT 1 FROM advanced.records WHERE thread_id=? AND state='in_flight'",
                std::slice::from_ref(thread),
            )
            .unwrap()
            .is_empty()
        {
            return Ok(Answer::Is(Alternative::Hold));
        }
        if phase == Some("claim") {
            ledger.execute("UPDATE advanced.records SET state='in_flight', claims=claims+1 WHERE record_id=? AND thread_id=? AND state='waiting'",
                &[row["record_id"].clone(),thread.clone()]).unwrap();
            ledger
                .execute(
                    "INSERT INTO advanced.spend VALUES(?)",
                    &[row["record_id"].clone()],
                )
                .unwrap();
        }
        Ok(Answer::Defer)
    }
}

fn fixture(home: &Path) -> Store {
    let store = Store::open(home, Arc::new(StdLinks)).unwrap();
    store.set_enabled(true, NOW).unwrap();
    std::fs::create_dir(home.join("advanced")).unwrap();
    let db = Connection::open(path(home)).unwrap();
    db.execute_batch("CREATE TABLE records(record_id TEXT PRIMARY KEY,thread_id TEXT,state TEXT,claims INTEGER,capability TEXT);
        CREATE TABLE spend(record_id TEXT)").unwrap();
    store
}

fn plug(cause: usize) -> bool {
    cause >= 6
}

fn prepare(store: &Store, i: usize, cause: usize, thread: &str) {
    if plug(cause) {
        Connection::open(path(&store.state_dir))
            .unwrap()
            .execute(
                "INSERT INTO records VALUES (?,?,'waiting',0,?)",
                [&key(i), thread, CAUSES[cause]],
            )
            .unwrap();
    } else {
        let mut row = record(i, CAUSES[cause]);
        set(&mut row, "thread_id", string(thread));
        assert!(store.register(&row, NOW, &Register::default()).unwrap());
    }
}

fn request(i: usize, thread: &str) -> Map {
    let mut row = Map::new();
    set(&mut row, "record_id", string(&key(i)));
    set(&mut row, "thread_id", string(thread));
    row
}

fn claim(store: &Store, i: usize, cause: usize, thread: &str) -> bool {
    let ledger = Guarded::new(Box::new(Edition(path(&store.state_dir))));
    let answer = if plug(cause) {
        store.reserve_record(&request(i, thread), NOW, &ledger, None)
    } else {
        store.reserve_ledgered(
            &key(i),
            NOW,
            &Claim {
                plugged: true,
                ..Default::default()
            },
            Some(&ledger),
        )
    }
    .unwrap();
    if !answer.0 {
        assert_eq!(answer.1.as_deref(), Some("submission_safe"), "{answer:?}");
    }
    answer.0
}

fn finish(store: &Store, i: usize, cause: usize, thread: &str) {
    if plug(cause) {
        let ledger = Guarded::new(Box::new(Edition(path(&store.state_dir))));
        assert!(
            store
                .record_guard(&request(i, thread), &ledger, NOW, |permitted| permitted)
                .unwrap()
        );
        assert_eq!(
            Connection::open(path(&store.state_dir))
                .unwrap()
                .execute(
                    "UPDATE records SET state='finished' WHERE record_id=? AND state='in_flight'",
                    [key(i)]
                )
                .unwrap(),
            1
        );
    } else {
        assert!(
            store
                .submission_guard(&key(i), |permitted| permitted)
                .unwrap()
        );
        assert!(
            store
                .release_claim(&key(i), "cancelled", "abandoned", NOW, None, "engine")
                .unwrap()
        );
    }
}

fn verify(store: &Store, thread: &str, expected: &str) {
    let db = store.connection();
    let id: String = db
        .query_row(
            "SELECT owner FROM sqlite5_one_open_reservation WHERE thread_id=?",
            [thread],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(id, expected);
    let core: i64 = db
        .query_row(
            "SELECT count(*) FROM interruptions WHERE thread_id=? AND state='submitting'",
            [thread],
            |r| r.get(0),
        )
        .unwrap();
    let own: i64 = Connection::open(path(&store.state_dir))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM records WHERE thread_id=? AND state='in_flight'",
            [thread],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(core + own, 1);
}

fn pair(a: usize, b: usize, race: bool) {
    let home = scratch("pairs");
    let s = fixture(&home);
    prepare(&s, 0, a, THREAD);
    prepare(&s, 1, b, THREAD);
    prepare(&s, 2, b, NEXT);
    let mut t = Store::open(&home, Arc::new(StdLinks)).unwrap();
    let (first, second) = if race {
        let go = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let other = &mut t;
            let barrier = &go;
            let y = scope.spawn(move || {
                barrier.wait();
                claim(other, 1, b, THREAD)
            });
            go.wait();
            (claim(&s, 0, a, THREAD), y.join().unwrap())
        })
    } else {
        (claim(&s, 0, a, THREAD), claim(&t, 1, b, THREAD))
    };
    assert_ne!(first, second, "{} against {}", CAUSES[a], CAUSES[b]);
    if !race {
        assert!(first);
    }
    let (win, lose) = if first { (0, 1) } else { (1, 0) };
    verify(&s, THREAD, &key(win));
    assert!(claim(&s, 2, b, NEXT));
    verify(&s, NEXT, &key(2));
    finish(&s, win, [a, b][win], THREAD);
    assert!(claim(&t, lose, [a, b][lose], THREAD));
    verify(&s, THREAD, &key(lose));
    drop((s, t));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn one_open_reservation() {
    for a in 0..CAUSES.len() {
        for b in 0..CAUSES.len() {
            pair(a, b, false);
            pair(a, b, true);
        }
    }
}

#[test]
fn disagreement_is_local_and_restart_rebuilds_both_ledgers() {
    let home = scratch("stale");
    let s = fixture(&home);
    for (i, cause, thread) in [(0, 0, THREAD), (1, 6, NEXT), (2, 1, THREAD), (3, 0, NEXT)] {
        prepare(&s, i, cause, thread);
    }
    assert!(claim(&s, 0, 0, THREAD));
    let db = s.connection();
    assert!(
        db.execute(
            "INSERT INTO sqlite5_one_open_reservation VALUES(?,'core','different',0)",
            [THREAD]
        )
        .is_err()
    );
    db.execute(
        "DELETE FROM sqlite5_one_open_reservation WHERE thread_id=?",
        [THREAD],
    )
    .unwrap();
    let err = s.reserve(&key(2), NOW, &Claim::default()).unwrap_err();
    assert!(err.message().contains("disagrees"));
    assert!(!s.submission_guard(&key(0), |ok| ok).unwrap());
    assert!(claim(&s, 1, 6, NEXT));
    // Check before the restart. A rebuild can mask a missing plug insert.
    verify(&s, NEXT, &key(1));
    db.execute("UPDATE sqlite5_one_open_reservation SET owner='wrong'", [])
        .unwrap();
    assert!(
        s.reserve(&key(3), NOW, &Claim::default())
            .unwrap_err()
            .message()
            .contains("disagrees")
    );
    drop(s);
    let s = Store::open(&home, Arc::new(StdLinks)).unwrap();
    assert!(!claim(&s, 2, 1, THREAD));
    assert!(!claim(&s, 3, 0, NEXT));
    assert!(!s.reserve(&key(3), NOW, &Claim::default()).unwrap());
    verify(&s, THREAD, &key(0));
    verify(&s, NEXT, &key(1));
    drop(s);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn queue_evidence_and_old_writers() {
    let home = scratch("older");
    let s = fixture(&home);
    for i in 0..2 {
        prepare(&s, i, 0, THREAD);
    }
    drop(s);
    let raw = Connection::open(home.join("state.sqlite")).unwrap();
    for (state, queue, held) in [
        ("submitting", None, true),
        ("queued", None, true),
        ("withdrawn_unconfirmed", None, true),
        ("submission_unknown", Some(NEXT), true),
        ("submission_unknown", None, false),
    ] {
        raw.execute("UPDATE interruptions SET state=?,queue_id=?,submitted_at=100,withdrawn_at=100,withdraw_reason='cancel' WHERE interruption_id=?",
            rusqlite::params![state,queue,key(0)]).unwrap();
        raw.execute("DELETE FROM sqlite5_one_open_reservation", [])
            .unwrap();
        let s = Store::open(&home, Arc::new(StdLinks)).unwrap();
        assert_eq!(
            s.others_in_flight(THREAD, &key(1)).unwrap(),
            i64::from(held)
        );
        assert_eq!(claim(&s, 1, 0, THREAD), !held);
    }
    drop(raw);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn an_unknown_advanced_state_only_blocks_its_thread() {
    let home = scratch("unknown");
    let s = fixture(&home);
    prepare(&s, 0, 1, THREAD);
    prepare(&s, 1, 2, NEXT);
    prepare(&s, 2, 7, THREAD);
    let db = Connection::open(path(&home)).unwrap();
    db.execute_batch(
        "INSERT INTO records VALUES('other', CAST(x'ff' AS TEXT),'in_flight',1,'prompts')",
    )
    .unwrap();
    drop(s);
    let s = Store::open(&home, Arc::new(StdLinks)).unwrap();
    db.execute("UPDATE records SET state='new_unknown_state'", [])
        .unwrap();
    assert!(
        s.reserve(&key(0), NOW, &Claim::default())
            .unwrap_err()
            .message()
            .contains("disagrees")
    );
    assert!(claim(&s, 1, 2, NEXT));
    db.execute("UPDATE records SET state='waiting'", [])
        .unwrap();
    assert!(claim(&s, 0, 1, THREAD));
    drop((db, s));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn rollback_keeps_the_spend_and_both_owners_together() {
    let home = scratch("rollback");
    let s = fixture(&home);
    prepare(&s, 0, 6, THREAD);
    let db = s.connection();
    db.execute_batch("CREATE TEMP TRIGGER fail_owner BEFORE INSERT ON main.sqlite5_one_open_reservation BEGIN SELECT RAISE(ABORT,'test'); END").unwrap();
    let ledger = Guarded::new(Box::new(Edition(path(&home))));
    assert!(
        s.reserve_record(&request(0, THREAD), NOW, &ledger, None)
            .is_err()
    );
    let adv = Connection::open(path(&home)).unwrap();
    assert_eq!(
        adv.query_row("SELECT count(*) FROM spend", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        adv.query_row("SELECT state FROM records", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "waiting"
    );
    db.execute_batch("DROP TRIGGER fail_owner").unwrap();
    assert!(claim(&s, 0, 6, THREAD));
    verify(&s, THREAD, &key(0));
    drop((adv, s));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn newer_evidence_cannot_clear_another_owner() {
    let home = scratch("generation");
    let s = fixture(&home);
    prepare(&s, 0, 6, THREAD);
    prepare(&s, 1, 0, THREAD);
    assert!(claim(&s, 0, 6, THREAD));
    finish(&s, 0, 6, THREAD);
    let db = Connection::open(path(&home)).unwrap();
    db.execute("UPDATE records SET claims=claims+1", [])
        .unwrap();
    assert!(
        s.reserve(&key(1), NOW - 300.0, &Claim::default())
            .unwrap_err()
            .message()
            .contains("disagrees")
    );
    db.execute("UPDATE records SET claims=claims-1", [])
        .unwrap();
    assert!(claim(&s, 1, 0, THREAD));
    drop((db, s));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn an_eligible_resend_needs_a_new_reservation() {
    use car_policy::classify::gates::{GATES, Limits, RESENDABLE, Vector, pass};
    let home = scratch("resend");
    let s = fixture(&home);
    prepare(&s, 0, 0, THREAD);
    prepare(&s, 1, 0, THREAD);
    assert!(claim(&s, 0, 0, THREAD));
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
    let ledger = Guarded::new(Box::new(Edition(path(&home))));
    let resend = |at| {
        s.reserve_ledgered(&key(0), at, &claim, Some(&ledger))
            .unwrap()
    };
    assert!(!resend(NOW - 100.0).0);
    let sent = resend(NOW + 60.0);
    assert!(sent.0, "{sent:?}");
    verify(&s, THREAD, &key(0));
    assert!(!s.reserve(&key(1), NOW + 100.0, &Claim::default()).unwrap());
    assert!(!resend(NOW + 120.0).0);
    drop(s);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn existing_double_owner_does_not_hide_the_next_thread() {
    let home = scratch("two");
    let s = fixture(&home);
    prepare(&s, 0, 0, THREAD);
    prepare(&s, 1, 0, THREAD);
    prepare(&s, 2, 0, NEXT);
    s.connection()
        .execute(
            "UPDATE interruptions SET state='submitting', submitted_at=100 WHERE thread_id=?",
            [THREAD],
        )
        .unwrap();
    drop(s);
    let s = Store::open(&home, Arc::new(StdLinks)).unwrap();
    assert!(
        s.reserve(&key(0), NOW, &Claim::default())
            .unwrap_err()
            .message()
            .contains("disagrees")
    );
    assert!(claim(&s, 2, 0, NEXT));
    drop(s);
    std::fs::remove_dir_all(home).unwrap();
}
