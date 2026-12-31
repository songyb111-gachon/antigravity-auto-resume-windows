//! In-memory seams for dispatch tests. A claim is written, then the synthetic last look releases
//! it. No backend or route is allowed to start anything.
use car_engine::dispatch::Route;
use car_engine::py::row;
use car_engine::seam::{Claimed, Correlate, Withdrawn};
use car_engine::{Backend, Claim, Engine, Given, LaunchGuard, Register, Row, Source, Store};
use car_machine::{
    json::{Map, Str, Value},
    pyval::Py,
};
use car_policy::{
    classify::{
        clock::{LocalClock, Tm},
        gates::Vector,
    },
    plug::Guarded,
    settings::os::Os,
};
use std::{cell::RefCell, collections::BTreeSet, path::Path, rc::Rc, sync::Arc};

pub fn record() -> Row {
    row(vec![
        (
            "interruption_id",
            Value::from("00000000000000000000000000000000000000000000000000000000000000a1"),
        ),
        ("thread_id", Value::from("fixture-thread")),
        ("state", Value::from("waiting_retry")),
        ("category", Value::from("transient")),
        ("marker", Value::from("[codex-auto-resume:00000000a1]")),
    ])
}
pub type Claims = Rc<RefCell<Vec<bool>>>;
struct Memory {
    current: RefCell<Row>,
    claims: Claims,
}
struct Reader;
struct Transport {
    unloaded: bool,
}
struct Clock;
impl LocalClock for Clock {
    fn localtime(&self, _seconds: f64) -> Py<Tm> {
        panic!("unexpected localtime")
    }
    fn mktime(
        &self,
        _year: i64,
        _mon: i64,
        _mday: i64,
        _hour: i64,
        _min: i64,
        _sec: i64,
    ) -> Py<f64> {
        panic!("unexpected mktime")
    }
}
struct Paths;
impl Os for Paths {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
    fn is_junction(&self, _path: &Path) -> bool {
        false
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        Ok(text.to_vec())
    }
}

pub struct Unloaded;
impl car_policy::plug::Route for Unloaded {
    fn resume(
        &self,
        _thread_id: &str,
        _still_unloaded: Option<&dyn Fn() -> bool>,
        _words: Option<&Str>,
        _client_id: Option<&str>,
    ) -> Value {
        panic!("unexpected route launch")
    }
}

pub fn dispatch(plug: Arc<Guarded>, unloaded: bool) -> (Engine, Claims) {
    let claims = Claims::default();
    let mut engine = Engine::new(
        Box::new(Memory {
            current: RefCell::new(record()),
            claims: claims.clone(),
        }),
        Box::new(Reader),
        Box::new(Transport { unloaded }),
        Given {
            dispatch_lock: None,
            clock: Box::new(|| 1_790_000_000.0),
            log: None,
            options: Map::new(),
            notify: None,
            language: Some("en".into()),
            home_lock: None,
            engine_state: None,
            plug,
            connectivity: None,
            home_key: String::new(),
            open_store: false,
            once_words: None,
            draw: Box::new(|| 0.0),
            local: Box::new(Clock),
            environ: Box::new(|_| None),
            windows_languages: Box::new(Vec::new),
            os: Arc::new(Paths),
        },
    );
    engine.presend_problem_replaced = Some(Box::new(|_, _| {
        Ok(Some((
            "waiting_retry".into(),
            "fixture_refusal".into(),
            1.0,
        )))
    }));
    let route = unloaded.then(|| Route::Plugged {
        route: Box::new(Unloaded),
        words: false,
    });
    engine
        .dispatch(
            &record(),
            &Value::from("fixture-app"),
            &mut Vector::default(),
            &Map::new(),
            route.as_ref(),
            None,
            false,
            false,
        )
        .unwrap();
    (engine, claims)
}

#[allow(unused_variables)]
impl car_scheduler::Store for Memory {
    fn get(&self, interruption_id: &str) -> Py<Option<Row>> {
        Ok(Some(self.current.borrow().clone()))
    }
    fn update(
        &self,
        interruption_id: &str,
        changes: &Row,
        at: Option<f64>,
        event: Option<&str>,
        flags: i64,
    ) -> Py<()> {
        for (key, value) in changes {
            self.current.borrow_mut().insert(key.clone(), value.clone());
        }
        Ok(())
    }
    fn thread_enabled(&self, thread_id: &str) -> Py<bool> {
        Ok(true)
    }
    fn settings(&self) -> Py<Row> {
        Ok(row(vec![("enabled", Value::Bool(true))]))
    }
    fn correlate(
        &self,
        interruption_id: &str,
        recovery_turn_id: &str,
        now: f64,
        options: &Correlate,
    ) -> Py<bool> {
        panic!("unexpected correlate")
    }
    fn release_withdrawn(&self, interruption_id: &str, now: f64, proofs: &Withdrawn) -> Py<bool> {
        panic!("unexpected release_withdrawn")
    }
    fn records_where(
        &self,
        states: &[&str],
        home_key: Option<&str>,
        wanted: &mut dyn FnMut(&Row) -> bool,
    ) -> Py<Vec<Row>> {
        panic!("unexpected records_where")
    }
}

#[allow(unused_variables)]
impl Store for Memory {
    fn record_gates(&self, interruption_id: &str, gates: &Vector, now: f64) -> Py<()> {
        panic!("unexpected record_gates")
    }
    fn record_would_send(
        &self,
        interruption_id: &str,
        gates: &Vector,
        now: f64,
        next_retry_at: f64,
    ) -> Py<bool> {
        panic!("unexpected record_would_send")
    }
    fn submission_guard(
        &self,
        interruption_id: &str,
        body: &mut dyn FnMut(bool) -> Value,
    ) -> Py<Value> {
        panic!("unexpected submission_guard")
    }
    fn recent_claims(&self, thread_id: &str, since: f64) -> Py<Vec<Value>> {
        panic!("unexpected recent_claims")
    }
    fn recent_claim_count(&self, thread_id: &str, since: f64) -> Py<i64> {
        panic!("unexpected recent_claim_count")
    }
    fn others_in_flight(&self, thread_id: &str, exclude: &str) -> Py<i64> {
        panic!("unexpected others_in_flight")
    }
    fn reserve_detailed(&self, interruption_id: &str, now: f64, claim: &Claim) -> Py<Claimed> {
        self.claims.borrow_mut().push(claim.plugged);
        self.current
            .borrow_mut()
            .insert(Str::from("state"), Value::from("submitting"));
        Ok((true, None, None))
    }
    fn release_claim(
        &self,
        interruption_id: &str,
        target: &str,
        reason: &str,
        now: f64,
        next_retry_at: Option<f64>,
    ) -> Py<bool> {
        self.current
            .borrow_mut()
            .insert(Str::from("state"), Value::from(target));
        Ok(true)
    }
    fn claimed_on_thread(&self, thread_id: &str) -> Py<Vec<Row>> {
        panic!("unexpected claimed_on_thread")
    }
    fn chain_parent(
        &self,
        thread_id: &str,
        turn_id: &str,
        owner_id: Option<&str>,
    ) -> Py<Option<Row>> {
        panic!("unexpected chain_parent")
    }
    fn register(&self, detection: &Row, now: f64, options: &Register) -> Py<bool> {
        panic!("unexpected register")
    }
    fn thread_tier(&self, thread_id: &str) -> Py<Value> {
        panic!("unexpected thread_tier")
    }
    fn enrol_conversation(&self, thread_id: &str, tier: &str, now: f64) -> Py<bool> {
        panic!("unexpected enrol_conversation")
    }
    fn hold_changed(&self, interruption_id: &str, task_print: &Value, now: f64) -> Py<bool> {
        panic!("unexpected hold_changed")
    }
    fn hold_waiting(&self, interruption_ids: &[String], hold: &str, now: f64) -> Py<i64> {
        panic!("unexpected hold_waiting")
    }
    fn cancel_waiting(
        &self,
        interruption_ids: &[String],
        now: f64,
        reason: &str,
    ) -> Py<Vec<Value>> {
        panic!("unexpected cancel_waiting")
    }
    fn open_objection_window(&self, interruption_id: &str, until: f64, now: f64) -> Py<bool> {
        panic!("unexpected open_objection_window")
    }
    fn raise_notice(&self, notice_key: &str, thread_id: &str, kind: &str, now: f64) -> Py<bool> {
        panic!("unexpected raise_notice")
    }
    fn watcher_status(&self) -> Py<Option<Row>> {
        panic!("unexpected watcher_status")
    }
    fn usage_checks_asked(&self, now: f64) -> Py<Row> {
        panic!("unexpected usage_checks_asked")
    }
    fn usage_not_checked(&self, interruption_id: &str, now: f64, why: &str) -> Py<()> {
        panic!("unexpected usage_not_checked")
    }
    fn usage_check_taken(&self, interruption_id: &str) -> Py<Value> {
        panic!("unexpected usage_check_taken")
    }
    fn usage_answered(
        &self,
        interruption_id: &str,
        asked: f64,
        now: f64,
        read: &str,
    ) -> Py<Option<Row>> {
        panic!("unexpected usage_answered")
    }
    fn early_check_asked(&self, now: f64) -> Py<bool> {
        panic!("unexpected early_check_asked")
    }
    fn early_check_taken(&self) -> Py<()> {
        panic!("unexpected early_check_taken")
    }
}

#[allow(unused_variables)]
impl car_scheduler::Source for Reader {
    fn marker_rows(&self, thread_id: &str, marker: &str) -> Py<Vec<Map>> {
        panic!("unexpected marker_rows")
    }
    fn queued_rows(&self, thread_id: &str, marker: &str) -> Py<Vec<Map>> {
        panic!("unexpected queued_rows")
    }
    fn queue_row(&self, thread_id: &str, queue_id: &str, marker: &str) -> Py<Map> {
        panic!("unexpected queue_row")
    }
    fn later_turns(
        &self,
        thread_id: &str,
        after_ordinal: &Value,
        after_turn: Option<&str>,
        marker: &str,
    ) -> Py<Vec<Map>> {
        panic!("unexpected later_turns")
    }
    fn foreign_queued(&self, thread_id: &str, marker: &str) -> Py<i64> {
        panic!("unexpected foreign_queued")
    }
}

#[allow(unused_variables)]
impl Source for Reader {
    fn latest(&self, thread_id: &str) -> Py<Option<Map>> {
        Ok(Some(record()))
    }
    fn progress(
        &self,
        thread_id: &str,
        after_ordinal: &Value,
        after_turn: Option<&str>,
    ) -> Py<Map> {
        panic!("unexpected progress")
    }
    fn latest_failures(
        &self,
        since: f64,
        needs_you: &[&str],
        admissible: bool,
        shapes: bool,
    ) -> Py<Vec<Map>> {
        panic!("unexpected latest_failures")
    }
    fn passed_over(&self, since: f64, before: f64, known: &BTreeSet<String>) -> Py<Map> {
        panic!("unexpected passed_over")
    }
    fn reset_hint(&self, thread_id: &str, turn_id: &str) -> Py<Map> {
        panic!("unexpected reset_hint")
    }
    fn failure_snapshot(&self, thread_id: &str, turn_id: &str) -> Py<Map> {
        panic!("unexpected failure_snapshot")
    }
    fn turn_markers(&self, thread_id: &str, turn_id: &str, markers: &[String]) -> Py<Vec<String>> {
        panic!("unexpected turn_markers")
    }
    fn turn_progress(&self, thread_id: &str, turn_id: &str) -> Py<Option<bool>> {
        panic!("unexpected turn_progress")
    }
    fn turn_observation(&self, thread_id: &str, turn_id: &str, marker: &str) -> Py<Map> {
        panic!("unexpected turn_observation")
    }
    fn marker_presence(&self, thread_id: &str, marker: &str) -> Py<Map> {
        panic!("unexpected marker_presence")
    }
    fn projection(&self, thread_id: &str) -> Py<Map> {
        panic!("unexpected projection")
    }
    fn project_key(&self, thread_id: &str) -> Py<Option<String>> {
        panic!("unexpected project_key")
    }
    fn task_facts(&self, thread_id: &str, fingerprint: bool, tokens: bool) -> Py<Map> {
        panic!("unexpected task_facts")
    }
    fn stalled_turns(&self, since: f64, quiet_seconds: f64, now: f64) -> Py<Vec<Map>> {
        panic!("unexpected stalled_turns")
    }
    fn activity(&self, threads: &[String], now: f64, booted: &Value) -> Py<Map> {
        panic!("unexpected activity")
    }
    fn newer_than_engine(
        &self,
        thread_id: &str,
        kinds: &BTreeSet<String>,
        engine_version: &Value,
    ) -> Py<bool> {
        panic!("unexpected newer_than_engine")
    }
    fn taken(
        &self,
        thread_id: &str,
        kinds: &BTreeSet<String>,
        widened: &BTreeSet<String>,
    ) -> Py<bool> {
        panic!("unexpected taken")
    }
    fn set_kinds(&mut self, kinds: &BTreeSet<String>, widened: &BTreeSet<String>) {
        panic!("unexpected set_kinds")
    }
    fn detect(&self, row: &Value) -> Py<Option<Map>> {
        Ok(Some(record()))
    }
    fn admissible(&self, row: &Value) -> Py<Option<Map>> {
        Ok(Some(record()))
    }
    fn needing(&self, row: &Value, kinds: &[&str]) -> Py<Option<Map>> {
        panic!("unexpected needing")
    }
}

#[allow(unused_variables)]
impl Backend for Transport {
    fn app_identity(&self) -> Py<Value> {
        Ok(Value::from("fixture-app"))
    }
    fn loaded(&self, thread_id: &str, app_identity: &Value) -> Py<Value> {
        Ok(Value::from(if self.unloaded {
            "notLoaded"
        } else {
            "loaded"
        }))
    }
    fn usage(&self) -> Py<Value> {
        Ok(Value::Object(row(vec![("available", Value::Bool(true))])))
    }
    fn send(&self, thread_id: &str, prompt: &Str, launch_guard: &dyn LaunchGuard) -> Py<Value> {
        panic!("unexpected send")
    }
    fn delete_queue(&self, thread_id: &str, queue_id: &str) -> Py<Value> {
        panic!("unexpected delete_queue")
    }
}
