//! Queue settlement with synthetic receipts, a real policy adapter and a store
//! that rechecks the release proofs. The watch itself has no send operation.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use car_machine::json::{Map, Str, Value};
use car_machine::pyval::Py;
use car_machine::vocab_gen::domain_public::RELEASABLE_WITHDRAWALS;
use car_policy::classify::value::{get, number, text_of};
use car_policy::plug::{Alternative, Answer, Guarded, Hook, HookFailed, Plug, Point};
use car_scheduler::watch::{self, CHANNEL_NOT_TAKEN, channel_reason_of};
use car_scheduler::{Correlate, Host, Row, Source, Store, Withdrawn};

const T0: f64 = 1_788_628_000.0;
const KEY: &str = "0123456789abcdef0123456789abcdef";
const THREAD: &str = "11111111-1111-7111-8111-111111111111";
const QUEUE_ID: &str = "00000000-0000-4000-8000-000000000001";
const MARKER: &str = "car-marker-1";
const WINDOW: f64 = 150.0;

fn row_of(pairs: &[(&str, Value)]) -> Row {
    let mut row = Row::new();
    for (key, value) in pairs {
        row.insert(Str::from(*key), value.clone());
    }
    row
}

fn merge(row: &mut Row, changes: &Row) {
    for (key, value) in changes {
        row.insert(key.clone(), value.clone());
    }
}

/// The stub plug: wants P23 (or not), and answers NOT_CONFIRMED once `now - submitted_at >= WINDOW` - the design's E3
/// window in its simplest form; what it was handed is kept.
struct Stub {
    wants: bool,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl Plug for Stub {
    fn wants(&self, point: Point) -> Result<bool, HookFailed> {
        Ok(self.wants && point == Point::Verify)
    }
    fn verify(&self, record: &Value) -> Hook<Alternative> {
        self.asked.lock().unwrap().push(record.clone());
        let Value::Object(row) = record else {
            return Err(HookFailed);
        };
        let now = number(get(row, "now")).ok_or(HookFailed)?;
        let at = number(get(row, "submitted_at")).ok_or(HookFailed)?;
        Ok(if now - at >= WINDOW || now < at {
            Answer::Is(Alternative::NotConfirmed)
        } else {
            Answer::Defer
        })
    }
}

#[path = "channel/interleaved.rs"]
mod interleaved;
#[path = "channel/lasting.rs"]
mod lasting;
#[path = "channel/receipts.rs"]
mod receipts;

#[derive(Default)]
struct World {
    duration: Cell<f64>,
    elapsed: Cell<f64>,
    unreadable: Cell<bool>,
    later: RefCell<Vec<Map>>,
    rows: RefCell<HashMap<String, Row>>,
    enabled: Cell<bool>,
    outage: Cell<bool>,
    queue_outage: Cell<bool>,
    log_outage: Cell<bool>,
    /// Codex's queue: (queue id, thread, proof).
    queue: RefCell<Vec<(String, String, String)>>,
    /// Codex's history rows that hold a proof: (proof, row).
    history: RefCell<Vec<(String, Map)>>,
    /// What the next deletes answer (true: deleted and gone); empty is true.
    deletes: RefCell<Vec<bool>>,
    deleted: Cell<usize>,
    writes: Cell<usize>,
    lock: Option<Arc<Mutex<()>>>,
    locked_deletes: Cell<usize>,
    pause_during_delete: Cell<bool>,
    between: Cell<Option<fn(&World)>>,
    fresh: Cell<bool>,
    undetermined: Cell<bool>,
    released: Cell<usize>,
    correlated: RefCell<Vec<(String, Option<String>)>>,
}

impl Store for World {
    fn get(&self, interruption_id: &str) -> Py<Option<Row>> {
        Ok(self.rows.borrow().get(interruption_id).cloned())
    }
    fn update(&self, key: &str, changes: &Row, _: Option<f64>, _: Option<&str>, _: i64) -> Py<()> {
        self.writes.set(self.writes.get() + 1);
        if let Some(row) = self.rows.borrow_mut().get_mut(key) {
            merge(row, changes);
        }
        Ok(())
    }
    fn thread_enabled(&self, _: &str) -> Py<bool> {
        Ok(true)
    }
    fn settings(&self) -> Py<Row> {
        Ok(row_of(&[
            ("enabled", Value::Bool(self.enabled.get())),
            ("observe_only", Value::Bool(false)),
        ]))
    }
    fn correlate(&self, key: &str, turn: &str, _: f64, options: &Correlate) -> Py<bool> {
        self.correlated
            .borrow_mut()
            .push((options.state.clone(), options.extra_event.clone()));
        let mut rows = self.rows.borrow_mut();
        let row = rows.get_mut(key).ok_or("KeyError")?;
        merge(
            row,
            &row_of(&[
                ("state", Value::from(options.state.as_str())),
                ("recovery_turn_id", Value::from(turn)),
            ]),
        );
        Ok(true)
    }
    /// The reference's checks (`store/claims.py` `release_withdrawn`), re-checked here rather than trusted.
    fn release_withdrawn(&self, key: &str, now: f64, proofs: &Withdrawn) -> Py<bool> {
        let mut rows = self.rows.borrow_mut();
        let row = rows.get_mut(key).ok_or("KeyError")?;
        let releasable = text_of(row, "withdraw_reason")
            .is_some_and(|reason| RELEASABLE_WITHDRAWALS.contains(&reason));
        if text_of(row, "state") != Some("withdrawn_unconfirmed")
            || !releasable
            || get(row, "withdraw_deleted") != &Value::Bool(true)
            || now - number(get(row, "withdrawn_at")).unwrap_or(now) < proofs.window
            || proofs.later_turn
            || proofs.marker_rows != 0
            || proofs.row_present
            || !proofs.fresh
        {
            return Ok(false);
        }
        merge(
            row,
            &row_of(&[
                ("state", Value::from(proofs.target.as_str())),
                ("submitted_at", Value::Null),
                ("queue_id", Value::Null),
                ("withdraw_reason", Value::Null),
                ("withdrawn_at", Value::Null),
                ("withdraw_deleted", Value::Bool(false)),
                ("last_error", Value::from("released_after_withdrawal")),
            ]),
        );
        self.released.set(self.released.get() + 1);
        Ok(true)
    }
    fn records_where(
        &self,
        states: &[&str],
        _: Option<&str>,
        wanted: &mut dyn FnMut(&Row) -> bool,
    ) -> Py<Vec<Row>> {
        Ok(self
            .rows
            .borrow()
            .values()
            .filter(|row| text_of(row, "state").is_some_and(|state| states.contains(&state)))
            .filter(|row| wanted(row))
            .cloned()
            .collect())
    }
}

struct Core {
    world: World,
    plug: Guarded,
    now: f64,
    offset: u64,
    pub(crate) watch_failures: std::collections::HashSet<String>,
    moves: Vec<(String, Value)>,
    logs: Vec<(String, Value)>,
    /// How often the watch asked `channel_reason`.
    channel_asked: AtomicUsize,
}

impl Core {
    fn new(plug: Guarded) -> Core {
        let world = World::default();
        world.enabled.set(true);
        world.fresh.set(true);
        Core {
            world,
            plug,
            now: T0,
            offset: 0,
            watch_failures: Default::default(),
            moves: Vec::new(),
            logs: Vec::new(),
            channel_asked: AtomicUsize::new(0),
        }
    }

    fn row(&self) -> Row {
        self.world.rows.borrow()[KEY].clone()
    }

    fn at(&mut self, seconds: f64) -> &mut Core {
        self.now = T0 + seconds;
        watch::watch(self).expect("the watch pass");
        self
    }

    fn state(&self) -> String {
        text_of(&self.row(), "state").unwrap_or_default().to_owned()
    }
}

impl Host for Core {
    fn clock(&self) -> f64 {
        self.now + self.world.elapsed.get()
    }
    fn watch_store(&self) -> &dyn Store {
        &self.world
    }
    fn watch_source(&self) -> &dyn Source {
        &self.world
    }
    fn delete_queue(&self, _: &str, queue_id: &str) -> Py<Value> {
        self.world.during_delete();
        self.world
            .elapsed
            .set(self.world.elapsed.get() + self.world.duration.get());
        self.world.deleted.set(self.world.deleted.get() + 1);
        let mut deletes = self.world.deletes.borrow_mut();
        let done = if deletes.is_empty() {
            true
        } else {
            deletes.remove(0)
        };
        if done {
            self.world
                .queue
                .borrow_mut()
                .retain(|(id, _, _)| id != queue_id);
        }
        Ok(Value::Bool(done))
    }
    fn option(&self, name: &str) -> f64 {
        match name {
            "watch_budget_seconds" => 1e9,
            "unknown_reconcile_window_seconds" => 86_400.0,
            "delivery_timeout_seconds" => 300.0,
            "conservative_poll_seconds" => 900.0,
            "delete_retry_seconds" => 10.0,
            "max_withdraw_attempts" => 5.0,
            other => panic!("no option {other}"),
        }
    }
    fn dispatch_lock(&self) -> Option<Arc<Mutex<()>>> {
        self.world.lock.clone()
    }
    fn watch_failures(&mut self) -> Option<&mut std::collections::HashSet<String>> {
        Some(&mut self.watch_failures)
    }
    fn watch_offset(&mut self) -> &mut u64 {
        &mut self.offset
    }
    fn records(&self, states: &[&str]) -> Py<Vec<Row>> {
        self.world.records_where(states, None, &mut |_| true)
    }
    fn proof(&self, row: &Row) -> String {
        text_of(row, "marker").unwrap_or_default().to_owned()
    }
    fn transition(
        &mut self,
        row: &Row,
        state: &str,
        reason: Option<&str>,
        delay: Option<f64>,
        _: Option<&str>,
        extra: Row,
    ) -> Py<()> {
        let key = text_of(row, "interruption_id")
            .unwrap_or_default()
            .to_owned();
        let mut changes = row_of(&[
            ("state", Value::from(state)),
            ("last_error", reason.map_or(Value::Null, Value::from)),
            (
                "next_retry_at",
                Value::Float(self.clock() + delay.unwrap_or(0.0)),
            ),
        ]);
        merge(&mut changes, &extra);
        if text_of(row, "state") != Some(state) {
            self.moved(row, state);
        }
        self.world.update(&key, &changes, None, None, 0)
    }
    fn moved(&mut self, row: &Row, state: &str) {
        self.moves
            .push((state.to_owned(), get(row, "withdraw_reason").clone()));
    }
    fn log_reconciliation(&mut self, thread: &str, code: &str) -> bool {
        if self.world.log_outage.get() {
            return false;
        }
        self.log(Some(thread), code, Value::Null);
        true
    }
    fn log(&mut self, _: Option<&str>, event: &str, detail: Value) {
        self.logs.push((event.to_owned(), detail));
    }
    fn announce(&mut self, _: &str, _: &Row, _: Row) {}
    fn sighted(&mut self, _: &str) {}
    fn untraced(&mut self, _: &str) {}
    fn traceless(&mut self, _: &Row, _: f64) {}
    fn persons_turns(&mut self, _: &str, turns: Vec<Map>) -> Vec<Map> {
        turns
    }
    fn foreign(&mut self, _: &Row, turn: &Map) -> bool {
        text_of(turn, "kind") == Some("foreign")
    }
    fn valid_interruption(&mut self, _: &Row) -> Py<bool> {
        Ok(true)
    }
    fn loaded(&mut self, _: &str) -> Py<Value> {
        Ok(Value::from("loaded"))
    }
    fn for_open(&self, row: &Row) -> Py<bool> {
        Ok(get(row, "for_open") == &Value::Bool(true))
    }
    fn to_session(&self, row: &Row) -> bool {
        get(row, "to_session") == &Value::Bool(true)
    }
    fn open_reason(&mut self, _: &Row, _: &Value, _: f64) -> Py<Option<String>> {
        Ok(None)
    }
    fn session_reason(&self, _: &Row, _: &Value, _: f64) -> Option<String> {
        None
    }
    fn projection_fresh(&mut self, _: &str) -> Option<bool> {
        Some(true)
    }
    fn projection_now(&mut self, _: &str) -> Option<bool> {
        Some(true)
    }
    fn fresh_throughout(&mut self, _: &str, _: f64) -> bool {
        self.world.fresh.get()
    }
    fn observing(&self, _: &Row) -> bool {
        false
    }
    fn waiting_state(&self, _: &Row) -> Py<String> {
        Ok("waiting_reset".to_owned())
    }
    fn for_open_rests(&mut self, _: &Row) -> Py<bool> {
        Ok(false)
    }
    fn channel_reason(&self, row: &Row, now: f64) -> Py<Option<String>> {
        self.channel_asked.fetch_add(1, Ordering::Relaxed);
        Ok(channel_reason_of(&self.plug, row, now))
    }
}

fn stub(wants: bool) -> (Guarded, Arc<Mutex<Vec<Value>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let plug = Stub {
        wants,
        asked: Arc::clone(&asked),
    };
    (Guarded::new(Box::new(plug)), asked)
}

fn taken_back(core: &Core) {
    let row = core.row();
    assert_eq!(core.state(), "withdrawn_unconfirmed");
    assert_eq!(
        text_of(&row, "withdraw_reason"),
        Some("not_delivered_on_open")
    );
    assert_eq!(text_of(&row, "last_error"), Some(CHANNEL_NOT_TAKEN));
    assert_eq!(get(&row, "withdraw_deleted"), &Value::Bool(true));
    assert_eq!(
        core.moves.first(),
        Some(&(
            "withdrawn_unconfirmed".to_owned(),
            Value::from("not_delivered_on_open")
        ))
    );
    assert!(core.logs.contains(&(
        "withdrawn_unconfirmed".to_owned(),
        Value::from(CHANNEL_NOT_TAKEN)
    )));
}

#[test]
fn f2_not_taken_is_taken_back_and_released_once_nothing_ran() {
    let (plug, asked) = stub(true);
    let mut core = Core::new(plug);
    core.queued(&[]);
    core.at(1.0).at(60.0).at(149.0);
    assert_eq!(core.state(), "queued");
    assert_eq!(core.world.deleted.get(), 0);
    core.at(150.0);
    assert_eq!(core.world.deleted.get(), 1);
    taken_back(&core);
    // The plug was handed core's row with core's clock beside it.
    let last = asked.lock().unwrap().last().cloned().unwrap();
    let last = last.into_object().unwrap();
    assert_eq!(get(&last, "now"), &Value::Float(T0 + 150.0));
    assert_eq!(text_of(&last, "interruption_id"), Some(KEY));
    // The settle window: nothing is decided before 300 s with fresh history.
    core.at(151.0).at(449.0);
    assert_eq!(core.state(), "withdrawn_unconfirmed");
    assert_eq!(core.world.released.get(), 0);
    core.at(450.0);
    assert_eq!(core.state(), "waiting_reset");
    assert_eq!(core.world.released.get(), 1);
    let released = "released_after_withdrawal";
    assert_eq!(text_of(&core.row(), "last_error"), Some(released));
    assert!(
        core.logs
            .contains(&(released.to_owned(), Value::from("not_delivered_on_open")))
    );
    assert_eq!(core.world.deleted.get(), 1);
    // A second interruption tries again: P23 holds no memory of its own (Q1), core asks it every pass.
    core.world.rows.borrow_mut().clear();
    core.moves.clear();
    core.logs.clear();
    core.queued(&[("submitted_at", Value::Float(T0 + 1000.0))]);
    core.at(1149.0);
    assert_eq!(core.state(), "queued");
    core.at(1150.0);
    taken_back(&core);
    assert_eq!(core.world.deleted.get(), 2);
}

#[test]
fn f6_a_delete_that_fails_ends_unknown_after_five_and_is_never_released() {
    let (plug, _) = stub(true);
    let mut core = Core::new(plug);
    core.queued(&[]);
    *core.world.deletes.borrow_mut() = vec![false; 50];
    core.at(150.0);
    assert_eq!(core.world.deleted.get(), 1);
    assert_eq!(core.state(), "queued");
    // Paced: no delete again before 10 s.
    core.at(155.0);
    assert_eq!(core.world.deleted.get(), 1);
    for (index, at) in [160.0, 170.0, 180.0, 190.0].into_iter().enumerate() {
        core.at(at);
        assert_eq!(core.world.deleted.get(), index + 2);
    }
    assert_eq!(core.state(), "submission_unknown");
    assert_eq!(
        text_of(&core.row(), "last_error"),
        Some("queue_cleanup_unconfirmed")
    );
    for at in [200.0, 500.0, 3_600.0, 86_000.0] {
        core.at(at);
        assert_eq!(core.state(), "submission_unknown");
    }
    assert_eq!(core.world.released.get(), 0);
}

#[test]
fn f7a_deleted_but_history_stale_ends_unknown() {
    let (plug, _) = stub(true);
    let mut core = Core::new(plug);
    core.queued(&[]);
    core.at(150.0);
    taken_back(&core);
    core.world.fresh.set(false);
    core.at(450.0);
    assert_eq!(core.state(), "submission_unknown");
    assert_eq!(
        text_of(&core.row(), "last_error"),
        Some("withdraw_unconfirmed")
    );
    assert_eq!(core.world.released.get(), 0);
}

#[test]
fn f7b_deleted_then_back_in_the_queue_is_deleted_again_and_ends_unknown() {
    // REVIEW-gf GFR-1 (seat GF2): the settle window counts from the first delete, so a P23 take-back whose item came
    // back is never released - deleted again, unknown, never sent again.
    let (plug, _) = stub(true);
    let mut core = Core::new(plug);
    core.queued(&[]);
    core.at(150.0);
    taken_back(&core);
    core.world
        .queue
        .borrow_mut()
        .push((QUEUE_ID.into(), THREAD.into(), MARKER.into()));
    core.at(440.0);
    assert_eq!(core.world.deleted.get(), 2);
    assert_eq!(core.state(), "submission_unknown");
    assert_eq!(
        text_of(&core.row(), "last_error"),
        Some("withdraw_unconfirmed")
    );
    for at in [450.0, 900.0, 86_000.0] {
        core.at(at);
        assert_eq!(core.state(), "submission_unknown");
    }
    assert_eq!(core.world.released.get(), 0);
}

use receipts::withdrawn;

/// DECISIONS.md "GFR-1's rule goes core-wide (maintainer, 2026-12-02 ~04:10)": every family of withdrawal - the releasable ones
/// (a Pause, Observe only, a window ended, queue_for_open's / other_sessions' not_delivered_on_open, the Goal try's
/// channel_not_taken) and the settled ones (cancel, superseded, expired) - whose item comes back is deleted again and
/// ends `submission_unknown` / `withdraw_unconfirmed`, never released, never sent again (v0.6.26 kept the window from
/// the first delete and released a releasable one at +310 s: the intended difference GFR1-returned-item-unknown).
#[test]
fn every_withdrawal_whose_item_comes_back_ends_unknown() {
    for (reason, shown) in [
        ("paused", "paused"),
        ("observe_only", "observe_only"),
        ("window_ended", "window_ended"),
        ("not_delivered_on_open", "not_delivered_on_open"),
        ("not_delivered_on_open", CHANNEL_NOT_TAKEN),
        ("cancel", "cancel"),
        ("superseded", "superseded"),
        ("expired", "expired"),
    ] {
        let mut core = withdrawn(reason, shown, true);
        assert_eq!(core.world.deleted.get(), 1, "{reason}: deleted again");
        assert_eq!(core.state(), "submission_unknown", "{reason}");
        assert_eq!(
            text_of(&core.row(), "last_error"),
            Some("withdraw_unconfirmed"),
            "{reason}"
        );
        for at in [310.0, 900.0, 86_000.0] {
            core.at(at);
            assert_eq!(core.state(), "submission_unknown", "{reason} at {at}");
        }
        assert_eq!(core.world.released.get(), 0, "{reason}");
    }
}

/// ... and a row whose item does NOT come back settles exactly as v0.6.26: a releasable one released 300 s after its
/// delete, a settled one to its own state.
#[test]
fn a_withdrawal_whose_item_does_not_come_back_settles_as_v0626() {
    for (reason, shown, target) in [
        ("paused", "paused", "waiting_reset"),
        ("observe_only", "observe_only", "waiting_reset"),
        ("window_ended", "window_ended", "waiting_reset"),
        (
            "not_delivered_on_open",
            "not_delivered_on_open",
            "waiting_reset",
        ),
        ("not_delivered_on_open", CHANNEL_NOT_TAKEN, "waiting_reset"),
        ("cancel", "cancel", "cancelled"),
        ("superseded", "superseded", "superseded"),
        ("expired", "expired", "failed"),
    ] {
        let mut core = withdrawn(reason, shown, false);
        assert_eq!(core.world.deleted.get(), 0, "{reason}");
        core.at(309.0);
        assert_eq!(
            core.state(),
            "withdrawn_unconfirmed",
            "{reason} inside the window"
        );
        core.at(310.0);
        assert_eq!(core.state(), target, "{reason}");
        let releasable = target == "waiting_reset";
        assert_eq!(
            core.world.released.get(),
            usize::from(releasable),
            "{reason}"
        );
    }
}

#[test]
fn f7c_deleted_but_it_ran_is_the_turn_started_despite_the_delete() {
    let (plug, _) = stub(true);
    let mut core = Core::new(plug);
    core.queued(&[]);
    core.at(150.0);
    taken_back(&core);
    let turn = row_of(&[
        ("ordinal", Value::from(2_i64)),
        (
            "turn_id",
            Value::from("aaaaaaaa-aaaa-7aaa-8aaa-aaaaaaaaaaaa"),
        ),
        ("starts_turn", Value::Bool(true)),
        ("status", Value::from("inProgress")),
    ]);
    core.world.later.borrow_mut().push(turn.clone());
    core.world.history.borrow_mut().push((MARKER.into(), turn));
    core.at(160.0);
    assert_eq!(core.state(), "turn_started");
    assert_eq!(
        core.world.correlated.borrow().as_slice(),
        &[(
            "turn_started".to_owned(),
            Some("dispatched_despite_delete".to_owned())
        )]
    );
    assert!(core.moves.iter().any(|(state, _)| state == "turn_started"));
    core.at(450.0);
    assert_eq!(core.world.released.get(), 0);
}

#[test]
fn null_and_a_plug_that_does_not_want_p23_leave_core_as_v0626() {
    for plug in [Guarded::null(), stub(false).0] {
        let mut core = Core::new(plug);
        core.queued(&[]);
        core.at(150.0).at(299.0);
        assert_eq!(core.state(), "queued");
        assert_eq!(core.world.deleted.get(), 0);
        core.at(300.0);
        assert_eq!(core.state(), "withdrawn_unconfirmed");
        assert_eq!(text_of(&core.row(), "withdraw_reason"), Some("expired"));
        assert_eq!(text_of(&core.row(), "last_error"), Some("expired"));
        core.at(600.0);
        assert_eq!(core.state(), "failed");
        assert_eq!(core.world.released.get(), 0);
    }
    let (plug, asked) = stub(false);
    let mut core = Core::new(plug);
    core.queued(&[]);
    core.at(150.0);
    assert!(asked.lock().unwrap().is_empty());
}

#[test]
fn p23_is_not_asked_for_a_for_open_or_to_session_row() {
    for flag in ["for_open", "to_session"] {
        let (plug, asked) = stub(true);
        let mut core = Core::new(plug);
        core.queued(&[(flag, Value::Bool(true))]);
        core.at(150.0).at(200.0);
        assert_eq!(core.channel_asked.load(Ordering::Relaxed), 0, "{flag}");
        assert!(asked.lock().unwrap().is_empty());
        assert_eq!(core.state(), "queued");
        assert_eq!(core.world.deleted.get(), 0);
    }
}

#[test]
fn core_reasons_win_and_an_undetermined_turn_holds_the_take_back() {
    // Pause is asked first: its own reason, never the channel's.
    let (plug, asked) = stub(true);
    let mut core = Core::new(plug);
    core.queued(&[]);
    core.world.enabled.set(false);
    core.at(150.0);
    assert_eq!(text_of(&core.row(), "withdraw_reason"), Some("paused"));
    assert!(asked.lock().unwrap().is_empty());
    // A running turn that has not recorded who started it holds the take-back, as for queue_for_open's.
    let (plug, _) = stub(true);
    let mut core = Core::new(plug);
    core.queued(&[]);
    core.world.undetermined.set(true);
    core.at(150.0).at(200.0);
    assert_eq!(core.state(), "queued");
    assert_eq!(core.world.deleted.get(), 0);
    core.world.undetermined.set(false);
    core.at(201.0);
    taken_back(&core);
}
