//! `codex/ipc.py`: the Codex Desktop app's own IPC pipe, `\\.\pipe\codex-ipc` - the forced stop near a usage limit
//! ([`stop_turn`]), the turn started after the reset ([`start_turn`]) and MSTEER2's line added to a running turn
//! ([`steer_turn`]) (seat adv72d).
//!
//! Every frame is 4 bytes of little-endian length and UTF-8 JSON; each request has one deadline for its whole answer,
//! however many broadcasts come first; the versions the app checks exactly are pinned ([`request_shape`]). Every
//! outcome is one closed word. The pipe's Windows calls are car-platform's `ipc_pipe` (D3): a connection refused
//! where its server is not this account's own, overlapped I/O cancelled and waited out at its deadline. The pipe's
//! name is a parameter: None is the Desktop's own, which a test never names (car-platform refuses it under test and
//! where `CAR_NO_REAL_IPC` is set).

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use car_machine::json::{Map, Options, Str, Value, to_string};
use car_machine::pyval;
use car_platform::ipc_pipe::{self, Pipe, PipeError, Way};

pub const PIPE: &str = ipc_pipe::DESKTOP_PIPE;
pub const READ_SECONDS: f64 = 5.0;
pub const INTERRUPT_SECONDS: f64 = 30.0;
pub const FRAMES_LIMIT: usize = 200;
pub const FRAME_LIMIT: usize = 8 * 1024 * 1024;
pub const CLIENT_TYPE: &str = car_config::names::SLUG;

/// The module's limits as a test has them patched (`patch.object(ipc, "READ_SECONDS", 1.0)`): a test seam of the
/// advanced proxy (seat proxy5d), read at each use as the reference reads its module's globals. Nothing in the
/// product sets it ([`tune`]), so every use is the constant above there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuned {
    pub read_seconds: f64,
    pub interrupt_seconds: f64,
    /// `FRAMES_LIMIT` (`range(FRAMES_LIMIT + 1)`: a negative one reads nothing).
    pub frames_limit: i64,
    pub frame_limit: i64,
}

impl Tuned {
    pub const SHIPPED: Tuned = Tuned {
        read_seconds: READ_SECONDS,
        interrupt_seconds: INTERRUPT_SECONDS,
        frames_limit: FRAMES_LIMIT as i64,
        frame_limit: FRAME_LIMIT as i64,
    };
}

static TUNED: Mutex<Option<Tuned>> = Mutex::new(None);

/// From now on these limits (None: the shipped ones); the ones before, for the caller to put back.
pub fn tune(found: Option<Tuned>) -> Option<Tuned> {
    std::mem::replace(
        &mut *TUNED.lock().unwrap_or_else(PoisonError::into_inner),
        found,
    )
}

/// The limits in force.
pub fn tuned() -> Tuned {
    TUNED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .unwrap_or(Tuned::SHIPPED)
}

/// `time.monotonic() + seconds` as a deadline: a wait of none or less is one already past.
fn deadline_after(seconds: f64) -> Instant {
    let now = Instant::now();
    Duration::try_from_secs_f64(seconds)
        .ok()
        .and_then(|wait| now.checked_add(wait))
        .unwrap_or(if seconds > 0.0 {
            now + Duration::from_secs(86_400 * 365)
        } else {
            now
        })
}

/// What came of one request: the closed words the journal keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Stopped,
    NotStopped,
    NoClient,
    VersionMismatch,
    NoPipe,
    NoAnswer,
    Unconfirmed,
    Refused,
    Broken,
    Held,
}

impl Stop {
    pub const fn as_str(self) -> &'static str {
        match self {
            Stop::Stopped => "stopped",
            Stop::NotStopped => "not_stopped",
            Stop::NoClient => "no_client",
            Stop::VersionMismatch => "version_mismatch",
            Stop::NoPipe => "no_pipe",
            Stop::NoAnswer => "no_answer",
            Stop::Unconfirmed => "unconfirmed",
            Stop::Refused => "refused",
            Stop::Broken => "broken",
            Stop::Held => "held",
        }
    }
}

/// `Start.STARTED`, `Steer.STEERED`.
pub const STARTED: &str = "started";
pub const STEERED: &str = "steered";

/// What a step raised: `_Failed(word)`, or another exception.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fail {
    Word(Stop),
    Raised,
}

impl From<PipeError> for Fail {
    fn from(error: PipeError) -> Fail {
        Fail::Word(match error {
            PipeError::NoPipe => Stop::NoPipe,
            PipeError::Broken => Stop::Broken,
            PipeError::NoAnswer => Stop::NoAnswer,
        })
    }
}

fn parsed(text: &str) -> Value {
    car_machine::compat::loads(text).unwrap_or(Value::Null)
}

/// `REQUESTS[method]` (and `INTERRUPT_EXPECTING` for the v4 stop): (version, the params' shape).
pub fn request_shape(method: &str, expecting: bool) -> Option<(i64, Value)> {
    let found = match (method, expecting) {
        ("initialize", _) => (0, car_config::names::CLIENT_TYPE),
        ("thread-owner-discovery", _) => {
            (1, r#"{"hostId": "local", "conversationId": "{thread}"}"#)
        }
        ("thread-follower-interrupt-turn", false) => {
            (3, r#"{"conversationId": "{thread}", "mode": "system"}"#)
        }
        ("thread-follower-interrupt-turn", true) => (
            4,
            r#"{"conversationId": "{thread}", "mode": "system", "expectedTurnId": "{turn}"}"#,
        ),
        ("thread-follower-start-turn", _) => (
            2,
            r#"{"conversationId": "{thread}", "turnStart": {"request": {"threadId": "{thread}", "clientUserMessageId": "{message}", "input": [{"type": "text", "text": "{text}", "text_elements": []}]}, "context": {"inheritThreadSettings": true}}}"#,
        ),
        ("thread-follower-steer-turn", _) => (
            1,
            r#"{"conversationId": "{thread}", "clientUserMessageId": "{message}", "input": [{"type": "text", "text": "{text}", "text_elements": []}], "restoreMessage": {"id": "{message}", "text": "{text}", "cwd": null, "context": {"workspaceRoots": [], "collaborationMode": null, "commentAttachments": []}}, "serviceTier": null, "attachments": [], "additionalContext": null, "toolOutput": null}"#,
        ),
        _ => return None,
    };
    Some((found.0, parsed(found.1)))
}

/// `_filled(shape, fields)`: every string `"{name}"` whose name is a field, replaced by that field.
pub fn filled(shape: &Value, fields: &[(&str, Value)]) -> Value {
    match shape {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), filled(value, fields)))
                .collect(),
        ),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| filled(item, fields)).collect())
        }
        Value::Str(text) => {
            if let Some(inner) = text
                .as_str()
                .and_then(|text| text.strip_prefix('{'))
                .and_then(|text| text.strip_suffix('}'))
                && let Some((_, value)) = fields.iter().find(|(name, _)| *name == inner)
            {
                return value.clone();
            }
            shape.clone()
        }
        other => other.clone(),
    }
}

/// Core's errand guard around the one writing that cannot be taken back: `__enter__`'s `permitted` and `__exit__`.
/// What a guard raised (any exception of its `__enter__` or `__exit__`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GateRaised;

pub trait Gate {
    fn enter(&mut self) -> Result<Value, GateRaised>;
    fn exit(&mut self) -> Result<(), GateRaised>;
}

/// What a request is written to and read from: the pipe's [`Channel`], or a test's own channel (`write`, `read`,
/// `close` - the reference's duck type, the advanced proxy's asked one).
pub trait Wire {
    fn write(&mut self, message: &Value) -> Result<(), Fail>;
    fn read(&mut self, seconds: f64) -> Result<Map, Fail>;
    fn close(&mut self);
}

/// One connection to the pipe.
pub struct Channel {
    pipe: Pipe,
}

impl Channel {
    /// `Channel(name)`: None is the Desktop's own pipe.
    pub fn open(name: Option<&str>) -> Result<Channel, Fail> {
        Ok(Channel {
            pipe: ipc_pipe::open(name.unwrap_or(PIPE))?,
        })
    }

    /// `Channel(name)` with the server's check as the caller has it (`server_trusted` read at the call: the advanced
    /// proxy's seam for a test's replacement of it).
    pub fn open_trusting(
        name: Option<&str>,
        trusted: &mut dyn FnMut(Option<u32>) -> bool,
    ) -> Result<Channel, Fail> {
        Ok(Channel {
            pipe: ipc_pipe::open_with(name.unwrap_or(PIPE), trusted)?,
        })
    }

    fn exactly(&mut self, size: usize, deadline: Instant) -> Result<Vec<u8>, Fail> {
        let mut found = Vec::with_capacity(size);
        while found.len() < size {
            let mut buffer = vec![0u8; size - found.len()];
            let left = deadline.saturating_duration_since(Instant::now());
            let got = self.pipe.io(Way::Read, &mut buffer, left.as_secs_f64())?;
            if got == 0 {
                return Err(Fail::Word(Stop::Broken));
            }
            found.extend_from_slice(&buffer[..got.min(buffer.len())]);
        }
        Ok(found)
    }

    /// `write(message)`: one frame.
    pub fn write(&mut self, message: &Value) -> Result<(), Fail> {
        let data = to_string(message, &Options::new()).map_err(|_| Fail::Raised)?;
        let mut frame = (data.len() as u32).to_le_bytes().to_vec();
        frame.extend_from_slice(data.as_bytes());
        let length = frame.len();
        if self.pipe.io(Way::Write, &mut frame, tuned().read_seconds)? != length {
            return Err(Fail::Word(Stop::Broken));
        }
        Ok(())
    }

    /// `read(seconds)`: one frame, a JSON object, all of it within `seconds` however many parts it comes in.
    pub fn read(&mut self, seconds: f64) -> Result<Map, Fail> {
        let deadline = deadline_after(seconds);
        let head = self.exactly(4, deadline)?;
        let size = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if !(0 < size && size as i64 <= tuned().frame_limit) {
            return Err(Fail::Word(Stop::Broken));
        }
        let body = self.exactly(size, deadline)?;
        let text = std::str::from_utf8(&body).map_err(|_| Fail::Word(Stop::Broken))?;
        match car_machine::compat::loads(text) {
            Ok(value) => value.into_object().map_err(|_| Fail::Word(Stop::Broken)),
            Err(car_machine::compat::LoadsError::Recursion) => Err(Fail::Raised),
            Err(_) => Err(Fail::Word(Stop::Broken)),
        }
    }

    pub fn close(&mut self) {
        self.pipe.close();
    }
}

impl Wire for Channel {
    fn write(&mut self, message: &Value) -> Result<(), Fail> {
        Channel::write(self, message)
    }
    fn read(&mut self, seconds: f64) -> Result<Map, Fail> {
        Channel::read(self, seconds)
    }
    fn close(&mut self) {
        Channel::close(self);
    }
}

fn get<'a>(map: &'a Map, key: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    map.get(key).unwrap_or(&NULL)
}

/// `_request(channel, client, method, shape, fields, target, seconds, gate)`: one request and its answer within one
/// deadline from its writing.
#[allow(clippy::too_many_arguments)]
fn request(
    channel: &mut dyn Wire,
    client: &Value,
    method: &str,
    shape: (i64, Value),
    fields: &[(&str, Value)],
    target: Option<&Value>,
    seconds: Option<f64>,
    gate: Option<&mut dyn Gate>,
    ids: &mut dyn FnMut() -> String,
) -> Result<Map, Fail> {
    let (version, params) = shape;
    let key = ids();
    let mut message = Map::new();
    message.insert(Str::from("type"), "request".into());
    message.insert(Str::from("requestId"), key.as_str().into());
    message.insert(Str::from("sourceClientId"), client.clone());
    message.insert(Str::from("version"), version.into());
    message.insert(Str::from("method"), method.into());
    message.insert(Str::from("params"), filled(&params, fields));
    if let Some(target) = target {
        message.insert(Str::from("targetClientId"), target.clone());
    }
    let message = Value::Object(message);
    match gate {
        None => channel.write(&message)?,
        Some(gate) => {
            let permitted = gate.enter().map_err(|GateRaised| Fail::Raised)?;
            let inner = if matches!(permitted, Value::Bool(true)) {
                channel.write(&message)
            } else {
                Err(Fail::Word(Stop::Held))
            };
            gate.exit().map_err(|GateRaised| Fail::Raised)?;
            inner?;
        }
    }
    let deadline = deadline_after(seconds.unwrap_or(tuned().read_seconds));
    let key = Value::from(key.as_str());
    for _ in 0..tuned().frames_limit.saturating_add(1).max(0) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let found = channel.read(left.as_secs_f64())?;
        if pyval::is(get(&found, "type"), "client-discovery-request") {
            let mut response = Map::new();
            response.insert(Str::from("canHandle"), Value::Bool(false));
            let mut reply = Map::new();
            reply.insert(Str::from("type"), "client-discovery-response".into());
            reply.insert(Str::from("requestId"), get(&found, "requestId").clone());
            reply.insert(Str::from("response"), Value::Object(response));
            channel.write(&Value::Object(reply))?;
            continue;
        }
        if !pyval::is(get(&found, "type"), "response") || !pyval::eq(get(&found, "requestId"), &key)
        {
            continue;
        }
        if pyval::is(get(&found, "resultType"), "success") {
            return Ok(found);
        }
        let error = get(&found, "error");
        if pyval::is(error, "no-client-found") {
            return Err(Fail::Word(Stop::NoClient));
        }
        if pyval::is(error, "request-version-mismatch") {
            return Err(Fail::Word(Stop::VersionMismatch));
        }
        return Err(Fail::Word(Stop::Refused));
    }
    Err(Fail::Word(Stop::NoAnswer))
}

/// `_stopped(answer, turn_id)`.
pub fn stopped(answer: &Map, turn_id: &Value) -> Stop {
    let named = match get(answer, "result") {
        Value::Object(result) => get(result, "interruptedTurnId").clone(),
        _ => Value::Null,
    };
    let Value::Str(named_text) = &named else {
        return Stop::NotStopped;
    };
    if named_text.is_empty() {
        return Stop::NotStopped;
    }
    if !pyval::truthy(turn_id) || pyval::eq(&named, turn_id) {
        Stop::Stopped
    } else {
        Stop::NotStopped
    }
}

/// `(hello.get("result") or {}).get("clientId")` and the owner after it: the client and the owner, or the word.
fn hello_and_owner(
    channel: &mut dyn Wire,
    thread_id: &Value,
    ids: &mut dyn FnMut() -> String,
) -> Result<Result<(Value, Value), Stop>, Fail> {
    let shape = request_shape("initialize", false).ok_or(Fail::Raised)?;
    let hello = request(
        channel,
        &"initializing-client".into(),
        "initialize",
        shape,
        &[],
        None,
        None,
        None,
        ids,
    )?;
    let result = get(&hello, "result");
    let client = if pyval::truthy(result) {
        match result {
            Value::Object(result) => get(result, "clientId").clone(),
            _ => return Err(Fail::Raised),
        }
    } else {
        Value::Null
    };
    if !matches!(&client, Value::Str(text) if !text.is_empty()) {
        return Ok(Err(Stop::Refused));
    }
    let shape = request_shape("thread-owner-discovery", false).ok_or(Fail::Raised)?;
    let owner = request(
        channel,
        &client,
        "thread-owner-discovery",
        shape,
        &[("thread", thread_id.clone())],
        None,
        None,
        None,
        ids,
    )?;
    let owner = get(&owner, "handledByClientId").clone();
    if !matches!(&owner, Value::Str(text) if !text.is_empty()) {
        return Ok(Err(Stop::NoClient));
    }
    Ok(Ok((client, owner)))
}

fn opened(name: Option<&str>) -> Result<Channel, &'static str> {
    Channel::open(name).map_err(|fail| match fail {
        Fail::Word(word) => word.as_str(),
        Fail::Raised => Stop::Broken.as_str(),
    })
}

fn word_of(done: Result<&'static str, Fail>) -> &'static str {
    match done {
        Ok(word) => word,
        Err(Fail::Word(word)) => word.as_str(),
        Err(Fail::Raised) => Stop::Broken.as_str(),
    }
}

/// `stop_turn(thread_id, turn_id, channel, gate)`: the Stop word of what came of it.
pub fn stop_turn(
    thread_id: &Value,
    turn_id: &Value,
    pipe: Option<&str>,
    gate: Option<&mut dyn Gate>,
    ids: &mut dyn FnMut() -> String,
) -> &'static str {
    let mut channel = match opened(pipe) {
        Ok(channel) => channel,
        Err(word) => return word,
    };
    stop_turn_on(&mut channel, thread_id, turn_id, gate, ids)
}

/// `stop_turn(thread_id, turn_id, channel=channel, gate)` on a channel already open (the reference's seam): the
/// channel is closed at the end, as the reference's `finally` closes it.
pub fn stop_turn_on(
    channel: &mut dyn Wire,
    thread_id: &Value,
    turn_id: &Value,
    gate: Option<&mut dyn Gate>,
    ids: &mut dyn FnMut() -> String,
) -> &'static str {
    let done = (|| -> Result<&'static str, Fail> {
        let (client, owner) = match hello_and_owner(channel, thread_id, ids)? {
            Ok(found) => found,
            Err(word) => return Ok(word.as_str()),
        };
        let expecting = pyval::truthy(turn_id);
        let shape =
            request_shape("thread-follower-interrupt-turn", expecting).ok_or(Fail::Raised)?;
        match request(
            channel,
            &client,
            "thread-follower-interrupt-turn",
            shape,
            &[("thread", thread_id.clone()), ("turn", turn_id.clone())],
            Some(&owner),
            Some(tuned().interrupt_seconds),
            gate,
            ids,
        ) {
            Ok(answer) => Ok(stopped(&answer, turn_id).as_str()),
            Err(Fail::Word(Stop::NoAnswer)) => Ok(Stop::Unconfirmed.as_str()),
            Err(other) => Err(other),
        }
    })();
    channel.close();
    word_of(done)
}

/// `start_turn(thread_id, text, channel, gate)`: STARTED, or the Stop word of what failed.
pub fn start_turn(
    thread_id: &Value,
    text: &Value,
    pipe: Option<&str>,
    gate: Option<&mut dyn Gate>,
    ids: &mut dyn FnMut() -> String,
) -> &'static str {
    let mut channel = match opened(pipe) {
        Ok(channel) => channel,
        Err(word) => return word,
    };
    start_turn_on(&mut channel, thread_id, text, gate, ids)
}

/// `start_turn(thread_id, text, channel=channel, gate)` on a channel already open, closed at the end.
pub fn start_turn_on(
    channel: &mut dyn Wire,
    thread_id: &Value,
    text: &Value,
    gate: Option<&mut dyn Gate>,
    ids: &mut dyn FnMut() -> String,
) -> &'static str {
    let done = (|| -> Result<&'static str, Fail> {
        let (client, owner) = match hello_and_owner(channel, thread_id, ids)? {
            Ok(found) => found,
            Err(word) => return Ok(word.as_str()),
        };
        let shape = request_shape("thread-follower-start-turn", false).ok_or(Fail::Raised)?;
        let message = Value::from(ids());
        match request(
            channel,
            &client,
            "thread-follower-start-turn",
            shape,
            &[
                ("thread", thread_id.clone()),
                ("message", message),
                ("text", text.clone()),
            ],
            Some(&owner),
            None,
            gate,
            ids,
        ) {
            Ok(_) => Ok(STARTED),
            Err(Fail::Word(Stop::NoAnswer)) => Ok(Stop::Unconfirmed.as_str()),
            Err(other) => Err(other),
        }
    })();
    channel.close();
    word_of(done)
}

/// `steer_turn(thread_id, text, message, channel, gate)`: STEERED, or the Stop word of what failed; one request
/// written once, UNCONFIRMED where it may have been.
pub fn steer_turn(
    thread_id: &Value,
    text: &Value,
    message: &Value,
    pipe: Option<&str>,
    gate: Option<&mut dyn Gate>,
    ids: &mut dyn FnMut() -> String,
) -> &'static str {
    let mut channel = match opened(pipe) {
        Ok(channel) => channel,
        Err(word) => return word,
    };
    steer_turn_on(&mut channel, thread_id, text, message, gate, ids)
}

/// `steer_turn(thread_id, text, message=message, channel=channel, gate)` on a channel already open, closed at the end.
pub fn steer_turn_on(
    channel: &mut dyn Wire,
    thread_id: &Value,
    text: &Value,
    message: &Value,
    gate: Option<&mut dyn Gate>,
    ids: &mut dyn FnMut() -> String,
) -> &'static str {
    let done = (|| -> Result<&'static str, Fail> {
        let (client, owner) = match hello_and_owner(channel, thread_id, ids)? {
            Ok(found) => found,
            Err(word) => return Ok(word.as_str()),
        };
        let shape = request_shape("thread-follower-steer-turn", false).ok_or(Fail::Raised)?;
        let message = if pyval::truthy(message) {
            message.clone()
        } else {
            Value::from(ids())
        };
        match request(
            channel,
            &client,
            "thread-follower-steer-turn",
            shape,
            &[
                ("thread", thread_id.clone()),
                ("message", message),
                ("text", text.clone()),
            ],
            Some(&owner),
            None,
            gate,
            ids,
        ) {
            Ok(_) => Ok(STEERED),
            Err(Fail::Word(Stop::NoAnswer | Stop::Broken) | Fail::Raised) => {
                Ok(Stop::Unconfirmed.as_str())
            }
            Err(other) => Err(other),
        }
    })();
    channel.close();
    word_of(done)
}
