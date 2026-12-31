//! A watcher that cannot compare the queued words must never own an edit.
#[path = "repeat/world.rs"]
mod world;
mod meter {
    pub fn passed(_: &str) {}
}

use car_policy::plug::Guarded;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use world::{BASE, World};

fn scratch(name: &str) -> World {
    World::new(&format!("car-hunt-{name}"), &|_, _, _| {
        Arc::new(Guarded::null())
    })
}

fn limit(w: &mut World, reset: f64) -> String {
    let thread = w.new_conversation();
    let now = w.clock.now();
    w.codex(|home| home.fail_usage(&thread, now, reset));
    w.tick(1.0);
    assert_eq!(w.state(&thread).0, "waiting_reset");
    thread
}

/// Queued words, as a person changes them in Codex's own queue: the item, its client id and our marker stay.
fn edit_queued(w: &World, from: &str, to: &str) {
    let changed = queue_db(w)
        .execute(
            "UPDATE queued_items SET payload_json=replace(payload_json, ?1, ?2) WHERE instr(payload_json, ?1)>0",
            [from, to],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

fn queue_db(w: &World) -> rusqlite::Connection {
    rusqlite::Connection::open(w.sim.home().root.join("queue_1.sqlite")).unwrap()
}

fn queued(w: &World) -> i64 {
    queue_db(w)
        .query_row("SELECT count(*) FROM queued_items", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn an_unreadable_queue_cannot_be_handed_to_an_older_reader() {
    let mut w = scratch("handover-unavailable");
    let thread = limit(&mut w, BASE + 60.0);
    w.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    w.tick(130.0);
    let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
    let lock = queue_db(&w);
    lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert_ne!(
        car_scheduler::watch::handover(&mut w.engine, &row),
        Ok(true)
    );
    lock.execute_batch("ROLLBACK").unwrap();
    assert_eq!(queued(&w), 1);
}

#[test]
fn before_a_marker_only_reader_can_pause_the_queue() {
    for (edited, left, state) in [
        (true, 1, "handed_over"),
        (false, 0, "withdrawn_unconfirmed"),
    ] {
        let mut w = scratch(&format!("handover-{left}"));
        let thread = limit(&mut w, BASE + 60.0);
        w.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
        w.tick(130.0);
        if edited {
            edit_queued(
                &w,
                "[codex-auto-resume:",
                "Only the first. [codex-auto-resume:",
            );
        }
        let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
        assert!(car_scheduler::watch::handover(&mut w.engine, &row).unwrap());
        assert_eq!(w.state(&thread).0, state);
        assert_eq!(queued(&w), left);
        assert!(car_machine::pyval::truthy(
            &w.store.settings().unwrap()["enabled"]
        ));
    }
}

/// A .28 reader lists files and ignores the receipt database entirely.
#[test]
fn a_receipt_left_by_a_power_cut_cannot_advance_the_reset_twice() {
    for newer in [false, true] {
        let mut w = scratch(&format!("handover-retry-{newer}"));
        let reset = BASE + 7200.;
        let thread = limit(&mut w, reset);
        let key = w.record(&thread);
        let asked = BASE + 1.;
        assert!(w.store.ask_usage_check(&key, asked, "retry").unwrap());
        let file = w
            .store
            .state_dir
            .join(car_store::schedule::USAGE_CHECKS)
            .join(&key);
        let standing = std::fs::read(&file).unwrap();
        w.sim.usage_out.store(2, Ordering::SeqCst);
        w.tick(1.);
        assert!(!file.exists());
        std::fs::write(&file, standing).unwrap();
        if newer {
            assert!(w.store.ask_usage_check(&key, asked, "retry").unwrap());
        }
        let latest = std::fs::read(&file).unwrap();
        w.store.finish_usage_requests().unwrap();
        let legacy = w.store.usage_checks_asked(asked + 40.).unwrap();
        assert_eq!(legacy.contains_key(key.as_str()), newer);
        if newer {
            assert_eq!(std::fs::read(&file).unwrap(), latest);
        }
        assert_eq!(
            w.store.get(&key).unwrap().unwrap()["reset_at"],
            car_machine::json::Value::Float(reset)
        );
    }
}

#[test]
fn handover_never_reopens_settlement_for_a_returned_item() {
    let mut w = scratch("returned");
    let thread = limit(&mut w, BASE + 60.);
    w.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    w.tick(130.);
    let db = queue_db(&w);
    db.execute_batch("CREATE TEMP TABLE saved AS SELECT * FROM queued_items")
        .unwrap();
    w.store.set_enabled(false, w.clock.now()).unwrap();
    w.tick(2.);
    assert_eq!(queued(&w), 0);
    assert_eq!(w.state(&thread).0, "withdrawn_unconfirmed");
    w.store.set_enabled(true, w.clock.now()).unwrap();
    let sends = w.sim.sends.load(Ordering::SeqCst);
    for _ in 0..2 {
        db.execute_batch("INSERT INTO queued_items SELECT * FROM saved")
            .unwrap();
        let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
        assert!(car_scheduler::watch::handover(&mut w.engine, &row).unwrap());
        assert_eq!(queued(&w), 0);
        assert_eq!(w.state(&thread).0, "submission_unknown");
        w.tick(400.);
        assert_eq!(w.state(&thread).0, "submission_unknown");
    }
    w.tick(900.);
    assert_eq!(queued(&w), 0);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), sends);
}
