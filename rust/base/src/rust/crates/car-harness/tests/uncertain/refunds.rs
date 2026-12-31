use super::*;

#[test]
fn a_failed_refund_precedes_reconciliation_even_after_five_minutes() {
    for action in ["exclusive", "retry", "cancel", "pause", "restart", "later"] {
        let mut w = scratch(&format!("refund-{action}"));
        let (_, id) = due(&mut w, world::QUEUED);
        let state = w.store.path.clone();
        let writer = Connection::open(&state).unwrap();
        w.engine.log_sink = Box::new(move |_, event, _| {
            if event == "queue_submission_started" {
                writer
                    .execute_batch(if action == "exclusive" {
                        "BEGIN EXCLUSIVE"
                    } else {
                        "BEGIN IMMEDIATE"
                    })
                    .unwrap();
            }
        });
        w.tick(130.);
        w.engine.log_sink = Box::new(|_, _, _| {});
        assert_eq!(
            w.store.get(&id).unwrap().unwrap()["state"],
            "submitting".into()
        );
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
        if action == "cancel" {
            w.store
                .cancel_interruption(&id, BASE + 140., "gui")
                .unwrap();
        } else if action == "pause" {
            w.store.set_enabled(false, BASE + 140.).unwrap();
        } else if action == "restart" {
            restart(&mut w);
        } else if action == "later" {
            Connection::open(&state).unwrap().execute("UPDATE interruptions SET submitted_at=submitted_at+1,last_claim_at=last_claim_at+1",[]).unwrap();
        }
        w.clock.turn(400.);
        w.engine.watch().unwrap();
        let row = w.store.get(&id).unwrap().unwrap();
        if matches!(action, "later" | "restart") {
            assert_eq!(row["state"], "submission_unknown".into());
            continue;
        }
        assert_eq!(row["attempt_count"], 0.into());
        assert_eq!(row["last_claim_at"], Value::Null);
        w.tick(130.);
        assert_eq!(
            w.sim.sends.load(Ordering::SeqCst),
            u64::from(matches!(action, "retry" | "exclusive"))
        );
    }
}

#[test]
fn five_consent_read_errors_are_not_launch_attempts() {
    let mut w = scratch("consent-read");
    let (_, id) = due(&mut w, world::QUEUED);
    let state = w.store.path.clone();
    w.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            Connection::open(&state)
                .unwrap()
                .execute_batch("ALTER TABLE threads RENAME TO unavailable_threads")
                .unwrap();
        }
    });
    for _ in 0..5 {
        w.tick(130.);
        Connection::open(&w.store.path)
            .unwrap()
            .execute_batch("ALTER TABLE unavailable_threads RENAME TO threads")
            .unwrap();
        let row = w.store.get(&id).unwrap().unwrap();
        assert_eq!(row["attempt_count"], 0.into());
        assert_eq!(row["retry_count"], 0.into());
        assert_eq!(row["last_claim_at"], Value::Null);
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    }
    w.engine.log_sink = Box::new(|_, _, _| {});
    w.tick(130.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}
