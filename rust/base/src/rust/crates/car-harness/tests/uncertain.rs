//! One scratch history, queue and state store. No real backend.
#[path = "uncertain/night.rs"]
mod night;
#[path = "uncertain/refunds.rs"]
mod refunds;
#[path = "repeat/world.rs"]
mod world;

mod meter {
    use std::cell::RefCell;
    thread_local!(static SEND: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) });
    pub fn on_send(act: impl FnOnce() + 'static) {
        SEND.set(Some(Box::new(act)));
    }
    pub fn passed(point: &str) {
        if point == "backend.send"
            && let Some(act) = SEND.take()
        {
            act();
        }
    }
}

use car_machine::json::Value;
use car_policy::plug::Guarded;
use rusqlite::Connection;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use world::{BASE, World};

fn scratch(name: &str) -> World {
    World::new(&format!("car-v0629-leng2-{name}"), &|_, _, _| {
        Arc::new(Guarded::null())
    })
}

fn due(w: &mut World, outcome: u8) -> (String, String) {
    let thread = w.new_conversation();
    w.codex(|home| home.fail_usage(&thread, BASE, BASE + 60.0));
    w.tick(1.0);
    w.sim.outcome.store(outcome, Ordering::SeqCst);
    (thread.clone(), w.record(&thread))
}

fn history(w: &World) -> Connection {
    Connection::open(w.sim.home().root.join("thread_history_1.sqlite")).unwrap()
}

// Codex took the continuation even though the receipt did not get back.
fn child(w: &World, thread: &str, key: &str) {
    let parent = w.store.get(key).unwrap().unwrap();
    let marker = car_engine::py::text_of(&parent, "marker").unwrap();
    w.codex(|home| home.fail_with(thread, w.clock.now(), "serverOverloaded"));
    assert_eq!(
        history(w)
            .execute(
                "UPDATE thread_items SET item_json=json_set(item_json,'$.content[0].text',?1)
         WHERE turn_id=(SELECT turn_id FROM thread_turns ORDER BY rollout_ordinal DESC LIMIT 1)
         AND item_type='userMessage'",
                [format!("Continue\n\n{marker}")]
            )
            .unwrap(),
        1
    );
}

#[test]
fn a_cancel_follows_a_failed_child_across_both_changes_of_role() {
    for (promote, cancel_first) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut w = scratch("roles");
        let folder = "a".repeat(64);
        w.store.note_default_home(&folder).unwrap();
        w.engine.default_home_key = folder.clone();
        if promote {
            w.engine.home_key = folder.clone();
        }
        let (thread, key) = due(&mut w, world::UNKNOWN);
        w.tick(130.0);
        assert_eq!(w.state(&thread).0, "submission_unknown");
        if cancel_first {
            w.store
                .cancel_interruption(&key, w.clock.now(), "gui")
                .unwrap();
        }
        child(&w, &thread, &key);
        w.clock.turn(-20.0);
        restart(&mut w);
        if promote {
            w.engine.default_home_key = folder;
        } else {
            w.store.note_default_home(&"b".repeat(64)).unwrap();
            w.engine.home_key = folder;
        }
        if !cancel_first {
            w.store
                .cancel_interruption(&key, w.clock.now(), "gui")
                .unwrap();
        }
        // Once the watch stops following the receipt, only the marker identifies the parent.
        w.tick(90_000.0);
        w.tick(1_000.0);
        let rows = w.store.all_records().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1]["parent_interruption_id"], Value::from(key));
        assert_eq!(rows[1]["state"], Value::from("cancelled"));
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn a_late_or_ambiguous_receipt_still_respects_a_handover() {
    for ambiguous in [false, true] {
        let mut w = scratch("handover");
        let (thread, key) = due(&mut w, world::UNKNOWN);
        w.tick(130.0);
        child(&w, &thread, &key);
        if ambiguous {
            let change = car_engine::py::row(vec![("last_error", "ambiguous_receipt".into())]);
            w.store.update(&key, &change, &Default::default()).unwrap();
        } else {
            w.clock.turn(90_000.0);
        }
        history(&w).execute_batch(
            "INSERT INTO thread_items (thread_id,turn_id,item_id,rollout_ordinal,item_json,item_type)
             SELECT thread_id,turn_id,'other',10,'{}','userMessage' FROM thread_turns
             ORDER BY rollout_ordinal DESC LIMIT 1"
        ).unwrap();
        w.engine.collect().unwrap();
        w.clock.turn(-1.0);
        restart(&mut w);
        w.engine.collect().unwrap();
        let rows = w.store.all_records().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1]["last_error"], Value::from("parent_handed_over"));
        assert_eq!(rows[1]["state"], Value::from("superseded"));
        assert_eq!(rows[0]["state"], Value::from("submission_unknown"));
    }
}

fn behind(w: &World, lag: bool) {
    history(w).execute("UPDATE thread_history_projection_state SET next_rollout_byte_offset=next_rollout_byte_offset+?1", [if lag {-1} else {1}]).unwrap();
}

#[test]
fn the_failed_child_can_appear_before_its_marker() {
    let mut w = scratch("marker");
    let (thread, key) = due(&mut w, world::UNKNOWN);
    w.tick(130.0);
    w.store
        .cancel_interruption(&key, w.clock.now(), "gui")
        .unwrap();
    child(&w, &thread, &key);
    behind(&w, true);
    history(&w)
        .execute_batch("UPDATE thread_items SET item_type='missing' WHERE rollout_ordinal=4")
        .unwrap();
    w.engine.collect().unwrap();
    w.clock.turn(-5.0);
    restart(&mut w);
    w.engine.collect().unwrap();
    assert_eq!(w.store.all_records().unwrap().len(), 1);
    history(&w)
        .execute_batch("UPDATE thread_items SET item_type='userMessage' WHERE item_type='missing'")
        .unwrap();
    behind(&w, false);
    w.tick(90_000.0);
    w.tick(1000.0);
    assert_eq!(w.state(&thread).0, "cancelled");
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn missing_history_does_not_supersede_a_queued_turn() {
    for pause in [false, true] {
        let mut w = scratch("queued");
        let (thread, _) = due(&mut w, world::QUEUED);
        w.tick(130.0);
        assert_eq!(w.state(&thread).0, "queued");
        behind(&w, true);
        history(&w)
            .execute_batch("UPDATE thread_turns SET thread_id='away-'||thread_id")
            .unwrap();
        w.watch(2.0);
        assert_eq!(w.state(&thread).0, "queued");
        w.clock.turn(-3.0);
        restart(&mut w);
        if pause {
            w.store.set_enabled(false, w.clock.now()).unwrap();
        }
        w.watch(1.0);
        history(&w)
            .execute_batch("UPDATE thread_turns SET thread_id=substr(thread_id,6)")
            .unwrap();
        behind(&w, false);
        w.watch(5.0);
        assert_eq!(
            w.state(&thread).0,
            if pause {
                "withdrawn_unconfirmed"
            } else {
                "queued"
            }
        );
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn a_sleep_or_clock_change_before_launch_gives_back_the_claim() {
    for seconds in [3600.0, -10.0, 0.0] {
        let mut w = scratch("sleep");
        let (thread, key) = due(&mut w, world::QUEUED);
        let clock = w.clock.clone();
        let elapsed = std::rc::Rc::new(std::cell::Cell::new(0.0));
        let mono = elapsed.clone();
        w.engine.monotonic = Box::new(move || mono.get());
        w.engine.log_sink = Box::new(move |_, event, _| {
            if event == "queue_submission_started" {
                clock.turn(seconds);
                if seconds == 0.0 {
                    elapsed.set(3600.0);
                }
            }
        });
        w.tick(130.0);
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
        let row = w.store.get(&key).unwrap().unwrap();
        assert_eq!(row["submitted_at"], Value::Null);
        assert_eq!(row["recovery_attempts"], Value::from(0));
        restart(&mut w);
        w.tick(1000.0);
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
        assert_eq!(w.state(&thread).0, "queued");
    }
}

#[test]
fn cancellation_during_a_failed_launch_finishes_in_one_step() {
    for first in [true, false] {
        let mut w = scratch("spawn");
        let (thread, key) = due(&mut w, world::NOT_STARTED);
        let store = w.store.clone();
        let id = key.clone();
        let clock = w.clock.clone();
        let cancel = move || {
            store.cancel_interruption(&id, clock.now(), "gui").unwrap();
        };
        if first {
            meter::on_send(cancel);
            w.tick(130.0);
        } else {
            w.tick(130.0);
            assert_eq!(w.state(&thread).0, "waiting_retry");
            cancel();
        }
        let row = w.store.get(&key).unwrap().unwrap();
        assert_eq!(row["state"], Value::from("cancelled"));
        assert_eq!(row["last_error"], Value::from("user_cancelled"));
        assert_eq!(row["submitted_at"], Value::Null);
        assert_ne!(row["outcome_at"], Value::Null);
        restart(&mut w);
        w.clock.turn(-10.0);
        w.tick(1.0);
        w.tick(1000.0);
        assert_eq!(w.state(&thread).0, "cancelled");
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn an_unserved_request_cannot_take_a_later_click_at_the_same_time() {
    for shift in [0.0, -1.0] {
        let mut w = scratch("request");
        let (_, key) = due(&mut w, world::QUEUED);
        let store = w.store.clone();
        let at = w.clock.now();
        store.set_enabled(false, at).unwrap();
        assert!(store.ask_usage_check(&key, at, "retry").unwrap());
        let id = key.clone();
        let replaced = std::rc::Rc::new(std::cell::Cell::new(false));
        let once = replaced.clone();
        w.engine.log_sink = Box::new(move |_, _, _| {
            if !once.replace(true) {
                assert!(store.ask_usage_check(&id, at + shift, "retry").unwrap());
            }
        });
        w.tick(1.0);
        assert!(replaced.get());
        assert_eq!(w.store.usage_check_asked(&key), Some(at + shift));
        restart(&mut w);
        w.store.set_enabled(true, w.clock.now()).unwrap();
        w.tick(1.0);
        assert_eq!(w.store.usage_check_asked(&key), None);
    }
}

#[test]
fn cancellation_before_a_prelaunch_release_does_not_leave_a_wait() {
    let mut w = scratch("release");
    let (thread, key) = due(&mut w, world::QUEUED);
    let store = w.store.clone();
    let id = key.clone();
    let clock = w.clock.clone();
    w.engine.presend_problem_replaced = Some(Box::new(move |_, _| {
        store.cancel_interruption(&id, clock.now(), "gui").unwrap();
        Ok(Some((
            "waiting_retry".into(),
            "released_before_send".into(),
            60.0,
        )))
    }));
    w.tick(130.0);
    assert_eq!(w.state(&thread).0, "cancelled");
    assert_eq!(
        w.store.get(&key).unwrap().unwrap()["last_error"],
        Value::from("user_cancelled")
    );
    restart(&mut w);
    w.clock.turn(-5.0);
    w.tick(1.0);
    w.tick(1000.0);
    assert_eq!(w.state(&thread).0, "cancelled");
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
}

fn restart(w: &mut World) {
    let side = world::Side {
        base: w.sim.home().root.parent().unwrap().to_owned(),
        sim: w.sim.clone(),
        clock: w.clock.clone(),
        own: Vec::new(),
    };
    w.engine = side.engine(
        &w.store,
        Arc::new(Guarded::null()),
        Box::new(|_, _, _| {}),
        Box::new(|_, _| Ok(())),
    );
}

#[test]
fn a_failed_restore_survives_a_watcher_restart() {
    use car_control::oncewords::{FILE_NAME, OnceWords};
    use car_watcher::join::engine::Words;
    for action in ["retry", "clear", "replace", "unknown"] {
        let mut w = scratch("words");
        let host = Arc::new(car_control::host::SystemHost::new(""));
        let path = w.sim.home().root.parent().unwrap().join(FILE_NAME);
        let file = path.to_str().unwrap();
        let held = OnceWords::of(file, &*host);
        let adapter = || Box::new(Words::of(file.to_owned(), host.clone()));
        w.engine.default_home_key = "a".repeat(64);
        w.engine.once_words = Some(adapter());
        let outcome = if action == "unknown" {
            world::UNKNOWN
        } else {
            world::NOT_STARTED
        };
        let (_, key) = due(&mut w, outcome);
        let put = |text: &str| {
            held.put(&key, &Value::from(text), Some(BASE), || Ok::<_, ()>(()))
                .unwrap()
        };
        assert!(put("original draft"));
        let blocked = path.clone();
        meter::on_send(move || std::fs::create_dir(blocked).unwrap());
        w.tick(130.0);
        restart(&mut w);
        std::fs::remove_dir(&path).unwrap();
        if action == "clear" {
            assert!(held.remove(&key).unwrap());
        }
        if action == "replace" {
            assert!(put("replacement draft"));
        }
        w.engine.default_home_key = "a".repeat(64);
        w.engine.once_words = Some(adapter());
        w.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
        w.clock.turn(-15.0);
        w.tick(1.0);
        assert_eq!(
            held.words(&key).unwrap().is_some(),
            matches!(action, "retry" | "replace")
        );
        w.tick(2000.0);
        w.tick(1.0);
        let queue = Connection::open(w.sim.home().root.join("queue_1.sqlite")).unwrap();
        let payload: String = queue
            .query_row(
                "SELECT coalesce(group_concat(payload_json),'') FROM queued_items",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            payload.matches("original draft").count(),
            usize::from(action == "retry"),
            "{action}"
        );
        assert_eq!(
            payload.matches("replacement draft").count(),
            usize::from(action == "replace")
        );
        assert_eq!(
            w.sim.sends.load(Ordering::SeqCst),
            if action == "unknown" { 1 } else { 2 }
        );
        assert_eq!(held.words(&key).unwrap(), None);
    }
}

#[test]
fn a_click_replaced_after_the_cleanup_snapshot_keeps_its_own_answer() {
    let mut w = scratch("snapshot");
    let (_, key) = due(&mut w, world::QUEUED);
    let store = &w.store;
    let at = w.clock.now();
    for why in [Some("held"), None] {
        assert!(store.ask_usage_check(&key, at, "retry").unwrap());
        let old = store.usage_snapshot().unwrap();
        assert!(store.ask_usage_check(&key, at, "retry").unwrap());
        let latest = store.usage_snapshot().unwrap();
        assert_ne!(old, latest);
        store.usage_left(&key, &old[key.as_str()], at, why).unwrap();
        assert_eq!(store.usage_snapshot().unwrap(), latest);
        store
            .usage_left(&key, &latest[key.as_str()], at, why)
            .unwrap();
        assert_eq!(store.usage_check_asked(&key), None);
    }
}

#[test]
fn cancel_after_the_last_claim_read_wins_inside_the_failure_write() {
    for state in ["waiting_retry", "failed"] {
        let mut w = scratch("last-cancel");
        let (thread, key) = due(&mut w, world::NOT_STARTED);
        let store = w.store.clone();
        let id = key.clone();
        let clock = w.clock.clone();
        meter::on_send(move || {
            // The writer has already decided what to record, using an uncancelled claim.
            let change =
                car_engine::py::row(vec![("state", state.into()), ("submitted_at", Value::Null)]);
            store.cancel_interruption(&id, clock.now(), "gui").unwrap();
            store.update(&id, &change, &Default::default()).unwrap();
        });
        w.tick(130.0);
        let row = w.store.get(&key).unwrap().unwrap();
        assert_eq!(row["state"], Value::from("cancelled"));
        assert_eq!(row["last_error"], Value::from("user_cancelled"));
        assert_eq!(row["submitted_at"], Value::Null);
        assert_eq!(w.state(&thread).0, "cancelled");
    }
}
