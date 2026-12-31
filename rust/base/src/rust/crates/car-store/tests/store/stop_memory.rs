use super::*;

#[test]
fn a_refused_resend_keeps_the_first_uncertain_submission_and_its_window() {
    let home = scratch("unlaunched-resend");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    uncertain(&store);
    let db = rusqlite::Connection::open(&store.path).unwrap();
    db.execute(
        "UPDATE interruptions SET last_error='no_receipt_do_not_resend'",
        [],
    )
    .unwrap();
    let prior = store.get(&key(0)).unwrap().unwrap();
    db.execute(r#"UPDATE interruptions SET state='submitting',attempt_count=attempt_count+1,submitted_at=?1,
         last_claim_at=?1,gate_eval_at=?1,gate_eval='{"submission_safe":["PASS","resend"]}',last_error=NULL"#,[NOW+999.]).unwrap();
    let undo = || {
        store
            .refund_launch(
                &prior,
                &Value::Float(NOW + 999.),
                "submission_unknown",
                "released_before_send",
                NOW + 1000.,
                NOW + 1010.,
            )
            .unwrap()
    };
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let start = std::time::Instant::now();
    let mut busy = false;
    store.try_at_stop(|| {
        busy = store
            .refund_launch(
                &prior,
                &Value::Float(NOW + 999.),
                "submission_unknown",
                "released_before_send",
                NOW + 1000.,
                NOW + 1010.,
            )
            .unwrap_err()
            .message()
            == "State transaction failed";
    });
    assert!(busy && start.elapsed() < std::time::Duration::from_secs(1));
    db.execute_batch("ROLLBACK").unwrap();
    assert!(undo());
    assert!(!undo());
    let row = store.get(&key(0)).unwrap().unwrap();
    assert_eq!(row, prior);
    assert!(car_policy::classify::gates::resend_candidate(
        &row,
        NOW + 1000.,
        (900., 21600.)
    ));
    drop((db, store));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn launch_consent_sees_a_pause_after_the_claim_even_after_resume() {
    let home = scratch("pause-before-launch");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    uncertain(&store);
    store.set_enabled(true, NOW + 10.).unwrap();
    let db = rusqlite::Connection::open(&store.path).unwrap();
    db.execute(
        "UPDATE interruptions SET state='submitting', queue_id=NULL",
        [],
    )
    .unwrap();
    // A row changed behind the store's back owns no open reservation until the next open reads it.
    drop(store);
    let store = Store::open_with(&home, pinned(false)).unwrap();
    let consent = || store.submission_consent(&key(0), |answer| answer).unwrap();
    assert_eq!(consent(), Some(true));
    store.set_enabled(false, NOW + 11.).unwrap();
    assert_eq!(consent(), Some(false));
    store.set_enabled(true, NOW + 12.).unwrap();
    assert_eq!(consent(), Some(false));
    drop((db, store));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn stopped_unknown_cannot_be_claimed_again() {
    let home = scratch("stopped-uncertain");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    uncertain(&store);
    let mut row = store.get(&key(0)).unwrap().unwrap();
    row.insert("last_error".into(), "no_receipt_do_not_resend".into());
    let eligible =
        |row: &Map| car_policy::classify::gates::resend_candidate(row, NOW + 1000., (900., 21600.));
    assert!(eligible(&row));
    row.insert("withdraw_reason".into(), "paused".into());
    assert!(!eligible(&row));
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}
#[test]
fn observe_off_and_pause_keep_followed_stops() {
    for observe in [true, false] {
        let home = scratch("prior-reason");
        let store = Store::open_with(&home, pinned(false)).unwrap();
        uncertain(&store);
        store
            .update(
                &key(0),
                &Map::from([("withdraw_reason".into(), "projection_stale".into())]),
                &Default::default(),
            )
            .unwrap();
        if observe {
            store.set_observe_only(true).unwrap();
            store.set_observe_only(false).unwrap();
        } else {
            store.set_enabled(false, NOW + 11.).unwrap();
            store.set_enabled(true, NOW + 12.).unwrap();
        }
        drop(store);
        let store = Store::open_with(&home, pinned(false)).unwrap();
        assert_eq!(
            store.get(&key(0)).unwrap().unwrap()["withdraw_reason"],
            Value::from(if observe { "observe_only" } else { "paused" })
        );
        drop(store);
        std::fs::remove_dir_all(home).unwrap();
    }
}

#[test]
fn retirement_hints_are_bounded_across_restarts() {
    let home = scratch("retirement");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    for n in 0..20 {
        store
            .remember_folder(&format!("{n:064x}"), &format!("D:/test{n}"))
            .unwrap()
    }
    drop(store);
    let store = Store::open_with(&home, pinned(false)).unwrap();
    let found = store.watched_folders().unwrap();
    assert_eq!(found.len(), 16);
    assert_eq!(found[0].1, "D:/test19");
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_repeated_unknown_result_is_recognized_after_restart() {
    let home = scratch("already-announced");
    let store = Store::open_with(&home, pinned(false)).unwrap();
    uncertain(&store);
    store
        .update(
            &key(0),
            &Map::from([
                ("state".into(), Value::from("withdrawn_unconfirmed")),
                ("withdrawn_at".into(), Value::Float(NOW + 12.)),
                ("withdraw_reason".into(), Value::from("paused")),
                ("withdraw_deleted".into(), Value::Bool(true)),
            ]),
            &Default::default(),
        )
        .unwrap();
    drop(store);
    let store = Store::open_with(&home, pinned(false)).unwrap();
    assert!(store.entered_before(&key(0), "submission_unknown").unwrap());
    assert!(!store.entered_before(&key(1), "submission_unknown").unwrap());
    assert!(!store.entered_before(&key(0), "turn_started").unwrap());
    drop(store);
    std::fs::remove_dir_all(home).unwrap();
}
#[test]
fn a_new_claim_gets_a_new_notice_but_pruning_does_not() {
    for prune in [true, false] {
        let home = scratch("result-generation");
        let store = Store::open_with(&home, pinned(false)).unwrap();
        uncertain(&store);
        drop(store);
        let db = rusqlite::Connection::open(home.join("state.sqlite")).unwrap();
        if prune {
            db.execute("DELETE FROM events", []).unwrap();
        } else {
            db.execute("UPDATE interruptions SET attempt_count=attempt_count+1,last_claim_at=last_claim_at+1",[]).unwrap();
            db.execute("INSERT INTO events(at,code,interruption_id,actor,flags) VALUES (?, 'claim', ?, 'engine',0)",rusqlite::params![NOW+11.,key(0)]).unwrap();
        }
        drop(db);
        let store = Store::open_with(&home, pinned(false)).unwrap();
        let repeated = store.entered_before(&key(0), "submission_unknown").unwrap();
        drop(store);
        std::fs::remove_dir_all(home).unwrap();
        assert_eq!(repeated, prune);
    }
}
