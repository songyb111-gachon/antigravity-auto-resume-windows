//! advserve's calls of seat proxy5f (proxy completion part 5): call `p5f`, `method` what is asked, `session` the
//! runtime it is of.
//!
//! `code.hook` - a hook of a shipped capability's code a test calls on the code itself (`code.gate("usage", record,
//! {})` of `runtime._code_of(definition)`, test_advanced_reset_message): car-adv's code of that capability, made once by
//! the runtime as it makes it for the plug, asked at that hook with the test's arguments - its answer said as
//! ops_proxy4a's hooks say one (DEFER, an answer word, a value), its raise by class.
//!
//! `watchlog.view` / `watchlog.exported` - `watchlog.view(runtime, capability)` and `watchlog.exported(runtime)` a test
//! calls by name (test_advanced_watched_setup): car-adv's `watchlog::view_with` / `exported_with` over the runtime's
//! state, its faults consulted as `surfaces` consults them, the runtime's clock.
//!
//! Seat proxy5f2 (test_advanced_keep_on): `arming.resender(record, states)` a test calls on the runtime's Arming
//! ([`resender`]: car-adv's `Arming::resender`); the runtime's private `_send_again(record, states)` a test reads and
//! replaces (`runtime._send_again`, `patch.object(runtime, "_send_again", side_effect=...)`): [`send_again`] answers
//! car-adv's own, and an `ask` whose request says `send_again_replaced` runs under car-adv's test seam
//! `runtime::ask::send_again_replaced`, which asks the test's function (world seam `p5f2_send_again`) in its place.

use car_machine::json::Value;

use crate::wire::{field, word};
use crate::{Fault, Kind, list, session};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

/// The hooks a test may call on a shipped code (advproxy `proxy5f_codes.HOOKS` names which, by capability).
const HOOKS: [&str; 3] = ["gate", "schedule", "admission"];

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let args = list(field(line, "args"));
    match method.as_str() {
        "code.hook" => {
            let session = session(line)?;
            let Kind::Runtime(shared) = &session.kind else {
                return Err(Fault::class("TypeError"));
            };
            let capability = word(&arg(&args, 0)).unwrap_or_default().to_owned();
            let hook = word(&arg(&args, 1)).unwrap_or_default().to_owned();
            if !HOOKS.contains(&hook.as_str()) {
                return Err(Fault::new("AttributeError", &hook));
            }
            let arguments = list(&arg(&args, 2));
            let shared = shared.clone();
            shared.enter(|runtime| {
                let cell = runtime
                    .code(&capability)
                    .map_err(|raised| Fault::class(&raised.class))?;
                let mut code = cell.try_borrow_mut().expect("already borrowed");
                crate::ops_proxy4a::hook(&mut **code, &hook, &arguments)
            })
        }
        "watchlog.view" | "watchlog.exported" => {
            let session = session(line)?;
            let Kind::Runtime(shared) = &session.kind else {
                return Err(Fault::class("TypeError"));
            };
            let shared = shared.clone();
            shared.enter(|runtime| {
                let now = runtime.now();
                let found = if method == "watchlog.view" {
                    car_adv_store::watchlog::view_with(
                        &runtime.state,
                        Some(&runtime.faults),
                        &arg(&args, 0),
                        now,
                    )
                    .map(Value::Object)
                } else {
                    car_adv_store::watchlog::exported_with(
                        &runtime.state,
                        Some(&runtime.faults),
                        now,
                    )
                    .map(|rows| Value::Array(rows.into_iter().map(Value::Object).collect()))
                };
                found.map_err(|error| Fault::class(error.class()))
            })
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ seat proxy5f2: Keep on's Send again

/// The states a test hands (`{capability: ArmingState}`, or the runtime's pairs), as car-adv's `States`.
fn states_of(value: &Value) -> car_adv_policy::arming::States {
    let parse = |state: &Value| {
        word(state).and_then(
            car_adv_machine::vocabulary::parse::<car_adv_machine::vocabulary::ArmingState>,
        )
    };
    let mut found = Vec::new();
    match value {
        Value::Object(map) => {
            for (id, state) in map.iter() {
                if let (Some(id), Some(state)) = (id.as_str(), parse(state)) {
                    found.push((id.to_owned(), state));
                }
            }
        }
        Value::Array(pairs) => {
            for pair in pairs {
                let parts = list(pair);
                if let (Some(id), Some(state)) = (word(&arg(&parts, 0)), parse(&arg(&parts, 1))) {
                    found.push((id.to_owned(), state));
                }
            }
        }
        _ => {}
    }
    car_adv_policy::arming::States(found)
}

/// `arming.resender(record, states)`: [capability, where it stands], or None.
pub fn resender(runtime: &car_adv::runtime::Runtime, args: &[Value]) -> Result<Value, Fault> {
    let states = states_of(&arg(args, 1));
    Ok(match runtime.arming().resender(&arg(args, 0), &states) {
        Some((capability, state)) => {
            Value::Array(vec![crate::text(&capability), crate::text(state.as_str())])
        }
        None => Value::Null,
    })
}

/// `runtime._send_again(record, states)`: car-adv's own, its answer said as `ask`'s is.
pub fn send_again(
    session: &crate::Session,
    shared: &std::sync::Arc<car_adv::runtime::Shared>,
    args: &[Value],
) -> Result<Value, Fault> {
    let states = states_of(&arg(args, 1));
    let found = shared.enter(|runtime| runtime.send_again(&arg(args, 0), &states))?;
    Ok(match found {
        Some(said) => crate::said_reply(session, said),
        None => Value::Null,
    })
}

/// A class a test's function raised, as car-adv's `Raise` names it (a test seam: each name leaked once).
fn raise_of(class: &str) -> car_adv::runtime::Raise {
    thread_local! {
        static NAMES: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    NAMES.with(|names| {
        let mut names = names.borrow_mut();
        let found = match names.iter().find(|each| **each == class) {
            Some(found) => *found,
            None => {
                let leaked: &'static str = Box::leak(class.to_owned().into_boxed_str());
                names.push(leaked);
                leaked
            }
        };
        car_adv::runtime::Raise(found)
    })
}

/// `body` (an `ask`) with the test's `_send_again` asked in car-adv's own one's place where the request says the test
/// replaced it (`"send_again_replaced": true`, advproxy proxy5f_keepon.ask_fields); else `body` as it is.
pub fn asking<R>(line: &Value, session: i64, body: impl FnOnce() -> R) -> R {
    if !matches!(field(line, "send_again_replaced"), Value::Bool(true)) {
        return body();
    }
    let replaced: car_adv::runtime::ask::SendAgain = std::rc::Rc::new(
        move |record: &Value, states: &car_adv_policy::arming::States| {
            let pairs = Value::Array(
                states
                    .0
                    .iter()
                    .map(|(id, state)| {
                        Value::Array(vec![crate::text(id), crate::text(state.as_str())])
                    })
                    .collect(),
            );
            let found = crate::wire::ask(
                "world",
                vec![
                    ("session", Value::from(session)),
                    ("capability", crate::text("")),
                    ("seam", crate::text("p5f2_send_again")),
                    ("args", Value::Array(vec![record.clone(), pairs])),
                ],
            )
            .map_err(|raised| raise_of(&raised.class))?;
            Ok(match &found {
                Value::Null => None,
                Value::Str(_) => Some(
                    match word(&found).and_then(car_policy::plug::Alternative::parse) {
                        Some(alternative) => car_adv::capabilities::Said::Word(alternative),
                        None => car_adv::capabilities::Said::Value(found.clone()),
                    },
                ),
                _ => Some(car_adv::capabilities::Said::Value(found.clone())),
            })
        },
    );
    car_adv::runtime::ask::send_again_replaced(replaced, body)
}
