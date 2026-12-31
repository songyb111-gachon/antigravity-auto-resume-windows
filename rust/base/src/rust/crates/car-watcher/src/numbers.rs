//! The watcher's number line (v0.6.28): every ten minutes one line of the watcher's own numbers is added to
//! `logs\numbers.log`, so that what it held and did over days can be read afterwards, across its restarts, without a
//! measurement of its own (DEFERRED 0-11; the final of v0.6.28 is judged by these lines). Both editions write it.
//!
//! **The line** is one JSON object, keys always in this order, every value a whole number but `version`:
//!
//! ```text
//! {"at": 1797763800, "start": 1797763199, "version": "0.6.28-beta.1", "plug": 0, "awake": 600,
//!  "private": 31457280, "heap": 6291456, "committed": 9437184, "sqlite": 262144, "net": 4194304, "gc": 3,
//!  "handles": 412, "gdi": 61, "user": 24, "threads": 21,
//!  "ran": {"tick": 20, "failed": 0, "wake": 1, "snapshot": 22, "strings": 0, "settings": 0, "notice": 1, "demo": 0,
//!          "card": 1, "action": 4, "popup": 2},
//!  "reached": {"waiting_reset": 1, "submitting": 1}}
//! ```
//!
//! * `at`, `start`: when it was written and when this process was created, in seconds since 1970. One process's lines
//!   share a `start`; another `start` is another process, so its `ran` began again and its memory is not compared.
//! * `version`, `plug`: what runs (digits and `alpha`, `beta` or `rc`), and 1 where the edition brings a plug, else 0.
//! * `awake`: seconds since the line before (or since this process began counting) that the PC was awake.
//! * bytes: `private` (what Windows charges this process), `heap` and `committed` (allocated and committed in all of its
//!   Windows heaps: Rust, the C runtime and SQLite together; a shipped build counts Rust's blocks nowhere else),
//!   `sqlite` (the part of `heap` SQLite holds) and `net` (the host's managed heap, what waits for a collection
//!   included), with `gc`, how many full collections it has had since it started.
//! * `handles`, `gdi`, `user`, `threads`: how many it holds now.
//! * `ran`: how often each kind of work ran since the line before: ticks, ticks that failed, ticks asked for at once
//!   (`wake`), what the host was sent (`snapshot` is one refresh of the icon and the popup; `strings`, `settings`,
//!   `notice`, `demo`), cards shown to their end (`card`), actions the surfaces asked (`action`) and the popup's
//!   openings (`popup`).
//! * `reached`: how many recoveries reached each state since the line before, by car-machine's closed list of states;
//!   a state nothing reached is not named.
//!
//! **What cannot be read is left out**, never a guess and never a 0. `net`, `gc` and `popup` come from the host, which
//! hands them over once a minute (the `numbers` action); older than [`HOST_FRESH`] they are left out, as under
//! `codex-auto-resume.exe run`, which has no host. Nothing else is ever in the line: no id, title, path, account or text.
//!
//! **Its place** is a file of its own and not `auto-resume.log`: there, 144 lines a day would push a person's lines out
//! of the rotation and stand between them in the search. The file holds at most [`LIMIT`] bytes; the one before it is
//! kept as `numbers.log.1` and the next turn replaces that, so the two never hold more than twice the limit.
//!
//! The line is written between two ticks on the loop's thread, never inside one; a failure or a panic here costs the
//! line and nothing else, and its counts go into the next one.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use car_machine::json::{self, Map, Options, Value};
use car_machine::vocab_gen::domain_states::STATES;

/// The file's name in the logs folder (car-config's `owned_log_files` removes it with the other logs).
pub const FILE: &str = car_config::names::NUMBERS;
/// Seconds between two lines.
pub const EVERY: f64 = 600.0;
/// The most bytes one file holds: at least two weeks of lines.
pub const LIMIT: u64 = 1_000_000;
/// The oldest the host's numbers may be, in seconds: it hands them over once a minute.
pub const HOST_FRESH: f64 = 180.0;

/// One kind of work the watcher counts, in the line's order. (`popup` is the host's own count.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Tick,
    Fault,
    Wake,
    Snapshot,
    Strings,
    Settings,
    Notice,
    Demo,
    Card,
    Action,
}

const WORK: [(Work, &str); 10] = [
    (Work::Tick, "tick"),
    (Work::Fault, "failed"),
    (Work::Wake, "wake"),
    (Work::Snapshot, "snapshot"),
    (Work::Strings, "strings"),
    (Work::Settings, "settings"),
    (Work::Notice, "notice"),
    (Work::Demo, "demo"),
    (Work::Card, "card"),
    (Work::Action, "action"),
];

/// What the host handed over last, and when by this process's clock.
#[derive(Clone, Copy, Debug)]
struct Host {
    managed: Option<u64>,
    collections: Option<u64>,
    popups: Option<u64>,
    at: f64,
}

/// How often each kind of work ran since this process started: numbers of a fixed size, added to without a lock.
pub struct Counts {
    ran: [AtomicU64; WORK.len()],
    reached: [AtomicU64; STATES.len()],
    host: Mutex<Option<Host>>,
}

/// This process's counts (one process runs one watcher).
pub static COUNTS: Counts = Counts::new();

impl Default for Counts {
    fn default() -> Counts {
        Counts::new()
    }
}

impl Counts {
    pub const fn new() -> Counts {
        Counts {
            ran: [const { AtomicU64::new(0) }; WORK.len()],
            reached: [const { AtomicU64::new(0) }; STATES.len()],
            host: Mutex::new(None),
        }
    }

    pub fn ran(&self, work: Work) {
        self.ran[work as usize].fetch_add(1, Ordering::Relaxed);
    }

    /// One tick, and whether it failed.
    pub fn tick(&self, ok: bool) {
        self.ran(Work::Tick);
        if !ok {
            self.ran(Work::Fault);
        }
    }

    /// One event queued for the host, by its kind; `surfaces`, `close` and `ended` come once in a watcher's life and
    /// are not counted.
    pub fn event(&self, kind: &str) {
        for work in [
            Work::Snapshot,
            Work::Strings,
            Work::Settings,
            Work::Notice,
            Work::Demo,
        ] {
            if WORK[work as usize].1 == kind {
                self.ran(work);
            }
        }
    }

    /// One action the host posted: the surfaces' own (their log lines and these numbers are none), and a card shown to
    /// its end.
    pub(crate) fn acted(&self, action: crate::api::Act<'_>) {
        use crate::api::Act;
        if !matches!(action, Act::Log(_) | Act::Numbers(_)) {
            self.ran(Work::Action);
        }
        if let Act::NoticeComplete(fields) = action
            && matches!(fields.get("shown"), Some(Value::Bool(true)))
        {
            self.ran(Work::Card);
        }
    }

    /// One line of the engine's log: a recovery that reached a state. Any other code is none.
    pub fn reached(&self, code: &str) {
        if let Ok(at) = STATES.binary_search(&code) {
            self.reached[at].fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The `numbers` action: the host's managed heap, its full collections and the popup's openings so far.
    pub fn host(&self, fields: &Map, now: f64) {
        let whole = |name: &str| match fields.get(name) {
            Some(Value::Int(number)) => number.as_i64().and_then(|n| u64::try_from(n).ok()),
            _ => None,
        };
        *self.host.lock().unwrap_or_else(PoisonError::into_inner) = Some(Host {
            managed: whole("managed").filter(|bytes| *bytes > 0),
            collections: whole("collections"),
            popups: whole("popups"),
            at: now,
        });
    }

    fn now(&self) -> Counted {
        Counted {
            ran: std::array::from_fn(|at| self.ran[at].load(Ordering::Relaxed)),
            reached: std::array::from_fn(|at| self.reached[at].load(Ordering::Relaxed)),
            popups: 0,
        }
    }
}

/// The counts as they were at one moment.
#[derive(Clone, Copy)]
struct Counted {
    ran: [u64; WORK.len()],
    reached: [u64; STATES.len()],
    popups: u64,
}

/// What Windows and SQLite are asked for the line; a test hands its own.
pub trait Readings {
    fn private(&self) -> Option<u64>;
    /// (allocated, committed) bytes of every heap of the process.
    fn heap(&self) -> Option<(u64, u64)>;
    fn sqlite(&self) -> Option<u64>;
    fn handles(&self) -> Option<u64>;
    fn gdi(&self) -> Option<u64>;
    fn user(&self) -> Option<u64>;
    fn threads(&self) -> Option<u64>;
    /// When the process was created, in seconds since 1970.
    fn started(&self) -> Option<u64>;
    /// Seconds this PC has been awake since Windows started.
    fn awake(&self) -> Option<f64>;
}

/// This process, asked of Windows and SQLite.
pub struct ThisProcess;

impl Readings for ThisProcess {
    fn private(&self) -> Option<u64> {
        car_platform::ownprocess::memory().map(|(now, _)| now)
    }
    fn heap(&self) -> Option<(u64, u64)> {
        car_platform::ownnumbers::heap()
    }
    fn sqlite(&self) -> Option<u64> {
        car_store::heldmemory::held()
    }
    fn handles(&self) -> Option<u64> {
        car_platform::win::handle_count().map(u64::from)
    }
    fn gdi(&self) -> Option<u64> {
        car_platform::ownnumbers::gdi_objects()
    }
    fn user(&self) -> Option<u64> {
        car_platform::ownnumbers::user_objects()
    }
    fn threads(&self) -> Option<u64> {
        car_platform::ownnumbers::threads()
    }
    fn started(&self) -> Option<u64> {
        car_platform::ownnumbers::started()
    }
    fn awake(&self) -> Option<f64> {
        car_platform::power::awake_seconds()
    }
}

/// One watcher's number lines.
pub struct Numbers {
    file: PathBuf,
    version: Option<String>,
    plug: bool,
    counts: &'static Counts,
    readings: Box<dyn Readings>,
    /// When the next line is due, by the loop's monotonic clock.
    due: f64,
    /// The counts and the awake time the last line was written at.
    last: Counted,
    awake: Option<f64>,
}

/// A version as this product spells one: digits and dots, then perhaps `-alpha`, `-beta` or `-rc` with a number. Any
/// other text is no version and stays out of the line.
fn plain_version(version: &str) -> Option<String> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let (number, tail) = match version.split_once('-') {
        Some((number, tail)) => (number, Some(tail)),
        None => (version, None),
    };
    let tail_holds = tail.is_none_or(|tail| {
        let (word, count) = match tail.split_once('.') {
            Some((word, count)) => (word, Some(count)),
            None => (tail, None),
        };
        matches!(word, "alpha" | "beta" | "rc") && count.is_none_or(digits)
    });
    (version.len() <= 32 && number.split('.').all(digits) && tail_holds).then(|| version.to_owned())
}

fn put(map: &mut Map, name: &str, value: Option<u64>) {
    if let Some(value) = value {
        map.insert(name.into(), Value::Int(value.into()));
    }
}

impl Numbers {
    /// The lines of the watcher whose logs are in `logs_dir`; the first is due [`EVERY`] seconds after `now`.
    pub fn new(
        logs_dir: &str,
        version: &str,
        plug: bool,
        counts: &'static Counts,
        readings: Box<dyn Readings>,
        now: f64,
    ) -> Numbers {
        let awake = readings.awake();
        Numbers {
            file: Path::new(logs_dir).join(FILE),
            version: plain_version(version),
            plug,
            counts,
            readings,
            due: now + EVERY,
            last: counts.now(),
            awake,
        }
    }

    /// The line, when it is due: `now` by the loop's monotonic clock, `wall` in seconds since 1970. The seconds until
    /// the next one. A time slept through leaves one line, not one for each ten minutes of it.
    pub fn look(&mut self, now: f64, wall: f64) -> f64 {
        if now >= self.due {
            self.due += EVERY;
            if self.due <= now {
                self.due = now + EVERY;
            }
            // A reading that panics costs this line alone (D15).
            let _ = crate::fail::guarded(|| {
                self.write(now, wall);
                Ok(())
            });
        }
        self.due - now
    }

    fn write(&mut self, now: f64, wall: f64) {
        let host = self
            .counts
            .host
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .filter(|host| (0.0..=HOST_FRESH).contains(&(now - host.at)));
        let mut counted = self.counts.now();
        let popups = host.and_then(|host| host.popups);
        counted.popups = popups.unwrap_or(self.last.popups);
        let awake = self.readings.awake();
        let line = self.line(wall, host, &counted, popups.is_some(), awake);
        if append(&self.file, &line).is_ok() {
            self.last = counted;
            self.awake = awake;
        }
    }

    fn line(
        &self,
        wall: f64,
        host: Option<Host>,
        counted: &Counted,
        popups: bool,
        awake: Option<f64>,
    ) -> String {
        let asked = &*self.readings;
        let mut map = Map::new();
        put(&mut map, "at", (wall >= 1.0).then_some(wall as u64));
        put(&mut map, "start", asked.started());
        if let Some(version) = &self.version {
            map.insert("version".into(), Value::from(version.as_str()));
        }
        put(&mut map, "plug", Some(u64::from(self.plug)));
        let awake = awake
            .zip(self.awake)
            .map(|(now, before)| now - before)
            .filter(|seconds| *seconds >= 0.0);
        put(&mut map, "awake", awake.map(|seconds| seconds as u64));
        let heap = asked.heap();
        put(&mut map, "private", asked.private());
        put(&mut map, "heap", heap.map(|(allocated, _)| allocated));
        put(&mut map, "committed", heap.map(|(_, committed)| committed));
        put(&mut map, "sqlite", asked.sqlite());
        put(&mut map, "net", host.and_then(|host| host.managed));
        put(&mut map, "gc", host.and_then(|host| host.collections));
        put(&mut map, "handles", asked.handles());
        put(&mut map, "gdi", asked.gdi());
        put(&mut map, "user", asked.user());
        put(&mut map, "threads", asked.threads());
        let mut ran = Map::new();
        for (work, name) in WORK {
            let at = work as usize;
            put(
                &mut ran,
                name,
                Some(counted.ran[at].wrapping_sub(self.last.ran[at])),
            );
        }
        if popups {
            let since = counted.popups.checked_sub(self.last.popups);
            put(&mut ran, "popup", since);
        }
        map.insert("ran".into(), Value::Object(ran));
        let mut reached = Map::new();
        for (at, state) in STATES.iter().enumerate() {
            let since = counted.reached[at].wrapping_sub(self.last.reached[at]);
            put(&mut reached, state, (since > 0).then_some(since));
        }
        map.insert("reached".into(), Value::Object(reached));
        json::to_string(&Value::Object(map), &Options::new()).unwrap_or_default()
    }
}

/// The line at the file's end. A file it would take past [`LIMIT`] becomes `numbers.log.1` first; where that cannot be
/// done the line is not written, so the limit holds whatever else has the file open.
fn append(file: &Path, line: &str) -> std::io::Result<()> {
    if line.is_empty() {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let size = std::fs::metadata(file).map_or(0, |found| found.len());
    if size > 0 && size + line.len() as u64 + 1 > LIMIT {
        car_platform::files::replace(file, &file.with_extension("log.1"))?;
    }
    let mut stream = car_machine::pyfile::options()
        .create(true)
        .append(true)
        .open(file)?;
    stream.write_all(format!("{line}\n").as_bytes())
}

#[cfg(test)]
#[path = "numbers_tests.rs"]
mod tests;
