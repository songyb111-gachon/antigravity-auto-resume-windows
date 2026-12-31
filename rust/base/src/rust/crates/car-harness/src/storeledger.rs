//! `store.ledger` (seat nu-c, COVERAGE.md T2 #1 and #4): car-store's claim ledger (P11) and errand guard (P8) asked by a
//! scripted ledger, as `tests/rustdiff/diffs_store_ledger.py` asks the reference's store.
//!
//! The request is `{home, clock, steps}`; each step is one of
//! * `{"do": "store", "method", "args", "kwargs"}` - a store call as `store.script` makes it ([`crate::store::call`]);
//! * `{"do": "reserve_record", "record", "now", "ledger", "quiet_until"}` - `Store::reserve_record`;
//! * `{"do": "record_guard", "record", "now", "ledger"}` - `Store::record_guard`, the permission it yields;
//! * `{"do": "errand_guard", "held"}` - `Store::errand_guard` with `held` "none" (no held), a value (its truth is what
//!   `held()` says) or "raise" (`held()` raises RuntimeError), the permission and how often `held` was asked.
//!
//! A `ledger` is `null` (the standard edition's plug) or `{"statements": [[sql, parameters], ...], "answer"}`: a plug
//! whose `claim_ledger` runs each statement on the handle it is handed and writes down its rows (`["ok", rows]`) or the
//! class it raised (`["raised", class]`), then answers DEFER (`null`), raises (`"raise"`) or names a word (an
//! [`Alternative`], DEFER where the word is none). What the ledger was told - the record, the time, the points carried as
//! sorted words - is written down with what it ran. Every answer is the reference runner's, value for value.

use std::sync::{Arc, Mutex};

use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Alternative, Answer, Guarded, Hook, HookFailed, Ledger, Plug, Point};
use car_store::{Options, Store};

use crate::object;
use crate::store::raised;

/// The scripted ledger: its statements, its answer, and the log both write into.
struct Scripted {
    statements: Vec<(String, Vec<Value>)>,
    answer: Value,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl Plug for Scripted {
    fn claim_ledger(
        &self,
        connection: &mut dyn Ledger,
        record: &Value,
        now: f64,
        carried: &[Point],
    ) -> Hook<Alternative> {
        let mut ran = Vec::new();
        for (statement, parameters) in &self.statements {
            ran.push(match connection.execute(statement, parameters) {
                Ok(rows) => Value::Array(vec![
                    Value::from("ok"),
                    Value::Array(rows.into_iter().map(Value::Array).collect()),
                ]),
                Err(failed) => Value::Array(vec![Value::from("raised"), Value::from(failed.0)]),
            });
        }
        let mut words: Vec<&str> = carried.iter().map(|point| point.as_str()).collect();
        words.sort_unstable();
        self.asked
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(object([
                ("record", record.clone()),
                ("now", Value::Float(now)),
                (
                    "carried",
                    Value::Array(words.into_iter().map(Value::from).collect()),
                ),
                ("ran", Value::Array(ran)),
            ]));
        match &self.answer {
            Value::Str(word) if word.as_str() == Some("raise") => Err(HookFailed),
            Value::Str(word) => Ok(word
                .as_str()
                .and_then(Alternative::parse)
                .map_or(Answer::Defer, Answer::Is)),
            _ => Ok(Answer::Defer),
        }
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

/// The plug a step names, and the log it writes into.
fn ledger(spec: Option<&Value>) -> (Guarded, Arc<Mutex<Vec<Value>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let Some(Value::Object(spec)) = spec else {
        return (Guarded::null(), asked);
    };
    let statements = match spec.get("statements") {
        Some(Value::Array(each)) => each
            .iter()
            .map(|pair| match pair {
                Value::Array(parts) => (
                    parts.first().map(text).unwrap_or_default(),
                    match parts.get(1) {
                        Some(Value::Array(parameters)) => parameters.clone(),
                        _ => Vec::new(),
                    },
                ),
                _ => (String::new(), Vec::new()),
            })
            .collect(),
        _ => Vec::new(),
    };
    let plug = Scripted {
        statements,
        answer: spec.get("answer").cloned().unwrap_or(Value::Null),
        asked: Arc::clone(&asked),
    };
    (Guarded::new(Box::new(plug)), asked)
}

fn asked_of(asked: &Arc<Mutex<Vec<Value>>>) -> Value {
    Value::Array(
        asked
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone(),
    )
}

fn number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Float(number)) => *number,
        Some(Value::Int(number)) => number.as_i64().unwrap_or(0) as f64,
        _ => f64::NAN,
    }
}

fn record_of(step: &Map) -> Map {
    match step.get("record") {
        Some(Value::Object(record)) => record.clone(),
        _ => Map::new(),
    }
}

/// Python's truth of a JSON value `held()` answers.
fn truth(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::Int(number) => number.as_i64() != Some(0),
        Value::Float(number) => *number != 0.0,
        Value::Str(text) => !text.as_bytes().is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn step(store: &Store, step: &Map) -> Value {
    let answered = |answer: Value, asked: &Arc<Mutex<Vec<Value>>>| {
        object([("answer", answer), ("asked", asked_of(asked))])
    };
    match step.get("do").map(text).as_deref() {
        Some("store") => crate::store::call(store, step),
        Some("reserve_record") => {
            let (plug, asked) = ledger(step.get("ledger"));
            let quiet = match step.get("quiet_until") {
                None | Some(Value::Null) => None,
                found => Some(number(found)),
            };
            let answer =
                match store.reserve_record(&record_of(step), number(step.get("now")), &plug, quiet)
                {
                    Ok((claimed, gate, reason)) => Value::Array(vec![
                        Value::Bool(claimed),
                        gate.map_or(Value::Null, |gate| Value::from(gate.as_str())),
                        reason.map_or(Value::Null, |reason| Value::from(reason.as_str())),
                    ]),
                    Err(error) => raised(&error),
                };
            answered(answer, &asked)
        }
        Some("record_guard") => {
            let (plug, asked) = ledger(step.get("ledger"));
            let answer = match store.record_guard(
                &record_of(step),
                &plug,
                number(step.get("now")),
                |permitted| permitted,
            ) {
                Ok(permitted) => Value::Bool(permitted),
                Err(error) => raised(&error),
            };
            answered(answer, &asked)
        }
        Some("errand_guard") => {
            let spec = step.get("held").cloned().unwrap_or(Value::Null);
            let mut times = 0_i64;
            let none = matches!(&spec, Value::Str(word) if word.as_str() == Some("none"));
            let raises = matches!(&spec, Value::Str(word) if word.as_str() == Some("raise"));
            let mut held = || {
                times += 1;
                if raises {
                    Err("RuntimeError")
                } else {
                    Ok(truth(&spec))
                }
            };
            let found = if none {
                store.errand_guard(None, |permitted| permitted)
            } else {
                store.errand_guard(Some(&mut held), |permitted| permitted)
            };
            let answer = match found {
                Ok(permitted) => Value::Bool(permitted),
                Err(error) => raised(&error),
            };
            object([("answer", answer), ("held_asked", Value::from(times))])
        }
        _ => object([
            ("raised", Value::from("ValueError")),
            (
                "message",
                Value::from(text(step.get("do").unwrap_or(&Value::Null)).as_str()),
            ),
        ]),
    }
}

/// `store.ledger`: {open, steps}.
pub fn run(home: &std::path::Path, request: &Map) -> Value {
    let clock = number(request.get("clock"));
    let options = Options {
        migrate: true,
        check: true,
        clock: Box::new(move || clock),
        links: crate::links::for_store(),
    };
    let mut out = Map::new();
    let store = match Store::open_with(home, options) {
        Ok(store) => store,
        Err(error) => {
            out.insert(Str::new("open"), raised(&error));
            out.insert(Str::new("steps"), Value::Array(Vec::new()));
            return Value::Object(out);
        }
    };
    out.insert(Str::new("open"), Value::Null);
    let steps = match request.get("steps") {
        Some(Value::Array(steps)) => steps
            .iter()
            .map(|each| match each {
                Value::Object(each) => step(&store, each),
                _ => Value::Null,
            })
            .collect(),
        _ => Vec::new(),
    };
    out.insert(Str::new("steps"), Value::Array(steps));
    Value::Object(out)
}
