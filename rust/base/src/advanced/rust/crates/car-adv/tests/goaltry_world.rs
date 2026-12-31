//! #70's Goal try, verify and fall back end to end (v0.6.27 beta, seat GF2; GOAL-FALLBACK-DESIGN 5.1 F1-F16): the
//! scenario world.
//!
//! car-adv's real plug (`AdvancedPlug`, its runtime, the arming and the journal in a scratch home, goal_continuation on)
//! inside car-policy's real `Guarded`, asked by car-scheduler's real watch - P23 through `channel_reason_of`, P14 from
//! every move the watch makes - over a fake Codex: a goals database, an app server whose `thread/goal/set` and
//! `thread/queue/add` act on it, Codex's queue and history, the deletes each case scripts. What the engine's tick would
//! do around them is done here step by step in the engine's order: P3 (thread_available), P5, the claim's `submitting`,
//! the channel's send or core's own `codex queue` (counted), the row `queued` with its proof. Nothing here reaches this
//! PC: no Codex, no registry, no network; the home is a scratch folder and `goaltries.json` a memory the restarts share.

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
    /// Turns Codex's own goal runtime started after the failed one (no user message; seat goalback, L2's finding A):
    /// core's history shows each as someone else's later turn, and the interruption is no longer the latest failure.
    goal_turns: AtomicUsize,
    pause_on_set: Mutex<Option<Arc<Mutex<bool>>>>,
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

    fn status(&self) -> String {
        lock(&self.goals)
            .get(THREAD)
            .map(|(_, status)| status.clone())
            .unwrap_or_default()
    }

    fn methods(&self) -> Vec<String> {
        lock(&self.calls)
            .iter()
            .map(|(method, _)| method.clone())
            .collect()
    }

    /// Codex's goal runtime runs one turn by itself (the goal the try set active, carried on with no user message).
    fn goal_ran(&self) {
        self.goal_turns.fetch_add(1, Ordering::SeqCst);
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
            if let Some(enabled) = lock(&self.codex.pause_on_set).take() {
                *lock(&enabled) = false;
            }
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
        std::env::temp_dir().join(format!("car-v0627-gf2-world-{case}-{}", std::process::id()));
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
        .filter(|each| {
            matches!(
                each.id.as_str(),
                goal::CAPABILITY | "other_sessions" | "queue_for_open"
            )
        })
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
                    if definition.id == "other_sessions" {
                        return car_adv::engine::sessions::make(paths);
                    }
                    if definition.id == "queue_for_open" {
                        return car_adv::engine::foropen::make(paths);
                    }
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
    /// Not sent: no longer the conversation's latest failure (car-engine's dispatch, `later_turn_exists`).
    Superseded,
}

struct Core {
    codex: Arc<Codex>,
    rows: Mutex<HashMap<String, Row>>,
    enabled: Arc<Mutex<bool>>,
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
        // The goal's own turns, as car-codex's `later_turn` reads a finished turn without a user item: foreign.
        for index in 0..self.codex.goal_turns.load(Ordering::SeqCst) {
            turns.push(row_of(&[
                ("kind", Value::from("foreign")),
                ("reason", Value::from("turn_without_user_item")),
                ("ordinal", Value::from(3 + index as i64)),
                ("status", Value::from("completed")),
            ]));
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
    /// car-engine's `foreign` (compaction.rs): a later turn of kind foreign (no compaction in this world).
    fn foreign(&mut self, _: &Row, turn: &Map) -> bool {
        text_of(turn, "kind") == Some("foreign")
    }
    /// car-engine's `valid_interruption`: the record is still the conversation's latest failure - not once a goal turn
    /// ran after it.
    fn valid_interruption(&mut self, _: &Row) -> Py<bool> {
        Ok(self.codex.goal_turns.load(Ordering::SeqCst) == 0)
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
            enabled: Arc::new(Mutex::new(true)),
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
        // car-engine's dispatch (dispatch.rs, `valid_interruption` then `supersede_reason`) before anything is claimed:
        // a later turn of someone else's - the goal's own, here - ends the record, nothing sent.
        if !self.core.valid_interruption(&self.row(id)).unwrap() {
            let row = self.row(id);
            self.core
                .transition(
                    &row,
                    "superseded_by_user",
                    Some("later_turn_exists"),
                    None,
                    None,
                    Row::new(),
                )
                .unwrap();
            return Sent::Superseded;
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
                let told = channel.send(THREAD, &Str::from(WORDS), None, &|| {
                    *lock(&self.core.enabled)
                });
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

/// F2's whole path for interruption `id` from `start`: tried, not taken, taken back at 150 s, released after the settle
/// window, the ordinary continuation sent once.
fn not_taken(case: &mut Case, id: &str, start: f64) {
    case.interrupted(id);
    assert_eq!(case.tick(id, start), Sent::Channel);
    assert_eq!(case.phase(id), Some(goaltry::Phase::Sent));
    let deleted = case.deleted();
    case.at(start + 1.0).at(start + 60.0).at(start + 149.0);
    assert_eq!(case.state(id), "queued");
    assert_eq!(case.deleted(), deleted, "nothing deleted inside the window");
    case.at(start + 150.0);
    assert_eq!(case.deleted(), deleted + 1, "the delete at the window");
    assert_eq!(case.state(id), "withdrawn_unconfirmed");
    assert_eq!(
        text_of(&case.row(id), "withdraw_reason"),
        Some("not_delivered_on_open")
    );
    assert_eq!(
        text_of(&case.row(id), "last_error"),
        Some("channel_not_taken")
    );
    assert_eq!(case.phase(id), Some(goaltry::Phase::TakingBack));
    case.at(start + 449.0);
    assert_eq!(case.state(id), "withdrawn_unconfirmed");
    case.at(start + 450.0);
    assert_eq!(case.state(id), "waiting_reset");
    assert_eq!(case.phase(id), Some(goaltry::Phase::FellBack));
    // No P3 hold (the maintainer's Q3) though the goal is active now; P5 defers; core's own send, once.
    assert_eq!(case.codex.status(), "active");
    let ordinary = case.ordinary();
    assert_eq!(case.tick(id, start + 451.0), Sent::Ordinary);
    assert_eq!(case.ordinary(), ordinary + 1);
}

// ------------------------------------------------------------------------------------------------ 5.1

#[test]
fn f1_taken_in_time_worked_and_the_next_interruption_tries_again() {
    let mut case = Case::new("f1");
    case.interrupted("i-1");
    assert_eq!(case.tick("i-1", 0.0), Sent::Channel);
    assert_eq!(case.codex.methods(), [goal::SET, goal::ADD]);
    case.at(1.0);
    case.codex.take("m-i-1-1", false);
    case.at(5.0);
    case.codex.take("m-i-1-1", true);
    case.at(8.0);
    assert_eq!(case.state("i-1"), "turn_started");
    case.every(9.0, 400.0);
    assert_eq!(case.deleted(), 0);
    assert_eq!(case.counts(), (1, 0, 0));
    assert_eq!(case.phase("i-1"), None);
    assert_eq!(case.ordinary(), 0);
    // The next interruption tries again.
    case.codex.goal("usage_limited");
    case.interrupted("i-2");
    assert_eq!(case.tick("i-2", 1000.0), Sent::Channel);
    assert_eq!(case.codex.adds(), 2);
}

#[test]
fn f2_and_f2c_never_taken_falls_back_every_time_and_counts_each_did_not() {
    let mut case = Case::new("f2");
    for (index, start) in [0.0, 1_000.0, 2_000.0, 3_000.0, 4_000.0]
        .into_iter()
        .enumerate()
    {
        let id = format!("i-{index}");
        case.codex.goal("usage_limited");
        not_taken(&mut case, &id, start);
        assert_eq!(case.counts(), (0, index as i64 + 1, 0));
        assert_eq!(case.codex.adds(), index + 1, "one add per interruption");
        // The ordinary continuation runs; the record ends; the entry goes.
        case.codex.take(&format!("m-{id}-2"), true);
        case.at(start + 460.0);
        assert_eq!(case.state(&id), "turn_started");
        assert_eq!(case.phase(&id), Some(goaltry::Phase::FellBack));
        case.recovered(&id);
        assert_eq!(case.phase(&id), None);
    }
    assert_eq!(case.deleted(), 5);
    assert_eq!(case.ordinary(), 5);
    assert_eq!(case.core.released.load(Ordering::SeqCst), 5);
    // A measured PASS ends the tries at once: v0.6.26's channel, no entry.
    *lock(&case.seams.m2b) = M2bWord::Pass;
    case.codex.goal("usage_limited");
    case.interrupted("i-pass");
    assert_eq!(case.tick("i-pass", 9_000.0), Sent::Channel);
    assert_eq!(case.phase("i-pass"), None);
    // And so does a FAIL: v0.6.26's DEFER.
    *lock(&case.seams.m2b) = M2bWord::Fail;
    case.codex.goal("usage_limited");
    case.interrupted("i-fail");
    assert_eq!(case.tick("i-fail", 9_100.0), Sent::Ordinary);
}

#[test]
fn f2b_the_window_is_150_seconds() {
    // Taken at +149 s: no delete, worked.
    let mut case = Case::new("f2b-a");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.every(1.0, 148.0);
    case.codex.take("m-i-1", true);
    case.at(149.0).at(150.0).at(151.0);
    assert_eq!(case.state("i"), "turn_started");
    assert_eq!(case.deleted(), 0);
    assert_eq!(case.counts(), (1, 0, 0));
    // Still queued at +60 s: nothing yet; at +150 s: taken back.
    let mut case = Case::new("f2b-b");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.at(60.0).at(61.0).at(149.9);
    assert_eq!(case.deleted(), 0);
    assert_eq!(case.state("i"), "queued");
    case.at(150.0);
    assert_eq!(case.deleted(), 1);
    assert_eq!(case.state("i"), "withdrawn_unconfirmed");
}

#[test]
fn f3_and_f14_taken_with_no_turn_ends_unknown_and_is_never_sent_again() {
    let mut case = Case::new("f3");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.at(1.0);
    case.codex.take("m-i-1", false);
    case.every(2.0, 320.0);
    assert_eq!(case.deleted(), 0);
    assert_eq!(case.state("i"), "submission_unknown");
    assert_eq!(case.counts(), (0, 0, 1));
    assert_eq!(case.phase("i"), None);
    for at in [400.0, 3_600.0, 86_000.0, 90_000.0] {
        case.at(at);
        assert_eq!(case.state("i"), "submission_unknown");
    }
    assert_eq!(case.codex.adds(), 1);
    assert_eq!(case.ordinary(), 0);
    assert_eq!(case.deleted(), 0);
}

#[test]
fn f4_a_goal_ended_while_queued_is_taken_back_at_once_and_counts_nothing() {
    for status in ["complete", "paused"] {
        let mut case = Case::new(&format!("f4-{status}"));
        case.interrupted("i");
        case.tick("i", 0.0);
        case.at(1.0).at(2.0);
        assert_eq!(case.deleted(), 0);
        case.codex.goal(status);
        case.at(3.0);
        assert_eq!(case.deleted(), 1, "{status}");
        assert_eq!(case.state("i"), "withdrawn_unconfirmed");
        case.at(303.0);
        assert_eq!(case.state("i"), "waiting_reset");
        assert_eq!(case.phase("i"), Some(goaltry::Phase::FellBack));
        assert_eq!(case.counts(), (0, 0, 0), "VOID: {status}");
        assert_eq!(case.tick("i", 304.0), Sent::Ordinary);
    }
    // Cleared: no goal at all is read as one that cannot be read - the window decides.
    let mut case = Case::new("f4-cleared");
    case.interrupted("i");
    case.tick("i", 0.0);
    lock(&case.codex.goals).clear();
    case.at(3.0).at(149.0);
    assert_eq!(case.deleted(), 0);
    case.at(150.0);
    assert_eq!(case.deleted(), 1);
}

#[test]
fn f4b_a_goal_ended_after_the_turn_started_did_not_and_nothing_more_is_sent() {
    let mut case = Case::new("f4b");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.codex.goal("paused");
    case.codex.take("m-i-1", true);
    // The turn started before the watch looked again: no take-back.
    lock(&case.codex.goals).insert(THREAD.into(), (GOAL_ID.into(), "active".into()));
    case.at(1.0);
    assert_eq!(case.state("i"), "turn_started");
    // The goal is ended once the turn runs: what P14 reads at turn_started decides. Here it was active: worked.
    assert_eq!(case.counts(), (1, 0, 0));
    let mut case = Case::new("f4b-ended");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.codex.take("m-i-1", true);
    case.codex.goal("paused");
    // The goal pauses between the add and the pass that finds the turn: P23 is not asked (the item left the queue).
    case.at(1.0);
    assert_eq!(case.state("i"), "turn_started");
    assert_eq!(case.counts(), (0, 1, 0));
    case.every(2.0, 600.0);
    assert_eq!(case.deleted(), 0);
    assert_eq!(case.codex.adds(), 1);
    assert_eq!(case.ordinary(), 0);
}

#[test]
fn f5_a_goal_replaced_while_queued_is_taken_back_and_neither_id_is_kept() {
    let mut case = Case::new("f5");
    case.interrupted("i");
    case.tick("i", 0.0);
    lock(&case.codex.goals).insert(
        THREAD.into(),
        ("goal-planted-other-5b2".into(), "active".into()),
    );
    case.at(1.0);
    assert_eq!(case.deleted(), 1);
    assert_eq!(case.phase("i"), Some(goaltry::Phase::TakingBack));
    let text = lock(&case.file.text).clone().unwrap_or_default();
    assert!(!text.contains("goal-planted"), "{text}");
    case.at(301.0);
    assert_eq!(case.state("i"), "waiting_reset");
    assert_eq!(case.counts(), (0, 0, 0));
}

#[test]
fn f6_a_delete_that_fails_ends_unknown_after_five_and_never_sends() {
    let mut case = Case::new("f6");
    case.interrupted("i");
    case.tick("i", 0.0);
    *lock(&case.codex.deletes) = vec![false; 50];
    case.at(150.0);
    assert_eq!(case.deleted(), 1);
    case.at(155.0);
    assert_eq!(case.deleted(), 1);
    for at in [160.0, 170.0, 180.0, 190.0] {
        case.at(at);
    }
    assert_eq!(case.deleted(), 5);
    assert_eq!(case.state("i"), "submission_unknown");
    assert_eq!(
        text_of(&case.row("i"), "last_error"),
        Some("queue_cleanup_unconfirmed")
    );
    assert_eq!(case.counts(), (0, 0, 1));
    for at in [500.0, 3_600.0, 86_000.0] {
        case.at(at);
    }
    assert_eq!(case.state("i"), "submission_unknown");
    assert_eq!(case.ordinary(), 0);
    assert_eq!(case.core.released.load(Ordering::SeqCst), 0);
}

#[test]
fn f7_deletes_that_are_not_confirmed_never_send_twice() {
    // (a) deleted, but history stale: unknown.
    let mut case = Case::new("f7a");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.at(150.0);
    *lock(&case.codex.fresh) = false;
    case.at(450.0);
    assert_eq!(case.state("i"), "submission_unknown");
    assert_eq!(
        text_of(&case.row("i"), "last_error"),
        Some("withdraw_unconfirmed")
    );
    assert_eq!(case.counts(), (0, 0, 1));
    assert_eq!(case.ordinary(), 0);
    // (b) deleted, then back in the queue: deleted again, and - an item that came back after Codex said deleted - unknown,
    // never released, never sent again (REVIEW-gf GFR-1: the window would count from the first delete).
    let mut case = Case::new("f7b");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.at(150.0);
    let queue_id = text_of(&case.row("i"), "queue_id").unwrap().to_owned();
    lock(&case.codex.queue).push((queue_id, THREAD.into(), "m-i-1".into()));
    case.at(200.0);
    assert_eq!(case.deleted(), 2);
    assert_eq!(case.state("i"), "submission_unknown");
    case.at(450.0).at(86_000.0);
    assert_eq!(case.state("i"), "submission_unknown");
    assert_eq!(case.counts(), (0, 0, 1));
    assert_eq!(case.ordinary(), 0);
    assert_eq!(case.core.released.load(Ordering::SeqCst), 0);
    // (c) deleted, then its proof in history: it ran despite the delete - worked, never sent again.
    let mut case = Case::new("f7c");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.at(150.0);
    case.codex.take("m-i-1", true);
    case.at(160.0);
    assert_eq!(case.state("i"), "turn_started");
    assert_eq!(case.counts(), (1, 0, 0));
    case.at(450.0);
    assert_eq!(case.core.released.load(Ordering::SeqCst), 0);
    assert_eq!(case.ordinary(), 0);
}

#[test]
fn f8_a_restart_mid_verify_and_mid_take_back_keeps_one_add_and_one_ordinary_send() {
    let mut case = Case::new("f8");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.at(60.0);
    case.restart();
    case.at(149.0);
    assert_eq!(case.deleted(), 0);
    case.at(150.0);
    assert_eq!(case.deleted(), 1, "the entry drove P23 after the restart");
    case.restart();
    case.at(450.0);
    assert_eq!(case.state("i"), "waiting_reset");
    assert_eq!(case.phase("i"), Some(goaltry::Phase::FellBack));
    assert_eq!(case.counts(), (0, 1, 0));
    case.restart();
    case.codex.goal("usage_limited");
    assert_eq!(case.tick("i", 451.0), Sent::Ordinary);
    assert_eq!(case.codex.adds(), 1);
    assert_eq!(case.ordinary(), 1);
}

#[test]
fn f9_the_engine_changed_mid_attempt_is_taken_back_and_counted_for_neither() {
    let mut case = Case::new("f9");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.at(10.0);
    *lock(&case.seams.engine) = Some("codex-cli 0.169.0".into());
    case.at(11.0);
    assert_eq!(case.deleted(), 1);
    case.at(311.0);
    assert_eq!(case.state("i"), "waiting_reset");
    assert!(case.tries().engines.is_empty(), "VOID for both engines");
}

#[test]
fn f10_an_unwritable_file_sends_nothing_and_a_damaged_one_ends_as_v0626() {
    let mut case = Case::new("f10");
    case.file.refuse.store(true, Ordering::SeqCst);
    case.interrupted("i");
    assert_eq!(case.tick("i", 0.0), Sent::NotStarted);
    assert!(case.codex.methods().is_empty(), "nothing asked of Codex");
    assert_eq!(case.tick("i", 1.0), Sent::Ordinary, "then P5 defers");
    // Damaged after the add, then a restart: P23 defers, core's own `expired` at 300 s ends it failed.
    let mut case = Case::new("f10-damaged");
    case.interrupted("i");
    case.tick("i", 0.0);
    *lock(&case.file.text) = Some("{damaged".into());
    case.restart();
    case.every(1.0, 299.0);
    assert_eq!(case.deleted(), 0);
    case.at(300.0);
    assert_eq!(text_of(&case.row("i"), "withdraw_reason"), Some("expired"));
    case.at(600.0);
    assert_eq!(case.state("i"), "failed");
    assert_eq!(case.ordinary(), 0);
    // The damaged file is refused, never overwritten (REVIEW-gf GFR-3n): the next interruption is not tried and goes
    // v0.6.26's ordinary way; the file is as it was.
    case.codex.goal("usage_limited");
    case.interrupted("i-2");
    assert_eq!(case.tick("i-2", 700.0), Sent::Ordinary);
    assert_eq!(lock(&case.file.text).as_deref(), Some("{damaged"));
    // A file that parses but is out of shape is refused the same way.
    let mut case = Case::new("f10-shape");
    *lock(&case.file.text) =
        Some(r#"{"format": "car-goal-tries/2", "engines": [], "pending": []}"#.into());
    case.restart();
    case.interrupted("i");
    assert_eq!(case.tick("i", 0.0), Sent::Ordinary);
    assert!(
        lock(&case.file.text)
            .as_deref()
            .is_some_and(|text| text.contains("/2"))
    );
}

#[test]
fn f11_core_reasons_win_during_verify() {
    // Pause.
    let mut case = Case::new("f11-pause");
    case.interrupted("i");
    case.tick("i", 0.0);
    *lock(&case.core.enabled) = false;
    case.at(150.0);
    assert_eq!(text_of(&case.row("i"), "withdraw_reason"), Some("paused"));
    assert_eq!(case.core.asked.load(Ordering::SeqCst), 0);
    case.at(450.0);
    assert_eq!(case.counts(), (0, 0, 0));
    assert_eq!(case.phase("i"), None, "VOID");
    // Observe only.
    let mut case = Case::new("f11-observe");
    case.interrupted("i");
    case.tick("i", 0.0);
    *lock(&case.core.observe) = true;
    case.at(10.0);
    assert_ne!(
        text_of(&case.row("i"), "withdraw_reason"),
        Some("not_delivered_on_open")
    );
    case.at(400.0);
    assert_eq!(case.counts(), (0, 0, 0));
    // Cancel.
    let mut case = Case::new("f11-cancel");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.core
        .update(
            "i",
            &row_of(&[("cancel_requested", Value::Bool(true))]),
            None,
            None,
            0,
        )
        .unwrap();
    case.at(10.0).at(400.0);
    assert_eq!(text_of(&case.row("i"), "withdraw_reason"), Some("cancel"));
    assert_eq!(case.state("i"), "cancelled");
    assert_eq!(case.phase("i"), None);
    assert_eq!(case.counts(), (0, 0, 0));
}

#[test]
fn f12_no_try_where_a_condition_fails() {
    // Not held, or cannot tell.
    for held in [Some(false), None] {
        let mut case = Case::new("f12-held");
        *lock(&case.seams.held) = held;
        case.interrupted("i");
        assert_eq!(case.tick("i", 0.0), Sent::Ordinary, "{held:?}");
        assert!(case.codex.methods().is_empty());
    }
    // The engine unknown; M2b unknown.
    let mut case = Case::new("f12-engine");
    *lock(&case.seams.engine) = None;
    case.interrupted("i");
    assert_eq!(case.tick("i", 0.0), Sent::Ordinary);
    let mut case = Case::new("f12-m2b");
    *lock(&case.seams.m2b) = M2bWord::Unknown;
    case.interrupted("i");
    assert_eq!(case.tick("i", 0.0), Sent::Ordinary);
    // The goal not paused by the usage limit.
    let mut case = Case::new("f12-goal");
    case.codex.goal("paused");
    case.interrupted("i");
    assert_eq!(case.tick("i", 0.0), Sent::Ordinary);
    assert!(case.tries().pending.is_empty());
    // A for_open / to_session row is never asked at P23.
    for flag in ["for_open", "to_session"] {
        let mut case = Case::new("f12-open");
        case.interrupted("i");
        case.tick("i", 0.0);
        case.core
            .update("i", &row_of(&[(flag, Value::Bool(true))]), None, None, 0)
            .unwrap();
        case.at(150.0).at(200.0);
        assert_eq!(case.core.asked.load(Ordering::SeqCst), 0, "{flag}");
        assert_eq!(case.deleted(), 0, "{flag}");
    }
}

#[test]
fn f13_a_clock_moved_back_is_not_taken() {
    let mut case = Case::new("f13");
    case.interrupted("i");
    case.tick("i", 100.0);
    case.at(101.0);
    assert_eq!(case.deleted(), 0);
    case.at(99.0);
    assert_eq!(case.deleted(), 1);
    assert_eq!(case.state("i"), "withdrawn_unconfirmed");
}

#[test]
fn f15_nothing_planted_reaches_the_file_or_the_journal() {
    let mut case = Case::new("f15");
    not_taken(&mut case, "4b1f3c1e-0000-7000-8000-00000000f15a", 0.0);
    case.codex.goal("usage_limited");
    case.interrupted("i-2");
    case.tick("i-2", 1_000.0);
    case.codex.take("m-i-2-1", true);
    case.at(1_001.0);
    let file = lock(&case.file.text).clone().unwrap_or_default();
    let journal = {
        let paths = paths_of(&case.base);
        let db = std::path::Path::new(&paths.advanced_dir).join("advanced.sqlite");
        let connection = rusqlite::Connection::open(db).expect("advanced.sqlite");
        let mut statement = connection
            .prepare("SELECT * FROM journal")
            .expect("journal");
        let count = statement.column_count();
        let rows: Vec<String> = statement
            .query_map([], |row| {
                Ok((0..count)
                    .map(|at| match row.get::<_, rusqlite::types::Value>(at) {
                        Ok(rusqlite::types::Value::Text(text)) => text,
                        Ok(other) => format!("{other:?}"),
                        Err(error) => format!("{error}"),
                    })
                    .collect::<Vec<_>>()
                    .join("|"))
            })
            .expect("rows")
            .map(|row| row.expect("row"))
            .collect();
        rows.join("\n")
    };
    assert!(
        journal.contains("verify") && journal.contains("not_confirmed"),
        "{journal}"
    );
    for planted in [
        THREAD,
        GOAL_ID,
        QUEUE_PREFIX,
        WORDS,
        "4b1f3c1e-0000-7000-8000-00000000f15a",
        "i-2",
    ] {
        assert!(!file.contains(planted), "{planted} in the file: {file}");
        assert!(
            !journal.contains(planted),
            "{planted} in the journal: {journal}"
        );
    }
}

#[test]
fn f16_off_and_watched_never_try_and_never_answer_p23() {
    for state in ["off", "shadow"] {
        let mut case = Case::with(&format!("f16-{state}"), state, &[]);
        case.interrupted("i");
        assert_eq!(case.tick("i", 0.0), Sent::Ordinary, "{state}");
        assert!(case.codex.methods().is_empty());
        case.every(1.0, 299.0);
        assert_eq!(case.deleted(), 0);
        case.at(300.0);
        assert_eq!(
            text_of(&case.row("i"), "withdraw_reason"),
            Some("expired"),
            "{state}"
        );
        assert!(case.tries().pending.is_empty());
    }
    // Off: the plug does not want P23, so core never asks it.
    let case = Case::with("f16-wants", "off", &[]);
    assert!(!case.core.plug.wants(Point::Verify));
}

#[test]
fn a_fallen_back_interruption_is_never_tried_again_and_never_held() {
    let mut case = Case::new("fell-back");
    case.interrupted("i");
    case.tick("i", 0.0);
    case.at(150.0).at(450.0);
    assert_eq!(case.phase("i"), Some(goaltry::Phase::FellBack));
    // Codex paused the goal by the usage limit again before core sent: P5 still defers for this interruption.
    case.codex.goal("usage_limited");
    assert_eq!(case.tick("i", 451.0), Sent::Ordinary);
    assert_eq!(case.codex.adds(), 1);
    // The ordinary continuation queued: P23 never takes core's own send back - only core's own `expired` does, at
    // 300 s, as v0.6.26.
    case.every(452.0, 750.0);
    assert_eq!(case.deleted(), 1);
    assert_eq!(case.state("i"), "queued");
    case.at(751.0);
    assert_eq!(case.deleted(), 2);
    assert_eq!(text_of(&case.row("i"), "withdraw_reason"), Some("expired"));
}

#[test]
fn the_take_back_trips_neither_queue_for_open_nor_other_sessions() {
    // A row whose thread_available passed for another session (other_sessions' SESSION gate) and that P23 took back:
    // core stores `not_delivered_on_open`, the word other_sessions' tripwire reads - but the take-back is the try's.
    let mut case = Case::with("tripwires", "armed", &["other_sessions"]);
    assert!(case.core.plug.wants(Point::Sessions));
    case.interrupted("i");
    case.core
        .update(
            "i",
            &row_of(&[(
                "gate_eval",
                Value::from(r#"{"thread_available": ["PASS", "session"]}"#),
            )]),
            None,
            None,
            0,
        )
        .unwrap();
    assert_eq!(case.tick("i", 0.0), Sent::Channel);
    case.at(150.0);
    assert_eq!(
        text_of(&case.row("i"), "withdraw_reason"),
        Some("not_delivered_on_open")
    );
    assert!(
        case.core.plug.wants(Point::Sessions),
        "other_sessions stays on"
    );
    assert!(
        case.core.plug.wants(Point::Verify),
        "goal_continuation stays on"
    );
    case.at(450.0);
    assert!(case.core.plug.wants(Point::Sessions));
    assert_eq!(case.counts(), (0, 1, 0));
}

/// GF1's finding, met by the try (GOAL-FALLBACK-DESIGN F2; DECISIONS.md "GF2's F2 question", pick (a)): the goal
/// channel always queues under a client id, and core's watch keeps it as the row's `recovery_client_id`. v0.6.26's
/// release keeps it on every row; car-store's release of a P23 take-back now clears it, so where Codex gives core's own
/// `codex queue` item a client id too, the ordinary continuation's turn is correlated to that item's id and the
/// interruption ends as the design says - the turn started, recovered - not `ambiguous_receipt`.
#[test]
fn f2_where_codex_gives_the_ordinary_send_a_client_id_the_fallback_is_recovered() {
    let mut case = Case::new("f2-clients");
    *lock(&case.codex.ordinary_clients) = true;
    not_taken(&mut case, "i", 0.0);
    assert_eq!(
        get(&case.row("i"), "recovery_client_id"),
        &Value::Null,
        "the release gave up the try's client id"
    );
    case.at(452.0);
    assert_eq!(
        text_of(&case.row("i"), "recovery_client_id"),
        Some("cccccccc-cccc-4ccc-8ccc-000000000001"),
        "the watch took the ordinary item's own"
    );
    case.codex.take("m-i-2", true);
    case.at(460.0);
    assert_eq!(case.state("i"), "turn_started");
    case.recovered("i");
    case.every(461.0, 470.0).at(3_600.0).at(86_000.0);
    assert_eq!(case.state("i"), "recovered");
    assert_eq!(case.ordinary(), 1);
    assert_eq!(case.codex.adds(), 1);
    assert_eq!(
        case.counts(),
        (0, 1, 0),
        "the try did not; the fallback worked"
    );
    assert_eq!(case.phase("i"), None);
    assert!(
        case.core.plug.wants(Point::Verify),
        "goal_continuation stays on"
    );
}

// ------------------------------------------------------------------------------------------------ seat goalback
// v0.6.27-beta.2's live check L2, finding A: after the take-back the goal the try set active stayed active and Codex ran
// it by itself once the conversation was free; m2b-try, which mirrors core's part, still sent the ordinary continuation
// on top of the goal's turns. The product's try leaves the goal active too (GOAL-FALLBACK-DESIGN 4, the risks text), but
// core sends the ordinary continuation only where no turn ran since the interruption: settle's `later_turn` refuses the
// release, and the dispatch's `valid_interruption` supersedes a released record. These hold it, turn by turn.

#[test]
fn goalback_goal_turns_inside_the_settle_window_end_it_unknown_and_nothing_more_is_sent() {
    let mut case = Case::new("goalback-settle");
    case.interrupted("i");
    assert_eq!(case.tick("i", 0.0), Sent::Channel);
    case.at(150.0);
    assert_eq!(case.state("i"), "withdrawn_unconfirmed");
    assert_eq!(case.codex.status(), "active", "the try's goal stays active");
    // Codex frees the conversation and its goal runtime carries the work on: the continuation came by the goal.
    case.codex.goal_ran();
    case.at(200.0).codex.goal_ran();
    case.every(201.0, 460.0);
    assert_eq!(case.state("i"), "submission_unknown");
    assert_eq!(
        text_of(&case.row("i"), "last_error"),
        Some("withdraw_unconfirmed")
    );
    assert_eq!(
        case.core.released.load(Ordering::SeqCst),
        0,
        "never released"
    );
    assert_eq!(case.counts(), (0, 0, 1));
    assert_eq!(case.phase("i"), None);
    for at in [600.0, 3_600.0, 86_000.0] {
        case.at(at);
    }
    assert_eq!(case.state("i"), "submission_unknown");
    assert_eq!(
        case.ordinary(),
        0,
        "the ordinary continuation is never sent"
    );
    assert_eq!(case.codex.adds(), 1);
}

#[test]
fn goalback_goal_turns_after_the_release_supersede_it_before_the_ordinary_send() {
    let mut case = Case::new("goalback-release");
    case.interrupted("i");
    assert_eq!(case.tick("i", 0.0), Sent::Channel);
    case.at(150.0).at(450.0);
    assert_eq!(case.state("i"), "waiting_reset");
    assert_eq!(case.phase("i"), Some(goaltry::Phase::FellBack));
    // The goal runs between core's release and its next tick.
    case.codex.goal_ran();
    assert_eq!(case.tick("i", 451.0), Sent::Superseded);
    assert_eq!(case.state("i"), "superseded_by_user");
    assert_eq!(
        case.ordinary(),
        0,
        "the ordinary continuation is never sent"
    );
    assert_eq!(case.codex.adds(), 1);
    // The fallen-back entry goes with the record (counted DID_NOT at the release, as E6 does).
    assert_eq!(case.phase("i"), None);
    assert_eq!(case.counts(), (0, 1, 0));
}

#[test]
fn goalback_a_goal_turn_after_the_ordinary_send_takes_the_ordinary_item_back() {
    // The race: the goal starts after core queued its ordinary continuation and before Codex took it.
    let mut case = Case::new("goalback-race");
    not_taken(&mut case, "i", 0.0);
    let deleted = case.deleted();
    case.at(452.0);
    assert_eq!(case.state("i"), "queued");
    case.codex.goal_ran();
    case.at(453.0);
    assert_eq!(case.deleted(), deleted + 1, "taken back at the goal's turn");
    assert_eq!(
        text_of(&case.row("i"), "withdraw_reason"),
        Some("superseded_by_user")
    );
    case.every(454.0, 760.0);
    assert_eq!(case.state("i"), "superseded_by_user");
    assert!(
        lock(&case.codex.queue).is_empty(),
        "nothing of ours left queued"
    );
    assert!(
        lock(&case.codex.history).is_empty(),
        "no turn of ours ran: the goal's turns alone continued the work"
    );
    assert_eq!(case.ordinary(), 1);
    assert_eq!(case.core.released.load(Ordering::SeqCst), 1);
}

#[test]
fn a_host_miss_survives_restart_but_only_blocks_that_sdk_until_reset() {
    use car_policy::plug::{Alternative, UnloadedAnswer};
    let mut case = Case::with("agent-host", "off", &["other_sessions"]);
    let ask = |core: &Core, id: &str, sdk: Option<&str>| {
        let mut row = row_of(&[
            ("interruption_id", Value::from(id)),
            ("holder", Value::from("session")),
            ("thread_id", Value::from("stand-in")),
        ]);
        if let Some(sdk) = sdk {
            row.insert("agent_host_version".into(), Value::from(sdk));
        }
        matches!(
            core.plug.unloaded(&Value::Object(row)),
            UnloadedAnswer::Queued(Alternative::ToSession)
        )
    };
    let miss = |core: &Core, id: &str, sdk: &str| {
        let row = row_of(&[
            ("interruption_id", Value::from(id)),
            ("thread_id", Value::from(THREAD)),
            ("submitted_at", Value::Float(T0)),
            ("withdraw_deleted", Value::Bool(true)),
            ("withdraw_reason", Value::from("not_delivered_on_open")),
            ("last_error", Value::from("session_expired")),
            ("gate_eval", agent_gates(sdk)),
        ]);
        core.plug.moved(&Value::Object(row), "session_withdrawn");
    };
    assert!(ask(&case.core, "first", Some("1.2.3")));
    case.restart();
    miss(&case.core, "first", "1.2.3");
    case.restart();
    assert!(!ask(&case.core, "second", Some("1.2.3")));
    assert!(ask(&case.core, "terminal", None));
    assert!(ask(&case.core, "extension", None));
    assert!(ask(&case.core, "updated", Some("1.2.4")));
    assert!(!ask(&case.core, "stable", Some("1.2.3")));
    miss(&case.core, "updated", "1.2.4");
    assert!(!ask(&case.core, "waiting", Some("1.2.4")));
    assert!(!ask(&case.core, "still-waiting", Some("1.2.3")));
    case.set(60.0);
    let made = plug(
        &case.base,
        &case.codex,
        &case.seams,
        &case.file,
        &case.clock,
    );
    made.runtime().enter(|runtime| {
        runtime
            .arming()
            .disarm(&Value::from("other_sessions"), &Value::from("dashboard"));
    });
    arm(&made, "other_sessions", "armed");
    case.restart();
    assert!(ask(&case.core, "reset", Some("1.2.4")));
    assert!(ask(&case.core, "reset-stable", Some("1.2.3")));
    // Settlement of the old receipt cannot undo an explicit reset.
    miss(&case.core, "first", "1.2.3");
    assert!(ask(&case.core, "still-reset", Some("1.2.3")));
}

const SESSION_GATE: &str = r#"{"thread_available":["PASS","session"]}"#;

fn agent_gates(sdk: &str) -> Value {
    let held = Value::Array(vec![
        Value::from(7_i64),
        Value::Float(17.5),
        Value::from(sdk),
    ]);
    Value::from(
        car_engine::tosession::session_gates(SESSION_GATE, &held)
            .unwrap()
            .as_str(),
    )
}

const SESSION_ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn offered(core: &Core, session: bool) -> bool {
    let mut row = row_of(&[
        ("interruption_id", Value::from(SESSION_ID)),
        ("thread_id", Value::from(THREAD)),
        ("category", Value::from("usage_limit")),
        (
            "holder",
            Value::from(if session { "session" } else { "app_free" }),
        ),
    ]);
    if session {
        row.insert("agent_host_version".into(), Value::from("1.2.3"));
    }
    matches!(core.plug.unloaded(&Value::Object(row)), car_policy::plug::UnloadedAnswer::Queued(word)
        if word == if session { Alternative::ToSession } else { Alternative::QueueForOpen })
}

#[test]
fn a_session_turn_found_after_delete_leaves_no_sdk_miss() {
    for (cut, marker) in [("late-marker", true), ("uncertain-window", false)] {
        let mut case = Case::with(cut, "off", &["other_sessions", "queue_for_open"]);
        case.interrupted(SESSION_ID);
        assert!(offered(&case.core, true));
        assert_eq!(case.tick(SESSION_ID, 1.0), Sent::Ordinary);
        let mut row = case.row(SESSION_ID);
        row.insert("to_session".into(), Value::Bool(true));
        row.insert("gate_eval".into(), agent_gates("1.2.3"));
        case.core.update(SESSION_ID, &row, None, None, 0).unwrap();
        case.set(302.0);
        let id = get(&row, "queue_id").clone();
        watch::withdraw(&mut case.core, &row, &[id], "session_expired").unwrap();
        assert_eq!(case.state(SESSION_ID), "withdrawn_unconfirmed");
        if marker {
            case.codex.take(text_of(&row, "marker").unwrap(), true);
            case.at(303.0);
            assert_eq!(case.state(SESSION_ID), "turn_started");
        } else {
            case.restart();
            case.at(303.0);
            *lock(&case.codex.fresh) = false;
            case.at(603.0);
            assert_eq!(case.state(SESSION_ID), "submission_unknown");
        }
        case.restart();
        assert!(offered(&case.core, true), "{cut} blocked the SDK");
        assert!(offered(&case.core, false), "{cut} blocked the conversation");
    }
}

#[test]
fn agent_host_moved_across_each_restart_boundary() {
    car_adv_codex::codex::home::install_codex_home(Box::new(|paths| Ok(paths.home.clone())));
    for cut in [
        "before-send",
        "after-send",
        "before-notice",
        "after-notice",
        "before-settle",
        "after-settle",
    ] {
        let mut case = Case::with(cut, "off", &["other_sessions", "queue_for_open"]);
        case.interrupted(SESSION_ID);
        assert!(offered(&case.core, false), "{cut}");
        assert!(offered(&case.core, true), "{cut}");
        if cut == "before-send" {
            case.restart();
            assert!(offered(&case.core, true));
            assert_eq!(case.ordinary(), 0);
            continue;
        }
        assert_eq!(case.tick(SESSION_ID, 1.0), Sent::Ordinary);
        case.core
            .update(
                SESSION_ID,
                &row_of(&[
                    ("gate_eval", agent_gates("1.2.3")),
                    ("to_session", Value::Bool(true)),
                ]),
                None,
                None,
                0,
            )
            .unwrap();
        if cut == "after-send" {
            case.restart();
            case.at(2.0);
            assert_eq!(case.state(SESSION_ID), "queued");
        }
        case.set(302.0);
        let row = case.row(SESSION_ID);
        let id = get(&row, "queue_id").clone();
        if cut == "before-notice" {
            // Core's delete and UPDATE committed, P14 never ran.
            assert_eq!(
                case.core
                    .delete_queue(THREAD, text_of(&row, "queue_id").unwrap())
                    .unwrap(),
                Value::Bool(true)
            );
            case.core
                .update(
                    SESSION_ID,
                    &row_of(&[
                        ("state", Value::from("withdrawn_unconfirmed")),
                        ("withdraw_deleted", Value::Bool(true)),
                        ("withdrawn_at", Value::Float(case.now())),
                        ("withdraw_reason", Value::from("not_delivered_on_open")),
                        ("last_error", Value::from("session_expired")),
                    ]),
                    None,
                    None,
                    0,
                )
                .unwrap();
            case.restart();
        } else {
            watch::withdraw(&mut case.core, &row, &[id], "session_expired").unwrap();
            assert!(
                offered(&case.core, true),
                "delete alone blocked the SDK: {cut}"
            );
            if cut == "after-notice" {
                case.restart();
            }
            case.at(303.0);
            if cut == "before-settle" {
                case.restart();
            }
        }
        assert!(
            offered(&case.core, true),
            "blocked before settlement: {cut}"
        );
        assert!(
            offered(&case.core, false),
            "blocked before settlement: {cut}"
        );
        case.at(603.0);
        if cut == "after-settle" {
            case.restart();
        }
        assert_eq!(case.state(SESSION_ID), "waiting_reset", "{cut}");
        assert!(!offered(&case.core, true), "{cut}");
        assert!(!offered(&case.core, false), "{cut}");
        assert_eq!((case.ordinary(), case.deleted()), (1, 1));
        assert!(lock(&case.codex.queue).is_empty());
    }
}

#[test]
fn agent_host_selection_cannot_own_a_later_extension_timeout() {
    let case = Case::with("rejected-host", "off", &["other_sessions"]);
    assert!(offered(&case.core, true));
    let row = row_of(&[
        ("interruption_id", Value::from(SESSION_ID)),
        ("thread_id", Value::from(THREAD)),
        ("submitted_at", Value::Float(T0)),
        ("gate_eval", Value::from(SESSION_GATE)),
        ("withdraw_reason", Value::from("not_delivered_on_open")),
    ]);
    case.core
        .plug
        .moved(&Value::Object(row), "withdrawn_unconfirmed");
    assert!(
        !case.core.plug.wants(Point::Sessions),
        "the ordinary session tripwire still works"
    );
}

#[test]
fn agent_host_unconfirmed_delete_neither_releases_nor_pauses() {
    let mut case = Case::with("delete-unknown", "off", &["other_sessions"]);
    case.interrupted(SESSION_ID);
    assert_eq!(case.tick(SESSION_ID, 1.0), Sent::Ordinary);
    let mut row = case.row(SESSION_ID);
    row.insert("to_session".into(), Value::Bool(true));
    row.insert("gate_eval".into(), agent_gates("1.2.3"));
    case.core.update(SESSION_ID, &row, None, None, 0).unwrap();
    lock(&case.codex.queue).clear();
    lock(&case.codex.deletes).push(false);
    case.set(302.0);
    let id = get(&row, "queue_id").clone();
    watch::withdraw(&mut case.core, &row, &[id], "session_expired").unwrap();
    case.restart();
    case.at(603.0);
    assert_eq!(case.state(SESSION_ID), "submission_unknown");
    assert_eq!(case.ordinary(), 1);
    assert!(offered(&case.core, true));
}

#[test]
fn pause_during_goal_activation_stops_the_queue_add() {
    let mut case = Case::new("case-pause");
    case.interrupted("i");
    *lock(&case.codex.pause_on_set) = Some(case.core.enabled.clone());
    case.tick("i", 0.0);
    assert_eq!(case.codex.methods(), [goal::SET]);
    assert_eq!(case.ordinary(), 0);
}
