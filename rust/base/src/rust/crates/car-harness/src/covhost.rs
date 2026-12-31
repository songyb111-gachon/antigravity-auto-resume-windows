//! Seat covhost: the T4 pieces no diff reached, for `tests/rustdiff/diffs_covhost.py`.
//!
//! * `covhost.oncewords` `{"path", "ops": [[op, ...args], ...]}`: car-control's `OnceWords` over one scratch file, op by
//!   op, as the reference's `oncewords.OnceWords(path)` is driven - `held`, `words`, `count`, `put` (with a guard that
//!   raises, where the op says so), `remove`, `unchanged`, `restore`, `prune` (the keys kept). Each answer, then the
//!   file's bytes (hex, or null for none) after the op.
//! * `covhost.app_homes` `{"bases": [text or null, ...]}`: `homefind::app_homes` over each scratch LOCALAPPDATA.
//! * `covhost.plugged_tools` `{"cases": [declared, ...]}`: `mcp::tools::plugged_tools` over each declaration list.
//!
//! And [`SurfacePlug`], the world's `surface_plug` (bridge.rs): a plug whose P10 answers are the world's, as the
//! reference's `_SurfacePlug` in diffs_covhost.py.

use std::path::Path;

use car_control::host::SystemHost;
use car_control::oncewords::{OnceWords, Put};
use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Answer, Hook, HookFailed, Plug, Surface};

use crate::{object, rejected};

fn raised(class: &str) -> Value {
    object([("raised", Value::from(class))])
}

fn text_at(args: &[Value], index: usize) -> String {
    match args.get(index) {
        Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

fn number_at(args: &[Value], index: usize) -> Option<f64> {
    match args.get(index) {
        Some(Value::Float(x)) => Some(*x),
        Some(Value::Int(int)) => int.as_i64().map(|each| each as f64),
        _ => None,
    }
}

fn held_value(held: &car_control::oncewords::Held) -> Value {
    let mut out = Map::new();
    for (key, (text, at)) in held {
        out.insert(
            Str::from(key.as_str()),
            object([
                ("text", Value::Str(text.clone())),
                ("written_at", Value::Float(*at)),
            ]),
        );
    }
    Value::Object(out)
}

fn file_hex(path: &Path) -> Value {
    match std::fs::read(path) {
        Ok(bytes) => Value::from(car_machine::hash::hex(&bytes)),
        Err(_) => Value::Null,
    }
}

/// One op on `words`: its answer as the reference writes it.
fn once_op(words: &OnceWords<'_>, op: &[Value]) -> Value {
    let name = text_at(op, 0);
    let args = &op[1.min(op.len())..];
    match name.as_str() {
        "held" => words.held().map_or_else(raised, |held| held_value(&held)),
        "words" => match words.words(&text_at(args, 0)) {
            Ok(found) => found.map_or(Value::Null, Value::Str),
            Err(class) => raised(class),
        },
        "count" => words
            .count()
            .map_or_else(raised, |count| Value::from(count as i64)),
        "put" => {
            let text = args.get(1).cloned().unwrap_or(Value::Null);
            let guard_raises = matches!(args.get(3), Some(Value::Bool(true)));
            match words.put(&text_at(args, 0), &text, number_at(args, 2), || {
                if guard_raises {
                    Err("RuntimeError")
                } else {
                    Ok(())
                }
            }) {
                Ok(done) => Value::Bool(done),
                Err(Put::Words(error)) => object([
                    ("raised", Value::from("OnceWordsError")),
                    ("message", Value::from(error.message.as_str())),
                    ("code", Value::from(error.code.as_str())),
                ]),
                Err(Put::Guard(class) | Put::Raised(class)) => raised(class),
            }
        }
        "remove" => words
            .remove(&text_at(args, 0))
            .map_or_else(raised, Value::Bool),
        "unchanged" => {
            let seen = match args.get(1) {
                Some(Value::Str(text)) => Some(text.clone()),
                _ => None,
            };
            match words.unchanged(&text_at(args, 0), seen.as_ref()) {
                Ok(answer) => answer.map_or(Value::Null, Value::Bool),
                Err(class) => raised(class),
            }
        }
        "restore" => words
            .restore(
                &text_at(args, 0),
                &args.get(1).cloned().unwrap_or(Value::Null),
                number_at(args, 2),
            )
            .map_or_else(raised, Value::Bool),
        "prune" => {
            let keep: Vec<String> = match args.first() {
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(|each| match each {
                        Value::Str(text) => text.as_str().map(str::to_owned),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            words
                .prune(|key| keep.iter().any(|each| each == key))
                .map_or_else(raised, |count| Value::from(count as i64))
        }
        _ => raised("UnknownOp"),
    }
}

fn oncewords(request: &Map) -> Value {
    let Some(Value::Str(path)) = request.get("path") else {
        return rejected("a path is required", "request_failed");
    };
    let path = path.as_str().unwrap_or_default().to_owned();
    let host = SystemHost::new(".");
    let words = OnceWords::of(&path, &host);
    let mut out = Vec::new();
    if let Some(Value::Array(ops)) = request.get("ops") {
        for op in ops {
            let Value::Array(op) = op else { continue };
            let answer = once_op(&words, op);
            out.push(Value::Array(vec![answer, file_hex(Path::new(&path))]));
        }
    }
    Value::Array(out)
}

/// `covhost.*`.
pub fn answer(call: &str, request: &Map) -> Value {
    match call {
        "covhost.oncewords" => object([("ok", Value::Bool(true)), ("value", oncewords(request))]),
        "covhost.app_homes" => {
            let host = SystemHost::new(".");
            let mut out = Vec::new();
            if let Some(Value::Array(bases)) = request.get("bases") {
                for base in bases {
                    let base = match base {
                        Value::Str(text) => text.as_str().map(str::to_owned),
                        _ => None,
                    };
                    let found = car_control::homefind::app_homes(&host, base.as_deref());
                    out.push(Value::Array(found.into_iter().map(Value::Str).collect()));
                }
            }
            object([("ok", Value::Bool(true)), ("value", Value::Array(out))])
        }
        "covhost.plugged_tools" => {
            let mut out = Vec::new();
            if let Some(Value::Array(cases)) = request.get("cases") {
                for case in cases {
                    out.push(Value::Array(car_control::mcp::tools::plugged_tools(Some(
                        case,
                    ))));
                }
            }
            object([("ok", Value::Bool(true)), ("value", Value::Array(out))])
        }
        _ => rejected("this call is not ported", crate::NOT_PORTED),
    }
}

/// The world's `surface_plug`: `{"mcp_tools": [...], "mcp_call": answer, "mcp_calls": {tool: answer},
/// "<surface>": answer}`. A key left out is DEFER; an answer `{"$raise": class}` raises (the hook fails); `"$echo"`
/// answers `{"summary": "echo", "data": {"echo": facts}}`.
pub struct SurfacePlug(pub Map);

fn hook(spec: Option<&Value>, facts: &Value) -> Hook<Value> {
    match spec {
        None => Ok(Answer::Defer),
        Some(Value::Object(map)) if map.contains_key("$raise") => Err(HookFailed),
        Some(Value::Str(text)) if text.as_str() == Some("$echo") => Ok(Answer::Is(object([
            ("summary", Value::from("echo")),
            ("data", object([("echo", facts.clone())])),
        ]))),
        Some(value) => Ok(Answer::Is(value.clone())),
    }
}

impl Plug for SurfacePlug {
    fn surface(&self, name: Surface, facts: &Value) -> Hook<Value> {
        if name != Surface::Mcp {
            return hook(self.0.get(name.as_str()), facts);
        }
        let request = match facts {
            Value::Object(map) => map.get("request").cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        };
        if request == Value::from("tools") {
            return match self.0.get("mcp_tools") {
                None => Ok(Answer::Defer),
                Some(Value::Object(map)) if map.contains_key("$raise") => Err(HookFailed),
                Some(tools) => Ok(Answer::Is(object([("tools", tools.clone())]))),
            };
        }
        let tool = match facts {
            Value::Object(map) => map.get("tool").cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        };
        let per_tool = match (self.0.get("mcp_calls"), &tool) {
            (Some(Value::Object(calls)), Value::Str(name)) => calls.get(name),
            _ => None,
        };
        hook(per_tool.or_else(|| self.0.get("mcp_call")), facts)
    }
}
