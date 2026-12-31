//! The fakes of an `advturns` trace (seat S7.2e1), the Rust half of `tests/rustdiff/advturnsworld.py` (whose
//! docstring says the seams and the steps): how each capability of the scenario is made (the ported code, with the
//! scenario's fakes where it takes them) and the steps that move a fake. Every fake notes each call it is asked in
//! `asked`, in order, as `[fake, call, ...]`.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

use car_adv::capabilities::Code;
use car_adv::engine::emptyreply::{LookWorld, Looks, Unreadable as LookUnreadable, Words};
use car_adv::engine::goal::{GoalSeen, GoalWorld, m2b_passed};
use car_adv::engine::goaltry::GoalTries;
use car_adv::engine::headless::{Follows, RunWorld, TurnsReader, Unreadable};
use car_adv::engine::opentarget::OpenWorld;
use car_adv::engine::steer::SteerWorld;
use car_adv_codex::codex::headless::{AppLook, Ended, Follower, HeadlessRun, Opener, Shown};
use car_adv_codex::codex::lineage::Child;
use car_adv_codex::codex::session::{Channel, SessionError};
use car_adv_codex::codex::turns::Turn;
use car_adv_machine::vocabulary::RunEnd;
use car_adv_policy::assessment::{M2bWord, m2b_word};
use car_adv_policy::registry::CapabilityDef;
use car_adv_policy::statement::Catalogs;
use car_config::Paths;
use car_machine::json::Value;

/// Every call asked of a fake (and the hooks), in order.
pub type Asked = Arc<Mutex<Vec<Value>>>;

fn text(word: &str) -> Value {
    Value::Str(word.into())
}

/// Whether `value` is an object that names `name` (seat nt-b: a seam's key set to null is not a key left out).
fn has(value: &Value, name: &str) -> bool {
    matches!(value, Value::Object(map) if map.get(name).is_some())
}

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    match value {
        Value::Object(map) => map.get(name).unwrap_or(&NULL),
        _ => &NULL,
    }
}

fn is_raise(value: &Value) -> bool {
    matches!(value, Value::Str(word) if word.as_str() == Some("raise"))
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Int(int) => int.as_i64().unwrap_or(0) as f64,
        Value::Float(number) => *number,
        _ => 0.0,
    }
}

struct Inner {
    seams: Mutex<Value>,
    asked: Asked,
    clock: Arc<Mutex<f64>>,
    calls: Mutex<HashMap<String, usize>>,
    shown: Mutex<Option<Shown>>,
    ends: Mutex<Vec<Ended>>,
    real: Arc<Follower>,
    catalogs: Arc<Catalogs>,
    measured: Value,
    /// Seat nt-a: the scenario home's `localproof.json`, one per process (as the product's `worlds::local_proof`).
    proof: Mutex<Option<Arc<car_adv::engine::localproof::LocalProof>>>,
}

impl Inner {
    fn note(&self, entry: Vec<Value>) {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Value::Array(entry));
    }

    fn seam(&self, name: &str) -> Value {
        get(
            &self.seams.lock().unwrap_or_else(PoisonError::into_inner),
            name,
        )
        .clone()
    }
}

/// The scenario's fakes, by capability.
#[derive(Clone)]
pub struct World(Arc<Inner>);

struct FakeFollower(Arc<Inner>);

impl Follows for FakeFollower {
    fn live(&self) -> Option<Shown> {
        self.0
            .shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    fn stop(&self, key: Option<&Value>, reason: RunEnd) -> bool {
        self.0.note(vec![
            text("follower"),
            text("stop"),
            key.cloned().unwrap_or(Value::Null),
            text(reason.as_str()),
        ]);
        self.live()
            .is_some_and(|shown| key.is_none_or(|key| car_machine::pyval::eq(&shown.key, key)))
    }
    fn drain(&self, capability: &str) -> Vec<Ended> {
        let mut ends = self.0.ends.lock().unwrap_or_else(PoisonError::into_inner);
        let (taken, kept): (Vec<Ended>, Vec<Ended>) =
            ends.drain(..).partition(|end| end.capability == capability);
        *ends = kept;
        taken
    }
    fn follower(&self) -> Arc<Follower> {
        self.0.real.clone()
    }
}

struct FakeTurns(Arc<Inner>);

impl TurnsReader for FakeTurns {
    fn latest(&self, thread_id: &Value) -> Result<Option<Turn>, Unreadable> {
        self.0
            .note(vec![text("turns"), text("latest"), thread_id.clone()]);
        let found = match thread_id {
            Value::Str(thread) => {
                get(&self.0.seam("turns"), thread.as_str().unwrap_or_default()).clone()
            }
            _ => Value::Null,
        };
        if is_raise(&found) {
            return Err(Unreadable);
        }
        if matches!(found, Value::Null) {
            return Ok(None);
        }
        Ok(Some(turn_of(&found)))
    }

    fn turn_code(&self, thread_id: &Value, turn_id: &Value) -> Result<Value, Unreadable> {
        self.0.note(vec![
            text("turns"),
            text("turn_code"),
            thread_id.clone(),
            turn_id.clone(),
        ]);
        let name = format!("{} {}", python_str(thread_id), python_str(turn_id));
        let found = get(&self.0.seam("codes"), &name).clone();
        if is_raise(&found) {
            return Err(Unreadable);
        }
        Ok(found.clone())
    }
}

/// A turn of the scenario's (`turns`), as the reference's fake makes it.
fn turn_of(found: &Value) -> Turn {
    let kinds = match get(found, "kinds") {
        Value::Array(pairs) => pairs
            .iter()
            .filter_map(|pair| match pair {
                Value::Array(pair) => Some((
                    pair.first()?.as_text()?.to_owned(),
                    pair.get(1).map_or(0, |count| number(count) as i64),
                )),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Turn {
        turn_id: get(found, "turn_id")
            .as_text()
            .unwrap_or_default()
            .to_owned(),
        status: get(found, "status")
            .as_text()
            .unwrap_or_default()
            .to_owned(),
        errored: car_machine::pyval::truthy(get(found, "errored")),
        completed_at: match get(found, "completed_at") {
            Value::Null => None,
            other => Some(number(other) as i64),
        },
        final_agent: car_machine::pyval::truthy(get(found, "final_agent")),
        ordinal: number(get(found, "ordinal")) as i128,
        kinds,
        started_at: None,
    }
}

/// `"%s" % value` for the values a scenario hands (a text, None, a number).
fn python_str(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().unwrap_or_default().to_owned(),
        Value::Null => "None".to_owned(),
        Value::Int(int) => int.to_string(),
        other => format!("{other:?}"),
    }
}

/// The continuation family's looks of the scenario's (`recent`, `between`, `plans`, `goals`, `own`, `children`).
struct FakeLooks(Arc<Inner>);

fn raise_or<T>(found: &Value, then: impl FnOnce(&Value) -> T) -> Result<T, LookUnreadable> {
    if is_raise(found) {
        Err(LookUnreadable)
    } else {
        Ok(then(found))
    }
}

fn of_thread(map: &Value, thread: &Value) -> Option<Value> {
    match (map, thread) {
        (Value::Object(map), Value::Str(thread)) => {
            map.get(thread.as_str().unwrap_or_default()).cloned()
        }
        _ => None,
    }
}

impl Looks for FakeLooks {
    fn recent(&self, since: f64) -> Result<Vec<Value>, LookUnreadable> {
        self.0
            .note(vec![text("turns"), text("recent"), Value::Float(since)]);
        raise_or(&self.0.seam("recent"), |found| match found {
            Value::Array(items) => items.clone(),
            _ => Vec::new(),
        })
    }
    fn latest(&self, thread_id: &Value) -> Result<Option<Turn>, LookUnreadable> {
        FakeTurns(self.0.clone())
            .latest(thread_id)
            .map_err(|_| LookUnreadable)
    }
    fn between(
        &self,
        thread_id: &Value,
        after: &Value,
        before: &Value,
    ) -> Result<i64, LookUnreadable> {
        self.0.note(vec![
            text("turns"),
            text("between"),
            thread_id.clone(),
            after.clone(),
            before.clone(),
        ]);
        let found = of_thread(&self.0.seam("between"), thread_id).unwrap_or(Value::from(0));
        raise_or(&found, |found| number(found) as i64)
    }
    fn plan_statuses(&self, thread_id: &Value) -> Result<Option<Vec<String>>, LookUnreadable> {
        self.0.note(vec![
            text("turns"),
            text("plan_statuses"),
            thread_id.clone(),
        ]);
        let found = of_thread(&self.0.seam("plans"), thread_id).unwrap_or(Value::Null);
        raise_or(&found, |found| match found {
            Value::Array(items) => Some(
                items
                    .iter()
                    .map(|item| item.as_text().unwrap_or_default().to_owned())
                    .collect(),
            ),
            _ => None,
        })
    }
    fn goal(&self, thread_id: &Value) -> Result<Option<String>, LookUnreadable> {
        self.0
            .note(vec![text("goals"), text("read"), thread_id.clone()]);
        let found = of_thread(&self.0.seam("goals"), thread_id).unwrap_or(Value::Null);
        raise_or(&found, |found| match found {
            Value::Object(_) => get(found, "status").as_text().map(str::to_owned),
            other => other.as_text().map(str::to_owned),
        })
    }
    fn own(&self, thread_id: &Value, widened: bool) -> Result<bool, LookUnreadable> {
        let words = if widened {
            vec![text("every_desktop")]
        } else {
            Vec::new()
        };
        self.0.note(vec![
            text("source"),
            text("latest"),
            thread_id.clone(),
            Value::Array(words),
        ]);
        let found = of_thread(&self.0.seam("own"), thread_id).unwrap_or(Value::Bool(true));
        raise_or(&found, car_machine::pyval::truthy)
    }
    fn children(&self, parent: &Value) -> Result<Vec<Child>, LookUnreadable> {
        self.0
            .note(vec![text("lineage"), text("children"), parent.clone()]);
        let found = of_thread(&self.0.seam("children"), parent).unwrap_or(Value::Array(Vec::new()));
        raise_or(&found, |found| match found {
            Value::Array(items) => items
                .iter()
                .map(|child| Child {
                    thread_id: get(child, "thread_id")
                        .as_text()
                        .unwrap_or_default()
                        .to_owned(),
                    turn_id: get(child, "turn_id").clone(),
                    status: get(child, "status").clone(),
                    category: get(child, "category").clone(),
                })
                .collect(),
            _ => Vec::new(),
        })
    }
}

/// A session of the scenario's: `call` answers from `session.answers`; a session with no `submit` of its own is called
/// whole at once in the reference (`protocol.submitted`), so `submit` calls and `receive` hands back what it got.
struct FakeSession(Arc<Inner>, Option<Result<Value, SessionError>>);

impl Channel for FakeSession {
    fn enter(&mut self) -> Result<(), SessionError> {
        self.0.note(vec![text("session"), text("enter")]);
        if is_raise(get(&self.0.seam("session"), "enter")) {
            return Err(SessionError::Raised("RuntimeError"));
        }
        Ok(())
    }
    fn submit(&mut self, method: &str, params: Option<Value>) -> Result<i64, SessionError> {
        let got = self.call(method, params);
        self.1 = Some(got);
        Ok(0)
    }
    fn receive(&mut self, _: &str, _: i64, _: Option<&Value>) -> Result<Value, SessionError> {
        self.1
            .take()
            .unwrap_or(Err(SessionError::Raised("RuntimeError")))
    }
    fn call(&mut self, method: &str, params: Option<Value>) -> Result<Value, SessionError> {
        self.0.note(vec![
            text("session"),
            text(method),
            params.unwrap_or(Value::Null),
        ]);
        let answers = match get(get(&self.0.seam("session"), "answers"), method) {
            Value::Array(answers) if !answers.is_empty() => answers.clone(),
            _ => vec![Value::Null],
        };
        let index = {
            let mut calls = self.0.calls.lock().unwrap_or_else(PoisonError::into_inner);
            let index = calls.entry(method.to_owned()).or_insert(0);
            let found = *index;
            *index += 1;
            found
        };
        let answer = answers[index.min(answers.len() - 1)].clone();
        if is_raise(&answer) {
            return Err(SessionError::Raised("RuntimeError"));
        }
        match answer.as_text() {
            Some("timeout") => return Err(SessionError::Adapter("protocol_timeout")),
            Some("refused") => return Err(SessionError::Refused),
            Some("no") => {
                return Err(SessionError::ByCodex {
                    method: method.to_owned(),
                    code: Some(-32600),
                });
            }
            _ => {}
        }
        Ok(answer)
    }
    fn drain_events(&mut self) -> Vec<Value> {
        Vec::new()
    }
    fn exit(&mut self) {
        self.0.note(vec![text("session"), text("exit")]);
    }
}

impl World {
    pub fn new(
        seams: Value,
        asked: Asked,
        clock: Arc<Mutex<f64>>,
        catalogs: &str,
        measured: Value,
    ) -> World {
        World(Arc::new(Inner {
            seams: Mutex::new(seams),
            asked,
            clock,
            calls: Mutex::new(HashMap::new()),
            shown: Mutex::new(None),
            ends: Mutex::new(Vec::new()),
            real: Follower::new(Arc::new(|| 0.0), 0.5),
            catalogs: Arc::new(Catalogs::new(catalogs, Box::new(|| "en".to_owned()))),
            measured,
            proof: Mutex::new(None),
        }))
    }

    /// The scenario's measurements as a table (each `{name: [verdict, engine]}` a known measurement and verdict).
    fn measured_table(&self) -> car_adv_policy::measured::Table {
        let mut table = car_adv_policy::measured::Table::new();
        if let Value::Object(map) = &self.0.measured {
            for (name, entry) in map.iter() {
                let (Some(measurement), Value::Array(pair)) = (
                    car_adv_machine::vocabulary::Measurement::parse(
                        name.as_str().unwrap_or_default(),
                    ),
                    entry,
                ) else {
                    continue;
                };
                let verdict = pair
                    .first()
                    .and_then(|found| found.as_text())
                    .and_then(car_adv_machine::vocabulary::Verdict::parse);
                let on = pair
                    .get(1)
                    .and_then(|found| found.as_text())
                    .unwrap_or_default()
                    .to_owned();
                if let Some(verdict) = verdict {
                    table.insert(measurement, (verdict, on));
                }
            }
        }
        table
    }

    /// keep_going's and subagent_parent's narrowed routes (seat nt-a, v0.6.27 beta.2): None - the plain world of
    /// v0.6.26, so every call is the reference's - unless the scenario's seams hold `local` (an object): then the
    /// measured table is the scenario's, `local.engine` the Codex in force (default the view's "0.155.0"; null: cannot
    /// be told; read at each call, so ["seam", "local", {...}] moves it; `local.table` false: the table cannot be read)
    /// and the evidence the installation's own file in the scenario's home. None of it is a call the reference makes,
    /// so none is noted.
    pub fn narrowing_in(&self, paths: &Paths) -> Option<car_adv::engine::narrowlook::Narrowing> {
        if !matches!(self.0.seam("local"), Value::Object(_)) {
            return None;
        }
        let table = self.measured_table();
        let (engine, readable) = (self.0.clone(), self.0.clone());
        let proof = Arc::clone(
            self.0
                .proof
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get_or_insert_with(|| {
                    Arc::new(car_adv::engine::localproof::LocalProof::real(paths))
                }),
        );
        Some(car_adv::engine::narrowlook::Narrowing {
            proof,
            engine: Arc::new(move || match &engine.seam("local") {
                Value::Object(map) => match map.get("engine") {
                    None => Some("0.155.0".to_owned()),
                    Some(found) => found.as_text().map(str::to_owned),
                },
                _ => None,
            }),
            table: Arc::new(move |_engine: Option<&str>| {
                match get(&readable.seam("local"), "table") {
                    Value::Bool(false) => None,
                    _ => Some(table.clone()),
                }
            }),
        })
    }

    fn opener(&self) -> Opener {
        let inner = self.0.clone();
        Box::new(move |capability: &str| -> Result<Box<dyn Channel>, ()> {
            inner.note(vec![text("session"), text("open"), text(capability)]);
            if is_raise(get(&inner.seam("session"), "open")) {
                return Err(());
            }
            Ok(Box::new(FakeSession(inner.clone(), None)))
        })
    }

    fn run_world(&self) -> RunWorld {
        let app = self.0.clone();
        let unheld = self.0.clone();
        let noted = self.0.clone();
        RunWorld {
            open: Arc::new(Mutex::new(self.opener())),
            follows: Arc::new(FakeFollower(self.0.clone())),
            app_running: Arc::new(move || -> AppLook {
                let app = app.clone();
                Box::new(move || {
                    app.note(vec![text("app"), text("running")]);
                    Ok(Value::Bool(false))
                })
            }),
            turns: Arc::new(FakeTurns(self.0.clone())),
            unheld_now: Arc::new(move |thread: &Value| {
                unheld.note(vec![text("unheld"), thread.clone()]);
                let found = unheld.seam("unheld");
                if is_raise(&found) {
                    return Err(());
                }
                Ok(if matches!(found, Value::Null) {
                    Value::Bool(true)
                } else {
                    found.clone()
                })
            }),
            on_route: Some(Arc::new(move |route: &HeadlessRun| {
                noted.note(vec![
                    text("route"),
                    text(&route.capability),
                    route.key.clone(),
                    Value::Float(route.seconds),
                    text(route.mode),
                ]);
            })),
        }
    }

    /// One seam of the scenario's, as it stands now.
    pub fn seam(&self, name: &str) -> Value {
        self.0.seam(name)
    }

    /// The continuation family's world: the scenario's looks and the shipped catalogs' words (in English).
    pub fn look_world(&self) -> LookWorld {
        let catalogs = self.0.catalogs.clone();
        let words: Words = Arc::new(
            move |key: &str, locale: Option<&str>, fields: &[(&str, String)]| {
                catalogs.text(key, locale, fields).ok().flatten()
            },
        );
        LookWorld {
            looks: Arc::new(FakeLooks(self.0.clone())),
            words,
        }
    }

    /// goal_continuation's world: the scenario's session and goals, M2b from its measurements, its clock.
    pub fn goal_world(&self) -> GoalWorld {
        self.goal_world_in(None)
    }

    /// goal_continuation's world made in `paths` (seat GF4, #70's Goal try): the plain world of v0.6.26 - no seam for the
    /// try, so every call is the reference's - unless the scenario's seams hold `try` (an object): then M2b is the
    /// route's word over the scenario's measurements (`try.auto` {m2b: pass|fail|unknown}: the automatic check's result),
    /// `try.held` says whether the app holds each conversation ({thread: bool | null}, or one bool for every thread),
    /// `try.engine` is the Codex in force (default the view's "0.155.0"; null: cannot be told) and the tries are the
    /// installation's own file in the scenario's home. The three are read at each call, so a step that replaces the seam
    /// moves them (["seam", "try", {...}]). None of them is a call the reference makes, so none is noted.
    pub fn goal_world_in(&self, paths: Option<&Paths>) -> GoalWorld {
        let mut world = self.plain_goal_world();
        let Some(paths) = paths else { return world };
        if !matches!(self.0.seam("try"), Value::Object(_)) {
            return world;
        }
        let mut table = car_adv_policy::measured::Table::new();
        if let Value::Object(map) = &self.0.measured {
            for (name, entry) in map.iter() {
                let (Some(measurement), Value::Array(pair)) = (
                    car_adv_machine::vocabulary::Measurement::parse(
                        name.as_str().unwrap_or_default(),
                    ),
                    entry,
                ) else {
                    continue;
                };
                let verdict = pair
                    .first()
                    .and_then(|found| found.as_text())
                    .and_then(car_adv_machine::vocabulary::Verdict::parse);
                let on = pair
                    .get(1)
                    .and_then(|found| found.as_text())
                    .unwrap_or_default()
                    .to_owned();
                if let Some(verdict) = verdict {
                    table.insert(measurement, (verdict, on));
                }
            }
        }
        let (route, held, engine) = (self.0.clone(), self.0.clone(), self.0.clone());
        world.m2b = Arc::new(move || {
            let mut checked = car_adv_codex::autocheck::Results::new();
            let seam = route.seam("try");
            let auto = get(get(&seam, "auto"), "m2b");
            if let Some(result) = auto
                .as_text()
                .and_then(car_adv_machine::vocabulary::AutoResult::parse)
            {
                checked.insert(car_adv_machine::vocabulary::Measurement::M2b, result);
            }
            m2b_word(Some("0.155.0"), &table, &checked)
        });
        world.held = Arc::new(move |thread: &Value| match get(&held.seam("try"), "held") {
            Value::Bool(found) => Some(*found),
            map => match of_thread(map, thread) {
                Some(Value::Bool(found)) => Some(found),
                _ => None,
            },
        });
        world.engine = Arc::new(move || match &engine.seam("try") {
            Value::Object(map) => match map.get("engine") {
                None => Some("0.155.0".to_owned()),
                Some(found) => found.as_text().map(str::to_owned),
            },
            _ => None,
        });
        world.tries = Some(Arc::new(GoalTries::real(paths)));
        world
    }

    fn plain_goal_world(&self) -> GoalWorld {
        let goals = self.0.clone();
        let clock = self.0.clock.clone();
        let entry = match get(&self.0.measured, "m2b") {
            Value::Array(pair) if pair.len() == 2 => Some((
                pair[0].as_text().unwrap_or_default().to_owned(),
                pair[1].as_text().unwrap_or_default().to_owned(),
            )),
            _ => None,
        };
        let passed = m2b_passed(
            Some("0.155.0"),
            entry
                .as_ref()
                .map(|(verdict, on)| (verdict.as_str(), on.as_str())),
        );
        GoalWorld {
            open: Arc::new(Mutex::new(self.opener())),
            goal: Arc::new(move |thread: &Value| {
                goals.note(vec![text("goals"), text("read"), thread.clone()]);
                let mut found = of_thread(&goals.seam("goals"), thread).unwrap_or(Value::Null);
                if let Value::Array(list) = &found {
                    let name = format!("goals {}", python_str(thread));
                    let index = {
                        let mut calls = goals.calls.lock().unwrap_or_else(PoisonError::into_inner);
                        let index = calls.entry(name).or_insert(0);
                        let held = *index;
                        *index += 1;
                        held
                    };
                    found = match list.len() {
                        0 => Value::Null,
                        count => list[index.min(count - 1)].clone(),
                    };
                }
                match &found {
                    Value::Str(status) if status.as_str() != Some("raise") => Some(GoalSeen {
                        goal_id: "g".to_owned(),
                        status: status.as_str().unwrap_or_default().to_owned(),
                    }),
                    Value::Object(_) => Some(GoalSeen {
                        goal_id: get(&found, "goal_id")
                            .as_text()
                            .unwrap_or_default()
                            .to_owned(),
                        status: get(&found, "status")
                            .as_text()
                            .unwrap_or_default()
                            .to_owned(),
                    }),
                    _ => None,
                }
            }),
            m2b: Arc::new(move || M2bWord::of_pass(passed)),
            clock: Arc::new(move || *clock.lock().unwrap_or_else(PoisonError::into_inner)),
            // v0.6.26's world has no seam for the Goal try (seat GF2): nothing is tried, as the reference.
            held: Arc::new(|_| None),
            engine: Arc::new(|| None),
            tries: None,
        }
    }

    /// steer_send's world: the scenario's `steer` seam (write, status, started, holders, held), each look noted.
    pub fn steer_world(&self) -> SteerWorld {
        let (write, status, started, holders, held) = (
            self.0.clone(),
            self.0.clone(),
            self.0.clone(),
            self.0.clone(),
            self.0.clone(),
        );
        SteerWorld {
            home: Arc::new(|| Ok(())),
            steer: Arc::new(
                move |thread: &Value, words: &Value, client: &Value, _guards| {
                    write.note(vec![
                        text("steer"),
                        text("write"),
                        thread.clone(),
                        words.clone(),
                        client.clone(),
                    ]);
                    match get(&write.seam("steer"), "write") {
                        found if is_raise(found) => Err(()),
                        Value::Str(word) => Ok(word.as_str().unwrap_or_default().to_owned()),
                        _ => Ok("steered".to_owned()),
                    }
                },
            ),
            status: Arc::new(move |thread: &Value| {
                status.note(vec![text("steer"), text("status"), thread.clone()]);
                of_thread(get(&status.seam("steer"), "status"), thread)
                    .and_then(|found| found.as_text().map(str::to_owned))
            }),
            started: Arc::new(move |thread: &Value| {
                started.note(vec![text("steer"), text("started"), thread.clone()]);
                of_thread(get(&started.seam("steer"), "started"), thread).unwrap_or(Value::Null)
            }),
            holders: Arc::new(move |thread: &Value| {
                holders.note(vec![text("steer"), text("holders"), thread.clone()]);
                match &of_thread(get(&holders.seam("steer"), "holders"), thread) {
                    Some(Value::Int(count)) => count.as_i64(),
                    _ => None,
                }
            }),
            app_holds: Arc::new(move |thread: &Value| {
                held.note(vec![text("steer"), text("held"), thread.clone()]);
                matches!(
                    of_thread(get(&held.seam("steer"), "held"), thread),
                    Some(Value::Bool(true))
                )
            }),
        }
    }

    /// open_to_send's world: the scenario's PC (`pc`: idle, handler, running, link, holds), each look noted.
    pub fn open_world(&self) -> OpenWorld {
        let (idle, handler, running, link, holds) = (
            self.0.clone(),
            self.0.clone(),
            self.0.clone(),
            self.0.clone(),
            self.0.clone(),
        );
        OpenWorld {
            idle_seconds: Arc::new(move || {
                idle.note(vec![text("pc"), text("idle")]);
                match get(&idle.seam("pc"), "idle") {
                    Value::Null => None,
                    found => Some(number(found)),
                }
            }),
            handler_registered: Arc::new(move || {
                handler.note(vec![text("pc"), text("handler")]);
                matches!(get(&handler.seam("pc"), "handler"), Value::Bool(true))
            }),
            app_running: Arc::new(move || {
                running.note(vec![text("pc"), text("running")]);
                match get(&running.seam("pc"), "running") {
                    Value::Bool(found) => Some(*found),
                    _ => None,
                }
            }),
            open_link: Arc::new(move |thread: &Value| {
                link.note(vec![text("pc"), text("link"), thread.clone()]);
                match get(&link.seam("pc"), "link") {
                    found if is_raise(found) => Err(()),
                    Value::Bool(found) => Ok(*found),
                    _ => Ok(false),
                }
            }),
            app_holds: Arc::new(move |thread: &Value| {
                holds.note(vec![text("pc"), text("holds"), thread.clone()]);
                match of_thread(get(&holds.seam("pc"), "holds"), thread) {
                    Some(Value::Bool(found)) => Some(found),
                    _ => None,
                }
            }),
        }
    }

    /// Seat nt-b: the v0.6.27 beta.2 narrowing a scenario names with its `local` seam - `local.engine` the Codex in
    /// force (default the view's "0.155.0"; null: cannot be told), the scenario's measurements as the table, and the
    /// home's own `localproof.json`. None of it is a call the reference makes, so none is noted.
    pub fn narrowing(&self, paths: &Paths) -> car_adv::engine::narrowed::Narrowing {
        let mut table = car_adv_policy::measured::Table::new();
        if let Value::Object(map) = &self.0.measured {
            for (name, entry) in map.iter() {
                let (Some(measurement), Value::Array(pair)) = (
                    car_adv_machine::vocabulary::Measurement::parse(
                        name.as_str().unwrap_or_default(),
                    ),
                    entry,
                ) else {
                    continue;
                };
                let verdict = pair
                    .first()
                    .and_then(|found| found.as_text())
                    .and_then(car_adv_machine::vocabulary::Verdict::parse);
                let on = pair
                    .get(1)
                    .and_then(|found| found.as_text())
                    .unwrap_or_default()
                    .to_owned();
                if let Some(verdict) = verdict {
                    table.insert(measurement, (verdict, on));
                }
            }
        }
        let engine = self.0.clone();
        car_adv::engine::narrowed::Narrowing {
            engine: Arc::new(move || match get(&engine.seam("local"), "engine") {
                Value::Null if !has(&engine.seam("local"), "engine") => Some("0.155.0".to_owned()),
                found => found.as_text().map(str::to_owned),
            }),
            table: Arc::new(move |_| Some(table.clone())),
            proof: Arc::new(car_adv::engine::localproof::LocalProof::real(paths)),
        }
    }

    /// `definition.make(paths)`: the edition's own code, with the scenario's fakes where it takes them.
    pub fn make(&self, definition: &CapabilityDef, paths: &Paths) -> Option<Box<dyn Code>> {
        use car_adv::engine;
        match definition.id.as_str() {
            "headless_run" => engine::headless::make_with(paths, self.run_world()),
            "empty_response" => engine::emptyreply::make_with(paths, self.look_world()),
            "keep_going" => match self.narrowing_in(paths) {
                Some(narrowing) => {
                    engine::keepgoing::make_narrowed(paths, self.look_world(), narrowing)
                }
                None => engine::keepgoing::make_with(paths, self.look_world()),
            },
            "subagent_parent" => match self.narrowing_in(paths) {
                Some(narrowing) => {
                    engine::subagent::make_narrowed(paths, self.look_world(), narrowing)
                }
                None => engine::subagent::make_with(paths, self.look_world()),
            },
            "goal_continuation" => engine::goal::make_with(paths, self.goal_world_in(Some(paths))),
            // v0.6.27 beta.2 (seat nt-b): the narrowing only where the scenario names the `local` seam (the reference
            // has none, so every other scenario is v0.6.26's two at most).
            "parallel_dispatch" if matches!(self.0.seam("local"), Value::Object(_)) => {
                engine::parallel::make_with(paths, self.narrowing(paths))
            }
            "queue_for_open" => engine::foropen::make_with(paths, self.goal_world().goal),
            "open_to_send" => engine::opentarget::make_with(paths, self.open_world()),
            "steer_send" => engine::steer::make_with(paths, self.steer_world()),
            "codex_chat" => engine::chat::make_with(paths, Arc::new(Mutex::new(self.opener()))),
            "prompt_queue" => {
                let running = self.0.clone();
                engine::promptqueue::make_with(
                    paths,
                    Arc::new(Mutex::new(self.opener())),
                    Arc::new(move |thread: &Value| {
                        running.note(vec![text("turns"), text("running"), thread.clone()]);
                        match of_thread(&running.seam("running"), thread) {
                            Some(Value::Bool(found)) => Some(found),
                            Some(Value::Null) => None,
                            None => Some(false),
                            Some(_) => None,
                        }
                    }),
                )
            }
            "marker_free_continuation" => {
                engine::markerfree::make_with(paths, Arc::new(Mutex::new(self.opener())))
            }
            "compact_continue" => engine::compact::make_with(paths, self.run_world()),
            "model_fallback" => engine::fallback::make_with(paths, self.run_world()),
            "codex_retry_settings" => {
                let clock = self.0.clock.clone();
                engine::retries::make_with(
                    paths,
                    Arc::new(Mutex::new(self.opener())),
                    Arc::new(move || *clock.lock().unwrap_or_else(PoisonError::into_inner)),
                )
            }
            _ => car_adv::capabilities::make(definition, paths),
        }
    }

    /// A step that moves a fake: None for an op it does not know.
    pub fn step(
        &self,
        op: &str,
        args: &[Value],
        state: &car_adv_store::state::session::AdvancedState,
    ) -> Option<Result<Value, String>> {
        let arg = |index: usize| args.get(index).cloned().unwrap_or(Value::Null);
        match op {
            "seam" => {
                let name = arg(0).as_text().unwrap_or_default().to_owned();
                let mut seams = self.0.seams.lock().unwrap_or_else(PoisonError::into_inner);
                if !matches!(*seams, Value::Object(_)) {
                    *seams = Value::Object(car_machine::json::Map::new());
                }
                if let Value::Object(map) = &mut *seams {
                    map.insert(name.as_str().into(), arg(1));
                }
                Some(Ok(Value::Null))
            }
            "flag" => {
                if arg(0).as_text() == Some("empty_refused") {
                    car_adv_codex::codex::headless::EMPTY_REFUSED
                        .store(car_machine::pyval::truthy(&arg(1)), Ordering::SeqCst);
                }
                Some(Ok(Value::Null))
            }
            "live" => {
                let shown = match arg(0) {
                    Value::Null => None,
                    found => Some(Shown {
                        key: get(&found, "key").clone(),
                        capability: get(&found, "capability")
                            .as_text()
                            .unwrap_or_default()
                            .to_owned(),
                        thread_id: get(&found, "thread_id").clone(),
                        started_at: number(get(&found, "started_at")),
                        ends_by: number(get(&found, "ends_by")),
                    }),
                };
                *self.0.shown.lock().unwrap_or_else(PoisonError::into_inner) = shown;
                Some(Ok(Value::Null))
            }
            "told" => {
                let end = RunEnd::parse(arg(2).as_text().unwrap_or_default())?;
                self.0
                    .ends
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(Ended {
                        key: arg(0),
                        capability: arg(1).as_text().unwrap_or_default().to_owned(),
                        end,
                        model_restored: match arg(3) {
                            Value::Bool(said) => Some(said),
                            _ => None,
                        },
                    });
                Some(Ok(Value::Null))
            }
            "override" => Some(
                state
                    .add_override(&arg(0), &arg(1), &arg(2), &Value::Null)
                    .map(Value::Bool)
                    .map_err(|error| error.class().to_owned()),
            ),
            "steer_add" => Some(
                state
                    .add_steer(&arg(0), &arg(1), &arg(2), &Value::Null, &Value::Null)
                    .map(Value::from)
                    .map_err(|error| error.class().to_owned()),
            ),
            "prompt_add" => {
                let mut when = car_adv_store::state::prompts::When::default();
                let given = arg(3);
                for (name, slot) in [
                    ("at", &mut when.at),
                    ("every", &mut when.every),
                    ("occurrences", &mut when.occurrences),
                    ("until", &mut when.until),
                    ("depends", &mut when.depends),
                    ("while_running", &mut when.while_running),
                ] {
                    if let Value::Object(map) = &given
                        && let Some(found) = map.get(name)
                    {
                        *slot = found.clone();
                    }
                }
                Some(
                    state
                        .add_prompt(&arg(0), &arg(1), &arg(2), &when)
                        .map(Value::from)
                        .map_err(|error| error.class().to_owned()),
                )
            }
            "chat_add" => Some(
                state
                    .add_chat(&arg(0), &arg(1), &arg(2), &Value::Null)
                    .map(Value::from)
                    .map_err(|error| error.class().to_owned()),
            ),
            "rule" => {
                let generation = state
                    .meta()
                    .ok()
                    .and_then(|meta| meta.get("generation").cloned())
                    .unwrap_or(Value::Null);
                Some(
                    state
                        .add_rule(
                            &arg(0),
                            &arg(1),
                            &arg(2),
                            &arg(3),
                            &generation,
                            &text("dashboard"),
                            &Value::Null,
                        )
                        .map(|(rule, generation)| Value::Array(vec![Value::from(rule), generation]))
                        .map_err(|error| error.class().to_owned()),
                )
            }
            "admit" => Some(
                state
                    .admit(
                        &arg(0),
                        &arg(1),
                        &arg(2),
                        &arg(3),
                        &Value::Null,
                        &Value::Null,
                    )
                    .map(Value::Bool)
                    .map_err(|error| error.class().to_owned()),
            ),
            "keep" => Some(
                state
                    .set_keep_going(&arg(0), &arg(1), &Value::Null)
                    .map(|()| Value::Null)
                    .map_err(|error| error.class().to_owned()),
            ),
            "kept_used" => Some(
                state
                    .keep_going_used(&arg(0), &Value::Null)
                    .map(Value::Bool)
                    .map_err(|error| error.class().to_owned()),
            ),
            "stop_request" => Some(
                state
                    .run_stop(&arg(0), &Value::Null)
                    .map(Value::Bool)
                    .map_err(|_| "StateError".to_owned()),
            ),
            "owe" => Some(
                state
                    .run_owed(&arg(0), &arg(1), &arg(2), &arg(3), &arg(4), &arg(5))
                    .map(|()| Value::Null)
                    .map_err(|_| "StateError".to_owned()),
            ),
            "retry_settings" => {
                let now = *self.0.clock.lock().unwrap_or_else(PoisonError::into_inner);
                Some(Ok(Value::Array(
                    car_adv::engine::retries::in_force(Some(now))
                        .into_iter()
                        .map(|(key, value)| Value::Array(vec![text(&key), text(&value)]))
                        .collect(),
                )))
            }
            _ => None,
        }
    }
}

trait AsText {
    fn as_text(&self) -> Option<&str>;
}

impl AsText for Value {
    fn as_text(&self) -> Option<&str> {
        match self {
            Value::Str(text) => text.as_str(),
            _ => None,
        }
    }
}
