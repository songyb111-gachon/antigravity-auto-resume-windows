//! #70's Goal try after a recovery claim has attached advanced.sqlite to core's connection (v0.6.27 beta, seat GF4;
//! GOAL-FALLBACK-DESIGN 2.3 and seat fix72's finding, car-v0627-fix72 `c3c80f1e3`).
//!
//! The finding: the claim ledger ATTACHes advanced.sqlite to core's own connection "once per connection" and it stays
//! attached for the rest of the process, so every `BEGIN IMMEDIATE` core takes on that connection afterwards - the
//! launch guard (`submission_guard`), the record guard, the errand guard - reserves advanced.sqlite too; a write on the
//! advanced state's OWN connection made from inside such a guard waits out its 10 s and fails ("database is locked"),
//! on a lock its own thread holds. The try's design (GF2) keeps every write on advanced.sqlite out of the launch guard:
//! inside `GoalChannel::send` its one write is `goaltries.json` (a JSON file), P23's journal line is written in the
//! watch pass and P14 reads and writes only the file.
//!
//! What is held here, in a scratch home with car-store's real store and the real `AdvancedPlug` (goal_continuation armed
//! the way the Dashboard arms it): the whole try - P5 naming it, the channel's send, P23 inside and at the window's edge,
//! P14's take-back and release - behaves with a claim attached exactly as it does without one (answers, file, journal),
//! and the channel's send does so even inside core's launch guard, where the first write on advanced.sqlite would wait.
//! A control shows the claim did attach: the advanced state's own write inside the same guard waits and fails. No Codex,
//! no registry, no network is reached: the session, the goals and the clock are fakes of this file.
//!
//! Run: `cargo test --locked -p car-adv --test goaltry_claim` (in src/advanced/rust).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use car_adv::engine::goal;
use car_adv::engine::goal::{GoalSeen, GoalWorld};
use car_adv::engine::goaltry::GoalTries;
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
use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Answer, Guarded, Point, Sender};

const NOW: f64 = 1_788_628_000.0;
const ENGINE: &str = "codex-cli 0.168.0-alpha.2";
const THREAD: &str = "11111111-1111-7111-8111-111111111111";
const CLIENT: &str = "22222222-2222-4222-8222-222222222222";
const QUEUE: &str = "00000000-0000-4000-8000-000000000001";
const INTERRUPTION: &str = "c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70a";
const PLUG_RECORD: &str = "d70d70d70d70d70d70d70d70d70d70d70d70d70d70d70d70d70d70d70d70d70a";
const GOAL_ID: &str = "goal-planted-4c1d9e";

fn lock<T>(held: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert((*key).into(), value.clone());
    }
    Value::Object(map)
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Str(text) => text.as_str().map(str::to_owned),
        _ => None,
    }
}

// ------------------------------------------------------------------------------------------------ the fake Codex

/// The one conversation's goal (id, status) and the calls the app server was asked.
#[derive(Default)]
struct Codex {
    goal: Mutex<(String, String)>,
    calls: Mutex<Vec<String>>,
}

struct FakeSession {
    codex: Arc<Codex>,
    pending: Option<String>,
}

impl Session for FakeSession {
    fn enter(&mut self) -> Result<(), SessionError> {
        Ok(())
    }
    fn submit(&mut self, method: &str, _params: Option<Value>) -> Result<i64, SessionError> {
        self.pending = Some(method.to_owned());
        Ok(1)
    }
    fn receive(&mut self, _: &str, _: i64, _: Option<&Value>) -> Result<Value, SessionError> {
        let method = self
            .pending
            .take()
            .ok_or(SessionError::Raised("RuntimeError"))?;
        lock(&self.codex.calls).push(method.clone());
        if method == goal::SET {
            lock(&self.codex.goal).1 = "active".into();
            return Ok(Value::Object(Map::new()));
        }
        if method == goal::ADD {
            return Ok(object(&[("id", Value::from(QUEUE))]));
        }
        Err(SessionError::Refused)
    }
    fn drain_events(&mut self) -> Vec<Value> {
        Vec::new()
    }
    fn exit(&mut self) {}
}

// ------------------------------------------------------------------------------------------------ the plug's world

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
            object(&[
                ("state", Value::from("COMPATIBLE")),
                ("reason", Value::from("local_checks_passed")),
            ]),
        );
    }
    object(&[
        ("status", Value::from("ok")),
        (
            "engine",
            object(&[
                ("found", Value::Bool(true)),
                ("version", Value::from(ENGINE)),
            ]),
        ),
        ("capabilities", Value::Object(capabilities)),
    ])
}

fn locales() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/codex_auto_resume_advanced/locales")
}

fn home(case: &str) -> PathBuf {
    let base =
        std::env::temp_dir().join(format!("car-v0627-gf4-claim-{case}-{}", std::process::id()));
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

/// The advanced plug over the case's fakes: goal_continuation alone, M2b unsettled for the Codex in force, the app holding
/// the conversation, the tries kept in the home's own `goaltries.json`.
fn plug(base: &std::path::Path, codex: &Arc<Codex>, clock: &Arc<Mutex<f64>>) -> AdvancedPlug {
    let definitions: Vec<CapabilityDef> = car_adv_policy::registry::definitions()
        .into_iter()
        .filter(|each| each.id == goal::CAPABILITY)
        .collect();
    let registry = Arc::new(Registry::new(definitions).expect("registry"));
    let paths = paths_of(base);
    let world = {
        let (opening, goals, ticking) = (Arc::clone(codex), Arc::clone(codex), Arc::clone(clock));
        GoalWorld {
            open: Arc::new(Mutex::new(Box::new(move |_: &str| {
                Ok(Box::new(FakeSession {
                    codex: Arc::clone(&opening),
                    pending: None,
                }) as Box<dyn Session>)
            }))),
            goal: Arc::new(move |thread: &Value| {
                (text(thread)? == THREAD).then(|| {
                    let (goal_id, status) = lock(&goals.goal).clone();
                    GoalSeen { goal_id, status }
                })
            }),
            m2b: Arc::new(|| M2bWord::Unsettled),
            clock: Arc::new(move || *lock(&ticking)),
            held: Arc::new(|_| Some(true)),
            engine: Arc::new(|| Some(ENGINE.to_owned())),
            tries: Some(Arc::new(GoalTries::real(&paths))),
        }
    };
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

/// goal_continuation turned on as a person does it in the Dashboard, every warning confirmed.
fn arm(plug: &AdvancedPlug) {
    let answer = plug.runtime().enter(|runtime| {
        let definition = runtime
            .registry
            .get(goal::CAPABILITY)
            .expect("goal_continuation")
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
                capability: Value::from(goal::CAPABILITY),
                state: Value::from("armed"),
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
    assert_eq!(
        match &answer {
            Value::Object(map) => map.get("done"),
            _ => None,
        },
        Some(&Value::Bool(true)),
        "{answer:?}"
    );
}

// ------------------------------------------------------------------------------------------------ the case

/// What a run came to: every answer of the try's path as a short line, the file's text, the journal's lines, and the
/// longest any one step took.
#[derive(Debug, PartialEq, Eq)]
struct Trace {
    steps: Vec<String>,
    file: String,
    journal: Vec<String>,
}

/// Rows of the plug's own journal, without their ids and moments.
fn journal_of(base: &std::path::Path) -> Vec<String> {
    let path = base.join("config").join("advanced").join("advanced.sqlite");
    let connection = rusqlite::Connection::open_with_flags(
        &path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .expect("the journal's file");
    let mut statement = connection
        .prepare("SELECT code, capability, point, answer, reason FROM journal ORDER BY event_id")
        .expect("journal");
    statement
        .query_map([], |row| {
            Ok(format!(
                "{:?} {:?} {:?} {:?} {:?}",
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?
            ))
        })
        .expect("rows")
        .map(|row| row.expect("a row"))
        .collect()
}

fn short(value: &Value) -> String {
    car_machine::json::to_string(
        value,
        &car_machine::json::Options::wire()
            .separators(",", ":")
            .sort_keys(true),
    )
    .expect("json")
}

fn word_of(answer: &Answer<car_policy::plug::Alternative>) -> String {
    match answer {
        Answer::Defer => "DEFER".to_owned(),
        Answer::Is(word) => word.as_str().to_owned(),
    }
}

/// One whole try, from P5 to the release, in a home of its own: after a claim (core's real store asked the plug's ledger,
/// which attached advanced.sqlite to core's connection) or not, the channel's send inside core's launch guard or not.
fn run(case: &str, claimed: bool, send_in_the_guard: bool) -> (Trace, Duration) {
    let base = home(case);
    let paths = paths_of(&base);
    let codex = Arc::new(Codex::default());
    *lock(&codex.goal) = (GOAL_ID.to_owned(), "usage_limited".to_owned());
    let clock = Arc::new(Mutex::new(NOW));
    let own = plug(&base, &codex, &clock);
    arm(&own);
    let guarded = Guarded::new(Box::new(own));
    let store = car_store::Store::open(
        std::path::Path::new(&paths.state_dir),
        Arc::new(car_control::host::Probe),
    )
    .expect("core's store");
    store.set_enabled(true, NOW).expect("recovery on");
    let mut steps = Vec::new();
    if claimed {
        let mut record = Map::new();
        record.insert("record_id".into(), Value::from(PLUG_RECORD));
        record.insert("thread_id".into(), Value::from(THREAD));
        let (done, gate, reason) = store
            .reserve_record(&record, NOW, &guarded, None)
            .expect("core's claim");
        steps.push(format!("claim {done} {gate:?} {reason:?}"));
    }
    let started = Instant::now();
    let row = |extra: &[(&str, Value)]| {
        let mut pairs = vec![
            ("interruption_id", Value::from(INTERRUPTION)),
            ("thread_id", Value::from(THREAD)),
            ("category", Value::from("usage_limit")),
            ("holder", Value::from("app_free")),
        ];
        pairs.extend(extra.iter().cloned());
        object(&pairs)
    };
    let mut took = Duration::ZERO;
    let mut timed = |steps: &mut Vec<String>, label: &str, step: &mut dyn FnMut() -> String| {
        let begun = Instant::now();
        let said = step();
        took = took.max(begun.elapsed());
        steps.push(format!("{label}: {said}"));
    };
    // P5: the try is named, the channel sent through (inside core's launch guard where the case says so).
    let channel = match guarded.sender(&row(&[])) {
        Sender::Channel { channel, .. } => channel,
        Sender::Backend => panic!("P5 answered DEFER: the try was not named"),
    };
    timed(&mut steps, "send", &mut || {
        let words = Str::from("Carry on.");
        let told = if send_in_the_guard {
            store
                .submission_guard(INTERRUPTION, |_permitted| {
                    channel.send(THREAD, &words, Some(CLIENT), &|| true)
                })
                .expect("core's launch guard")
        } else {
            channel.send(THREAD, &words, Some(CLIENT), &|| true)
        };
        short(&told)
    });
    // P23 inside the window, at its edge; P14's take-back and release (E3, E4, E6).
    for (label, after) in [
        ("verify 60 s", 60.0),
        ("verify 149.9 s", 149.9),
        ("verify 150 s", 150.0),
    ] {
        *lock(&clock) = NOW + after;
        timed(&mut steps, label, &mut || {
            word_of(&guarded.verify(&row(&[("now", Value::Float(NOW + after))])))
        });
    }
    timed(&mut steps, "withdrawn", &mut || {
        guarded.moved(
            &row(&[("withdraw_reason", Value::from("not_delivered_on_open"))]),
            "withdrawn_unconfirmed",
        );
        String::new()
    });
    timed(&mut steps, "released", &mut || {
        guarded.moved(
            &row(&[
                ("state", Value::from("withdrawn_unconfirmed")),
                ("last_error", Value::from("channel_not_taken")),
                ("withdraw_reason", Value::from("not_delivered_on_open")),
            ]),
            "waiting_poll",
        );
        String::new()
    });
    timed(&mut steps, "again", &mut || {
        match guarded.sender(&row(&[])) {
            Sender::Backend => "DEFER",
            Sender::Channel { .. } => "channel",
        }
        .to_owned()
    });
    steps.push(format!("methods {:?}", lock(&codex.calls)));
    let _ = started;
    let file = std::fs::read_to_string(
        std::path::Path::new(&paths.advanced_dir).join(car_adv::engine::goaltry::FILE),
    )
    .unwrap_or_default();
    let journal = journal_of(&base);
    drop(guarded);
    drop(store);
    let _ = std::fs::remove_dir_all(&base);
    (
        Trace {
            steps,
            file,
            journal,
        },
        took,
    )
}

/// The same try with and without a claim: the answers, the file and the journal alike, every step prompt.
fn behaves_alike(send_in_the_guard: bool) {
    let name = if send_in_the_guard { "guard" } else { "plain" };
    let (without, slow_without) = run(&format!("{name}-bare"), false, send_in_the_guard);
    let (with, slow_with) = run(&format!("{name}-claimed"), true, send_in_the_guard);
    let mut claimed = with.steps.clone();
    let line = claimed.remove(0);
    assert!(line.starts_with("claim "), "{line}");
    assert_eq!(
        claimed, without.steps,
        "the try's answers after a claim differ from the try's without one"
    );
    assert_eq!(with.file, without.file, "goaltries.json differs");
    assert_eq!(with.journal, without.journal, "the journal differs");
    for (label, took) in [("without", slow_without), ("with", slow_with)] {
        assert!(
            took < Duration::from_secs(5),
            "a step of the try {label} a claim waited {took:?} (a write on advanced.sqlite inside a launch guard)"
        );
    }
    // The try itself came out as designed, so the equality above is not two empty runs.
    assert!(
        without
            .steps
            .iter()
            .any(|step| step == "verify 150 s: not_confirmed"),
        "{:?}",
        without.steps
    );
    assert!(without.steps.contains(&"verify 149.9 s: DEFER".to_owned()));
    assert!(
        without.file.contains("\"did_not\":1") && without.file.contains("\"fell_back\""),
        "{}",
        without.file
    );
    assert!(!without.file.contains(GOAL_ID) && !without.file.contains(INTERRUPTION));
}

#[test]
fn the_try_after_a_claim_behaves_as_without_one() {
    behaves_alike(false);
}

#[test]
fn the_channels_send_inside_cores_launch_guard_after_a_claim_writes_no_advanced_sqlite() {
    behaves_alike(true);
}

/// The control: the claim did attach advanced.sqlite to core's connection, so a write on the advanced state's own
/// connection inside core's launch guard waits out its busy time and fails - the reason the try keeps its writes out.
#[test]
fn control_a_state_write_inside_the_launch_guard_after_a_claim_would_wait() {
    let base = home("control");
    let paths = paths_of(&base);
    let codex = Arc::new(Codex::default());
    let clock = Arc::new(Mutex::new(NOW));
    let own = plug(&base, &codex, &clock);
    arm(&own);
    let guarded = Guarded::new(Box::new(own));
    let store = car_store::Store::open(
        std::path::Path::new(&paths.state_dir),
        Arc::new(car_control::host::Probe),
    )
    .expect("core's store");
    store.set_enabled(true, NOW).expect("recovery on");
    let mut record = Map::new();
    record.insert("record_id".into(), Value::from(PLUG_RECORD));
    record.insert("thread_id".into(), Value::from(THREAD));
    store
        .reserve_record(&record, NOW, &guarded, None)
        .expect("core's claim");
    // A state of its own over the same file, opened before the guard (the state's own connection exists), as the
    // plug's own is by then.
    let state = car_adv_store::state::AdvancedState::new(
        paths_of(&base),
        Arc::new(car_adv_policy::registry::shipped(false).expect("the shipped registry")),
        Box::new(|| NOW),
        Arc::new(Counter(Mutex::new(0))) as Arc<dyn car_adv_store::state::seam::Tokens>,
    );
    let generation =
        car_adv_store::state::sql::get(&state.meta().expect("meta"), "generation").clone();
    let started = Instant::now();
    let wrote = store
        .submission_guard(INTERRUPTION, |_permitted| {
            state
                .set_global_hourly(
                    &Value::from(5),
                    &generation,
                    &Value::from("dashboard"),
                    &Value::Null,
                )
                .map_err(|error| format!("{error:?}"))
        })
        .expect("core's launch guard");
    let waited = started.elapsed();
    drop(guarded);
    drop(store);
    let _ = std::fs::remove_dir_all(&base);
    assert!(
        wrote.is_err() && waited > Duration::from_secs(5),
        "the claim attached advanced.sqlite, so a write of the state's own inside core's guard must wait and fail: {wrote:?} after {waited:?}"
    );
}
