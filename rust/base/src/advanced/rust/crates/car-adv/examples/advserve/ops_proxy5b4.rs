//! advserve's calls of seat proxy5b4 (proxy completion part 5, the REST, fourth sitting): call `p5b4`, `method` the
//! function's dotted name, `asker` the forwarder that asks back (advproxy `proxy5b4_*.py`).
//!
//! **The Telegram poller** (`poller.*`): courier/telegram.py's `Poller` a test makes itself is car-adv's
//! `courier::telegram::Poller`, one per forwarder, its state (the list last answered, the bot's name, a read alone)
//! kept here between reads. What it reads is asked of the forwarder on the test's own thread: the test's Secrets
//! (ops_proxy5b `Asked`), its opener (ops_proxy4b4 `asked_opener`, never the network), core's layer and the module's
//! `pending_rows` / `status_document` as patched (ops_proxy5b3 `AskedLayer`), its clock and the process's language.
//! `run` is car-adv's loop (`telegram::run_with`) over the poller and stop the test has (its patch of `Poller` too).
//!
//! **The loopback API's server** (`api.*`): `api.start(runtime, port, lan, service=)` is car-adv's `start_on` on
//! 127.0.0.1 alone (a start asked for every network is refused: nothing of this PC beyond its loopback is bound), its
//! `Service` the test's - layer, Secrets, clock, page and the module's names a test patched (`DEADLINE`, `client_of`,
//! `host_allowed`, `hmac.compare_digest`: car-adv `api::Replaced`) asked of the Service forwarder. Those asks are made
//! on car-adv's request threads (`local-api-request`, wire.rs `beside`): each waits until this process's main thread
//! asks it - as a request of the test begins and ends, and in `beside.serve`, the request the forwarder's pump on
//! the test's side makes while a server or a test's poller runs.
//!
//! **A test's poller in the resident's roles** ([`asked_poller`]): car-adv's `Roles` starts its poll's thread
//! (`telegram`) as ever; that thread asks the test's side to start the test's poller on a thread of its own, tells it
//! to stop when car-adv's stop is set, and ends when it has ended.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use car_adv_courier::courier::api;
use car_adv_courier::courier::http::{Answer, Fault as Faulted, Opener, Request};
use car_adv_courier::courier::main::SharedRuntime;
use car_adv_courier::courier::resident;
use car_adv_courier::courier::resident::Served as _;
use car_adv_courier::courier::telegram;
use car_adv_courier::courier::telegram::{Poller, Stop, Words};
use car_adv_platform::credentials::{SecretError, Secrets, TARGET_PREFIX};
use car_machine::json::{Map, Value};
use car_platform::credman::{self, Backend, CredError};

use crate::ops_proxy4b2::flag;
use crate::wire::{self, field, text, word};
use crate::{Fault, float, integer, list, object};

thread_local! {
    /// The Telegram pollers the test made, by their forwarder's session.
    static POLLERS: RefCell<HashMap<i64, Poller>> = RefCell::new(HashMap::new());
    /// The loopback servers the test started, by their Running forwarder's session.
    static SERVERS: RefCell<HashMap<i64, api::Running>> = RefCell::new(HashMap::new());
    /// The Gates a test made itself, by their forwarder's session.
    static GATES: RefCell<HashMap<i64, api::Gate>> = RefCell::new(HashMap::new());
    /// The test's stop of the read in progress (`once(stop)`), seen after each answer of its opener.
    static CALL_STOP: RefCell<Option<(Value, Stop)>> = const { RefCell::new(None) };
}

/// car-adv's waits on this thread for a thread of its own answer that thread's asks meanwhile (`Roles`' join of its
/// poll's thread).
pub fn install() {
    resident::set_waiter(serving_wait);
}

fn serving_wait(duration: Duration) {
    wire::serve_workers();
    std::thread::sleep(duration.min(Duration::from_millis(2)));
}

/// The forwarder of `session` is gone (the pipe's `close`).
pub fn forget(session: i64) {
    let poller = POLLERS.with(|all| all.borrow_mut().remove(&session));
    drop(poller);
    let server = SERVERS.with(|all| all.borrow_mut().remove(&session));
    if let Some(mut server) = server {
        server.close();
    }
    let gate = GATES.with(|all| all.borrow_mut().remove(&session));
    drop(gate);
}

/// One question to the forwarder `asker`.
fn ask(asker: &Value, name: &str, fields: Vec<(&str, Value)>) -> Result<Value, String> {
    let mut all = vec![("session", asker.clone()), ("name", text(name))];
    all.extend(fields);
    wire::ask("p5b4", all).map_err(|raised| raised.class)
}

fn bytes(data: &[u8]) -> Value {
    Value::Array(
        data.iter()
            .map(|each| Value::from(i64::from(*each)))
            .collect(),
    )
}

fn asked_clock(asker: &Value) -> Arc<dyn Fn() -> f64 + Send + Sync> {
    let asker = asker.clone();
    Arc::new(move || ask(&asker, "clock", Vec::new()).map_or(f64::NAN, |found| float(&found)))
}

// ------------------------------------------------------------------ beside.serve: the test side's pump

/// `beside.serve(wait)`: every ask a thread of car-adv's queued is asked now, for up to `wait` seconds.
fn serve_beside(line: &Value) -> Value {
    let wait = float(field(line, "wait")).clamp(0.0, 1.0);
    let until = Instant::now() + Duration::from_secs_f64(wait);
    loop {
        wire::serve_workers();
        if Instant::now() >= until {
            return Value::Null;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

// ------------------------------------------------------------------ the Telegram poller

/// The test's opener, asked; after each answer the test's stop is looked at (`once` reads it once the read is over).
struct Seen {
    inner: Arc<dyn Opener>,
}

impl Opener for Seen {
    fn open(&self, request: &Request, most: usize) -> Result<Answer, Faulted> {
        let found = self.inner.open(request, most);
        CALL_STOP.with(|held| {
            if let Some((asker, stop)) = held.borrow().as_ref()
                && matches!(ask(asker, "stop", Vec::new()), Ok(Value::Bool(true)))
            {
                stop.set();
            }
        });
        found
    }
}

fn catalogs(line: &Value) -> car_adv_policy::statement::Catalogs {
    let directory = word(field(line, "catalogs"))
        .unwrap_or("locales")
        .to_owned();
    let current = word(field(line, "language")).unwrap_or("en").to_owned();
    car_adv_policy::statement::Catalogs::new(&directory, Box::new(move || current.clone()))
}

fn poller_new(line: &Value) -> Result<Value, Fault> {
    let asker = field(line, "asker").clone();
    let runtime = crate::ops_proxy4b3::courier_runtime(line)?;
    let current_asker = asker.clone();
    let poller = Poller {
        runtime,
        backend: crate::ops_proxy5b::Asked::new(&asker),
        opener: Arc::new(Seen {
            inner: crate::ops_proxy4b4::asked_opener(&asker),
        }),
        layer: Arc::new(crate::ops_proxy5b3::AskedLayer {
            asker: asker.clone(),
        }),
        clock: asked_clock(&asker),
        words: Words {
            catalogs: Arc::new(catalogs(line)),
            locale: word(field(line, "locale")).map(str::to_owned),
            current: Arc::new(move || match &ask(&current_asker, "current", Vec::new()) {
                Ok(Value::Str(found)) => found.as_str().unwrap_or("en").to_owned(),
                _ => "en".to_owned(),
            }),
            local: Arc::new(car_platform::localclock::Crt),
        },
        listed: None,
        offered: None,
        ignored_at: None,
        name: None,
        alone: false,
        cut: 0,
    };
    POLLERS.with(|all| all.borrow_mut().insert(integer(&asker), poller));
    Ok(Value::Null)
}

/// `poller.once(stop)`: car-adv's read, the poller taken out while it runs (it asks the test back) and put back.
fn poller_once(line: &Value) -> Result<Value, Fault> {
    let asker = field(line, "asker").clone();
    let number = integer(&asker);
    let mut poller = POLLERS
        .with(|all| all.borrow_mut().remove(&number))
        .ok_or_else(|| Fault::new("RuntimeError", "no such poller"))?;
    let stop = flag(line, "stop").then(Stop::new);
    CALL_STOP.with(|held| *held.borrow_mut() = stop.clone().map(|stop| (asker.clone(), stop)));
    let found = poller.once(stop.as_ref());
    CALL_STOP.with(|held| *held.borrow_mut() = None);
    POLLERS.with(|all| all.borrow_mut().insert(number, poller));
    found.map(Value::Float).map_err(Fault::from)
}

/// `run(runtime, stop, **seams)`: car-adv's loop over the poller the test's side made (`Poller(runtime, **seams)` as
/// the module holds it then) and the test's stop, each asked.
fn telegram_run(line: &Value) -> Result<Value, Fault> {
    let asker = field(line, "asker").clone();
    let mut once = || match ask(&asker, "run.once", Vec::new()) {
        Ok(found) => match found {
            Value::Int(_) | Value::Float(_) => Ok(float(&found)),
            _ => Err(()),
        },
        Err(_) => Err(()),
    };
    let stopped = || matches!(ask(&asker, "stop", Vec::new()), Ok(Value::Bool(true)));
    let wait = |seconds: f64| {
        let _ = ask(&asker, "run.wait", vec![("seconds", Value::Float(seconds))]);
    };
    telegram::run_with(&mut once, &stopped, &wait);
    Ok(Value::Null)
}

fn rules_call(method: &str, line: &Value) -> Result<Value, Fault> {
    let args = list(field(line, "args"));
    let first = args.first().cloned().unwrap_or(Value::Null);
    match method {
        "telegram.parse" => {
            let (command, alias) = telegram::parse(&first);
            Ok(Value::Array(vec![
                command.map_or(Value::Null, text),
                alias.map_or(Value::Null, Value::from),
            ]))
        }
        "telegram.readable" | "telegram.updates" => {
            let reply = bytes_of(&first);
            let found = match reply {
                Some(reply) => match telegram::readable(&reply) {
                    Ok(found) => found,
                    Err(()) => return Err(Fault::class("RecursionError")),
                },
                None => None,
            };
            let rows =
                found.map(|rows| Value::Array(rows.into_iter().map(Value::Object).collect()));
            Ok(match (method, rows) {
                ("telegram.updates", None) => Value::Array(Vec::new()),
                (_, rows) => rows.unwrap_or(Value::Null),
            })
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

/// A reply as bytes (`{"bytes": [...]}`), or None for one that is no bytes (the reference's `reply.decode` raises
/// AttributeError, which `readable` reads as no reply).
fn bytes_of(value: &Value) -> Option<Vec<u8>> {
    let Value::Array(items) = field(value, "bytes") else {
        return None;
    };
    items
        .iter()
        .map(|each| match each {
            Value::Int(number) => number.as_i64().and_then(|number| u8::try_from(number).ok()),
            _ => None,
        })
        .collect()
}

// ------------------------------------------------------------------ a test's poller in the resident's roles

/// The resident's poller for a test's own (`Roles(runtime, poller=...)`): on car-adv's poll thread, the test's side
/// starts the test's poller on a thread of its own (`poller.start`), is told when car-adv's stop is set
/// (`poller.stop`), and is asked whether it still runs (`poller.alive`); car-adv's thread ends when it has ended.
pub(crate) fn asked_poller(asker: Value) -> resident::Poller {
    Arc::new(move |_runtime: SharedRuntime, stop: Stop| {
        let Ok(number) = ask(&asker, "poller.start", Vec::new()) else {
            return;
        };
        let mut told = false;
        loop {
            if !told && stop.is_set() {
                let _ = ask(&asker, "poller.stop", vec![("number", number.clone())]);
                told = true;
            }
            match ask(&asker, "poller.alive", vec![("number", number.clone())]) {
                Ok(Value::Bool(true)) => {}
                _ => return,
            }
            if told {
                std::thread::sleep(Duration::from_millis(10));
            } else {
                stop.wait(0.02);
            }
        }
    })
}

// ------------------------------------------------------------------ the loopback API's server

/// The module's names as the test has them, asked of the Service forwarder from the request's thread.
struct AskedReplaced {
    asker: Value,
}

fn said(found: Result<Value, String>) -> Option<Value> {
    match found {
        Ok(found) if matches!(field(&found, "default"), Value::Bool(true)) => None,
        Ok(found) => Some(field(&found, "value").clone()),
        Err(_) => Some(Value::Null),
    }
}

impl api::Replaced for AskedReplaced {
    fn deadline(&self) -> Option<f64> {
        match said(ask(&self.asker, "deadline", Vec::new()))? {
            found @ (Value::Int(_) | Value::Float(_)) => Some(float(&found)),
            _ => None,
        }
    }

    fn client_of(&self, address: &str) -> Option<String> {
        let found = said(ask(
            &self.asker,
            "client_of",
            vec![("address", text(address))],
        ))?;
        Some(car_machine::pytext::py_str(&found))
    }

    fn host_allowed(&self, header: &str, port: i64, lan: bool) -> Option<Result<bool, ()>> {
        let found = ask(
            &self.asker,
            "host_allowed",
            vec![
                ("header", text(header)),
                ("port", Value::from(port)),
                ("lan", Value::Bool(lan)),
            ],
        );
        match found {
            Err(_) => Some(Err(())),
            Ok(found) if matches!(field(&found, "default"), Value::Bool(true)) => None,
            Ok(found) => Some(Ok(car_machine::pyval::truthy(field(&found, "value")))),
        }
    }

    fn compare(&self, given: &[u8], token: &[u8]) -> Option<bool> {
        let found = said(ask(
            &self.asker,
            "compare",
            vec![("given", bytes(given)), ("token", bytes(token))],
        ))?;
        Some(car_machine::pyval::truthy(&found))
    }
}

/// `api.start(runtime, port, lan, service=)`: car-adv's server on 127.0.0.1 over the test's Service, asked.
fn server_start(line: &Value) -> Result<Value, Fault> {
    if flag(line, "bind_lan") {
        return Err(Fault::new(
            "PermissionError",
            "advproxy binds this PC's loopback alone",
        ));
    }
    let asker = field(line, "asker").clone();
    let number = integer(field(line, "running"));
    let runtime = crate::ops_proxy4b3::courier_runtime(line)?;
    let port = integer(field(line, "port"));
    let page_asker = asker.clone();
    let service = api::Service {
        runtime,
        port,
        lan: flag(line, "lan"),
        layer: Arc::new(crate::ops_proxy5b3::AskedLayer {
            asker: asker.clone(),
        }),
        backend: crate::ops_proxy5b::Asked::new(&asker),
        clock: asked_clock(&asker),
        page: Arc::new(move || {
            let found = ask(&page_asker, "page", Vec::new()).map_err(|_| ())?;
            let catalog = match field(&found, "catalog") {
                Value::Object(catalog) => catalog.clone(),
                _ => Map::new(),
            };
            car_adv_courier::courier::page::render(&catalog, field(&found, "locale"))
        }),
        replaced: Some(Arc::new(AskedReplaced {
            asker: asker.clone(),
        })),
    };
    let running = api::start_on(service, api::bind_address(false), port)
        .map_err(|error| Fault::new("OSError", &error.to_string()))?;
    let answer = object([
        ("port", Value::from(running.port)),
        (
            "addresses",
            Value::Array(running.addresses.iter().map(|each| text(each)).collect()),
        ),
    ]);
    SERVERS.with(|all| all.borrow_mut().insert(number, running));
    Ok(answer)
}

/// courier/api.py's pure rules and `Gate`, and courier/page.py's `render`.
fn api_rules(method: &str, line: &Value) -> Result<Value, Fault> {
    let args = list(field(line, "args"));
    let arg = |at: usize| args.get(at).cloned().unwrap_or(Value::Null);
    let asker = field(line, "asker").clone();
    let client = || word(field(line, "client")).unwrap_or_default().to_owned();
    let with_gate = |act: &dyn Fn(&api::Gate) -> Value| {
        GATES
            .with(|all| all.borrow().get(&integer(&asker)).map(act))
            .ok_or_else(|| Fault::new("RuntimeError", "no such gate"))
    };
    match method {
        "api.client_of" => Ok(text(&api::client_of(word(&arg(0)).unwrap_or_default()))),
        "api.host_allowed" => Ok(Value::Bool(match (word(&arg(0)), &arg(1)) {
            (Some(header), Value::Int(port)) => api::host_allowed(
                header,
                port.as_i64().unwrap_or(-1),
                matches!(arg(2), Value::Bool(true)),
            ),
            _ => false,
        })),
        "api.route_of" => {
            Ok(api::route_of(word(&arg(0)).unwrap_or_default()).map_or(Value::Null, text))
        }
        "api.bind_address" => {
            let [a, b, c, d] = api::bind_address(matches!(arg(0), Value::Bool(true)));
            Ok(text(&format!("{a}.{b}.{c}.{d}")))
        }
        "gate.new" => {
            let gate = api::Gate::new(asked_clock(&asker));
            GATES.with(|all| all.borrow_mut().insert(integer(&asker), gate));
            Ok(Value::Null)
        }
        "gate.closed" => with_gate(&|gate| Value::Bool(gate.closed(&client()))),
        "gate.wrong" => with_gate(&|gate| Value::Bool(gate.wrong(&client()))),
        "gate.kept" => with_gate(&|gate| {
            Value::Array(
                gate.kept()
                    .into_iter()
                    .map(|(client, times, until)| {
                        Value::Array(vec![
                            text(&client),
                            Value::Array(times.into_iter().map(Value::Float).collect()),
                            Value::Float(until),
                        ])
                    })
                    .collect(),
            )
        }),
        "page.render" => {
            let catalog = arg(0).into_object().unwrap_or_default();
            Ok(
                match car_adv_courier::courier::page::render(&catalog, &arg(1)) {
                    Ok(made) => bytes(&made),
                    Err(()) => object([("raised", text("UnicodeEncodeError"))]),
                },
            )
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

fn server_close(line: &Value) -> Result<Value, Fault> {
    let number = integer(field(line, "running"));
    let server = SERVERS.with(|all| all.borrow_mut().remove(&number));
    if let Some(mut server) = server {
        server.close();
    }
    Ok(Value::Null)
}

// ------------------------------------------------------------------ credentials.py

/// The test's backend, asked by target (`backend.read/write/delete`); what it raised is raised again on its side.
struct TargetAsked {
    asker: Value,
}

const RAISED: CredError = CredError("the test's backend raised");

impl Backend for TargetAsked {
    fn read(&self, target: &str) -> Result<Option<String>, CredError> {
        match &ask(&self.asker, "backend.read", vec![("target", text(target))]) {
            Ok(Value::Str(found)) => Ok(found.as_str().map(str::to_owned)),
            Ok(_) => Ok(None),
            Err(_) => Err(RAISED),
        }
    }

    fn write(&self, target: &str, secret: &str) -> Result<(), CredError> {
        ask(
            &self.asker,
            "backend.write",
            vec![("target", text(target)), ("secret", text(secret))],
        )
        .map(|_| ())
        .map_err(|_| RAISED)
    }

    fn delete(&self, target: &str) -> Result<bool, CredError> {
        ask(
            &self.asker,
            "backend.delete",
            vec![("target", text(target))],
        )
        .map(|found| car_machine::pyval::truthy(&found))
        .map_err(|_| RAISED)
    }
}

/// advapi32's credential calls, asked of the test's stand-in (the WindowsCredentials forwarder calls it with the
/// reference's ctypes structures); a call that raised is a failure with no error of Windows' (0).
struct AskedCalls {
    asker: Value,
}

fn call_said(found: Result<Value, String>) -> Result<Value, u32> {
    let found = found.map_err(|_| 0_u32)?;
    match field(&found, "error") {
        Value::Int(code) => Err(code
            .as_i64()
            .and_then(|code| u32::try_from(code).ok())
            .unwrap_or(0)),
        _ => Ok(found),
    }
}

impl credman::Calls for AskedCalls {
    fn cred_write(&self, credential: &credman::Credential<'_>, flags: u32) -> Result<(), u32> {
        call_said(ask(
            &self.asker,
            "cred.write",
            vec![
                ("flags", Value::from(i64::from(credential.flags))),
                ("kind", Value::from(i64::from(credential.kind))),
                ("target", text(credential.target)),
                ("blob", bytes(credential.blob)),
                ("persist", Value::from(i64::from(credential.persist))),
                ("user", text(credential.user)),
                ("call_flags", Value::from(i64::from(flags))),
            ],
        ))
        .map(|_| ())
    }

    fn cred_read(&self, target: &str, kind: u32, flags: u32) -> Result<credman::Found, u32> {
        let found = call_said(ask(
            &self.asker,
            "cred.read",
            vec![
                ("target", text(target)),
                ("kind", Value::from(i64::from(kind))),
                ("flags", Value::from(i64::from(flags))),
            ],
        ))?;
        let blob = list(field(&found, "blob"))
            .iter()
            .map(|each| u8::try_from(integer(each)).unwrap_or(0))
            .collect();
        Ok(credman::Found {
            blob,
            handle: usize::try_from(integer(field(&found, "handle"))).unwrap_or(0),
        })
    }

    fn cred_free(&self, found: credman::Found) {
        let _ = ask(
            &self.asker,
            "cred.free",
            vec![("handle", Value::from(found.handle as i64))],
        );
    }

    fn cred_delete(&self, target: &str, kind: u32, flags: u32) -> Result<(), u32> {
        call_said(ask(
            &self.asker,
            "cred.delete",
            vec![
                ("target", text(target)),
                ("kind", Value::from(i64::from(kind))),
                ("flags", Value::from(i64::from(flags))),
            ],
        ))
        .map(|_| ())
    }
}

fn secret_fault(error: SecretError) -> Fault {
    Fault::new("SecretError", error.0)
}

/// `Secrets(registry, backend)`: car-adv's over the test's definitions and its backend, by target.
fn secrets_call(method: &str, line: &Value) -> Result<Value, Fault> {
    let (registry, _) = crate::registry_of(line)?;
    let backend = Arc::new(TargetAsked {
        asker: field(line, "asker").clone(),
    });
    let secrets = Secrets::new(&registry, backend);
    let capability = word(field(line, "capability")).unwrap_or_default();
    let name = field(line, "name");
    let secret = list(field(line, "args"))
        .first()
        .cloned()
        .unwrap_or(Value::Null);
    match method {
        "secrets.target" => secrets
            .target(capability, name)
            .map(|target| text(&target))
            .map_err(secret_fault),
        "secrets.read" => secrets
            .read(capability, name)
            .map(|found| found.map_or(Value::Null, Value::from))
            .map_err(secret_fault),
        "secrets.write" => secrets
            .write(capability, name, &secret)
            .map(|()| Value::Null)
            .map_err(secret_fault),
        "secrets.delete" => secrets
            .delete(capability, name)
            .map(Value::Bool)
            .map_err(secret_fault),
        other => Err(Fault::new("AttributeError", other)),
    }
}

/// `WindowsCredentials(library)`: car-platform's rules (`credman::Through`) over the test's advapi32, asked.
fn credman_call(method: &str, line: &Value) -> Result<Value, Fault> {
    let backend = credman::Through {
        prefix: TARGET_PREFIX,
        calls: Arc::new(AskedCalls {
            asker: field(line, "asker").clone(),
        }),
    };
    let target = word(field(line, "target")).unwrap_or_default();
    let fault = |error: CredError| Fault::new("SecretError", error.0);
    match method {
        "credman.read" => backend
            .read(target)
            .map(|found| found.map_or(Value::Null, Value::from))
            .map_err(fault),
        "credman.write" => {
            let secret = list(field(line, "args"));
            let secret = secret.first().and_then(word).unwrap_or_default().to_owned();
            backend
                .write(target, &secret)
                .map(|()| Value::Null)
                .map_err(fault)
        }
        "credman.delete" => backend.delete(target).map(Value::Bool).map_err(fault),
        other => Err(Fault::new("AttributeError", other)),
    }
}

/// `{"call": "p5b4", "method", ...}`.
pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    match method.as_str() {
        "beside.serve" => Ok(serve_beside(line)),
        "poller.new" => poller_new(line),
        "poller.once" => poller_once(line),
        "telegram.run" => telegram_run(line),
        "api.start" => server_start(line),
        "api.close" => server_close(line),
        each if each.starts_with("telegram.") => rules_call(each, line),
        each if each.starts_with("secrets.") => secrets_call(each, line),
        each if each.starts_with("credman.") => credman_call(each, line),
        each if each.starts_with("api.") || each.starts_with("gate.") || each == "page.render" => {
            api_rules(each, line)
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}
