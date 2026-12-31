//! Seat proxy4a: a shipped capability's code a test made itself (`CapacityRetry(None)`, `EarlyReset(None)`), car-adv's,
//! one per forwarder (advproxy `proxy4a_codes.py`), by the forwarder's session: `{"call": "proxy4a", "method": "new" |
//! "bind" | "hook" | "attr"}`.
//!
//! `bind(scoped)` takes whatever the test hands: every read the code makes of its `Scoped` is asked of that object by
//! name (car-adv `state::standin`, over a state that is never opened) - a `Scoped` of the test's own class answers it
//! itself, the test's `state.scoped(...)` (advproxy `MadeScoped`) as car-adv's own Scoped over that state. Each hook is the
//! code's own (`admission`, `gate`, `schedule`, `rule_for`, `taken`); what it answers goes back as a runtime's hook
//! answer does. Only codes whose hooks are pure rules over their scope are made here: none of them reaches a file, a
//! process or Codex (refused.rs names them all BARE).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use car_adv::capabilities::{Binding, Code, Raised, Said};
use car_adv::engine::earlyreset::EarlyReset;
use car_adv::engine::{admitted, capacity, foropen, oncemore, parallel, sessions};
use car_adv_policy::registry::Registry;
use car_adv_store::state::AdvancedState;
use car_adv_store::state::scoped::Scoped;
use car_adv_store::state::standin;
use car_adv_store::state::standin::StandIn;
use car_config::Paths;
use car_machine::json::Value;
use car_policy::plug::Point;

use crate::proxied::int;
use crate::wire::{self, field, text, word};
use crate::{Fault, integer, list, object};

/// The codes a test may make itself here: each `make` read, its hooks pure rules over its scope.
pub const MADE: &[&str] = &[
    "capacity_retry",
    "structured_rules",
    "unknown_failure_budget",
    "codex_gave_up",
    "sign_in_retry",
    "once_more_when_unsure",
    "early_reset",
    // seat proxy4a2: BARE in refused.rs, answered from the record and the scope alone
    "other_sessions",
    "parallel_dispatch",
    "queue_for_open",
    // seat proxy5f: BARE in refused.rs, answered from the request the test's Scoped holds
    "send_now",
];

enum Made {
    Early(Box<EarlyReset>),
    Code(Box<dyn Code>),
}

impl Made {
    fn code(&mut self) -> &mut dyn Code {
        match self {
            Made::Early(code) => code.as_mut(),
            Made::Code(code) => code.as_mut(),
        }
    }
}

thread_local! {
    static CODES: RefCell<HashMap<i64, Made>> = RefCell::new(HashMap::new());
}

/// The forwarder of `session` is gone (the pipe's `close`).
pub fn forget(session: i64) {
    let gone = CODES.with(|codes| codes.borrow_mut().remove(&session));
    drop(gone);
}

pub(crate) fn paths_for(home: &str) -> Result<Paths, Fault> {
    car_config::Paths::new(
        Some(home),
        home,
        &|_| None,
        car_config::Os::here(false, Arc::new(crate::Links)),
    )
    .map_err(Fault::class)
}

/// A home no state can ever be made in: a folder under this program's own file, which cannot be created.
pub(crate) fn nowhere() -> String {
    std::env::current_exe()
        .unwrap_or_else(|_| PathBuf::from("advserve.exe"))
        .join("standin")
        .to_string_lossy()
        .into_owned()
}

fn make(capability: &str, paths: &Paths) -> Result<Made, Fault> {
    let made = match capability {
        "early_reset" => return Ok(Made::Early(Box::new(EarlyReset::new(paths.clone())))),
        "capacity_retry" => capacity::make(paths),
        "structured_rules" => admitted::make_structured_rules(paths),
        "unknown_failure_budget" => admitted::make_unknown_failure_budget(paths),
        "codex_gave_up" => admitted::make_codex_gave_up(paths),
        "sign_in_retry" => admitted::make_sign_in_retry(paths),
        "once_more_when_unsure" => oncemore::make(paths),
        "other_sessions" => sessions::make(paths),
        "parallel_dispatch" => parallel::make(paths),
        // no goals readable: the forwarder refuses a test's own `home=`
        "queue_for_open" => foropen::make(paths),
        "send_now" => car_adv::capabilities::sendnow::make(paths),
        _ => None,
    };
    made.map(Made::Code)
        .ok_or_else(|| Fault::new("TypeError", "advproxy: this code is not made here"))
}

// ------------------------------------------------------------------ the test's own Scoped

struct AskStandIn {
    session: i64,
}

impl StandIn for AskStandIn {
    fn call(&self, method: &str, args: Vec<Value>) -> car_adv_store::state::Result<Value> {
        wire::ask(
            "standin",
            vec![
                ("session", int(self.session)),
                ("method", text(method)),
                ("args", Value::Array(args)),
            ],
        )
        .map_err(|raised| standin::raised(&raised.class))
    }
}

pub(crate) fn standin_binding(session: i64, capability: &str) -> Result<Binding, Fault> {
    let asker = Arc::new(AskStandIn { session });
    let clock = asker.clone();
    let registry = Arc::new(Registry::new(Vec::new()).map_err(|_| Fault::class("RegistryError"))?);
    let mut state = AdvancedState::new(
        paths_for(&nowhere())?,
        registry,
        Box::new(move || {
            // `scoped.now()`: the test's object's answer, a number; anything else reads as no time at all
            match &clock.call("now", Vec::new()) {
                Ok(Value::Int(whole)) => whole.as_i64().map_or(f64::NAN, |each| each as f64),
                Ok(Value::Float(each)) => *each,
                _ => f64::NAN,
            }
        }),
        Arc::new(car_adv_platform::credentials::SystemTokens),
    );
    state.standin = Some(asker);
    let state = Arc::new(state);
    let capability_value = text(capability);
    Ok(Binding::scope(
        capability,
        Arc::new(move |act: &mut dyn FnMut(&Scoped<'_>)| {
            act(&Scoped {
                state: &state,
                capability: capability_value.clone(),
                on: None,
                verdict: None,
                armed: None,
            });
            true
        }),
    ))
}

// ------------------------------------------------------------------ hooks

pub(crate) fn said(found: Said) -> Value {
    match found {
        Said::Defer => object([("defer", Value::Bool(true))]),
        Said::Word(word) => object([("word", text(word.as_str()))]),
        Said::Value(value) => object([("value", value)]),
        Said::Tuple(items) => object([("tuple", Value::Array(items))]),
        Said::Set(items) => object([("set", Value::Array(items))]),
        // none of the codes made here answers with core's backend or an object of its own
        _ => object([("value", Value::Null)]),
    }
}

fn raised(found: Raised) -> Fault {
    Fault::class(&found.class)
}

fn optional(found: Option<Result<Value, Raised>>) -> Result<Value, Fault> {
    match found {
        None => Err(Fault::class("AttributeError")),
        Some(Ok(value)) => Ok(object([("value", value)])),
        Some(Err(error)) => Err(raised(error)),
    }
}

fn nth(args: &[Value], index: usize) -> Value {
    args.get(index).cloned().unwrap_or(Value::Null)
}

pub(crate) fn hook(code: &mut dyn Code, name: &str, args: &[Value]) -> Result<Value, Fault> {
    match name {
        "admission" => code.admission(&nth(args, 0)).map(said).map_err(raised),
        "gate" => code
            .gate(&nth(args, 0), &nth(args, 1), &nth(args, 2))
            .map(said)
            .map_err(raised),
        "schedule" => code
            .schedule(&nth(args, 0), &nth(args, 1))
            .map(said)
            .map_err(raised),
        "rule_for" => optional(code.rule_for(&nth(args, 0), &nth(args, 1))),
        "not_taken" => optional(
            code.not_taken(&nth(args, 0))
                .map(|done| done.map(|()| Value::Null)),
        ),
        "taken" => {
            let point = word(&nth(args, 0))
                .and_then(Point::parse)
                .ok_or_else(|| Fault::class("ValueError"))?;
            let rest: Vec<Value> = args.iter().skip(2).cloned().collect();
            let rest: Vec<&Value> = rest.iter().collect();
            optional(code.taken(point, &nth(args, 1), &rest))
        }
        // seat proxy4a2: the hooks of a plain value
        "unloaded" => code.unloaded(&nth(args, 0)).map(said).map_err(raised),
        "sessions" => code.sessions().map(said).map_err(raised),
        "eligibility" => code.eligibility().map(said).map_err(raised),
        "partition" => code.partition(&nth(args, 0)).map(said).map_err(raised),
        "delivery" => code.delivery(&nth(args, 0)).map(said).map_err(raised),
        "notice" => code.notice(&nth(args, 0)).map(said).map_err(raised),
        "power" => code.power(&nth(args, 0)).map(said).map_err(raised),
        "supervise" => code.supervise(&nth(args, 0)).map(said).map_err(raised),
        "text" => code
            .text(&nth(args, 0), &nth(args, 1))
            .map(said)
            .map_err(raised),
        "sender" => code.sender(&nth(args, 0)).map(said).map_err(raised),
        "outcome" => code
            .outcome(&nth(args, 0), &nth(args, 1))
            .map(said)
            .map_err(raised),
        "start_route" => code.start_route(&nth(args, 0)).map(said).map_err(raised),
        "carries" => optional(code.carries(&nth(args, 0))),
        "holds" => optional(code.holds(&nth(args, 0))),
        "words_sent" => optional(
            code.words_sent(&nth(args, 0))
                .map(|done| done.map(|()| Value::Null)),
        ),
        _ => Err(Fault::class("AttributeError")),
    }
}

fn number(value: Option<f64>) -> Value {
    value.map_or(Value::Null, Value::Float)
}

fn attribute(made: &Made, name: &str) -> Result<Value, Fault> {
    let Made::Early(code) = made else {
        return Err(Fault::class("AttributeError"));
    };
    Ok(match name {
        "probe_at" => number(code.probe_at),
        "reached" => Value::Bool(code.reached),
        "first_available_at" => number(code.first_available_at),
        "lifted_at" => number(code.lifted_at),
        "released" => object([("set", Value::Array(code.released.clone()))]),
        _ => return Err(Fault::class("AttributeError")),
    })
}

fn optional_number(value: &Value) -> Result<Option<f64>, Fault> {
    match value {
        Value::Null => Ok(None),
        Value::Int(whole) => Ok(whole.as_i64().map(|each| each as f64)),
        Value::Float(each) => Ok(Some(*each)),
        _ => Err(Fault::new(
            "TypeError",
            "advproxy: car-adv holds a number or None here",
        )),
    }
}

/// Seat proxy5i: what a test sets on EarlyReset's probe (the attributes `attribute` reads), set on car-adv's fields - a
/// set as its members (`{"set": [...]}` or a list).
fn set_attribute(made: &mut Made, name: &str, value: Value) -> Result<Value, Fault> {
    let Made::Early(code) = made else {
        return Err(Fault::class("AttributeError"));
    };
    match name {
        "probe_at" => code.probe_at = optional_number(&value)?,
        "first_available_at" => code.first_available_at = optional_number(&value)?,
        "lifted_at" => code.lifted_at = optional_number(&value)?,
        "reached" => code.reached = car_machine::pyval::truthy(&value),
        "released" => {
            code.released = match &value {
                Value::Array(items) => items.clone(),
                Value::Object(_) => list(field(&value, "set")),
                _ => return Err(Fault::class("TypeError")),
            }
        }
        _ => return Err(Fault::class("AttributeError")),
    }
    Ok(Value::Null)
}

/// `{"call": "proxy4a", "session", "method", ...}`.
pub fn call(line: &Value) -> Result<Value, Fault> {
    let session = integer(field(line, "session"));
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let capability = word(field(line, "capability"))
        .unwrap_or_default()
        .to_owned();
    match method.as_str() {
        "new" => {
            if !MADE.contains(&capability.as_str()) {
                return Err(Fault::new(
                    "TypeError",
                    "advproxy: this code is not made here",
                ));
            }
            let home = word(field(line, "home")).map_or_else(nowhere, str::to_owned);
            let made = make(&capability, &paths_for(&home)?)?;
            CODES.with(|codes| codes.borrow_mut().insert(session, made));
            Ok(Value::Null)
        }
        "bind" => {
            let binding = standin_binding(session, &capability)?;
            with_code(session, |made| match made.code().bind(binding) {
                Some(Ok(())) | None => Ok(Value::Null),
                Some(Err(error)) => Err(raised(error)),
            })
        }
        "hook" => {
            let name = word(field(line, "hook")).unwrap_or_default().to_owned();
            let args = list(field(line, "args"));
            with_code(session, |made| hook(made.code(), &name, &args))
        }
        "watch" => watch(session, line),
        // window_anchor's waiting thread, as the test's `begin` runs it (worlds_proxy4a.rs)
        "begun" => {
            crate::worlds_proxy4a::begun(integer(field(line, "number")));
            Ok(Value::Null)
        }
        "attr" => {
            let name = word(field(line, "name")).unwrap_or_default().to_owned();
            with_code(session, |made| attribute(made, &name))
        }
        // seat proxy5i: a test's `early.probe_at, early.released = ...` on the code it made, car-adv's fields set
        "set" => {
            let name = word(field(line, "name")).unwrap_or_default().to_owned();
            let value = field(line, "value").clone();
            with_code(session, |made| set_attribute(made, &name, value))
        }
        _ => Err(Fault::class("AttributeError")),
    }
}

/// `act(code)` with the forwarder's code taken out while it runs (its scope asks the test back), then put back.
fn with_code(
    session: i64,
    act: impl FnOnce(&mut Made) -> Result<Value, Fault>,
) -> Result<Value, Fault> {
    let mut made = CODES
        .with(|codes| codes.borrow_mut().remove(&session))
        .ok_or_else(|| Fault::new("RuntimeError", "no such code"))?;
    let found = act(&mut made);
    CODES.with(|codes| codes.borrow_mut().insert(session, made));
    found
}

/// The pure module functions of this seat's families a test calls by name (advproxy `proxy4a_codes.py`): `{"call":
/// "op", "op": "proxy4a.<name>"}`.
pub fn op(op: &str, args: &[Value]) -> Result<Value, Fault> {
    match op {
        // `admitted.matching(rules, code, status)`: the lowest-numbered rule that names the code and holds the status
        "proxy4a.admitted.matching" => {
            let rules = nth(args, 0)
                .into_array()
                .map_err(|_| Fault::class("TypeError"))?
                .into_iter()
                .map(|item| item.into_object().map_err(|_| Fault::class("TypeError")))
                .collect::<Result<Vec<_>, Fault>>()?;
            admitted::matching(&rules, &nth(args, 1), &nth(args, 2))
                .map(|found| found.map_or(Value::Null, Value::Object))
                .map_err(raised)
        }
        op if op.starts_with("proxy4a.anchor.") => anchor_op(&op["proxy4a.anchor.".len()..], args),
        op if op.starts_with("proxy4a.resetwatch.") => {
            resetwatch_op(&op["proxy4a.resetwatch.".len()..], args)
        }
        // `resetmessage.handed(rule)`: what core is handed of one message, or None
        "proxy4a.resetmessage.handed" => match &nth(args, 0) {
            Value::Object(rule) => car_adv::engine::resetmessage::handed(rule)
                .map(|found| found.unwrap_or(Value::Null))
                .map_err(Fault::class),
            _ => Err(Fault::class("TypeError")),
        },
        // `chat.paused_by_stop(row, stops)`
        "proxy4a.chat.paused_by_stop" => {
            car_adv::engine::chat::paused_by_stop(&nth(args, 0), &list(&nth(args, 1)))
                .map(Value::Bool)
                .map_err(Fault::class)
        }
        // `protocol.methods_for(measurement)`: `Measurement(measurement)` raises ValueError for what is none
        "proxy4a.protocol.methods_for" => {
            let measurement = word(&nth(args, 0))
                .and_then(car_adv_machine::vocabulary::Measurement::parse)
                .ok_or_else(|| Fault::class("ValueError"))?;
            Ok(methods(car_adv_codex::codex::protocol::methods_for(
                measurement,
            )))
        }
        // `protocol.methods_for_capability(capability)`: a capability with no row may call nothing; `.get` of what
        // cannot be hashed raises TypeError
        "proxy4a.protocol.methods_for_capability" => match &nth(args, 0) {
            Value::Array(_) | Value::Object(_) => Err(Fault::class("TypeError")),
            Value::Str(capability) => Ok(methods(
                car_adv_codex::codex::protocol::methods_for_capability(
                    capability.as_str().unwrap_or_default(),
                ),
            )),
            _ => Ok(methods(
                car_adv_codex::codex::protocol::methods_for_capability(""),
            )),
        },
        // seat proxy4a2: `keepgoing.allowed(count, measured)` - its count, or `min(count, UNMEASURED_COUNT)`
        "proxy4a.keepgoing.allowed" => keepgoing_allowed(&nth(args, 0), &nth(args, 1)),
        // seat proxy4a2: `analytics.pace(samples, row, now)`
        "proxy4a.analytics.pace" => car_adv_control::control::analytics::rules::pace(
            &list(&nth(args, 0)),
            &nth(args, 1),
            time_of(&nth(args, 2))?,
        )
        .map_err(Fault::class),
        // seat proxy4a2: `usage.acting(options)`; `options.get` of what is not a dict raises AttributeError
        "proxy4a.usage.acting" => match &nth(args, 0) {
            Value::Object(options) => Ok(Value::Array(
                car_adv_control::control::meter::acting(options)
                    .into_iter()
                    .map(|minutes| Value::Int(minutes.into()))
                    .collect(),
            )),
            _ => Err(Fault::class("AttributeError")),
        },
        // seat proxy4a2: `codex.turns.Turns(home)`'s reads and `booted_of(paths)`
        op if op.starts_with("proxy4a.turns.") => turns_op(&op["proxy4a.turns.".len()..], args),
        // seat proxy4a2: what the watcher told (the plug's `codex`), kept in car-adv's registry as in the reference's
        "proxy4a.inuse.tell" => {
            let os = car_config::Os::here(false, Arc::new(crate::Links));
            car_adv_codex::codex::inuse::tell(
                word(&nth(args, 0)).unwrap_or_default(),
                word(&nth(args, 1)).unwrap_or_default(),
                word(&nth(args, 2)).unwrap_or_default(),
                &os,
            )
            .map(|()| Value::Null)
            .map_err(|_| Fault::class("OSError"))
        }
        "proxy4a.inuse.forget" => {
            car_adv_codex::codex::inuse::forget(word(&nth(args, 0)).unwrap_or_default());
            Ok(Value::Null)
        }
        op if op.starts_with("proxy4a.wrapwords.") => {
            wrapwords_op(&op["proxy4a.wrapwords.".len()..], args)
        }
        _ => Err(Fault::class("UnknownOp")),
    }
}

/// A read's answer: the value, or `{"unavailable": reason}` (the forwarder raises the reference's TurnsUnavailable),
/// or a raise of its class.
fn turns_read<T>(
    found: car_adv_codex::codex::turns::Read<T>,
    each: impl FnOnce(T) -> Value,
) -> Result<Value, Fault> {
    use car_adv_codex::codex::turns::Failure;
    match found {
        Ok(value) => Ok(each(value)),
        Err(Failure::Unavailable(reason)) => Ok(object([("unavailable", text(&reason))])),
        Err(Failure::Raised(class)) => Err(Fault::class(class)),
    }
}

fn turn_value(turn: car_adv_codex::codex::turns::Turn) -> Value {
    let kinds = turn
        .kinds
        .into_iter()
        .map(|(kind, count)| Value::Array(vec![text(&kind), Value::Int(count.into())]))
        .collect();
    let ordinal =
        car_machine::json::Int::parse(&turn.ordinal.to_string()).map_or(Value::Null, Value::Int);
    object([
        ("turn_id", text(&turn.turn_id)),
        ("status", text(&turn.status)),
        ("errored", Value::Bool(turn.errored)),
        ("completed_at", whole_or_none(turn.completed_at)),
        ("final_agent", Value::Bool(turn.final_agent)),
        ("ordinal", ordinal),
        ("kinds", Value::Array(kinds)),
        ("started_at", turn.started_at.unwrap_or(Value::Null)),
    ])
}

fn texts(found: Vec<String>) -> Value {
    Value::Array(found.iter().map(|each| text(each)).collect())
}

/// `codex/turns.py`'s reads over the test's Codex home (car-adv `codex::turns::Turns`, core's `PolicyOs`).
fn turns_op(name: &str, args: &[Value]) -> Result<Value, Fault> {
    use car_adv_codex::codex::turns;
    use car_adv_codex::codex::turns::Turns;
    if name == "booted_of" {
        let folder = word(&nth(args, 0)).unwrap_or_default().to_owned();
        return Ok(turns::booted_of(std::path::Path::new(&folder)));
    }
    let home = word(&nth(args, 0))
        .ok_or_else(|| Fault::class("TypeError"))?
        .to_owned();
    let reader = Turns::new(&home, car_adv_codex::codex::home::codex_os());
    match name {
        "latest" => turns_read(reader.latest(&nth(args, 1)), |found| {
            found.map_or(Value::Null, turn_value)
        }),
        "turn_code" => turns_read(reader.turn_code(&nth(args, 1), &nth(args, 2)), |found| {
            found
        }),
        "status" => turns_read(reader.status(&nth(args, 1), &nth(args, 2)), |found| {
            found.map_or(Value::Null, |each| text(&each))
        }),
        "recent" => {
            let since = match &nth(args, 1) {
                Value::Int(whole) => whole
                    .as_i64()
                    .ok_or_else(|| Fault::class("OverflowError"))?,
                _ => return Err(Fault::class("TypeError")),
            };
            turns_read(reader.recent(since), texts)
        }
        "running" => turns_read(reader.running(&nth(args, 1)), texts),
        "between" => turns_read(
            reader.between(&nth(args, 1), &nth(args, 2), &nth(args, 3)),
            |count| Value::Int(count.into()),
        ),
        "plan_statuses" => turns_read(reader.plan_statuses(&nth(args, 1)), |found| {
            found.map_or(Value::Null, texts)
        }),
        // `codex.lineage.Lineage(home).children(parent)`
        "children" => {
            let lineage = car_adv_codex::codex::lineage::Lineage {
                home: home.clone(),
                os: car_adv_codex::codex::home::codex_os(),
            };
            turns_read(lineage.children(&nth(args, 1)), |found| {
                Value::Array(
                    found
                        .into_iter()
                        .map(|child| {
                            object([
                                ("thread_id", text(&child.thread_id)),
                                ("turn_id", child.turn_id),
                                ("status", child.status),
                                ("category", child.category),
                            ])
                        })
                        .collect(),
                )
            })
        }
        _ => Err(Fault::class("UnknownOp")),
    }
}

/// A locale as `statement.CATALOGS.text` is handed one: a text, or None for the current one.
fn locale_of(value: &Value) -> Result<Option<String>, Fault> {
    match value {
        Value::Null => Ok(None),
        Value::Str(each) => Ok(Some(car_machine::pytext::py_str(&Value::Str(each.clone())))),
        _ => Err(Fault::new(
            "TypeError",
            "advproxy: a locale that is not a text is not forwarded",
        )),
    }
}

/// `engine/wrapwords.py`'s functions (car-adv `engine::wrapwords`), over the catalogs' directory and the current
/// locale the forwarder reads of `statement.CATALOGS`, and this PC's local clock (the reference's `time.localtime`).
fn wrapwords_op(name: &str, args: &[Value]) -> Result<Value, Fault> {
    use car_adv::engine::wrapwords::{self, Ask, Words};
    if name == "check_custom" {
        return Ok(match wrapwords::check_custom(&nth(args, 0)) {
            Ok(found) => object([("text", text(&found))]),
            Err(error) => object([("error", text(error.code()))]),
        });
    }
    let directory = word(&nth(args, 0)).unwrap_or_default().to_owned();
    let current = word(&nth(args, 1)).unwrap_or("en").to_owned();
    let catalogs =
        car_adv_policy::statement::Catalogs::new(&directory, Box::new(move || current.clone()));
    let words = Words {
        catalogs: &catalogs,
        clock: &car_platform::localclock::Crt,
    };
    let optional_text = |found: Option<String>| found.map_or(Value::Null, |each| text(&each));
    match name {
        "window_words" => {
            let locale = locale_of(&nth(args, 3))?;
            wrapwords::window_words(&words, &nth(args, 2), locale.as_deref())
                .map(optional_text)
                .map_err(Fault::class)
        }
        "reset_words" => {
            let locale = locale_of(&nth(args, 4))?;
            wrapwords::reset_words(&words, &nth(args, 2), &nth(args, 3), locale.as_deref())
                .map(optional_text)
                .map_err(Fault::class)
        }
        "render" => {
            let ask = nth(args, 2);
            let locale = locale_of(field(&ask, "locale"))?;
            wrapwords::render(
                &words,
                &Ask {
                    style: field(&ask, "style"),
                    minutes: field(&ask, "minutes"),
                    used: field(&ask, "used"),
                    stop_at: field(&ask, "stop_at"),
                    locale: locale.as_deref(),
                    reset_at: field(&ask, "reset_at"),
                    include_reset: matches!(field(&ask, "include_reset"), Value::Bool(true)),
                    custom: field(&ask, "custom"),
                },
            )
            .map(optional_text)
            .map_err(Fault::class)
        }
        _ => Err(Fault::class("UnknownOp")),
    }
}

/// `count if measured else min(count, UNMEASURED_COUNT)`: Python's `min` keeps `count` unless the bound is less
/// than it, and a count that cannot be compared with a number raises TypeError.
fn keepgoing_allowed(count: &Value, measured: &Value) -> Result<Value, Fault> {
    use car_adv_control::control::keepgoing::{UNMEASURED_COUNT, allowed};
    if car_machine::pyval::truthy(measured) {
        return Ok(count.clone());
    }
    let bound = UNMEASURED_COUNT as f64;
    match count {
        Value::Int(whole) => Ok(match whole.as_i64() {
            Some(each) => Value::Int(allowed(each, false).into()),
            // past i64 either way: a big negative stays itself, a big positive is held to the bound
            None if whole.to_string().starts_with('-') => count.clone(),
            None => Value::Int(UNMEASURED_COUNT.into()),
        }),
        Value::Float(each) => Ok(if bound < *each {
            Value::Int(UNMEASURED_COUNT.into())
        } else {
            count.clone()
        }),
        Value::Bool(_) => Ok(count.clone()),
        _ => Err(Fault::class("TypeError")),
    }
}

fn whole_or_none(found: Option<i64>) -> Value {
    found.map_or(Value::Null, |each| Value::Int(each.into()))
}

/// A number as the reference's arithmetic takes it; TypeError for anything else.
fn time_of(value: &Value) -> Result<f64, Fault> {
    match value {
        Value::Int(whole) => Ok(whole.as_i64().map_or(f64::INFINITY, |each| each as f64)),
        Value::Float(each) => Ok(*each),
        Value::Bool(flag) => Ok(f64::from(u8::from(*flag))),
        _ => Err(Fault::class("TypeError")),
    }
}

/// `engine/anchor.py`'s pure functions (car-adv `engine::anchor`).
fn anchor_op(name: &str, args: &[Value]) -> Result<Value, Fault> {
    use car_adv::engine::anchor;
    Ok(match name {
        "encode_time" => whole_or_none(anchor::encode_time(&nth(args, 0), &nth(args, 1))),
        "decode_time" => whole_or_none(anchor::decode_time(&nth(args, 0))),
        "clock_text" => text(&anchor::clock_text(&nth(args, 0))),
        "after_reset_on" => Value::Bool(anchor::after_reset_on(&nth(args, 0))),
        "reset_due" => whole_or_none(
            anchor::reset_due(
                &nth(args, 0),
                time_of(&nth(args, 1))?,
                &nth(args, 2),
                &nth(args, 3),
            )
            .map_err(Fault::class)?,
        ),
        "judge" => text(anchor::judge(&nth(args, 0), &nth(args, 1)).map_err(Fault::class)?),
        "signed_in" => anchor::signed_in(&nth(args, 0)).map_or(Value::Null, Value::Bool),
        "tokens_of" => {
            let printed = match &nth(args, 0) {
                // bytes cross as their numbers: decoded as the reference's `decode("utf-8", "replace")`
                Value::Array(items) => {
                    let bytes: Vec<u8> = items.iter().map(|each| integer(each) as u8).collect();
                    String::from_utf8_lossy(&bytes).into_owned()
                }
                // `str(printed or "")`
                other if !car_machine::pyval::truthy(other) => String::new(),
                other => car_machine::pytext::py_str(other),
            };
            let [input, cached, output] = anchor::tokens_of(&printed);
            object([
                ("input", whole_or_none(input)),
                ("cached", whole_or_none(cached)),
                ("output", whole_or_none(output)),
            ])
        }
        "midnight" => Value::Int(
            anchor::midnight(time_of(&nth(args, 0))?, &car_platform::localclock::Crt)
                .map_err(Fault::class)?
                .into(),
        ),
        _ => return Err(Fault::class("UnknownOp")),
    })
}

fn methods(found: std::collections::BTreeSet<&'static str>) -> Value {
    Value::Array(found.into_iter().map(text).collect())
}

// ------------------------------------------------------------------ engine/resetwatch.py: the pure steps and Watch

fn row_arg(value: &Value) -> Result<car_adv::engine::resetwatch::Row, Fault> {
    match value {
        Value::Object(map) => Ok(map.clone()),
        _ => Err(Fault::class("TypeError")),
    }
}

fn family_arg(value: &Value) -> Result<car_adv::engine::resetwatch::Family, Fault> {
    match value {
        Value::Array(both) if both.len() == 2 => Ok((both[0].clone(), both[1].clone())),
        _ => Err(Fault::class("TypeError")),
    }
}

/// `{family: value}` as the pipe carries a dict whose keys are tuples.
fn by_family(rows: Vec<(car_adv::engine::resetwatch::Family, Value)>) -> Value {
    let pairs = rows
        .into_iter()
        .map(|((bucket, minutes), value)| {
            Value::Array(vec![Value::Array(vec![bucket, minutes]), value])
        })
        .collect();
    object([("__pairs__", Value::Array(pairs))])
}

fn words_of(found: Vec<&'static str>) -> Value {
    Value::Array(found.into_iter().map(text).collect())
}

/// `engine/resetwatch.py`'s module functions (car-adv `engine::resetwatch`).
pub fn resetwatch_op(name: &str, args: &[Value]) -> Result<Value, Fault> {
    use car_adv::engine::resetwatch;
    Ok(match name {
        "blank" => Value::Object(resetwatch::blank(&nth(args, 0), &nth(args, 1))),
        "by_time" => {
            let (row, reset) =
                resetwatch::by_time(&row_arg(&nth(args, 0))?, &nth(args, 1)).map_err(raised)?;
            Value::Array(vec![Value::Object(row), Value::Bool(reset)])
        }
        "closed" => Value::Object(
            resetwatch::closed(&row_arg(&nth(args, 0))?, &nth(args, 1)).map_err(raised)?,
        ),
        "advance" => {
            let window = nth(args, 1);
            let window = (!matches!(window, Value::Null)).then_some(&window);
            let early = !matches!(nth(args, 3), Value::Bool(false));
            let (row, events) =
                resetwatch::advance(&row_arg(&nth(args, 0))?, window, &nth(args, 2), early)
                    .map_err(raised)?;
            Value::Array(vec![Value::Object(row), words_of(events)])
        }
        "family_window" => resetwatch::family_window(&nth(args, 0), &family_arg(&nth(args, 1))?)
            .map_err(raised)?
            .unwrap_or(Value::Null),
        "count" => resetwatch::count(&row_arg(&nth(args, 0))?, &row_arg(&nth(args, 1))?),
        "due" => {
            let row = match nth(args, 1) {
                Value::Null => None,
                other => Some(row_arg(&other)?),
            };
            Value::Bool(resetwatch::due(&row_arg(&nth(args, 0))?, row.as_ref()).map_err(raised)?)
        }
        _ => return Err(Fault::class("UnknownOp")),
    })
}

/// `Watch(state, clock, reader=, early=, light=, keep_credits=)` of the test's own, over the state session it names:
/// `{"call": "proxy4a", "method": "watch", "op": "step" | "by_time" | "own_reset", "state", ...}`. The watch writes
/// as the reference's does, whatever capability stands: its view of the state is a reset action's, on. Its reader and
/// the view a step is handed are the forwarder's, asked back (`reader`, `view`).
fn watch(session: i64, line: &Value) -> Result<Value, Fault> {
    use car_adv::engine::resetwatch::{Resets, Watch};
    use car_adv::engine::usage::Bound;
    let state_session = integer(field(line, "state"));
    let bound = Bound::new(Arc::new(move |act: &mut dyn FnMut(&Scoped<'_>)| {
        let Some(held) =
            crate::SESSIONS.with(|sessions| sessions.borrow().get(&state_session).cloned())
        else {
            return false;
        };
        let on = || true;
        let mut run = |state: &AdvancedState| {
            act(&Scoped {
                state,
                capability: text(car_adv::engine::credits::CAPABILITY),
                on: Some(&on),
                verdict: None,
                armed: None,
            });
        };
        match &held.kind {
            crate::Kind::State(state) => run(state),
            crate::Kind::Runtime(shared) => {
                let shared = shared.clone();
                shared.enter(|runtime| run(&runtime.state));
            }
        }
        true
    }));
    let resets = Resets { bound };
    let mut ask_reader = |params: &Value| -> Result<Value, Raised> {
        wire::ask(
            "reader",
            vec![("session", int(session)), ("params", params.clone())],
        )
    };
    let has_reader = matches!(field(line, "reader"), Value::Bool(true));
    let mut watch = Watch {
        resets: &resets,
        reader: if has_reader {
            Some(&mut ask_reader)
        } else {
            None
        },
        early: !matches!(field(line, "early"), Value::Bool(false)),
        light: matches!(field(line, "light"), Value::Bool(true)),
        keep_credits: matches!(field(line, "keep_credits"), Value::Bool(true)),
    };
    match word(field(line, "op")).unwrap_or_default() {
        "step" => {
            let view = match field(line, "view") {
                Value::Null => None,
                id => Some(crate::proxied::ProxyView {
                    session,
                    id: id.clone(),
                }),
            };
            let fresh = matches!(field(line, "fresh"), Value::Bool(true));
            let looked = watch
                .step(
                    view.as_ref()
                        .map(|each| each as &dyn car_policy::plug::View),
                    fresh,
                )
                .map_err(raised)?;
            Ok(object([
                (
                    "rows",
                    by_family(
                        looked
                            .rows
                            .into_iter()
                            .map(|(family, row)| (family, Value::Object(row)))
                            .collect(),
                    ),
                ),
                (
                    "events",
                    by_family(
                        looked
                            .events
                            .into_iter()
                            .map(|(family, found)| (family, words_of(found)))
                            .collect(),
                    ),
                ),
                ("reading", looked.reading.unwrap_or(Value::Null)),
            ]))
        }
        "by_time" => Ok(by_family(
            watch
                .by_time()
                .map_err(raised)?
                .into_iter()
                .map(|(family, row)| (family, Value::Object(row)))
                .collect(),
        )),
        "own_reset" => {
            watch
                .own_reset(&family_arg(field(line, "family"))?, field(line, "now"))
                .map_err(raised)?;
            Ok(Value::Null)
        }
        _ => Err(Fault::class("AttributeError")),
    }
}
