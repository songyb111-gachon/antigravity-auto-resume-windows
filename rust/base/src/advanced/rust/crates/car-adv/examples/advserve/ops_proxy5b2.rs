//! advserve's calls of seat proxy5b, the courier's rounds (call `p5b`, the methods `channels.*`, `outbox.*`,
//! `courier.main`): car-adv's `courier::channels` (lines, send, test, drain, pair), `courier::outbox` and
//! `courier::main` over what the test handed, asked back:
//!
//! * its Secrets - the asked backend of ops_proxy5b.rs;
//! * its opener - seat proxy4b4's asked opener (none handed: refused, nothing reaches the network);
//! * its smtplib stand-in (`smtp=`) - asked at the session's level (car-adv's `smtp::replaced`: connect, STARTTLS,
//!   sign-in, the message, QUIT), the message car-adv flattened; none handed: a wire that connects nowhere;
//! * `courier.main`'s seams - the runtime its factory makes (a runtime of this proxy's, by its session), the mutex,
//!   `paused`, `clock`, `sleep`; for `--serve` (seat proxy5b3) the resident's mutex of the test's side, its
//!   `server=` asked (none: car-adv's own on loopback, ops_proxy4b3's `server_factory`) and its `rounds`.

use std::rc::Rc;
use std::sync::Arc;

use car_adv_courier::courier::channels;
use car_adv_courier::courier::channels::smtp;
use car_adv_courier::courier::http::Opener;
use car_adv_platform::credentials::Secrets;
use car_machine::json::{Map, Str, Value};

use crate::ops_proxy5b::Asked;
use crate::wire::{self, field, text, word};
use crate::{Fault, Kind, float, list, session};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

fn ask(asker: &Value, name: &str, fields: Vec<(&str, Value)>) -> Result<Value, String> {
    let mut all = vec![("session", asker.clone()), ("name", text(name))];
    all.extend(fields);
    wire::ask("p5b", all).map_err(|raised| raised.class)
}

fn catalogs(line: &Value) -> car_adv_policy::statement::Catalogs {
    let directory = word(field(line, "catalogs"))
        .unwrap_or("locales")
        .to_owned();
    let current = word(field(line, "language")).unwrap_or("en").to_owned();
    car_adv_policy::statement::Catalogs::new(&directory, Box::new(move || current.clone()))
}

fn opener_of(line: &Value) -> Arc<dyn Opener> {
    if matches!(field(line, "opener"), Value::Bool(true)) {
        crate::ops_proxy4b4::asked_opener(field(line, "asker"))
    } else {
        crate::ops_proxy4b4::no_opener()
    }
}

// ------------------------------------------------------------------ smtplib's stand-in, asked

/// What the test's stand-in raised, as car-adv's `smtp::Error` (the forwarder sorts it in the reference's order of
/// `except` clauses): `{"error": word, "code": n}`; `{"ok": true}` where it answered.
fn smtp_said(found: Result<Value, String>) -> Result<(), smtp::Error> {
    let found = found.map_err(|_| smtp::Error::Smtp)?;
    let code = || match field(&found, "code") {
        Value::Int(code) => code.as_i64().unwrap_or(0),
        _ => 0,
    };
    match word(field(&found, "error")) {
        None => Ok(()),
        Some("not_supported") => Err(smtp::Error::NotSupported),
        Some("authentication") => Err(smtp::Error::Authentication(code())),
        Some("response") => Err(smtp::Error::Response(code())),
        Some("recipients") => Err(smtp::Error::Recipients),
        Some("tls") => Err(smtp::Error::Tls),
        Some("value") => Err(smtp::Error::Value),
        Some(_) => Err(smtp::Error::Smtp),
    }
}

struct AskedSmtp {
    asker: Value,
}

struct AskedServer {
    asker: Value,
}

impl smtp::Factory for AskedSmtp {
    fn open<'a>(
        &'a self,
        host: &str,
        port: u16,
        timeout: i64,
        ssl: bool,
    ) -> Result<Box<dyn smtp::Client + 'a>, smtp::Error> {
        smtp_said(ask(
            &self.asker,
            "smtp.open",
            vec![
                ("host", text(host)),
                ("port", Value::from(i64::from(port))),
                ("timeout", Value::from(timeout)),
                ("ssl", Value::Bool(ssl)),
            ],
        ))?;
        Ok(Box::new(AskedServer {
            asker: self.asker.clone(),
        }))
    }
}

impl smtp::Client for AskedServer {
    fn starttls(&mut self) -> Result<(), smtp::Error> {
        smtp_said(ask(&self.asker, "smtp.starttls", vec![]))
    }

    fn login(&mut self, user: &str, password: &str) -> Result<(), smtp::Error> {
        smtp_said(ask(
            &self.asker,
            "smtp.login",
            vec![("user", text(user)), ("password", text(password))],
        ))
    }

    fn send_message(&mut self, _from: &str, _to: &str, message: &[u8]) -> Result<(), smtp::Error> {
        let bytes = Value::Array(message.iter().map(|b| Value::from(i64::from(*b))).collect());
        smtp_said(ask(
            &self.asker,
            "smtp.send_message",
            vec![("message", bytes)],
        ))
    }

    fn quit(self: Box<Self>) {
        let _ = ask(&self.asker, "smtp.quit", vec![]);
    }
}

/// A wire that connects nowhere: a `mail` handed no stand-in fails as a connection that could not be made.
struct NoWire;

impl smtp::Wire for NoWire {
    fn connect(&self, _: &str, _: u16, _: i64) -> std::io::Result<Box<dyn smtp::Stream>> {
        Err(std::io::Error::other("no SMTP through the proxy"))
    }
    fn secure(
        &self,
        stream: Box<dyn smtp::Stream>,
        _: &str,
    ) -> Result<Box<dyn smtp::Stream>, smtp::Handshake> {
        Ok(stream)
    }
    fn local_hostname(&self) -> String {
        "localhost".into()
    }
}

/// `body` with the test's smtplib stand-in as `mail`'s, where it handed one.
fn with_smtp<R>(line: &Value, body: impl FnOnce() -> R) -> R {
    if matches!(field(line, "smtp"), Value::Bool(true)) {
        smtp::replaced(
            Rc::new(AskedSmtp {
                asker: field(line, "asker").clone(),
            }),
            body,
        )
    } else {
        body()
    }
}

// ------------------------------------------------------------------ the calls

fn shared_of(line: &Value) -> Result<Arc<car_adv::runtime::Shared>, Fault> {
    match &session(line)?.kind {
        Kind::Runtime(shared) => Ok(shared.clone()),
        Kind::State(_) => Err(Fault::class("TypeError")),
    }
}

fn with_state<R>(
    line: &Value,
    work: impl FnOnce(&car_adv_store::state::AdvancedState) -> Result<R, Fault>,
) -> Result<R, Fault> {
    match &session(line)?.kind {
        Kind::State(state) => work(state),
        Kind::Runtime(shared) => shared.clone().enter(|runtime| work(&runtime.state)),
    }
}

fn failure(found: &car_adv_courier::courier::http::Failure) -> Value {
    crate::ops_proxy4b4::failure_value(found)
}

fn raised(found: channels::Raised) -> Value {
    match found {
        channels::Raised::State(error) => {
            let mut map = Map::new();
            map.insert(Str::new("raised"), text(error.class()));
            Value::Object(map)
        }
        channels::Raised::Send(found) => failure(&found),
    }
}

fn ok(value: Value) -> Value {
    let mut map = Map::new();
    map.insert(Str::new("ok"), value);
    Value::Object(map)
}

pub fn call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    let asker = field(line, "asker").clone();
    let local = car_platform::localclock::Crt;
    let catalogs = catalogs(line);
    let opener = opener_of(line);
    let wire = || -> Box<dyn smtp::Wire> { Box::new(NoWire) };
    let seams = channels::Seams {
        opener: opener.as_ref(),
        smtp: &wire,
        words: channels::Words {
            catalogs: &catalogs,
            locale: word(field(line, "locale")),
            local: &local,
        },
    };
    let backend = Asked::new(&asker);
    match method {
        "channels.lines" => {
            let event = word(&arg(args, 0)).unwrap_or_default().to_owned();
            Ok(
                match channels::lines(
                    &event,
                    &arg(args, 1),
                    &arg(args, 2),
                    &arg(args, 3),
                    &seams.words,
                ) {
                    Ok(lines) => ok(Value::Array(lines.into_iter().map(Value::from).collect())),
                    Err(found) => failure(&found),
                },
            )
        }
        "channels.send" => {
            let registry = car_adv_policy::registry::shipped(false)
                .map_err(|_| Fault::class("RegistryError"))?;
            let secrets = Secrets::new(&registry, backend.clone());
            let Value::Object(row) = &arg(args, 1) else {
                return Ok(failure(&car_adv_courier::courier::http::Failure::raised(
                    "TypeError",
                )));
            };
            let channel = word(&arg(args, 0)).unwrap_or_default().to_owned();
            Ok(with_smtp(line, || {
                match channels::send(&channel, row, &secrets, &seams) {
                    Ok(said) => ok(text(said)),
                    Err(found) => failure(&found),
                }
            }))
        }
        "channels.test" => {
            let shared = shared_of(line)?;
            let adapter = car_adv::product::courier_runtime::SharedAdapter::new(shared);
            let secrets = Secrets::new(
                car_adv_courier::courier::main::Runtime::registry(&adapter),
                backend.clone(),
            );
            let channel = word(&arg(args, 0)).unwrap_or_default().to_owned();
            Ok(with_smtp(line, || {
                ok(Value::from(i64::from(channels::test(
                    &adapter, &channel, &secrets, &seams,
                ))))
            }))
        }
        "channels.drain" => {
            let shared = shared_of(line)?;
            let adapter = car_adv::product::courier_runtime::SharedAdapter::new(shared);
            let secrets = Secrets::new(
                car_adv_courier::courier::main::Runtime::registry(&adapter),
                backend.clone(),
            );
            let now = match arg(args, 0) {
                Value::Null => None,
                each => Some(float(&each)),
            };
            Ok(with_smtp(line, || {
                match channels::drain(&adapter, &secrets, &seams, now) {
                    Ok(sent) => ok(Value::from(sent)),
                    Err(found) => raised(found),
                }
            }))
        }
        "channels.pair" => {
            let shared = shared_of(line)?;
            let adapter = car_adv::product::courier_runtime::SharedAdapter::new(shared);
            let secrets = Secrets::new(
                car_adv_courier::courier::main::Runtime::registry(&adapter),
                backend.clone(),
            );
            let clock = || match ask(&asker, "clock", vec![]) {
                Ok(found) => float(&found),
                Err(_) => f64::NAN,
            };
            let sleep = |seconds: f64| {
                let _ = ask(&asker, "sleep", vec![("seconds", Value::Float(seconds))]);
            };
            Ok(
                match channels::pair(&adapter, &secrets, opener.as_ref(), &clock, &sleep) {
                    Ok(code) => ok(Value::from(i64::from(code))),
                    Err(found) => raised(found),
                },
            )
        }
        "outbox.enqueue" => {
            let at = float(&arg(args, 4));
            with_state(line, |state| {
                car_adv_courier::courier::outbox::enqueue(
                    state,
                    &list(&arg(args, 0)),
                    &arg(args, 1),
                    &arg(args, 2),
                    &arg(args, 3),
                    at,
                )
                .map(|written| ok(Value::from(written)))
                .map_err(Fault::from)
            })
        }
        "outbox.refusals_today" => {
            let now = float(&arg(args, 1));
            with_state(line, |state| {
                car_adv_courier::courier::outbox::refusals_today(state, &arg(args, 0), now)
                    .map(|found| ok(Value::from(found)))
                    .map_err(Fault::from)
            })
        }
        // `parse(argv)`: {"home", "mode", "channel"}, or None; a word that is not a text is none of the flags
        "courier.parse" => {
            let argv: Option<Vec<String>> = list(&arg(args, 0))
                .iter()
                .map(|each| word(each).map(str::to_owned))
                .collect();
            Ok(ok(argv
                .and_then(|argv| car_adv_courier::courier::main::parse(&argv))
                .map_or(Value::Null, |found| {
                    let mut map = Map::new();
                    map.insert(Str::new("home"), text(&found.home));
                    map.insert(Str::new("mode"), text(found.mode));
                    map.insert(Str::new("channel"), found.channel.map_or(Value::Null, text));
                    Value::Object(map)
                })))
        }
        "courier.main" => {
            let argv: Vec<String> = list(&arg(args, 0))
                .iter()
                .map(|each| word(each).unwrap_or_default().to_owned())
                .collect();
            let world = AskedWorld {
                asker: asker.clone(),
                backend: backend.clone(),
                opener,
                catalogs,
                local,
                server: matches!(field(line, "server"), Value::Bool(true)),
                rounds: match field(line, "rounds") {
                    Value::Int(found) => {
                        found.as_i64().and_then(|found| usize::try_from(found).ok())
                    }
                    _ => None,
                },
            };
            Ok(with_smtp(line, || {
                ok(Value::from(i64::from(
                    car_adv_courier::courier::main::main_with(&argv, &world),
                )))
            }))
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ courier.main's seams, asked

struct AskedWorld {
    asker: Value,
    backend: Arc<Asked>,
    opener: Arc<dyn Opener>,
    catalogs: car_adv_policy::statement::Catalogs,
    local: car_platform::localclock::Crt,
    /// `--serve`: whether the test handed `server=` (seat proxy5b3), and its `rounds`.
    server: bool,
    rounds: Option<usize>,
}

/// The mutex the test's seam made, entered: its `__exit__` asked when the round ends.
struct Held {
    asker: Value,
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = ask(&self.asker, "unlock", vec![]);
    }
}

impl car_adv_courier::courier::main::World for AskedWorld {
    fn runtime(
        &self,
        paths: &car_config::Paths,
    ) -> Result<car_adv_courier::courier::main::SharedRuntime, ()> {
        let found =
            ask(&self.asker, "runtime", vec![("home", text(&paths.home))]).map_err(|_| ())?;
        let id = match &found {
            Value::Int(id) => id.as_i64().ok_or(())?,
            _ => return Err(()),
        };
        let mut line = Map::new();
        line.insert(Str::new("session"), Value::from(id));
        let shared = shared_of(&Value::Object(line)).map_err(|_| ())?;
        Ok(Arc::new(
            car_adv::product::courier_runtime::SharedAdapter::new(shared),
        ))
    }

    fn backend(&self) -> Arc<dyn car_platform::credman::Backend> {
        self.backend.clone()
    }

    fn opener(&self) -> Arc<dyn Opener> {
        self.opener.clone()
    }

    fn smtp(&self) -> Box<dyn smtp::Wire> {
        Box::new(NoWire)
    }

    fn catalogs(&self) -> &car_adv_policy::statement::Catalogs {
        &self.catalogs
    }

    fn local(&self) -> &dyn car_machine::localclock::LocalClock {
        &self.local
    }

    fn paused(&self, paths: &car_config::Paths) -> Option<bool> {
        match ask(&self.asker, "paused", vec![("home", text(&paths.home))]) {
            Ok(Value::Bool(found)) => Some(found),
            _ => None,
        }
    }

    fn clock(&self) -> f64 {
        ask(&self.asker, "clock", vec![]).map_or(f64::NAN, |found| float(&found))
    }

    fn sleep(&self, seconds: f64) {
        let _ = ask(
            &self.asker,
            "sleep",
            vec![("seconds", Value::Float(seconds))],
        );
    }

    fn server(&self) -> car_adv_courier::courier::resident::ServerFactory {
        crate::ops_proxy4b3::server_factory(self.asker.clone(), self.server, Default::default())
    }

    fn rounds(&self) -> Option<usize> {
        self.rounds
    }

    fn serve_sleep(&self, seconds: f64) -> Result<(), ()> {
        ask(
            &self.asker,
            "sleep",
            vec![("seconds", Value::Float(seconds))],
        )
        .map(|_| ())
        .map_err(|_| ())
    }

    fn poller(&self) -> car_adv_courier::courier::resident::Poller {
        Arc::new(|_, _| {})
    }

    fn lock(
        &self,
        paths: &car_config::Paths,
        serve: bool,
    ) -> Result<Box<dyn std::any::Any>, &'static str> {
        match ask(
            &self.asker,
            "lock",
            vec![("home", text(&paths.home)), ("serve", Value::Bool(serve))],
        ) {
            Ok(found) => match word(&found) {
                Some("mutex_busy") => Err("mutex_busy"),
                Some(_) => Err("refused"),
                None => Ok(Box::new(Held {
                    asker: self.asker.clone(),
                })),
            },
            Err(_) => Err("refused"),
        }
    }

    /// The test's patch of `courier.__main__.work`, called in car-adv's `work`'s place (worlds._patched): its code,
    /// or what it raised (the reference's `except Exception: return EXIT_REFUSED`).
    fn replaced_work(
        &self,
        paths: &car_config::Paths,
        found: &car_adv_courier::courier::main::Found,
    ) -> Option<Result<i32, ()>> {
        let mut said = Map::new();
        said.insert(Str::new("home"), text(&found.home));
        said.insert(Str::new("mode"), text(found.mode));
        said.insert(Str::new("channel"), found.channel.map_or(Value::Null, text));
        let answer = ask(
            &self.asker,
            "work",
            vec![("home", text(&paths.home)), ("found", Value::Object(said))],
        );
        match answer {
            Ok(answer) if matches!(field(&answer, "patched"), Value::Bool(true)) => {
                Some(match field(&answer, "value") {
                    Value::Int(code) => code
                        .as_i64()
                        .and_then(|code| i32::try_from(code).ok())
                        .ok_or(()),
                    _ => Err(()),
                })
            }
            Ok(_) => None,
            Err(_) => Some(Err(())),
        }
    }

    fn paths(&self, home: &str) -> Result<car_config::Paths, ()> {
        let mut line = Map::new();
        line.insert(Str::new("home"), text(home));
        crate::paths_of(&Value::Object(line)).map_err(|_| ())
    }
}
