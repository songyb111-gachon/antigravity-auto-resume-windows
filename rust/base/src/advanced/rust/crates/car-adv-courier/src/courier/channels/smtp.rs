//! `smtplib.SMTP` / `SMTP_SSL` as `channels.mail` drives them: connect (and, on 465, TLS from the start), read the
//! greeting, EHLO (HELO where it is refused), STARTTLS on 587, sign in by the best of CRAM-MD5, PLAIN and LOGIN the
//! server offers, send the one message (MAIL, RCPT, DATA with its periods doubled), QUIT. Every command and reply as
//! smtplib writes and reads it; every failure the exception smtplib raises ([`Error`]).
//!
//! [`Wire`] is the socket and its TLS (`socket.create_connection` and `context.wrap_socket`, the system's Schannel
//! through car-platform `tls`, the name checked); a test's wire reaches a loopback server of its own.

#![allow(clippy::result_unit_err, clippy::result_large_err)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use super::mime;

const MAXLINE: usize = 8192;
const MAXCHALLENGE: u32 = 5;

/// A stream a session reads and writes.
pub trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

/// How a TLS handshake failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handshake {
    /// `ssl.SSLError` / `CertificateError`.
    Tls,
    /// The socket failed under it (`OSError`).
    Io,
}

/// The socket and its TLS, as smtplib makes them.
pub trait Wire: Send + Sync {
    /// `socket.create_connection((host, port), timeout)`.
    fn connect(&self, host: &str, port: u16, timeout: i64) -> std::io::Result<Box<dyn Stream>>;
    /// `context.wrap_socket(stream, server_hostname=host)`.
    fn secure(&self, stream: Box<dyn Stream>, host: &str) -> Result<Box<dyn Stream>, Handshake>;
    /// `socket.getfqdn()` as smtplib names this PC to the server (EHLO's argument).
    fn local_hostname(&self) -> String;
}

/// What smtplib raises.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// `SMTPNotSupportedError`.
    NotSupported,
    /// `SMTPAuthenticationError(code)`.
    Authentication(i64),
    /// `SMTPResponseException(code)` and its kin (`SMTPConnectError`, `SMTPHeloError`, `SMTPSenderRefused`,
    /// `SMTPDataError`).
    Response(i64),
    /// `SMTPRecipientsRefused`.
    Recipients,
    /// `ssl.SSLError`.
    Tls,
    /// `SMTPServerDisconnected` or a plain `SMTPException`.
    Smtp,
    /// `OSError` / `socket.timeout`.
    Os,
    /// `binascii.Error`, a ValueError, out of a challenge that is not base64.
    Value,
}

/// One session.
pub struct Session {
    stream: BufReader<Box<dyn Stream>>,
    local_hostname: String,
    esmtp: Option<Vec<(String, String)>>,
    helo_done: bool,
    challenges: u32,
}

impl Session {
    fn send(&mut self, data: &[u8]) -> Result<(), Error> {
        self.stream
            .get_mut()
            .write_all(data)
            .and_then(|()| self.stream.get_mut().flush())
            .map_err(|_| Error::Smtp)
    }

    fn putcmd(&mut self, command: &str, args: &str) -> Result<(), Error> {
        let line = if args.is_empty() {
            command.to_owned()
        } else {
            format!("{command} {args}")
        };
        if line.contains(['\r', '\n']) {
            return Err(Error::Value);
        }
        self.send(format!("{line}\r\n").as_bytes())
    }

    /// `getreply()`: the code (-1 where it is not one) and the reply's lines joined by `\n`.
    fn getreply(&mut self) -> Result<(i64, Vec<u8>), Error> {
        let mut lines: Vec<Vec<u8>> = Vec::new();
        loop {
            let mut line = Vec::new();
            let read = (&mut self.stream)
                .take((MAXLINE + 1) as u64)
                .read_until(b'\n', &mut line);
            match read {
                Err(_) => return Err(Error::Smtp),
                Ok(0) => return Err(Error::Smtp),
                Ok(_) => {}
            }
            if line.len() > MAXLINE {
                return Err(Error::Response(500));
            }
            let text = if line.len() > 4 { &line[4..] } else { &[][..] };
            let trimmed: &[u8] = {
                let start = text
                    .iter()
                    .position(|b| !b" \t\r\n".contains(b))
                    .unwrap_or(text.len());
                let end = text
                    .iter()
                    .rposition(|b| !b" \t\r\n".contains(b))
                    .map_or(start, |at| at + 1);
                &text[start..end.max(start)]
            };
            lines.push(trimmed.to_vec());
            let code = &line[..line.len().min(3)];
            let errcode = parse_code(code);
            match errcode {
                None => return Ok((-1, lines.join(&b"\n"[..]))),
                Some(found) => {
                    if line.get(3) != Some(&b'-') {
                        return Ok((found, lines.join(&b"\n"[..])));
                    }
                }
            }
        }
    }

    fn docmd(&mut self, command: &str, args: &str) -> Result<(i64, Vec<u8>), Error> {
        self.putcmd(command, args)?;
        self.getreply()
    }

    fn ehlo(&mut self) -> Result<i64, Error> {
        self.esmtp = None;
        let name = self.local_hostname.clone();
        self.putcmd("ehlo", &name)?;
        let (code, message) = self.getreply()?;
        if code == -1 && message.is_empty() {
            return Err(Error::Smtp);
        }
        if code != 250 {
            return Ok(code);
        }
        let text: String = message.iter().map(|b| *b as char).collect();
        let mut features: Vec<(String, String)> = Vec::new();
        let mut put = |name: String, value: String, append: bool| {
            if let Some(found) = features.iter_mut().find(|(each, _)| *each == name) {
                if append {
                    found.1.push(' ');
                    found.1.push_str(&value);
                } else {
                    found.1 = value;
                }
            } else if append {
                features.push((name, format!(" {value}")));
            } else {
                features.push((name, value));
            }
        };
        for each in text.split('\n').skip(1) {
            // OLDSTYLE_AUTH: `auth=(.*)`, any case.
            if let Some((head, value)) = each.split_at_checked(5)
                && head.eq_ignore_ascii_case("auth=")
            {
                put("auth".into(), value.to_owned(), true);
                continue;
            }
            // `(?P<feature>[A-Za-z0-9][A-Za-z0-9\-]*) ?`
            let bytes = each.as_bytes();
            if bytes.first().is_some_and(u8::is_ascii_alphanumeric) {
                let end = bytes
                    .iter()
                    .position(|b| !(b.is_ascii_alphanumeric() || *b == b'-'))
                    .unwrap_or(bytes.len());
                let feature = each[..end].to_ascii_lowercase();
                let params = py_strip(&each[end..]).to_owned();
                let append = feature == "auth";
                put(feature, params, append);
            }
        }
        self.esmtp = Some(features);
        Ok(code)
    }

    fn has(&self, name: &str) -> Option<&str> {
        self.esmtp
            .as_ref()?
            .iter()
            .find(|(each, _)| each == name)
            .map(|(_, value)| value.as_str())
    }

    /// `ehlo_or_helo_if_needed()`.
    fn hello(&mut self) -> Result<(), Error> {
        if self.helo_done || self.esmtp.is_some() {
            return Ok(());
        }
        let code = self.ehlo()?;
        if !(200..=299).contains(&code) {
            let name = self.local_hostname.clone();
            let (code, _) = self.docmd("helo", &name)?;
            if !(200..=299).contains(&code) {
                return Err(Error::Response(code));
            }
            self.helo_done = true;
        }
        Ok(())
    }

    fn reset_hello(&mut self) {
        self.esmtp = None;
        self.helo_done = false;
    }

    /// `starttls(context)`.
    pub fn starttls(
        self,
        wire: &dyn Wire,
        host: &str,
    ) -> Result<Session, (Error, Option<Session>)> {
        let mut session = self;
        if let Err(error) = session.hello() {
            return Err((error, Some(session)));
        }
        if session.has("starttls").is_none() {
            return Err((Error::NotSupported, Some(session)));
        }
        let (code, _) = match session.docmd("STARTTLS", "") {
            Ok(found) => found,
            Err(error) => return Err((error, Some(session))),
        };
        if code != 220 {
            return Err((Error::Response(code), Some(session)));
        }
        let stream = session.stream.into_inner();
        match wire.secure(stream, host) {
            Ok(stream) => Ok(Session {
                stream: BufReader::new(stream),
                local_hostname: session.local_hostname,
                esmtp: None,
                helo_done: false,
                challenges: 0,
            }),
            Err(Handshake::Tls) => Err((Error::Tls, None)),
            Err(Handshake::Io) => Err((Error::Os, None)),
        }
    }

    fn auth(
        &mut self,
        mechanism: &str,
        user: &str,
        password: &str,
    ) -> Result<(i64, Vec<u8>), Error> {
        let initial = match mechanism {
            "PLAIN" => Some(format!("\0{user}\0{password}")),
            "LOGIN" => Some(user.to_owned()),
            _ => None,
        };
        let (mut code, mut reply) = match initial {
            Some(initial) => {
                let response = mime::b2a_base64(initial.as_bytes(), false);
                let found = self.docmd("AUTH", &format!("{mechanism} {response}"))?;
                self.challenges = 1;
                found
            }
            None => {
                let found = self.docmd("AUTH", mechanism)?;
                self.challenges = 0;
                found
            }
        };
        while code == 334 {
            self.challenges += 1;
            let challenge = mime::a2b_base64(&reply).map_err(|()| Error::Value)?;
            let answer = match mechanism {
                "CRAM-MD5" => format!(
                    "{user} {}",
                    mime::hmac_md5_hex(password.as_bytes(), &challenge)
                ),
                "PLAIN" => format!("\0{user}\0{password}"),
                _ => {
                    if self.challenges < 2 {
                        user.to_owned()
                    } else {
                        password.to_owned()
                    }
                }
            };
            let response = mime::b2a_base64(answer.as_bytes(), false);
            (code, reply) = self.docmd(&response, "")?;
            if self.challenges > MAXCHALLENGE {
                return Err(Error::Smtp);
            }
        }
        if code == 235 || code == 503 {
            return Ok((code, reply));
        }
        Err(Error::Authentication(code))
    }

    /// `login(user, password)`.
    pub fn login(&mut self, user: &str, password: &str) -> Result<(), Error> {
        self.hello()?;
        let Some(advertised) = self.has("auth").map(str::to_owned) else {
            return Err(Error::NotSupported);
        };
        let advertised: Vec<&str> = advertised.split_whitespace().collect();
        let methods: Vec<&str> = ["CRAM-MD5", "PLAIN", "LOGIN"]
            .into_iter()
            .filter(|method| advertised.contains(method))
            .collect();
        if methods.is_empty() {
            return Err(Error::Smtp);
        }
        let mut last = Error::Smtp;
        for method in methods {
            match self.auth(method, user, password) {
                Ok(_) => return Ok(()),
                Err(Error::Authentication(code)) => last = Error::Authentication(code),
                Err(other) => return Err(other),
            }
        }
        Err(last)
    }

    /// `send_message(message)` with its sender and one recipient: MAIL (SIZE where it is offered), RCPT, DATA.
    pub fn send_message(&mut self, from: &str, to: &str, message: &[u8]) -> Result<(), Error> {
        self.hello()?;
        let mut options = String::new();
        if self.esmtp.is_some() && self.has("size").is_some() {
            options = format!(" size={}", message.len());
        }
        let (code, _) = self.docmd("mail", &format!("from:<{from}>{options}"))?;
        if code != 250 {
            if code != 421 {
                let _ = self.docmd("rset", "");
            }
            return Err(Error::Response(code));
        }
        let (code, _) = self.docmd("rcpt", &format!("to:<{to}>"))?;
        if code != 250 && code != 251 {
            if code != 421 {
                let _ = self.docmd("rset", "");
            }
            return Err(Error::Recipients);
        }
        let (code, _) = self.docmd("data", "")?;
        if code != 354 {
            return Err(Error::Response(code));
        }
        let mut quoted = quote_periods(message);
        if !quoted.ends_with(b"\r\n") {
            quoted.extend_from_slice(b"\r\n");
        }
        quoted.extend_from_slice(b".\r\n");
        self.send(&quoted)?;
        let (code, _) = self.getreply()?;
        if code != 250 {
            if code != 421 {
                let _ = self.docmd("rset", "");
            }
            return Err(Error::Response(code));
        }
        Ok(())
    }

    /// `quit()`.
    pub fn quit(mut self) {
        let _ = self.docmd("quit", "");
        self.reset_hello();
    }
}

/// `int(code)` of a reply's first three bytes (bytes: ASCII white space around it, an underscore between digits).
fn parse_code(code: &[u8]) -> Option<i64> {
    if !code.is_ascii() {
        return None;
    }
    let text = std::str::from_utf8(code).ok()?;
    let parsed = car_machine::pytext::parse_int(text, 10)?;
    let magnitude = i64::try_from(parsed.magnitude?).ok()?;
    Some(if parsed.negative {
        -magnitude
    } else {
        magnitude
    })
}

fn py_strip(text: &str) -> &str {
    car_machine::pytext::strip(text)
}

/// `_quote_periods`: every line that starts with a period has it doubled.
fn quote_periods(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 8);
    let mut at_line_start = true;
    for &b in data {
        if at_line_start && b == b'.' {
            out.push(b'.');
        }
        out.push(b);
        at_line_start = b == b'\n';
    }
    out
}

/// `SMTP(host, port, timeout)` or `SMTP_SSL(host, port, timeout, context)`: connected, greeted (220).
pub fn open(
    wire: &dyn Wire,
    host: &str,
    port: u16,
    timeout: i64,
    ssl: bool,
) -> Result<Session, Error> {
    let stream = wire.connect(host, port, timeout).map_err(|_| Error::Os)?;
    let stream = if ssl {
        wire.secure(stream, host).map_err(|failed| match failed {
            Handshake::Tls => Error::Tls,
            Handshake::Io => Error::Os,
        })?
    } else {
        stream
    };
    let mut session = Session {
        stream: BufReader::new(stream),
        local_hostname: String::new(),
        esmtp: None,
        helo_done: false,
        challenges: 0,
    };
    let (code, _) = session.getreply()?;
    if code != 220 {
        return Err(Error::Response(code));
    }
    // smtplib's `__init__` names this PC (`socket.getfqdn()`) after `connect` read the 220, never before it: a banner
    // that never ends, or one that refuses, asks no name (seat proxy5b3)
    session.local_hostname = wire.local_hostname();
    Ok(session)
}

// ------------------------------------------------------------------------------------------ smtplib's objects
/// smtplib's `SMTP` / `SMTP_SSL` object as `channels.mail` drives it: STARTTLS, the sign-in, the one message, QUIT.
pub trait Client {
    /// `server.starttls(context=context)`.
    fn starttls(&mut self) -> Result<(), Error>;
    /// `server.login(user, password)`.
    fn login(&mut self, user: &str, password: &str) -> Result<(), Error>;
    /// `server.send_message(message)`: the message flattened (`mime::flatten`), from and to its own.
    fn send_message(&mut self, from: &str, to: &str, message: &[u8]) -> Result<(), Error>;
    /// `server.quit()`, whatever it raises swallowed.
    fn quit(self: Box<Self>);
}

/// `factory.SMTP(host, port, timeout=)` / `factory.SMTP_SSL(host, port, timeout=, context=)`: `mail`'s `smtp=`.
pub trait Factory {
    fn open<'a>(
        &'a self,
        host: &str,
        port: u16,
        timeout: i64,
        ssl: bool,
    ) -> Result<Box<dyn Client + 'a>, Error>;
}

/// The byte session over a wire: smtplib's own objects (`_Clocked`'s), as `mail` makes them by default.
pub struct OnWire<'a> {
    pub wire: &'a dyn Wire,
}

struct WireClient<'a> {
    wire: &'a dyn Wire,
    host: String,
    session: Option<Session>,
}

impl Factory for OnWire<'_> {
    fn open<'a>(
        &'a self,
        host: &str,
        port: u16,
        timeout: i64,
        ssl: bool,
    ) -> Result<Box<dyn Client + 'a>, Error> {
        let session = open(self.wire, host, port, timeout, ssl)?;
        Ok(Box::new(WireClient {
            wire: self.wire,
            host: host.to_owned(),
            session: Some(session),
        }))
    }
}

impl Client for WireClient<'_> {
    fn starttls(&mut self) -> Result<(), Error> {
        let Some(session) = self.session.take() else {
            return Err(Error::Smtp);
        };
        match session.starttls(self.wire, &self.host) {
            Ok(session) => {
                self.session = Some(session);
                Ok(())
            }
            // a failed handshake leaves no session to QUIT (smtplib's socket went with it)
            Err((error, back)) => {
                self.session = back;
                Err(error)
            }
        }
    }

    fn login(&mut self, user: &str, password: &str) -> Result<(), Error> {
        self.session
            .as_mut()
            .ok_or(Error::Smtp)?
            .login(user, password)
    }

    fn send_message(&mut self, from: &str, to: &str, message: &[u8]) -> Result<(), Error> {
        self.session
            .as_mut()
            .ok_or(Error::Smtp)?
            .send_message(from, to, message)
    }

    fn quit(self: Box<Self>) {
        if let Some(session) = self.session {
            session.quit();
        }
    }
}

thread_local! {
    /// A test's smtplib stand-in for the calls on this thread (`replaced`); the product installs none.
    static REPLACED: std::cell::RefCell<Option<std::rc::Rc<dyn Factory>>> = const { std::cell::RefCell::new(None) };
}

/// Test seam (the product installs none): `body` run with `factory` as `mail`'s smtplib - a test's `smtp=` stand-in,
/// asked at the session's level (connect, STARTTLS, sign-in, the message, QUIT) in place of the wire's byte session.
pub fn replaced<R>(factory: std::rc::Rc<dyn Factory>, body: impl FnOnce() -> R) -> R {
    struct Restore(Option<std::rc::Rc<dyn Factory>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let before = self.0.take();
            REPLACED.with(|held| *held.borrow_mut() = before);
        }
    }
    let _restore = Restore(REPLACED.with(|held| held.borrow_mut().replace(factory)));
    body()
}

/// The stand-in `replaced` holds on this thread, if any.
pub fn stand_in() -> Option<std::rc::Rc<dyn Factory>> {
    REPLACED.with(|held| held.borrow().clone())
}

// ------------------------------------------------------------------------------------------ the system's wire
/// A TCP wire: every socket held by the time in all (`http._Whole(MAIL_SECONDS)`: when it is up, a read or a write
/// waiting returns at once and every later one fails - the send ends as "timeout"), TLS by Schannel - or, for a test's
/// loopback server, every connection made to `loopback` whatever the host, and no TLS (`plain`).
///
/// The time in all is the stream's own deadline ([`Timed`]): each read and write waits at most what is left of it. Not
/// a timer that shuts the socket from another thread: on Windows that shutdown waits for the read in progress (seat
/// proxy5b, measured: a timer that woke at 1.0 s returned from `shutdown` at 21 s), so a server that trickled a reply
/// held the session for as long as it went on - where the reference closes the handle (A7) and the read returns at once.
pub struct TcpWire {
    pub local_hostname: String,
    /// A test's own server: every connection goes to 127.0.0.1 at this port, and nothing is encrypted.
    pub loopback: Option<u16>,
    deadline: Instant,
}

impl TcpWire {
    /// A wire whose sockets are all cut `whole` from now (the reference's clock starts as `mail` begins).
    pub fn new(local_hostname: String, loopback: Option<u16>, whole: Duration) -> TcpWire {
        let now = Instant::now();
        TcpWire {
            local_hostname,
            loopback,
            deadline: now
                .checked_add(whole)
                .unwrap_or(now + Duration::from_secs(86_400 * 365)),
        }
    }
}

/// A connection under the time in all: each operation waits at most its own timeout (`limit`, smtplib's) and at most
/// what is left until `deadline`; once that has come, every one fails as a closed socket does.
pub struct Timed {
    stream: TcpStream,
    limit: Duration,
    deadline: Instant,
}

impl Timed {
    fn left(&self) -> std::io::Result<Duration> {
        Ok(left_until(self.deadline)?.min(self.limit))
    }
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let wait = self.left()?;
        self.stream.set_read_timeout(Some(wait))?;
        self.stream.read(buf)
    }
}

impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let wait = self.left()?;
        self.stream.set_write_timeout(Some(wait))?;
        self.stream.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}

/// What is left until `deadline`, or a timeout's error once it has come.
fn left_until(deadline: Instant) -> std::io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "the time in all is up",
        ));
    }
    Ok(left)
}

/// A host's addresses, asked on a thread of its own: Windows' resolver takes no time limit, and one that does not answer
/// is left behind at `deadline` - the courier's process ends soon after.
fn resolved(
    deadline: Instant,
    ask: impl FnOnce() -> std::io::Result<Vec<std::net::SocketAddr>> + Send + 'static,
) -> std::io::Result<Vec<std::net::SocketAddr>> {
    let (told, answer) = std::sync::mpsc::channel();
    std::thread::Builder::new().spawn(move || {
        // D15: a panic ends this thread alone; nothing told is read as no answer
        let _ = car_machine::caught::catch(|| told.send(ask()));
    })?;
    answer
        .recv_timeout(left_until(deadline)?)
        .unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into()))
}

/// The first of `addresses` that answers, each given at most `limit` and all together no more than is left until
/// `deadline`: a name with many dead addresses does not hold the outbox for each in turn.
fn first_connected<T>(
    addresses: &[std::net::SocketAddr],
    limit: Duration,
    deadline: Instant,
    connect: &dyn Fn(&std::net::SocketAddr, Duration) -> std::io::Result<T>,
) -> std::io::Result<T> {
    let mut last = std::io::Error::other("no address");
    for address in addresses {
        match connect(address, left_until(deadline)?.min(limit)) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = error,
        }
    }
    Err(last)
}

impl Wire for TcpWire {
    fn connect(&self, host: &str, port: u16, timeout: i64) -> std::io::Result<Box<dyn Stream>> {
        let limit = Duration::from_secs(timeout.max(1) as u64);
        let stream = match self.loopback {
            Some(port) => TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), limit)?,
            None => {
                let asked = (host.to_owned(), port);
                let addresses = resolved(self.deadline, move || {
                    std::net::ToSocketAddrs::to_socket_addrs(&asked).map(Iterator::collect)
                })?;
                first_connected(
                    &addresses,
                    limit,
                    self.deadline,
                    &TcpStream::connect_timeout,
                )?
            }
        };
        Ok(Box::new(Timed {
            stream,
            limit,
            deadline: self.deadline,
        }))
    }

    fn secure(&self, stream: Box<dyn Stream>, host: &str) -> Result<Box<dyn Stream>, Handshake> {
        if self.loopback.is_some() {
            return Ok(stream);
        }
        match car_platform::tls::client(stream, host) {
            Ok(session) => Ok(Box::new(session)),
            Err(car_platform::tls::Error::Tls(_)) => Err(Handshake::Tls),
            Err(car_platform::tls::Error::Io(_)) => Err(Handshake::Io),
        }
    }

    fn local_hostname(&self) -> String {
        self.local_hostname.clone()
    }
}

#[cfg(test)]
mod tests;
