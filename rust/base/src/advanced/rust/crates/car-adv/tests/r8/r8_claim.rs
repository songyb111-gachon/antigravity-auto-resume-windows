use super::*;
use crate::ledger::Answer;
use crate::runtime::{Raise, claim::with_replaced_claim, key_of};
use car_policy::plug::{Alternative, Guarded};
use rusqlite::Connection;
use std::cell::Cell;
use std::rc::Rc;

struct Foreign;
impl Ledger for Foreign {
    fn lend(&mut self, with: &mut dyn FnMut(&dyn std::any::Any)) -> bool {
        with(&"another database");
        true
    }
}

struct Unreliable(Option<Connection>);
impl Ledger for Unreliable {
    fn lend(&mut self, with: &mut dyn FnMut(&dyn std::any::Any)) -> bool {
        if let Some(connection) = &self.0 {
            with(connection);
            with(connection);
        }
        self.0.is_none()
    }
}

#[test]
fn a_claim_uses_the_first_callback_even_if_the_ledger_reports_otherwise() {
    let home = Home::new("loan");
    let plug = home.plain();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let replaced = Rc::new(
        move |_: &Connection, _: &Value, _: f64, _: &Value, _: &Value, _: bool| {
            count.set(count.get() + 1);
            Ok(Answer::Defer)
        },
    );
    let row = car_machine::json::from_str(r#"{"interruption_id":"row"}"#).unwrap();
    let key = key_of(&row);
    let mut ledger = Unreliable(Some(Connection::open_in_memory().unwrap()));
    with_replaced_claim(replaced, || {
        plug.runtime().enter(|r| {
            let points = [Point::Text, Point::Concurrency];
            for point in points {
                r.acted
                    .borrow_mut()
                    .entry(key.clone())
                    .or_default()
                    .insert((point, ID.into(), None));
            }
            assert_eq!(r.claim(&mut ledger, &row, NOW, &points), Ok(None));
            assert_eq!(calls.get(), 1);
            assert!(r.acted_entries().is_empty());
            assert_eq!(r.texted.borrow()[&key], [ID]);
            assert_eq!(r.pooled.borrow()[&key], [ID]);
            r.moved(&row, crate::runtime::SUBMITTING).unwrap();
            assert!(r.pooled.borrow().is_empty() && r.texted.borrow().is_empty());
            assert_eq!(
                r.claim(&mut Unreliable(None), &row, NOW, &[]),
                Err(Raise("ProgrammingError"))
            );
            assert_eq!(calls.get(), 1);
        })
    });
}

fn unavailable(ledger: &mut dyn Ledger, name: &str) {
    let home = Home::new(name);
    home.plain().runtime().enter(|r| {
        let own = car_machine::json::from_str(r#"{"record_id":"own","phase":null}"#).unwrap();
        let other = car_machine::json::from_str(r#"{"interruption_id":"row"}"#).unwrap();
        let hold = Ok(Some(Alternative::Hold));
        assert_eq!(r.claim(ledger, &own, NOW, &[]), hold);
        let act = || {
            r.acted
                .borrow_mut()
                .entry(key_of(&other))
                .or_default()
                .insert((Point::Text, ID.into(), None));
        };
        act();
        assert_eq!(r.claim(ledger, &other, NOW, &[Point::Concurrency]), hold);
        assert!(r.acted_entries().is_empty());
        act();
        assert_eq!(r.claim(ledger, &other, NOW, &[Point::Text]), hold);
        assert!(r.acted_entries().is_empty());
        assert!(r.texted.borrow().is_empty() && r.pooled.borrow().is_empty());
        assert_eq!(
            r.claim(ledger, &other, NOW, &[Point::Text]),
            Err(Raise("ProgrammingError"))
        );
    });
}

#[test]
fn no_connection() {
    unavailable(&mut Absent, "absent")
}
#[test]
fn wrong_connection() {
    unavailable(&mut Foreign, "foreign")
}

#[test]
fn only_a_deferred_claim_commits_both_attached_writes() {
    for outcome in ["defer", "hold", "raise", "panic"] {
        let home = Home::new(outcome);
        let plug = home.plain();
        let shared = plug.runtime().clone();
        let path = shared.enter(|r| {
            r.state.writing(|_| Ok(())).unwrap();
            r.state.path.clone()
        });
        let store = car_store::Store::open(
            std::path::Path::new(&plug.paths.state_dir),
            Arc::new(car_control::host::Probe),
        )
        .unwrap();
        store.set_enabled(true, NOW).unwrap();
        let guarded = Guarded::new(Box::new(plug));
        let mut record = Map::new();
        let id = "a".repeat(64);
        let thread = "11111111-1111-4111-8111-111111111111";
        record.insert("record_id".into(), Value::from(id.as_str()));
        record.insert("thread_id".into(), Value::from(thread));
        // Exercise the normal claim branch even though reserve_record adds a phase.
        record.insert("interruption_id".into(), Value::from("row"));
        let wrote = Rc::new(Cell::new(0));
        let count = wrote.clone();
        let replacement = Rc::new(
            move |connection: &Connection, _: &Value, _: f64, _: &Value, _: &Value, _: bool| {
                assert!(!connection.is_autocommit());
                assert!(connection.execute_batch("SAVEPOINT inner").is_err());
                assert!(shared.enter(|r| r.state.attach(connection)).unwrap());
                // The store verifies the in-flight owner before granting the reservation.
                connection
                    .execute(
                        "INSERT INTO advanced.records(record_id,capability,thread_id,state,created_at,claimed_at,claims)
                         VALUES(?, 'headless_run', ?, 'in_flight', ?, ?, 1)",
                        (&id, thread, NOW, NOW),
                    )
                    .unwrap();
                connection
                    .execute(
                        "INSERT INTO advanced.journal(at,code) VALUES(?, 'acted')",
                        [NOW],
                    )
                    .unwrap();
                connection
                    .execute(
                        "INSERT INTO advanced.spend(at,capability,thread_id) VALUES(?, 'headless_run', ?)",
                        (NOW, thread),
                    )
                    .unwrap();
                count.set(count.get() + 1);
                match outcome {
                    "hold" => Ok(Answer::Hold),
                    "defer" => Ok(Answer::Defer),
                    "raise" => Err(crate::state::Error::Python("ValueError", "test".into())),
                    _ => panic!("after both writes"),
                }
            },
        );
        let (reserved, _, _) = with_replaced_claim(replacement, || {
            store.reserve_record(&record, NOW, &guarded, None)
        })
        .unwrap();
        assert_eq!(wrote.get(), 1, "{outcome}");
        assert_eq!(reserved, outcome == "defer", "{outcome}");
        assert_eq!(
            guarded.failures(),
            u64::from(matches!(outcome, "panic" | "raise"))
        );
        let read = Connection::open(path).unwrap();
        for table in ["journal", "spend", "records"] {
            let n: i64 = read
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(n, i64::from(reserved), "{outcome} {table}");
        }
    }
}

#[test]
fn the_proxy_uses_the_lent_object_until_its_scope_ends() {
    use crate::state::sql::{Elsewhere, Ran, autocommit, run_elsewhere};
    struct Remote;
    impl Elsewhere for Remote {
        fn run(&self, _: &str, _: &[Value]) -> crate::state::Result<Ran> {
            panic!("no SQL expected")
        }
        fn autocommit(&self) -> bool {
            false
        }
    }
    struct Local<'a>(&'a Connection);
    impl Ledger for Local<'_> {
        fn lend(&mut self, with: &mut dyn FnMut(&dyn std::any::Any)) -> bool {
            with(self.0);
            true
        }
    }
    let home = Home::new("identity");
    let connection = Connection::open_in_memory().unwrap();
    let another = Connection::open_in_memory().unwrap();
    let replacement = Rc::new(
        move |lent: &Connection, _: &Value, _: f64, _: &Value, _: &Value, _: bool| {
            assert!(lent.is_autocommit());
            assert!(!autocommit(lent));
            assert!(autocommit(&another));
            Ok(Answer::Defer)
        },
    );
    run_elsewhere(&connection, Rc::new(Remote), || {
        with_replaced_claim(replacement, || {
            home.plain().runtime().enter(|r| {
                assert_eq!(
                    r.claim(&mut Local(&connection), &Value::Null, NOW, &[]),
                    Ok(None)
                )
            });
        })
    });
    assert!(autocommit(&connection));
}
