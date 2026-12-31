//! advserve's calls of seat proxy4b (proxy completion part 4, the REST families): module functions of the advanced
//! package a test calls by name, answered by car-adv's (advproxy `proxy4b_*.py` forward them). Call `p4b` with `method`
//! the function's dotted name: `args` its arguments as JSON, `session` the runtime it takes (where it takes one). What
//! the reference reads of core's own modules is asked of the test back (`{"ask": "p4b", "name": ...}`), answered with
//! the test's core as the reference reads it - a patch of the test's is what car-adv meets. A raise is the class the
//! reference raises.

use car_machine::json::Value;

use crate::wire::{self, field, text, word};
use crate::{Fault, Kind, float, list, session};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

/// One question to the test's side of seat proxy4b, `name` with `fields`: its answer, or the class it raised.
fn ask(line: &Value, name: &str, fields: Vec<(&str, Value)>) -> Result<Value, Fault> {
    let mut all = vec![
        ("session", field(line, "asker").clone()),
        ("name", text(name)),
    ];
    all.extend(fields);
    wire::ask("p4b", all).map_err(|raised| Fault::class(&raised.class))
}

fn runtime_of(line: &Value) -> Result<std::sync::Arc<car_adv::runtime::Shared>, Fault> {
    let session = session(line)?;
    match &session.kind {
        Kind::Runtime(shared) => Ok(shared.clone()),
        Kind::State(_) => Err(Fault::class("TypeError")),
    }
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let args = list(field(line, "args"));
    match method.as_str() {
        // control/chat.py `limit_full(runtime, now)`
        "chat.limit_full" => {
            let shared = runtime_of(line)?;
            let now = float(&arg(&args, 0));
            Ok(Value::Bool(shared.enter(|runtime| {
                car_adv_control::control::chat::limit_full(runtime, now)
            })))
        }
        // codex/swap.py `other_engines(rows, app_open=)`: core's `pairing._OWN`, `_app_main` and `engine_row` asked of
        // the test (its patches are what the reference reads); a non-list is None (the reference's `True`).
        "swap.other_engines" => {
            let rows = arg(&args, 0);
            let app_open = car_machine::pyval::truthy(&arg(&args, 1));
            let own = list(&ask(line, "own", vec![])?);
            let rows = match &rows {
                Value::Array(rows) => Some(rows.as_slice()),
                _ => None,
            };
            let app_main = |rows: &[Value]| -> Option<Value> {
                match ask(
                    line,
                    "app_main",
                    vec![("rows", Value::Array(rows.to_vec()))],
                ) {
                    Ok(Value::Null) | Err(_) => None,
                    Ok(found) => Some(found),
                }
            };
            let engine_row = |row: &Value| -> Result<bool, car_adv_codex::codex::authfile::Fault> {
                ask(line, "engine_row", vec![("row", row.clone())])
                    .map(|found| car_machine::pyval::truthy(&found))
                    .map_err(|fault| car_adv_codex::codex::authfile::Fault::new(&fault.class, ""))
            };
            car_adv_codex::codex::swap::other_engines_with(
                rows,
                app_open,
                &own,
                &app_main,
                &engine_row,
            )
            .map(Value::Bool)
            .map_err(|fault| Fault::class(&fault.class))
        }
        // images.py `kind(data)`: `{"bytes": [...]}` for bytes or a bytearray, anything else None (the reference's None)
        "images.kind" => {
            let data: Option<Vec<u8>> = match field(&arg(&args, 0), "bytes") {
                Value::Array(items) => items
                    .iter()
                    .map(|each| match each {
                        Value::Int(byte) => byte.as_i64().and_then(|byte| u8::try_from(byte).ok()),
                        _ => None,
                    })
                    .collect(),
                _ => None,
            };
            Ok(data
                .and_then(|data| car_adv_store::images::kind(&data))
                .map_or(Value::Null, text))
        }
        // control/earlycheck.py `view(runtime)` and `check(runtime)` (core's store the runtime's own; advproxy says)
        "earlycheck.view" => {
            let shared = runtime_of(line)?;
            let folder = arg(&args, 0);
            Ok(Value::Object(shared.enter(|runtime| {
                car_adv_control::control::earlycheck::view_in(runtime, word(&folder))
            })))
        }
        "earlycheck.check" => {
            let shared = runtime_of(line)?;
            let folder = arg(&args, 0);
            Ok(shared.enter(|runtime| {
                car_adv_control::control::earlycheck::check_in(runtime, word(&folder))
            }))
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ the request being answered, and the wake

thread_local! {
    /// The sessions of the requests being answered, innermost last (a request read while an ask waits is nested).
    static CURRENT: std::cell::RefCell<Vec<Value>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The request `line` is answered while this lives (advserve `handle`).
pub struct Current;

impl Current {
    pub fn enter(line: &Value) -> Current {
        CURRENT.with(|current| current.borrow_mut().push(field(line, "session").clone()));
        Current
    }
}

impl Drop for Current {
    fn drop(&mut self) {
        CURRENT.with(|current| {
            current.borrow_mut().pop();
        });
    }
}

/// The session of the request being answered on this thread, innermost: None outside a request (or on a thread of
/// car-adv's own), where nothing can be asked of the test.
pub fn current() -> Option<Value> {
    CURRENT.with(|current| current.borrow().last().cloned())
}

/// car-adv's `sendnow::wake` here: the test's patch of `control.sendnow.wake` answers it (worlds.py seam `p4b_wake`,
/// asked of the runtime whose request this is); unpatched, or where it cannot be asked, the scratch home's own event
/// as before. No other event is named: the paths are the test's.
fn wake(paths: &car_config::Paths) -> Result<bool, ()> {
    if let Some(session) = current() {
        let asked = wire::ask(
            "world",
            vec![
                ("session", session),
                ("capability", text("send_now")),
                ("seam", text("p4b_wake")),
                ("args", Value::Array(vec![text(&paths.state_dir)])),
            ],
        );
        if let Ok(answer) = asked
            && matches!(field(&answer, "patched"), Value::Bool(true))
        {
            if !matches!(field(&answer, "raised"), Value::Null) {
                return Err(());
            }
            return Ok(car_machine::pyval::truthy(field(&answer, "value")));
        }
    }
    car_adv_control::control::sendnow::event_wake(paths)
}

/// What advserve installs at its start (main).
pub fn install() {
    car_adv_control::control::sendnow::install_wake(Box::new(wake));
}
