//! `courier/api.py` (seat S7.3b): the loopback API and web view (local_api) - the one listening socket of this product,
//! in the resident courier alone and only while local_api stands on.
//!
//! The maintainer's Q5 (a): a small HTTP/1.1 server on `std::net`, equal to the tag's `http.server` subclass for every request
//! the Gate can see. It binds 127.0.0.1 and the port chosen (every network only while local_api_lan stands on too).
//! Every route is in [`ROUTES`]. Each request, in this order: closed for five minutes to a client after LOCK_AFTER wrong
//! tokens from it in LOCK_WINDOW seconds (503); exactly one Host header naming this server (421); an unknown path 404,
//! a method a route does not take 405; every route but `/` needs `Authorization: Bearer <token>` (401, and only a token
//! offered and wrong counts towards the lock); an action while local_api_actions does not stand on 403; a body over
//! MAX_BODY 413. What `http.server` itself answers is kept as it writes it: the request line read as it reads it
//! (414 past 65,536 bytes, 400 for a bad version or syntax, 505 for HTTP/2, an HTTP/0.9 request answered with the body
//! alone), the headers as `http.client.parse_headers` and the e-mail parser take them (431 for a line too long or more
//! than 100), 501 for an unknown method, and `Server` and `Date` on every answer. Served by at most THREADS threads at a
//! time; each read waits TIMEOUT seconds, each request DEADLINE seconds in all, then LINGER_SECONDS more. Nothing is
//! logged.

#![allow(clippy::result_unit_err)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use car_machine::json::{Options, Value, to_string};
use car_platform::credman::Backend;

use crate::courier::address::{self, Ip};
use crate::courier::main::SharedRuntime;
use crate::courier::remote::{self as remote_layer, Failed, Layer};
use crate::courier::resident::Served;
use crate::credentials::Secrets;
use crate::state::sql::string;
use crate::vocabulary::ArmingState;

mod wire;
pub use wire::*;

pub const API: &str = "local_api";
pub const API_ACTIONS: &str = "local_api_actions";
pub const LOOPBACK: [u8; 4] = [127, 0, 0, 1];
pub const EVERYWHERE: [u8; 4] = [0, 0, 0, 0];
pub const MAX_BODY: i64 = 1024;
pub const THREADS: usize = 8;
pub const TIMEOUT: u64 = 10;
pub const DEADLINE: u64 = 10;
pub const LINGER_SECONDS: f64 = 1.0;
pub const LINGER_BYTES: usize = 64 * 1024;
pub const LOCK_AFTER: usize = 10;
pub const LOCK_WINDOW: f64 = 60.0;
pub const LOCK_SECONDS: f64 = 300.0;
pub const CLIENTS: usize = 256;
pub const LOOPBACK_CLIENT: &str = "loopback";
pub const JSON: &str = "application/json; charset=utf-8";
pub const SERVER_VERSION: &str = car_config::names::SLUG;

/// `ROUTES`: every route, the method it takes and whether it changes anything.
pub const ROUTES: [(&str, &str, bool); 7] = [
    ("/", "GET", false),
    ("/status.json", "GET", false),
    ("/metrics", "GET", false),
    ("/pending", "GET", false),
    ("/pause", "POST", true),
    ("/resume-off", "POST", true),
    ("/cancel/", "POST", true),
];

const METHODS: [&str; 9] = [
    "GET", "POST", "HEAD", "PUT", "DELETE", "PATCH", "OPTIONS", "TRACE", "CONNECT",
];

/// `CANCEL.match(path)`: `/cancel/([1-9][0-9]{0,3})\Z`, the number.
pub fn cancel_number(path: &str) -> Option<&str> {
    let digits = path.strip_prefix("/cancel/")?;
    let good = (1..=4).contains(&digits.len())
        && digits.bytes().all(|b| b.is_ascii_digit())
        && !digits.starts_with('0');
    good.then_some(digits)
}

/// `route_of(path)`: the ROUTES key of `path` (its query string never read), or None.
pub fn route_of(path: &str) -> Option<&'static str> {
    let path = path.split('?').next().unwrap_or("");
    let path = path.split('#').next().unwrap_or("");
    if let Some((route, _, _)) = ROUTES
        .iter()
        .find(|(route, _, _)| *route == path && *route != "/cancel/")
    {
        return Some(route);
    }
    cancel_number(path).map(|_| "/cancel/")
}

/// `client_of(address)`: LOOPBACK_CLIENT for this PC's own loopback, else the address as written.
pub fn client_of(address_text: &str) -> String {
    match address::ip(address_text) {
        None => address_text.to_owned(),
        Some(Ip::V4(value)) => {
            if value >> 24 == 127 {
                LOOPBACK_CLIENT.to_owned()
            } else {
                address::ipv4_text(value)
            }
        }
        Some(Ip::V6 { value, scoped }) => {
            if value >> 32 == 0xffff && !scoped {
                let four = value as u32;
                return if four >> 24 == 127 {
                    LOOPBACK_CLIENT.to_owned()
                } else {
                    address::ipv4_text(four)
                };
            }
            if value == 1 {
                return LOOPBACK_CLIENT.to_owned();
            }
            std::net::Ipv6Addr::from(value).to_string()
        }
    }
}

/// `host_allowed(header, port, lan)`.
pub fn host_allowed(header: &str, port: i64, lan: bool) -> bool {
    let suffix = format!(":{port}");
    let Some(name) = header.strip_suffix(&suffix) else {
        return false;
    };
    let name = name.to_lowercase();
    if name == "127.0.0.1" || name == "localhost" {
        return true;
    }
    lan && address::ipv4(&name).is_some()
}

/// `Gate(clock)`: the wrong tokens counted for each client, closed for LOCK_SECONDS after LOCK_AFTER in LOCK_WINDOW.
pub struct Gate {
    clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    clients: Mutex<Vec<(String, Vec<f64>, f64)>>,
}

impl Gate {
    pub fn new(clock: Arc<dyn Fn() -> f64 + Send + Sync>) -> Gate {
        Gate {
            clock,
            clients: Mutex::new(Vec::new()),
        }
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Vec<(String, Vec<f64>, f64)>> {
        self.clients
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `closed(client)`.
    pub fn closed(&self, client: &str) -> bool {
        let now = (self.clock)();
        self.held()
            .iter()
            .any(|(each, _, until)| each == client && now < *until)
    }

    /// `wrong(client)`: one wrong token counted; whether that closed it to it.
    pub fn wrong(&self, client: &str) -> bool {
        let now = (self.clock)();
        let mut clients = self.held();
        let mut found = match clients.iter().position(|(each, _, _)| each == client) {
            Some(at) => clients.remove(at),
            None => (client.to_owned(), Vec::new(), 0.0),
        };
        found
            .1
            .retain(|at| 0.0 <= now - at && now - at < LOCK_WINDOW);
        found.1.push(now);
        let closing = found.1.len() >= LOCK_AFTER;
        if closing {
            found.1.clear();
            found.2 = now + LOCK_SECONDS;
        }
        clients.push(found);
        while clients.len() > CLIENTS {
            match clients
                .iter()
                .position(|(_, _, until)| now >= *until || until.is_nan())
            {
                Some(at) => {
                    clients.remove(at);
                }
                None => {
                    clients.remove(0);
                }
            }
        }
        closing
    }

    /// The clients kept, oldest first, each with its times and when it is closed until (a diff's look).
    pub fn kept(&self) -> Vec<(String, Vec<f64>, f64)> {
        self.held().clone()
    }
}

/// `Service(runtime, port, lan, layer=, secrets=, clock=)`: what a request is answered from.
pub struct Service {
    pub runtime: SharedRuntime,
    pub port: i64,
    pub lan: bool,
    pub layer: Arc<dyn Layer + Send + Sync>,
    pub backend: Arc<dyn Backend>,
    pub clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    /// `page()`: the web view in the process's language (`page.render(CATALOGS.catalog(locale), locale)`).
    pub page: Arc<dyn Fn() -> Result<Vec<u8>, ()> + Send + Sync>,
    /// **Test seam** (seat proxy5b4): what a test patched of the reference module, asked where a request reads it.
    /// None in the product: the module's own DEADLINE, `client_of` and constant-time comparison.
    pub replaced: Option<Arc<dyn Replaced>>,
}

/// **Test seam** (seat proxy5b4; the product sets none): the reference module's names as a test patched them, read
/// where `Handler` reads them - each None where the test left it as it is.
pub trait Replaced: Send + Sync {
    /// `DEADLINE` as the module holds it when a connection is set up (`threading.Timer(DEADLINE, ...)`).
    fn deadline(&self) -> Option<f64>;
    /// `client_of(address)` as the test replaced it (`patch.object(api, "client_of", ...)`).
    fn client_of(&self, address: &str) -> Option<String>;
    /// `host_allowed(header, port, lan)` as the test replaced it; `Err` where its replacement raised (the request is
    /// then left unanswered, as `socketserver` leaves a handler's raise).
    fn host_allowed(&self, header: &str, port: i64, lan: bool) -> Option<Result<bool, ()>>;
    /// `hmac.compare_digest(given, token)` as the test replaced it (a spy that notes what it compared).
    fn compare(&self, given: &[u8], token: &[u8]) -> Option<bool>;
}

impl Service {
    fn token(&self) -> Option<String> {
        let secrets = Secrets::new(self.runtime.registry(), self.backend.clone());
        secrets
            .read(API, &string(remote_layer::TOKEN))
            .ok()
            .flatten()
            .filter(|token| !token.is_empty())
    }

    fn actions_on(&self) -> bool {
        self.runtime
            .states()
            .is_ok_and(|states| states.get(API_ACTIONS) == Some(ArmingState::Armed))
    }

    fn counted(&self, capability: &str, code: &str) -> Result<(), Failed> {
        self.runtime
            .state()
            .counted(&string(capability), &string(code), &Value::Null)
            .map(|_| ())
            .map_err(|error| Failed::Raised(error.class().to_owned()))
    }
}

fn handle(
    service: &Service,
    gate: &Gate,
    reader: &mut BufReader<TcpStream>,
    peer: &str,
) -> Option<(Answer, bool, bool)> {
    let (command, path, version_0_9, headers) = match read_request(reader) {
        Request::Nothing => return None,
        Request::Error {
            status,
            version_0_9,
            head,
        } => {
            return Some((refuse(status, "bad_request", Vec::new()), version_0_9, head));
        }
        Request::Parsed {
            command,
            path,
            version_0_9,
            headers,
        } => (command, path, version_0_9, headers),
    };
    if !METHODS.contains(&command.as_str()) {
        return Some((refuse(501, "bad_request", Vec::new()), version_0_9, false));
    }
    let head = command == "HEAD";
    let done = |answer: Answer| Some((answer, version_0_9, head));
    let client = service
        .replaced
        .as_ref()
        .and_then(|replaced| replaced.client_of(peer))
        .unwrap_or_else(|| client_of(peer));
    if gate.closed(&client) {
        return done(refuse(
            503,
            "locked",
            vec![("Retry-After", format!("{}", LOCK_SECONDS as i64))],
        ));
    }
    let hosts: Vec<&str> = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("Host"))
        .map(|(_, value)| value.as_str())
        .collect();
    let allowed = hosts.len() == 1
        && match service
            .replaced
            .as_ref()
            .and_then(|replaced| replaced.host_allowed(hosts[0], service.port, service.lan))
        {
            Some(Ok(allowed)) => allowed,
            Some(Err(())) => return None,
            None => host_allowed(hosts[0], service.port, service.lan),
        };
    if !allowed {
        return done(refuse(421, "misdirected", Vec::new()));
    }
    let Some(route) = route_of(&path) else {
        return done(refuse(404, "not_found", Vec::new()));
    };
    let (_, method, action) = ROUTES
        .iter()
        .find(|(each, _, _)| *each == route)
        .copied()
        .unwrap_or(("/", "GET", false));
    if command != method {
        return done(refuse(405, "method", vec![("Allow", method.to_owned())]));
    }
    if route == "/" {
        return done(match (service.page)() {
            Ok(page) => Answer {
                status: 200,
                body: page,
                kind: "text/html; charset=utf-8",
                extra: vec![(
                    "Content-Security-Policy",
                    crate::courier::page::CSP.to_owned(),
                )],
            },
            Err(()) => refuse(503, "unavailable", Vec::new()),
        });
    }
    let given = header_get(&headers, "Authorization").unwrap_or("");
    let token = service.token();
    let authorized = match (&token, given.strip_prefix("Bearer ")) {
        (Some(token), Some(offered)) => service
            .replaced
            .as_ref()
            .and_then(|replaced| replaced.compare(offered.as_bytes(), token.as_bytes()))
            .unwrap_or_else(|| same(offered.as_bytes(), token.as_bytes())),
        _ => false,
    };
    if !authorized {
        if given.starts_with("Bearer ") && given.len() > "Bearer ".len() && gate.wrong(&client) {
            let _ = service.counted(API, "locked");
        }
        return done(refuse(
            401,
            "unauthorized",
            vec![("WWW-Authenticate", "Bearer".to_owned())],
        ));
    }
    let mut body = Vec::new();
    if action {
        if !service.actions_on() {
            return done(refuse(403, "not_on", Vec::new()));
        }
        let length = header_get(&headers, "Content-Length").unwrap_or("");
        let length = if length.is_empty() {
            Some(0)
        } else {
            car_machine::pytext::parse_int(length, 10).and_then(|parsed| {
                let magnitude = i64::try_from(parsed.magnitude?).ok()?;
                Some(if parsed.negative {
                    -magnitude
                } else {
                    magnitude
                })
            })
        };
        let Some(length) = length else {
            return done(refuse(400, "length", Vec::new()));
        };
        if !(0..=MAX_BODY).contains(&length) {
            return done(refuse(413, "too_large", Vec::new()));
        }
        if length > 0 {
            let mut taken = Vec::new();
            if reader
                .by_ref()
                .take(length as u64)
                .read_to_end(&mut taken)
                .is_err()
            {
                return None;
            }
            body = taken;
        }
    }
    let answered = (|| -> Result<Answer, Failed> {
        match route {
            "/status.json" => json_answer(&service.layer.status_document((service.clock)())?),
            "/metrics" => {
                let document = service.layer.status_document((service.clock)())?;
                Ok(Answer {
                    status: 200,
                    body: remote_layer::metrics(&document)?.into_bytes(),
                    kind: "text/plain; version=0.0.4; charset=utf-8",
                    extra: Vec::new(),
                })
            }
            "/pending" => json_answer(&remote_layer::pending(service.layer.as_ref())?),
            "/pause" | "/resume-off" => {
                let found = remote_layer::pause(service.layer.as_ref())?;
                service.counted(API_ACTIONS, "paused")?;
                json_answer(&found)
            }
            _ => cancel(service, &path, &body),
        }
    })();
    done(answered.unwrap_or_else(|_| refuse(503, "unavailable", Vec::new())))
}

fn cancel(service: &Service, path: &str, body: &[u8]) -> Result<Answer, Failed> {
    let listed = if body.is_empty() {
        Value::Null
    } else {
        match &crate::courier::feed::loads_bytes(body) {
            Ok(Some(Value::Object(found))) => found.get("snapshot").cloned().unwrap_or(Value::Null),
            Ok(_) => return Ok(refuse(400, "body", Vec::new())),
            Err(()) => return Err(Failed::Raised("RecursionError".into())),
        }
    };
    let number = cancel_number(path.split('?').next().unwrap_or("")).unwrap_or("");
    let alias = Value::from(format!("task {number}"));
    match remote_layer::cancel(service.layer.as_ref(), &alias, &listed) {
        Ok(found) => {
            service.counted(API_ACTIONS, "cancelled")?;
            json_answer(&found)
        }
        Err(Failed::Stale) => {
            service.counted(API_ACTIONS, "list_again")?;
            Ok(refuse(409, "list_again", Vec::new()))
        }
        Err(other) => Err(other),
    }
}

/// One connection, from its setup to its linger: as `Handler` serves it.
fn serve_one(service: &Service, gate: &Gate, stream: TcpStream) {
    let peer = stream
        .peer_addr()
        .map(|address| address.ip().to_string())
        .unwrap_or_default();
    let limit = Some(Duration::from_secs(TIMEOUT));
    let _ = stream.set_read_timeout(limit);
    let _ = stream.set_write_timeout(limit);
    let (cancel, cancelled) = mpsc::channel::<()>();
    let deadline = service
        .replaced
        .as_ref()
        .and_then(|replaced| replaced.deadline())
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .map_or(Duration::from_secs(DEADLINE), Duration::from_secs_f64);
    if let Ok(watched) = stream.try_clone() {
        std::thread::spawn(move || {
            // D15: the timer's thread ends quietly whatever happens in it, as a `threading.Timer` whose call raised
            let _ = car_machine::caught::catch(|| {
                if cancelled.recv_timeout(deadline) == Err(mpsc::RecvTimeoutError::Timeout) {
                    let _ = watched.shutdown(Shutdown::Both);
                }
            });
        });
    }
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        handle(service, gate, &mut reader, &peer)
    }))
    .ok()
    .flatten();
    let mut writer = &stream;
    if let Some((answer, version_0_9, head)) = answer {
        // `send_response`'s Date: `date_time_string()`, `time.time()` when the answer is sent - never the service's
        // clock, and never a reading from before the request was read (REVIEW-adv N4).
        let now = crate::state::session::wall_clock();
        let _ = writer.write_all(&written(&answer, version_0_9, head, now));
        let _ = writer.flush();
    }
    let _ = cancel.send(());
    // _linger: the answer ends, and what the client still sends is read and dropped, bounded both ways.
    let _ = stream.shutdown(Shutdown::Write);
    let end = Instant::now() + Duration::from_secs_f64(LINGER_SECONDS);
    let mut left = LINGER_BYTES;
    let mut buffer = [0u8; 4096];
    while left > 0 {
        let wait = end.saturating_duration_since(Instant::now());
        if wait.is_zero() || stream.set_read_timeout(Some(wait)).is_err() {
            break;
        }
        match reader.get_mut().read(&mut buffer[..left.min(4096)]) {
            Ok(0) | Err(_) => break,
            Ok(got) => left -= got.min(left),
        }
    }
}

/// One of the [`THREADS`] request slots, held by a request's thread and freed when it is dropped - however that thread
/// ends (`process_request_thread`'s `finally: self._slots.release()`).
struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// `serve_forever`: `once` (one look for a connection, and its hand-over) until `stop`. A panic costs only what `once`
/// was doing - the connection it held is dropped, so closed - never the server (D15: `_handle_request_noblock` hands a
/// request's raise to `handle_error` and goes on).
fn serve_until(stop: &AtomicBool, mut once: impl FnMut()) {
    while !stop.load(Ordering::SeqCst) {
        let _ = car_machine::caught::catch(&mut once);
    }
}

/// `Running`: a server serving on its own thread, until `close`.
pub struct Running {
    pub port: i64,
    pub addresses: Vec<String>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Served for Running {
    fn addresses(&self) -> Vec<String> {
        self.addresses.clone()
    }

    fn close(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            // waited for outside the runtime's Gil (seat advgil): a request still served may need it to end
            car_adv_machine::outside_the_gil(move || {
                let until = Instant::now() + Duration::from_secs(2);
                while !thread.is_finished() && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(10));
                }
                if thread.is_finished() {
                    let _ = thread.join();
                }
            });
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// `lan_addresses()`: this PC's own IPv4 addresses on its networks as Windows resolves its own name (no request leaves
/// the PC), loopback, link-local, multicast and unspecified ones left out, at most four. The name is
/// `socket.gethostname()`'s - the DNS host name, never `%COMPUTERNAME%` (REVIEW-adv N3) - and the lookup
/// `getaddrinfo(name, None, AF_INET)`'s, in Windows' order.
pub fn lan_addresses() -> Vec<String> {
    lan_addresses_with(car_platform::network::host_name(), &|name| {
        // getaddrinfo with the GIL let go, as socket.getaddrinfo runs it (seat advgil)
        car_adv_machine::outside_the_gil(|| car_platform::network::ipv4_addresses(name))
    })
}

/// [`lan_addresses`] of `name` (`socket.gethostname()`'s; None where it raised) through `lookup` (getaddrinfo's: the
/// IPv4 addresses of the name it is handed, None where it fails) - a **test seam** (seat advhost), the product's
/// `lookup` being Windows'. The name is handed over as `getaddrinfo` hands it, encoded with the `idna` codec
/// ([`super::idna::encode`]); a name the codec refuses is never looked up (the reference's UnicodeError: no addresses).
pub fn lan_addresses_with(
    name: Option<String>,
    lookup: &dyn Fn(&str) -> Option<Vec<[u8; 4]>>,
) -> Vec<String> {
    let Some(name) = name else {
        return Vec::new();
    };
    let Some(encoded) = super::idna::encode(&name) else {
        return Vec::new();
    };
    let Some(found) = lookup(&encoded) else {
        return Vec::new();
    };
    let mut kept: Vec<String> = Vec::new();
    for each in found {
        let four = std::net::Ipv4Addr::from(each);
        if four.is_loopback()
            || four.is_link_local()
            || four.is_unspecified()
            || four.is_multicast()
        {
            continue;
        }
        let text = four.to_string();
        if !kept.contains(&text) {
            kept.push(text);
        }
    }
    kept.truncate(4);
    kept
}

/// `bind_address(lan)`.
pub fn bind_address(lan: bool) -> [u8; 4] {
    if lan { EVERYWHERE } else { LOOPBACK }
}

/// `start(runtime, port, lan, service=, clock=)` with the address it binds given (`bind_address(lan)` in the product;
/// a test's 127.0.0.1 always): the server started on `port` (0 for any free one), or the error where it is taken.
pub fn start_on(mut service: Service, bind: [u8; 4], port: i64) -> std::io::Result<Running> {
    let listener: TcpListener = car_platform::winhttp::exclusive_listener(
        bind,
        u16::try_from(port).unwrap_or(0),
        THREADS as i32,
    )?;
    let bound = i64::from(listener.local_addr()?.port());
    if port == 0 {
        service.port = bound;
    }
    listener.set_nonblocking(true)?;
    let gate = Arc::new(Gate::new(service.clock.clone()));
    let service = Arc::new(service);
    let stop = Arc::new(AtomicBool::new(false));
    let slots = Arc::new(AtomicUsize::new(0));
    let watched = stop.clone();
    let thread = car_machine::stack::try_spawn_deep("local-api", move || {
        serve_until(&watched, || match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                if slots.fetch_add(1, Ordering::SeqCst) >= THREADS {
                    slots.fetch_sub(1, Ordering::SeqCst);
                    let _ = stream.shutdown(Shutdown::Write);
                    return;
                }
                let slot = Slot(slots.clone());
                let (service, gate) = (service.clone(), gate.clone());
                // named, so a harness can tell the request's thread from its own (seat proxy5b4); on the deep stack,
                // as every thread that can hold a parsed document; a request no thread could be had for frees its
                // slot (the closure, and the slot with it, is dropped)
                let _ = car_machine::stack::try_spawn_deep("local-api-request", move || {
                    let closing = stream.try_clone().ok();
                    // `process_request_thread`: a handler's raise goes to `handle_error`, which logs nothing, and
                    // `shutdown_request` ends the connection (D15)
                    if car_machine::caught::catch(|| serve_one(&service, &gate, stream)).is_err()
                        && let Some(closing) = closing
                    {
                        let _ = closing.shutdown(Shutdown::Both);
                    }
                    drop(slot);
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        });
    })?;
    Ok(Running {
        port: bound,
        // the reference's `start`: the addresses where it binds every network (its `lan`), whatever the service says
        addresses: if bind == EVERYWHERE {
            lan_addresses()
        } else {
            Vec::new()
        },
        stop,
        thread: Some(thread),
    })
}

/// `start(runtime, port, lan)`: as the product starts it.
pub fn start(service: Service, port: i64) -> std::io::Result<Running> {
    let bind = bind_address(service.lan);
    start_on(service, bind, port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_in_one_look_for_a_connection_never_ends_the_server() {
        let stop = AtomicBool::new(false);
        let mut looks = 0;
        serve_until(&stop, || {
            looks += 1;
            if looks == 1 {
                panic!("one connection's panic");
            }
            if looks == 3 {
                stop.store(true, Ordering::SeqCst);
            }
        });
        assert_eq!(looks, 3);
    }
}
