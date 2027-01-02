//! A single owner serializes bridge serve. Pipe readers only deliver events.
//! One-shot work never holds the pipe or waits on a UI callback.
use car_machine::json::{self, Options, Value};
use car_surface::wire::{Envelope, Refusal, Reply};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

mod process;
mod reply;
use reply::document;
pub use reply::envelope;
mod refresh;
pub use process::Process;
#[cfg(test)]
mod tests;

const REPLY: u64 = 30_000;
const WAIT: u64 = REPLY + 60_000;
const SILENT: u64 = 300_000;
const RETRY: u64 = 300_000;
const FAILURES: u8 = 3;

pub const ACTIONS: &[&str] = &[
    "cancel",
    "cancel-all",
    "cancel-thread",
    "clear-history",
    "compat-import",
    "conversation-message",
    "demo",
    "diagnostics",
    "enabled",
    "failure-seen",
    "home-dismiss",
    "interruption-recovery",
    "once-words",
    "postpone",
    "power-arm",
    "power-disarm",
    "project-rule",
    "release-hold",
    "rescan",
    "reset-budget",
    "retry-now",
    "start-watcher",
    "startup",
    "stop-watcher",
    "thread-enabled",
    "thread-tier",
    "unpostpone",
    "update",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NoAnswer,
    Closed,
    Start,
    Lost,
    Unreadable,
    Timeout,
    Fault,
}
pub type Answer = Result<Reply, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Once,
    Edition { action: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub command: String,
    pub argument: String,
    pub mode: Mode,
}

impl Call {
    pub fn read(command: &str) -> Self {
        Self {
            command: command.into(),
            // Request authoritative editor reads and the displayed failure time on
            // both the persistent pipe and a single-command retry.
            argument: match command {
                "settings" | "dashboard" | "status" => r#"{"editing":true}"#.into(),
                _ => String::new(),
            },
            mode: Mode::Normal,
        }
    }
    fn acts(&self) -> bool {
        ACTIONS.contains(&self.command.as_str())
            || matches!(self.mode, Mode::Edition { action: true })
    }
    fn line(&self, id: u32) -> Result<String, Error> {
        let name = json::to_string(&Value::from(self.command.as_str()), &Options::wire())
            .map_err(|_| Error::Unreadable)?;
        let mut line = format!("{{\"id\":{id},\"command\":{name}");
        if !self.argument.is_empty() {
            // Raw JSON as in WriteRequest. Never let a second line become a request.
            if self.argument.contains(['\r', '\n']) || json::from_str(&self.argument).is_err() {
                return Err(Error::Unreadable);
            }
            line.push_str(",\"argument\":");
            line.push_str(&self.argument);
        }
        line.push_str("}\n");
        Ok(line)
    }
}

type Done = Box<dyn FnOnce(Answer) + Send>;
struct Waiting {
    call: Call,
    done: Done,
    waited: u64,
}
impl Waiting {
    fn finish(self, answer: Answer) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.done)(answer)));
    }
    fn missed(self, why: Error) {
        if matches!(self.call.mode, Mode::Edition { .. }) && why != Error::Closed {
            self.finish(Ok(Reply::Refused(Refusal {
                error: "the connection to the local service is being restored".into(),
                error_code: "reconnecting".into(),
            })))
        } else {
            self.finish(Err(why))
        }
    }
}

enum Event {
    Ask(Waiting),
    Heard(u64, Result<String, Error>),
    Stop,
}

/// A reader from a replaced process cannot answer a later question.
#[derive(Clone)]
pub struct Lines {
    epoch: u64,
    tx: mpsc::Sender<Event>,
}
impl Lines {
    pub fn post(&self, line: Result<String, Error>) -> bool {
        self.tx.send(Event::Heard(self.epoch, line)).is_ok()
    }
}

pub trait Transport: Send + 'static {
    fn open(&mut self, lines: Lines) -> Result<(), Error>;
    fn write(&mut self, line: String) -> Result<(), Error>;
    fn sent(&self) -> bool {
        true
    }
    fn close(&mut self, busy: bool);
    fn once(&mut self, call: Call, limit: Duration, stop: Arc<AtomicBool>, done: Done);
    /// What became of the helper: `command` is the bridge's own word, None between two requests. Nothing it was given.
    fn note(&mut self, _command: Option<&str>, _what: &str, _ms: Option<u64>) {}
}

struct Pending {
    id: u32,
    call: Call,
    asked: u64,
    after: u64,
    waiting: Option<Waiting>,
}
struct Owner<T> {
    refresh: refresh::Reader,
    io: T,
    epoch: u64,
    open: bool,
    next: u32,
    actions: u64,
    failures: u8,
    gave_up: u64,
    pending: Option<Pending>,
    queue: VecDeque<Waiting>,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<Event>,
}

impl<T: Transport> Owner<T> {
    fn new(io: T, tx: mpsc::Sender<Event>, stop: Arc<AtomicBool>) -> Self {
        Self {
            refresh: refresh::Reader::default(),
            io,
            epoch: 0,
            open: false,
            next: 0,
            actions: 0,
            failures: 0,
            gave_up: 0,
            pending: None,
            queue: VecDeque::new(),
            stop,
            tx,
        }
    }
    fn run(mut self, rx: mpsc::Receiver<Event>) {
        let clock = Instant::now();
        let mut last = 0;
        while !self.stop.load(Ordering::Acquire) {
            let event = if self.pending.is_some() {
                rx.recv_timeout(Duration::from_secs(1)).ok()
            } else {
                rx.recv().ok()
            };
            let now = clock.elapsed().as_millis() as u64;
            if matches!(event, Some(Event::Stop)) || self.stop.load(Ordering::Acquire) {
                if let Some(Event::Ask(w)) = event {
                    self.queue.push_back(w);
                }
                break;
            }
            self.step(now, (now - last).min(1000), event);
            last = now;
        }
        for event in rx.try_iter() {
            if let Event::Ask(w) = event {
                self.queue.push_back(w)
            }
        }
        self.io.close(self.pending.is_some());
        if let Some(w) = self.pending.take().and_then(|p| p.waiting) {
            w.missed(Error::Closed)
        }
        for w in self.queue.drain(..) {
            w.missed(Error::Closed)
        }
    }

    // 'slept' is capped at the polling slice. A suspended PC cannot exhaust
    // a caller's wait in a single tick. Age still includes the whole sleep.
    fn step(&mut self, now: u64, slept: u64, event: Option<Event>) {
        for w in &mut self.queue {
            w.waited += slept
        }
        if let Some(p) = &mut self.pending
            && let Some(w) = &mut p.waiting
        {
            w.waited += slept
        }
        match event {
            Some(Event::Heard(epoch, line)) if self.open && epoch == self.epoch => {
                self.hear(now, line)
            }
            Some(Event::Ask(w)) => self.queue.push_back(w),
            _ => {}
        }
        if let Some(p) = &mut self.pending {
            let age = now - p.asked;
            let waited = p
                .waiting
                .as_ref()
                .or(self.queue.front())
                .map_or(0, |w| w.waited);
            if age >= SILENT && waited >= REPLY {
                let p = self.pending.take().unwrap();
                self.io
                    .note(Some(&p.call.command), "was replaced: timeout", Some(age));
                self.replace();
                if let Some(w) = p.waiting {
                    w.missed(reply::after_send(
                        Error::Timeout,
                        self.io.sent() && p.call.acts(),
                    ))
                }
            } else if waited >= WAIT
                && let Some(w) = p.waiting.take()
            {
                self.io
                    .note(Some(&p.call.command), "is late and was kept", Some(age));
                w.missed(reply::after_send(
                    Error::Timeout,
                    self.io.sent() && p.call.acts(),
                ))
            }
        }
        for _ in 0..self.queue.len() {
            let mut w = self.queue.pop_front().unwrap();
            if w.call.mode == Mode::Once {
                self.once(w, 180);
                continue;
            }
            if self.failures >= FAILURES {
                match w.call.mode {
                    Mode::Edition { .. } if !w.call.acts() => {
                        w.missed(Error::Lost);
                        continue;
                    }
                    Mode::Normal if now - self.gave_up < RETRY => {
                        self.once(w, 60);
                        continue;
                    }
                    _ => self.failures = FAILURES - 1,
                }
            }
            if let Some(p) = &mut self.pending {
                if p.waiting.is_none()
                    && !w.call.acts()
                    && p.call == w.call
                    && p.after == self.actions
                {
                    w.waited = 0;
                    p.waiting = Some(w)
                } else if w.call.acts() && now - p.asked >= REPLY {
                    self.fallback(w, Error::Timeout, false)
                } else if w.waited >= WAIT {
                    w.missed(Error::Timeout)
                } else {
                    self.queue.push_back(w)
                }
            } else {
                self.send(now, w)
            }
        }
    }

    fn send(&mut self, now: u64, mut w: Waiting) {
        let id = self.next.wrapping_add(1).max(1);
        let Ok(line) = w.call.line(id) else {
            w.missed(Error::Unreadable);
            return;
        };
        if !self.open {
            self.epoch += 1;
            let lines = Lines {
                epoch: self.epoch,
                tx: self.tx.clone(),
            };
            if self.io.open(lines).is_err() {
                self.io.note(Some(&w.call.command), "did not start", None);
                self.failed(now);
                self.fallback(w, Error::Start, false);
                return;
            }
            self.open = true
        }
        self.next = id;
        if w.call.acts() {
            self.actions += 1
        }
        w.waited = 0;
        self.pending = Some(Pending {
            id,
            asked: now,
            after: self.actions,
            call: w.call.clone(),
            waiting: Some(w),
        });
        if let Err(e) = self.io.write(line) {
            self.heard(now, Err(e), false)
        }
    }

    fn hear(&mut self, now: u64, line: Result<String, Error>) {
        self.heard(now, line, self.io.sent())
    }
    fn heard(&mut self, now: u64, line: Result<String, Error>, sent: bool) {
        let replaced = |unreadable| {
            if unreadable {
                "was replaced: unreadable"
            } else {
                "was replaced: closed"
            }
        };
        let Some(p) = self.pending.take() else {
            // Between two requests, so nobody asked for what it did: told, and not counted as a failure.
            self.io.note(None, replaced(line.is_ok()), None);
            self.replace();
            return;
        };
        let age = now - p.asked;
        if age >= REPLY && line.is_ok() {
            self.io.note(
                Some(&p.call.command),
                "answered late and was kept",
                Some(age),
            )
        }
        if p.waiting.is_none() && line.is_ok() {
            return;
        }
        match line.and_then(|s| {
            if p.call.command == "dashboard" {
                self.refresh.read(&s, p.id)
            } else {
                envelope(&s, p.id)
            }
        }) {
            Ok(reply) => {
                self.failures = 0;
                if let Some(w) = p.waiting {
                    w.finish(Ok(reply))
                }
            }
            Err(e) => {
                self.io.note(
                    Some(&p.call.command),
                    replaced(e == Error::Unreadable),
                    Some(age),
                );
                self.failed(now);
                self.replace();
                if let Some(w) = p.waiting {
                    self.fallback(w, reply::after_send(e, sent && p.call.acts()), true)
                }
            }
        }
    }
    fn failed(&mut self, now: u64) {
        self.failures += 1;
        if self.failures >= FAILURES {
            self.gave_up = now
        }
    }
    fn replace(&mut self) {
        self.refresh = refresh::Reader::default();
        self.io.close(true);
        self.open = false
    }
    fn fallback(&mut self, w: Waiting, e: Error, sent: bool) {
        if w.call.mode != Mode::Normal || (sent && w.call.acts()) {
            w.missed(e)
        } else {
            self.once(w, 60)
        }
    }
    fn once(&mut self, w: Waiting, seconds: u64) {
        if w.call.acts() {
            self.actions += 1
        }
        self.io.once(
            w.call,
            Duration::from_secs(seconds),
            self.stop.clone(),
            w.done,
        )
    }
}

pub struct Client {
    thread: Option<std::thread::JoinHandle<()>>,
    tx: mpsc::Sender<Event>,
    stop: Arc<AtomicBool>,
}
impl Client {
    pub fn start(io: impl Transport) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let owner = Owner::new(io, tx.clone(), stop.clone());
        let thread = car_machine::stack::try_spawn_deep("bridge", move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| owner.run(rx)));
        })?;
        Ok(Self {
            tx,
            stop,
            thread: Some(thread),
        })
    }
    /// The callback posts a result to the window's Waker, never touches the tree.
    pub fn ask(&self, call: Call, done: impl FnOnce(Answer) + Send + 'static) -> Result<(), Error> {
        self.tx
            .send(Event::Ask(Waiting {
                call,
                done: Box::new(done),
                waited: 0,
            }))
            .map_err(|_| Error::Closed)
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.tx.send(Event::Stop);
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}
