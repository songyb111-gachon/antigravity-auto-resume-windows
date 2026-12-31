//! The simulated clock accounts for every history and queue read.
use super::*;
use car_engine::{Backend, LaunchGuard, Source};
use car_machine::{
    json::{Map, Str},
    pyval::Py,
};
use std::collections::BTreeSet;
#[path = "night/routes.rs"]
mod routes;
struct Slow<T>(T, world::Clock);
macro_rules! reads {
    ($(fn $name:ident($($arg:ident:$ty:ty),*) -> $out:ty;)*) => {$(
        fn $name(&self,$($arg:$ty),*) -> Py<$out> {
            self.1.turn(2.);
            self.0.$name($($arg),*)
        }
    )*}
}

impl car_scheduler::Source for Slow<Box<dyn Source>> {
    reads! {
        fn marker_rows(t:&str,m:&str)->Vec<Map>;
        fn queued_rows(t:&str,m:&str)->Vec<Map>;
        fn queue_row(t:&str,id:&str,m:&str)->Map;
        fn later_turns(t:&str,o:&Value,after_turn:Option<&str>,m:&str)->Vec<Map>;
        fn foreign_queued(t:&str,m:&str)->i64;
    }
}
impl Source for Slow<Box<dyn Source>> {
    reads! {
        fn latest(t:&str)->Option<Map>;
        fn progress(t:&str,o:&Value,after_turn:Option<&str>)->Map;
        fn latest_failures(s:f64,k:&[&str],a:bool,b:bool)->Vec<Map>;
        fn passed_over(s:f64,b:f64,k:&BTreeSet<String>)->Map;
        fn reset_hint(t:&str,id:&str)->Map;
        fn failure_snapshot(t:&str,id:&str)->Map;
        fn turn_markers(t:&str,id:&str,m:&[String])->Vec<String>;
        fn turn_progress(t:&str,id:&str)->Option<bool>;
        fn turn_observation(t:&str,id:&str,m:&str)->Map;
        fn marker_presence(t:&str,m:&str)->Map;
        fn projection(t:&str)->Map;
        fn project_key(t:&str)->Option<String>;
        fn task_facts(t:&str,a:bool,b:bool)->Map;
        fn stalled_turns(s:f64,q:f64,n:f64)->Vec<Map>;
        fn activity(t:&[String],n:f64,b:&Value)->Map;
        fn newer_than_engine(t:&str,k:&BTreeSet<String>,v:&Value)->bool;
        fn taken(t:&str,k:&BTreeSet<String>,w:&BTreeSet<String>)->bool;
        fn detect(r:&Value)->Option<Map>;
        fn admissible(r:&Value)->Option<Map>;
        fn needing(r:&Value,k:&[&str])->Option<Map>;
    }
    fn set_kinds(&mut self, k: &BTreeSet<String>, w: &BTreeSet<String>) {
        self.0.set_kinds(k, w)
    }
}
impl Backend for Slow<world::Sim> {
    reads! {
        fn app_identity()->Value;
        fn loaded(t:&str,a:&Value)->Value;
        fn usage()->Value;
        fn delete_queue(t:&str,q:&str)->Value;
    }
    fn send(&self, t: &str, p: &Str, g: &dyn LaunchGuard) -> Py<Value> {
        if self.0.outcome.load(Ordering::SeqCst) == world::NOT_STARTED {
            return Ok(Value::Object(Map::from([
                ("outcome".into(), "not_started".into()),
                ("error_code".into(), "engine_incompatible".into()),
            ])));
        }
        assert!(g.prepared());
        self.0.send(t, p, g)
    }
}

#[test]
fn a_replacement_refused_after_reservation_preserves_both_budgets() {
    let mut w = scratch("replacement");
    let (_, id) = due(&mut w, world::NOT_STARTED);
    w.engine.backend = Box::new(Slow(w.sim.clone(), w.clock.clone()));
    w.tick(130.);
    let row = w.store.get(&id).unwrap().unwrap();
    assert_eq!(row["state"], Value::from("waiting_for_app"));
    assert_eq!(row["last_error"], Value::from("engine_incompatible"));
    for key in ["recovery_attempts", "retry_count", "attempt_count"] {
        assert_eq!(row[key], Value::from(0));
    }
    assert_eq!(row["last_claim_at"], Value::Null);
    w.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    w.tick(900.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn an_actual_pause_keeps_the_released_attempt_like_the_python_store() {
    let mut w = scratch("late-pause");
    let (_, id) = due(&mut w, world::QUEUED);
    let store = w.store.clone();
    let clock = w.clock.clone();
    w.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            store.set_enabled(false, clock.now()).unwrap();
        }
    });
    w.tick(130.);
    let row = w.store.get(&id).unwrap().unwrap();
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    assert_eq!(row["attempt_count"], Value::from(1));
    assert_ne!(row["last_claim_at"], Value::Null);
}

#[test]
fn five_failed_presend_reads_cost_no_attempt_or_cooldown() {
    let mut w = scratch("read-five");
    let (_, id) = due(&mut w, world::QUEUED);
    let reads = std::rc::Rc::new(std::cell::Cell::new(0));
    let calls = reads.clone();
    w.engine.presend_problem_replaced = Some(Box::new(move |_, _| {
        calls.set(calls.get() + 1);
        if calls.get() % 2 == 0 {
            Err("OperationalError")
        } else {
            Ok(Some((
                "waiting_retry".into(),
                "released_before_send".into(),
                60.,
            )))
        }
    }));
    for i in 1..=5 {
        w.tick(130.);
        assert_eq!(reads.get(), i);
        let row = w.store.get(&id).unwrap().unwrap();
        assert_eq!(row["attempt_count"], 0.into());
        assert_eq!(row["last_claim_at"], Value::Null);
        assert_eq!(row["submitted_at"], Value::Null);
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    }
    w.engine.presend_problem_replaced = None;
    w.tick(130.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn five_busy_final_checks_cost_no_attempt_or_cooldown() {
    let mut w = scratch("busy-five");
    let (_, id) = due(&mut w, world::QUEUED);
    let state = w.store.path.clone();
    let blocked = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = blocked.clone();
    w.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" && count.get() < 5 {
            let writer = Connection::open(&state).unwrap();
            writer.execute_batch("BEGIN IMMEDIATE").unwrap();
            count.set(count.get() + 1);
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                writer.execute_batch("ROLLBACK").unwrap();
            });
        }
    });
    for i in 1..=5 {
        w.tick(130.);
        assert_eq!(blocked.get(), i);
        let row = w.store.get(&id).unwrap().unwrap();
        assert_eq!(row["attempt_count"], 0.into());
        assert_eq!(row["last_claim_at"], Value::Null);
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    }
    w.tick(130.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn a_writer_after_preparation_cannot_authorize_a_stale_launch() {
    let mut w = scratch("busy-launch");
    let (thread, _) = due(&mut w, world::QUEUED);
    let state = w.store.path.clone();
    let queue = w.sim.home().root.join("queue_1.sqlite");
    let id = thread.clone();
    let join = std::rc::Rc::new(std::cell::RefCell::new(None));
    let waiting = join.clone();
    w.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            let writer = Connection::open(&state).unwrap();
            writer.execute_batch("BEGIN IMMEDIATE").unwrap();
            let path = queue.clone();
            let t = id.clone();
            waiting.replace(Some(std::thread::spawn(move ||{
                std::thread::sleep(std::time::Duration::from_millis(300));
                Connection::open(path).unwrap().execute("INSERT INTO queued_items(id,thread_id,payload_json,queue_order) VALUES('pending',?1,'{}',1)",[t]).unwrap();
                writer.execute_batch("ROLLBACK").unwrap();
            })));
        }
    });
    w.tick(130.);
    join.borrow_mut().take().unwrap().join().unwrap();
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    w.engine.log_sink = Box::new(|_, _, _| {});
    w.tick(1000.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    assert_eq!(w.state(&thread).0, "waiting_retry");
}

#[test]
fn expired_usage_is_read_without_holding_dispatch() {
    struct Probe(world::Sim, world::Clock, Arc<std::sync::Mutex<()>>);
    impl Backend for Probe {
        fn app_identity(&self) -> Py<Value> {
            self.0.app_identity()
        }
        fn loaded(&self, t: &str, a: &Value) -> Py<Value> {
            if self.2.try_lock().is_err() {
                self.1.turn(31.)
            }
            self.0.loaded(t, a)
        }
        fn usage(&self) -> Py<Value> {
            assert!(self.2.try_lock().is_ok());
            self.0.usage()
        }
        fn delete_queue(&self, t: &str, id: &str) -> Py<Value> {
            self.0.delete_queue(t, id)
        }
        fn send(&self, t: &str, p: &Str, g: &dyn LaunchGuard) -> Py<Value> {
            assert!(g.prepared());
            self.0.send(t, p, g)
        }
    }
    let mut w = scratch("usage-lock");
    let _ = due(&mut w, world::QUEUED);
    let lock = Arc::new(std::sync::Mutex::new(()));
    w.engine.dispatch_lock = Some(lock.clone());
    w.engine.backend = Box::new(Probe(w.sim.clone(), w.clock.clone(), lock));
    w.tick(130.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn a_late_unknown_cannot_replace_a_pause_or_a_receipt() {
    for state in ["withdrawn_unconfirmed", "queued"] {
        let mut w = scratch(&format!("late-{state}"));
        let (_, id) = due(&mut w, world::UNKNOWN);
        let path = w.store.path.clone();
        meter::on_send(move || {
            let db = Connection::open(path).unwrap();
            if state == "queued" {
                db.execute("UPDATE interruptions SET state='queued',queue_id='22222222-2222-4222-8222-222222222222',first_queued_at=submitted_at",[]).unwrap();
            } else {
                db.execute("UPDATE interruptions SET state='withdrawn_unconfirmed',withdraw_reason='paused',withdrawn_at=submitted_at,withdraw_deleted=1",[]).unwrap();
            }
        });
        w.tick(130.);
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
        assert_eq!(
            w.store.get(&id).unwrap().unwrap()["state"],
            Value::from(state)
        );
    }
}

#[test]
fn the_receipt_wait_leaves_dispatch_free() {
    let mut w = scratch("receipt-lock");
    let _ = due(&mut w, world::QUEUED);
    let lock = Arc::new(std::sync::Mutex::new(()));
    w.engine.dispatch_lock = Some(lock.clone());
    let free = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = free.clone();
    meter::on_send(move || seen.set(lock.try_lock().is_ok()));
    w.tick(130.);
    assert!(free.get());
}

#[test]
fn expired_unknown_rows_do_not_reach_the_watch_or_projection_even_paused() {
    use car_machine::domain::states::RecordState::SubmissionUnknown;
    let mut w = scratch("expired");
    let (_, id) = due(&mut w, world::UNKNOWN);
    w.tick(130.);
    let db = Connection::open(&w.store.path).unwrap();
    let columns: String = db
        .query_row(
            "SELECT group_concat(CASE name
        WHEN 'interruption_id' THEN 'printf(''%064x'',i)'
        WHEN 'marker' THEN 'printf(?2,i)'
        ELSE name END,',') FROM pragma_table_info('interruptions')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    db.execute(&format!("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<2000)
        INSERT INTO interruptions SELECT {columns} FROM interruptions CROSS JOIN n WHERE interruption_id=?1"),[&id,&car_machine::domain::ids::marker("%064x")]).unwrap();
    w.store.set_enabled(false, w.clock.now()).unwrap();
    let source = car_codex::source::LocalSource::new(
        Arc::new(car_control::host::PlatformOs),
        &w.sim.home().root.to_string_lossy(),
        None,
    )
    .unwrap_or_else(|_| panic!("scratch source"));
    let inner: Box<dyn Source> = Box::new(car_watcher::join::codex::CodexSource(source));
    w.engine.source = Box::new(Slow(inner, w.clock.clone()));
    w.clock.turn(86401.);
    let before = w.clock.now();
    w.engine.tick().unwrap();
    assert_eq!(w.clock.now(), before);
    let rows = || car_scheduler::Host::records_with(&w.engine, &[SubmissionUnknown]).unwrap();
    assert!(rows().is_empty());
    assert_eq!(
        w.store
            .records_with(&[SubmissionUnknown], None)
            .unwrap()
            .len(),
        2001
    );
    db.execute(
        "UPDATE interruptions SET queue_id=thread_id WHERE interruption_id=?",
        [&id],
    )
    .unwrap();
    assert_eq!(rows().len(), 1);
    w.clock.turn(-1.);
    assert_eq!(rows().len(), 2001);
}

#[test]
fn an_ordinary_night_sends_once_on_the_third_waking_look() {
    ordinary_night(false);
}

#[test]
fn an_ordinary_night_with_words_sends_once_on_the_third_waking_look() {
    ordinary_night(true);
}

fn ordinary_night(worded: bool) {
    let mut w = scratch(if worded { "night-words" } else { "night" });
    let file = w.store.state_dir.join("once-words.json");
    let host = Arc::new(car_control::host::SystemHost::new(""));
    let path = file.to_str().unwrap();
    w.engine.default_home_key = "a".repeat(64);
    w.engine.once_words = Some(Box::new(car_watcher::join::engine::Words::of(
        path.into(),
        host.clone(),
    )));
    let (thread, id) = due(&mut w, world::QUEUED);
    if worded {
        let draft = car_control::oncewords::OnceWords::of(path, &*host);
        assert!(
            draft
                .put(
                    &id,
                    &Value::from("Overnight instructions"),
                    Some(BASE),
                    || Ok::<_, ()>(())
                )
                .unwrap()
        );
    }
    history(&w)
        .execute(
            "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<12000)
        INSERT INTO thread_items(thread_id,turn_id,item_id,rollout_ordinal,item_type,item_json)
        SELECT ?1,'old','item'||i,-i,'agentMessage','{}' FROM n",
            [&thread],
        )
        .unwrap();
    let source = car_codex::source::LocalSource::new(
        Arc::new(car_control::host::PlatformOs),
        &w.sim.home().root.to_string_lossy(),
        None,
    )
    .unwrap_or_else(|_| panic!("scratch source"));
    let inner: Box<dyn Source> = Box::new(car_watcher::join::codex::CodexSource(source));
    w.engine.source = Box::new(Slow(inner, w.clock.clone()));
    w.engine.backend = Box::new(Slow(w.sim.clone(), w.clock.clone()));
    let since = w.clock.now();
    w.clock.turn(7200.);
    w.engine.after_sleep(since, 7200., w.clock.now()).unwrap();
    w.sim.app.store(0, Ordering::SeqCst);
    w.tick(1.);
    assert_eq!(w.state(&thread).0, "waiting_for_app");
    w.sim.app.store(11, Ordering::SeqCst);
    let db = Connection::open(&w.store.path).unwrap();
    db.execute_batch("CREATE TRIGGER busy BEFORE UPDATE ON interruptions WHEN NEW.state='submitting' BEGIN SELECT RAISE(ABORT,'busy'); END").unwrap();
    w.clock.turn(900.);
    w.engine.tick().unwrap();
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    db.execute_batch("DROP TRIGGER busy").unwrap();
    let clock = w.clock.clone();
    w.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            clock.turn(31.)
        }
    });
    w.tick(900.);
    assert_eq!(
        w.sim.sends.load(Ordering::SeqCst),
        1,
        "{:?}",
        w.state(&thread)
    );
    let payload: String = Connection::open(w.sim.home().root.join("queue_1.sqlite"))
        .unwrap()
        .query_row("SELECT payload_json FROM queued_items", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        payload.matches("Overnight instructions").count(),
        usize::from(worded)
    );
    w.tick(60.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
    let row = w.store.get(&id).unwrap().unwrap();
    assert_eq!(row["attempt_count"], Value::from(1));
    assert_eq!(row["recovery_attempts"], Value::from(0));
}
