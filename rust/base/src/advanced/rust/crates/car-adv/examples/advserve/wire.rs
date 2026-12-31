//! The pipe of `advserve`: one JSON line each way, and the questions car-adv asks the test back while a call waits.
//!
//! A line from the test with `"call"` is a request (answered with `{"id", "reply"}`); one with `"answer"` or `"raise"`
//! answers the question this process asked last. A request read while an answer is awaited is a call the test made
//! from inside its answer (a code that reads its `Scoped`, a channel's errand that asks again): it is handled there,
//! nested, before the wait goes on - the same rule as car-harness's `proxy.rs`.

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};
use std::thread::ThreadId;

use car_adv::capabilities::Raised;
use car_machine::json::{Map, Options, Str, Value, from_str, to_string};

/// One line from the test, or None at the end of its input (the test process is gone: this one ends too).
pub fn read() -> Option<Value> {
    let mut line = String::new();
    loop {
        line.clear();
        let read = std::io::stdin().lock().read_line(&mut line).ok()?;
        if read == 0 {
            return None;
        }
        if !line.trim().is_empty() {
            return from_str(line.trim_end()).ok().map(floats_in);
        }
    }
}

/// JSON has no NaN or infinity: the pipe carries one as `{"__float__": "nan" | "inf" | "-inf"}` (pipe.py's rule).
fn floats_in(value: Value) -> Value {
    match value.into_object() {
        Ok(map) if map.len() == 1 && map.contains_key("__float__") => {
            match map.get("__float__").and_then(word) {
                Some("nan") => Value::Float(f64::NAN),
                Some("inf") => Value::Float(f64::INFINITY),
                Some("-inf") => Value::Float(f64::NEG_INFINITY),
                _ => Value::Object(map),
            }
        }
        Ok(map) => Value::Object(
            map.into_iter()
                .map(|(key, item)| (key, floats_in(item)))
                .collect(),
        ),
        Err(value) => match value.into_array() {
            Ok(items) => Value::Array(items.into_iter().map(floats_in).collect()),
            Err(other) => other,
        },
    }
}

fn floats_out(value: &Value) -> Value {
    match value {
        Value::Float(number) if !number.is_finite() => {
            let said = if number.is_nan() {
                "nan"
            } else if *number > 0.0 {
                "inf"
            } else {
                "-inf"
            };
            let mut map = Map::new();
            map.insert(Str::new("__float__"), text(said));
            Value::Object(map)
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), floats_out(item)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(floats_out).collect()),
        other => other.clone(),
    }
}

/// One line to the test.
pub fn write(value: &Value) {
    let text = to_string(value, &Options::new())
        .or_else(|_| to_string(&floats_out(value), &Options::new()))
        .unwrap_or_else(|_| "{}".to_owned());
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes());
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

pub fn text(word: &str) -> Value {
    Value::Str(Str::new(word))
}

pub fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    match value {
        Value::Object(map) => map.get(name).unwrap_or(&NULL),
        _ => &NULL,
    }
}

pub fn word(value: &Value) -> Option<&str> {
    match value {
        Value::Str(text) => text.as_str(),
        _ => None,
    }
}

// ------------------------------------------------------------------ asks from a thread of car-adv's own (seat proxy5a)
//
// car-adv's headless follower follows a turn on a thread of its own (`car-headless`) and calls the session it was
// handed - a test's fake app server - from there, while the test's thread goes on with its own calls. The pipe is one
// line each way, read and written by this process's main thread: an ask made on the follower's thread waits in WORKERS
// until the main thread asks it, which it does as each request of the test begins and before its reply is written
// (`serve_workers`), and while car-adv's own waits on the main thread are handed to it (`headless::set_waiter`). The
// test answers it inside whatever call it is making then, on its own thread, as it answers every ask. A thread whose
// caller waits for it (`spawn_deep`'s) asks on the pipe itself, as before.

type Pending = (Value, mpsc::Sender<Result<Value, Raised>>);

static MAIN: OnceLock<ThreadId> = OnceLock::new();
static WORKERS: Mutex<VecDeque<Pending>> = Mutex::new(VecDeque::new());

/// The thread that reads and writes the pipe: the one that calls this first (main).
pub fn mark_main() {
    let _ = MAIN.set(std::thread::current().id());
}

fn on_main() -> bool {
    MAIN.get()
        .is_none_or(|main| *main == std::thread::current().id())
}

/// A thread of car-adv's that runs beside the pipe's own: the headless follower's (`car-headless`); seat proxy5b4: the
/// loopback API's request threads (`local-api-request`, courier::api - each asks the test's layer, Secrets and clock)
/// and the resident's Telegram poll (`telegram`, courier::resident - a test's poller started and watched). Any other
/// thread (a document read on `car_machine::stack::spawn_deep`'s big stack, whose caller waits for it) asks on the
/// pipe itself, as before - its caller is not using it. Seat proxy5e2: the report's job threads (`compat-report`,
/// report::flow `start`) queue too - their command's caller waits only until the job takes the mutex, then goes on with
/// the pipe.
fn beside() -> bool {
    !on_main()
        && matches!(
            std::thread::current().name(),
            Some("car-headless" | "local-api-request" | "telegram" | "compat-report")
        )
}

/// On the main thread: every ask a thread of car-adv's queued, asked now, in order, each answer handed back.
pub fn serve_workers() {
    if !on_main() {
        return;
    }
    loop {
        let next = WORKERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        let Some((message, reply)) = next else {
            return;
        };
        let _ = reply.send(asked(&message));
    }
}

/// `{"ask": kind, ...fields}`, and the test's answer: its value, or what it raised. Asked from a thread of car-adv's
/// own, it waits for the main thread to ask it (`serve_workers`).
pub fn ask(kind: &str, fields: Vec<(&str, Value)>) -> Result<Value, Raised> {
    let mut map = Map::new();
    map.insert(Str::new("ask"), text(kind));
    for (name, value) in fields {
        map.insert(Str::new(name), value);
    }
    let message = Value::Object(map);
    if beside() {
        let (reply, answer) = mpsc::channel();
        WORKERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back((message, reply));
        return answer.recv().unwrap_or_else(|_| {
            Err(Raised {
                class: "RuntimeError".to_owned(),
                cause: None,
                at: None,
            })
        });
    }
    asked(&message)
}

fn asked(message: &Value) -> Result<Value, Raised> {
    write(message);
    loop {
        let Some(line) = read() else {
            std::process::exit(0);
        };
        if !matches!(field(&line, "call"), Value::Null) {
            let reply = crate::handle(&line);
            write(&reply);
            continue;
        }
        if let Value::Object(map) = &line {
            if let Some(answer) = map.get("answer") {
                return Ok(answer.clone());
            }
            if let Some(class) = map.get("raise") {
                return Err(Raised {
                    class: word(class).unwrap_or("Exception").to_owned(),
                    cause: word(field(&line, "cause")).map(str::to_owned),
                    at: word(field(&line, "at")).map(str::to_owned),
                });
            }
        }
    }
}
