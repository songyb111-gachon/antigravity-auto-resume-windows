//! Each row deliberately panics in the named seam method. Check both the
//! method reached and what the caller sees at that particular boundary.
mod r6_world;
use car_engine::caught::Caught;
use car_engine::seam::Claimed;
use car_engine::seam::{Correlate, Withdrawn};
use car_engine::{Backend, Claim, LaunchGuard, OnceWords, Register, Source, Store};
use car_engine::{RecordFacts, Row, Session};
use car_machine::caught::catch;
use car_machine::domain::{
    newtypes::{HomeKey, InterruptionId},
    record::Record,
    states::RecordState,
};
use car_machine::json::{Map, Str, Value};
use car_machine::lax::Fault;
use car_machine::pyval::Py;
use car_policy::classify::gates::{Limits, Vector};
use car_policy::plug::Guarded;
use car_scheduler::{Source as _, Store as _};
use r6_world::World;
use std::collections::BTreeSet;
use std::{cell::RefCell, rc::Rc};

struct Guard;

impl LaunchGuard for Guard {
    fn enter(&self, _: &mut dyn FnMut(bool) -> Value) -> Py<Value> {
        unreachable!()
    }
}

#[test]
fn one_panic_at_each_boundary() {
    let world = World {
        explode: true,
        ..World::default()
    };
    let store: Caught<dyn Store> = Caught(Box::new(world.clone()));
    let mut source: Caught<dyn Source> = Caught(Box::new(world.clone()));
    let backend: Caught<dyn Backend> = Caught(Box::new(world.clone()));
    let words: Caught<dyn OnceWords> = Caught(Box::new(world.clone()));
    let map = Map::new();
    let null = Value::Null;
    let set = BTreeSet::new();
    let plug = Guarded::null();
    let limits = Limits {
        max_no_progress: 1.0,
        max_chain_continuations: 1.0,
        max_recovery_attempts: 1.0,
        max_chain_seconds: None,
        managed_max_recovery_attempts: None,
    };
    let claim = Claim {
        plugged: false,
        limits: limits.clone(),
        gates: Vector::default(),
        carried: BTreeSet::new(),
        quiet_until: None,
        relaxed: None,
        resend: None,
        forced: false,
        caps: (0.0, 0.0),
    };
    let options = Register {
        state: RecordState::WaitingRetry,
        next_retry_at: 0.0,
        owner_id: None,
        failed_turn_progress: Value::Null,
        legacy_carry: Value::Null,
        limits,
        hold: Value::Null,
        home_key: String::new(),
        folder: String::new(),
        task_print: Value::Null,
        context_tokens: Value::Null,
        pools: Default::default(),
    };
    let proofs = Withdrawn {
        window: 0.0,
        later_turn: false,
        marker_rows: 0,
        row_present: false,
        fresh: false,
        target: String::new(),
        next_retry_at: None,
    };

    macro_rules! exceptions {
        ($port:ident: $($method:ident($($arg:expr),*);)*) => {$(
            assert!(matches!($port.$method($($arg),*), Err("Exception")), stringify!($method));
            assert_eq!(world.calls.take(), [stringify!($method)]);
        )*};
    }
    exceptions! {store:
        get("");
        update("", &map, None, None, 0);
        thread_enabled("");
        settings();
        correlate("", "", 0.0, &Correlate::default());
        release_withdrawn("", 0.0, &proofs);
        records_where(&[], None, &mut |_| true);
    }
    exceptions! {store:
        errand_guard(&mut || Ok(true), &mut |_| Value::Null);
        record_gates("", &claim.gates, 0.0);
        record_would_send("", &claim.gates, 0.0, 0.0);
        submission_guard("", &mut |_| Value::Null);
        recent_claims("", 0.0);
        recent_claim_count("", 0.0);
        others_in_flight("", "");
        reserve_detailed("", 0.0, &claim);
        reserve_ledgered("", 0.0, &claim, &plug);
        reserve_record(&map, 0.0, &plug, None);
        record_guard(&map, &plug, 0.0, &mut |_| Value::Null);
        release_claim("", "", "", 0.0, None);
        claimed_on_thread("");
        chain_parent("", "", None);
        register(&map, 0.0, &options);
        thread_tier("");
        enrol_conversation("", "", 0.0);
        hold_changed("", &null, 0.0);
        hold_waiting(&[], "", 0.0);
        cancel_waiting(&[], 0.0, "");
        open_objection_window("", 0.0, 0.0);
        raise_notice("", "", "", 0.0);
        watcher_status();
        usage_checks_asked(0.0);
        usage_not_checked("", 0.0, "");
        usage_check_taken("");
        usage_answered("", 0.0, 0.0, "");
        early_check_asked(0.0);
        early_check_taken();
    }
    exceptions! {source:
        marker_rows("", "");
        queued_rows("", "");
        queue_row("", "", "");
        later_turns("", &null, None, "");
        foreign_queued("", "");
    }
    exceptions! {source:
        latest("");
        progress("", &null, None);
        latest_failures(0.0, &[], false, false);
        passed_over(0.0, 0.0, &set);
        passed_over_remembered(0.0, 0.0, &set);
        reset_hint("", "");
        failure_snapshot("", "");
        turn_markers("", "", &[]);
        turn_progress("", "");
        turn_observation("", "", "");
        marker_presence("", "");
        projection("");
        project_key("");
        task_facts("", false, false);
        stalled_turns(0.0, 0.0, 0.0);
        activity(&[], 0.0, &null);
        newer_than_engine("", &set, &null);
        taken("", &set, &set);
    }
    exceptions! {backend:
        app_identity();
        loaded("", &null);
        usage();
        send("", &Str::from(""), &Guard);
        delete_queue("", "");
    }
    exceptions! {words:
        words("");
        unchanged("", &null);
        remove("", &null);
        forget("");
        restore("", &null);
        prune(&mut |_| Ok(true));
    }

    assert!(!store.usage_check_done("", 0.0, 0.0));
    assert_eq!(store.retried_at("", 0.0).unwrap_err().class(), "Exception");
    source.set_kinds(&set, &set);
    assert!(catch(|| source.detect(&null)).is_err());
    assert!(catch(|| source.admissible(&null)).is_err());
    assert!(catch(|| source.needing(&null, &[])).is_err());
    assert!(catch(|| source.corroborates()).is_err());
    assert!(catch(|| backend.worker_send()).is_err());
    assert_eq!(backend.app_look(), Value::Null);
    assert_eq!(backend.app_unmatched_reason(), Value::Null);
    assert_eq!(backend.protocol_results(), Value::Null);
    assert_eq!(backend.session_holder(), Value::Null);
    assert_eq!(backend.engine_version(), Value::Null);
    assert_eq!(backend.holder(""), Some(Err("Exception")));
    assert_eq!(
        world.calls.take(),
        [
            "usage_check_done",
            "retried_at",
            "set_kinds",
            "detect",
            "admissible",
            "needing",
            "corroborates",
            "worker_send",
            "app_look",
            "app_unmatched_reason",
            "protocol_results",
            "session_holder",
            "engine_version",
            "holder"
        ]
    );
}

#[test]
fn worker_send_catches_at_invocation() {
    let backend: Caught<dyn Backend> = Caught(Box::new(World::default()));
    let send = backend.worker_send().unwrap();
    assert_eq!(send("", &Str::from(""), &Guard), Err("Exception"));
}

// Only the new entry points and the scalar fallback may be reached here.
macro_rules! unused {
    ($(fn $name:ident(&self $(, $arg:ident: $ty:ty)*) $(-> $out:ty)?;)+) => {
        $(fn $name(&self $(, _: $ty)*) $(-> $out)? { unreachable!(stringify!($name)) })+
    };
}

#[derive(Clone, Copy, PartialEq)]
enum Break {
    Make,
    Item,
    Short,
    Drop,
    Error,
    Store,
    Lookup,
    Off,
    Known,
    Request,
}

struct Batch(Break, Rc<RefCell<Vec<String>>>);
struct Items<'a>(&'a Batch, usize);

impl Iterator for Items<'_> {
    type Item = Py<Map>;
    fn next(&mut self) -> Option<Self::Item> {
        let Batch(fault, calls) = self.0;
        let index = self.1;
        self.1 += 1;
        calls.borrow_mut().push(format!("next{index}"));
        if index == 1 {
            match fault {
                Break::Item => panic!("item"),
                Break::Short => return None,
                Break::Error => return Some(Err("HistoryNotYet")),
                _ => {}
            }
        }
        Some(Ok(Map::new()))
    }
}

impl Drop for Items<'_> {
    fn drop(&mut self) {
        let Batch(fault, calls) = self.0;
        calls.borrow_mut().push("drop".into());
        assert!(!matches!(fault, Break::Drop | Break::Item), "drop");
    }
}
impl car_scheduler::Store for Batch {
    unused! {
        fn update(&self, interruption_id: &str, changes: &Row, at: Option<f64>, event: Option<&str>, flags: i64) -> Py<()>;
        fn correlate(&self, interruption_id: &str, recovery_turn_id: &str, now: f64, options: &Correlate) -> Py<bool>;
        fn release_withdrawn(&self, interruption_id: &str, now: f64, proofs: &Withdrawn) -> Py<bool>;
        fn records_where(&self, states: &[&str], home_key: Option<&str>, wanted: &mut dyn FnMut(&Row) -> bool) -> Py<Vec<Row>>;
    }

    fn settings(&self) -> Py<Row> {
        World::default().settings()
    }
    fn get(&self, _: &str) -> Py<Option<Row>> {
        self.1.borrow_mut().push("get".into());
        Err("LookupError")
    }
    fn thread_enabled(&self, _: &str) -> Py<bool> {
        self.1.borrow_mut().push("thread_enabled".into());
        Ok(self.0 != Break::Off)
    }

    fn record(&self, _: &InterruptionId) -> Result<Option<Record>, Fault> {
        assert!(self.0 != Break::Store);
        Err(Fault::of("LookupError", "record"))
    }
    fn records_with(&self, _: &[RecordState], _: Option<&HomeKey>) -> Result<Vec<Record>, Fault> {
        assert!(self.0 != Break::Store);
        Err(Fault::of("LookupError", "records"))
    }
}

impl Store for Batch {
    unused! {
        fn record_gates(&self, interruption_id: &str, gates: &Vector, now: f64) -> Py<()>;
        fn record_would_send(&self, interruption_id: &str, gates: &Vector, now: f64, next_retry_at: f64) -> Py<bool>;
        fn submission_guard(&self, interruption_id: &str, body: &mut dyn FnMut(bool) -> Value) -> Py<Value>;
        fn recent_claims(&self, thread_id: &str, since: f64) -> Py<Vec<Value>>;
        fn recent_claim_count(&self, thread_id: &str, since: f64) -> Py<i64>;
        fn others_in_flight(&self, thread_id: &str, exclude: &str) -> Py<i64>;
        fn reserve_detailed(&self, interruption_id: &str, now: f64, claim: &Claim) -> Py<Claimed>;
        fn release_claim(&self, interruption_id: &str, target: &str, reason: &str, now: f64, next_retry_at: Option<f64>) -> Py<bool>;
        fn claimed_on_thread(&self, thread_id: &str) -> Py<Vec<Row>>;
        fn chain_parent(&self, thread_id: &str, turn_id: &str, owner_id: Option<&str>) -> Py<Option<Row>>;
        fn register(&self, detection: &Row, now: f64, options: &Register) -> Py<bool>;
        fn thread_tier(&self, thread_id: &str) -> Py<Value>;
        fn enrol_conversation(&self, thread_id: &str, tier: &str, now: f64) -> Py<bool>;
        fn hold_changed(&self, interruption_id: &str, task_print: &Value, now: f64) -> Py<bool>;
        fn hold_waiting(&self, interruption_ids: &[String], hold: &str, now: f64) -> Py<i64>;
        fn cancel_waiting(&self, interruption_ids: &[String], now: f64, reason: &str) -> Py<Vec<Value>>;
        fn open_objection_window(&self, interruption_id: &str, until: f64, now: f64) -> Py<bool>;
        fn raise_notice(&self, notice_key: &str, thread_id: &str, kind: &str, now: f64) -> Py<bool>;
        fn watcher_status(&self) -> Py<Option<Row>>;
        fn usage_checks_asked(&self, now: f64) -> Py<Row>;
        fn usage_not_checked(&self, interruption_id: &str, now: f64, why: &str) -> Py<()>;
        fn usage_check_taken(&self, interruption_id: &str) -> Py<Value>;
        fn usage_answered(&self, interruption_id: &str, asked: f64, now: f64, read: &str) -> Py<Option<Row>>;
        fn early_check_asked(&self, now: f64) -> Py<bool>;
        fn early_check_taken(&self) -> Py<()>;
    }

    fn record_facts(&self, _: &str, _: &str) -> Option<Py<RecordFacts>> {
        assert!(self.0 != Break::Store);
        self.1.borrow_mut().push("record_facts".into());
        if self.0 == Break::Known {
            return Some(Ok(RecordFacts {
                record: Some(r6_world::record()),
                thread_enabled: true,
            }));
        }
        Some(Err("SnapshotError"))
    }
    fn usage_check_done(&self, _: &str, at: f64, _: f64) -> bool {
        self.1.borrow_mut().push(format!("checked.{at}"));
        true
    }
    fn usage_check_asked(&self, key: &str, _: f64) -> Py<Value> {
        if self.0 == Break::Request {
            self.1.borrow_mut().push("keyed".into());
            // The record's test key names its own scratch request.
            return Ok(std::fs::read_to_string(key)
                .map(|s| Value::Float(s.parse().unwrap()))
                .unwrap_or(Value::Null));
        }
        assert!(self.0 != Break::Store);
        Err("RequestError")
    }
    fn session(&self) -> Py<Session> {
        assert!(self.0 != Break::Store);
        if self.0 == Break::Error {
            return Err("SettingsError");
        }
        World::default().session()
    }
}

impl car_scheduler::Source for Batch {
    unused! {
        fn marker_rows(&self, thread_id: &str, marker: &str) -> Py<Vec<Map>>;
        fn queued_rows(&self, thread_id: &str, marker: &str) -> Py<Vec<Map>>;
        fn queue_row(&self, thread_id: &str, queue_id: &str, marker: &str) -> Py<Map>;
        fn later_turns(&self, thread_id: &str, after_ordinal: &Value, after_turn: Option<&str>, marker: &str) -> Py<Vec<Map>>;
        fn foreign_queued(&self, thread_id: &str, marker: &str) -> Py<i64>;
    }
}

impl Source for Batch {
    unused! {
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

    fn set_kinds(&mut self, _: &BTreeSet<String>, _: &BTreeSet<String>) {
        unreachable!()
    }
    fn projection(&self, id: &str) -> Py<Map> {
        self.1.borrow_mut().push(id.into());
        assert_ne!(id, "panic");
        Err("ScalarError")
    }
    fn projections<'a>(&'a self, _: &'a [String]) -> Box<dyn Iterator<Item = Py<Map>> + 'a> {
        self.1.borrow_mut().push("make".into());
        assert!(self.0 != Break::Make);
        Box::new(Items(self, 0))
    }
}

#[test]
fn failed_batches_resume_at_the_current_id_and_never_replay() {
    for fault in [
        Break::Make,
        Break::Item,
        Break::Short,
        Break::Error,
        Break::Drop,
    ] {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let source: Caught<dyn Source> = Caught(Box::new(Batch(fault, calls.clone())));
        assert!(source.projections(&[]).next().is_none());
        let ids = ["first", "second", "panic", "last"].map(String::from);
        let mut batch = source.projections(&ids);
        assert!(calls.borrow().is_empty());
        let answers: Vec<_> = batch.by_ref().map(Result::err).collect();
        assert!(batch.next().is_none());
        drop(batch);
        let scalar = Some("ScalarError");
        let panic = Some("Exception");
        let (expected, order) = match fault {
            Break::Make => (
                [scalar, scalar, panic, scalar],
                "make first second panic last",
            ),
            Break::Item | Break::Short => (
                [None, scalar, panic, scalar],
                "make next0 next1 drop second panic last",
            ),
            Break::Error => (
                [None, Some("HistoryNotYet"), None, None],
                "make next0 next1 next2 next3 drop",
            ),
            Break::Drop => ([None; 4], "make next0 next1 next2 next3 drop"),
            Break::Store | Break::Lookup | Break::Off | Break::Known | Break::Request => {
                unreachable!()
            }
        };
        assert_eq!(answers, expected);
        assert_eq!(calls.borrow().join(" "), order);
    }
}

#[test]
fn abandoning_a_batch_during_unwind_preserves_the_original_panic() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let source: Caught<dyn Source> = Caught(Box::new(Batch(Break::Drop, calls.clone())));
    let panic = catch(|| {
        let ids = ["first".into(), "second".into()];
        let mut batch = source.projections(&ids);
        batch.next().unwrap().unwrap();
        panic!("caller")
    })
    .unwrap_err();
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"caller"));
    assert_eq!(*calls.borrow(), ["make", "next0", "drop"]);
}

#[test]
fn new_store_calls_keep_their_errors_and_catch_panics() {
    for fault in [Break::Store, Break::Error] {
        let store: Caught<dyn Store> = Caught(Box::new(Batch(fault, Rc::default())));
        let expected = |class| {
            if fault == Break::Store {
                "Exception"
            } else {
                class
            }
        };
        assert_eq!(
            store.record_facts("", "").unwrap().err(),
            Some(expected("SnapshotError"))
        );
        assert_eq!(store.session().err(), Some(expected("SettingsError")));
        assert_eq!(
            store.usage_check_asked("", 0.0).err(),
            Some(expected("RequestError"))
        );
        let expected_fault = |message| {
            if fault == Break::Store {
                Fault::from_class("Exception")
            } else {
                Fault::of("LookupError", message)
            }
        };
        assert_eq!(
            store.record(&InterruptionId::lit("id")).err(),
            Some(expected_fault("record"))
        );
        assert_eq!(
            store.records_with(&[], None).err(),
            Some(expected_fault("records"))
        );
    }
}

#[test]
fn admission_retries_a_failed_snapshot_in_scalar_order_and_keeps_the_scalar_error() {
    for (fault, expected, order) in [
        (
            Break::Lookup,
            Err("LookupError"),
            "record_facts thread_enabled get",
        ),
        (Break::Off, Ok(()), "record_facts thread_enabled"),
        (Break::Known, Ok(()), "record_facts"),
    ] {
        let mut engine = World {
            listed: true,
            ..World::default()
        }
        .engine();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let store: Caught<dyn Store> = Caught(Box::new(Batch(fault, calls.clone())));
        engine.store = Box::new(store);
        assert_eq!(engine.collect(), expected);
        assert_eq!(calls.borrow().join(" "), order);
    }
}

#[test]
fn a_request_written_between_looks_is_seen_on_the_second() {
    let mut engine = World::default().engine();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let store: Caught<dyn Store> = Caught(Box::new(Batch(Break::Request, calls.clone())));
    engine.store = Box::new(store);
    let mut row = r6_world::record();
    let path = std::env::temp_dir().join(format!("car-v0629-r6-request-{}", std::process::id()));
    assert!(!path.exists());
    row.insert(
        "interruption_id".into(),
        Value::from(path.to_str().unwrap()),
    );
    row.insert("category".into(), Value::from("usage_limit"));
    row.insert("state".into(), Value::from("waiting_reset"));
    row.insert("reset_at".into(), Value::Float(r6_world::NOW + 3600.0));
    row.insert("next_retry_at".into(), Value::Float(r6_world::NOW + 3600.0));
    engine.attempt(&row).unwrap();
    assert_eq!(calls.take(), ["thread_enabled", "keyed"]);
    use std::io::Write;
    std::fs::File::create_new(&path)
        .unwrap()
        .write_all(b"14.5")
        .unwrap();
    let second = engine.attempt(&row);
    std::fs::remove_file(&path).unwrap();
    second.unwrap();
    assert_eq!(calls.take(), ["thread_enabled", "keyed", "checked.14.5"]);
}

#[test]
fn the_first_look_folds_every_item_even_when_the_batch_breaks() {
    for (fault, order) in [
        (Break::Make, "make a clock b clock panic clock z clock"),
        (
            Break::Item,
            "make next0 clock next1 drop b clock panic clock z clock",
        ),
        (
            Break::Short,
            "make next0 clock next1 drop b clock panic clock z clock",
        ),
        (
            Break::Error,
            "make next0 clock next1 clock next2 clock next3 clock drop",
        ),
        (
            Break::Drop,
            "make next0 clock next1 clock next2 clock next3 clock drop",
        ),
    ] {
        let world = World {
            extra_first: ["z", "b", "a", "panic"]
                .into_iter()
                .map(|id| r6_world::for_thread(Value::from(id)))
                .collect(),
            ..World::default()
        };
        let mut engine = world.engine();
        let source: Caught<dyn Source> = Caught(Box::new(Batch(fault, world.calls.clone())));
        engine.source = Box::new(source);
        world.calls.borrow_mut().clear();
        engine.observe_projections().unwrap();
        assert_eq!(
            world.calls.borrow().join(" "),
            format!("records.first {order}")
        );
    }
}
