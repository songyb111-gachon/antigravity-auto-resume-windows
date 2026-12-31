//! advserve's calls of seat proxy5b2 (proxy completion part 5, the REST, continued): call `p5b3`, `method` the
//! function's dotted name, `session` the forwarder that asks back (advproxy `proxy5b3_resident.py`).
//!
//! **The Resident scoped-object seam.** engine/remote.py's `Resident` a test makes itself (`Resident(paths, API,
//! running=, launch=)`, `bind(scoped)`, `tick(view)`) is car-adv's `engine::remote::Resident`, one per forwarder: its
//! `Scoped` is the test's object, each read asked back by name (car-adv `state::standin`, as proxy4a binds its codes -
//! `now`, `journal_times`, `count`); whether a resident answers its mutex and how one is started are asked of the
//! forwarder (`running`, `launch`: what the test handed or set, else car-adv's own - its mutex probe of the test's home,
//! and `launch::start`, which under the proxy asks the test's patch of `courier.launch.start` and else starts nothing).
//! The errand a tick answers is kept here and run when the test runs it.
//!
//! The runtime's own local_api and telegram_remote codes ([`resident`], worlds.rs `make`) ask the same two of the
//! test's `code._running` / `code._launch` (advproxy seams `p5b3_running`, `p5b3_launch`).
//!
//! `remote.setup_time`, `remote.starts`, `remote.stopped`: the module's pure rules, `journal_times` asked back.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use car_adv::capabilities::{Code, Said};
use car_adv::engine::remote::{Launch, Resident, Running};
use car_config::Paths;
use car_machine::json::Value;
use car_policy::plug::Errand;

use crate::proxied::{ProxyView, int};
use crate::wire::{self, field, text, word};
use crate::{Fault, float, integer, list, object};

/// An errand a forwarder's tick answered, with the session of that forwarder.
type HeldErrand = (i64, Box<dyn Errand>);
/// A question to the test's side by name: its answer, or the class it raised.
type Asked = Arc<dyn Fn(&str) -> Result<Value, String> + Send + Sync>;

thread_local! {
    static RESIDENTS: RefCell<HashMap<i64, Resident>> = RefCell::new(HashMap::new());
    /// The errands a forwarder's tick answered: (its session, the errand), by number.
    static ERRANDS: RefCell<HashMap<i64, HeldErrand>> = RefCell::new(HashMap::new());
    static NEXT: Cell<i64> = const { Cell::new(0) };
}

/// The forwarder of `session` is gone (the pipe's `close`).
pub fn forget(session: i64) {
    let gone = RESIDENTS.with(|codes| codes.borrow_mut().remove(&session));
    drop(gone);
    let errands: Vec<HeldErrand> = ERRANDS.with(|errands| {
        let mut errands = errands.borrow_mut();
        let numbers: Vec<i64> = errands
            .iter()
            .filter(|(_, (owner, _))| *owner == session)
            .map(|(number, _)| *number)
            .collect();
        numbers
            .into_iter()
            .filter_map(|number| errands.remove(&number))
            .collect()
    });
    drop(errands);
}

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

/// One question to the forwarder of `session`.
fn ask(session: i64, name: &str, args: Vec<Value>) -> Result<Value, String> {
    wire::ask(
        "p5b3",
        vec![
            ("session", int(session)),
            ("name", text(name)),
            ("args", Value::Array(args)),
        ],
    )
    .map_err(|raised| raised.class)
}

/// What a seam answered: `{"value": v}` (its truth, as the reference's `if` reads it) or `{"default": true}` (the
/// test handed and set none: car-adv's own); a raise is `Err`.
enum Seam {
    Said(bool),
    Default,
}

fn seam(found: Result<Value, String>) -> Result<Seam, String> {
    let found = found?;
    if matches!(field(&found, "default"), Value::Bool(true)) {
        return Ok(Seam::Default);
    }
    Ok(Seam::Said(car_machine::pyval::truthy(field(
        &found, "value",
    ))))
}

/// `running` and `launch` over `asked` (a forwarder's question, or the runtime's world): what the test said, else
/// car-adv's own. A `running` that raised reads as running (the reference's tick defers on any raise); a `launch` that
/// raised started nothing.
fn hands(asked: Asked) -> (Running, Launch) {
    let running_asked = asked.clone();
    let running: Running = Arc::new(move |paths: &Paths| match seam(running_asked("running")) {
        Ok(Seam::Said(found)) => found,
        Ok(Seam::Default) => car_adv_courier::courier::resident::running(paths),
        Err(_) => true,
    });
    let launch: Launch = Arc::new(move |paths: &Paths| match seam(asked("launch")) {
        Ok(Seam::Said(found)) => found,
        Ok(Seam::Default) => car_adv_courier::courier::launch::start(paths, &["--serve"]),
        Err(_) => false,
    });
    (running, launch)
}

/// The runtime's local_api / telegram_remote code (worlds.rs `make`): its two hands asked of the test's
/// `code._running` / `code._launch` (advproxy seams `p5b3_running`, `p5b3_launch`).
pub fn resident(paths: &Paths, session: i64, capability: &str) -> Option<Box<dyn Code>> {
    let named = capability.to_owned();
    let asked = Arc::new(move |which: &str| {
        wire::ask(
            "world",
            vec![
                ("session", int(session)),
                ("capability", text(&named)),
                ("seam", text(&format!("p5b3_{which}"))),
                ("args", Value::Array(Vec::new())),
            ],
        )
        .map_err(|raised| raised.class)
    });
    let (running, launch) = hands(asked);
    Some(Box::new(Resident::new(
        paths.clone(),
        capability,
        running,
        launch,
    )))
}

/// The runtime's push_notices code (worlds.rs `make`): whether recovery is paused and the courier's start asked of the
/// test's `code._paused` / `code._launch` (advproxy seams `p5b3_paused`, `p5b3_push_launch`), else car-adv's own -
/// the compatibility report's read of the test's home, and `launch::start_due`, which under the proxy asks the test's
/// patch of courier.launch.start_due and else starts nothing.
pub fn push(paths: &Paths, session: i64, capability: &str) -> Option<Box<dyn Code>> {
    use car_adv::engine::push;
    let named = capability.to_owned();
    let asked = Arc::new(move |seam: &str, args: Vec<Value>| {
        wire::ask(
            "world",
            vec![
                ("session", int(session)),
                ("capability", text(&named)),
                ("seam", text(seam)),
                ("args", Value::Array(args)),
            ],
        )
        .map_err(|raised| raised.class)
    });
    let paused_asked = asked.clone();
    let paused: push::Paused = Arc::new(move |paths: &Paths| {
        match paused_asked("p5b3_paused", Vec::new()) {
            Ok(found) if matches!(field(&found, "default"), Value::Bool(true)) => {
                car_adv_control::report::reading::paused(paths)
            }
            // `paused(paths) is not False`: only False is "not paused"
            Ok(found) => match field(&found, "value") {
                Value::Bool(flag) => Some(*flag),
                _ => None,
            },
            Err(_) => None,
        }
    });
    let launch: push::Launch = Arc::new(move |paths: &Paths, now: f64| {
        match seam(asked("p5b3_push_launch", vec![Value::Float(now)])) {
            Ok(Seam::Said(found)) => found,
            Ok(Seam::Default) => car_adv_courier::courier::launch::start_due(paths, Some(now), &[]),
            Err(_) => false,
        }
    });
    Some(Box::new(push::PushNotices::new(
        paths.clone(),
        paused,
        launch,
    )))
}

/// engine/push.py's pure rules: `event_of(facts)`, `picked(bits, event)`, `bit(event)` (an event the forwarder made a
/// CourierEvent of, as the reference's `CourierEvent(event)` does).
fn push_call(method: &str, line: &Value) -> Result<Value, Fault> {
    use car_adv::engine::push;
    use car_adv_machine::vocabulary::CourierEvent;
    let args = list(field(line, "args"));
    let event = || {
        word(&arg(&args, 1))
            .and_then(CourierEvent::parse)
            .ok_or_else(|| Fault::class("ValueError"))
    };
    match method {
        "push.event_of" => {
            Ok(push::event_of(&arg(&args, 0)).map_or(Value::Null, |found| text(found.as_str())))
        }
        "push.picked" => Ok(Value::Bool(push::picked(&arg(&args, 0), event()?))),
        "push.bit" => {
            let found = word(&arg(&args, 0))
                .and_then(CourierEvent::parse)
                .ok_or_else(|| Fault::class("ValueError"))?;
            Ok(int(push::bit(found)))
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

fn said(session: i64, found: Said) -> Value {
    match found {
        Said::Defer => object([("defer", Value::Bool(true))]),
        Said::Errand(errand) => {
            let number = NEXT.with(|next| {
                next.set(next.get() + 1);
                next.get()
            });
            ERRANDS.with(|errands| errands.borrow_mut().insert(number, (session, errand)));
            object([("errand", int(number))])
        }
        _ => object([("value", Value::Null)]),
    }
}

/// `act(code)` with the forwarder's code taken out while it runs (its scope asks the test back), then put back.
fn with_code(
    session: i64,
    act: impl FnOnce(&mut Resident) -> Result<Value, Fault>,
) -> Result<Value, Fault> {
    let mut code = RESIDENTS
        .with(|codes| codes.borrow_mut().remove(&session))
        .ok_or_else(|| Fault::new("RuntimeError", "no such code"))?;
    let found = act(&mut code);
    RESIDENTS.with(|codes| codes.borrow_mut().insert(session, code));
    found
}

fn resident_call(method: &str, line: &Value) -> Result<Value, Fault> {
    let session = integer(field(line, "session"));
    let capability = word(field(line, "capability"))
        .unwrap_or_default()
        .to_owned();
    match method {
        "resident.new" => {
            let home =
                word(field(line, "home")).map_or_else(crate::ops_proxy4a::nowhere, str::to_owned);
            let paths = crate::ops_proxy4a::paths_for(&home)?;
            let asked = Arc::new(move |which: &str| ask(session, which, Vec::new()));
            let (running, launch) = hands(asked);
            let code = Resident::new(paths, &capability, running, launch);
            RESIDENTS.with(|codes| codes.borrow_mut().insert(session, code));
            Ok(Value::Null)
        }
        "resident.bind" => {
            let binding = crate::ops_proxy4a::standin_binding(session, &capability)?;
            with_code(session, |code| match code.bind(binding) {
                Some(Ok(())) | None => Ok(Value::Null),
                Some(Err(error)) => Err(Fault::class(&error.class)),
            })
        }
        "resident.tick" | "resident.resident" => {
            let view = ProxyView {
                session,
                id: Value::Null,
            };
            with_code(session, |code| {
                let found = if method == "resident.tick" {
                    code.tick(&view)
                } else {
                    code.resident(&view)
                };
                found
                    .map(|found| said(session, found))
                    .map_err(|error| Fault::class(&error.class))
            })
        }
        "errand.run" => {
            let number = integer(field(line, "errand"));
            let (owner, errand) = ERRANDS
                .with(|errands| errands.borrow_mut().remove(&number))
                .ok_or_else(|| Fault::new("RuntimeError", "no such errand"))?;
            let view = ProxyView {
                session: owner,
                id: Value::Null,
            };
            // the resident's errand takes no guard (the reference's `run(guard)` never enters it)
            let mut guards = |body: &mut dyn FnMut(bool) -> Value| Ok(body(true));
            let found = errand.run(&view, &mut guards);
            ERRANDS.with(|errands| errands.borrow_mut().insert(number, (owner, errand)));
            found.map_err(|_| Fault::class("Exception"))
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

/// `journal_times(capability, word, since)` asked of the forwarder; the class of a raise (or of an item no number)
/// kept in `failed`, as the reference's `starts` would raise it.
fn asked_times(
    session: i64,
    failed: &RefCell<Option<String>>,
) -> impl Fn(&str, &str, f64) -> Vec<f64> + '_ {
    move |capability: &str, word: &str, since: f64| {
        if failed.borrow().is_some() {
            return Vec::new();
        }
        let found = ask(
            session,
            "journal_times",
            vec![text(capability), text(word), Value::Float(since)],
        );
        let items = match found {
            Ok(value @ Value::Array(_)) => value.into_array().unwrap(),
            Ok(_) => {
                *failed.borrow_mut() = Some("TypeError".to_owned());
                return Vec::new();
            }
            Err(class) => {
                *failed.borrow_mut() = Some(class);
                return Vec::new();
            }
        };
        let mut times = Vec::new();
        for item in items {
            match item {
                Value::Int(_) | Value::Float(_) | Value::Bool(_) => times.push(float(&item)),
                _ => {
                    *failed.borrow_mut() = Some("TypeError".to_owned());
                    return Vec::new();
                }
            }
        }
        times
    }
}

fn since_of(value: &Value) -> Option<i64> {
    match value {
        Value::Null => None,
        other => Some(integer(other)),
    }
}

fn rules_call(method: &str, line: &Value) -> Result<Value, Fault> {
    let args = list(field(line, "args"));
    match method {
        "remote.setup_time" => {
            let Some(home) = word(&arg(&args, 0)).map(str::to_owned) else {
                return Ok(Value::Null);
            };
            let paths = crate::ops_proxy4a::paths_for(&home)?;
            Ok(car_adv_courier::courier::remote::setup_time(&paths).map_or(Value::Null, int))
        }
        "remote.starts" | "remote.stopped" => {
            let session = integer(field(line, "session"));
            let failed = RefCell::new(None);
            let now = float(&arg(&args, 0));
            let since = since_of(&arg(&args, 1));
            let times = asked_times(session, &failed);
            let found = if method == "remote.starts" {
                Value::Array(
                    car_adv_courier::courier::remote::starts(&times, now, since)
                        .into_iter()
                        .map(Value::Float)
                        .collect(),
                )
            } else {
                Value::Bool(car_adv_courier::courier::remote::stopped(
                    &times, now, since,
                ))
            };
            drop(times);
            match failed.into_inner() {
                Some(class) => Err(Fault::class(&class)),
                None => Ok(found),
            }
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ control.remote's cards

/// One question to the test's side of a card call (advproxy `proxy5b3_resident._CardAsker`, as proxy5b's asker is
/// asked: kind `p5b`, by name).
fn card_ask(asker: &Value, name: &str) -> Result<Value, String> {
    wire::ask(
        "p5b",
        vec![("session", asker.clone()), ("name", text(name))],
    )
    .map_err(|raised| raised.class)
}

fn texts(found: &Value) -> Vec<String> {
    list(found)
        .iter()
        .filter_map(|each| word(each).map(str::to_owned))
        .collect()
}

/// control/remote.py's four cards over car-adv's runtime, the asked Secrets backend (ops_proxy5b `Asked`) and seams
/// asked of the test: `running` (its `running=`, else its patch of `_running`, else car-adv's mutex probe of the
/// test's home), `watcher` (its `watcher=`, else the reference's `_watcher` - core's control layer), `addresses` (its
/// `addresses=`, else the resident's record), the new token's bytes (`random.token_urlsafe(32)` as it patched it), the
/// pairing code and the courier's start.
fn card_call(method: &str, line: &Value) -> Result<Value, Fault> {
    use car_adv_control::control::remote as card;
    let args = list(field(line, "args"));
    let asker = field(line, "asker").clone();
    let shared = crate::ops_proxy5b::runtime_of(line)?;
    let backend = crate::ops_proxy5b::Asked::new(&asker);
    let watcher =
        || card_ask(&asker, "watcher").is_ok_and(|found| matches!(found, Value::Bool(true)));
    let token = || match &card_ask(&asker, "token") {
        Ok(Value::Str(found)) => found.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    };
    let code = || match &card_ask(&asker, "code") {
        Ok(Value::Str(found)) => found.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    };
    let start = |extra: &[&str]| {
        let extra = Value::Array(extra.iter().map(|each| text(each)).collect());
        wire::ask(
            "p5b",
            vec![
                ("session", asker.clone()),
                ("name", text("start")),
                ("extra", extra),
            ],
        )
        .is_ok_and(|found| car_machine::pyval::truthy(&found))
    };
    let given_addresses = matches!(field(line, "addresses"), Value::Bool(true));
    let addresses = || match card_ask(&asker, "addresses") {
        Ok(found) => texts(&found),
        Err(_) => Vec::new(),
    };
    Ok(shared.enter(|runtime| {
        let paths = runtime.paths.clone();
        let running = || match seam(card_ask(&asker, "running")) {
            Ok(Seam::Said(found)) => found,
            Ok(Seam::Default) => car_adv_courier::courier::resident::running(&paths),
            Err(_) => false,
        };
        let seams = card::CardSeams {
            running: &running,
            watcher: &watcher,
            addresses: if given_addresses {
                Some(&addresses)
            } else {
                None
            },
            token: &token,
        };
        let secrets =
            car_adv_platform::credentials::Secrets::new(&runtime.registry, backend.clone());
        match method {
            "card.api_view" => card::api_view(
                runtime,
                &arg(&args, 0),
                &arg(&args, 1),
                &arg(&args, 2),
                &secrets,
                &seams,
            ),
            "card.api_token_new" => card::api_token_new(runtime, &secrets, &seams),
            "card.pair_state" => card::pair_state(runtime, &secrets, &seams),
            _ => card::pair_start(runtime, &secrets, &code, &start),
        }
    }))
}

// ------------------------------------------------------------------ control.remote's layer rules

/// Core's control layer as the rules use it, asked of the test's side (advproxy `proxy5b3_remote._LayerAsker`): the
/// module's `pending_rows(layer)` and `status_document(layer, now)` as the test patched them, the layer's own methods.
pub(crate) struct AskedLayer {
    pub(crate) asker: Value,
}

fn failed(class: String) -> car_adv_courier::courier::remote::Failed {
    use car_adv_courier::courier::remote::Failed;
    if class == "Stale" {
        Failed::Stale
    } else {
        Failed::Raised(class)
    }
}

impl AskedLayer {
    fn ask(
        &self,
        name: &str,
        args: Vec<Value>,
    ) -> Result<Value, car_adv_courier::courier::remote::Failed> {
        wire::ask(
            "p5b",
            vec![
                ("session", self.asker.clone()),
                ("name", text(name)),
                ("args", Value::Array(args)),
            ],
        )
        .map_err(|raised| failed(raised.class))
    }
}

impl car_adv_courier::courier::remote::Layer for AskedLayer {
    fn pending_rows(&self) -> Result<Vec<Value>, car_adv_courier::courier::remote::Failed> {
        self.ask("layer.pending_rows", Vec::new())?
            .into_array()
            .map_err(|_| failed("TypeError".to_owned()))
    }

    fn status_document(&self, now: f64) -> Result<Value, car_adv_courier::courier::remote::Failed> {
        self.ask("layer.status_document", vec![Value::Float(now)])
    }

    fn set_enabled(
        &self,
        enabled: bool,
    ) -> Result<Value, car_adv_courier::courier::remote::Failed> {
        self.ask("layer.set_enabled", vec![Value::Bool(enabled)])
    }

    fn cancel_interruption(
        &self,
        id: &Value,
        actor: &str,
    ) -> Result<Value, car_adv_courier::courier::remote::Failed> {
        self.ask("layer.cancel_interruption", vec![id.clone(), text(actor)])
    }

    fn release_hold(
        &self,
        id: &Value,
        thread: &Value,
        actor: &str,
    ) -> Result<Value, car_adv_courier::courier::remote::Failed> {
        self.ask(
            "layer.release_hold",
            vec![id.clone(), thread.clone(), text(actor)],
        )
    }

    fn watcher_running(&self) -> Option<bool> {
        match self.ask("layer.watcher_running", Vec::new()) {
            Ok(Value::Bool(found)) => Some(found),
            _ => None,
        }
    }
}

fn layer_call(method: &str, line: &Value) -> Result<Value, Fault> {
    use car_adv_courier::courier::remote as rules;
    let args = list(field(line, "args"));
    let layer = AskedLayer {
        asker: field(line, "session").clone(),
    };
    let fault = |found: rules::Failed| match found {
        rules::Failed::Stale => Fault::class("Stale"),
        rules::Failed::Raised(class) => Fault::class(&class),
    };
    match method {
        "layer.pending" => rules::pending(&layer).map_err(fault),
        "layer.snapshot" => Ok(Value::from(rules::snapshot(&list(&arg(&args, 0))))),
        "layer.listing" => rules::listing(&list(&arg(&args, 0)))
            .map(Value::Array)
            .map_err(fault),
        "layer.metrics" => rules::metrics(&arg(&args, 0))
            .map(Value::from)
            .map_err(fault),
        "layer.resolve" => rules::resolve(&layer, &arg(&args, 0), &arg(&args, 1)).map_err(fault),
        "layer.pause" => rules::pause(&layer).map_err(fault),
        "layer.cancel" => rules::cancel(&layer, &arg(&args, 0), &arg(&args, 1)).map_err(fault),
        "layer.release" => rules::release(&layer, &arg(&args, 0), &arg(&args, 1)).map_err(fault),
        "layer.lift_pause" => rules::lift_pause(&layer).map_err(fault),
        other => Err(Fault::new("AttributeError", other)),
    }
}

/// `{"call": "p5b3", "method", ...}`.
pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    match method.as_str() {
        each if each.starts_with("resident.") || each == "errand.run" => resident_call(each, line),
        each if each.starts_with("remote.") => rules_call(each, line),
        each if each.starts_with("layer.") => layer_call(each, line),
        each if each.starts_with("push.") => push_call(each, line),
        "card.api_view" | "card.api_token_new" | "card.pair_state" | "card.pair_start" => {
            card_call(&method, line)
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}
