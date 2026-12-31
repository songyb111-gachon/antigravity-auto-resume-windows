//! advserve's calls of seat proxy5i (completion part 5, the retry settings, the continuations' hand-over, the open
//! target and the reset credit), forwarded by advproxy's `proxy5i_*.py`. Call `p5i` with `method`:
//!
//! * `retries.overrides` / `retries.fits` - car-adv's `engine::retries` rules over the test's values.
//! * `retries.new` / `retries.bind` / `retries.tick` - a `RetrySettings(paths, session=, clock=)` a test makes itself:
//!   car-adv's, its look's session the test's opener (worlds.rs `open_of`: the forwarder is its own world), its clock
//!   the forwarder's `clock` (`{"ask": "world", "seam": "clock"}`), its Scoped the test's (ops_proxy4a's stand-in).
//! * `headless.hold` / `headless.retry_settings` / `headless.live_config` - car-adv's held retry settings
//!   (`codex::headless`), read at the time the forwarder hands (the reference's `time.monotonic()`).
//! * `opentarget.core_candidate` / `opentarget.own_candidate` - car-adv's two candidate rules over the test's row; and
//!   [`open_world`], open_to_send's world asked of the test (advproxy `proxy5i_open.py`: the reference module's hands as
//!   the test replaced them; one it did not replace answers as the bare world, never called).
//! * `continued.handed` / `continued.words_pass`, `prompts.next_slot`, `schema.hourly_bound` - car-adv's rules over the
//!   test's row, words or stored statement (advproxy `proxy5i_pure.py`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use car_adv::capabilities::{Code, Said};
use car_adv::engine::{opentarget, retries};
use car_adv_codex::codex::headless;
use car_machine::json::Value;
use car_policy::plug::View;

use crate::proxied::int;
use crate::wire::{self, field, text, word};
use crate::{Fault, list};

/// The view a test hands a tick (`code.tick(None)`): nothing of core's - each read raises, as on None.
struct NoView;

impl View for NoView {}

fn one(name: &str, value: Value) -> Value {
    let mut map = car_machine::json::Map::new();
    map.insert(name.into(), value);
    Value::Object(map)
}

fn session_of(line: &Value) -> i64 {
    match field(line, "session") {
        Value::Int(number) => number.as_i64().unwrap_or(0),
        _ => 0,
    }
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(whole) => whole.as_i64().map(|each| each as f64),
        Value::Float(each) => Some(*each),
        _ => None,
    }
}

fn pairs(found: &[(String, String)]) -> Value {
    Value::Array(
        found
            .iter()
            .map(|(key, value)| Value::Array(vec![text(key), text(value)]))
            .collect(),
    )
}

thread_local! {
    static RETRIES: RefCell<HashMap<i64, Box<dyn Code>>> = RefCell::new(HashMap::new());
}

/// The forwarder of `session` is gone (the pipe's `close`).
pub fn forget(session: i64) {
    let gone = RETRIES.with(|codes| codes.borrow_mut().remove(&session));
    drop(gone);
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default();
    match method.split_once('.') {
        Some(("retries", name)) => retries_call(name, line),
        Some(("headless", name)) => headless_call(name, line),
        Some(("opentarget", name)) => opentarget_call(name, line),
        Some(("continued", name)) => continued_call(name, line),
        Some(("prompts", "next_slot")) => match field(line, "row") {
            Value::Object(row) => {
                Ok(car_adv_store::state::prompts::next_slot(row)?.unwrap_or(Value::Null))
            }
            _ => Err(Fault::class("TypeError")),
        },
        Some(("schema", "hourly_bound")) => Ok(word(field(line, "stored"))
            .and_then(car_adv_store::state::schema::pattern::hourly_bound)
            .map_or(Value::Null, Value::from)),
        _ => Err(Fault::new("AttributeError", "advproxy: no such p5i method")),
    }
}

// ------------------------------------------------------------------ engine.retries

/// The forwarder's own clock (`code.clock`), asked at each read.
fn clock_of(session: i64) -> retries::Monotonic {
    Arc::new(move || {
        wire::ask(
            "world",
            vec![
                ("session", int(session)),
                ("capability", text(retries::CAPABILITY)),
                ("seam", text("clock")),
                ("args", Value::Array(Vec::new())),
            ],
        )
        .ok()
        .and_then(|found| number(&found))
        .unwrap_or(f64::NAN)
    })
}

fn retries_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    match name {
        "overrides" => retries::overrides(field(line, "attempts"))
            .map(|found| pairs(&found))
            .map_err(|raised| Fault::class(&raised.class)),
        "fits" => Ok(Value::Bool(retries::fits(
            field(line, "config"),
            field(line, "account"),
        ))),
        "new" => {
            let home = word(field(line, "home")).map(str::to_owned);
            let paths = match home {
                Some(home) => crate::ops_proxy4a::paths_for(&home)?,
                None => crate::ops_proxy4a::paths_for(&nowhere())?,
            };
            let made = retries::make_with(
                &paths,
                crate::worlds::open_of(session, retries::CAPABILITY),
                clock_of(session),
            )
            .ok_or_else(|| Fault::class("TypeError"))?;
            RETRIES.with(|codes| codes.borrow_mut().insert(session, made));
            Ok(Value::Null)
        }
        "bind" => {
            let binding = crate::ops_proxy4a::standin_binding(session, retries::CAPABILITY)?;
            with_code(session, |code| match code.bind(binding) {
                Some(Err(raised)) => Err(Fault::class(&raised.class)),
                _ => Ok(Value::Null),
            })
        }
        "tick" => with_code(session, |code| match code.tick(&NoView) {
            Ok(Said::Defer) => Ok(one("defer", Value::Bool(true))),
            Ok(other) => Ok(crate::ops_proxy4a::said(other)),
            Err(raised) => Err(Fault::class(&raised.class)),
        }),
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such retries method",
        )),
    }
}

/// The code of `session`, out of the table while `body` runs: an ask it makes may make another request here.
fn with_code(
    session: i64,
    body: impl FnOnce(&mut dyn Code) -> Result<Value, Fault>,
) -> Result<Value, Fault> {
    let taken = RETRIES.with(|codes| codes.borrow_mut().remove(&session));
    let Some(mut code) = taken else {
        return Err(Fault::class("RuntimeError"));
    };
    let found = body(code.as_mut());
    RETRIES.with(|codes| codes.borrow_mut().insert(session, code));
    found
}

/// A home no state is made in (a code a test makes with `paths=None`): a folder under this program's own file.
fn nowhere() -> String {
    std::env::current_exe()
        .unwrap_or_else(|_| std::path::PathBuf::from("advserve.exe"))
        .join("standin")
        .to_string_lossy()
        .into_owned()
}

// ------------------------------------------------------------------ codex.headless' held settings

fn settings_of(found: &Value) -> Vec<(String, String)> {
    list(found)
        .iter()
        .filter_map(|pair| match pair {
            Value::Array(items) if items.len() == 2 => Some((
                word(&items[0]).unwrap_or_default().to_owned(),
                word(&items[1]).unwrap_or_default().to_owned(),
            )),
            _ => None,
        })
        .collect()
}

fn headless_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let now = number(field(line, "now"));
    match name {
        "hold" => {
            let until = number(field(line, "until")).ok_or_else(|| Fault::class("TypeError"))?;
            headless::hold_retry_settings(settings_of(field(line, "settings")), until);
            Ok(Value::Null)
        }
        "retry_settings" => Ok(pairs(&headless::retry_settings(now))),
        "live_config" => Ok(pairs(&headless::live_config(now))),
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such headless method",
        )),
    }
}

// ------------------------------------------------------------------ engine.opentarget

fn opentarget_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let start = matches!(field(line, "start"), Value::Bool(true));
    let row = field(line, "row");
    match name {
        "core_candidate" => Ok(opentarget::core_candidate(row, start).map_or(Value::Null, text)),
        "own_candidate" => match row {
            Value::Object(map) => Ok(Value::Bool(opentarget::own_candidate(map, start))),
            _ => Err(Fault::class("AttributeError")),
        },
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such opentarget method",
        )),
    }
}

/// One hand of open_to_send's world, asked of the test (`{"ask": "world", "seam": ...}`).
fn ask_open_hand(session: i64, capability: &str, seam: &str, args: Vec<Value>) -> Option<Value> {
    wire::ask(
        "world",
        vec![
            ("session", int(session)),
            ("capability", text(capability)),
            ("seam", text(seam)),
            ("args", Value::Array(args)),
        ],
    )
    .ok()
}

fn yes_no(found: Option<Value>) -> Option<bool> {
    match found {
        Some(Value::Bool(answer)) => Some(answer),
        _ => None,
    }
}

/// open_to_send's world: each hand the reference module's own as the test replaced it, asked at each use (advproxy
/// proxy5i_open.py `SEAMS`); one the test did not replace answers as [`opentarget::OpenWorld::bare`] - so nothing here
/// reads this PC's input, registry, process list or Codex app, or hands Windows a link. A hand that raises answers as
/// the bare one too.
pub fn open_world(session: i64, capability: &str) -> opentarget::OpenWorld {
    let named = capability.to_owned();
    let (idle, handler, running, link, holds) = (
        named.clone(),
        named.clone(),
        named.clone(),
        named.clone(),
        named,
    );
    opentarget::OpenWorld {
        idle_seconds: Arc::new(move || {
            ask_open_hand(session, &idle, "open_idle_seconds", Vec::new())
                .as_ref()
                .and_then(number)
        }),
        handler_registered: Arc::new(move || {
            yes_no(ask_open_hand(
                session,
                &handler,
                "open_handler_registered",
                Vec::new(),
            )) == Some(true)
        }),
        app_running: Arc::new(move || {
            yes_no(ask_open_hand(
                session,
                &running,
                "open_app_running",
                Vec::new(),
            ))
        }),
        open_link: Arc::new(move |thread: &Value| {
            Ok(yes_no(ask_open_hand(
                session,
                &link,
                "open_link",
                vec![thread.clone()],
            )) == Some(true))
        }),
        app_holds: Arc::new(move |thread: &Value| {
            yes_no(ask_open_hand(
                session,
                &holds,
                "open_app_holds",
                vec![thread.clone()],
            ))
        }),
    }
}

// ------------------------------------------------------------------ engine.continued

fn continued_call(name: &str, line: &Value) -> Result<Value, Fault> {
    use car_adv::engine::continued;
    match name {
        "handed" => Ok(continued::handed(field(line, "row")).unwrap_or(Value::Null)),
        "words_pass" => Ok(Value::Bool(continued::words_pass(field(line, "words")))),
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such continued method",
        )),
    }
}

// ------------------------------------------------------------------ the runtime's codes, a hook by name

/// A hook a test calls on the runtime's code (advserve `code_call`): reset_credit's P7 `schedule(record, due)`; None
/// for a method this seat does not answer.
pub fn code_call(
    code: &mut dyn Code,
    method: &str,
    arguments: &Value,
) -> Option<Result<Value, Fault>> {
    match method {
        "schedule" => Some(crate::ops_proxy4a::hook(code, "schedule", &list(arguments))),
        _ => None,
    }
}
