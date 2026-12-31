//! NU12b: Codex's own documented reads, asked only while one of its databases cannot be read (standards B4, B5, B7).
//!
//! A read keeps its one SQL. Where the database behind it is missing or of another form, that SQL runs over a small
//! database in memory that holds what the documented reads answered for the conversations it is about.
use rusqlite::Connection;

use crate::errors::Result;
use crate::paths::Kind;

/// On since its measurements passed (MDR on codex-cli 0.180.0-alpha.5.1, 2026-12-30; docs/evidence/live).
pub const DOCUMENTED_READS: bool = true;

static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(DOCUMENTED_READS);

/// What the watcher asks before it gives a reader a second way.
pub fn on() -> bool {
    ON.load(std::sync::atomic::Ordering::SeqCst)
}

/// For tests and the harness alone.
pub fn set_on(on: bool) {
    ON.store(on, std::sync::atomic::Ordering::SeqCst);
}

/// The turn a read counts from: the recorded one that failed, with the ordinal it had in the database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct After {
    pub turn_id: String,
    pub ordinal: i64,
}

/// What one read is about. Nothing is asked about any other conversation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    pub threads: Vec<String>,
    pub after: Option<After>,
    /// A bounded history question without an anchor. None asks for all turns.
    pub newest: Option<u32>,
}

/// Who answers instead of a database that cannot be read.
pub trait Tables: Send + Sync {
    /// The tables of `kind` in memory, with the columns [`crate::paths::DB_KINDS`] names and rows for `scope` alone.
    /// History with `after`: that turn and everything newer. Otherwise `newest`
    /// limits history to that many newest turns. Leave both unset for all history.
    /// Setting both is an error.
    /// Queue always covers the whole conversation. State is unavailable.
    /// Anything refused, late, cut short or not read to its end is an error, never fewer rows.
    /// A caller needing a stored position, comparison anchor, delivery proof, queue id or
    /// fingerprint must also check [`require`] before passing this connection to the SQL.
    fn tables(&self, kind: &'static Kind, scope: &Scope) -> Result<Connection>;

    /// The home can have less than a full walk left. Blocking readers pass
    /// this same absolute deadline all the way to the helper.
    fn tables_until(
        &self,
        kind: &'static Kind,
        scope: &Scope,
        until: Instant,
    ) -> Result<Connection> {
        if Instant::now() >= until {
            return Err(Error::unavailable());
        }
        let db = self.tables(kind, scope)?;
        if Instant::now() >= until {
            return Err(Error::unavailable());
        }
        Ok(db)
    }
}

/// How long a conversation's file has to stand still before a documented list is believed to hold all of it. Measured: the
/// list showed a turn's end 0.7 s and 1.2 s after the file did. The looks are a minute apart, so twelve times that costs
/// no wait.
pub const LAG_MS: Option<u64> = Some(15_000);

mod ask;
mod reduce;
#[cfg(test)]
#[path = "../tests/nu12/refuse.rs"]
mod refuse;
mod tables;

use crate::{appserver::ReadHelper, errors::Error, system::System, transport::Backend};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
    mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
};
use std::time::{Duration, Instant};

const IDLE: f64 = 60.0;
pub(crate) const BUDGET: Duration = Duration::from_secs(20);
type Signature = (u64, u64);

/// Explicit opt-in for the live comparison alone. Never changes the watcher switch.
#[derive(Clone, Copy)]
pub struct LiveProbe;

/// One watcher home and engine file. Constructing a reader is inert.
/// The caller replaces it on engine change and calls tables on the look
/// thread outside the store write transaction and launch guard.
pub struct Reader {
    config: Arc<Config>,
    worker: Mutex<Option<Worker>>,
}

type CheckEngine = dyn Fn(&'static Kind) -> Result<()> + Send + Sync;
struct Config {
    check: Option<Box<CheckEngine>>,
    system: Arc<dyn System>,
    home: String,
    engine: String,
    version: String,
    probe: Option<LiveProbe>,
    calls: AtomicU64,
}

#[derive(Default)]
struct Retry {
    failures: u32,
    retry: f64,
}
impl Retry {
    fn failed(&mut self, now: f64) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= 3 {
            self.retry = now + (60_u32 << (self.failures - 3).min(4)).min(900) as f64;
        }
    }
}

#[derive(Default)]
struct Held {
    engine: Option<Signature>,
    backend: Option<Backend>,
    helper: Option<ReadHelper>,
    home: Retry,
    conversations: indexmap::IndexMap<String, Retry>,
    last: f64,
}

impl Held {
    fn failed(&mut self, id: &str, now: f64) {
        let mut retry = self.conversations.shift_remove(id).unwrap_or_default();
        retry.failed(now);
        if self.conversations.len() >= 64 {
            self.conversations.shift_remove_index(0);
        }
        self.conversations.insert(id.into(), retry);
    }
    fn idle(&self, now: f64) -> bool {
        !(0.0..IDLE).contains(&(now - self.last))
    }
}

type Answer<T> = std::result::Result<T, &'static str>;

struct Job {
    until: Instant,
    kind: &'static Kind,
    scope: Scope,
    reply: SyncSender<Answer<Connection>>,
}

struct Worker {
    jobs: SyncSender<Job>,
    thread: std::thread::JoinHandle<()>,
}

impl Reader {
    pub fn new(
        system: Arc<dyn System>,
        codex_home: &str,
        codex_exe: &str,
        product_version: &str,
    ) -> Self {
        Self::with_probe(system, codex_home, codex_exe, product_version, None)
    }

    fn with_probe(
        system: Arc<dyn System>,
        home: &str,
        engine: &str,
        version: &str,
        probe: Option<LiveProbe>,
    ) -> Self {
        Self::configured(system, home, engine, version, probe, None)
    }

    pub(crate) fn configured(
        system: Arc<dyn System>,
        home: &str,
        engine: &str,
        version: &str,
        probe: Option<LiveProbe>,
        check: Option<Box<CheckEngine>>,
    ) -> Self {
        Self {
            config: Arc::new(Config {
                check,
                system,
                home: home.into(),
                engine: engine.into(),
                version: version.into(),
                probe,
                calls: AtomicU64::new(0),
            }),
            worker: Mutex::default(),
        }
    }
}

impl Config {
    fn signature(&self) -> Result<Signature> {
        use std::os::windows::fs::MetadataExt;
        let file = std::fs::metadata(&self.engine).map_err(|_| Error::unavailable())?;
        Ok((
            file.len(),
            crate::transport::mtime_ns(file.last_write_time()),
        ))
    }

    fn open(&self, held: &mut Held, until: Instant) -> Result<Signature> {
        let stamp = self.signature()?;
        if *held.engine.get_or_insert(stamp) != stamp {
            return Err(Error::unavailable());
        }
        if held.helper.is_none() {
            let backend = held.backend.get_or_insert_with(|| {
                Backend::new(
                    self.system.clone(),
                    &self.home,
                    &self.engine,
                    false,
                    &self.version,
                )
            });
            held.helper = Some(ReadHelper::open(backend, until, self.probe)?);
            if self.signature()? != stamp || Instant::now() >= until {
                return Err(Error::unavailable());
            }
        }
        Ok(stamp)
    }

    fn read(&self, held: &mut Held, job: &Job) -> Answer<Connection> {
        let id = ask::thread(&job.scope).map_err(|_| "scope")?;
        let now = self.system.monotonic();
        if !now.is_finite()
            || now < held.home.retry
            || held.conversations.get(id).is_some_and(|r| now < r.retry)
            || Instant::now() >= job.until
        {
            return Err("hold");
        }
        if held.idle(now) {
            held.helper = None;
        }
        if let Some(check) = &self.check {
            check(job.kind).map_err(|_| "hold")?;
            if Instant::now() >= job.until {
                return Err("timeout");
            }
        }
        let stamp = self.open(held, job.until).ok();
        let mut result = Err(Error::unavailable());
        if let (Some(_), Some(helper)) = (stamp, held.helper.as_mut()) {
            result = ask::read(job.kind, &job.scope, |method, args| {
                if Instant::now() >= job.until {
                    return Err(Error::unavailable());
                }
                self.calls.fetch_add(1, Ordering::Relaxed);
                helper.call(method, args, job.until)
            });
        }
        held.last = self.system.monotonic();
        if stamp.is_none() || self.signature().ok() != stamp {
            held.home.failed(held.last);
            held.helper = None;
            return Err("open");
        }
        held.home = Retry::default();
        let mut result = result.map_err(|e| match e {
            Error::Adapter("page_budget") => "page_budget",
            Error::Adapter(_) => "refused",
            _ => "incomplete",
        });
        if Instant::now() >= job.until || held.helper.as_ref().is_some_and(|h| h.broken) {
            held.helper = None;
            result = Err("stream");
        }
        if result.is_ok() {
            held.conversations.shift_remove(id);
        } else {
            held.failed(id, held.last);
        }
        result
    }

    // One lazy worker replaces the idle timer. Its bounded mailbox lets the
    // caller stop waiting even during process startup, file I/O or teardown.
    fn serve(&self, jobs: Receiver<Job>) {
        let mut held = Held::default();
        loop {
            let job = if held.helper.is_some() {
                let now = self.system.monotonic();
                if held.idle(now) {
                    held.helper = None;
                    continue;
                }
                match jobs.recv_timeout(Duration::from_secs_f64(IDLE - (now - held.last))) {
                    Ok(job) => job,
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {
                        held.helper = None;
                        continue;
                    }
                }
            } else {
                let Ok(job) = jobs.recv() else { break };
                job
            };
            let result = self.read(&mut held, &job);
            let _ = job.reply.send(result);
        }
    }
}

impl Tables for Reader {
    fn tables(&self, kind: &'static Kind, scope: &Scope) -> Result<Connection> {
        self.tables_until(kind, scope, Instant::now() + BUDGET)
    }

    fn tables_until(
        &self,
        kind: &'static Kind,
        scope: &Scope,
        until: Instant,
    ) -> Result<Connection> {
        self.fetch_until(kind, scope, until)
            .map_err(|reason| match reason {
                "page_budget" => Error::Adapter("page_budget"),
                _ => Error::unavailable(),
            })
    }
}

impl Reader {
    fn fetch(&self, kind: &'static Kind, scope: &Scope) -> Answer<Connection> {
        self.fetch_until(kind, scope, Instant::now() + BUDGET)
    }
    fn fetch_until(
        &self,
        kind: &'static Kind,
        scope: &Scope,
        until: Instant,
    ) -> Answer<Connection> {
        let now = Instant::now();
        if until <= now {
            return Err("timeout");
        }
        let until = until.min(now + BUDGET);
        if (self.config.probe.is_none() && !on()) || !matches!(kind.name, "history" | "queue") {
            return Err("scope");
        }
        ask::thread(scope).map_err(|_| "scope")?;
        if let Some(at) = &scope.after
            && (at.turn_id.len() > 128 || scope.newest.is_some())
        {
            return Err("scope");
        }
        let (reply, answer) = sync_channel(1);
        let mut worker = self.worker.try_lock().map_err(|_| "busy")?;
        if worker.is_none() {
            let (jobs, rx) = sync_channel(1);
            let config = self.config.clone();
            let thread = car_machine::stack::try_spawn_deep("read-idle", move || {
                // Whoever waits is told by the closed channel, and the next question makes a new thread.
                let _ = car_machine::caught::catch(|| config.serve(rx));
            })
            .map_err(|_| "busy")?;
            *worker = Some(Worker { jobs, thread });
        }
        worker
            .as_ref()
            .ok_or("worker")?
            .jobs
            .try_send(Job {
                until,
                kind,
                scope: scope.clone(),
                reply,
            })
            .map_err(|_| "busy")?;
        drop(worker);
        match answer.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(result) if Instant::now() < until => result,
            _ => Err("timeout"),
        }
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        if let Some(worker) = self
            .worker
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            drop(worker.jobs);
            let _ = worker.thread.join();
        }
    }
}
#[cfg(test)]
#[path = "../tests/nu12/clock.rs"]
mod tests;

/// What a particular SQL caller needs in addition to the required columns.
pub enum Need<'a> {
    /// latest, latest_failures, passed_over and any consumer that could persist a position.
    StoredOrdinals,
    /// later_turns_after or progress_after. Without the recorded id, refuse the fallback.
    After(&'a After),
    /// Every instr query. A UUID may have been in arbitrary discarded text.
    Marker(&'a str),
    /// queue_row. A marker could have been edited away on a still-present row.
    QueueId(&'a str),
    /// queued_fingerprints hashes the complete original text.
    QueueFingerprint,
}

/// Call at the documented branch only, before running SQL whose answer needs these
/// facts. In particular queued_rows and queued_fingerprints run identical SQL.
/// A connection by itself cannot know which question its caller is asking.
pub fn require(db: &Connection, need: Need<'_>) -> Result<()> {
    let known = match need {
        Need::StoredOrdinals => db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM thread_turns WHERE typeof(rollout_ordinal)!='integer')",
            [], |r| r.get(0)),
        Need::After(at) => db.query_row(
            "SELECT EXISTS(SELECT 1 FROM thread_turns WHERE turn_id=?1
             AND typeof(rollout_ordinal)='integer' AND rollout_ordinal=?2)",
            rusqlite::params![at.turn_id, at.ordinal], |r| r.get(0)),
        Need::Marker(proof) => Ok(car_machine::domain::ids::is_marker(&car_machine::json::Value::from(proof))),
        Need::QueueId(id) => db.query_row(
            "SELECT EXISTS(SELECT 1 FROM queued_items WHERE id=?1)
             OR NOT EXISTS(SELECT 1 FROM queued_items WHERE id IS NULL)",
            [id], |r| r.get(0)),
        Need::QueueFingerprint => Ok(false),
    };
    match known {
        Ok(true) => Ok(()),
        _ => Err(Error::unavailable()),
    }
}

mod measure;

/// Content-free comparison of a watcher read with its file-backed answer.
/// Reads sharing a table include the same fetch cost. Report totals count it once.
#[derive(Debug)]
pub struct Check {
    pub status: &'static str,
    pub reason: Option<&'static str>,
    pub calls: u64,
    pub milliseconds: u64,
}

#[derive(Debug, Default)]
pub struct Measurement {
    pub reads: std::collections::BTreeMap<&'static str, Check>,
    pub calls: u64,
    pub milliseconds: u64,
}

/// Run only at an explicit measurement request, even with the watcher switch off.
/// The supplied system must describe the same home and engine as the file reader.
/// Calls count the three list methods, excluding initialization. The elapsed
/// time includes opening and closing the shared helper.
#[allow(clippy::too_many_arguments)]
pub fn measure(
    probe: LiveProbe,
    system: Arc<dyn System>,
    home: &str,
    engine: &str,
    version: &str,
    thread: &str,
    after: &After,
    marker: &str,
) -> Measurement {
    let reader = Reader::with_probe(system, home, engine, version, Some(probe));
    measure::compare(reader, thread, after, marker)
}
