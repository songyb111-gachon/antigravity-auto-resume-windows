//! Seat proxy4a's asked world: window_anchor's (car-adv `engine::anchor::WindowAnchor`), every hand asked of the test
//! (`{"ask": "world", "seam": "anchor_*"}`, answered by advproxy `proxy4a_worlds.py`) - its usage session (the test's
//! `code._session`), the pair the watcher told (`code._told`), core's Backend for it (`code._make_backend`), the
//! waiting thread's start (`code._begin`), the watcher's log line (`code._log`), and the request itself, started
//! through the test's own `subprocess.Popen` stand-in (car-adv's `Communicate` test seam). An unpatched `Popen` or no
//! session of the test's refuses there: nothing here starts a process or opens Codex. What the code decides of what it
//! read is car-adv's.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;

use car_adv::capabilities::Raised;
use car_adv::engine::anchor::{Communicate, RequestBackend, UsageSession, WindowAnchor};
use car_config::Paths;
use car_machine::json::{Map, Str, Value};

use crate::proxied::int;
use crate::wire::{self, field, text, word};

#[derive(Clone)]
struct Asker {
    session: i64,
    capability: String,
}

impl Asker {
    fn ask(&self, seam: &str, args: Vec<Value>) -> Result<Value, Raised> {
        wire::ask(
            "world",
            vec![
                ("session", int(self.session)),
                ("capability", text(&self.capability)),
                ("seam", text(seam)),
                ("args", Value::Array(args)),
            ],
        )
    }
}

fn number_of(found: &Value) -> i64 {
    match found {
        Value::Int(whole) => whole.as_i64().unwrap_or(0),
        _ => 0,
    }
}

fn texts(found: &Value) -> Vec<String> {
    match found {
        Value::Array(items) => items
            .iter()
            .map(|item| word(item).unwrap_or_default().to_owned())
            .collect(),
        _ => Vec::new(),
    }
}

fn bytes(found: &Value) -> Vec<u8> {
    match found {
        Value::Array(items) => items.iter().map(|item| number_of(item) as u8).collect(),
        Value::Str(each) => each.as_str().unwrap_or_default().as_bytes().to_vec(),
        _ => Vec::new(),
    }
}

// ------------------------------------------------------------------ the session

struct AskSession {
    asker: Asker,
    object: i64,
}

impl UsageSession for AskSession {
    fn call(&mut self, method: &str, params: &Value) -> Result<Value, Raised> {
        self.asker.ask(
            "anchor_call",
            vec![int(self.object), text(method), params.clone()],
        )
    }
}

impl Drop for AskSession {
    /// `with opened as session:` left: the test's object's `__exit__`.
    fn drop(&mut self) {
        let _ = self.asker.ask("anchor_exit", vec![int(self.object)]);
    }
}

// ------------------------------------------------------------------ core's Backend, as the test made it

struct Plain {
    argv: Vec<String>,
    environment: Vec<(OsString, OsString)>,
}

impl RequestBackend for Plain {
    fn argv(&self) -> Vec<String> {
        self.argv.clone()
    }
    fn environment(&self) -> Vec<(OsString, OsString)> {
        self.environment.clone()
    }
}

// ------------------------------------------------------------------ the request, the test's Popen

struct AskProcess {
    asker: Asker,
    object: i64,
}

impl Communicate for AskProcess {
    fn communicate(&mut self, timeout: f64) -> Result<(i64, Vec<u8>, Vec<u8>), bool> {
        match self.asker.ask(
            "anchor_communicate",
            vec![int(self.object), Value::Float(timeout)],
        ) {
            Ok(found) => Ok((
                number_of(field(&found, "code")),
                bytes(field(&found, "printed")),
                bytes(field(&found, "errors")),
            )),
            Err(raised) => Err(raised.class == "TimeoutExpired"),
        }
    }
    fn kill(&mut self) -> bool {
        self.asker
            .ask("anchor_kill", vec![int(self.object)])
            .is_ok()
    }
}

// ------------------------------------------------------------------ the waiting thread, the test's begin

thread_local! {
    /// The targets a `begin` was handed, by number, until the test's begin runs them (`{"call": "proxy4a", "method":
    /// "begun"}`).
    static BEGUN: RefCell<HashMap<i64, Box<dyn FnOnce() + Send>>> = RefCell::new(HashMap::new());
    static NEXT: RefCell<i64> = const { RefCell::new(0) };
}

/// The target `number` run, as the test's begin calls it; a number not held (run already) does nothing.
pub fn begun(number: i64) {
    let target = BEGUN.with(|held| held.borrow_mut().remove(&number));
    if let Some(target) = target {
        target();
    }
}

/// window_anchor's code with its world asked of the test.
pub fn anchor_world(paths: &Paths, session: i64, capability: &str) -> WindowAnchor {
    let asker = Asker {
        session,
        capability: capability.to_owned(),
    };
    let (opener, told, backend, begin, log, start) = (
        asker.clone(),
        asker.clone(),
        asker.clone(),
        asker.clone(),
        asker.clone(),
        asker,
    );
    WindowAnchor::new(
        paths.clone(),
        Some(Box::new(move || {
            let found = opener.ask("anchor_session", Vec::new())?;
            Ok(Box::new(AskSession {
                asker: opener.clone(),
                object: number_of(field(&found, "object")),
            }) as Box<dyn UsageSession>)
        })),
        Box::new(move || {
            let found = told.ask("anchor_told", Vec::new()).ok()?;
            match texts(&found).as_slice() {
                [exe, home] => Some((exe.clone(), home.clone())),
                _ => None,
            }
        }),
        Box::new(move || {
            let found = backend.ask("anchor_backend", Vec::new())?;
            let environment = match field(&found, "environment") {
                Value::Array(pairs) => pairs
                    .iter()
                    .map(|pair| {
                        let both = texts(pair);
                        (
                            OsString::from(both.first().cloned().unwrap_or_default()),
                            OsString::from(both.get(1).cloned().unwrap_or_default()),
                        )
                    })
                    .collect(),
                _ => Vec::new(),
            };
            Ok(Box::new(Plain {
                argv: texts(field(&found, "argv")),
                environment,
            }) as Box<dyn RequestBackend>)
        }),
        Box::new(move |target| {
            let number = NEXT.with(|next| {
                *next.borrow_mut() += 1;
                *next.borrow()
            });
            BEGUN.with(|held| held.borrow_mut().insert(number, target));
            begin.ask("anchor_begin", vec![int(number)]).map(|_| ())
        }),
        Box::new(move |line: &str| log.ask("anchor_log", vec![text(line)]).map(|_| ())),
        Box::new(car_platform::localclock::Crt),
    )
    .starting_with(Box::new(move |backend, folder, plain| {
        let mut environment = Map::new();
        for (name, value) in backend.environment() {
            environment.insert(
                Str::new(&name.to_string_lossy()),
                text(&value.to_string_lossy()),
            );
        }
        let argv = car_adv::engine::anchor::argv_for(backend, plain);
        let found = start.ask(
            "anchor_popen",
            vec![
                Value::Array(argv.iter().map(|each| text(each)).collect()),
                text(&folder.to_string_lossy()),
                Value::Object(environment),
                Value::Bool(plain),
            ],
        )?;
        Ok(Box::new(AskProcess {
            asker: start.clone(),
            object: number_of(field(&found, "object")),
        }) as Box<dyn Communicate>)
    }))
}

#[cfg(test)]
mod tests {
    /// The world's body names no way to this PC: no process start, no spawn, no Codex session of car-adv's, no
    /// registry - every hand is an ask of the test.
    #[test]
    fn the_asked_anchor_reaches_nothing_of_this_pc() {
        let source = include_str!("worlds_proxy4a.rs");
        let body = &source[..source.find("#[cfg(test)]").expect("tests")];
        for word in [
            "SystemStarter",
            "start_request",
            "std::process",
            "car_platform::spawn",
            "protocol::Session",
            "inuse::",
            "registry",
            "anchor::make",
        ] {
            assert!(!body.contains(word), "{word}");
        }
    }
}
