//! Queue and history are separate scratch databases, as in Codex.
use super::*;

fn queued(name: &str) -> (World, Side, Homes, String, rusqlite::Connection) {
    let w = World::new(name, &|_, _, _| Arc::new(Guarded::null()));
    let extra = Side::at(&w.store.state_dir.join("extra"), BASE);
    let thread = limit(&extra, 1, BASE + 60.);
    let mut homes = Homes::new();
    homes
        .runs
        .push(run(&extra, &w.store, &folder_key(&extra.codex())));
    extra.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    homes.runs[0].engine.tick().unwrap();
    extra.clock.turn(130.);
    homes.runs[0].engine.tick().unwrap();
    let db = rusqlite::Connection::open(extra.codex().join("queue_1.sqlite")).unwrap();
    assert_eq!(count(&db), 1);
    (w, extra, homes, thread, db)
}

fn count(db: &rusqlite::Connection) -> i64 {
    db.query_row("SELECT count(*) FROM queued_items", [], |row| row.get(0))
        .unwrap()
}

fn receipt_lost(w: &World) {
    car_store::session::connect(&w.store.path).unwrap().execute_batch(
        "UPDATE interruptions SET state='submission_unknown',queue_id=NULL,recovery_client_id=NULL,
        last_error='no_receipt_do_not_resend', next_retry_at=0"
    ).unwrap();
}

fn stop(w: &World, extra: &Side, thread: &str, how: &str) {
    let now = extra.clock.now();
    match how {
        "pause" => w.store.set_enabled(false, now).unwrap(),
        "observe" => {
            w.store.set_observe_only(true).unwrap();
        }
        "disable" => {
            w.store
                .set_thread_enabled(thread, false, "gui", Some(now))
                .unwrap();
        }
        "cancel" => {
            w.store
                .cancel_interruption(&field(&w.store, thread, "interruption_id"), now, "gui")
                .unwrap();
        }
        _ => unreachable!(),
    }
}

#[test]
fn late_item_is_taken_back_between_polls() {
    for how in ["pause", "cancel", "disable", "observe"] {
        let (w, extra, mut homes, thread, db) = queued("late-item");
        receipt_lost(&w);
        db.execute_batch(
            "CREATE TABLE late AS SELECT * FROM queued_items; DELETE FROM queued_items",
        )
        .unwrap();
        let engine = &mut homes.runs[0].engine;
        engine.watch().unwrap();
        stop(&w, &extra, &thread, how);
        let key = field(&w.store, &thread, "interruption_id");
        let due = || w.store.get(&key).unwrap().unwrap()["next_retry_at"].clone();
        let scheduled = due();
        extra.clock.turn(1.);
        engine.watch().unwrap();
        assert_eq!(
            due(),
            scheduled,
            "an empty stop check must not postpone history"
        );
        assert!(engine.watch_needed().unwrap(), "{how}");
        // Each second for a quarter of an hour, then with every poll.
        extra.clock.turn(900.);
        engine.watch().unwrap();
        assert!(!engine.watch_needed().unwrap(), "{how}");
        db.execute_batch("INSERT INTO queued_items SELECT * FROM late")
            .unwrap();
        extra.clock.turn(1.);
        engine.watch().unwrap();
        assert_eq!(count(&db), 0, "{how}");
    }
}

#[test]
fn stops_withdraw_even_when_history_is_unreadable() {
    for (how, table) in [
        ("pause", "thread_turns"),
        ("cancel", "thread_items"),
        ("disable", "thread_turns"),
        ("observe", "thread_items"),
    ] {
        let (w, extra, mut homes, thread, db) = queued("unreadable-history");
        let history =
            rusqlite::Connection::open(extra.codex().join("thread_history_1.sqlite")).unwrap();
        history
            .execute_batch(&format!("ALTER TABLE {table} RENAME TO unavailable"))
            .unwrap();
        stop(&w, &extra, &thread, how);
        for _ in 0..2 {
            extra.clock.turn(1.);
            homes.runs[0].engine.watch().unwrap();
            assert_eq!(count(&db), 0, "{how}");
            assert_eq!(field(&w.store, &thread, "state"), "withdrawn_unconfirmed");
        }
        history
            .execute_batch(&format!("ALTER TABLE unavailable RENAME TO {table}"))
            .unwrap();
        extra.clock.turn(600.);
        homes.runs[0].engine.watch().unwrap();
        assert_ne!(field(&w.store, &thread, "state"), "waiting_reset");
    }
}

#[test]
fn failed_first_delete_keeps_the_home_until_another_try() {
    let (w, extra, mut homes, thread, db) = queued("failed-first");
    receipt_lost(&w);
    db.execute_batch(
        "CREATE TRIGGER busy BEFORE DELETE ON queued_items BEGIN SELECT RAISE(IGNORE); END",
    )
    .unwrap();
    stop(&w, &extra, &thread, "pause");
    homes.runs[0].engine.watch().unwrap();
    let id: String = db
        .query_row("SELECT id FROM queued_items", [], |r| r.get(0))
        .unwrap();
    assert_eq!(field(&w.store, &thread, "queue_id"), id);
    homes.sync(&mut App, &w.store).unwrap();
    assert!(homes.runs[0].retiring);
    db.execute_batch("DROP TRIGGER busy").unwrap();
    extra.clock.turn(120.);
    homes.runs[0].engine.watch().unwrap();
    assert_eq!(count(&db), 0);
    extra.clock.turn(600.);
    homes.runs[0].engine.watch().unwrap();
    homes.sync(&mut App, &w.store).unwrap();
    assert!(homes.runs.is_empty());
}

#[test]
fn a_second_attempt_correlates_with_its_own_client() {
    let (w, extra, mut homes, thread, db) = queued("fresh-client");
    let engine = &mut homes.runs[0].engine;
    engine.watch().unwrap();
    let client = || field(&w.store, &thread, "recovery_client_id");
    let first = client();
    assert!(!first.is_empty());
    stop(&w, &extra, &thread, "pause");
    engine.watch().unwrap();
    assert_eq!(count(&db), 0);
    extra.clock.turn(600.);
    engine.watch().unwrap();
    assert_eq!(client(), first);
    w.store.set_enabled(true, extra.clock.now()).unwrap();
    extra.sim.outcome.store(world::ACCEPTED, Ordering::SeqCst);
    extra.clock.turn(600.);
    engine.tick().unwrap();
    assert_eq!(extra.sim.sends.load(Ordering::SeqCst), 2);
    extra.clock.turn(1.);
    engine.tick().unwrap();
    assert_ne!(client(), first);
    assert!(!client().is_empty());
    assert!(!field(&w.store, &thread, "recovery_turn_id").is_empty());
}

#[test]
fn missing_projection_between_ticks_survives_restart() {
    let (w, extra, mut homes, thread, _db) = queued("between-projections");
    stop(&w, &extra, &thread, "pause");
    let engine = &mut homes.runs[0].engine;
    engine.watch().unwrap();
    assert_eq!(field(&w.store, &thread, "withdraw_reason"), "paused");
    let history =
        rusqlite::Connection::open(extra.codex().join("thread_history_1.sqlite")).unwrap();
    history
        .execute_batch("ALTER TABLE thread_history_projection_state RENAME TO unavailable")
        .unwrap();
    extra.clock.turn(1.);
    engine.watch().unwrap();
    history
        .execute_batch("ALTER TABLE unavailable RENAME TO thread_history_projection_state")
        .unwrap();
    drop(homes);
    let mut fresh = run(&extra, &w.store, &folder_key(&extra.codex()));
    extra.clock.turn(600.);
    fresh.engine.tick().unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "submission_unknown");
    w.store.set_enabled(true, extra.clock.now()).unwrap();
    extra.clock.turn(600.);
    fresh.engine.tick().unwrap();
    assert_eq!(extra.sim.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn adding_the_home_after_refresh_before_sync_keeps_its_wait() {
    let m = twin_common::made("restore-between");
    let w = World::at(&m.folder, BASE, &|_, _, _| Arc::new(Guarded::null()));
    let extra = Side::at(&m.folder.join("B"), BASE);
    let mut homes = Homes::new();
    let thread = watched(&mut homes, &w, &extra, &extra.codex());
    let path = m.control.settings_path();
    std::fs::write(&path, "{").unwrap();
    m.control.restore_defaults().unwrap();
    let mut stale = With(vec![]);
    let mut restored = With(vec![extra.codex()]);
    m.control.update_settings(&restored.values()).unwrap();
    assert!(
        !path
            .with_file_name(car_policy::settings::homes::LOST)
            .exists()
    );
    homes.sync(&mut stale, &w.store).unwrap();
    homes.sync(&mut restored, &w.store).unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "waiting_reset");
    m.control.update_settings(&stale.values()).unwrap();
    homes.sync(&mut stale, &w.store).unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "cancelled");
}

#[test]
fn a_clock_correction_at_a_change_of_default_cannot_revive_a_cancel() {
    let mut w = World::new("cancel-clock", &|_, _, _| Arc::new(Guarded::null()));
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    w.engine.default_home_key = a.clone();
    w.store.note_default_home(&a).unwrap();
    let thread = w.new_conversation();
    w.codex(|home| home.fail_usage(&thread, BASE, BASE + 60.));
    w.tick(1.);
    w.store
        .cancel_interruption(&w.record(&thread), w.clock.now(), "gui")
        .unwrap();
    w.clock.turn(-600.);
    w.store.note_default_home(&b).unwrap();
    w.engine.default_home_key = b;
    w.engine.home_key = a;
    w.tick(1200.);
    w.tick(600.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    assert_eq!(w.store.all_records().unwrap().len(), 1);
    assert_eq!(w.state(&thread).0, "cancelled");
}

#[test]
fn cancelling_the_last_lost_recovery_allows_the_next_save_to_clear_the_note() {
    let m = twin_common::made("discard-missing");
    let w = World::at(&m.folder, BASE, &|_, _, _| Arc::new(Guarded::null()));
    let extra = Side::at(&m.folder.join("extra"), BASE);
    let thread = limit(&extra, 1, BASE + 3600.);
    run(&extra, &w.store, &folder_key(&extra.codex()))
        .engine
        .tick()
        .unwrap();
    let path = m.control.settings_path();
    std::fs::write(&path, "{").unwrap();
    m.control.restore_defaults().unwrap();
    let marker = path.with_file_name(car_policy::settings::homes::LOST);
    let changes = Value::Object(
        [("codex_homes".into(), Value::Array(vec![]))]
            .into_iter()
            .collect(),
    );
    m.control.update_settings(&changes).unwrap();
    assert!(marker.exists());
    stop(&w, &extra, &thread, "cancel");
    m.control.update_settings(&changes).unwrap();
    assert!(!marker.exists());
}

/// The note names a record only where its lines of changes would give it to another folder, and a note that cannot be
/// written keeps no recovery out.
#[test]
fn the_note_of_the_default_home_does_not_grow_with_the_history() {
    let mut w = World::new("note-size", &|_, _, _| Arc::new(Guarded::null()));
    let (a, b) = ("a".repeat(64), "b".repeat(64));
    let file = w.store.state_dir.join("default-home.txt");
    let lines = || std::fs::read_to_string(&file).unwrap().lines().count();
    let fail = |w: &mut World| {
        let (thread, now) = (w.new_conversation(), w.clock.now());
        w.codex(|home| home.fail_usage(&thread, now, now + 6000.));
        w.tick(1.);
        assert_eq!(w.state(&thread).0, "waiting_reset");
    };
    w.engine.default_home_key = a.clone();
    w.store.note_default_home(&a).unwrap();
    for _ in 0..3 {
        fail(&mut w);
    }
    assert_eq!(lines(), 1);
    w.clock.turn(-600.);
    w.store.note_default_home(&b).unwrap();
    w.engine.default_home_key = b;
    fail(&mut w);
    assert_eq!(
        lines(),
        3,
        "two changes, and the record made before the second by the clock"
    );
    std::fs::write(&file, "of a later version\n").unwrap();
    fail(&mut w);
    assert_eq!(w.store.all_records().unwrap().len(), 5);
}

#[path = "retirement.rs"]
mod retirement;
