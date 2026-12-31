#[path = "home_policy/stops.rs"]
mod stops;
#[path = "repeat/world.rs"]
mod world;
mod meter {
    use std::cell::RefCell;

    type Act = Option<(&'static str, Box<dyn FnOnce()>)>;
    thread_local!(static ACT: RefCell<Act> = const { RefCell::new(None) });

    /// Does `act` once, the next time the engine is at `point`.
    pub fn during(point: &'static str, act: impl FnOnce() + 'static) {
        ACT.set(Some((point, Box::new(act))));
    }
    pub fn passed(point: &str) {
        if let Some((_, act)) = ACT.with(|each| each.borrow_mut().take_if(|each| each.0 == point)) {
            act();
        }
    }
}

use car_machine::json::Value;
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

#[test]
fn a_sleep_in_the_first_send_stops_the_next_due_look() {
    let mut w = scratch("between");
    limit(&mut w, BASE + 60.0);
    let later = limit(&mut w, BASE + 600.0);
    w.engine
        .policy_values
        .insert("ask_after_sleep_minutes".into(), Value::from("m30"));
    let flag = std::rc::Rc::new(std::cell::Cell::new(false));
    let woke = flag.clone();
    w.engine.wake_pending = Box::new(move || woke.get());
    let clock = w.clock.clone();
    meter::during("backend.send", move || {
        clock.turn(3600.0);
        flag.set(true);
    });
    let since = w.clock.now();
    w.tick(130.0);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
    w.engine.after_sleep(since, 3600.0, w.clock.now()).unwrap();
    let row = w.store.get(&w.record(&later)).unwrap().unwrap();
    assert_eq!(row.get("hold"), Some(&Value::from("after_sleep")));
}

#[test]
fn a_wake_after_the_claim_stops_the_launch() {
    let mut w = scratch("launch");
    limit(&mut w, BASE + 60.0);
    let flag = std::rc::Rc::new(std::cell::Cell::new(false));
    let woke = flag.clone();
    w.engine.wake_pending = Box::new(move || woke.get());
    w.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            flag.set(true);
        }
    });
    w.tick(130.0);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
}

#[test]
fn setting_the_clock_back_cannot_keep_an_old_available_reading_alive() {
    let mut w = scratch("usage-age");
    let thread = limit(&mut w, BASE + 7200.0);
    let key = w.record(&thread);
    let elapsed = std::rc::Rc::new(std::cell::Cell::new(0.0));
    let clock = elapsed.clone();
    w.engine.monotonic = Box::new(move || clock.get());
    w.engine.usage().unwrap();
    w.sim.usage_out.store(2, Ordering::SeqCst);
    elapsed.set(3600.0);
    w.clock.turn(5.0);
    assert!(
        w.store
            .ask_usage_check(&key, w.clock.now(), "retry")
            .unwrap()
    );
    w.tick(1.0);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    assert_eq!(
        w.store.get(&key).unwrap().unwrap().get("reset_at"),
        Some(&Value::Float(BASE + 7200.0))
    );
}

#[test]
fn first_live_reset_survives_an_unknown_window_at_the_deadline() {
    let mut w = scratch("mixed-reset");
    let thread = limit(&mut w, BASE + 60.0);
    let key = w.record(&thread);
    let mut changes = car_machine::json::Map::new();
    changes.insert("reset_at".into(), Value::Null);
    w.store.update(&key, &changes, &Default::default()).unwrap();
    w.sim.usage_out.store(2, Ordering::SeqCst);
    w.tick(130.0);
    // This fixture's week is six poll intervals.
    for _ in 0..5 {
        w.tick(900.0);
    }
    let now = w.clock.now() + 900.0;
    let tomorrow = now + 86400.0;
    let window = |at| {
        Value::Object(
            [
                ("used_percent".into(), Value::from(100)),
                ("reset_at".into(), at),
            ]
            .into_iter()
            .collect(),
        )
    };
    let reading = Value::Object(
        [
            ("available".into(), Value::Bool(false)),
            ("reset_at".into(), Value::Null),
            (
                "windows".into(),
                Value::Array(vec![window(Value::Null), window(Value::Float(tomorrow))]),
            ),
        ]
        .into_iter()
        .collect(),
    );
    w.engine.set_usage_cache(Some((now, reading)));
    w.tick(900.0);
    assert_eq!(w.state(&thread).0, "waiting_for_usage");
    assert_eq!(
        w.store.get(&key).unwrap().unwrap().get("reset_at"),
        Some(&Value::Float(tomorrow))
    );
}

#[test]
fn unpostpone_after_a_due_tick_keeps_the_original_schedule() {
    let mut w = scratch("postponed");
    let thread = limit(&mut w, BASE + 60.0);
    let key = w.record(&thread);
    assert!(
        w.store
            .postpone(
                &key,
                &thread,
                &Value::Float(BASE + 86400.0),
                w.clock.now(),
                "gui"
            )
            .unwrap()
            .0
    );
    w.tick(130.0);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    // Still due at every poll, and written at the first alone.
    let first = w
        .store
        .get(&key)
        .unwrap()
        .unwrap()
        .get("gate_eval_at")
        .cloned();
    assert!(matches!(first, Some(Value::Float(_))), "{first:?}");
    w.tick(30.0);
    let second = w
        .store
        .get(&key)
        .unwrap()
        .unwrap()
        .get("gate_eval_at")
        .cloned();
    assert_eq!(first, second);
    assert!(
        w.store
            .unpostpone(&key, &thread, w.clock.now(), "gui")
            .unwrap()
            .0
    );
    w.tick(1.0);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn passing_the_old_answer_time_does_not_consume_a_new_request() {
    let mut w = scratch("clock-back");
    let thread = limit(&mut w, BASE + 7200.0);
    let key = w.record(&thread);
    w.sim.usage_out.store(2, Ordering::SeqCst);
    w.clock.turn(90.0);
    assert!(
        w.store
            .ask_usage_check(&key, w.clock.now(), "retry")
            .unwrap()
    );
    w.tick(1.0);
    w.clock.turn(-60.0);
    assert!(
        w.store
            .ask_usage_check(&key, w.clock.now(), "rescan")
            .unwrap()
    );
    w.sim.usage_out.store(0, Ordering::SeqCst);
    // Pass the previous answer by 35 seconds, outside the 30-second
    // reading cache but within the second request's 120-second lifetime.
    w.tick(95.0);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn two_clicks_in_one_clock_tick_are_distinct() {
    let mut w = scratch("equal");
    let thread = limit(&mut w, BASE + 7200.0);
    let key = w.record(&thread);
    let at = w.clock.now();
    let store = w.store.clone();
    w.sim.usage_out.store(2, Ordering::SeqCst);
    assert!(store.ask_usage_check(&key, at, "retry").unwrap());
    let id = key.clone();
    meter::during("backend.usage", move || {
        assert!(store.ask_usage_check(&id, at, "rescan").unwrap());
    });
    w.tick(1.0);
    assert_eq!(w.store.usage_check_asked(&key), Some(at));
    w.tick(1.0);
    assert_eq!(w.store.usage_check_asked(&key), None);
}

#[test]
fn changing_a_homes_role_does_not_register_a_cancelled_failure_again() {
    for extra in [true, false] {
        let mut w = scratch(if extra { "promote" } else { "demote" });
        let path_key = "a".repeat(64);
        // As the watcher makes the default home's engine: which folder it is is noted beside the state.
        w.engine.default_home_key = path_key.clone();
        w.store.note_default_home(&path_key).unwrap();
        if extra {
            w.engine.home_key = path_key.clone();
        }
        let thread = limit(&mut w, BASE + 600.0);
        let key = w.record(&thread);
        w.store
            .cancel_interruption(&key, BASE + 2.0, "gui")
            .unwrap();
        w.engine.home_key = if extra { String::new() } else { path_key };
        w.tick(700.0);
        assert_eq!(w.store.all_records().unwrap().len(), 1);
        assert_eq!(w.state(&thread).0, "cancelled");
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn changing_a_homes_role_keeps_an_unknown_send() {
    let mut w = scratch("unknown");
    w.engine.home_key = "b".repeat(64);
    let thread = limit(&mut w, BASE + 60.0);
    w.sim.outcome.store(world::UNKNOWN, Ordering::SeqCst);
    w.tick(130.0);
    let before = w.state(&thread);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
    w.engine.default_home_key = std::mem::take(&mut w.engine.home_key);
    w.tick(1000.0);
    assert_eq!(w.store.all_records().unwrap().len(), 1);
    assert_eq!(w.state(&thread), before);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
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

#[path = "handover/messages.rs"]
mod messages;
#[derive(Clone, Default)]
struct OneMessage(Arc<std::sync::Mutex<Message>>);

#[derive(Default)]
struct Message {
    forgot_words: bool,
    reason: Option<Value>,
    thread: String,
    sent: Option<(Value, f64)>,
    withdraw: bool,
    marker_free: bool,
    told: Vec<String>,
}

const MESSAGE: &str = "00000000000000000000000000000000000000000000000000000000000000c7";

/// A message of the plug's that waits in Codex's queue, sent by the engine itself.
fn message(name: &str) -> (World, OneMessage) {
    let plug = OneMessage::default();
    let own = plug.clone();
    let mut w = World::new(&format!("car-engfix-{name}"), &move |_, _, _| {
        Arc::new(Guarded::new(Box::new(own.clone())))
    });
    w.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    plug.0.lock().unwrap().thread = w.conversation();
    w.tick(1.0);
    assert_eq!(plug.0.lock().unwrap().told, ["sent"]);
    assert_eq!(queued(&w), 1);
    w.tick(5.0);
    assert_eq!(queued(&w), 1);
    (w, plug)
}

fn restarted(w: &mut World, plug: &OneMessage) {
    let side = world::Side {
        base: w.sim.home().root.parent().unwrap().to_path_buf(),
        clock: w.clock.clone(),
        sim: w.sim.clone(),
        own: Vec::new(),
    };
    w.engine = side.engine(
        &w.store,
        Arc::new(Guarded::new(Box::new(plug.clone()))),
        Box::new(|_, _, _| {}),
        Box::new(|_, _| Ok(())),
    );
}

#[test]
fn a_message_of_the_plugs_is_taken_back_when_the_person_says_stop() {
    for restart in [false, true] {
        for stop in ["cancel", "pause", "conversation"] {
            let (mut w, plug) = message(&format!("stop-{stop}-{restart}"));
            if restart {
                restarted(&mut w, &plug);
            }
            let thread = plug.0.lock().unwrap().thread.clone();
            match stop {
                "cancel" => plug.0.lock().unwrap().withdraw = true,
                "pause" => w.store.set_enabled(false, w.clock.now()).unwrap(),
                _ => w
                    .store
                    .set_thread_enabled(&thread, false, "gui", Some(w.clock.now()))
                    .unwrap(),
            }
            w.tick(5.0);
            assert_eq!(queued(&w), 0, "{stop}, restarted: {restart}");
            assert_eq!(plug.0.lock().unwrap().told, ["sent", "withdrawn"]);
        }
    }
}

/// The digest beside the record is there for one thing: words a person wrote over ours are theirs.
#[test]
fn a_message_of_the_plugs_a_person_edited_in_the_queue_is_not_deleted() {
    let (mut w, plug) = message("edited");
    edit_queued(&w, "Go on with the list", "Only the first of the list");
    plug.0.lock().unwrap().withdraw = true;
    w.tick(5.0);
    assert_eq!(queued(&w), 1);
    assert_eq!(plug.0.lock().unwrap().told, ["sent", "handed_over"]);
}

#[test]
fn a_message_with_a_picture_is_taken_back() {
    let (mut w, plug) = message("picture");
    let picture = r#"}, {"type": "localImage", "path": "a.png"}], "client_id""#;
    edit_queued(&w, r#"}], "client_id""#, picture);
    plug.0.lock().unwrap().withdraw = true;
    w.tick(5.0);
    assert_eq!(queued(&w), 0);
}

/// A continuation as v0.6.28 queued it: its claim has no digest of its words.
fn queued_by_v0628(name: &str) -> (World, String) {
    let mut w = scratch(name);
    let thread = limit(&mut w, BASE + 60.0);
    w.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    w.tick(130.0);
    let key = w.record(&thread);
    let row = w.store.get(&key).unwrap().unwrap();
    let Some(Value::Str(gates)) = row.get("gate_eval") else {
        panic!("no gates");
    };
    let gates = gates.as_str().unwrap();
    let (before, _) = gates.split_once(",\"words_hash\"").expect("a digest");
    let mut changes = car_machine::json::Map::new();
    changes.insert("gate_eval".into(), format!("{before}}}").into());
    w.store.update(&key, &changes, &Default::default()).unwrap();
    assert_eq!(queued(&w), 1);
    (w, thread)
}

#[test]
fn a_continuation_an_older_version_queued_is_watched_and_withdrawn_as_it_was() {
    let (mut w, thread) = queued_by_v0628("older");
    w.tick(5.0);
    assert_eq!(w.state(&thread).0, "queued");
    w.store
        .cancel_interruption(&w.record(&thread), w.clock.now(), "gui")
        .unwrap();
    w.tick(5.0);
    assert_eq!(queued(&w), 0);
    w.tick(200.0);
    assert_eq!(w.state(&thread).0, "cancelled");
}

#[test]
fn a_continuation_a_person_edited_in_the_queue_is_theirs_and_one_with_a_picture_is_still_ours() {
    for (from, to, state, left) in [
        (
            "[codex-auto-resume:",
            "Only the first. [codex-auto-resume:",
            "handed_over",
            1,
        ),
        (
            r#"}], "client_id""#,
            r#"}, {"type": "localImage", "path": "a.png"}], "client_id""#,
            "cancelled",
            0,
        ),
    ] {
        let mut w = scratch(&format!("edited-{left}"));
        let thread = limit(&mut w, BASE + 60.0);
        w.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
        w.tick(130.0);
        edit_queued(&w, from, to);
        w.store
            .cancel_interruption(&w.record(&thread), w.clock.now(), "gui")
            .unwrap();
        w.tick(5.0);
        w.tick(200.0);
        assert_eq!(queued(&w), left);
        assert_eq!(w.state(&thread).0, state);
    }
}

fn events(w: &World, code: &str) -> usize {
    let rows = w.store.events(None, None, 1000).unwrap();
    let of = |row: &&car_machine::json::Map| row.get("code") == Some(&Value::from(code));
    rows.iter().filter(of).count()
}

fn journal(w: &World) -> usize {
    w.store.events(None, None, 1000).unwrap().len()
}

/// v0.6.26 and v0.6.28 find the records of this version again, and this version theirs: the default home's ids have no
/// folder in them. What an older version closed as superseded was a recovery that waited.
#[test]
fn the_default_homes_records_are_one_across_versions() {
    let key = "a".repeat(64);
    for (made_by, read_by) in [(key.clone(), String::new()), (String::new(), key)] {
        let mut w = scratch(&format!("versions-{}", made_by.len()));
        w.engine.default_home_key = made_by;
        let thread = limit(&mut w, BASE + 60.0);
        w.engine.default_home_key = read_by;
        w.tick(1.0);
        let before = journal(&w);
        w.tick(1.0);
        w.tick(1.0);
        assert_eq!(journal(&w), before, "a tick that saw nothing new wrote");
        assert_eq!(events(&w, "identity_drift"), 0);
        w.tick(130.0);
        assert_eq!(
            w.sim.sends.load(Ordering::SeqCst),
            1,
            "{:?}",
            w.state(&thread)
        );
        assert_eq!(w.store.all_records().unwrap().len(), 1);
    }
}

/// A failure known under another identity is told of once, not at every tick of the look-back's week.
#[test]
fn a_failure_known_under_another_identity_is_journaled_once() {
    let mut w = scratch("drift");
    let thread = limit(&mut w, BASE + 7200.0);
    let history = w.sim.home().root.join("thread_history_1.sqlite");
    rusqlite::Connection::open(history)
        .unwrap()
        .execute(
            "UPDATE thread_turns SET rollout_ordinal=rollout_ordinal+1 WHERE thread_id=?1",
            [&thread],
        )
        .unwrap();
    for _ in 0..5 {
        w.tick(1.0);
    }
    assert_eq!(events(&w, "identity_drift"), 1);
}

/// What only waited in the part the folder had before is not lost with it: the folder's engine of now takes it up.
#[test]
fn a_waiting_recovery_goes_on_after_its_home_changed_its_part() {
    let key = "a".repeat(64);
    for extra in [true, false] {
        let mut w = scratch(if extra { "wait-promote" } else { "wait-demote" });
        w.store.note_default_home(&key).unwrap();
        w.engine.default_home_key = key.clone();
        if extra {
            w.engine.home_key = key.clone();
        }
        limit(&mut w, BASE + 60.0);
        if extra {
            w.store
                .cancel_home(&key, BASE + 1.0, car_watcher::homes::REMOVED)
                .unwrap();
        }
        w.engine.home_key = if extra { String::new() } else { key.clone() };
        w.tick(1.0);
        w.tick(130.0);
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1, "from extra: {extra}");
    }
}

/// Two folders with the same conversation in both (one copied from the other) are two homes, whatever their parts.
#[test]
fn another_folders_record_is_not_this_folders() {
    let mut w = scratch("copied");
    w.store.note_default_home(&"d".repeat(64)).unwrap();
    w.engine.default_home_key = "d".repeat(64);
    let thread = limit(&mut w, BASE + 600.0);
    w.store
        .cancel_interruption(&w.record(&thread), BASE + 2.0, "gui")
        .unwrap();
    w.engine.home_key = "e".repeat(64);
    w.tick(1.0);
    assert_eq!(w.store.all_records().unwrap().len(), 2);
}

fn codex_db(w: &World, name: &str, sql: &str) {
    let path = w.sim.home().root.join(name);
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(sql).unwrap();
}

fn complaints(w: &mut World) -> std::rc::Rc<std::cell::Cell<usize>> {
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = count.clone();
    w.engine.log_sink = Box::new(move |_, event, _| {
        if event == "eligibility_check_failed_no_submission" {
            seen.set(seen.get() + 1);
        }
    });
    count
}

/// A conversation that is archived or deleted, or whose failed turn the person took back, has nothing to go on with: its
/// recovery ends at its time, as it always did, and stands in nobody's way.
#[test]
fn a_recovery_whose_conversation_is_gone_ends() {
    for how in ["archived", "deleted", "taken-back"] {
        let mut w = scratch(how);
        let thread = limit(&mut w, BASE + 60.0);
        let failed = complaints(&mut w);
        match how {
            "archived" => w.codex(|home| home.archive(&thread)),
            "deleted" => {
                codex_db(&w, "state_5.sqlite", "DELETE FROM threads");
                codex_db(
                    &w,
                    "thread_history_1.sqlite",
                    "DELETE FROM thread_history_projection_state",
                );
                let sessions = w.sim.home().root.join("sessions");
                std::fs::remove_file(sessions.join(format!("rollout-{thread}.jsonl"))).unwrap();
            }
            _ => codex_db(&w, "thread_history_1.sqlite", "DELETE FROM thread_turns"),
        }
        w.tick(130.0);
        w.tick(1.0);
        assert_eq!(w.state(&thread).0, "superseded", "{how}");
        assert_eq!(failed.get(), 0, "{how}");
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    }
}

/// A history Codex is still building does not show the failure yet: the recovery waits for it, says why, is looked at
/// again at its next time and not before, and goes on once the history is whole.
#[test]
fn a_recovery_waits_while_its_history_is_rebuilt() {
    let mut w = scratch("rebuilt");
    let thread = limit(&mut w, BASE + 60.0);
    let failed = complaints(&mut w);
    codex_db(
        &w,
        "thread_history_1.sqlite",
        "UPDATE thread_turns SET thread_id='away-'||thread_id;
         UPDATE thread_history_projection_state SET next_rollout_byte_offset=next_rollout_byte_offset-1",
    );
    w.tick(130.0);
    let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
    assert_eq!(
        row.get("state"),
        Some(&Value::from("waiting_for_loaded_thread"))
    );
    assert_eq!(
        row.get("last_error"),
        Some(&Value::from("projection_stale"))
    );
    assert_eq!(
        row.get("next_retry_at"),
        Some(&Value::Float(w.clock.now() + 60.0))
    );
    let before = journal(&w);
    w.tick(10.0);
    w.tick(10.0);
    assert_eq!(journal(&w), before);
    codex_db(
        &w,
        "thread_history_1.sqlite",
        "UPDATE thread_turns SET thread_id=substr(thread_id, 6);
         UPDATE thread_history_projection_state SET next_rollout_byte_offset=next_rollout_byte_offset+1",
    );
    w.tick(61.0);
    assert_eq!(failed.get(), 0);
    assert_eq!(
        w.sim.sends.load(Ordering::SeqCst),
        1,
        "{:?}",
        w.state(&thread)
    );
}

/// The tick listed the record while it was postponed; the person took that back and pressed Retry now before its turn.
#[test]
fn a_retry_right_after_a_postponement_is_taken_back_is_served() {
    let mut w = scratch("taken-back-late");
    let other = limit(&mut w, BASE + 7000.0);
    let thread = limit(&mut w, BASE + 7200.0);
    let (first, key) = (w.record(&other), w.record(&thread));
    let later = Value::Float(BASE + 86400.0);
    let now = w.clock.now();
    assert!(
        w.store
            .postpone(&key, &thread, &later, now, "gui")
            .unwrap()
            .0
    );
    // Another recovery's reading is the moment in the tick at which the person does it.
    assert!(w.store.ask_usage_check(&first, now, "retry").unwrap());
    let (store, id, at) = (w.store.clone(), key.clone(), now + 1.0);
    meter::during("backend.usage", move || {
        assert!(store.unpostpone(&id, &thread, at, "gui").unwrap().0);
        assert!(store.ask_usage_check(&id, at, "retry").unwrap());
    });
    w.tick(1.0);
    w.tick(1.0);
    let shown = w.store.usage_checks_shown(BASE).unwrap();
    let Some(Value::Object(said)) = shown.get(key.as_str()) else {
        panic!("not answered: {shown:?}");
    };
    assert_eq!(
        said.get("read"),
        Some(&Value::from("available")),
        "{said:?}"
    );
}

fn next_look(w: &World, key: &str) -> f64 {
    match w.store.get(key).unwrap().unwrap().get("next_retry_at") {
        Some(Value::Float(at)) => *at,
        other => panic!("{other:?}"),
    }
}

/// A postponement that is over leaves its time in the record: the minutes for a person to object are waited all the same.
#[test]
fn an_objection_window_after_a_postponement_is_the_next_look() {
    let mut w = scratch("objection");
    let thread = limit(&mut w, BASE + 60.0);
    let key = w.record(&thread);
    let now = w.clock.now();
    let until = Value::Float(BASE + 600.0);
    assert!(
        w.store
            .postpone(&key, &thread, &until, now, "gui")
            .unwrap()
            .0
    );
    let tier = Value::from("objection_window");
    w.store.set_thread_tier(&thread, &tier, now, "gui").unwrap();
    w.engine
        .policy_values
        .insert("objection_minutes".into(), Value::from(10));
    w.tick(700.0);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    assert_eq!(next_look(&w, &key), w.clock.now() + 600.0);
    w.tick(601.0);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

/// Written once for each thing there is to say, never at a tick that says the same.
#[test]
fn a_postponed_record_says_when_its_consent_changed() {
    let mut w = scratch("postponed-consent");
    let thread = limit(&mut w, BASE + 60.0);
    let key = w.record(&thread);
    let until = Value::Float(BASE + 86400.0);
    let now = w.clock.now();
    assert!(
        w.store
            .postpone(&key, &thread, &until, now, "gui")
            .unwrap()
            .0
    );
    let gates = |w: &World| {
        let row = w.store.get(&key).unwrap().unwrap();
        (row["gate_eval"].clone(), row["gate_eval_at"].clone())
    };
    w.tick(130.0);
    let first = gates(&w);
    w.store.set_observe_only(true).unwrap();
    w.tick(30.0);
    let second = gates(&w);
    assert_ne!(first.0, second.0);
    w.tick(30.0);
    assert_eq!(gates(&w), second);
}

/// Words for this one time were taken off their file for a send that never started, while the state could not be read
/// and - in the second case - the file could not be written either. They are the person's: put back as soon as they can be.
#[test]
fn words_of_a_send_that_never_started_come_back_whatever_failed_beside_it() {
    for busy_file in [false, true] {
        let mut w = scratch(&format!("words-{busy_file}"));
        let file = w.store.state_dir.join("once-words.json");
        let reader = Arc::new(car_control::host::SystemHost::new(""));
        let named = file.to_str().unwrap();
        w.engine.default_home_key = "a".repeat(64);
        w.engine.once_words = Some(Box::new(car_watcher::join::engine::Words::of(
            named.into(),
            reader.clone(),
        )));
        let thread = limit(&mut w, BASE + 60.0);
        let key = w.record(&thread);
        let words = car_control::oncewords::OnceWords::of(named, &*reader);
        let text = Value::from("Only the first");
        let saved = words.put(&key, &text, Some(BASE), || Ok::<_, ()>(()));
        assert!(saved.unwrap());
        w.sim.outcome.store(world::NOT_STARTED, Ordering::SeqCst);
        let (state, blocked) = (w.store.path.clone(), file.clone());
        meter::during("backend.send", move || {
            let db = rusqlite::Connection::open(state).unwrap();
            db.execute_batch("ALTER TABLE interruptions RENAME TO away")
                .unwrap();
            if busy_file {
                std::fs::create_dir(blocked).unwrap();
            }
        });
        w.tick(130.0);
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
        let db = rusqlite::Connection::open(&w.store.path).unwrap();
        db.execute_batch("ALTER TABLE away RENAME TO interruptions")
            .unwrap();
        if busy_file {
            std::fs::remove_dir(&file).unwrap();
            w.engine.watch().unwrap();
            w.tick(1.0);
        }
        assert!(
            words.words(&key).unwrap().is_some(),
            "lost, file busy: {busy_file}"
        );
    }
}

/// A message whose queue id nobody told - the add's answer was unknown, or a restart lost it - is found by its marker or
/// by its client id when the person says stop, however they say it. Two items that are both ours are nobody's to pick.
#[test]
fn a_stop_takes_back_a_message_whose_queue_id_is_not_known() {
    for marker_free in [false, true] {
        for stop in ["cancel", "pause", "conversation", "twice"] {
            let (mut w, plug) = message(&format!("untold-{stop}-{marker_free}"));
            {
                let mut one = plug.0.lock().unwrap();
                one.marker_free = marker_free;
                let (_, at) = one.sent.clone().unwrap();
                one.sent = Some((Value::Null, at));
            }
            if marker_free {
                // As Codex holds one sent with no marker: ours by the client id alone.
                let client = car_machine::domain::ids::continuation_client_id(MESSAGE);
                let marker = car_machine::domain::ids::short_marker(MESSAGE);
                let sql = "UPDATE queued_items SET payload_json=
                           replace(json_set(payload_json, '$.UserInput.client_id', ?1), ?2, '')";
                let given = [client.as_str(), marker.as_str()];
                queue_db(&w).execute(sql, given).unwrap();
            }
            restarted(&mut w, &plug);
            let thread = plug.0.lock().unwrap().thread.clone();
            w.tick(5.0);
            assert_eq!(queued(&w), 1, "nobody said stop yet");
            match stop {
                "pause" => w.store.set_enabled(false, w.clock.now()).unwrap(),
                "conversation" => w
                    .store
                    .set_thread_enabled(&thread, false, "gui", Some(w.clock.now()))
                    .unwrap(),
                "twice" => {
                    let sql = "INSERT INTO queued_items SELECT '00000000-0000-4000-8000-0000000000ff', thread_id,
                               payload_json, queue_order+1, NULL, NULL FROM queued_items";
                    queue_db(&w).execute(sql, []).unwrap();
                    plug.0.lock().unwrap().withdraw = true;
                }
                _ => plug.0.lock().unwrap().withdraw = true,
            }
            w.tick(5.0);
            let left = if stop == "twice" { 2 } else { 0 };
            assert_eq!(queued(&w), left, "{stop}, marker-free: {marker_free}");
        }
    }
}

/// The ticket of a send whose watcher ended goes at a later watcher's first look, with no send of words after it.
#[test]
fn a_ticket_left_behind_goes_without_another_send() {
    let mut w = scratch("ticket");
    let file = w.store.state_dir.join("once-words.json");
    let ticket = |name: &str, hours: u64| {
        let path = file.with_file_name(format!("once-words-{}.spent", name.repeat(64)));
        let made = std::fs::File::create(&path).unwrap();
        let age = std::time::Duration::from_secs(hours * 3600);
        made.set_modified(std::time::SystemTime::now() - age)
            .unwrap();
        path
    };
    let (old, young) = (ticket("b", 30), ticket("c", 1));
    w.engine.once_words = Some(Box::new(car_watcher::join::engine::Words::of(
        file.to_str().unwrap().to_owned(),
        Arc::new(car_control::host::SystemHost::new("")),
    )));
    w.tick(1.0);
    assert_eq!((old.exists(), young.exists()), (false, true));
    // Once a day: this one waits for the next.
    let later = ticket("d", 30);
    w.tick(1.0);
    assert!(later.exists());
}
