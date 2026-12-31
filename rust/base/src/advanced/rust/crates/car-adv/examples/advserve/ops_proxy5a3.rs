//! advserve's calls of seat proxy5a3 (the engine families, completion part 5, third sitting), forwarded by advproxy's
//! `proxy5a3_*.py`: the chat's and the prompt queue's channels.
//!
//! * A channel the chat's or the prompt queue's code names at P5 is car-adv's ([`labelled`]): every shipped code is
//!   wrapped in hooked.rs's `Hooked`, whose `sender` hands what car-adv's code said here, and a channel of those two
//!   capabilities goes back to the test marked with its capability (`{"rust": n, "kind": "channel", "capability"}`,
//!   main.rs `said_reply`) - so the test meets it as the reference's class (`chat.Channel`, `promptqueue.ImageChannel`:
//!   advproxy proxy5a3_chat.py), whose `send` a test patches. What car-adv's channel sends is unchanged.
//! * Call `p5a3` with `method`: `channel.send` - a `chat.Channel(paths, session=)` or a `promptqueue.ImageChannel(paths,
//!   images, session=)` a test makes itself (or the runtime chat code's own `channel` a test calls): car-adv's send
//!   (`markerfree::send_in` with the chat's words or the queue's pictures, `promptqueue::image_input`), its session
//!   asked of the forwarder (worlds.rs `open_of`), a launch guard it hands entered over the pipe (ops_proxy5a2's
//!   `AskGuard`); `channel.pools` - car-adv's `pools()` of a channel made unbound (`markerfree::pools_of(None)`).
//! * [`code_call`]: prompt_queue's `sender(record, backend)` and `watched_due(view)`, and usage_pause's `_remember(thread,
//!   turn, window)` (car-adv test seam `StopInner::remember`), as a test calls them on the code.
//! * [`replace`] (runtime call `replace`): a state read a test replaced on the runtime's state itself
//!   (`runtime.state.continuations_in_flight = lambda: [...]`) is asked of the test at each read (`{"ask": "replaced",
//!   "session", "method"}`; car-adv test seam `Faults::replace`), until the test takes it away.
//! * [`code_scoped`] (runtime call `code_scoped`): a shipped code's own `Scoped` as the test reaches it on the code
//!   (`pause._scoped.continuations.end(...)`) - car-adv's `state::calls::scoped_call` on the runtime's scope of that
//!   capability (car-adv test seam `runtime::scoped_for`), a handle's method by its dotted name.

use std::cell::RefCell;
use std::collections::HashMap;

use car_adv::capabilities::{Code, Said, Spoke};
use car_adv::engine::usage::TurnSeen;
use car_adv::engine::usagestop::UsageStop;
use car_adv::engine::{chat, markerfree, promptqueue};
use car_adv_store::state::calls;
use car_adv_store::state::calls::Call;
use car_machine::json::{Str, Value};
use car_policy::plug::{Channel, HookFailed, Still, View};

use crate::Fault;
use crate::ops_proxy5a2::{AskGuard, preflight, thread_of};
use crate::wire::{field, word};

/// The capabilities whose channels go back to the test marked with their capability.
const LABELLED: &[&str] = &[chat::CAPABILITY, promptqueue::CAPABILITY];

thread_local! {
    /// The address of each labelled channel alive, and its capability.
    static LABELS: RefCell<HashMap<usize, String>> = RefCell::new(HashMap::new());
}

/// A channel car-adv's code named, kept with its capability; everything it does is car-adv's channel's.
struct Labelled {
    inner: Box<dyn Channel>,
}

impl Channel for Labelled {
    fn send(&self, thread_id: &str, prompt: &Str, client_id: Option<&str>, still: Still) -> Value {
        self.inner.send(thread_id, prompt, client_id, still)
    }
    fn pools(&self) -> Result<bool, HookFailed> {
        self.inner.pools()
    }
    fn pools_said(&self) -> Option<Result<Value, HookFailed>> {
        self.inner.pools_said()
    }
}

impl Drop for Labelled {
    fn drop(&mut self) {
        let address = self as *const Labelled as *const () as usize;
        let _ = LABELS.try_with(|labels| labels.borrow_mut().remove(&address));
    }
}

/// What `capability`'s code said at P5, a channel of the chat or the prompt queue kept with its capability.
pub fn labelled(capability: &str, said: Spoke) -> Spoke {
    match said {
        Ok(Said::Channel(inner)) if LABELLED.contains(&capability) => {
            let boxed = Box::new(Labelled { inner });
            let address = &*boxed as *const Labelled as *const () as usize;
            LABELS.with(|labels| labels.borrow_mut().insert(address, capability.to_owned()));
            Ok(Said::Channel(boxed))
        }
        other => other,
    }
}

/// The capability of a channel [`labelled`] kept, if `channel` is one.
pub fn capability_of<T: ?Sized>(channel: &T) -> Option<String> {
    let address = channel as *const T as *const () as usize;
    LABELS.with(|labels| labels.borrow().get(&address).cloned())
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    match word(field(line, "method")).unwrap_or_default() {
        "channel.send" => channel_send(line),
        "channel.pools" => Ok(markerfree::pools_of(None)),
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such p5a3 method",
        )),
    }
}

fn session_of(line: &Value) -> i64 {
    match field(line, "session") {
        Value::Int(number) => number.as_i64().unwrap_or(0),
        _ => 0,
    }
}

/// `send(thread_id, prompt, *, launch_guard=None, client_id=None)` of a test's own chat or picture channel.
fn channel_send(line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    let capability = word(field(line, "capability")).unwrap_or_default();
    if !LABELLED.contains(&capability) {
        return Err(Fault::new(
            "ValueError",
            "advproxy: not a channel's capability",
        ));
    }
    let open = crate::worlds::open_of(session, capability);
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
    let guard: Option<&mut dyn markerfree::LaunchGuard> =
        if matches!(field(line, "guard"), Value::Bool(true)) {
            Some(&mut guard)
        } else {
            None
        };
    let guard = markerfree::Look::Within(guard);
    Ok(match field(line, "images") {
        Value::Array(items) => {
            let images = items
                .iter()
                .map(|item| word(item).unwrap_or_default().to_owned())
                .collect();
            markerfree::send_in(
                &open,
                capability,
                &thread,
                prompt,
                client.as_deref(),
                promptqueue::image_input(images),
                guard,
            )
        }
        _ => markerfree::send_in(
            &open,
            capability,
            &thread,
            prompt,
            client.as_deref(),
            markerfree::text_input,
            guard,
        ),
    })
}

/// A hook of the runtime's code a test calls by name that this seat serves: prompt_queue's `sender(record, backend)`
/// (the channel, or DEFER) and `watched_due(view)`. None for any other.
pub fn code_call(
    code: &mut dyn Code,
    capability: &str,
    method: &str,
    arguments: &Value,
    view: &dyn View,
) -> Option<Result<Said, Fault>> {
    let nth = |index: usize| match arguments {
        Value::Array(items) => items.get(index).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    };
    if capability == car_adv_control::control::meter::PAUSE && method == "_remember" {
        return Some(remember(code, &nth(0), &nth(1), &nth(2)));
    }
    let chat = capability == car_adv::engine::chat::CAPABILITY;
    if capability != promptqueue::CAPABILITY && !chat {
        return None;
    }
    let first = nth(0);
    let raised = |raised: car_adv::capabilities::Raised| Fault::class(&raised.class);
    match method {
        // Integration 15 part 2: codex_chat's P5 sender too (test_advanced_chat RecoveryTests)
        "sender" => Some(code.sender(&first).map_err(raised)),
        _ if chat => None,
        "watched_due" => Some(match code.watched_due(view) {
            Some(found) => found.map_err(raised),
            None => Err(Fault::new("AttributeError", "watched_due")),
        }),
        _ => None,
    }
}

/// usage_pause's `_remember(thread, turn, window)`: the turn as the test hands it (its `ordinal`, `status`, `turn_id`),
/// the window a dict. A thread that is no text is the reference's raise inside its `try` - False.
fn remember(
    code: &mut dyn Code,
    thread: &Value,
    turn: &Value,
    window: &Value,
) -> Result<Said, Fault> {
    let stop = code
        .as_any()
        .and_then(|any| any.downcast_mut::<UsageStop>())
        .ok_or_else(|| Fault::new("AttributeError", "_remember"))?;
    let turn = TurnSeen {
        status: word(field(turn, "status")).unwrap_or_default().to_owned(),
        ordinal: field(turn, "ordinal").clone(),
        turn_id: field(turn, "turn_id").clone(),
    };
    let window = match window {
        Value::Object(map) => map.clone(),
        _ => Default::default(),
    };
    let Some(thread) = word(thread) else {
        return Ok(Said::Value(Value::Bool(false)));
    };
    Ok(Said::Value(Value::Bool(
        stop.with(|inner| inner.remember(thread, &turn, &window)),
    )))
}

/// The runtime call `code_scoped` {capability, name, args, kwargs}: `name` of the code's own `Scoped`.
pub fn code_scoped(
    shared: &car_adv::runtime::Shared,
    line: &Value,
    c: Call<'_>,
) -> Result<Value, Fault> {
    let capability = word(field(line, "capability")).unwrap_or_default();
    let name = word(field(line, "name")).unwrap_or_default();
    Ok(car_adv::runtime::scoped_for(
        shared,
        capability,
        |scoped| calls::scoped_call(scoped, name, c),
    )?)
}

/// The state reads a test may replace on the runtime's state (what car-adv's `Runtime::records` reads).
const REPLACEABLE: &[&str] = &[
    "messages_in_flight",
    "continuations_in_flight",
    "prompts_in_flight",
    "chats_in_flight",
];

/// `method` of `runtime`'s state asked of the test of `session` from now on (`on`), or the state's own again.
pub fn replace(runtime: &car_adv::runtime::Runtime, session: i64, method: &str, on: bool) {
    if !REPLACEABLE.contains(&method) {
        return;
    }
    if !on {
        runtime.faults.replace(method, None);
        return;
    }
    let name = method.to_owned();
    runtime.faults.replace(
        method,
        Some(std::sync::Arc::new(move || {
            use car_adv_store::state::Error;
            match crate::wire::ask(
                "replaced",
                vec![
                    ("session", crate::proxied::int(session)),
                    ("method", crate::wire::text(&name)),
                ],
            ) {
                Ok(value) => Ok(value
                    .into_array()
                    .map_err(|_| Error::type_error("advproxy: a replaced read gave no list"))?
                    .into_iter()
                    .filter_map(|item| item.into_object().ok())
                    .collect()),
                Err(raised) if raised.class == "StateError" => Err(Error::state(raised.class)),
                Err(_) => Err(Error::python(
                    "Exception",
                    "advproxy: a replaced read raised",
                )),
            }
        })),
    );
}
