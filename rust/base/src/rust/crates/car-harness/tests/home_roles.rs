//! Only scratch homes and the simulated backend. Each Side starts with the same
//! turn ids and its own valid local rollouts, as after restoring a copy.
#[path = "home_roles/single.rs"]
mod single;
#[path = "home_roles/unavailable.rs"]
mod unavailable;
#[path = "repeat/world.rs"]
mod world;
mod meter {
    pub fn passed(_: &str) {}
}

use car_engine::Engine;
use car_machine::json::Value;
use car_policy::plug::Guarded;
use car_watcher::join::engine::Words;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use world::{BASE, Side, World};

fn scratch(name: &str) -> World {
    World::new(name, &|_, _, _| Arc::new(Guarded::null()))
}

fn reader(w: &World, side: &Side, default: &str, extra: &str) -> Engine {
    let mut engine = side.engine(
        &w.store,
        Arc::new(Guarded::null()),
        Box::new(|_, _, _| {}),
        Box::new(|_, _| Ok(())),
    );
    engine.default_home_key = default.into();
    engine.home_key = extra.into();
    engine.once_words = Some(Box::new(Words::of(
        w.store
            .state_dir
            .join("once-words.json")
            .to_str()
            .unwrap()
            .into(),
        Arc::new(car_control::host::SystemHost::new("")),
    )));
    engine
}

fn fail(side: &Side) -> &str {
    let thread = &side.own[0];
    side.sim.home().fail_usage(thread, BASE, BASE + 60.);
    side.clock.turn(1.);
    thread
}

fn draft(w: &World, id: &str, words: &str) {
    let path = w.store.state_dir.join("once-words.json");
    let host = car_control::host::SystemHost::new("");
    let held = car_control::oncewords::OnceWords::of(path.to_str().unwrap(), &host);
    assert!(
        held.put(id, &Value::from(words), Some(BASE), || Ok::<_, ()>(()))
            .unwrap()
    );
}

fn sent(side: &Side) -> u64 {
    side.sim.sends.load(Ordering::SeqCst)
}

fn message(side: &Side) -> String {
    rusqlite::Connection::open(side.codex().join("queue_1.sqlite"))
        .unwrap()
        .query_row("SELECT payload_json FROM queued_items", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn a_busy_spending_ticket_does_not_discard_the_draft() {
    let w = scratch("ticket");
    let a = Side::at(&w.store.state_dir.join("a"), BASE);
    let folder = "a".repeat(64);
    let thread = fail(&a);
    let mut engine = reader(&w, &a, &folder, "");
    engine.tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Keep these instructions");
    a.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    let ticket = w.store.state_dir.join(format!("once-words-{id}.spent"));
    std::fs::create_dir(&ticket).unwrap();
    a.clock.turn(130.);
    engine.tick().unwrap();
    assert_eq!(sent(&a), 0);
    let released = w.store.get(&id).unwrap().unwrap();
    assert_eq!(released["attempt_count"], 0.into());
    assert_eq!(released["last_claim_at"], Value::Null);
    std::fs::remove_dir(ticket).unwrap();
    a.clock.turn(900.);
    engine.tick().unwrap();
    assert_eq!(sent(&a), 1);
    assert!(message(&a).contains("Keep these instructions"));
}

#[test]
fn a_date_alone_cannot_authorize_a_copied_defaults_draft() {
    let w = scratch("roles-old-draft");
    let [a, b] = ["a", "b"].map(|name| Side::at(&w.store.state_dir.join(name), BASE));
    let thread = fail(&a);
    assert_eq!(thread, fail(&b));
    reader(&w, &a, "", "").tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Legacy private draft");
    w.store.note_default_home(&"a".repeat(64)).unwrap();
    w.store.note_default_home(&"b".repeat(64)).unwrap();
    b.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    b.clock.turn(130.);
    for _ in 0..2 {
        reader(&w, &b, &"b".repeat(64), "").tick().unwrap();
        assert_eq!(sent(&b), 0);
        b.clock.turn(120.);
    }
    assert!(
        std::fs::read_to_string(w.store.state_dir.join("once-words.json"))
            .unwrap()
            .contains("Legacy private draft")
    );
}

#[test]
fn a_copy_as_default_cannot_spend_the_originals_words() {
    let w = scratch("roles-copy");
    let [a, b] = ["a", "b"].map(|name| Side::at(&w.store.state_dir.join(name), BASE));
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    let thread = fail(&a);
    assert_eq!(thread, fail(&b));
    w.store.note_default_home(&first).unwrap();
    reader(&w, &a, &first, "").tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Only for A");
    w.store.note_default_home(&second).unwrap();
    b.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    b.clock.turn(130.);
    reader(&w, &b, &second, "").tick().unwrap();
    assert!(sent(&b) == 0 || !message(&b).contains("Only for A"));
    // The watcher's startup sweep must not cancel A as a removed extra.
    assert!(w.store.home_keys().unwrap().is_empty());
    assert_eq!(
        w.store.get(&id).unwrap().unwrap()["state"],
        Value::from("waiting_reset")
    );
    a.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    a.clock.turn(130.);
    reader(&w, &a, &first, "").tick().unwrap();
    assert_eq!(sent(&a), 1);
    assert!(message(&a).contains("Only for A"));
}

#[test]
fn a_default_note_cannot_assign_a_legacy_cancel_to_a_different_home() {
    for rollback in [false, true] {
        let w = scratch(&format!("roles-old-{rollback}"));
        let b = Side::at(&w.store.state_dir.join("b"), BASE);
        let (first, second) = ("a".repeat(64), "b".repeat(64));
        if rollback {
            w.store.note_default_home(&first).unwrap();
        }
        let thread = fail(&b);
        reader(&w, &b, "", "").tick().unwrap(); // old writer
        w.store
            .cancel_interruption(&w.record(thread), BASE + 2., "gui")
            .unwrap();
        w.store.note_default_home(&first).unwrap();
        b.clock.turn(130.);
        for _ in 0..2 {
            reader(&w, &b, "", &second).tick().unwrap();
            b.clock.turn(60.);
        }
        assert_eq!(sent(&b), 0);
        assert_eq!(w.store.all_records().unwrap().len(), 1);
    }
}

#[test]
fn the_first_wait_and_the_draft_move_together_in_both_directions() {
    for promote in [true, false] {
        let w = scratch(&format!("roles-wait-{promote}"));
        let a = Side::at(&w.store.state_dir.join("a"), BASE);
        let folder = "a".repeat(64);
        w.store.note_default_home(&folder).unwrap();
        let engine = |extra| reader(&w, &a, &folder, if extra { &folder } else { "" });
        let thread = fail(&a);
        engine(promote).tick().unwrap();
        let id = w.record(thread);
        let when = Value::Float(BASE + 3600.);
        assert!(
            w.store
                .postpone(&id, thread, &when, BASE + 2., "gui")
                .unwrap()
                .0
        );
        let before = w.store.get(&id).unwrap().unwrap();
        draft(&w, &id, "Keep this appointment");
        a.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
        for wait in [2., 150., 400.] {
            a.clock.turn(wait);
            engine(!promote).tick().unwrap();
            assert_eq!(sent(&a), 0);
        }
        let waiting = w.store.pending().unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!(w.store.home_keys().unwrap().len(), usize::from(!promote));
        for name in ["detected_at", "next_retry_at", "reset_at", "not_before"] {
            assert_eq!(waiting[0][name], before[name], "{name}");
        }
        a.clock.turn(3100.);
        engine(!promote).tick().unwrap();
        assert_eq!(sent(&a), 1);
        assert!(message(&a).contains("Keep this appointment"));
        engine(promote).tick().unwrap();
        assert_eq!(sent(&a), 1);
    }
}

#[test]
fn a_personal_hold_outlives_a_change_of_tier_and_role() {
    for promote in [true, false] {
        let w = scratch(&format!("roles-hold-{promote}"));
        let a = Side::at(&w.store.state_dir.join("a"), BASE);
        let folder = "a".repeat(64);
        w.store.note_default_home(&folder).unwrap();
        let engine = |extra| reader(&w, &a, &folder, if extra { &folder } else { "" });
        let thread = fail(&a);
        engine(promote).tick().unwrap();
        for tier in ["ask_first", "automatic"] {
            w.store
                .set_thread_tier(thread, &Value::from(tier), BASE + 2., "gui")
                .unwrap();
        }
        a.clock.turn(130.);
        engine(!promote).tick().unwrap();
        a.clock.turn(130.);
        engine(!promote).tick().unwrap();
        assert_eq!(sent(&a), 0);
        let waiting = w.store.pending().unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0]["hold"], Value::from("ask"));
        assert!(
            w.store
                .release_hold(&w.record(thread), thread, a.clock.now(), "gui")
                .unwrap()
                .0
        );
        a.clock.turn(61.);
        engine(!promote).tick().unwrap();
        assert_eq!(sent(&a), 1);
    }
}

#[test]
fn two_copies_keep_distinct_drafts_when_the_default_changes() {
    let w = scratch("roles-switch");
    let [a, b] = ["a", "b"].map(|name| Side::at(&w.store.state_dir.join(name), BASE));
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    let thread = fail(&a);
    assert_eq!(thread, fail(&b));
    reader(&w, &a, &first, "").tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Only for A");
    b.clock.turn(1.);
    reader(&w, &b, "", &second).tick().unwrap();
    let other = w.record(thread);
    assert_ne!(id, other);
    draft(&w, &other, "Only for B");
    for side in [&a, &b] {
        side.clock.turn(130.);
        side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    }
    std::fs::write(w.store.state_dir.join("default-home.txt"), "unknown\n").unwrap();
    reader(&w, &b, &second, "").tick().unwrap();
    assert_eq!(sent(&b), 1);
    assert!(message(&b).contains("Only for B"));
    assert!(!message(&b).contains("Only for A"));
    // No second send while the other copy is in flight. Its own draft survives.
    assert_eq!(
        w.store.get(&id).unwrap().unwrap()["home_key"],
        Value::from(first)
    );
    let host = car_control::host::SystemHost::new("");
    let path = w.store.state_dir.join("once-words.json");
    let words = car_control::oncewords::OnceWords::of(path.to_str().unwrap(), &host);
    assert_eq!(
        words.words(&id).unwrap().unwrap().as_str(),
        Some("Only for A")
    );
    assert!(words.words(&other).unwrap().is_none());
    w.store.set_enabled(false, BASE + 150.).unwrap();
    b.clock.turn(30.);
    reader(&w, &b, "", &second).tick().unwrap();
    assert_eq!(
        w.store.get(&other).unwrap().unwrap()["state"],
        Value::from("withdrawn_unconfirmed")
    );
}

#[test]
fn a_schema_five_reader_can_still_open_the_file_and_the_older_conversion_works() {
    let w = scratch("roles-file");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let thread = fail(&side);
    reader(&w, &side, &"a".repeat(64), "").tick().unwrap();
    let id = w.record(thread);
    w.store.bind_home(&"b".repeat(64), "").unwrap();
    assert_eq!(w.store.schema_version().unwrap(), 6);
    let reopened =
        car_store::Store::open(&w.store.state_dir, Arc::new(car_control::host::Probe)).unwrap();
    assert_eq!(reopened.readable_from().unwrap(), 5);
    let row = reopened.get(&id).unwrap().unwrap();
    let bare = car_machine::domain::ids::interruption_id(
        &row["thread_id"],
        &row["turn_id"],
        &row["completed_at"],
        &row["ordinal"],
        &Value::from(""),
    )
    .unwrap();
    assert_eq!(bare, id);
    drop(reopened);
    car_store::downgrade::downgrade_state(&w.store.state_dir, 4, &car_control::host::Probe)
        .unwrap();
    assert_eq!(w.store.schema_version().unwrap(), 4);
}

#[test]
fn a_stale_default_reader_cannot_claim_the_other_folders_record() {
    let w = scratch("roles-stale");
    let [a, b] = ["a", "b"].map(|name| Side::at(&w.store.state_dir.join(name), BASE));
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    let thread = fail(&a);
    assert_eq!(thread, fail(&b));
    reader(&w, &a, &first, "").tick().unwrap();
    let row = w.store.get(&w.record(thread)).unwrap().unwrap();
    draft(&w, &w.record(thread), "Only for A");
    b.clock.turn(130.);
    reader(&w, &b, &second, "").attempt(&row).unwrap();
    assert_eq!(sent(&b), 0);
    assert_eq!(w.state(thread).0, "waiting_reset");
}

#[test]
fn an_explicit_legacy_record_note_proves_the_original_folder() {
    let w = scratch("roles-legacy-note");
    let [a, b] = ["a", "b"].map(|name| Side::at(&w.store.state_dir.join(name), BASE));
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    let thread = fail(&a);
    assert_eq!(thread, fail(&b));
    reader(&w, &a, "", "").tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Before the upgrade");
    std::fs::write(
        w.store.state_dir.join("default-home.txt"),
        format!("0 {second}\nrecord:{id} {first}\n"),
    )
    .unwrap();
    b.clock.turn(130.);
    reader(&w, &b, &second, "").tick().unwrap();
    assert_eq!(sent(&b), 0);
    a.clock.turn(130.);
    a.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    reader(&w, &a, "", &first).tick().unwrap();
    assert_eq!(sent(&a), 1);
    assert!(message(&a).contains("Before the upgrade"));
    assert_eq!(w.store.all_records().unwrap().len(), 1);
}

#[test]
fn a_cancel_on_either_legacy_identity_stops_the_other() {
    for cancel_bare in [true, false] {
        let w = scratch(&format!("roles-twins-{cancel_bare}"));
        let a = Side::at(&w.store.state_dir.join("a"), BASE);
        let folder = "a".repeat(64);
        let thread = fail(&a);
        // An older watcher already knew this turn under both roles.
        reader(&w, &a, "", &folder).tick().unwrap();
        let qualified = w.record(thread);
        a.clock.turn(1.);
        reader(&w, &a, "", "").tick().unwrap();
        let bare = w.record(thread);
        assert_ne!(bare, qualified);
        let stop = if cancel_bare { &bare } else { &qualified };
        w.store.cancel_interruption(stop, BASE + 3., "gui").unwrap();
        // The default note was written by a different watcher. Even
        // before promotion the older bare id may belong to this extra.
        let elsewhere = "b".repeat(64);
        w.store.note_default_home(&elsewhere).unwrap();
        w.store.bind_home("", &elsewhere).unwrap();
        a.clock.turn(150.);
        reader(&w, &a, "", &folder).tick().unwrap();
        assert_eq!(sent(&a), 0);
        for _ in 0..2 {
            a.clock.turn(150.);
            reader(&w, &a, &folder, "").tick().unwrap();
        }
        assert_eq!(sent(&a), 0);
        assert_eq!(
            w.store.get(stop).unwrap().unwrap()["state"],
            Value::from("cancelled")
        );
        // Earlier readers do not consult the folder extension.
        let twin = if cancel_bare { &qualified } else { &bare };
        assert_eq!(
            w.store.get(twin).unwrap().unwrap()["state"],
            Value::from("cancelled")
        );
    }
}

#[test]
fn a_stop_during_submission_protects_the_other_id_before_promotion() {
    for (bare_first, older) in [(false, false), (true, false), (false, true)] {
        let w = scratch(&format!("stop-in-flight-{bare_first}-{older}"));
        let a = Side::at(&w.store.state_dir.join("a"), BASE);
        let folder = "a".repeat(64);
        let thread = fail(&a);
        reader(&w, &a, "", &folder).tick().unwrap();
        let qualified = w.record(thread);
        a.clock.turn(1.);
        reader(&w, &a, "", "").tick().unwrap();
        let bare = w.record(thread);
        assert_ne!(bare, qualified);
        let (stop, twin) = if bare_first {
            (&bare, &qualified)
        } else {
            (&qualified, &bare)
        };
        let db = rusqlite::Connection::open(&w.store.path).unwrap();
        db.execute("UPDATE interruptions SET state='submitting',submitted_at=?1,last_claim_at=?1,attempt_count=1 WHERE interruption_id=?2",rusqlite::params![BASE+3.,stop]).unwrap();
        if older {
            db.execute(
                "UPDATE interruptions SET cancel_requested=1 WHERE interruption_id=?",
                [stop],
            )
            .unwrap();
            w.store.bind_home(&folder, "").unwrap();
        } else {
            w.store.cancel_interruption(stop, BASE + 4., "gui").unwrap();
        }
        assert_eq!(
            w.store.get(stop).unwrap().unwrap()["state"],
            "submitting".into()
        );
        let reopened =
            car_store::Store::open(&w.store.state_dir, Arc::new(car_control::host::Probe)).unwrap();
        assert_eq!(
            reopened.get(twin).unwrap().unwrap()["state"],
            "cancelled".into()
        );
    }
}

#[test]
fn a_stop_from_an_older_writer_survives_an_already_promoted_pair() {
    let w = scratch("roles-promoted");
    let a = Side::at(&w.store.state_dir.join("a"), BASE);
    let folder = "a".repeat(64);
    let thread = fail(&a);
    reader(&w, &a, "", &folder).tick().unwrap();
    let qualified = w.record(thread);
    a.clock.turn(1.);
    reader(&w, &a, "", "").tick().unwrap();
    let bare = w.record(thread);
    w.store.bind_home("", &folder).unwrap();
    // A previous reader cancels only the qualified id after promotion.
    let db = rusqlite::Connection::open(&w.store.path).unwrap();
    db.execute("UPDATE interruptions SET state='cancelled',last_error='user_cancelled',cancel_requested=1 WHERE interruption_id=?",[&qualified]).unwrap();
    w.store.bind_home("", &folder).unwrap();
    assert_eq!(
        w.store.get(&bare).unwrap().unwrap()["state"],
        Value::from("cancelled")
    );
}

#[test]
fn the_change_lines_and_their_exceptions_fit_in_two_hundred_lines() {
    let w = scratch("roles-bound");
    let file = w.store.state_dir.join("default-home.txt");
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    let mut old = format!("0 {first}\n");
    for n in 0..199 {
        old.push_str(&format!("record:{n:064x} {second}\n"));
    }
    std::fs::write(&file, old).unwrap();
    w.store.note_default_home(&second).unwrap();
    let written = std::fs::read_to_string(file).unwrap();
    assert_eq!(written.lines().count(), 200);
    assert!(written.ends_with(&format!("record:{:064x} {second}\n", 198)));
}

#[test]
fn a_turn_id_in_another_folder_is_not_this_failures_parent() {
    for state in ["cancelled", "turn_started"] {
        let w = scratch(&format!("roles-parent-{state}"));
        let [a, b] = ["a", "b"].map(|name| Side::at(&w.store.state_dir.join(name), BASE));
        let thread = fail(&a);
        assert_eq!(thread, fail(&b));
        let folder = "a".repeat(64);
        reader(&w, &a, &folder, "").tick().unwrap();
        let parent = w.record(thread);
        // A recovery in A and an ordinary user turn in the copy share
        // the two ids. Only A has a record of having started that turn.
        b.sim.home().fail_usage(thread, BASE + 10., BASE + 3600.);
        let turn: String = rusqlite::Connection::open(b.codex().join("thread_history_1.sqlite"))
            .unwrap()
            .query_row(
                "SELECT turn_id FROM thread_turns ORDER BY rollout_ordinal DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        car_store::session::connect(&w.store.path)
            .unwrap()
            .execute(
                "UPDATE interruptions SET state=?,recovery_turn_id=?,cancel_requested=1,
             last_claim_at=?,submitted_at=?,turn_started_at=? WHERE interruption_id=?",
                rusqlite::params![state, turn, BASE + 2., BASE + 2., BASE + 5., parent],
            )
            .unwrap();
        b.clock.turn(20.);
        reader(&w, &b, "", &"b".repeat(64)).tick().unwrap();
        let rows = w.store.all_records().unwrap();
        assert_eq!(rows.len(), 2, "{state}");
        let child = rows
            .iter()
            .find(|r| r["turn_id"] == Value::from(turn.as_str()))
            .unwrap();
        assert_eq!(child["parent_interruption_id"], Value::Null, "{state}");
        assert_eq!(child["state"], Value::from("waiting_reset"));
    }
}

#[test]
fn a_role_mismatch_closed_by_an_old_reader_keeps_the_first_deadline() {
    let w = scratch("roles-down-up");
    let a = Side::at(&w.store.state_dir.join("a"), BASE);
    let folder = "a".repeat(64);
    let thread = fail(&a);
    reader(&w, &a, "", &folder).tick().unwrap();
    let id = w.record(thread);
    let deadline = Value::Float(BASE + 3600.);
    assert!(
        w.store
            .postpone(&id, thread, &deadline, BASE + 2., "gui")
            .unwrap()
            .0
    );
    reader(&w, &a, &folder, "").tick().unwrap();
    // A reader that only knows the bare id checks this promoted wait.
    car_store::session::connect(&w.store.path).unwrap().execute(
        "UPDATE interruptions SET state='superseded', last_error='latest_turn_changed', outcome_at=?
         WHERE interruption_id=?", rusqlite::params![BASE+3.,id]).unwrap();
    a.clock.turn(150.);
    reader(&w, &a, &folder, "").tick().unwrap();
    assert_eq!(sent(&a), 0);
    assert_eq!(w.store.pending().unwrap().len(), 1);
    a.clock.turn(3600.);
    reader(&w, &a, &folder, "").tick().unwrap();
    assert_eq!(sent(&a), 1);
}
