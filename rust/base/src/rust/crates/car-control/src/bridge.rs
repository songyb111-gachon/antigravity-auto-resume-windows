//! The JSON bridge over the shared control layer - its commands, its framing and its refusals.
//!
//! The standalone window drives the product through this, so it re-implements no validation, defaults or
//! persistence. Two ways to call it, one set of commands:
//!
//! * one command per process: `<command> [json]` writes exactly one JSON object on stdout ([`emit`], with the
//!   argument read by [`argument`] and [`payload`]);
//! * `serve`: one line per request, `{"id": n, "command": "...", "argument": {...}}`, one line per reply,
//!   `{"id": n, "reply": {...}}`, where `reply` is exactly what the one-shot form would have printed ([`serve`]).
//!
//! A rejected request always answers `{"ok": false, "error": "...", "error_code": "..."}`: the English sentence and
//! the stable code, and nothing else - no traceback, no path, no identifier.
//!
//! The wire is UTF-8 and one line per message, written by car-machine's writer exactly as
//! `json.dumps(..., ensure_ascii=False, allow_nan=False)` writes it (D5, D12).

use std::io::{Read, Write};

use car_machine::compat::loads;
use car_machine::json::{Map, Options, Str, Value, to_string};
use car_machine::pytext;

use crate::error::{ControlError, FALLBACK_CODE, Failure, Res, refuse};
use crate::layer::Control;

pub mod command;
pub mod reply;
pub use command::{Asked, Command, Given, given};
pub use reply::Reply;

/// Big enough for the largest Save the settings layer accepts (`MAX_LINE`), counted in characters.
pub const MAX_LINE: usize = 1024 * 1024;
/// The one-shot form's argument that means "the JSON argument is on stdin".
pub const STDIN_ARGUMENT: &str = "-";
/// What a rejection says when nothing more precise is known.
pub const GENERIC_ERROR: &str = "the request could not be completed";
/// How many days a statistics request may cover.
pub const DAYS: (i64, i64) = (1, 3650);

/// `_rejected(message, code)`: the only shape a refusal leaves here in.
pub fn rejected(message: impl Into<Str>, code: &str) -> Value {
    Reply::Refused {
        message: message.into(),
        code: code.into(),
    }
    .into_value()
}

/// The generic refusal.
pub fn generic() -> Value {
    rejected(GENERIC_ERROR, FALLBACK_CODE)
}

/// Why a line could not be written at all: Python's own exception ended the loop (or the call).
#[derive(Debug, PartialEq, Eq)]
pub enum Fatal {
    /// `json.dumps` succeeded and the stream's strict UTF-8 refused the text (a lone surrogate), or the last
    /// candidate - the caller's plain refusal - could not be written either.
    Unwritable,
}

/// `encode(*candidates)`: the first of `candidates` that can be written as strict JSON, as one line; the last is
/// written unguarded.
pub fn encode(candidates: &[Value]) -> Result<String, Fatal> {
    let options = Options::wire();
    for candidate in &candidates[..candidates.len() - 1] {
        match to_string(candidate, &options) {
            Ok(line) => return Ok(line),
            Err(error) if error.is_unwritable() => continue,
            Err(_) => return Err(Fatal::Unwritable),
        }
    }
    to_string(candidates.last().expect("a last candidate"), &options).map_err(|_| Fatal::Unwritable)
}

/// `_payload(raw)`: only a missing argument means "no argument"; a text is JSON that must be an object.
pub fn payload(raw: &Value) -> Result<Map, ControlError> {
    match raw {
        Value::Null => return Ok(Map::new()),
        Value::Str(text) if text.is_empty() => return Ok(Map::new()),
        Value::Object(map) => return Ok(map.clone()),
        Value::Str(_) => {}
        _ => return Err(ControlError::plain("argument must be a JSON object")),
    }
    let Value::Str(text) = raw else {
        unreachable!()
    };
    // `json.loads(text)`: a text holding half of a pair is read like any other text.
    loads_text(text)
        .map_err(|_| ControlError::plain("argument must be JSON"))?
        .into_object()
        .map_err(|_| ControlError::plain("argument must be a JSON object"))
}

/// `json.loads(text)` over a Python `str`, lone surrogates and all. car-machine's reader takes a `&str`, which
/// cannot hold one, so each lone surrogate stands in as a private-use character the text holds neither raw nor
/// as an escape (no `\u` of its high half), and the stand-ins are turned back in what was read. A surrogate
/// outside a string is a syntax error as a stand-in is, and a raw high half beside a raw low half stays two
/// characters, as Python's scanner keeps them (only two escapes join).
fn loads_text(text: &Str) -> Result<Value, car_machine::compat::LoadsError> {
    if let Some(plain) = text.as_str() {
        return loads(plain);
    }
    let lowered = text.as_bytes().to_ascii_lowercase();
    let taken: std::collections::HashSet<u32> = text.code_points().collect();
    let mut standing: Vec<(u32, char)> = Vec::new();
    let mut next = 0xF0000_u32;
    let mut plain = String::new();
    for point in text.code_points() {
        if let Some(character) = char::from_u32(point) {
            plain.push(character);
            continue;
        }
        if let Some((_, known)) = standing.iter().find(|(each, _)| *each == point) {
            plain.push(*known);
            continue;
        }
        let character = loop {
            let candidate = next;
            next += 1;
            let high = 0xD800 + ((candidate - 0x10000) >> 10);
            let escape = format!("\\u{high:04x}");
            if !taken.contains(&candidate)
                && !lowered
                    .windows(escape.len())
                    .any(|window| window == escape.as_bytes())
            {
                break char::from_u32(candidate).expect("a private-use plane");
            }
        };
        standing.push((point, character));
        plain.push(character);
    }
    let mut value = loads(&plain)?;
    restore(&mut value, &standing);
    Ok(value)
}

fn restore_text(text: &Str, standing: &[(u32, char)]) -> Str {
    let is_standing = |point: u32| standing.iter().any(|(_, each)| *each as u32 == point);
    if !text.code_points().any(is_standing) {
        return text.clone();
    }
    let points = text.code_points().map(|point| {
        standing
            .iter()
            .find(|(_, each)| *each as u32 == point)
            .map_or(point, |(lone, _)| *lone)
    });
    Str::from_code_points(points).expect("code points read from a Str")
}

fn restore(value: &mut Value, standing: &[(u32, char)]) {
    match value {
        Value::Str(text) => *text = restore_text(text, standing),
        Value::Array(items) => items.iter_mut().for_each(|item| restore(item, standing)),
        Value::Object(map) => {
            let old = std::mem::take(map);
            for (key, mut each) in old {
                restore(&mut each, standing);
                map.insert(restore_text(&key, standing), each);
            }
        }
        _ => {}
    }
}

/// `_argument(raw, stream)`: the one-shot form's JSON argument, as given or read from `stdin` for `-`.
pub fn argument(raw: &str, stdin: Option<&mut dyn Read>) -> Result<Value, ControlError> {
    if raw != STDIN_ARGUMENT {
        return Ok(Value::from(raw));
    }
    let Some(stream) = stdin else {
        return Ok(Value::from(""));
    };
    let mut bytes = Vec::new();
    if stream.read_to_end(&mut bytes).is_err() {
        return Err(ControlError::plain("argument must be JSON"));
    }
    match String::from_utf8(bytes) {
        // `reconfigure(newline="\n")`: no translation; a leading BOM is a character like another.
        Ok(text) => Ok(Value::from(text)),
        Err(_) => Err(ControlError::plain("argument must be JSON")),
    }
}

/// `statistics_days(payload)`: absent, or a number from 1 to 3650.
pub fn statistics_days(payload: &Map) -> Res<Option<Value>> {
    let days = payload.get("days").unwrap_or(&car_machine::json::NULL);
    let valid = match days {
        Value::Null => true,
        Value::Int(_) | Value::Float(_) => {
            let number = match days {
                Value::Float(x) => *x,
                Value::Int(int) => int
                    .as_i64()
                    .map(|each| each as f64)
                    .unwrap_or_else(|| int.to_string().parse().unwrap_or(f64::INFINITY)),
                _ => f64::NAN,
            };
            (DAYS.0 as f64) <= number && number <= (DAYS.1 as f64)
        }
        _ => false,
    };
    if !valid {
        return refuse(
            format!("days must be a number from {} to {}", DAYS.0, DAYS.1),
            FALLBACK_CODE,
        );
    }
    Ok(match days {
        Value::Null => None,
        other => Some(other.clone()),
    })
}

/// `_flag(payload)`: the `enabled` field of a switch request - a real boolean, or a refusal.
pub fn flag(payload: &Map) -> Res<bool> {
    match payload.get("enabled") {
        Some(Value::Bool(on)) => Ok(*on),
        _ => refuse("enabled must be true or false", "invalid_enabled"),
    }
}

/// `_boolean(payload, name)`: an optional flag - absent is False, a real boolean is itself, anything else refused.
pub fn boolean(payload: &Map, name: &str) -> Res<bool> {
    match payload.get(name) {
        None => Ok(false),
        Some(Value::Bool(on)) => Ok(*on),
        Some(_) => refuse(format!("{name} must be true or false"), FALLBACK_CODE),
    }
}

fn dispatch(control: &Control, command: Command, payload: &Map) -> Reply {
    match crate::commands::run(control, command, payload) {
        Ok(reply) => reply,
        Err(Failure::Control(error)) => error.into(),
        Err(Failure::Other(_)) => ControlError::plain(GENERIC_ERROR).into(),
    }
}

/// `_plugged(control, command, argument)`: a command the bridge has none of its own for, put to the edition's
/// plug (P10). Refused, as every unknown command always was, unless the plug answers it with a JSON object.
fn plugged(control: &Control, command: &Value, argument: &Value) -> Result<Reply, ControlError> {
    if !control.plug().is_null()
        && let Value::Str(name) = command
    {
        let facts = payload(argument).ok().map(|body| {
            let mut asked = Map::new();
            asked.insert(Str::from("command"), Value::Str(name.clone()));
            asked.insert(Str::from("argument"), Value::Object(body));
            Value::Object(asked)
        });
        if let Some(facts) = facts
            && let car_policy::plug::Answer::Is(added) = control
                .plug()
                .surface(car_policy::plug::Surface::Bridge, &facts)
        {
            return Ok(Reply::named("result", added));
        }
    }
    Err(ControlError::plain("unknown command"))
}

/// One request line, answered: the id to echo and the reply.
fn answer(control: &Control, line: &str) -> (Value, Value) {
    if line.chars().count() > MAX_LINE {
        return (
            Value::Null,
            refused(&ControlError::plain("request too large")),
        );
    }
    let request = match loads(line) {
        Ok(request) => request,
        Err(_) => return (Value::Null, rejected("request must be JSON", FALLBACK_CODE)),
    };
    let Value::Object(request) = &request else {
        return (
            Value::Null,
            refused(&ControlError::plain("request must be a JSON object")),
        );
    };
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let whole = matches!(&id, Value::Null) || matches!(&id, Value::Int(_));
    if !whole {
        return (id, refused(&ControlError::plain("id must be an integer")));
    }
    let reply = unwound(|| {
        let argument = request.get("argument").unwrap_or(&car_machine::json::NULL);
        match Asked::read(request.get("command").unwrap_or(&car_machine::json::NULL)) {
            Asked::Known(command) => match payload(argument) {
                Ok(body) => dispatch(control, command, &body),
                Err(error) => error.into(),
            },
            Asked::Other(command) => {
                plugged(control, command, argument).unwrap_or_else(Reply::from)
            }
        }
    });
    (id, reply)
}

/// D15's boundary for the bridge: Python's `except Exception` around a command (`dispatch`, :550-553, and `serve`,
/// :607-611) is, for a panic, an unwind caught here. A panic is the generic refusal, as any exception the reference
/// does not name is, and the caller goes on to read the next line (or to exit as the refusal does).
fn unwound(work: impl FnOnce() -> Reply) -> Value {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work().into_value())) {
        Ok(reply) => reply,
        Err(_) => generic(),
    }
}

fn refused(error: &ControlError) -> Value {
    rejected(error.message.clone(), &error.code)
}

fn envelope(id: &Value, reply: &Value) -> Value {
    let mut map = Map::new();
    map.insert(Str::from("id"), id.clone());
    map.insert(Str::from("reply"), reply.clone());
    Value::Object(map)
}

/// What `serve` ended with: the code the process exits with.
pub const SERVED: i32 = 0;
/// A stream that could not be decoded or a line that could not be written ends Python's loop with a traceback.
pub const CRASHED: i32 = 1;

/// `serve(control, stream_in, stream_out)`: answer requests, one line each, until the input closes. A request that
/// cannot be parsed still gets exactly one reply line.
///
/// The input is read as Python's text stream reads it: UTF-8, strict, in chunks of 8192 bytes, lines ending at
/// `\n` only. Bytes that are not UTF-8 raise inside the `for` loop, outside its `try`: the lines before the chunk
/// that held them are answered, and the loop ends.
pub fn serve(control: &Control, input: &mut dyn Read, output: &mut dyn Write) -> i32 {
    const CHUNK: usize = 8192;
    let mut pending: Vec<u8> = Vec::new();
    let mut buffer = vec![0u8; CHUNK];
    let mut text = String::new();
    loop {
        let read = match input.read(&mut buffer) {
            Ok(read) => read,
            Err(_) => return CRASHED,
        };
        let end = read == 0;
        pending.extend_from_slice(&buffer[..read]);
        // The incremental decoder: a sequence cut by the chunk waits for the next one.
        let (valid, rest) = match std::str::from_utf8(&pending) {
            Ok(all) => (all.len(), 0),
            Err(error) => {
                if error.error_len().is_some() || end {
                    return CRASHED;
                }
                (error.valid_up_to(), pending.len() - error.valid_up_to())
            }
        };
        text.push_str(std::str::from_utf8(&pending[..valid]).unwrap_or_default());
        pending.drain(..valid);
        debug_assert_eq!(pending.len(), rest);
        while let Some(at) = text.find('\n') {
            let line: String = text.drain(..=at).collect();
            if !line_done(control, &line, output) {
                return CRASHED;
            }
        }
        if end {
            if !text.is_empty() {
                let line = std::mem::take(&mut text);
                if !line_done(control, &line, output) {
                    return CRASHED;
                }
            }
            return SERVED;
        }
    }
}

/// One line of the stream, answered and written. False where Python's loop would have died.
fn line_done(control: &Control, raw: &str, output: &mut dyn Write) -> bool {
    let line = pytext::strip(raw.trim_start_matches('\u{feff}'));
    if line.is_empty() {
        return true;
    }
    // Before the id is known (the reading of the line itself) a panic is the generic refusal with a null id.
    let (id, reply) =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| answer(control, line)))
            .unwrap_or_else(|_| (Value::Null, generic()));
    let line = match encode(&[
        envelope(&id, &reply),
        envelope(&id, &generic()),
        envelope(&car_machine::json::NULL, &reply),
        envelope(&car_machine::json::NULL, &generic()),
    ]) {
        Ok(line) => line,
        Err(_) => return false,
    };
    // `stream_out.write(line + "\n")`: one write, as the reference makes it.
    output
        .write_all(format!("{line}\n").as_bytes())
        .and_then(|_| output.flush())
        .is_ok()
}

/// `_emit(payload)`: the one-shot form's only way out - one reply object as one line, and the exit code.
pub fn emit(reply: Value, output: &mut dyn Write) -> i32 {
    let options = Options::wire();
    let (line, reply) = match to_string(&reply, &options) {
        Ok(line) => (line, reply),
        Err(error) if error.is_unwritable() => {
            let refusal = generic();
            match to_string(&refusal, &options) {
                Ok(line) => (line, refusal),
                Err(_) => return CRASHED,
            }
        }
        Err(_) => return CRASHED,
    };
    if output.write_all(format!("{line}\n").as_bytes()).is_err() {
        return CRASHED;
    }
    match &reply {
        Value::Object(map) => match map.get("ok") {
            None => 0,
            Some(other) => i32::from(!car_machine::pyval::truthy(other)),
        },
        _ => 0,
    }
}

/// `main(argv)` without argparse: the one-shot form over the arguments after `--home`. `argv` is the command, then
/// its JSON argument (or `-`) if it takes one, and for `compat-import` the bootstrap's `--file` and `--origin`.
/// Choosing a command and refusing a malformed command line is the entry point's (car-bin).
pub fn one_shot(
    control: &Control,
    argv: &[String],
    stdin: &mut dyn Read,
    output: &mut dyn Write,
) -> i32 {
    let Some(command) = argv.first() else {
        return 2;
    };
    let mut json = String::new();
    let (mut file, mut origin) = (None, None);
    let mut rest = argv[1..].iter();
    while let Some(word) = rest.next() {
        match word.as_str() {
            "--file" => file = rest.next().cloned(),
            "--origin" => origin = rest.next().cloned(),
            _ => json = word.clone(),
        }
    }
    // `dispatch`'s `except Exception` answers a panic with the generic refusal, and `_emit` gives it exit 1.
    let reply = unwound(
        || match argument(&json, Some(stdin)).and_then(|raw| payload(&raw)) {
            Ok(mut body) => {
                let Some(command) = Command::from_name(command) else {
                    return ControlError::plain("unknown command").into();
                };
                if command == Command::CompatImport
                    && let Some(path) = file.filter(|each| !each.is_empty())
                {
                    body.insert(Str::from("path"), Value::from(path));
                    if let Some(origin) = origin.filter(|each| !each.is_empty()) {
                        body.insert(Str::from("origin"), Value::from(origin));
                    }
                }
                dispatch(control, command, &body)
            }
            Err(error) => error.into(),
        },
    );
    emit(reply, output)
}
