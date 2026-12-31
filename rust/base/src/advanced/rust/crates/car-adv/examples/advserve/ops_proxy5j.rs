//! advserve's calls of seat proxy5j (proxy completion part 5, the P11-host files): call `p5j`, `owner` the session of
//! the runtime or state it is of, `session` the test's own connection it runs on (advproxy `proxy5j_ledger.Asked`).
//!
//! The test's own sqlite3 connection - core's claim's (`_LedgerConnection`, inside its `BEGIN IMMEDIATE` and under
//! its authorizer), or one a test made itself (`sqlite3.connect(":memory:")`) - stays in the test's process. car-adv
//! runs on it here through car-adv's test seam `state::sql::run_elsewhere`: a connection of this process's own
//! (in memory, empty, never read) stands for it, and every statement car-adv's ledger and state run on that stand-in
//! is asked of the test's connection (`{"ask": "sql"}`: the statement and its parameters as car-adv binds them; the
//! columns, the rows, the rows changed and the last rowid back, or the class sqlite3 raised), in order and inside the
//! test's own transaction. So what the reference reads and writes on core's connection car-adv reads and writes there,
//! and it commits or is taken back with core's own claim.
//!
//! * `runtime.claim` - `Runtime.claim(connection, record, now, carried)` (P11): car-adv's `Runtime::claim` on the
//!   claim's connection; where the test replaced the runtime's ledger's `claim` (`replaced`), car-adv's seam
//!   `runtime::claim::with_replaced_claim` asks the test's replacement (`{"ask": "ledger_claim"}`) in its place.
//! * `ledger.claim` / `ledger.record` - `runtime.ledger.claim(connection, record, now, acted, verified=...,
//!   unvouched=...)` and `.record(connection, record, now)`: car-adv's `ClaimLedger` on that connection.
//! * `state.on` - a state method a test calls with a connection (`attach`, `claim_record`, `record_spend`,
//!   `claim_time`, `counts`): car-adv's on that connection.

use std::rc::Rc;

use car_adv::runtime::claim::with_replaced_claim;
use car_adv_store::ledger::Answer;
use car_adv_store::state::sql::{Elsewhere, Ran, run_elsewhere};
use car_adv_store::state::{AdvancedState, Error, spend};
use car_machine::json::{Map, Str, Value};
use rusqlite::Connection;

use crate::wire::{self, field, text, word};
use crate::{Fault, Kind, float, integer, list, object, point_of};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

/// A class name the test said, as car-adv's errors keep one (a `&'static str`): the few the reference raises here by
/// name, any other leaked once (a test process makes a handful).
fn class_of(class: &str) -> &'static str {
    const KNOWN: [&str; 12] = [
        "OperationalError",
        "IntegrityError",
        "ProgrammingError",
        "DatabaseError",
        "InterfaceError",
        "DataError",
        "InternalError",
        "NotSupportedError",
        "StateError",
        "AttributeError",
        "TypeError",
        "ValueError",
    ];
    KNOWN
        .iter()
        .find(|known| **known == class)
        .copied()
        .unwrap_or_else(|| Box::leak(class.to_owned().into_boxed_str()))
}

/// sqlite3's raise as car-adv's SQLite error, by the class `state::errors::sqlite_class` reads back: a constraint
/// IntegrityError, a binding ProgrammingError, the rest OperationalError (sqlite3's DatabaseError and its other
/// subclasses read as OperationalError there too: car-adv's own SQLite errors have no other class).
fn sqlite_error(class: &str, message: &str) -> Error {
    let failure = |code: i32| {
        rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), Some(message.to_owned()))
    };
    Error::Sqlite(match class {
        "IntegrityError" => failure(rusqlite::ffi::SQLITE_CONSTRAINT),
        "ProgrammingError" => {
            rusqlite::Error::ToSqlConversionFailure(Box::from(message.to_owned()))
        }
        _ => failure(rusqlite::ffi::SQLITE_ERROR),
    })
}

/// The test's connection of session `session`, asked.
struct Asked {
    session: Value,
}

impl Asked {
    fn ask(&self, kind: &str, mut fields: Vec<(&str, Value)>) -> Result<Value, Error> {
        fields.insert(0, ("session", self.session.clone()));
        wire::ask(kind, fields).map_err(|raised| Error::python(class_of(&raised.class), ""))
    }
}

impl Elsewhere for Asked {
    fn run(&self, sql: &str, parameters: &[Value]) -> Result<Ran, Error> {
        let answer = self.ask(
            "sql",
            vec![
                ("sql", text(sql)),
                ("args", Value::Array(parameters.to_vec())),
            ],
        )?;
        if let Some(class) = word(field(&answer, "raised")) {
            let message = word(field(&answer, "message")).unwrap_or_default();
            return Err(sqlite_error(class, message));
        }
        Ok(Ran {
            columns: list(field(&answer, "columns"))
                .iter()
                .map(|name| word(name).unwrap_or_default().to_owned())
                .collect(),
            rows: list(field(&answer, "rows")).iter().map(list).collect(),
            changes: u64::try_from(integer(field(&answer, "changes"))).unwrap_or(0),
            rowid: integer(field(&answer, "rowid")),
        })
    }

    fn autocommit(&self) -> bool {
        matches!(
            self.ask("sql_autocommit", Vec::new()),
            Ok(Value::Bool(true))
        )
    }
}

/// `body` handed a stand-in whose statements the test's connection of `session` runs.
pub(crate) fn on_asked<R>(
    session: &Value,
    body: impl FnOnce(&Connection) -> R,
) -> Result<R, Fault> {
    let stand_in =
        Connection::open_in_memory().map_err(|_| Fault::new("OperationalError", "no stand-in"))?;
    let asked: Rc<dyn Elsewhere> = Rc::new(Asked {
        session: session.clone(),
    });
    Ok(run_elsewhere(&stand_in, asked, || body(&stand_in)))
}

fn said(answer: Answer) -> Value {
    match answer {
        Answer::Defer => object([("defer", Value::Bool(true))]),
        Answer::Hold => object([("word", text("hold"))]),
    }
}

/// The test's answer to a replaced `ledger.claim`: DEFER, a word (HOLD), or what it raised.
fn answered(answer: &Value) -> Result<Answer, Error> {
    if matches!(field(answer, "defer"), Value::Bool(true)) {
        return Ok(Answer::Defer);
    }
    match word(field(answer, "word")) {
        Some("hold") => Ok(Answer::Hold),
        // The reference's Runtime.claim hands on whatever its ledger answered; core takes anything but HOLD as a
        // grant, as it takes DEFER.
        _ => Ok(Answer::Defer),
    }
}

fn owner(line: &Value) -> Result<Rc<crate::Session>, Fault> {
    crate::session(&object([("session", field(line, "owner").clone())]))
}

/// The state of the owner's session: a runtime's own, or a state the test made.
fn with_state<R>(
    line: &Value,
    body: impl FnOnce(&AdvancedState) -> Result<R, Fault>,
) -> Result<R, Fault> {
    let owner = owner(line)?;
    match &owner.kind {
        Kind::Runtime(shared) => shared.clone().enter(|runtime| body(&runtime.state)),
        Kind::State(state) => body(state),
    }
}

fn keywords(value: &Value) -> Map {
    match value {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    }
}

/// A positional argument, else the keyword of that name.
fn given(args: &[Value], keywords: &Map, at: usize, name: &str) -> Value {
    args.get(at)
        .cloned()
        .or_else(|| keywords.get(name).cloned())
        .unwrap_or(Value::Null)
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let args = list(field(line, "args"));
    let session = field(line, "session").clone();
    match method.as_str() {
        "runtime.claim" => {
            let owner = owner(line)?;
            let Kind::Runtime(shared) = &owner.kind else {
                return Err(Fault::class("TypeError"));
            };
            let record = arg(&args, 0);
            let now = float(&arg(&args, 1));
            let mut carried = Vec::new();
            for each in list(&arg(&args, 2)) {
                carried.push(point_of(&each)?);
            }
            let replaced = matches!(arg(&args, 3), Value::Bool(true));
            let shared = shared.clone();
            let answered = on_asked(&session, |stand_in| {
                let claim = || {
                    shared.enter(|runtime| {
                        runtime.claim(&mut OnStandIn(stand_in), &record, now, &carried)
                    })
                };
                if !replaced {
                    return claim();
                }
                let asked = Asked {
                    session: session.clone(),
                };
                let replacement: Rc<car_adv::runtime::claim::ReplacedClaim> = Rc::new(
                    move |_connection, record, now, acted, verified, unvouched| {
                        let answer = asked.ask(
                            "ledger_claim",
                            vec![
                                ("record", record.clone()),
                                ("now", Value::Float(now)),
                                ("acted", acted.clone()),
                                ("verified", verified.clone()),
                                ("unvouched", Value::Bool(unvouched)),
                            ],
                        )?;
                        answered(&answer)
                    },
                );
                with_replaced_claim(replacement, claim)
            })??;
            Ok(match answered {
                Some(alternative) => object([("word", text(alternative.as_str()))]),
                None => object([("defer", Value::Bool(true))]),
            })
        }
        "ledger.claim" | "ledger.record" => {
            let owner = owner(line)?;
            let Kind::Runtime(shared) = &owner.kind else {
                return Err(Fault::class("TypeError"));
            };
            let shared = shared.clone();
            let found = on_asked(&session, |stand_in| {
                shared.enter(|runtime| {
                    let ledger = runtime.ledger();
                    if method == "ledger.record" {
                        ledger.record(stand_in, &arg(&args, 0), float(&arg(&args, 1)))
                    } else {
                        ledger.claim(
                            stand_in,
                            &arg(&args, 0),
                            float(&arg(&args, 1)),
                            &arg(&args, 2),
                            &arg(&args, 3),
                            car_machine::pyval::truthy(&arg(&args, 4)),
                        )
                    }
                })
            })?;
            Ok(said(found?))
        }
        "state.on" => {
            let name = word(&arg(&args, 0)).unwrap_or_default().to_owned();
            let rest = list(&arg(&args, 1));
            let named = keywords(&arg(&args, 2));
            let at = |index: usize, called: &str| given(&rest, &named, index, called);
            with_state(line, |state| {
                on_asked(&session, |stand_in| -> Result<Value, Error> {
                    match name.as_str() {
                        "attach" => state.attach(stand_in).map(Value::Bool),
                        "claim_record" => state
                            .claim_record(
                                stand_in,
                                &at(0, "record_id"),
                                &at(1, "now"),
                                car_machine::pyval::truthy(&at(2, "own_pace")),
                            )
                            .map(Value::Bool),
                        "record_spend" => state
                            .record_spend(
                                stand_in,
                                word(&at(0, "schema")).unwrap_or_default(),
                                &at(1, "capability"),
                                &at(2, "thread_id"),
                                &at(3, "interruption_id"),
                                &at(4, "now"),
                            )
                            .map(Value::from),
                        "claim_time" => spend::claim_time(
                            stand_in,
                            word(&at(0, "schema")).unwrap_or_default(),
                            &at(1, "interruption_id"),
                            &at(2, "now"),
                        )
                        .map(Value::Float),
                        "counts" => {
                            let paid: Vec<i64> = list(&at(4, "paid")).iter().map(integer).collect();
                            spend::counts(
                                stand_in,
                                word(&at(0, "schema")).unwrap_or_default(),
                                &at(1, "capability"),
                                &at(2, "thread_id"),
                                float(&at(3, "now")),
                                &paid,
                            )
                            .map(Value::Object)
                        }
                        other => Err(Error::python("AttributeError", other)),
                    }
                })?
                .map_err(Fault::from)
            })
        }
        "state.replaced" => {
            let owner = owner(line)?;
            let Kind::Runtime(shared) = &owner.kind else {
                return Err(Fault::class("TypeError"));
            };
            let name = word(&arg(&args, 0)).unwrap_or_default().to_owned();
            let on = matches!(arg(&args, 1), Value::Bool(true));
            shared.enter(|runtime| runtime.faults.replace_call(&name, on));
            Ok(Value::Null)
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

/// car-adv's `runtime::faults::install_replaced`, given once: a state method a test replaced with a function is asked
/// of the test (`{"ask": "p5j_replaced"}`, the runtime of the request being answered); what it raised is the state's
/// fault (`StaleGeneration` stale, any other a refusal of the state).
pub fn install() {
    car_adv_store::state::faults::install_replaced(Box::new(|method, keywords| {
        let Some(session) = crate::ops_proxy4b::current() else {
            return Err(car_adv_policy::seam::StateFault::State);
        };
        let mut said = Map::new();
        for (name, value) in keywords {
            said.insert(Str::new(name), value);
        }
        wire::ask(
            "p5j_replaced",
            vec![
                ("session", session),
                ("method", text(method)),
                ("kwargs", Value::Object(said)),
            ],
        )
        .map_err(|raised| match raised.class.as_str() {
            "StaleGeneration" => car_adv_policy::seam::StateFault::Stale,
            _ => car_adv_policy::seam::StateFault::State,
        })
    }));
}

/// The ledger `Runtime::claim` is handed: the stand-in's own connection, whose statements the test's connection runs.
struct OnStandIn<'a>(&'a Connection);

impl car_policy::plug::Ledger for OnStandIn<'_> {
    fn lend(&mut self, with: &mut dyn FnMut(&dyn std::any::Any)) -> bool {
        with(self.0);
        true
    }
}
