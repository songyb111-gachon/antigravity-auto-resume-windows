//! `control/remote.py` (seat S7.3b): the Dashboard cards' bridge commands of the loopback API and of Telegram. What the two
//! may read and do through core's control layer is `courier::remote`'s, named here as before.
//!
//! The cards' functions take the courier's [`Runtime`] and the seams the tag's take (`secrets`, `running`, `watcher`,
//! `addresses`).

use car_machine::json::{Map, Str, Value};

use crate::courier::address::{self, web_view};
use crate::courier::keep;
use crate::courier::main::Runtime;
use crate::courier::remote as resident_code;
use crate::courier::remote::{API, API_ACTIONS, API_LAN, TELEGRAM, TELEGRAM_CONTINUE, TOKEN};
use crate::courier::resident::{BOUND, LAN_KEYS, TAKEN};
use crate::credentials::Secrets;
use crate::jsonx::object;
use crate::state::sql::{self, string};
use crate::vocabulary::{ArmingState, Refusal};

// ------------------------------------------------------------------------------------------ the Dashboard's card
/// What the cards ask beyond the runtime: whether a resident answers its mutex, whether the watcher runs, this PC's
/// own addresses, and a new token's random bytes (`secrets.token_urlsafe(32)`).
pub struct CardSeams<'a> {
    pub running: &'a dyn Fn() -> bool,
    pub watcher: &'a dyn Fn() -> bool,
    pub addresses: Option<&'a dyn Fn() -> Vec<String>>,
    pub token: &'a dyn Fn() -> String,
}

fn refusal(word: Refusal) -> Value {
    object([
        ("done", Value::Bool(false)),
        ("refusal", Value::from(word.as_str())),
    ])
}

fn state_of(runtime: &dyn Runtime, capability: &str) -> Result<ArmingState, ()> {
    runtime.states().map(|states| states.state_of(capability))
}

fn armed(runtime: &dyn Runtime, capability: &str) -> bool {
    state_of(runtime, capability) == Ok(ArmingState::Armed)
}

/// `_standing(runtime, capability)`: None where it is on or watched; the refusal otherwise.
fn standing(runtime: &dyn Runtime, capability: &str) -> Option<Refusal> {
    if runtime.registry().get(capability).is_none() {
        return Some(Refusal::UnknownCapability);
    }
    match state_of(runtime, capability) {
        Err(()) => Some(Refusal::StateUnavailable),
        Ok(ArmingState::Armed | ArmingState::Shadow) => None,
        Ok(_) => Some(Refusal::NotOn),
    }
}

/// `port(runtime)`: the port chosen, or the default.
pub fn port(runtime: &dyn Runtime) -> i64 {
    match runtime.state().options(&string(API)) {
        Ok(options) => match options.get("api_port") {
            Some(Value::Int(value)) => value.as_i64().unwrap_or(resident_code::DEFAULT_PORT),
            _ => resident_code::DEFAULT_PORT,
        },
        Err(_) => resident_code::DEFAULT_PORT,
    }
}

fn journal_times(runtime: &dyn Runtime) -> impl Fn(&str, &str, f64) -> Vec<f64> + '_ {
    move |capability: &str, word: &str, since: f64| {
        runtime
            .state()
            .journal_times(&string(capability), &string(word), &Value::Float(since))
            .map(|times| times.iter().filter_map(crate::state::py::as_f64).collect())
            .unwrap_or_default()
    }
}

/// `_began(runtime)`: when the newest resident was started, in whole seconds; 0 where none is journalled.
fn began(runtime: &dyn Runtime) -> i64 {
    let mut found: Vec<f64> = Vec::new();
    for capability in resident_code::RESIDENT {
        match runtime.state().journal_times(
            &string(capability),
            &string(resident_code::START_WORD),
            &Value::from(0),
        ) {
            Ok(times) => found.extend(times.iter().filter_map(crate::state::py::as_f64)),
            Err(_) => return 0,
        }
    }
    found
        .into_iter()
        .reduce(f64::max)
        .map_or(0, |at| at.trunc() as i64)
}

/// `_down(runtime, alive, watcher)`.
fn down(runtime: &dyn Runtime, alive: bool, seams: &CardSeams<'_>) -> Option<&'static str> {
    if alive {
        return None;
    }
    let times = journal_times(runtime);
    if resident_code::stopped(
        &times,
        runtime.clock(),
        resident_code::setup_time(runtime.paths()),
    ) {
        return Some("stopped");
    }
    Some(if (seams.watcher)() {
        "starting"
    } else {
        "no_watcher"
    })
}

/// `_word(runtime, on, alive, watcher)`: how the server stands, for the card.
fn word(runtime: &dyn Runtime, on: bool, alive: bool, seams: &CardSeams<'_>) -> &'static str {
    if !on {
        return "off";
    }
    if let Some(down) = down(runtime, alive, seams) {
        return down;
    }
    let began = began(runtime);
    let api = string(API);
    let stamps = runtime
        .state()
        .stamped(&api, &string(BOUND))
        .and_then(|bound| Ok((bound, runtime.state().stamped(&api, &string(TAKEN))?)));
    let Ok((bound, taken)) = stamps else {
        return "starting";
    };
    let number = |value: &Value| crate::state::py::as_f64(value);
    let began = began as f64;
    if let Some(bound) = number(&bound)
        && bound >= began
        && number(&taken).is_none_or(|taken| bound >= taken)
    {
        return "running";
    }
    if number(&taken).is_some_and(|taken| taken >= began) {
        "port_taken"
    } else {
        "starting"
    }
}

/// `recorded_addresses(runtime)`: this PC's own network addresses the server answers on, as the resident recorded them.
pub fn recorded_addresses(runtime: &dyn Runtime) -> Vec<String> {
    let mut found = Vec::new();
    for key in LAN_KEYS {
        if let Ok(Value::Int(value)) = &runtime.state().stamped(&string(API), &string(key))
            && let Some(value) = value.as_i64()
            && (0..=i64::from(u32::MAX)).contains(&value)
        {
            found.push(address::ipv4_text(value as u32));
        }
    }
    found
}

/// `api_view(runtime, copy=, host=, copy_token=, ...)`: what the card shows.
pub fn api_view(
    runtime: &dyn Runtime,
    copy: &Value,
    host: &Value,
    copy_token: &Value,
    secrets: &Secrets<'_>,
    seams: &CardSeams<'_>,
) -> Value {
    if runtime.registry().get(API).is_none() {
        return refusal(Refusal::UnknownCapability);
    }
    let on = armed(runtime, API);
    // A token that cannot be read now is shown as none, and the rest of the card stands. What must not follow from that
    // - a new token in the place of the one a person has, unasked - is refused where it is written (save_token).
    let token = secrets.read(API, &string(TOKEN)).ok().flatten();
    let alive = if on { (seams.running)() } else { false };
    let chosen = port(runtime);
    let lan = on && armed(runtime, API_LAN);
    let token_saved = token.as_deref().is_some_and(|token| !token.is_empty());
    let state = word(runtime, on, alive, seams);
    let mut found = Map::new();
    let mut put = |key: &str, value: Value| {
        found.insert(Str::from(key), value);
    };
    put("done", Value::Bool(true));
    put("refusal", Value::Null);
    put("port", Value::from(chosen));
    put("url", Value::from(web_view(chosen, None, None)));
    put("token_saved", Value::Bool(token_saved));
    put("state", Value::from(state));
    put("lan", Value::Bool(lan));
    put("actions", Value::Bool(on && armed(runtime, API_ACTIONS)));
    let own: Vec<String> = if lan {
        match seams.addresses {
            Some(addresses) => addresses(),
            None => recorded_addresses(runtime),
        }
    } else {
        Vec::new()
    };
    if lan {
        put(
            "lan_urls",
            Value::Array(
                own.iter()
                    .map(|address| Value::from(web_view(chosen, None, Some(address))))
                    .collect(),
            ),
        );
    }
    if token_saved && state == "running" && standing(runtime, API).is_none() {
        let token = token.unwrap_or_default();
        let host_text = crate::state::py::text(host);
        if matches!(copy, Value::Bool(true))
            && (matches!(host, Value::Null)
                || host_text.is_some_and(|h| own.iter().any(|a| a == h)))
        {
            put(
                "copy_url",
                Value::from(web_view(chosen, Some(&token), host_text)),
            );
        }
        if matches!(copy_token, Value::Bool(true)) {
            put("copy_token", Value::from(token.as_str()));
        }
    }
    Value::Object(found)
}

/// `api_token_new(runtime, ...)`: a new token kept, the old one gone; the address carrying it answered this once.
pub fn api_token_new(runtime: &dyn Runtime, secrets: &Secrets<'_>, seams: &CardSeams<'_>) -> Value {
    api_token_change(runtime, secrets, seams, true)
}
/// The same, and where the person was asked nothing (`replace` false) only while none is kept. The bridge takes only a
/// `false` for that: a window of v0.6.26's shape says neither, and asks the person itself wherever a token is kept.
pub fn api_token_change(
    runtime: &dyn Runtime,
    secrets: &Secrets<'_>,
    seams: &CardSeams<'_>,
    replace: bool,
) -> Value {
    if let Some(refused) = standing(runtime, API) {
        return refusal(refused);
    }
    let token = (seams.token)();
    if !save_token(secrets, &token, replace) {
        return refusal(Refusal::SecretUnavailable);
    }
    let mut made = Map::new();
    made.insert(Str::from("done"), Value::Bool(true));
    made.insert(Str::from("refusal"), Value::Null);
    let on = armed(runtime, API);
    let alive = on && (seams.running)();
    if word(runtime, on, alive, seams) == "running" {
        made.insert(
            Str::from("copy_url"),
            Value::from(web_view(port(runtime), Some(&token), None)),
        );
    }
    Value::Object(made)
}

/// `pair_state(runtime, ...)`: the shared Telegram pairing, as the remote card shows it.
pub fn pair_state(runtime: &dyn Runtime, secrets: &Secrets<'_>, seams: &CardSeams<'_>) -> Value {
    if runtime.registry().get(TELEGRAM).is_none()
        || runtime.registry().get(keep::CAPABILITY).is_none()
    {
        return refusal(Refusal::UnknownCapability);
    }
    let row = match keep::pairing(runtime.state()) {
        Ok(row) => row.unwrap_or_default(),
        Err(_) => return refusal(Refusal::StateUnavailable),
    };
    let now = runtime.clock();
    let on = armed(runtime, TELEGRAM);
    let alive = if on { (seams.running)() } else { false };
    let paired = keep::saved(secrets, "telegram");
    let token_saved = matches!(keep::read(secrets, "telegram_token"), Ok(Some(_)));
    let pairing = car_machine::pyval::truthy(sql::get(&row, "code_digest"))
        && crate::state::py::as_f64(sql::get(&row, "code_expires_at")).unwrap_or(0.0) > now;
    let state = if !on {
        "off"
    } else {
        match down(runtime, alive, seams) {
            Some(down) => down,
            None if !token_saved => "no_token",
            None if pairing => "pairing",
            None if !paired => "no_chat",
            None => "running",
        }
    };
    let mut found = Map::new();
    for (key, value) in [
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("paired", Value::Bool(paired)),
        ("token_saved", Value::Bool(token_saved)),
        ("pairing", Value::Bool(pairing)),
        ("state", Value::from(state)),
        ("continue", Value::Bool(armed(runtime, TELEGRAM_CONTINUE))),
    ] {
        found.insert(Str::from(key), value);
    }
    if paired {
        let chat = keep::chat_name(secrets).ok().flatten();
        found.insert(Str::from("chat"), chat.map_or(Value::Null, Value::from));
    }
    Value::Object(found)
}

/// `pair_start(runtime, ...)`: the notices card's pairing begun from the remote card.
pub fn pair_start(
    runtime: &dyn Runtime,
    secrets: &Secrets<'_>,
    code: &dyn Fn() -> String,
    start: &dyn Fn(&[&str]) -> bool,
) -> Value {
    for capability in [TELEGRAM, keep::CAPABILITY] {
        if let Some(refused) = standing(runtime, capability) {
            return refusal(refused);
        }
    }
    crate::control::courier::begin_pair(runtime, secrets, code, start)
}

fn save_token(secrets: &Secrets<'_>, token: &str, replace: bool) -> bool {
    let Ok(target) = secrets.target(API, &string(TOKEN)) else {
        return false;
    };
    let Ok(mut lock) = car_platform::sync::Mutex::new(&target, 5.) else {
        return false;
    };
    if lock.enter().is_err() {
        return false;
    }
    match secrets.read(API, &string(TOKEN)) {
        Ok(None) => {}
        Ok(Some(_)) if replace => {}
        _ => return false,
    }
    secrets
        .write(API, &string(TOKEN), &Value::from(token))
        .is_ok()
}

#[test]
fn two_first_tokens_cannot_replace_each_other() {
    let registry = car_adv_policy::registry::shipped(false).unwrap();
    let secrets = Secrets::new(
        &registry,
        std::sync::Arc::new(car_platform::credman::Memory::default()),
    );
    assert!(save_token(&secrets, "first", false));
    assert!(!save_token(&secrets, "second", false));
    assert_eq!(
        secrets.read(API, &string(TOKEN)).unwrap().as_deref(),
        Some("first")
    );
    assert!(save_token(&secrets, "second", true));
}
