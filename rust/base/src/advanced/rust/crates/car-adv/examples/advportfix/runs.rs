//! REVIEW-adv F3: the gh runner and `communicate` (the anchor's request, the weekly check) under one time limit over
//! the output and the exit. A case's argv is the diff's own (cmd.exe, PING.EXE to 127.0.0.1); the time an answer took
//! is given as its class: how many of the case's `parts` (seconds) it reached.

use std::sync::Arc;
use std::time::Instant;

use car_adv_control::report::github::{Call, Jobs, ProcessRunner, RunError, Runner};
use car_adv_machine::jsonx::object;
use car_machine::json::Value;

/// car-platform's job, as the product adopts gh into it.
struct Job;

impl Jobs for Job {
    fn adopt(&self, child: &mut car_platform::spawn::Child) -> std::io::Result<()> {
        car_platform::job::adopt(child)
    }
}

fn texts(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Str(text) => text.as_str().unwrap_or_default().to_owned(),
                _ => String::new(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Int(number) => number.as_i64().unwrap_or(0) as f64,
        Value::Float(number) => *number,
        _ => 0.0,
    }
}

fn came(started: Instant, parts: &Value) -> Value {
    let took = started.elapsed().as_secs_f64();
    let reached = match parts {
        Value::Array(items) => items.iter().filter(|part| took >= number(part)).count(),
        _ => 0,
    };
    Value::from(reached as i64)
}

/// [argv, stdin text or null, timeout, parts] -> {"code", "out", "err"} or {"raised"}, and "came".
pub fn gh(case: &Value) -> Value {
    let Value::Array(parts) = case else {
        return Value::Null;
    };
    let get = |index: usize| parts.get(index).cloned().unwrap_or(Value::Null);
    let root = std::env::var("SystemRoot").unwrap_or_default();
    let call = Call {
        argv: texts(&get(0)),
        env: std::env::vars().collect(),
        cwd: root,
        stdin: match &get(1) {
            Value::Str(text) => Some(text.as_bytes().to_vec()),
            _ => None,
        },
        timeout: number(&get(2)) as u64,
        flags: 0,
    };
    let started = Instant::now();
    let answer = ProcessRunner {
        jobs: Arc::new(Job),
    }
    .run(&call);
    let came = came(started, &get(3));
    match answer {
        Ok((code, out, err)) => object([
            ("code", code.into()),
            ("out", out.as_str().into()),
            ("err", err.as_str().into()),
            ("came", came),
        ]),
        Err(RunError::Refused(code)) => object([
            ("raised", "ReportRefused".into()),
            ("refusal", code.as_str().into()),
            ("came", came),
        ]),
        Err(RunError::Timeout) => object([("raised", "GhTimeout".into()), ("came", came)]),
        Err(RunError::Failed(class)) => object([("raised", class.into()), ("came", came)]),
        Err(RunError::Raised(class)) => object([("raised", class.as_str().into()), ("came", came)]),
    }
}

/// [argv, timeout, parts] -> `finish_request`'s dict and "came".
pub fn finish(case: &Value) -> Value {
    use car_platform::spawn::{Spawn, Stream, SystemStarter};
    let Value::Array(parts) = case else {
        return Value::Null;
    };
    let get = |index: usize| parts.get(index).cloned().unwrap_or(Value::Null);
    let started = Instant::now();
    let spawn = Spawn::new(texts(&get(0))).with_streams(Stream::Null, Stream::Piped, Stream::Piped);
    let Ok(child) = SystemStarter.start_listed(&spawn) else {
        return object([("raised", "OSError".into())]);
    };
    let done = car_adv::engine::anchor::finish_request(child, number(&get(1)));
    let token = |found: Option<i64>| found.map_or(Value::Null, Value::from);
    object([
        (
            "end",
            if done.timed_out {
                "timed_out"
            } else {
                "exited"
            }
            .into(),
        ),
        ("code", token(done.code)),
        ("input", token(done.tokens[0])),
        ("cached", token(done.tokens[1])),
        ("output", token(done.tokens[2])),
        ("refused", Value::Bool(done.refused)),
        ("came", came(started, &get(2))),
    ])
}

/// [argv, count, timeout, parts] -> {"ends", "came"}: `count` hooks of one runtime, each on a thread of its own inside
/// the runtime's Gil, each waiting for its own request with `finish_request` (seat advgil, AUDIT-LEFT W2).
pub fn beside(case: &Value) -> Value {
    use car_platform::spawn::{Spawn, Stream, SystemStarter};
    let Value::Array(parts) = case else {
        return Value::Null;
    };
    let get = |index: usize| parts.get(index).cloned().unwrap_or(Value::Null);
    let (argv, count, timeout) = (texts(&get(0)), number(&get(1)) as usize, number(&get(2)));
    let gil = Arc::new(car_adv_machine::Gil::default());
    let started = Instant::now();
    let threads: Vec<_> = (0..count)
        .map(|_| {
            let (gil, argv) = (gil.clone(), argv.clone());
            std::thread::spawn(move || {
                gil.enter(|| {
                    let spawn =
                        Spawn::new(argv).with_streams(Stream::Null, Stream::Piped, Stream::Piped);
                    let Ok(child) = SystemStarter.start_listed(&spawn) else {
                        return Value::from("raised");
                    };
                    let done = car_adv::engine::anchor::finish_request(child, timeout);
                    Value::from(if done.timed_out {
                        "timed_out"
                    } else {
                        "exited"
                    })
                })
            })
        })
        .collect();
    let ends: Vec<Value> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap_or(Value::Null))
        .collect();
    object([
        ("ends", Value::Array(ends)),
        ("came", came(started, &get(3))),
    ])
}
