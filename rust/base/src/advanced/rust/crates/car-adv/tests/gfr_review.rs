//! Seat GF-R (#70's reproducing review, GOAL-FALLBACK-DESIGN 7 row GF-R): F2, F3, F6, F7 (a)(b)(c) and F8 reproduced from
//! the code, and the reviewer's own findings, each driving car-adv's real `AdvancedPlug` inside car-policy's real
//! `Guarded`, asked by car-scheduler's real watch (P23 through `channel_reason_of`, P14 from every move) over a fake
//! Codex. The world (the fake Codex, the plug's seams, core's store and the engine's tick around P3/P5) is seat GF2's
//! scenario world, copied unchanged so these cases stand on their own; every assertion below is the reviewer's, written
//! from GOAL-FALLBACK-DESIGN 2.3/5.1, not from the seats' tests. A test whose name starts `finding_` fails today: it is
//! the reproduction of a finding in outputs/plans/v0627-rust/REVIEW-gf.md and is `#[ignore]`d so the suite stays green;
//! run it with `--ignored`.
//!
//! Nothing here reaches this PC: no Codex, no registry, no network; the home is a scratch folder and `goaltries.json` a
//! memory the restarts share.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use car_adv::engine::goal;
use car_adv::engine::goal::{GoalSeen, GoalWorld};
use car_adv::engine::goaltry::{self, GoalTries, MemoryFile, Tries, TriesFile};
use car_adv::plug::AdvancedPlug;
use car_adv::runtime::Options;
use car_adv_codex::codex::session::{Channel as Session, SessionError};
use car_adv_machine::vocabulary::{AutoResult, Measurement, OptionKey};
use car_adv_policy::arming::ArmRequest;
use car_adv_policy::assessment::M2bWord;
use car_adv_policy::measured::Table;
use car_adv_policy::registry::{CapabilityDef, Registry};
use car_adv_policy::seam::{Edges, Unavailable};
use car_adv_policy::statement::Catalogs;
use car_machine::json::{Map, NULL, Str, Value};
use car_machine::pyval::Py;
use car_machine::vocab_gen::domain_public::RELEASABLE_WITHDRAWALS;
use car_policy::classify::value::{get, number, text_of};
use car_policy::plug::{Alternative, Answer, Guarded, Point, Sender};
use car_scheduler::watch::{self, channel_reason_of};
use car_scheduler::{Correlate, Host, Row, Source, Store, Withdrawn};

const T0: f64 = 1_788_628_000.0;
const ENGINE: &str = "codex-cli 0.168.0-alpha.2";
const THREAD: &str = "11111111-1111-7111-8111-111111111111";
/// Planted for F15: none of these may reach the file or the journal.
const GOAL_ID: &str = "goal-planted-4c1d9e";
const QUEUE_PREFIX: &str = "00000000-0000-4000-8000-0000000000";
const WORDS: &str = "planted continuation words";

fn lock<T>(held: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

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

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Str(text) => text.as_str().map(str::to_owned),
        _ => None,
    }
}

// ------------------------------------------------------------------------------------------------ the fake Codex

/// Codex as the world sees it: the goals, the queue, the history, the app server's calls.
#[derive(Default)]
struct Codex {
    /// thread -> (goal id, status).
    goals: Mutex<HashMap<String, (String, String)>>,
    /// (queue id, thread, proof).
    queue: Mutex<Vec<(String, String, String)>>,
    /// (proof, history row).
    history: Mutex<Vec<(String, Map)>>,
    /// What the next deletes answer (true: deleted and gone); empty is true.
    deletes: Mutex<Vec<bool>>,
    deleted: AtomicUsize,
    /// Every app-server call: (method, params).
    calls: Mutex<Vec<(String, Value)>>,
    /// Core's own sends (`codex queue`).
    ordinary: AtomicUsize,
    next: AtomicUsize,
    /// The proof the next add carries (the row's marker, set by core before it sends).
    proof: Mutex<String>,
    fresh: Mutex<bool>,
    undetermined: Mutex<bool>,
    /// The client id each queued item (by proof) carries: the goal channel's `clientUserMessageId`, and - where a case
    /// says Codex gives one - core's own `codex queue` item's.
    clients: Mutex<HashMap<String, String>>,
    ordinary_clients: Mutex<bool>,
}

impl Codex {
    fn queue_id(&self) -> String {
        format!(
            "{QUEUE_PREFIX}{:02}",
            self.next.fetch_add(1, Ordering::SeqCst) + 1
        )
    }

    fn goal(&self, status: &str) {
        lock(&self.goals).insert(THREAD.into(), (GOAL_ID.into(), status.into()));
    }

    fn methods(&self) -> Vec<String> {
        lock(&self.calls)
            .iter()
            .map(|(method, _)| method.clone())
            .collect()
    }

    fn adds(&self) -> usize {
        self.methods()
            .iter()
            .filter(|method| *method == goal::ADD)
            .count()
    }

    /// Codex takes the queued item of `proof` and starts its turn (the history row that proves it).
    fn take(&self, proof: &str, turn: bool) {
        lock(&self.queue).retain(|(_, _, held)| held != proof);
        if turn {
            let mut row = row_of(&[
                ("ordinal", Value::from(2_i64)),
                (
                    "turn_id",
                    Value::from("aaaaaaaa-aaaa-7aaa-8aaa-aaaaaaaaaaaa"),
                ),
                ("starts_turn", Value::Bool(true)),
                ("status", Value::from("inProgress")),
            ]);
            if let Some(client) = lock(&self.clients).get(proof) {
                row.insert("client_id".into(), Value::from(client.as_str()));
            }
            lock(&self.history).push((proof.to_owned(), row));
        }
    }
}

/// One app-server session of the goal channel's, over the fake.
struct FakeSession {
    codex: Arc<Codex>,
    pending: Option<(String, Option<Value>)>,
}

impl Session for FakeSession {
    fn enter(&mut self) -> Result<(), SessionError> {
        Ok(())
    }
    fn submit(&mut self, method: &str, params: Option<Value>) -> Result<i64, SessionError> {
        self.pending = Some((method.to_owned(), params));
        Ok(1)
    }
    fn receive(&mut self, _: &str, _: i64, _: Option<&Value>) -> Result<Value, SessionError> {
        let (method, params) = self
            .pending
            .take()
            .ok_or(SessionError::Raised("RuntimeError"))?;
        let params = params.unwrap_or(Value::Null);
        lock(&self.codex.calls).push((method.clone(), params.clone()));
        let thread = text(match &params {
            Value::Object(map) => map.get("threadId").unwrap_or(&NULL),
            _ => &NULL,
        })
        .unwrap_or_default();
        if method == goal::SET {
            if let Some(held) = lock(&self.codex.goals).get_mut(&thread) {
                held.1 = "active".into();
            }
            return Ok(Value::Object(Map::new()));
        }
        if method == goal::ADD {
            let id = self.codex.queue_id();
            let proof = lock(&self.codex.proof).clone();
            if let Some(client) = text(match &params {
                Value::Object(map) => map.get("clientUserMessageId").unwrap_or(&NULL),
                _ => &NULL,
            }) {
                lock(&self.codex.clients).insert(proof.clone(), client);
            }
            lock(&self.codex.queue).push((id.clone(), thread, proof));
            return Ok(Value::Object(row_of(&[("id", Value::from(id.as_str()))])));
        }
        Err(SessionError::Refused)
    }
    fn drain_events(&mut self) -> Vec<Value> {
        Vec::new()
    }
    fn exit(&mut self) {}
}

// ------------------------------------------------------------------------------------------------ the plug's world

/// What the goal code's world reads, as each case sets it.
struct Seams {
    m2b: Mutex<M2bWord>,
    held: Mutex<Option<bool>>,
    engine: Mutex<Option<String>>,
}

/// `goaltries.json` held in one memory that every runtime of a case shares (a restart reads what the last one wrote).
struct SharedFile(Arc<MemoryFile>);

impl TriesFile for SharedFile {
    fn read(&self) -> Option<Value> {
        self.0.read()
    }
    fn write(&self, value: &Value) -> bool {
        self.0.write(value)
    }
    fn present(&self) -> bool {
        self.0.present()
    }
}

struct TestEdges {
    view: Value,
}

impl Edges for TestEdges {
    fn default_view(&self) -> Result<Value, Unavailable> {
        Ok(self.view.clone())
    }
    fn default_live_view(&self) -> Result<Value, Unavailable> {
        Err(Unavailable)
    }
    fn table_for(&self, _: Option<&str>) -> Result<Table, Unavailable> {
        Ok(Table::new())
    }
    fn checked_for(
        &self,
        _: Option<&str>,
    ) -> Result<std::collections::BTreeMap<Measurement, AutoResult>, Unavailable> {
        Ok(Default::default())
    }
    fn sending_points(&self) -> Vec<Point> {
        vec![
            Point::Gates,
            Point::Text,
            Point::Sender,
            Point::Schedule,
            Point::Outcome,
            Point::Delivery,
            Point::Unloaded,
            Point::Admission,
        ]
    }
    fn hook_follow(&self, _: bool) {}
    fn power_tasks_follow(&self, _: bool) {}
    fn account_forget(&self) {}
    fn usage_touched(&self, _: OptionKey) -> Vec<i64> {
        Vec::new()
    }
    fn usage_order_problem(
        &self,
        _: &std::collections::BTreeMap<String, std::collections::BTreeMap<OptionKey, i64>>,
        _: &[i64],
    ) -> (Option<String>, Option<String>) {
        (None, None)
    }
    fn usage_previews(&self, _: f64) -> Vec<(i64, Option<String>)> {
        Vec::new()
    }
    fn wording_problem(&self, _: &Value) -> Option<String> {
        None
    }
    fn wording_limit(&self) -> i64 {
        0
    }
    fn wording_placeholders(&self) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug)]
struct NoLinks;

impl car_config::Links for NoLinks {
    fn is_symlink(&self, _: &std::path::Path) -> bool {
        false
    }
}

struct Counter(Mutex<u64>);

impl car_adv_store::state::seam::Tokens for Counter {
    fn hex(&self, count: usize) -> String {
        let mut held = lock(&self.0);
        *held += 1;
        let width = count * 2;
        let padded = format!("{:0>width$x}", *held);
        padded[padded.len() - width..].to_owned()
    }
}

fn view() -> Value {
    let mut capabilities = Map::new();
    for name in ["not_loaded_recovery", "loaded_state_detection"] {
        capabilities.insert(
            name.into(),
            Value::Object(row_of(&[
                ("state", Value::from("COMPATIBLE")),
                ("reason", Value::from("local_checks_passed")),
            ])),
        );
    }
    Value::Object(row_of(&[
        ("status", Value::from("ok")),
        (
            "engine",
            Value::Object(row_of(&[
                ("found", Value::Bool(true)),
                ("version", Value::from(ENGINE)),
            ])),
        ),
        ("capabilities", Value::Object(capabilities)),
    ]))
}

fn locales() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/codex_auto_resume_advanced/locales")
}

/// A scratch home of the case's own.
fn home(case: &str) -> PathBuf {
    let base =
        std::env::temp_dir().join(format!("car-v0627-gfr-world-{case}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("scratch home");
    base
}

fn paths_of(base: &std::path::Path) -> car_config::Paths {
    let home = base.to_string_lossy().into_owned();
    car_config::Paths::new(
        Some(&home),
        &home,
        &|_| None,
        car_config::Os::here(false, Arc::new(NoLinks)),
    )
    .expect("paths")
}

/// The advanced plug over the case's world, goal_continuation in the registry (on where the home says so).
fn plug(
    base: &std::path::Path,
    codex: &Arc<Codex>,
    seams: &Arc<Seams>,
    file: &Arc<MemoryFile>,
    clock: &Arc<Mutex<f64>>,
) -> AdvancedPlug {
    // goal_continuation, and other_sessions for its tripwire (off unless a case turns it on; never asked here).
    let definitions: Vec<CapabilityDef> = car_adv_policy::registry::definitions()
        .into_iter()
        .filter(|each| each.id == goal::CAPABILITY || each.id == "other_sessions")
        .collect();
    let registry = Arc::new(Registry::new(definitions).expect("registry"));
    let tries = Arc::new(GoalTries::new(Box::new(SharedFile(Arc::clone(file)))));
    let world = {
        let (opening, goals, m2b, held, engine, ticking) = (
            Arc::clone(codex),
            Arc::clone(codex),
            Arc::clone(seams),
            Arc::clone(seams),
            Arc::clone(seams),
            Arc::clone(clock),
        );
        GoalWorld {
            open: Arc::new(Mutex::new(Box::new(move |_: &str| {
                Ok(Box::new(FakeSession {
                    codex: Arc::clone(&opening),
                    pending: None,
                }) as Box<dyn Session>)
            }))),
            goal: Arc::new(move |thread: &Value| {
                let thread = text(thread)?;
                lock(&goals.goals)
                    .get(&thread)
                    .map(|(goal_id, status)| GoalSeen {
                        goal_id: goal_id.clone(),
                        status: status.clone(),
                    })
            }),
            m2b: Arc::new(move || *lock(&m2b.m2b)),
            clock: Arc::new(move || *lock(&ticking)),
            held: Arc::new(move |_: &Value| *lock(&held.held)),
            engine: Arc::new(move || lock(&engine.engine).clone()),
            tries: Some(tries),
        }
    };
    let paths = paths_of(base);
    let clock = Arc::clone(clock);
    let options = move || Options {
        registry: Arc::clone(&registry),
        clock: {
            let clock = Arc::clone(&clock);
            Arc::new(move || *lock(&clock))
        },
        policy: Arc::new(|| Ok(car_adv_policy::policy::none())),
        view: Some(Arc::new(|| Ok(view()))),
        measured: Some(Arc::new(|| Ok(Table::new()))),
        live: None,
        catalogs: Catalogs::new(locales(), Box::new(|| "en".to_owned())),
        edges: Box::new(TestEdges { view: view() }),
        maker: {
            let world = world.clone();
            Arc::new(
                move |definition: &CapabilityDef, paths: &car_config::Paths| {
                    (definition.id == goal::CAPABILITY)
                        .then(|| goal::make_with(paths, world.clone()))
                        .flatten()
                },
            )
        },
        tokens: Arc::new(Counter(Mutex::new(0))),
        log: None,
        auto_check: None,
    };
    AdvancedPlug::new(
        paths,
        Box::new(options),
        Box::new(|| car_config::Os::here(false, Arc::new(NoLinks))),
    )
}

/// goal_continuation turned on (or watched) as a person does it in the Dashboard, every warning confirmed.
fn arm(plug: &AdvancedPlug, capability: &str, state: &str) {
    let answer = plug.runtime().enter(|runtime| {
        let definition = runtime
            .registry
            .get(capability)
            .expect("a capability of the case's registry")
            .clone();
        let warnings = Value::Array(
            runtime
                .arming()
                .warnings(&definition, None)
                .into_iter()
                .map(|word| Value::from(word.as_str()))
                .collect(),
        );
        let generation = runtime
            .state
            .meta()
            .ok()
            .and_then(|meta| meta.get("generation").cloned())
            .unwrap_or(Value::Null);
        runtime
            .arming()
            .arm(&ArmRequest {
                capability: Value::from(capability),
                state: Value::from(state),
                revision: Value::from(definition.revision),
                generation,
                acknowledged_version: Value::from(ENGINE),
                warnings,
                also: Value::Null,
                keep_on: Value::Bool(false),
                actor: Value::from("dashboard"),
            })
            .expect("arm")
    });
    assert_eq!(get_of(&answer, "done"), &Value::Bool(true), "{answer:?}");
}

fn get_of<'a>(value: &'a Value, name: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    match value {
        Value::Object(map) => map.get(name).unwrap_or(&NULL),
        _ => &NULL,
    }
}

// ------------------------------------------------------------------------------------------------ core

/// What the engine answered at P3 and P5 for a waiting row.
#[derive(Debug, PartialEq, Eq)]
enum Sent {
    Held,
    Channel,
    Ordinary,
    NotStarted,
}

struct Core {
    codex: Arc<Codex>,
    rows: Mutex<HashMap<String, Row>>,
    enabled: Mutex<bool>,
    observe: Mutex<bool>,
    released: AtomicUsize,
    plug: Guarded,
    clock: Arc<Mutex<f64>>,
    offset: u64,
    moves: Vec<(String, String)>,
    logs: Vec<(String, Value)>,
    asked: AtomicUsize,
}

impl Store for Core {
    fn get(&self, interruption_id: &str) -> Py<Option<Row>> {
        Ok(lock(&self.rows).get(interruption_id).cloned())
    }
    fn update(&self, key: &str, changes: &Row, _: Option<f64>, _: Option<&str>, _: i64) -> Py<()> {
        if let Some(row) = lock(&self.rows).get_mut(key) {
            merge(row, changes);
        }
        Ok(())
    }
    fn thread_enabled(&self, _: &str) -> Py<bool> {
        Ok(true)
    }
    fn settings(&self) -> Py<Row> {
        Ok(row_of(&[
            ("enabled", Value::Bool(*lock(&self.enabled))),
            ("observe_only", Value::Bool(*lock(&self.observe))),
        ]))
    }
    fn correlate(&self, key: &str, turn: &str, _: f64, options: &Correlate) -> Py<bool> {
        let mut rows = lock(&self.rows);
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
    /// The reference's checks (`store/claims.py` `release_withdrawn`), as car-scheduler's own test holds them, and
    /// car-store's one beta change: a P23 take-back gives up its client id (`release_clears_client_id`).
    fn release_withdrawn(&self, key: &str, now: f64, proofs: &Withdrawn) -> Py<bool> {
        let mut rows = lock(&self.rows);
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
        if car_store::claims::release_clears_client_id(row) {
            row.insert("recovery_client_id".into(), Value::Null);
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
        self.released.fetch_add(1, Ordering::SeqCst);
        Ok(true)
    }
    fn records_where(
        &self,
        states: &[&str],
        _: Option<&str>,
        wanted: &mut dyn FnMut(&Row) -> bool,
    ) -> Py<Vec<Row>> {
        Ok(lock(&self.rows)
            .values()
            .filter(|row| text_of(row, "state").is_some_and(|state| states.contains(&state)))
            .filter(|row| wanted(row))
            .cloned()
            .collect())
    }
}

impl Source for Core {
    fn marker_rows(&self, _: &str, proof: &str) -> Py<Vec<Map>> {
        Ok(lock(&self.codex.history)
            .iter()
            .filter(|(each, _)| each == proof)
            .map(|(_, row)| row.clone())
            .collect())
    }
    fn queued_rows(&self, thread: &str, proof: &str) -> Py<Vec<Map>> {
        Ok(lock(&self.codex.queue)
            .iter()
            .filter(|(_, each, held)| each == thread && held == proof)
            .map(|(id, _, _)| {
                let mut row = row_of(&[("id", Value::from(id.as_str()))]);
                if let Some(client) = lock(&self.codex.clients).get(proof) {
                    row.insert("client_id".into(), Value::from(client.as_str()));
                }
                row
            })
            .collect())
    }
    fn queue_row(&self, _: &str, queue_id: &str, proof: &str) -> Py<Map> {
        let found = lock(&self.codex.queue)
            .iter()
            .find(|(id, _, _)| id == queue_id)
            .map(|(_, _, held)| held == proof);
        Ok(row_of(&[
            ("exists", Value::Bool(found.is_some())),
            ("has_marker", Value::Bool(found == Some(true))),
        ]))
    }
    fn later_turns(&self, _: &str, _: &Value, _: Option<&str>, proof: &str) -> Py<Vec<Map>> {
        // H9-17: include the marker's turn for placement but exclude other records' earlier turns.
        let mut turns: Vec<Map> = lock(&self.codex.history)
            .iter()
            .filter(|(each, _)| each == proof)
            .map(|(_, row)| {
                let mut turn = row.clone();
                turn.insert("kind".into(), Value::from("ours"));
                turn
            })
            .collect();
        if *lock(&self.codex.undetermined) {
            turns.push(row_of(&[("kind", Value::from("undetermined"))]));
        }
        Ok(turns)
    }
    fn foreign_queued(&self, _: &str, _: &str) -> Py<i64> {
        Ok(0)
    }
}

impl Host for Core {
    fn clock(&self) -> f64 {
        *lock(&self.clock)
    }
    fn watch_store(&self) -> &dyn Store {
        self
    }
    fn watch_source(&self) -> &dyn Source {
        self
    }
    fn delete_queue(&self, _: &str, queue_id: &str) -> Py<Value> {
        self.codex.deleted.fetch_add(1, Ordering::SeqCst);
        let done = {
            let mut deletes = lock(&self.codex.deletes);
            if deletes.is_empty() {
                true
            } else {
                deletes.remove(0)
            }
        };
        if done {
            lock(&self.codex.queue).retain(|(id, _, _)| id != queue_id);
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
        None
    }
    fn watch_offset(&mut self) -> &mut u64 {
        &mut self.offset
    }
    fn records(&self, states: &[&str]) -> Py<Vec<Row>> {
        self.records_where(states, None, &mut |_| true)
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
        let now = self.clock();
        let mut changes = row_of(&[
            ("state", Value::from(state)),
            ("last_error", reason.map_or(Value::Null, Value::from)),
            ("next_retry_at", Value::Float(now + delay.unwrap_or(0.0))),
        ]);
        merge(&mut changes, &extra);
        self.update(&key, &changes, None, None, 0)?;
        self.moved(row, state);
        Ok(())
    }
    fn moved(&mut self, row: &Row, state: &str) {
        if text_of(row, "state") != Some(state) {
            self.moves.push((
                state.to_owned(),
                text_of(row, "withdraw_reason")
                    .unwrap_or_default()
                    .to_owned(),
            ));
            self.plug.moved(&Value::Object(row.clone()), state);
        }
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
    fn foreign(&mut self, _: &Row, _: &Map) -> bool {
        false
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
        *lock(&self.codex.fresh)
    }
    fn observing(&self, settings: &Row) -> bool {
        get(settings, "observe_only") == &Value::Bool(true)
    }
    fn waiting_state(&self, _: &Row) -> Py<String> {
        Ok("waiting_reset".to_owned())
    }
    fn for_open_rests(&mut self, _: &Row) -> Py<bool> {
        Ok(false)
    }
    fn channel_reason(&self, row: &Row, now: f64) -> Py<Option<String>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        Ok(channel_reason_of(&self.plug, row, now))
    }
}

/// One case: the fake Codex, the plug's seams and file, core around them.
struct Case {
    base: PathBuf,
    codex: Arc<Codex>,
    seams: Arc<Seams>,
    file: Arc<MemoryFile>,
    clock: Arc<Mutex<f64>>,
    core: Core,
}

impl Case {
    /// goal_continuation on, M2b unsettled on the engine in force, the app holding the conversation, its goal paused by
    /// the usage limit.
    fn new(name: &str) -> Case {
        Case::with(name, "armed", &[])
    }

    fn with(name: &str, state: &str, also: &[&str]) -> Case {
        let base = home(name);
        let codex = Arc::new(Codex::default());
        *lock(&codex.fresh) = true;
        codex.goal("usage_limited");
        let seams = Arc::new(Seams {
            m2b: Mutex::new(M2bWord::Unsettled),
            held: Mutex::new(Some(true)),
            engine: Mutex::new(Some(ENGINE.to_owned())),
        });
        let file = Arc::new(MemoryFile::default());
        let clock = Arc::new(Mutex::new(T0));
        let made = plug(&base, &codex, &seams, &file, &clock);
        if state != "off" {
            arm(&made, goal::CAPABILITY, state);
        }
        for capability in also {
            arm(&made, capability, "armed");
        }
        let core = Core {
            codex: Arc::clone(&codex),
            rows: Mutex::new(HashMap::new()),
            enabled: Mutex::new(true),
            observe: Mutex::new(false),
            released: AtomicUsize::new(0),
            plug: Guarded::new(Box::new(made)),
            clock: Arc::clone(&clock),
            offset: 0,
            moves: Vec::new(),
            logs: Vec::new(),
            asked: AtomicUsize::new(0),
        };
        Case {
            base,
            codex,
            seams,
            file,
            clock,
            core,
        }
    }

    /// The watcher restarted: a new plug over the same home and file; core's rows and Codex stay.
    fn restart(&mut self) {
        let made = plug(
            &self.base,
            &self.codex,
            &self.seams,
            &self.file,
            &self.clock,
        );
        self.core.plug = Guarded::new(Box::new(made));
    }

    fn now(&self) -> f64 {
        *lock(&self.clock)
    }

    fn set(&self, seconds: f64) {
        *lock(&self.clock) = T0 + seconds;
    }

    /// A usage limit of the conversation, waiting for its reset.
    fn interrupted(&self, id: &str) {
        let row = row_of(&[
            ("interruption_id", Value::from(id)),
            ("thread_id", Value::from(THREAD)),
            ("category", Value::from("usage_limit")),
            ("state", Value::from("waiting_reset")),
            ("marker", Value::from(format!("m-{id}-1").as_str())),
            ("ordinal", Value::from(1_i64)),
            ("last_error", Value::Null),
            ("withdraw_reason", Value::Null),
            ("withdraw_failures", Value::from(0_i64)),
            ("cancel_requested", Value::Bool(false)),
            ("attempt_count", Value::from(0_i64)),
        ]);
        lock(&self.core.rows).insert(id.into(), row);
    }

    fn row(&self, id: &str) -> Row {
        lock(&self.core.rows)[id].clone()
    }

    fn state(&self, id: &str) -> String {
        text_of(&self.row(id), "state")
            .unwrap_or_default()
            .to_owned()
    }

    /// The engine's tick for a waiting row at `seconds`: P3's thread_available, then P5, the claim, the send.
    fn tick(&mut self, id: &str, seconds: f64) -> Sent {
        self.set(seconds);
        let record = Value::Object(self.row(id));
        if self
            .core
            .plug
            .gate("thread_available", &record, &Value::Object(Map::new()))
            == Answer::Is(Alternative::Hold)
        {
            return Sent::Held;
        }
        let sender = self.core.plug.sender(&record);
        let attempt = number(get(&self.row(id), "attempt_count")).unwrap_or(0.0) as i64 + 1;
        let marker = format!("m-{id}-{attempt}");
        let before = self.row(id);
        self.core
            .update(
                id,
                &row_of(&[
                    ("state", Value::from("submitting")),
                    ("marker", Value::from(marker.as_str())),
                    ("attempt_count", Value::from(attempt)),
                ]),
                None,
                None,
                0,
            )
            .unwrap();
        self.core.moved(&before, "submitting");
        *lock(&self.codex.proof) = marker.clone();
        let (queue_id, sent) = match sender {
            Sender::Channel { channel, .. } => {
                let told = channel.send(THREAD, &Str::from(WORDS), None, &|| true);
                if text(get_of(&told, "outcome")).as_deref() != Some("accepted") {
                    let before = self.row(id);
                    self.core
                        .update(
                            id,
                            &row_of(&[("state", Value::from("waiting_reset"))]),
                            None,
                            None,
                            0,
                        )
                        .unwrap();
                    self.core.moved(&before, "waiting_reset");
                    return Sent::NotStarted;
                }
                (
                    text(get_of(&told, "queue_id")).unwrap_or_default(),
                    Sent::Channel,
                )
            }
            Sender::Backend => {
                let count = self.codex.ordinary.fetch_add(1, Ordering::SeqCst) + 1;
                if *lock(&self.codex.ordinary_clients) {
                    lock(&self.codex.clients).insert(
                        marker.clone(),
                        format!("cccccccc-cccc-4ccc-8ccc-{count:012}"),
                    );
                }
                let id = self.codex.queue_id();
                lock(&self.codex.queue).push((id.clone(), THREAD.into(), marker));
                (id, Sent::Ordinary)
            }
        };
        let before = self.row(id);
        self.core
            .update(
                id,
                &row_of(&[
                    ("state", Value::from("queued")),
                    ("queue_id", Value::from(queue_id.as_str())),
                    ("submitted_at", Value::Float(self.now())),
                ]),
                None,
                None,
                0,
            )
            .unwrap();
        self.core.moved(&before, "queued");
        sent
    }

    /// A watch pass at `seconds`.
    fn at(&mut self, seconds: f64) -> &mut Case {
        self.set(seconds);
        watch::watch(&mut self.core).expect("the watch pass");
        self
    }

    /// Every watch pass from `from` to `to`, one second apart (core's 1 s look).
    fn every(&mut self, from: f64, to: f64) -> &mut Case {
        let mut at = from;
        while at <= to {
            self.at(at);
            at += 1.0;
        }
        self
    }

    /// The record ends recovered (the engine's outcome after the turn).
    fn recovered(&mut self, id: &str) {
        let row = self.row(id);
        self.core
            .transition(&row, "recovered", None, None, None, Row::new())
            .unwrap();
    }

    fn tries(&self) -> Tries {
        self.file
            .read()
            .map(|value| Tries::read(&value))
            .unwrap_or_default()
    }

    fn counts(&self) -> (i64, i64, i64) {
        self.tries()
            .engines
            .iter()
            .find(|each| each.engine == ENGINE)
            .map_or((0, 0, 0), |each| (each.worked, each.did_not, each.unknown))
    }

    fn phase(&self, id: &str) -> Option<goaltry::Phase> {
        let key = goaltry::key_of(id);
        self.tries()
            .pending
            .iter()
            .find(|each| each.key == key)
            .map(|each| each.phase)
    }

    fn deleted(&self) -> usize {
        self.codex.deleted.load(Ordering::SeqCst)
    }

    fn ordinary(&self) -> usize {
        self.codex.ordinary.load(Ordering::SeqCst)
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

// ------------------------------------------------------------------------------------------------ the reviewer's cases

/// Every byte the case's scratch home and `goaltries.json` hold, as text (lossy, and as UTF-16), for the content checks.
fn everything_written(case: &Case) -> String {
    fn walk(path: &std::path::Path, into: &mut String) {
        if path.is_dir() {
            for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
                walk(&entry.path(), into);
            }
        } else if let Ok(bytes) = std::fs::read(path) {
            into.push_str(&String::from_utf8_lossy(&bytes));
            let wide: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            into.push_str(&String::from_utf16_lossy(&wide));
        }
    }
    let mut all = String::new();
    walk(&case.base, &mut all);
    all.push_str(&lock(&case.file.text).clone().unwrap_or_default());
    all
}

/// The interruption id the content checks plant (distinctive, so a hit is never a coincidence).
const PLANTED: &str = "planted-interruption-7f3a91";

/// F2 (never taken) from the design alone: one add; nothing deleted inside 150 s; the delete at 150 s; core's settle for
/// its 300 s delivery window; the release; P3 not holding (Q3) and P5 deferring, so core's own `codex queue` once; one
/// did_not; nothing planted anywhere in the file, the journal or the state.
#[test]
fn gfr_f2_never_taken_is_taken_back_released_and_sent_once_the_ordinary_way() {
    let mut case = Case::new("f2");
    case.interrupted(PLANTED);
    assert_eq!(case.tick(PLANTED, 0.0), Sent::Channel);
    assert_eq!(case.codex.methods(), [goal::SET, goal::ADD]);
    for second in [1.0, 30.0, 60.0, 120.0, 149.0, 149.9] {
        case.at(second);
        assert_eq!(case.state(PLANTED), "queued", "{second}");
    }
    assert_eq!(case.deleted(), 0);
    case.at(150.0);
    assert_eq!(case.deleted(), 1);
    assert_eq!(case.state(PLANTED), "withdrawn_unconfirmed");
    // Every pass of the settle window: no second delete, no release.
    case.every(151.0, 449.0);
    assert_eq!(case.deleted(), 1);
    assert_eq!(case.state(PLANTED), "withdrawn_unconfirmed");
    case.at(450.0);
    assert_eq!(case.state(PLANTED), "waiting_reset");
    assert_eq!(case.counts(), (0, 1, 0));
    assert_eq!(case.tick(PLANTED, 451.0), Sent::Ordinary);
    assert_eq!(case.ordinary(), 1);
    assert_eq!(case.codex.adds(), 1, "exactly one add in all");
    case.codex.take(&format!("m-{PLANTED}-2"), true);
    case.at(455.0);
    assert_eq!(case.state(PLANTED), "turn_started");
    case.recovered(PLANTED);
    assert_eq!(case.phase(PLANTED), None);
    assert_eq!(case.codex.adds(), 1);
    assert_eq!(case.ordinary(), 1);
    // Content: no conversation id, goal id, queue id, words or interruption id in anything the try wrote.
    let written = everything_written(&case);
    for planted in [THREAD, GOAL_ID, WORDS, PLANTED, QUEUE_PREFIX] {
        assert!(!written.contains(planted), "{planted} was written");
    }
}

/// F3: taken, no turn ever starts - no delete; `submission_unknown` / `no_receipt_do_not_resend` at the delivery window;
/// UNKNOWN; and for 25 hours the row never goes back to a state core sends from.
#[test]
fn gfr_f3_taken_with_no_turn_is_unknown_and_never_sendable_again() {
    let mut case = Case::new("f3");
    case.interrupted("i-1");
    assert_eq!(case.tick("i-1", 0.0), Sent::Channel);
    case.at(1.0);
    case.codex.take("m-i-1-1", false);
    case.every(2.0, 160.0);
    assert_eq!(
        case.deleted(),
        0,
        "gone from the queue: nothing to take back"
    );
    case.at(301.0);
    assert_eq!(case.state("i-1"), "submission_unknown");
    assert_eq!(
        text_of(&case.row("i-1"), "last_error"),
        Some("no_receipt_do_not_resend")
    );
    assert_eq!(case.counts(), (0, 0, 1));
    let mut at = 302.0;
    while at < 25.0 * 3600.0 {
        case.at(at);
        assert_eq!(case.state("i-1"), "submission_unknown", "{at}");
        at += 900.0;
    }
    assert_eq!(case.codex.adds(), 1);
    assert_eq!(case.ordinary(), 0);
    assert_eq!(case.deleted(), 0);
}

/// F6: every delete refused - five, 10 s apart, then `submission_unknown` / `queue_cleanup_unconfirmed`; UNKNOWN; never a
/// send, the item still in Codex's queue for a day.
#[test]
fn gfr_f6_five_refused_deletes_end_unknown_and_never_send() {
    let mut case = Case::new("f6");
    *lock(&case.codex.deletes) = vec![false; 500];
    case.interrupted("i-1");
    assert_eq!(case.tick("i-1", 0.0), Sent::Channel);
    case.every(150.0, 220.0);
    assert_eq!(case.state("i-1"), "submission_unknown");
    assert_eq!(
        text_of(&case.row("i-1"), "last_error"),
        Some("queue_cleanup_unconfirmed")
    );
    assert_eq!(case.deleted(), 5, "five deletes in the first 70 s");
    assert_eq!(case.counts(), (0, 0, 1));
    let mut at = 221.0;
    while at < 25.0 * 3600.0 {
        case.at(at);
        assert!(
            !["waiting_reset", "waiting_retry"].contains(&case.state("i-1").as_str()),
            "{at}"
        );
        at += 600.0;
    }
    assert_eq!(case.codex.adds(), 1);
    assert_eq!(case.ordinary(), 0);
}

/// F7 (a): Codex says deleted but its history was not fresh through the window - `withdraw_unconfirmed`, UNKNOWN, nothing
/// sent. (c): deleted, then the proof shows in history - `dispatched_despite_delete`, WORKED, nothing sent.
#[test]
fn gfr_f7a_and_f7c_unconfirmed_deletes_never_send() {
    let mut stale = Case::new("f7a");
    stale.interrupted("i-1");
    assert_eq!(stale.tick("i-1", 0.0), Sent::Channel);
    stale.at(150.0);
    assert_eq!(stale.state("i-1"), "withdrawn_unconfirmed");
    *lock(&stale.codex.fresh) = false;
    stale.at(450.0);
    assert_eq!(stale.state("i-1"), "submission_unknown");
    assert_eq!(
        text_of(&stale.row("i-1"), "last_error"),
        Some("withdraw_unconfirmed")
    );
    assert_eq!(stale.counts(), (0, 0, 1));
    assert_eq!(stale.ordinary(), 0);

    let mut ran = Case::new("f7c");
    ran.interrupted("i-1");
    assert_eq!(ran.tick("i-1", 0.0), Sent::Channel);
    ran.at(150.0);
    assert_eq!(ran.state("i-1"), "withdrawn_unconfirmed");
    // The delete said deleted, but the turn had started: its row shows in history.
    ran.codex.take("m-i-1-1", true);
    ran.at(160.0);
    assert_eq!(ran.state("i-1"), "turn_started");
    assert!(
        ran.core
            .logs
            .iter()
            .any(|(event, detail)| event == "turn_started"
                && text(detail).as_deref() == Some("dispatched_despite_delete")),
        "{:?}",
        ran.core.logs
    );
    assert_eq!(ran.counts(), (1, 0, 0));
    ran.every(161.0, 700.0);
    assert_eq!(ran.ordinary(), 0);
    assert_eq!(ran.codex.adds(), 1);
}

/// F7 (b) as the design writes it: deleted, the item back in the queue, deleted again, then "as F2 or unknown; none sends
/// twice". The settle window is counted from the FIRST delete (`withdrawn_at`, car-scheduler watch.rs `settle`, as
/// v0.6.26's reconcile.py), so an item back late in the window is released - and core's ordinary continuation sent -
/// seconds after its second delete, not a delivery window after it. A turn that second delete did not stop shows in
/// history after the ordinary continuation was sent: two continuations ran.
#[test]
fn gfr1_f7b_an_item_back_late_is_never_released_after_its_second_delete() {
    let mut case = Case::new("f7b");
    case.interrupted("i-1");
    assert_eq!(case.tick("i-1", 0.0), Sent::Channel);
    case.at(150.0);
    assert_eq!(case.state("i-1"), "withdrawn_unconfirmed");
    assert_eq!(case.deleted(), 1);
    case.every(151.0, 439.0);
    // The item is back in Codex's queue at +440 s (290 s after the first delete), with its own id and proof.
    lock(&case.codex.queue).push((format!("{QUEUE_PREFIX}99"), THREAD.into(), "m-i-1-1".into()));
    case.at(440.0);
    assert_eq!(case.deleted(), 2, "deleted again");
    case.every(441.0, 450.0);
    let at_450 = case.state("i-1");
    let released = at_450 == "waiting_reset";
    // What follows a release: core's ordinary continuation at once, then the turn the second delete did not stop
    // showing in history at +460 s.
    let mut ran = 0;
    if released {
        assert_eq!(case.tick("i-1", 451.0), Sent::Ordinary);
        case.codex.take("m-i-1-1", true);
        case.at(460.0);
        ran = lock(&case.codex.history).len() + case.ordinary();
    }
    assert!(
        !released,
        "{at_450} at +450 s, 10 s after the second delete; then {ran} continuations ran"
    );
}

/// F8: restarts after the add, after NOT_CONFIRMED, inside the settle window and after the release - one add, one
/// ordinary send, one did_not, core's own send never taken back.
#[test]
fn gfr_f8_restarts_keep_one_add_and_one_ordinary_send() {
    let mut case = Case::new("f8");
    case.interrupted("i-1");
    assert_eq!(case.tick("i-1", 0.0), Sent::Channel);
    case.at(10.0);
    case.restart();
    case.at(149.0);
    assert_eq!(case.deleted(), 0);
    case.at(150.0);
    assert_eq!(case.deleted(), 1);
    case.restart();
    case.every(151.0, 300.0);
    case.restart();
    case.every(301.0, 449.0);
    assert_eq!(case.state("i-1"), "withdrawn_unconfirmed");
    case.at(450.0);
    assert_eq!(case.state("i-1"), "waiting_reset");
    assert_eq!(case.phase("i-1"), Some(goaltry::Phase::FellBack));
    case.restart();
    assert_eq!(case.tick("i-1", 451.0), Sent::Ordinary);
    case.every(452.0, 470.0);
    assert_eq!(
        case.deleted(),
        1,
        "core's own send is never taken back by P23"
    );
    case.codex.take("m-i-1-2", true);
    case.at(471.0);
    assert_eq!(case.state("i-1"), "turn_started");
    assert_eq!(case.codex.adds(), 1);
    assert_eq!(case.ordinary(), 1);
    assert_eq!(case.counts(), (0, 1, 0));
}

/// GFR-2: the entry's FELL_BACK never reached the file (the write after the release failed - an antivirus lock, a full
/// disk - or the watcher stopped between the release and that write) and the watcher restarted. On disk the entry is
/// still TAKING_BACK; P5 defers (rightly: core sends the ordinary continuation), but `decide` answers a TAKING_BACK entry
/// NOT_CONFIRMED whatever is queued, so P23 has core take back its OWN ordinary continuation as `channel_not_taken`.
#[test]
fn gfr2_a_lost_fell_back_write_never_takes_back_cores_own_continuation() {
    let mut case = Case::new("lostfb");
    case.interrupted("i-1");
    assert_eq!(case.tick("i-1", 0.0), Sent::Channel);
    case.at(150.0);
    assert_eq!(case.phase("i-1"), Some(goaltry::Phase::TakingBack));
    case.every(151.0, 449.0);
    // The release's write fails: FELL_BACK in this process's memory, TAKING_BACK on disk.
    case.file.refuse.store(true, Ordering::SeqCst);
    case.at(450.0);
    assert_eq!(case.state("i-1"), "waiting_reset");
    // The watcher restarts; the file can be written again.
    case.file.refuse.store(false, Ordering::SeqCst);
    case.restart();
    assert_eq!(case.phase("i-1"), Some(goaltry::Phase::TakingBack));
    assert_eq!(
        case.tick("i-1", 451.0),
        Sent::Ordinary,
        "P5 defers: core sends"
    );
    case.every(452.0, 460.0);
    assert_eq!(
        case.deleted(),
        1,
        "core's own ordinary continuation was taken back (state {}, last_error {:?})",
        case.state("i-1"),
        text_of(&case.row("i-1"), "last_error")
    );
}

/// GFR-3: `pending[]` is capped at 16, the OLDEST dropped (goaltry.rs `Tries::cap`), whatever phase it is in. A usage
/// limit is account-wide: the conversations the app holds are interrupted together and reset together, so 17 tries can
/// start in one tick, and the first try's entry is dropped while its item is still queued.
#[test]
fn gfr3_the_seventeenth_try_is_not_made_and_the_first_entry_in_flight_is_kept() {
    // Fixed (seat GF2): P5 names no try while sixteen are in flight - the seventeenth goes v0.6.26's ordinary way - and
    // the cap never drops a try in flight.
    let mut case = Case::new("cap");
    for index in 0..17 {
        let id = format!("i-{index:02}");
        case.codex.goal("usage_limited");
        case.interrupted(&id);
        let expected = if index < 16 {
            Sent::Channel
        } else {
            Sent::Ordinary
        };
        assert_eq!(case.tick(&id, f64::from(index) * 0.01), expected, "{id}");
    }
    assert_eq!(case.tries().pending.len(), 16);
    // What the first interruption then comes to when Codex does not take it: P23 knows nothing of it (DEFER), so no
    // take-back at 150 s; core's own `expired` at 300 s; `failed` - no continuation at all.
    case.at(150.0);
    let taken_back_first = case.state("i-00") == "withdrawn_unconfirmed";
    case.at(300.0);
    case.at(600.0);
    assert!(
        taken_back_first,
        "i-00 was not taken back at 150 s; it ends {} ({:?}), entry {:?}",
        case.state("i-00"),
        text_of(&case.row("i-00"), "last_error"),
        case.phase("i-00")
    );
}

/// GFR-3 (b): the same cap drops a FELL_BACK entry. With it goes the maintainer's Q3 (no 10-minute P3 hold after a
/// take-back): the goal the try set active makes P3 hold the fallen-back interruption 600 s before core's ordinary
/// continuation goes (2.3: "P5 and P3 DEFER for this interruption").
#[test]
fn gfr3b_a_fell_back_entry_outlives_sixteen_newer_tries_and_is_never_held() {
    let mut case = Case::new("capfb");
    case.interrupted("i-00");
    assert_eq!(case.tick("i-00", 0.0), Sent::Channel);
    case.at(150.0);
    case.every(151.0, 450.0);
    assert_eq!(case.phase("i-00"), Some(goaltry::Phase::FellBack));
    // Sixteen other interruptions are tried before i-00's ordinary continuation leaves.
    for index in 1..=16 {
        let id = format!("i-{index:02}");
        case.codex.goal("usage_limited");
        case.interrupted(&id);
        assert_eq!(
            case.tick(&id, 450.0 + f64::from(index) * 0.01),
            Sent::Channel,
            "{id}"
        );
    }
    // i-00's goal as its own try left it: active.
    case.codex.goal("active");
    let adds = case.codex.adds();
    let sent = case.tick("i-00", 451.0);
    assert_eq!(
        (sent, case.codex.adds(), case.phase("i-00")),
        (Sent::Ordinary, adds, Some(goaltry::Phase::FellBack)),
        "the fallen-back interruption goes the ordinary way at once"
    );
}

/// F11 with a Pause inside the verify window: core's own `paused` takes the try back, its release is E8's VOID (nothing
/// counted, the entry dropped); after the Pause the interruption is v0.6.26's again - P3 holds it while the goal the try
/// set active may carry it on (600 s), then core's ordinary continuation; no second try, nothing sent twice.
#[test]
fn gfr_f11_a_pause_during_verify_is_cores_and_ends_as_v0626_with_the_goal_active() {
    let mut case = Case::new("pause");
    case.interrupted("i-1");
    assert_eq!(case.tick("i-1", 0.0), Sent::Channel);
    *lock(&case.core.enabled) = false;
    case.at(60.0);
    assert_eq!(case.state("i-1"), "withdrawn_unconfirmed");
    assert_eq!(text_of(&case.row("i-1"), "last_error"), Some("paused"));
    case.every(61.0, 360.0);
    assert_eq!(case.state("i-1"), "waiting_reset");
    assert_eq!(case.phase("i-1"), None, "VOID dropped the entry");
    assert_eq!(case.counts(), (0, 0, 0));
    *lock(&case.core.enabled) = true;
    assert_eq!(case.tick("i-1", 400.0), Sent::Held);
    assert_eq!(case.tick("i-1", 1001.0), Sent::Ordinary);
    assert_eq!(case.codex.adds(), 1);
    assert_eq!(case.ordinary(), 1);
}

/// The standard edition's NULL plug and an advanced edition with goal_continuation off never answer P23 and write no
/// tries: core's own send, `expired` at 300 s, `failed`, as v0.6.26.
#[test]
fn gfr_null_and_off_answer_nothing_at_p23_and_end_as_v0626() {
    let row = row_of(&[
        ("interruption_id", Value::from("i-1")),
        ("thread_id", Value::from(THREAD)),
        ("state", Value::from("queued")),
    ]);
    assert_eq!(channel_reason_of(&Guarded::null(), &row, T0), None);

    let mut off = Case::with("off", "off", &[]);
    off.interrupted("i-1");
    assert_eq!(off.tick("i-1", 0.0), Sent::Ordinary);
    off.every(1.0, 299.0);
    assert_eq!(off.deleted(), 0, "nothing taken back at 150 s");
    off.at(300.0);
    off.at(600.0);
    assert_eq!(off.state("i-1"), "failed");
    assert_eq!(off.file.writes.load(Ordering::SeqCst), 0);
    assert_eq!(off.codex.adds(), 0);
}
