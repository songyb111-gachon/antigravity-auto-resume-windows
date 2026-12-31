//! `p5d` `sessions.*`, `conversation.view`, `threads.own`: car-adv's readers of a test's own Codex home
//! (`codex::sessions::Origins`, `codex::conversation::Conversation`, `codex::threads::Threads`), forwarded by advproxy
//! `proxy5d_sessions.py` and `proxy5d_reads.py`. Every read is over the home the test handed (the real one is refused on
//! its side first); a test's replacement of `Origins._row` is asked back (car-adv `sessions::replace_row`).

use std::collections::BTreeSet;

use car_adv_codex::codex::conversation::Conversation;
use car_adv_codex::codex::sessions;
use car_adv_codex::codex::sessions::Origins;
use car_adv_codex::codex::threads::Threads;
use car_adv_codex::codex::turns::{Failure, Read};
use car_machine::json::Value;

use super::{arg, object, ok, whole};
use crate::Fault;
use crate::wire::{self, field, text, word};

fn os() -> car_adv_codex::codex::turns::SharedOs {
    car_adv_codex::codex::home::codex_os()
}

/// A read's answer: `{"ok": value}`, `{"unavailable": reason}` (the reference's TurnsUnavailable) or `{"raised"}`.
fn said<T>(found: Read<T>, each: impl FnOnce(T) -> Value) -> Value {
    match found {
        Ok(value) => ok(each(value)),
        Err(Failure::Unavailable(reason)) => object([("unavailable", text(&reason))]),
        Err(Failure::Raised(class)) => object([("raised", text(class))]),
    }
}

fn maybe_text(found: Option<String>) -> Value {
    found.map_or(Value::Null, |each| text(&each))
}

/// A class a replaced `_row` raised, as car-adv's `Failure::Raised` keeps one.
fn class_of(found: &Value) -> &'static str {
    match word(found).unwrap_or_default() {
        "AttributeError" => "AttributeError",
        "KeyError" => "KeyError",
        "TypeError" => "TypeError",
        "ValueError" => "ValueError",
        "OSError" => "OSError",
        _ => "RuntimeError",
    }
}

/// The test's replaced `Origins._row`, asked with the id while this call runs; put back when dropped.
struct Replaced(bool);

impl Replaced {
    fn enter(line: &Value) -> Replaced {
        if !matches!(field(line, "replaced"), Value::Bool(true)) {
            return Replaced(false);
        }
        let asker = field(line, "asker").clone();
        let row: sessions::ReplacedRow = Box::new(move |_home, thread| {
            let found = wire::ask(
                "p5d",
                vec![
                    ("session", asker.clone()),
                    ("name", text("row")),
                    ("thread", thread.clone()),
                ],
            )
            .map_err(|_| Failure::Raised("RuntimeError"))?;
            if let Value::Str(reason) = field(&found, "unavailable") {
                return Err(Failure::Unavailable(
                    reason.as_str().unwrap_or_default().to_owned(),
                ));
            }
            if !matches!(field(&found, "raised"), Value::Null) {
                return Err(Failure::Raised(class_of(field(&found, "raised"))));
            }
            match field(&found, "ok") {
                Value::Object(row) => Ok(Some(row.clone())),
                _ => Ok(None),
            }
        });
        sessions::replace_row(Some(row));
        Replaced(true)
    }
}

impl Drop for Replaced {
    fn drop(&mut self) {
        if self.0 {
            sessions::replace_row(None);
        }
    }
}

fn names_in(value: &Value) -> Option<Vec<(String, String)>> {
    let Value::Array(pairs) = value else {
        return None;
    };
    Some(
        pairs
            .iter()
            .filter_map(|pair| match pair {
                Value::Array(both) => Some((
                    word(&arg(both, 0))?.to_owned(),
                    word(&arg(both, 1))?.to_owned(),
                )),
                _ => None,
            })
            .collect(),
    )
}

pub fn sessions_call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    let home = word(&arg(args, 0))
        .ok_or_else(|| Fault::class("TypeError"))?
        .to_owned();
    let _replaced = Replaced::enter(line);
    let reader = Origins { home, os: os() };
    let thread = arg(args, 1);
    Ok(match method {
        "rollout" => said(reader.rollout(&thread), maybe_text),
        "find" => {
            let names = names_in(&arg(args, 2));
            said(reader.find(&thread, names.as_deref()), |(path, how)| {
                Value::Array(vec![maybe_text(path), text(how)])
            })
        }
        "names" => said(reader.names(), |found| {
            Value::Array(
                found
                    .into_iter()
                    .map(|(id, path)| Value::Array(vec![text(&id), text(&path)]))
                    .collect(),
            )
        }),
        "origin" => said(reader.origin(&thread), |(row, first)| {
            Value::Array(vec![
                row.map_or(Value::Null, Value::Object),
                first.map_or(Value::Null, Value::Object),
            ])
        }),
        "events_since" => {
            let offset = match arg(args, 2) {
                Value::Null => None,
                other => Some(whole(&other).ok_or_else(|| Fault::class("TypeError"))?),
            };
            said(reader.events_since(&thread, offset), |(kinds, next)| {
                Value::Array(vec![
                    Value::Array(kinds.iter().map(|each| text(each)).collect()),
                    next.map_or(Value::Null, Value::from),
                ])
            })
        }
        "newest_event" => said(reader.newest_event(&thread), |found| match found {
            None => Value::Null,
            Some((kind, payload)) => Value::Array(vec![text(&kind), text(&payload)]),
        }),
        other => return Err(Fault::new("AttributeError", other)),
    })
}

pub fn conversation_view(args: &[Value]) -> Result<Value, Fault> {
    let home = word(&arg(args, 0))
        .ok_or_else(|| Fault::class("TypeError"))?
        .to_owned();
    let reader = Conversation { home, os: os() };
    Ok(said(reader.view(&arg(args, 1)), Value::Array))
}

pub fn threads_own(args: &[Value]) -> Result<Value, Fault> {
    let home = word(&arg(args, 0))
        .ok_or_else(|| Fault::class("TypeError"))?
        .to_owned();
    let limit = whole(&arg(args, 1)).ok_or_else(|| Fault::class("TypeError"))?;
    let skip: BTreeSet<String> = match &arg(args, 2) {
        Value::Array(items) => items
            .iter()
            .filter_map(|each| word(each).map(str::to_owned))
            .collect(),
        _ => BTreeSet::new(),
    };
    let reader = Threads { home, os: os() };
    Ok(said(reader.own(limit, &skip), |found| {
        Value::Array(
            found
                .into_iter()
                .map(|(thread, name)| Value::Array(vec![text(&thread), text(&name)]))
                .collect(),
        )
    }))
}
