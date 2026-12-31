use super::*;

#[test]
fn stop_during_a_receipt_or_the_next_preparation_stops_the_same_tick() {
    for during_receipt in [true, false] {
        let mut w = scratch(&format!("stop-in-tick-{during_receipt}"));
        let first = limit(&mut w, BASE + 60.);
        let next = limit(&mut w, BASE + 61.);
        w.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
        let stopped = std::rc::Rc::new(std::cell::Cell::new(false));
        let seen = stopped.clone();
        w.engine.stop_pending =
            Box::new(move |launching| (during_receipt || launching) && seen.get());
        let request = stopped.clone();
        if during_receipt {
            meter::during("backend.send", move || request.set(true));
        } else {
            let attempts = std::cell::Cell::new(0);
            w.engine.log_sink = Box::new(move |_, event, _| {
                if event == "queue_submission_started" {
                    attempts.set(attempts.get() + 1);
                    if attempts.get() == 2 {
                        request.set(true);
                    }
                }
            });
        }
        w.tick(130.);
        assert!(stopped.get());
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
        let rows = [first, next].map(|t| w.store.get(&w.record(&t)).unwrap().unwrap());
        let waiting = rows
            .iter()
            .find(|r| r["submitted_at"] == Value::Null)
            .unwrap();
        assert_eq!(waiting["attempt_count"], 0.into());
        assert_eq!(waiting["last_claim_at"], Value::Null);
        stopped.set(false);
        w.tick(130.);
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 2);
    }
}

#[test]
fn a_matching_turn_does_not_hide_the_queued_message_from_pause() {
    let (mut w, plug) = message("stop-overlap");
    let thread = plug.0.lock().unwrap().thread.clone();
    let now = w.clock.now();
    w.codex(|home| home.fail_with(&thread, now, "serverOverloaded"));
    let history =
        rusqlite::Connection::open(w.sim.home().root.join("thread_history_1.sqlite")).unwrap();
    let marker = car_machine::domain::ids::short_marker(MESSAGE);
    assert_eq!(
        history
            .execute(
                "UPDATE thread_items SET item_json=json_set(item_json,'$.content[0].text',?1)
         WHERE turn_id=(SELECT turn_id FROM thread_turns ORDER BY rollout_ordinal DESC LIMIT 1)
         AND item_type='userMessage'",
                [format!("Go on with the list\n\n{marker}")]
            )
            .unwrap(),
        1
    );
    w.store.set_enabled(false, now).unwrap();
    w.tick(1.);
    assert_eq!(queued(&w), 0);
    w.tick(60.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn a_paused_message_retries_a_refused_delete_even_without_history() {
    for outage in [true, false] {
        let (mut w, plug) = message(&format!("stop-outage-{outage}"));
        let history =
            rusqlite::Connection::open(w.sim.home().root.join("thread_history_1.sqlite")).unwrap();
        if outage {
            history
                .execute_batch("ALTER TABLE thread_items RENAME TO away")
                .unwrap();
        }
        w.store.set_enabled(false, w.clock.now()).unwrap();
        let queue = queue_db(&w);
        queue.execute_batch("CREATE TRIGGER refuse BEFORE DELETE ON queued_items BEGIN SELECT RAISE(IGNORE); END").unwrap();
        w.tick(1.);
        assert_eq!(queued(&w), 1);
        assert_eq!(plug.0.lock().unwrap().told, ["sent", "withdraw_refused"]);
        queue.execute_batch("DROP TRIGGER refuse").unwrap();
        w.tick(1.);
        assert_eq!(queued(&w), 1);
        w.tick(11.);
        assert_eq!(queued(&w), 0);
        if outage {
            assert!(!plug.0.lock().unwrap().told.iter().any(|s| s == "withdrawn"));
            history
                .execute_batch("ALTER TABLE away RENAME TO thread_items")
                .unwrap();
        }
        w.tick(60.);
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
        assert_eq!(plug.0.lock().unwrap().told.last().unwrap(), "withdrawn");
    }
}

#[test]
fn a_confirmed_delete_waits_for_history_across_a_restart() {
    across_restart(true);
    across_restart(false);
}

fn across_restart(receipted: bool) {
    let (mut w, plug) = message(&format!("stop-history-restart-{receipted}"));
    if !receipted {
        plug.0.lock().unwrap().sent.as_mut().unwrap().0 = Value::Null;
        restarted(&mut w, &plug);
    }
    let db = rusqlite::Connection::open(w.sim.home().root.join("thread_history_1.sqlite")).unwrap();
    db.execute_batch("ALTER TABLE thread_items RENAME TO away")
        .unwrap();
    w.store.set_enabled(false, w.clock.now()).unwrap();
    w.tick(1.);
    assert_eq!(queued(&w), 0);
    assert_eq!(plug.0.lock().unwrap().told, ["sent", "withdraw_refused"]);
    restarted(&mut w, &plug);
    db.execute_batch("ALTER TABLE away RENAME TO thread_items")
        .unwrap();
    w.tick(1.);
    assert_eq!(
        plug.0.lock().unwrap().told,
        ["sent", "withdraw_refused", "withdrawn"]
    );
}

#[test]
fn a_paced_delete_does_not_hide_delivery() {
    let (mut w, plug) = message("stop-paced-delivery");
    let thread = plug.0.lock().unwrap().thread.clone();
    w.store.set_enabled(false, w.clock.now()).unwrap();
    queue_db(&w)
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE DELETE ON queued_items BEGIN SELECT RAISE(IGNORE); END",
        )
        .unwrap();
    w.tick(1.);
    assert_eq!(plug.0.lock().unwrap().told, ["sent", "withdraw_refused"]);
    let now = w.clock.now();
    w.codex(|home| home.fail_with(&thread, now, "serverOverloaded"));
    let marker = car_machine::domain::ids::short_marker(MESSAGE);
    rusqlite::Connection::open(w.sim.home().root.join("thread_history_1.sqlite"))
        .unwrap()
        .execute(
            "UPDATE thread_items SET item_json=json_set(item_json,'$.content[0].text',?1)
            WHERE turn_id=(SELECT turn_id FROM thread_turns ORDER BY rollout_ordinal DESC LIMIT 1)
            AND item_type='userMessage'",
            [format!("Go on with the list\n\n{marker}")],
        )
        .unwrap();
    w.tick(1.);
    assert_eq!(
        plug.0.lock().unwrap().told,
        ["sent", "withdraw_refused", "delivered"]
    );
}
