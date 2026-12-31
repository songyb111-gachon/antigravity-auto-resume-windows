//! advserve's calls of seat proxy4b4: the courier's address checks and its one way to a service, car-adv's
//! (`courier::address`, `courier::http`), forwarded by advproxy `proxy4b4_courier.py`. Call `p4b4` with `method`:
//!
//! * `address.url` / `address.smtp` / `address.token` / `address.mailbox` / `address.host` -
//!   `{"ok": value}` or `{"refused": word}` (the reference's AddressRefused, raised on the test's side);
//! * `http.request` / `http.post` / `http.get` - car-adv's over an **asked opener**: the test's own opener (`opener.open
//!   (request, timeout=)`, its fakes or a loopback server of its own) is called on its side with the urllib `Request`
//!   car-adv made, and its reply read there as urllib's would be; a request handed no opener meets one that refuses
//!   (`RuntimeError`): WinHTTP is never reached from the proxy, so nothing here goes to the network. A test's
//!   replacement of `http.checked_url` is asked where car-adv checks the address (`http::install_replaced_check`).
//!   `{"ok": {"bytes"}}`, `{"refused": word}`, `{"failed": word, "status"}` or `{"raised": class}`.

use std::cell::RefCell;

use car_adv_courier::courier::address;
use car_adv_courier::courier::address::Shape;
use car_adv_courier::courier::http;
use car_adv_courier::courier::http::{Answer, Failure, Fault as Faulted, Opener, Request};
use car_machine::json::{Map, Str, Value};

use crate::wire::{self, field, text, word};
use crate::{Fault, list};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

fn object<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    let mut map = Map::new();
    for (name, value) in pairs {
        map.insert(Str::new(name), value);
    }
    Value::Object(map)
}

fn refusal_or(found: Result<Value, address::AddressRefused>) -> Value {
    match found {
        Ok(value) => object([("ok", value)]),
        Err(refused) => object([("refused", text(refused.word))]),
    }
}

fn bytes_of(value: &Value) -> Option<Vec<u8>> {
    match field(value, "bytes") {
        Value::Array(items) => items
            .iter()
            .map(|each| match each {
                Value::Int(byte) => byte.as_i64().and_then(|byte| u8::try_from(byte).ok()),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

fn byte_list(data: &[u8]) -> Value {
    object([(
        "bytes",
        Value::Array(
            data.iter()
                .map(|byte| Value::from(i64::from(*byte)))
                .collect(),
        ),
    )])
}

/// A request's seconds as the reference's JSON has them: an int where whole (`10`), else the float.
fn seconds(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9.0e15 {
        Value::from(value as i64)
    } else {
        Value::Float(value)
    }
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(number) => number.as_i64().map(|number| number as f64),
        Value::Float(number) => Some(*number),
        _ => None,
    }
}

pub(crate) fn failure_value(failure: &Failure) -> Value {
    match failure {
        Failure::Failed { word, status } => object([
            ("failed", text(word)),
            ("status", status.map_or(Value::Null, Value::from)),
        ]),
        Failure::Refused(word) => object([("refused", text(word))]),
        Failure::NotSaved => object([("raised", text("NotSaved"))]),
        Failure::Raised { class, .. } => object([("raised", text(class))]),
    }
}

// ------------------------------------------------------------------ the asked opener and the asked check

/// The test's opener, asked: `{"ask": "p4b4", "session": asker, "name": "open", "request", "most"}` and its answer
/// `{"status", "body": {"bytes"} | {"fault"}, "expired"}` or `{"fault": {"status"} | "tls" | "timeout" | {"raised"}}`.
struct AskedOpener {
    asker: Value,
}

fn fault_of(value: &Value) -> Faulted {
    match value {
        Value::Str(_) if word(value) == Some("tls") => Faulted::Tls,
        Value::Str(_) => Faulted::Timeout,
        Value::Object(_) => match field(value, "raised") {
            Value::Str(_) => Faulted::Raised(
                word(field(value, "raised"))
                    .unwrap_or("Exception")
                    .to_owned(),
            ),
            _ => Faulted::Status(field(value, "status").as_i64_opt()),
        },
        _ => Faulted::Timeout,
    }
}

trait IntOpt {
    fn as_i64_opt(&self) -> Option<i64>;
}

impl IntOpt for Value {
    fn as_i64_opt(&self) -> Option<i64> {
        match self {
            Value::Int(number) => number.as_i64(),
            _ => None,
        }
    }
}

impl Opener for AskedOpener {
    fn open(&self, request: &Request, most: usize) -> Result<Answer, Faulted> {
        let headers = Value::Array(
            request
                .headers
                .iter()
                .map(|(name, value)| Value::Array(vec![text(name), text(value)]))
                .collect(),
        );
        let made = object([
            ("url", text(&request.url)),
            ("method", text(&request.method)),
            ("headers", headers),
            (
                "body",
                request.body.as_deref().map_or(Value::Null, byte_list),
            ),
            ("timeout", seconds(request.timeout)),
        ]);
        let asked = wire::ask(
            "p4b4",
            vec![
                ("session", self.asker.clone()),
                ("name", text("open")),
                ("request", made),
                ("most", Value::from(most as i64)),
            ],
        );
        let answer = match asked {
            Ok(answer) => answer,
            Err(raised) => return Err(Faulted::Raised(raised.class)),
        };
        if !matches!(field(&answer, "fault"), Value::Null) {
            return Err(fault_of(field(&answer, "fault")));
        }
        let body = field(&answer, "body");
        Ok(Answer {
            status: field(&answer, "status").as_i64_opt(),
            body: match bytes_of(body) {
                Some(read) => Ok(read),
                None => Err(fault_of(field(body, "fault"))),
            },
            expired: matches!(field(&answer, "expired"), Value::Bool(true)),
        })
    }
}

/// The opener of a request a test handed none: the proxy never reaches the network (WinHTTP is car-adv's production
/// opener, made by the courier's entry point alone).
struct NoOpener;

/// Seat proxy5b: the test's opener asked (`asker` the call's), for the courier's rounds (ops_proxy5b2.rs).
pub(crate) fn asked_opener(asker: &Value) -> std::sync::Arc<dyn Opener> {
    std::sync::Arc::new(AskedOpener {
        asker: asker.clone(),
    })
}

/// Seat proxy5b: no opener handed - refused, nothing reaches the network.
pub(crate) fn no_opener() -> std::sync::Arc<dyn Opener> {
    std::sync::Arc::new(NoOpener)
}

impl Opener for NoOpener {
    fn open(&self, _request: &Request, _most: usize) -> Result<Answer, Faulted> {
        Err(Faulted::Raised("RuntimeError".to_owned()))
    }
}

thread_local! {
    /// The asker of the request whose `checked_url` a test replaced, while car-adv's request runs.
    static CHECK: RefCell<Option<Value>> = const { RefCell::new(None) };
}

/// car-adv's `http::replaced_check` here: the test's replacement, asked, only while a request it replaced runs.
fn replaced_check(url: &str) -> Option<Result<(), Failure>> {
    let asker = CHECK.with(|check| check.borrow().clone())?;
    let asked = wire::ask(
        "p4b4",
        vec![
            ("session", asker),
            ("name", text("check")),
            ("url", text(url)),
        ],
    );
    Some(match asked {
        Err(raised) => Err(Failure::raised(&raised.class)),
        Ok(answer) => match field(&answer, "raised") {
            Value::Str(_) => Err(Failure::raised(
                word(field(&answer, "raised")).unwrap_or("Exception"),
            )),
            _ => Ok(()),
        },
    })
}

struct Checking;

impl Checking {
    fn enter(asker: Option<Value>) -> Checking {
        CHECK.with(|check| *check.borrow_mut() = asker);
        Checking
    }
}

impl Drop for Checking {
    fn drop(&mut self) {
        CHECK.with(|check| *check.borrow_mut() = None);
    }
}

fn http_call(method: &str, line: &Value) -> Value {
    let asker = field(line, "asker").clone();
    let url = word(field(line, "url")).map(str::to_owned);
    let Some(url) = url else {
        // not a text: the reference's checked_url refuses it before anything ("url"); a replaced check is asked
        return object([("refused", text("url"))]);
    };
    // A body that is not bytes: the reference's `not isinstance(body, bytes)` reads as one over MAX_BODY (ValueError,
    // after the address is checked) - the same rule of car-adv's `opened`, met by a body it refuses for its length.
    let body: Option<Vec<u8>> = match field(line, "body") {
        Value::Null => None,
        other => Some(bytes_of(other).unwrap_or_else(|| vec![0; http::MAX_BODY + 1])),
    };
    let headers: Vec<(String, String)> = list(field(line, "headers"))
        .iter()
        .filter_map(|pair| {
            let pair = list(pair);
            Some((
                word(pair.first()?)?.to_owned(),
                word(pair.get(1)?)?.to_owned(),
            ))
        })
        .collect();
    let headers: Vec<(&str, &str)> = headers
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_str()))
        .collect();
    let timeout = number(field(line, "timeout")).unwrap_or(http::TIMEOUT as f64);
    let most = number(field(line, "most")).map_or(http::MAX_REPLY, |most| most.max(0.0) as usize);
    let asked = AskedOpener {
        asker: asker.clone(),
    };
    let opener: &dyn Opener = if matches!(field(line, "opener"), Value::Bool(true)) {
        &asked
    } else {
        &NoOpener
    };
    let _checking = Checking::enter(
        matches!(field(line, "check_replaced"), Value::Bool(true)).then_some(asker),
    );
    let found = match method {
        "http.post" => http::post(
            &url,
            body.as_deref().unwrap_or(&[]),
            &headers,
            timeout,
            opener,
        )
        .map(|said| object([("ok", text(said))])),
        "http.get" if headers.is_empty() => {
            http::get(&url, timeout, opener, most).map(|read| object([("ok", byte_list(&read))]))
        }
        _ => http::request(
            &url,
            body.as_deref(),
            &headers,
            word(field(line, "verb")).unwrap_or("POST"),
            timeout,
            opener,
            most,
        )
        .map(|read| object([("ok", byte_list(&read))])),
    };
    found.unwrap_or_else(|failure| failure_value(&failure))
}

// ------------------------------------------------------------------ the e-mail channel over an asked wire

/// smtplib's socket as the test has it: its patched `socket.create_connection` is called on its side (`connect`), and
/// only where what it made is a connection to this PC's loopback does car-adv connect - its own TCP wire, every socket
/// held by the time in all (`smtp::TcpWire`), to that port. STARTTLS's wrap is the test's context: a stand-in that is
/// not an `ssl.SSLContext` (one that wraps without TLS) leaves the stream as it is; else Schannel over it. A test that
/// patched no connection is refused (`OSError`, as no route): nothing here reaches the network.
struct AskedWire {
    asker: Value,
    plain: bool,
    /// `socket.getfqdn()`, asked of the test's side when car-adv's session names this PC - after the 220, as smtplib's
    /// `__init__` asks it (seat proxy5b3: asked before the call, a slow first lookup was timed by the test's 3 s and
    /// not by the time in all), and kept for the call.
    hostname: std::sync::OnceLock<String>,
    /// car-adv's wire, its time in all counted from the call's start (the reference's `_Whole(MAIL_SECONDS)` is made
    /// as `mail` begins, before the connection); its loopback port the one the test's connection reached.
    made: std::sync::Mutex<car_adv_courier::courier::channels::smtp::TcpWire>,
}

impl car_adv_courier::courier::channels::smtp::Wire for AskedWire {
    fn connect(
        &self,
        host: &str,
        port: u16,
        timeout: i64,
    ) -> std::io::Result<Box<dyn car_adv_courier::courier::channels::smtp::Stream>> {
        let asked = wire::ask(
            "p4b4",
            vec![
                ("session", self.asker.clone()),
                ("name", text("connect")),
                ("host", text(host)),
                ("port", Value::from(i64::from(port))),
                ("timeout", Value::from(timeout)),
            ],
        )
        .map_err(|_| std::io::Error::other("connect"))?;
        let Some(loopback) = field(&asked, "loopback")
            .as_i64_opt()
            .and_then(|port| u16::try_from(port).ok())
        else {
            return Err(std::io::Error::other("no loopback connection"));
        };
        let mut tcp = self
            .made
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        tcp.loopback = Some(loopback);
        tcp.connect(host, port, timeout)
    }

    fn secure(
        &self,
        stream: Box<dyn car_adv_courier::courier::channels::smtp::Stream>,
        host: &str,
    ) -> Result<
        Box<dyn car_adv_courier::courier::channels::smtp::Stream>,
        car_adv_courier::courier::channels::smtp::Handshake,
    > {
        use car_adv_courier::courier::channels::smtp::Handshake;
        if self.plain {
            return Ok(stream);
        }
        match car_platform::tls::client(stream, host) {
            Ok(session) => Ok(Box::new(session)),
            Err(car_platform::tls::Error::Tls(_)) => Err(Handshake::Tls),
            Err(car_platform::tls::Error::Io(_)) => Err(Handshake::Io),
        }
    }

    fn local_hostname(&self) -> String {
        self.hostname
            .get_or_init(|| {
                wire::ask(
                    "p4b4",
                    vec![("session", self.asker.clone()), ("name", text("hostname"))],
                )
                .ok()
                .and_then(|found| wire::word(field(&found, "hostname")).map(str::to_owned))
                .unwrap_or_else(|| "localhost".to_owned())
            })
            .clone()
    }
}

fn mail_call(line: &Value, args: &[Value]) -> Value {
    let settings = arg(args, 0);
    let event = word(&arg(args, 1)).unwrap_or_default().to_owned();
    let words = word(&arg(args, 2)).unwrap_or_default().to_owned();
    // `threading.Timer(MAIL_SECONDS)`: the seconds as the test has them (a float); none or below zero, at once
    let whole = number(field(line, "whole")).unwrap_or(0.0);
    let whole = if whole.is_nan() || whole <= 0.0 {
        std::time::Duration::ZERO
    } else {
        std::time::Duration::try_from_secs_f64(whole).unwrap_or(std::time::Duration::MAX)
    };
    let asked = AskedWire {
        asker: field(line, "asker").clone(),
        plain: matches!(field(line, "plain"), Value::Bool(true)),
        made: std::sync::Mutex::new(car_adv_courier::courier::channels::smtp::TcpWire::new(
            String::new(),
            None,
            whole,
        )),
        hostname: std::sync::OnceLock::new(),
    };
    match car_adv_courier::courier::channels::mail(&settings, &event, &words, &asked) {
        Ok(said) => object([("ok", text(said))]),
        Err(failure) => failure_value(&failure),
    }
}

// ------------------------------------------------------------------ the status feed (courier/feed.py)

fn found_value(found: car_adv_courier::courier::feed::Found) -> Value {
    let (word, codex, count) = found;
    Value::Array(vec![
        text(word.as_str()),
        text(codex.as_str()),
        Value::from(count),
    ])
}

fn found_of(value: &Value) -> Option<car_adv_courier::courier::feed::Found> {
    use car_adv_machine::vocabulary::FeedWord;
    let items = list(value);
    let word = |at: usize| items.get(at).and_then(word).and_then(FeedWord::parse);
    Some((word(0)?, word(1)?, items.get(2)?.as_i64_opt()?))
}

/// The state a request's session holds: a state's own, or its runtime's.
fn with_state<R>(
    line: &Value,
    work: impl FnOnce(&car_adv_store::state::AdvancedState) -> Result<R, Fault>,
) -> Result<R, Fault> {
    let session = crate::session(line)?;
    match &session.kind {
        crate::Kind::State(state) => work(state),
        crate::Kind::Runtime(shared) => shared.clone().enter(|runtime| work(&runtime.state)),
    }
}

fn feed_call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    use car_adv_courier::courier::feed;
    let now = number(&arg(args, 1)).unwrap_or(0.0);
    match method {
        // `parse(raw)`: bytes alone (the reference's `isinstance(raw, bytes)`); anything else is UNKNOWN
        "feed.parse" => Ok(match bytes_of(&arg(args, 0)) {
            None => object([("ok", found_value(feed::UNKNOWN))]),
            Some(raw) => match feed::parse(&raw) {
                Ok(found) => object([("ok", found_value(found))]),
                Err(()) => object([("raised", text("RecursionError"))]),
            },
        }),
        "feed.unreached" => Ok(object([(
            "ok",
            Value::Bool(feed::unreached(&arg(args, 0))),
        )])),
        "feed.save" => {
            let found = found_of(&arg(args, 0)).ok_or_else(|| Fault::class("TypeError"))?;
            with_state(line, |state| Ok(feed::save(state, found, now)?))?;
            Ok(object([("ok", Value::Null)]))
        }
        "feed.touch" => {
            let now = number(&arg(args, 0)).unwrap_or(0.0);
            with_state(line, |state| Ok(feed::touch(state, now)?))?;
            Ok(object([("ok", Value::Null)]))
        }
        "feed.read" => with_state(line, |state| {
            Ok(object([(
                "ok",
                feed::read(state)?.map_or(Value::Null, Value::Object),
            )]))
        }),
        _ => {
            // `refresh(runtime, opener=, now=)` over the test's opener, asked (no opener: refused, no network)
            let crate::Kind::Runtime(shared) = &crate::session(line)?.kind else {
                return Err(Fault::class("TypeError"));
            };
            let asked = AskedOpener {
                asker: field(line, "asker").clone(),
            };
            let opener: &dyn Opener = if matches!(field(line, "opener"), Value::Bool(true)) {
                &asked
            } else {
                &NoOpener
            };
            let now = number(field(line, "now"));
            Ok(
                match shared
                    .clone()
                    .enter(|runtime| feed::refresh(runtime, opener, now))
                {
                    Ok(found) => object([("ok", found.map_or(Value::Null, found_value))]),
                    Err(feed::Raised::State(error)) => return Err(error.into()),
                    Err(feed::Raised::Recursion) => object([("raised", text("RecursionError"))]),
                    Err(feed::Raised::Http(failure)) => failure_value(&failure),
                },
            )
        }
    }
}

fn shape_of(value: &Value) -> Shape {
    match word(value) {
        Some("telegram_token") => Shape::TelegramToken,
        Some("telegram_chat") => Shape::TelegramChat,
        _ => Shape::Printable,
    }
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let args = list(field(line, "args"));
    Ok(match method.as_str() {
        "address.url" => refusal_or(address::checked_url(&arg(&args, 0)).map(Value::from)),
        "address.smtp" => refusal_or(address::checked_smtp(&arg(&args, 0))),
        "address.token" => refusal_or(
            address::checked_token(&arg(&args, 0), shape_of(&arg(&args, 1))).map(Value::from),
        ),
        "address.mailbox" => refusal_or(address::checked_mailbox(&arg(&args, 0)).map(Value::from)),
        "address.host" => object([(
            "ok",
            address::host_problem_value(&arg(&args, 0)).map_or(Value::Null, text),
        )]),
        "http.request" | "http.post" | "http.get" => http_call(&method, line),
        "channels.mail" => mail_call(line, &args),
        "feed.parse" | "feed.save" | "feed.touch" | "feed.read" | "feed.unreached"
        | "feed.refresh" => {
            return feed_call(&method, line, &args);
        }
        other => return Err(Fault::new("AttributeError", other)),
    })
}

// ------------------------------------------------------------------ the courier's starts, asked

/// car-adv's `launch::start` / `start_due` here: the runtime of the request being answered is asked (worlds seam
/// `p4b4_launch`): a test's patch of `launch.start` / `start_due` answers; unpatched - the reference's would start a
/// courier process on this PC - or with no request to ask, nothing is started (false). No process is ever spawned here.
fn launch_world(start: &car_adv_courier::courier::launch::Asked<'_>) -> Option<bool> {
    use car_adv_courier::courier::launch::Asked;
    let Some(session) = crate::ops_proxy4b::current() else {
        return Some(false);
    };
    let (kind, now, extra) = match start {
        Asked::Start { extra, .. } => ("start", Value::Null, *extra),
        Asked::StartDue { now, extra, .. } => {
            ("start_due", now.map_or(Value::Null, Value::Float), *extra)
        }
    };
    let asked = wire::ask(
        "world",
        vec![
            ("session", session),
            ("capability", text("push_notices")),
            ("seam", text("p4b4_launch")),
            (
                "args",
                Value::Array(vec![
                    text(kind),
                    now,
                    Value::Array(extra.iter().map(|each| text(each)).collect()),
                ]),
            ),
        ],
    );
    Some(matches!(
        asked.map(|answer| field(&answer, "started").clone()),
        Ok(Value::Bool(true))
    ))
}

/// What advserve installs at its start (main).
pub fn install() {
    http::install_replaced_check(Box::new(replaced_check));
    car_adv_courier::courier::launch::install_world(Box::new(launch_world));
}
