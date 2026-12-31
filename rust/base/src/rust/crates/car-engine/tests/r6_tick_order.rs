//! The complete calls in one tick, excluding the clock read that constructs the engine.
mod r6_world;
use car_engine::Source;
use car_engine::caught::Caught;
use car_machine::json::{Map, Value};
use car_machine::pyval::Py;
use r6_world::{NOW, World, record};
use std::collections::BTreeSet;

fn tick(name: &str, expected: &str) {
    let world = World {
        paused: name == "paused",
        failed: name == "failed",
        recorded_only: name == "recorded",
        ..World::default()
    };
    if name != "empty" {
        let mut row = record();
        let delay = if name == "waiting" { 60.0 } else { 0.0 };
        row.insert("next_retry_at".into(), Value::Float(NOW + delay));
        world.current.replace(Some(row));
    }
    let mut engine = world.engine();
    engine.retiring = name == "retiring";
    world.calls.borrow_mut().clear();
    let policy = engine.policy_values.clone();
    engine.tick().unwrap();
    assert_eq!(engine.policy_values, policy);
    assert_eq!(world.calls.borrow().join(" "), expected);
}
#[test]
fn empty() {
    tick(
        "empty",
        "clock usage_checks_asked records.first clock records.watch records.observe prune settings \
        set_kinds records.due clock settings corroborates latest_failures passed_over \
        log.failed_turns_seen records.due clock usage_checks_asked get.other usage_check_taken",
    )
}
/// One engine clears the words file: the main folder's. A product whose main folder has a key of its own gives that key
/// as the default too; a folder added in Settings (no default told, as Codex's) leaves the file alone.
#[test]
fn the_main_folders_engine_clears_the_words_file_under_a_key_too() {
    for (home, default, clears) in [("", "", true), ("added", "", false), ("main", "main", true)] {
        let world = World {
            home_key: home.into(),
            ..World::default()
        };
        let mut engine = world.engine();
        engine.default_home_key = default.into();
        world.calls.borrow_mut().clear();
        engine.tick().unwrap();
        let cleared = world.calls.borrow().iter().any(|call| call == "prune");
        assert_eq!(cleared, clears, "{home:?} {default:?}");
    }
}
#[test]
fn waiting() {
    tick(
        "waiting",
        "clock usage_checks_asked records.first projection clock clock records.watch records.observe \
        prune settings set_kinds records.due taken taken clock settings corroborates latest_failures \
        passed_over log.failed_turns_seen records.due clock settings thread_enabled clock \
        usage_checks_asked get.other usage_check_taken",
    )
}
const SENDING: &str = "clock usage_checks_asked records.first projection clock clock records.watch records.observe \
        prune settings set_kinds records.due taken taken clock settings corroborates latest_failures \
        passed_over log.failed_turns_seen records.due clock settings thread_enabled engine_state \
        home_lock others_in_flight latest detect projection clock app_identity loaded session_holder \
        log.loaded foreign_queued recent_claims recent_claim_count clock usage clock thread_tier get \
        settings thread_enabled latest detect app_identity loaded clock words clock reserve_ledgered \
        get clock settings thread_enabled latest detect projection clock foreign_queued \
        marker_presence home_lock unchanged log.queue_submission_started send submission_guard clock \
        launch get clock clock clock update log.queued log.continuation_submitted notice.starting \
        clock usage_checks_asked get.other usage_check_taken";

#[test]
fn sending() {
    tick("sending", SENDING)
}
#[test]
fn paused() {
    tick(
        "paused",
        "clock usage_checks_asked records.first projection clock clock records.watch records.observe \
        prune settings log.recovery_off clock usage_checks_asked get.other usage_check_taken",
    )
}
#[test]
fn retiring() {
    tick(
        "retiring",
        "clock usage_checks_asked records.first projection clock clock records.watch records.observe \
        prune clock usage_checks_asked get.other usage_check_taken",
    )
}
#[test]
fn recorded_after_detection_failure() {
    // Codex is asked then: a record still to be sent is read by its own look alone.
    tick(
        "recorded",
        &SENDING
            .replace(
                "passed_over log.failed_turns_seen",
                "log.detection_unavailable_recorded_only",
            )
            .replacen(
                "records.first projection clock clock",
                "records.first clock",
                1,
            ),
    );
}
#[test]
fn failed() {
    tick(
        "failed",
        "clock usage_checks_asked records.first projection clock clock records.watch records.observe \
        prune settings set_kinds records.due taken taken clock settings corroborates latest_failures \
        log.detection_unavailable_no_submission clock usage_checks_asked get.other \
        usage_check_taken",
    )
}

#[test]
fn usage_cleanup_also_runs_on_error_and_before_resuming_a_panic() {
    for panic_in_listing in [false, true] {
        let world = World {
            panic_in_listing,
            settings_error: !panic_in_listing,
            ..World::default()
        };
        let mut engine = world.engine();
        let policy = engine.policy_values.clone();
        let result = car_machine::caught::catch(|| engine.tick());
        assert_eq!(engine.policy_values, policy);
        if panic_in_listing {
            assert!(result.is_err());
        } else {
            assert_eq!(result.unwrap(), Err("StoreError"));
        }
        assert!(
            world
                .calls
                .borrow()
                .join(" ")
                .ends_with("clock usage_checks_asked get.other usage_check_taken")
        );
    }
}

#[test]
fn adopted_policy_and_direct_edits_are_both_seen_at_the_next_tick() {
    let world = World::default();
    world.current.replace(Some(record()));
    let mut engine = world.engine();
    let policy = car_engine::py::row(vec![("observe_only", Value::Bool(true))]);
    engine.apply_policy(&Value::Object(policy), None);
    engine.tick().unwrap();
    assert!(!world.calls.take().iter().any(|s| s == "send"));
    engine
        .policy_values
        .insert("observe_only".into(), Value::Bool(false));
    engine.tick().unwrap();
    assert!(world.calls.take().iter().any(|s| s == "send"));
}

// The same sending world with a second source. Only the first look differs.
struct Batched(World);
struct Readings<'a>(&'a World, std::slice::Iter<'a, String>);
impl Iterator for Readings<'_> {
    type Item = Py<Map>;
    fn next(&mut self) -> Option<Self::Item> {
        let id = self.1.next()?;
        self.0.calls.borrow_mut().push(format!("item.{id}"));
        let mut answer = Map::new();
        answer.insert("fresh".into(), Value::Bool(true));
        Some(Ok(answer))
    }
}
impl Drop for Readings<'_> {
    fn drop(&mut self) {
        self.0.calls.borrow_mut().push("drop".into());
    }
}
macro_rules! forward {
    ($(fn $name:ident(&self $(,$arg:ident:$ty:ty)*) -> $out:ty;)+) => {
        $(fn $name(&self $(,$arg:$ty)*) -> $out {self.0.$name($($arg),*)})+
    };
}
impl car_scheduler::Source for Batched {
    forward! {
        fn marker_rows(&self, thread_id: &str, marker: &str) -> Py<Vec<Map>>;
        fn queued_rows(&self, thread_id: &str, marker: &str) -> Py<Vec<Map>>;
        fn queue_row(&self, thread_id: &str, queue_id: &str, marker: &str) -> Py<Map>;
        fn later_turns(&self, thread_id: &str, after_ordinal: &Value, after_turn: Option<&str>, marker: &str) -> Py<Vec<Map>>;
        fn foreign_queued(&self, thread_id: &str, marker: &str) -> Py<i64>;
    }
}

impl Source for Batched {
    forward! {
        fn latest(&self, thread_id: &str) -> Py<Option<Map>>;
        fn gone(&self, thread_id: &str) -> Option<bool>;
        fn progress(&self, thread_id: &str, after_ordinal: &Value, after_turn: Option<&str>) -> Py<Map>;
        fn latest_failures(&self, since: f64, needs_you: &[&str], admissible: bool, shapes: bool) -> Py<Vec<Map>>;
        fn passed_over(&self, since: f64, before: f64, known: &BTreeSet<String>) -> Py<Map>;
        fn reset_hint(&self, thread_id: &str, turn_id: &str) -> Py<Map>;
        fn failure_snapshot(&self, thread_id: &str, turn_id: &str) -> Py<Map>;
        fn turn_markers(&self, thread_id: &str, turn_id: &str, markers: &[String]) -> Py<Vec<String>>;
        fn turn_progress(&self, thread_id: &str, turn_id: &str) -> Py<Option<bool>>;
        fn turn_observation(&self, thread_id: &str, turn_id: &str, marker: &str) -> Py<Map>;
        fn marker_presence(&self, thread_id: &str, marker: &str) -> Py<Map>;
        fn project_key(&self, thread_id: &str) -> Py<Option<String>>;
        fn task_facts(&self, thread_id: &str, fingerprint: bool, tokens: bool) -> Py<Map>;
        fn stalled_turns(&self, since: f64, quiet_seconds: f64, now: f64) -> Py<Vec<Map>>;
        fn activity(&self, threads: &[String], now: f64, booted: &Value) -> Py<Map>;
        fn newer_than_engine(&self, thread_id: &str, kinds: &BTreeSet<String>, engine_version: &Value) -> Py<bool>;
        fn taken(&self, thread_id: &str, kinds: &BTreeSet<String>, widened: &BTreeSet<String>) -> Py<bool>;

        fn detect(&self, row: &Value) -> Py<Option<Map>>;
        fn admissible(&self, row: &Value) -> Py<Option<Map>>;
        fn needing(&self, row: &Value, kinds: &[&str]) -> Py<Option<Map>>;
    }

    fn set_kinds(&mut self, kinds: &BTreeSet<String>, widened: &BTreeSet<String>) {
        self.0.set_kinds(kinds, widened);
    }
    fn corroborates(&self) -> bool {
        self.0.corroborates()
    }
    fn projection(&self, id: &str) -> Py<Map> {
        self.0.projection(id)
    }
    fn projections<'a>(&'a self, ids: &'a [String]) -> Box<dyn Iterator<Item = Py<Map>> + 'a> {
        self.0.calls.borrow_mut().push("make".into());
        Box::new(Readings(&self.0, ids.iter()))
    }
}

#[test]
fn only_the_first_look_uses_the_batch_and_it_ends_before_watch() {
    let world = World {
        extra_first: [Value::from("z"), Value::Null, Value::from("z")]
            .map(r6_world::for_thread)
            .into(),
        ..World::default()
    };
    let mut due = record();
    due.insert("next_retry_at".into(), Value::Float(NOW));
    world.current.replace(Some(due));
    let mut engine = world.engine();
    let source: Caught<dyn Source> = Caught(Box::new(Batched(world.clone())));
    engine.source = Box::new(source);
    world.calls.borrow_mut().clear();
    engine.tick().unwrap();
    let expected = SENDING.replacen(
        "projection clock",
        "make item. clock item.fixture-thread clock item.z clock drop",
        1,
    );
    assert_eq!(world.calls.borrow().join(" "), expected);
}

#[test]
fn the_wait_after_a_usage_answer_uses_the_replacement_reset() {
    let reset = NOW + 7200.0;
    let world = World {
        usage_reset: Some(reset),
        ..World::default()
    };
    let mut before = record();
    before.insert("category".into(), Value::from("usage_limit"));
    before.insert("state".into(), Value::from("waiting_reset"));
    before.insert("next_retry_at".into(), Value::Float(NOW));
    before.insert("reset_at".into(), Value::Float(NOW + 60.0));
    world.current.replace(Some(before.clone()));
    let mut engine = world.engine();
    engine.attempt(&before).unwrap();
    assert!(
        world
            .calls
            .borrow()
            .iter()
            .any(|call| call == "usage_answered")
    );
    let after = world.current.take().unwrap();
    assert_eq!(
        after.get("next_retry_at"),
        Some(&Value::Float(reset + engine.options.reset_grace_seconds))
    );
    assert!(!world.calls.borrow().iter().any(|call| call == "send"));
}

#[test]
fn an_unknown_stored_state_survives_listing_a_look_and_the_write_back() {
    let word = "Future_State-v42 ";
    let world = World::default();
    let mut stored = record();
    stored.insert("state".into(), Value::from(word));
    stored.insert("next_retry_at".into(), Value::Float(NOW));
    stored.insert("not_before".into(), Value::Float(NOW + 60.0));
    world.current.replace(Some(stored));
    let mut engine = world.engine();
    let listed = engine.records(&[word]).unwrap();
    assert_eq!(listed.len(), 1);
    // A postponed record writes its own state back. Make omission visible too.
    world
        .current
        .borrow_mut()
        .as_mut()
        .unwrap()
        .shift_remove("state");
    engine.attempt(&listed[0]).unwrap();
    let after = world.current.take().unwrap();
    assert_eq!(after.get("state"), Some(&Value::from(word)));
    // Taking the postponement back returns to the first schedule.
    assert_eq!(after.get("next_retry_at"), Some(&Value::Float(NOW)));
    assert!(!world.calls.borrow().iter().any(|call| call == "send"));
}

#[test]
fn an_unbound_agents_item_can_be_taken_back_without_blame() {
    struct Advanced;
    impl car_policy::plug::Plug for Advanced {}
    let mut engine = World {
        agent: true,
        ..World::default()
    }
    .engine();
    engine.plug = std::sync::Arc::new(car_policy::plug::Guarded::new(Box::new(Advanced)));
    let mut row = record();
    row.insert("state".into(), "queued".into());
    row.insert("submitted_at".into(), Value::Float(NOW));
    row.insert(
        "gate_eval".into(),
        r#"{"thread_available":["PASS","session"]}"#.into(),
    );
    let reason = |row: &Map, age| engine.session_reason(row, &"elsewhere".into(), NOW + age);
    assert_eq!(reason(&row, 1.0), None);
    assert_eq!(reason(&row, 600.0).as_deref(), Some("session_ended"));
    row.insert("state".into(), "submission_unknown".into());
    assert_eq!(reason(&row, 600.0).as_deref(), Some("expired"));
}

#[test]
fn paused_restart_takes_back_the_saved_queue_item() {
    assert_eq!(paused_restart_deletes(false), 1);
}

/// The chat's own message stays in Codex's queue through a pause, also where the watcher was started during it and the
/// three minutes a message may wait there are over: they are looked at when recovery goes on.
#[test]
fn a_pause_leaves_a_message_that_keeps_its_place_after_a_restart_too() {
    assert_eq!(paused_restart_deletes(true), 0);
}

/// How often a watcher started while recovery is paused asks Codex to delete the one message the plug has in its queue.
fn paused_restart_deletes(keeps: bool) -> usize {
    use car_machine::json::Value;
    use car_policy::plug::{Answer, Edition, Guarded, Hook, Plug, View};
    const QUEUE: &str = "0a1b2c3d-0001-7000-8000-000000000002";
    struct Stored(bool);
    impl Plug for Stored {
        fn edition(&self) -> Edition {
            Edition::Advanced
        }
        fn records(&self, _: &dyn View) -> Hook<Vec<Value>> {
            let key = "b".repeat(64);
            let record = car_engine::py::row(vec![
                (
                    "thread_id",
                    Value::from("0a1b2c3d-0001-7000-8000-000000000001"),
                ),
                ("record_id", Value::from(key.as_str())),
                (
                    "marker",
                    Value::from(car_machine::domain::ids::short_marker(&key).as_str()),
                ),
                ("state", Value::from("in_flight")),
                ("words", Value::Null),
                ("sent_at", Value::Float(NOW - 1.)),
                ("queue_id", Value::from(QUEUE)),
                ("pause_keeps", Value::Bool(self.0)),
                ("withdraw", Value::Bool(self.0)),
            ]);
            Ok(Answer::Is(vec![Value::Object(record)]))
        }
    }
    let world = World {
        paused: true,
        stored_queue: Some(QUEUE.to_owned()),
        ..World::default()
    };
    let mut engine = world.engine();
    engine.plug = std::sync::Arc::new(Guarded::new(Box::new(Stored(keeps))));
    engine.paused_records();
    let calls = world.calls.borrow();
    assert!(!calls.iter().any(|s| s == "send"));
    calls.iter().filter(|s| *s == "delete_queue").count()
}

#[test]
fn opening_a_channel_checks_consent_twice_but_launches_once() {
    use car_policy::plug::{Alternative, Answer, Channel, Guarded, Hook, Plug, Still, View};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    struct Messages(Arc<AtomicUsize>);
    impl Channel for Messages {
        fn send(
            &self,
            _: &str,
            _: &car_machine::json::Str,
            _: Option<&str>,
            still: Still,
        ) -> Value {
            if still() {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
            Value::Object(car_engine::py::row(vec![("outcome", "accepted".into())]))
        }
    }
    impl Plug for Messages {
        fn edition(&self) -> car_policy::plug::Edition {
            car_policy::plug::Edition::Advanced
        }
        fn records(&self, _: &dyn View) -> Hook<Vec<Value>> {
            let key = "b".repeat(64);
            let record = car_engine::py::row(vec![
                (
                    "thread_id",
                    Value::from("0a1b2c3d-0001-7000-8000-000000000001"),
                ),
                ("record_id", Value::from(key.as_str())),
                (
                    "marker",
                    Value::from(car_machine::domain::ids::short_marker(&key).as_str()),
                ),
                ("state", Value::from("waiting")),
                ("words", Value::from("hello")),
                ("sent_at", Value::Null),
            ]);
            Ok(Answer::Is(vec![Value::Object(record)]))
        }
        fn sender(&self, _: &Value) -> Hook<Box<dyn Channel>> {
            Ok(Answer::Is(Box::new(Messages(self.0.clone()))))
        }
        fn delivery(&self, _: &Value) -> Hook<Alternative> {
            Ok(Answer::Is(Alternative::ClientId))
        }
    }
    let world = World {
        channel: true,
        ..World::default()
    };
    let mut engine = world.engine();
    let sent = Arc::new(AtomicUsize::new(0));
    engine.plug = Arc::new(Guarded::new(Box::new(Messages(sent.clone()))));
    engine.plug_records(NOW);
    let calls = world.calls.borrow();
    assert_eq!(sent.load(Ordering::SeqCst), 1, "{calls:?}");
    assert!(calls.iter().any(|s| s == "idle"), "{calls:?}");
    assert!(calls.iter().any(|s| s == "busy"), "{calls:?}");
    assert_eq!(
        calls.iter().filter(|s| *s == "stamp").count(),
        1,
        "{calls:?}"
    );
    assert_eq!(
        calls.iter().filter(|s| *s == "opening").count(),
        1,
        "{calls:?}"
    );

    let queued = World {
        channel: true,
        during_preflight: Some("channel_queue"),
        ..World::default()
    };
    let mut engine = queued.engine();
    engine.plug = Arc::new(Guarded::new(Box::new(Messages(sent.clone()))));
    engine.plug_records(NOW);
    assert!(queued.calls.borrow().iter().any(|s| s == "opening"));
    assert_eq!(
        sent.load(Ordering::SeqCst),
        1,
        "input arrived while opening"
    );
}
