//! Rebuild upgrade.sql with golden/export_evening.py. Python's engine rules are in
//! dispatch.py:35-60 (consent and schedule), reconcile.py:80-128 (marker or
//! uncertainty), outcome.py:75 (progress), livequota.py:42-52 (the pool's
//! reading), outcome.py:207-208 (empty) and __init__.py:131-147 (only unsent rows get an attempt).
use crate::{app::*, evening::*};
use car_machine::{domain::ids, json::Value};
use car_store::Row;

fn row(records: &[Row], number: u32) -> &Row {
    records
        .iter()
        .find(|r| text(r, "thread_id") == id(number).as_str())
        .expect("the Python stop")
}

/// 0.1.4's watcher makes the ids with the key of its folder (`runtime/app.py` `engine`), which here is another one each time.
fn with_key(mut sql: String, key: &str) -> String {
    for number in 1..=8 {
        let talk = id(number);
        let named = |key: &str| {
            let turn = Value::from(event(&talk, 3).as_str());
            let (thread, at) = (Value::from(talk.as_str()), Value::Float(EVENING));
            ids::interruption_id(&thread, &turn, &at, &Value::from(3), &Value::from(key)).unwrap()
        };
        let (old, new) = (named(""), named(key));
        assert!(sql.contains(&old));
        sql = sql.replace(&old, &new).replace(&old[..16], &new[..16]);
    }
    sql
}

#[test]
fn upgrade_evening() {
    let evening = Evening::new("upgrade");
    let state = evening.files.scene.root.join("state");
    std::fs::create_dir(&state).unwrap();
    let sql = include_str!("upgrade.sql").replace("-- PRAGMA ", "PRAGMA ");
    let sql = with_key(sql, &evening.key());
    let db = rusqlite::Connection::open(state.join("state.sqlite")).unwrap();
    db.execute_batch(&sql).unwrap();
    db.execute("UPDATE interruptions SET home_key=?1", [evening.key()])
        .unwrap();
    drop(db);
    evening.clock.set(EVENING + 1200.);
    let mut rig = Rig::new(&evening);
    let old = rig.records();
    assert_eq!(old.len(), 8);
    assert!(!rig.store.thread_enabled(id(7).as_str()).unwrap());
    let mut other_pool = None;
    for number in 2..=8 {
        let stop = row(&old, number);
        let limit = if number == 8 {
            Error::Limit(CLAUDE, OTHER_RESET)
        } else {
            Error::Limit(GEMINI, EVENING + 600.)
        };
        let mut talk = Talk::new(number, &[(EVENING - 900., None), (EVENING, Some(limit))]);
        assert_eq!(text(stop, "turn_id"), event(&talk.id, 3).as_str());
        if matches!(number, 4 | 5) {
            talk.turn(EVENING + 710., &text(stop, "marker"), None);
        }
        evening.files.write(&talk);
        if number == 2 {
            evening.other.replace(Some(talk));
        } else if number == 8 {
            other_pool = Some(talk);
        }
    }

    // A past reset still needs a look at the meter, which says empty.
    let mut ticks = |times: &[f64]| {
        for &time in times {
            evening.clock.set(time);
            rig.tick();
        }
        rig.records()
    };
    let first = ticks(&[EVENING + 1200., EVENING + 1260., RESET - 1.]);
    assert_eq!(text(row(&first, 1), "state"), "waiting_reset");
    assert_eq!(text(row(&first, 2), "state"), "waiting_for_usage");
    assert!(evening.requests.borrow().is_empty());
    let second = ticks(&[RESET + 60., RESET + 120., RESET + 300., OTHER_RESET - 1.]);
    assert_eq!(text(row(&second, 8), "state"), "waiting_reset");
    assert_eq!(evening.requests.borrow().len(), 2);
    evening.other.replace(other_pool);
    let end = ticks(&[
        OTHER_RESET + 60.,
        OTHER_RESET + 120.,
        OTHER_RESET + 600.,
        OTHER_RESET + 7200.,
    ]);
    let mut requests = evening.requests.borrow().clone();
    requests.sort();
    assert_eq!(requests, [id(1).as_str(), id(2).as_str(), id(8).as_str()]);
    assert_eq!(evening.sent.borrow().len(), 3);
    assert_eq!(end.len(), old.len());
    assert_eq!(text(row(&end, 3), "last_error"), "no_receipt_do_not_resend");
    assert_eq!(row(&end, 5), row(&old, 5));
    assert_eq!(row(&end, 6), row(&old, 6));
    assert!(!rig.store.thread_enabled(id(7).as_str()).unwrap());
    for n in 1..=8 {
        let (before, after) = (row(&old, n), row(&end, n));
        for field in [
            "interruption_id",
            "marker",
            "conversation_pool",
            "blocked_pool",
        ] {
            assert_eq!(before[field], after[field], "{n} {field}");
        }
        let state = match n {
            3 => "submission_unknown",
            6 => "cancelled",
            7 => "waiting_reset",
            _ => "recovered",
        };
        assert_eq!(text(after, "state"), state, "{n}");
        if matches!(n, 3..=7) {
            assert_eq!(before["submitted_at"], after["submitted_at"]);
            assert_eq!(before["attempt_count"], after["attempt_count"]);
        }
        if matches!(n, 1 | 2 | 8) {
            assert_eq!(after["attempt_count"], car_store::value::int(1));
            let marker = text(before, "marker");
            assert!(
                evening
                    .sent
                    .borrow()
                    .iter()
                    .any(|words| words.contains(&marker))
            );
        }
        if state == "recovered" {
            assert_eq!(text(after, "recovery_turn_id"), event(&id(n), 4).as_str());
        }
    }
}
