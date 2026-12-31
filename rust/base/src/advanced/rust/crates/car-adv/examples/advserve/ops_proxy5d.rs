//! advserve's calls of seat proxy5d, forwarded by advproxy `proxy5d_*.py`. Call `p5d` with `method`:
//!
//! * `ipc.open` / `ipc.write` / `ipc.read` / `ipc.close` - car-adv's `codex::ipc::Channel` (a test's `ipc.Channel(name)`),
//!   kept here by the forwarder's session; `ipc.trusted` - `server_trusted(pid)`; `ipc.turn` - `stop_turn`,
//!   `start_turn`, `steer_turn` over a channel kept here, one opened by the pipe's name, or the test's own channel
//!   asked (`write`, `read`, `close` - its duck type), with the test's gate asked around the one writing.
//!
//! **No pipe of this PC's is opened here**: a name is opened only where it is a scratch pipe of a test's own
//! (`\\.\pipe\car-test-...`, the fixtures' names, made by the test in the run); the Codex Desktop's own pipe and every
//! other name are refused as where no app runs (`no_pipe`), before anything is called. The module's limits
//! (`READ_SECONDS`, `INTERRUPT_SECONDS`, `FRAMES_LIMIT`, `FRAME_LIMIT`) come with each call as the test has them patched
//! (car-adv `ipc::tune`, put back after the call); `server_trusted`, where the test replaced it, is asked.
//! * `compat.*` - car-adv's `compatdata` over the test's own documents and folders ([`compat`]).
//! * `autocheck.*` - car-adv's grade and record over the test's tables and folders ([`autocheck`]).
//! * `wmi.*` - car-adv's `codex::wmi_escape` roles and probe over asked hands, nothing started ([`wmi`]).
//! * `sessions.*`, `conversation.view`, `threads.own` - car-adv's readers of the test's Codex home ([`reads`]);
//!   `protocol.methods_for_row` - car-adv's rule over a test's patched row of CAPABILITY_METHODS.

mod autocheck;
mod compat;
mod reads;
mod wmi;

use std::cell::RefCell;
use std::collections::HashMap;

use car_adv_codex::codex::ipc;
use car_adv_codex::codex::ipc::{Channel, Fail, Gate, GateRaised, Stop, Tuned, Wire};
use car_machine::json::{Map, Str, Value};

use crate::Fault;
use crate::wire::{self, field, text, word};

fn object<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    let mut map = Map::new();
    for (name, value) in pairs {
        map.insert(Str::new(name), value);
    }
    Value::Object(map)
}

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(number) => number.as_i64().map(|number| number as f64),
        Value::Float(number) => Some(*number),
        _ => None,
    }
}

fn whole(value: &Value) -> Option<i64> {
    match value {
        Value::Int(number) => number.as_i64(),
        _ => None,
    }
}

thread_local! {
    /// The channels a test opened (`ipc.Channel(name)`), by its forwarder's session.
    static CHANNELS: RefCell<HashMap<i64, Channel>> = RefCell::new(HashMap::new());
}

/// A session the test let go: its channel closed.
pub fn forget(session: i64) {
    let gone = CHANNELS.with(|held| held.borrow_mut().remove(&session));
    if let Some(mut channel) = gone {
        channel.close();
    }
}

/// Whether `name` is a scratch pipe of a test's own: `\\.\pipe\car-test-...` (case as Windows has it, none), never the
/// Desktop's.
pub fn scratch_pipe(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with(r"\\.\pipe\car-test-")
        && !lower.contains("codex-ipc")
        && !lower[r"\\.\pipe\".len()..].contains(['\\', '/'])
}

/// The limits of the call, as the test's module has them; put back when dropped.
struct Tuning(Option<Tuned>);

impl Tuning {
    fn enter(line: &Value) -> Tuning {
        let tuned = field(line, "tuned");
        let found = match (
            number(field(tuned, "read")),
            number(field(tuned, "interrupt")),
            whole(field(tuned, "frames")),
            whole(field(tuned, "frame")),
        ) {
            (
                Some(read_seconds),
                Some(interrupt_seconds),
                Some(frames_limit),
                Some(frame_limit),
            ) => Some(Tuned {
                read_seconds,
                interrupt_seconds,
                frames_limit,
                frame_limit,
            }),
            _ => None,
        };
        Tuning(ipc::tune(found))
    }
}

impl Drop for Tuning {
    fn drop(&mut self) {
        ipc::tune(self.0);
    }
}

/// `{"ask": "p5d", "session": asker, "name", ...}`: the test's answer `{"ok"}`, `{"failed": word}` or `{"raised"}`.
fn ask(asker: &Value, name: &str, mut fields: Vec<(&str, Value)>) -> Result<Value, Fail> {
    fields.insert(0, ("session", asker.clone()));
    fields.insert(1, ("name", text(name)));
    let found = wire::ask("p5d", fields).map_err(|_| Fail::Raised)?;
    if let Value::Object(map) = &found
        && let Some(value) = map.get("ok")
    {
        return Ok(value.clone());
    }
    match word(field(&found, "failed")).and_then(stop_of) {
        Some(stop) => Err(Fail::Word(stop)),
        None => Err(Fail::Raised),
    }
}

fn stop_of(word: &str) -> Option<Stop> {
    [
        Stop::Stopped,
        Stop::NotStopped,
        Stop::NoClient,
        Stop::VersionMismatch,
        Stop::NoPipe,
        Stop::NoAnswer,
        Stop::Unconfirmed,
        Stop::Refused,
        Stop::Broken,
        Stop::Held,
    ]
    .into_iter()
    .find(|stop| stop.as_str() == word)
}

/// The test's own channel, asked: its `write(message)`, `read(seconds)` and `close()`.
struct AskedWire {
    asker: Value,
}

impl Wire for AskedWire {
    fn write(&mut self, message: &Value) -> Result<(), Fail> {
        ask(&self.asker, "write", vec![("message", message.clone())]).map(|_| ())
    }
    fn read(&mut self, seconds: f64) -> Result<Map, Fail> {
        // `found.get(...)` of what is no dict raises (AttributeError)
        ask(
            &self.asker,
            "read",
            vec![("seconds", Value::Float(seconds))],
        )?
        .into_object()
        .map_err(|_| Fail::Raised)
    }
    fn close(&mut self) {
        let _ = ask(&self.asker, "close", Vec::new());
    }
}

/// The test's gate, asked: `gate()`'s `__enter__` (its `permitted`) and `__exit__`.
struct AskedGate {
    asker: Value,
}

impl Gate for AskedGate {
    fn enter(&mut self) -> Result<Value, GateRaised> {
        ask(&self.asker, "gate_enter", Vec::new()).map_err(|_| GateRaised)
    }
    fn exit(&mut self) -> Result<(), GateRaised> {
        ask(&self.asker, "gate_exit", Vec::new())
            .map(|_| ())
            .map_err(|_| GateRaised)
    }
}

/// `server_trusted(pid)` as the test's module has it: car-platform's own, or the test's replacement asked.
fn trusting(asker: &Value, asked: bool) -> impl FnMut(Option<u32>) -> bool + '_ {
    move |pid| {
        if !asked {
            return car_platform::ipc_pipe::server_trusted(pid);
        }
        let pid = pid.map_or(Value::Null, |pid| Value::from(i64::from(pid)));
        matches!(
            ask(asker, "trusted", vec![("pid", pid)]),
            Ok(Value::Bool(true))
        )
    }
}

fn opened(name: &Value, asker: &Value, trust_asked: bool) -> Result<Channel, Stop> {
    match word(name) {
        Some(name) if scratch_pipe(name) => {
            Channel::open_trusting(Some(name), &mut trusting(asker, trust_asked)).map_err(|fail| {
                match fail {
                    Fail::Word(stop) => stop,
                    Fail::Raised => Stop::Broken,
                }
            })
        }
        // not a pipe of the test's own: refused as where no app runs, nothing opened
        _ => Err(Stop::NoPipe),
    }
}

fn failed(stop: Stop) -> Value {
    object([("failed", text(stop.as_str()))])
}

fn ok(value: Value) -> Value {
    object([("ok", value)])
}

fn with_kept<R>(session: i64, body: impl FnOnce(&mut Channel) -> R) -> Option<R> {
    let taken = CHANNELS.with(|held| held.borrow_mut().remove(&session));
    let mut channel = taken?;
    let found = body(&mut channel);
    CHANNELS.with(|held| held.borrow_mut().insert(session, channel));
    Some(found)
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let args = crate::list(field(line, "args"));
    let _tuning = Tuning::enter(line);
    let session = whole(field(line, "session")).unwrap_or(0);
    let asker = field(line, "asker").clone();
    let trust_asked = matches!(field(line, "trust_asked"), Value::Bool(true));
    Ok(match method.as_str() {
        "ipc.open" => match opened(&arg(&args, 0), &asker, trust_asked) {
            Ok(channel) => {
                forget(session);
                CHANNELS.with(|held| held.borrow_mut().insert(session, channel));
                ok(Value::Null)
            }
            Err(stop) => failed(stop),
        },
        "ipc.write" => {
            let message = arg(&args, 0);
            match with_kept(session, |channel| channel.write(&message)) {
                Some(Ok(())) => ok(Value::Null),
                Some(Err(Fail::Word(stop))) => failed(stop),
                // a channel closed, or a message JSON cannot write: the reference's ctypes raises
                Some(Err(Fail::Raised)) | None => object([("raised", text("OSError"))]),
            }
        }
        "ipc.read" => {
            let seconds = number(&arg(&args, 0)).unwrap_or(ipc::READ_SECONDS);
            match with_kept(session, |channel| channel.read(seconds)) {
                Some(Ok(found)) => ok(Value::Object(found)),
                Some(Err(Fail::Word(stop))) => failed(stop),
                Some(Err(Fail::Raised)) => object([("raised", text("RecursionError"))]),
                None => object([("raised", text("OSError"))]),
            }
        }
        "ipc.close" => {
            let _ = with_kept(session, Channel::close);
            ok(Value::Null)
        }
        "ipc.trusted" => {
            let pid = whole(&arg(&args, 0))
                .filter(|pid| *pid > 0)
                .and_then(|pid| u32::try_from(pid).ok());
            ok(Value::Bool(car_platform::ipc_pipe::server_trusted(pid)))
        }
        "ipc.turn" => ok(text(turn(line, &args, &asker, trust_asked))),
        each if each.starts_with("compat.") => compat::call(&each["compat.".len()..], &args)?,
        each if each.starts_with("wmi.") => wmi::call(&each["wmi.".len()..], line, &args)?,
        each if each.starts_with("autocheck.") => {
            autocheck::call(&each["autocheck.".len()..], line, &args)?
        }
        each if each.starts_with("sessions.") => {
            reads::sessions_call(&each["sessions.".len()..], line, &args)?
        }
        "conversation.view" => reads::conversation_view(&args)?,
        "threads.own" => reads::threads_own(&args)?,
        // `protocol.methods_for_capability` over the test's own row of CAPABILITY_METHODS (a `patch.dict` of it)
        "protocol.methods_for_row" | "protocol.methods_for_declared" => {
            let row: Vec<String> = crate::list(&arg(&args, 0))
                .iter()
                .filter_map(|each| word(each).map(str::to_owned))
                .collect();
            let found = if method == "protocol.methods_for_row" {
                car_adv_codex::codex::protocol::methods_for_row(&row)
            } else {
                car_adv_codex::codex::protocol::methods_for_declared(&row)
            };
            ok(Value::Array(found.iter().map(|each| text(each)).collect()))
        }
        other => return Err(Fault::new("AttributeError", other)),
    })
}

/// `stop_turn` / `start_turn` / `steer_turn`: the word of what came of it.
fn turn(line: &Value, args: &[Value], asker: &Value, trust_asked: bool) -> &'static str {
    let kind = word(field(line, "kind")).unwrap_or_default().to_owned();
    let (thread, extra, message) = (arg(args, 0), arg(args, 1), arg(args, 2));
    let mut ids = car_platform::ipc_pipe::uuid4;
    let mut asked_gate = AskedGate {
        asker: asker.clone(),
    };
    let gate: Option<&mut dyn Gate> = if matches!(field(line, "gate"), Value::Bool(true)) {
        Some(&mut asked_gate)
    } else {
        None
    };
    let mut run = |channel: &mut dyn Wire, gate: Option<&mut dyn Gate>| match kind.as_str() {
        "stop" => ipc::stop_turn_on(channel, &thread, &extra, gate, &mut ids),
        "start" => ipc::start_turn_on(channel, &thread, &extra, gate, &mut ids),
        _ => ipc::steer_turn_on(channel, &thread, &extra, &message, gate, &mut ids),
    };
    let channel = field(line, "channel");
    if let Some(kept) = whole(field(channel, "rust")) {
        // the test's `ipc.Channel(name)`: closed at the end, as the reference's `finally` closes it
        return with_kept(kept, |opened| run(opened, gate)).unwrap_or(Stop::Broken.as_str());
    }
    if matches!(field(channel, "asked"), Value::Bool(true)) {
        return run(
            &mut AskedWire {
                asker: asker.clone(),
            },
            gate,
        );
    }
    match opened(field(channel, "pipe"), asker, trust_asked) {
        Ok(mut opened) => run(&mut opened, gate),
        Err(stop) => stop.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::scratch_pipe;

    #[test]
    fn only_a_tests_own_scratch_pipe_is_ever_opened() {
        for refused in [
            r"\\.\pipe\codex-ipc",
            r"\\.\PIPE\CODEX-IPC",
            r"\\.\pipe\car-test-codex-ipc",
            r"\\.\pipe\other",
            r"\\.\pipe\car-test-x\..\codex-ipc",
            r"\\server\pipe\car-test-x",
            "",
        ] {
            assert!(!scratch_pipe(refused), "{refused}");
        }
        for allowed in [
            r"\\.\pipe\car-test-ipc-0123abcd",
            r"\\.\pipe\car-test-ipc-sqos-ff",
        ] {
            assert!(scratch_pipe(allowed), "{allowed}");
        }
    }
}
