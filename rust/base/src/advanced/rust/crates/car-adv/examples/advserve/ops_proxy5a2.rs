//! advserve's calls of seat proxy5a2 (the engine families, completion part 5 continued), forwarded by advproxy's
//! `proxy5a2_*.py`. Call `p5a2` with `method`:
//!
//! * `goal.new` / `goal.hook` / `goal.resume` / `goal.send` - a `GoalContinuation(paths, session=, home=, view=,
//!   measured=, clock=)` a test makes itself: car-adv's, its world (the session, the goal read, M2b and the clock)
//!   asked of the forwarder as the runtime's code's is (worlds.rs `goal_world`); `resume` and `send` are the code's own
//!   route and channel (car-adv test seam `GoalContinuation::hands`), a launch guard the test hands entered and left over
//!   the pipe (`{"ask": "guard", "method": "enter" | "exit", "raised"}`, car-adv test seam markerfree `LaunchGuard`) and
//!   core's look asked (`{"ask": "still"}`).
//! * `markerfree.new` / `markerfree.hook` / `markerfree.send` - a `MarkerFreeContinuation(paths, session=)` a test
//!   makes (and `markerfree.make(paths)`): car-adv's, its session the test's opener (worlds.rs `open_of`).
//! * `goals.home` / `goals.newest` / `goals.read` - `codex.goals.Goals(home)`: car-adv's `codex::goals` over the test's
//!   own Codex home; what cannot be read said as `{"unavailable": reason}` (the forwarder raises the reference's
//!   GoalsUnavailable), any other raise by class.
//! * `m2b` (`goal.m2b_passed`) - `m2b_passed(view, measured)`: car-adv's, the view as JSON and M2b's entry with whether
//!   it is a tuple.
//! * `submitted.new` / `submitted.answer` - `protocol.submitted(session, method, params)` over a session of the test's
//!   own: car-adv's `session::submitted`, the session's `submit`/`receive` (or its `call` whole) asked of it; the answer
//!   read when the test asks for it.

use std::cell::RefCell;
use std::collections::HashMap;

use car_adv::capabilities::{Code, Said};
use car_adv::engine::goal::GoalContinuation;
use car_adv::engine::markerfree::{self, GuardRaised, LaunchGuard, Look, Open};
use car_adv_codex::codex::session;
use car_adv_codex::codex::session::{Channel, SessionError, Submitted};
use car_machine::json::{Map, Value};

use crate::proxied::int;
use crate::wire::{self, field, text, word};
use crate::{Fault, list};

fn one(name: &str, value: Value) -> Value {
    let mut map = Map::new();
    map.insert(name.into(), value);
    Value::Object(map)
}

fn session_of(line: &Value) -> i64 {
    match field(line, "session") {
        Value::Int(number) => number.as_i64().unwrap_or(0),
        _ => 0,
    }
}

fn flag(line: &Value, name: &str) -> bool {
    matches!(field(line, name), Value::Bool(true))
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default();
    match method.split_once('.') {
        Some(("goal", name)) => goal_call(name, line),
        Some(("markerfree", name)) => markerfree_call(name, line),
        Some(("submitted", name)) => submitted_call(name, line),
        Some(("goals", name)) => goals_call(name, line),
        // a patched hook's test function calling the class's own hook back (hooked.rs `inner_call`)
        Some(("hooked", "inner")) => crate::hooked::inner_call(
            word(field(line, "capability")).unwrap_or_default(),
            word(field(line, "hook")).unwrap_or_default(),
        )
        .map_err(|class| Fault::class(&class)),
        // seat inthost (H3a): usage_pause's own method an older version's replaced method calls on the code
        Some(("hooked", "method")) => crate::hooked::method_call(
            word(field(line, "capability")).unwrap_or_default(),
            word(field(line, "name")).unwrap_or_default(),
            field(line, "args"),
        )
        .map_err(|class| Fault::class(&class)),
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such p5a2 method",
        )),
    }
}

/// The forwarder of `session` is gone (the pipe's `close`).
pub fn forget(session: i64) {
    let goal = GOALS.with(|codes| codes.borrow_mut().remove(&session));
    let marker = MARKERS.with(|codes| codes.borrow_mut().remove(&session));
    let pending = PENDING.with(|held| held.borrow_mut().remove(&session));
    drop((goal, marker, pending));
}

/// A test's own marker-free code and the opener its sends use.
type MarkerMade = (Box<dyn Code>, Open);
/// A submitted request: the test's session it was written in and its answer to read.
type Written = (Box<dyn Channel>, Submitted);

thread_local! {
    static GOALS: RefCell<HashMap<i64, GoalContinuation>> = RefCell::new(HashMap::new());
    static MARKERS: RefCell<HashMap<i64, MarkerMade>> = RefCell::new(HashMap::new());
    static PENDING: RefCell<HashMap<i64, Written>> = RefCell::new(HashMap::new());
}

/// A home no state is made in (a code a test makes with `paths=None`): a folder under this program's own file.
fn nowhere() -> String {
    std::env::current_exe()
        .unwrap_or_else(|_| std::path::PathBuf::from("advserve.exe"))
        .join("standin")
        .to_string_lossy()
        .into_owned()
}

fn paths_of(line: &Value) -> Result<car_config::Paths, Fault> {
    let home = word(field(line, "home"))
        .map(str::to_owned)
        .unwrap_or_else(nowhere);
    crate::ops_proxy4a::paths_for(&home)
}

/// What a hook said, as the forwarder reads it: the code itself where it named its route or its channel.
pub(crate) fn said_here(found: Said) -> Value {
    match found {
        Said::Route(_) | Said::Channel(_) => one("self", Value::Bool(true)),
        other => crate::ops_proxy4a::said(other),
    }
}

fn hook_of(code: &mut dyn Code, line: &Value) -> Result<Value, Fault> {
    let hook = word(field(line, "hook")).unwrap_or_default().to_owned();
    let args = list(field(line, "args"));
    let first = args.first().cloned().unwrap_or(Value::Null);
    let found = match hook.as_str() {
        "unloaded" => code.unloaded(&first),
        "sender" => code.sender(&first),
        "delivery" => code.delivery(&first),
        _ => return crate::ops_proxy4a::hook(code, &hook, &args),
    };
    found
        .map(said_here)
        .map_err(|raised| Fault::class(&raised.class))
}

/// The test's launch guard, entered and left over the pipe.
pub(crate) struct AskGuard {
    pub(crate) session: i64,
}

impl LaunchGuard for AskGuard {
    fn enter(&mut self) -> Result<bool, GuardRaised> {
        match wire::ask(
            "guard",
            vec![("session", int(self.session)), ("method", text("enter"))],
        ) {
            Ok(Value::Bool(permitted)) => Ok(permitted),
            Ok(_) => Ok(false),
            Err(_) => Err(GuardRaised),
        }
    }
    fn exit(&mut self, raised: bool) -> Result<(), GuardRaised> {
        wire::ask(
            "guard",
            vec![
                ("session", int(self.session)),
                ("method", text("exit")),
                ("raised", Value::Bool(raised)),
            ],
        )
        .map(|_| ())
        .map_err(|_| GuardRaised)
    }
}

/// Core's look the test hands (`still_unloaded`): its answer `is True`, a raise a no (the reference's `_yes`).
fn still(session: i64) -> bool {
    matches!(
        wire::ask("still", vec![("session", int(session))]),
        Ok(Value::Bool(true))
    )
}

pub(crate) fn thread_of(line: &Value) -> Option<String> {
    word(field(line, "thread_id")).map(str::to_owned)
}

pub(crate) fn preflight() -> Value {
    markerfree::not_started("queue_preflight_failed")
}

fn goal_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    match name {
        "new" => {
            let paths = paths_of(line)?;
            let made = GoalContinuation::new(
                paths,
                crate::worlds::goal_world(session, car_adv::engine::goal::CAPABILITY),
            );
            GOALS.with(|codes| codes.borrow_mut().insert(session, made));
            Ok(Value::Null)
        }
        "hook" => {
            // the code is out of the table while its hook runs: an ask it makes may make another request here
            let taken = GOALS.with(|codes| codes.borrow_mut().remove(&session));
            let Some(mut code) = taken else {
                return Err(Fault::class("RuntimeError"));
            };
            let found = hook_of(&mut code, line);
            GOALS.with(|codes| codes.borrow_mut().insert(session, code));
            found
        }
        "resume" | "send" => {
            let hands = GOALS
                .with(|codes| {
                    codes
                        .borrow()
                        .get(&session)
                        .map(|code| code.hands().clone())
                })
                .ok_or_else(|| Fault::class("RuntimeError"))?;
            let Some(thread) = thread_of(line) else {
                return Ok(preflight());
            };
            let mut guard = AskGuard { session };
            let guard: Option<&mut dyn LaunchGuard> = if flag(line, "guard") {
                Some(&mut guard)
            } else {
                None
            };
            if name == "resume" {
                let look = || still(session);
                let look: Option<&dyn Fn() -> bool> = if flag(line, "still") {
                    Some(&look)
                } else {
                    None
                };
                return Ok(hands.resume_in(&thread, look, guard));
            }
            let Value::Str(prompt) = field(line, "prompt") else {
                return Ok(preflight());
            };
            let client = match field(line, "client_id") {
                Value::Null => None,
                Value::Str(client) => Some(client.as_str().unwrap_or_default().to_owned()),
                _ => Some(String::new()),
            };
            Ok(hands.send_in(
                &thread,
                prompt,
                client.as_deref(),
                Look::Within(guard),
                None,
            ))
        }
        "m2b_passed" => Ok(m2b(line)),
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such goal method",
        )),
    }
}

fn markerfree_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    match name {
        "new" => {
            let paths = paths_of(line)?;
            let open = crate::worlds::open_of(session, markerfree::CAPABILITY);
            let made = markerfree::make_with(&paths, open.clone())
                .ok_or_else(|| Fault::class("TypeError"))?;
            MARKERS.with(|codes| codes.borrow_mut().insert(session, (made, open)));
            Ok(Value::Null)
        }
        "hook" => {
            let taken = MARKERS.with(|codes| codes.borrow_mut().remove(&session));
            let Some((mut code, open)) = taken else {
                return Err(Fault::class("RuntimeError"));
            };
            let found = hook_of(code.as_mut(), line);
            MARKERS.with(|codes| codes.borrow_mut().insert(session, (code, open)));
            found
        }
        "send" => {
            let open = MARKERS
                .with(|codes| codes.borrow().get(&session).map(|(_, open)| open.clone()))
                .ok_or_else(|| Fault::class("RuntimeError"))?;
            let Some(thread) = thread_of(line) else {
                return Ok(preflight());
            };
            let Value::Str(prompt) = field(line, "prompt") else {
                return Ok(preflight());
            };
            let client = match field(line, "client_id") {
                Value::Null => None,
                Value::Str(client) => Some(client.as_str().unwrap_or_default().to_owned()),
                _ => Some(String::new()),
            };
            let mut guard = AskGuard { session };
            let guard: Option<&mut dyn LaunchGuard> = if flag(line, "guard") {
                Some(&mut guard)
            } else {
                None
            };
            Ok(markerfree::send_in(
                &open,
                markerfree::CAPABILITY,
                &thread,
                prompt,
                client.as_deref(),
                markerfree::text_input,
                Look::Within(guard),
            ))
        }
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such markerfree method",
        )),
    }
}

/// What a request the test's session was asked raised, as the forwarder raises it again.
fn error_out(error: &SessionError) -> Value {
    let mut map = Map::new();
    let (class, code, method, number) = match error {
        SessionError::Refused => ("SessionRefused", None, None, None),
        SessionError::Adapter(code) => ("AdapterError", Some(*code), None, None),
        SessionError::ByCodex { method, code } => {
            ("RefusedByCodex", None, Some(method.clone()), *code)
        }
        SessionError::Raised(class) => (*class, None, None, None),
    };
    map.insert("error".into(), text(class));
    map.insert("code".into(), code.map_or(Value::Null, text));
    map.insert("method".into(), method.as_deref().map_or(Value::Null, text));
    map.insert("number".into(), number.map_or(Value::Null, Value::from));
    Value::Object(map)
}

fn submitted_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    match name {
        "new" => {
            let object = match field(line, "object") {
                Value::Int(number) => number.as_i64().unwrap_or(0),
                _ => 0,
            };
            let mut channel = crate::worlds::object_of(session, "submitted", object);
            let method = word(field(line, "request")).unwrap_or_default().to_owned();
            let params = match field(line, "params") {
                Value::Null => None,
                other => Some(other.clone()),
            };
            let pending = session::submitted(channel.as_mut(), &method, params);
            PENDING.with(|held| held.borrow_mut().insert(session, (channel, pending)));
            Ok(Value::Null)
        }
        "answer" => {
            let held = PENDING.with(|held| held.borrow_mut().remove(&session));
            let Some((mut channel, pending)) = held else {
                return Err(Fault::class("RuntimeError"));
            };
            Ok(match pending.answer(channel.as_mut()) {
                Ok(found) => one("answer", found),
                Err(error) => error_out(&error),
            })
        }
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such submitted method",
        )),
    }
}

fn goals_failed(failure: car_adv_codex::codex::turns::Failure) -> Result<Value, Fault> {
    match failure {
        car_adv_codex::codex::turns::Failure::Unavailable(reason) => {
            Ok(one("unavailable", text(&reason)))
        }
        car_adv_codex::codex::turns::Failure::Raised(class) => Err(Fault::class(class)),
    }
}

fn goals_call(name: &str, line: &Value) -> Result<Value, Fault> {
    use car_adv_codex::codex::goals::Goals;
    let home = word(field(line, "home")).unwrap_or_default().to_owned();
    let reader = match Goals::new(&home, car_adv_codex::codex::home::codex_os()) {
        Ok(reader) => reader,
        Err(failure) => return goals_failed(failure),
    };
    match name {
        "home" => Ok(one("home", text(&reader.home))),
        "newest" => match reader.newest() {
            Ok(path) => Ok(one("path", text(&path))),
            Err(failure) => goals_failed(failure),
        },
        "read" => match reader.read(field(line, "thread_id")) {
            Ok(None) => Ok(one("goal", Value::Null)),
            Ok(Some(goal)) => {
                let mut map = Map::new();
                map.insert("goal_id".into(), text(&goal.goal_id));
                map.insert("status".into(), text(goal.status.as_str()));
                map.insert("updated_at_ms".into(), Value::from(goal.updated_at_ms));
                Ok(one("goal", Value::Object(map)))
            }
            Err(failure) => goals_failed(failure),
        },
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such goals method",
        )),
    }
}

/// `m2b_passed(view, measured)`: the version the view names, and M2b's entry where it is a pair.
fn m2b(line: &Value) -> Value {
    let version = match field(field(line, "view"), "engine") {
        Value::Object(engine) => match engine.get("version") {
            Some(Value::Str(version)) => version.as_str().map(str::to_owned),
            _ => None,
        },
        _ => None,
    };
    let entry = field(line, "entry");
    let pair = match (flag(line, "tuple"), entry) {
        (true, Value::Array(items)) if items.len() == 2 => match (&items[0], &items[1]) {
            (Value::Str(verdict), Value::Str(on)) => Some((
                verdict.as_str().unwrap_or_default().to_owned(),
                on.as_str().unwrap_or_default().to_owned(),
            )),
            _ => None,
        },
        _ => None,
    };
    Value::Bool(car_adv::engine::goal::m2b_passed(
        version.as_deref(),
        pair.as_ref()
            .map(|(verdict, on)| (verdict.as_str(), on.as_str())),
    ))
}
