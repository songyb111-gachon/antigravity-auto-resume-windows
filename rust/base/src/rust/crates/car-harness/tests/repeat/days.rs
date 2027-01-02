//! Whole simulated days (v0.6.28, outputs/plans/v0628-fastcheck/DESIGN-REPLACE-24H.md part B, C and D): the product's
//! own loop (car-watcher `watchloop::run`) over the product's own App - its log, its settings, its state, its number
//! line, its notices, its icon's snapshots - and the product's engine over the repeat check's scratch Codex. Only the
//! clocks, this PC's presence and power, and the engine's backend are the test's: a wait turns the clock, so a day is
//! what the product makes of one, and nothing waits. (Between two events the ticks are fewer: QUIET.)
//!
//! The day's events are tests/rustdiff/soak.py's DAY, one each hour, each judged as the soak judges it: a failure that
//! is due has one continuation and ends recovered, and a conversation nothing is due on has none. At the end of days
//! 1, 2, 4, 8 and 24 everything the process holds, has committed and has written to its home is read; what still grows
//! from day 8 to day 24 is a growth, unless it is the named memory of a limit. Committed pages are sampled
//! at rest every six hours. The busy reading before each rest shows how many pages the heap gave back.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;
use car_policy::settings::managed::Managed;
use car_policy::settings::os::Os;
use car_store::Store;
use car_watcher::afterwork::{Activity, AfterWork, ThisPowerdown};
use car_watcher::app::{App, EngineMaker, Start};
use car_watcher::events::Events;
use car_watcher::fail::{Fault, Res};
use car_watcher::health::{Health, ThisProcess};
use car_watcher::homes::{HeldLock, HomeBackend, HomesApp};
use car_watcher::join::{Bound, engine::Driven};
use car_watcher::waking::{Counts, Listener, PowerPort, Sleeper, Waking};
use car_watcher::watchloop::{
    self, Adapter, Fired, Loop, RecoveryFacts, Reload, TickEngine, World,
};

#[path = "peak.rs"]
mod peak;

use crate::meter::{self, passed};
use crate::world::{BASE, Clock, Side};

pub type Plug<'a> = dyn Fn(&Path, &Path, Clock) -> Arc<Guarded> + 'a;

/// One day of tests/rustdiff/soak.py, an event an hour.
pub const DAY: [&str; 24] = [
    "usage_limit",
    "new_conversation",
    "transient",
    "usage_limit",
    "unauthorized",
    "settings",
    "usage_limit",
    "bad_request",
    "wake",
    "usage_limit",
    "app_cycle",
    "transient",
    "usage_limit",
    "new_conversation",
    "settings",
    "usage_limit",
    "wake",
    "usage_limit",
    "transient",
    "app_cycle",
    "usage_limit",
    "other_error",
    "usage_limit",
    "new_conversation",
];
/// What has exactly one continuation and ends recovered; every other kind has none.
const RECOVERIES: [&str; 4] = ["usage_limit", "transient", "settings", "app_cycle"];
const STYLES: [&str; 3] = ["minimal", "detailed", "standard"];
const HOUR: f64 = 3600.0;
/// How long this PC sleeps in the hour before a `wake`.
const SLEPT: f64 = 1800.0;
/// How long after an event the loop keeps its own 30 s; from there to the next one a wait is QUIET seconds long. A tick
/// costs a tenth of a second and says the same each time while nothing happens, so an hour is 39 ticks in place of 120.
/// CAR_REPEAT_QUIET=30 gives the product's own count.
const BUSY: f64 = 900.0;
const QUIET: u64 = 300;
/// One new block of so many is written down where a day's keepers are named.
const SAMPLED: usize = 64;
/// The days read, the last two of which are judged.
const READ: [usize; 5] = [1, 2, 4, 8, 24];
const SAMPLES: usize = 4;
/// Days whose committed pages are not judged: what a watcher takes up once, it has by then.
const WARM: usize = 7;
const REST: Duration = Duration::from_millis(500);

// ------------------------------------------------------------------ the engine, as the loop drives it

type Sizes = Rc<RefCell<Vec<(&'static str, usize)>>>;

/// The product's own `Driven`, its long-lived collections' sizes read after each tick.
struct Watched {
    engine: Driven,
    sizes: Sizes,
}

impl Sleeper for Watched {
    fn after_sleep(&mut self, since: f64, slept: f64, woke: f64) -> Res<()> {
        self.engine.after_sleep(since, slept, woke)
    }
}

impl Activity for Watched {
    fn activity(&mut self, threads: &[String]) -> Res<Value> {
        self.engine.activity(threads)
    }
    fn follow_option(&self) -> Option<Value> {
        self.engine.follow_option()
    }
}

impl TickEngine for Watched {
    fn tick(&mut self) -> Res<()> {
        passed("tick");
        let done = self.engine.tick();
        let mut sizes = self.engine.0.probe_sizes();
        sizes.extend(car_codex::rollout::probe_sizes());
        *self.sizes.borrow_mut() = sizes;
        done
    }
    fn watch_needed(&mut self) -> Res<bool> {
        self.engine.watch_needed()
    }
    fn watch(&mut self) -> Res<()> {
        self.engine.watch()
    }
    fn last_usage(&mut self) -> Res<Option<(Value, Value)>> {
        self.engine.last_usage()
    }
    fn detection_failed(&self) -> Option<bool> {
        self.engine.detection_failed()
    }
    fn handed_waits(&self) -> Map {
        self.engine.handed_waits()
    }
    fn apply_policy(&mut self, values: &Value, managed: &Managed) {
        self.engine.apply_policy(values, managed);
    }
    fn set_retiring(&mut self, retiring: bool) {
        self.engine.set_retiring(retiring);
    }
    fn latest_failures(&mut self, since: f64) -> Res<Vec<Value>> {
        self.engine.latest_failures(since)
    }
    fn passed_over(&mut self, since: f64) -> Res<Vec<Value>> {
        self.engine.passed_over(since)
    }
}

/// App's engine over the scratch Codex: the watcher's own log and notices, as `join::Joined` hands them on.
struct Maker {
    side: Rc<Side>,
    bound: Option<Bound>,
    sizes: Sizes,
}

impl EngineMaker for Maker {
    fn bind(&mut self, bound: Bound) {
        self.bound = Some(bound);
    }
    fn engine(
        &mut self,
        store: &Rc<Store>,
        values: &Map,
        managed: &Managed,
        plug: Arc<Guarded>,
    ) -> Res<Box<dyn TickEngine>> {
        let bound = self.bound.as_ref().expect("bound as App is made");
        let (log, told) = (bound.log.clone(), bound.log.clone());
        let announce = Arc::clone(&bound.announce);
        // The notices' thread ends once it has been idle, as the product's does after 30 s; here it has real time.
        let toasts = car_watcher::toasts::Toasts::with_idle(
            Arc::new(move |event: &str, detail: &Map| announce(event, detail, &|| Value::Null)),
            Arc::new(move |line: &str| told.info(line)),
            0.05,
        );
        let mut engine = self.side.engine(
            store,
            plug,
            Box::new(move |thread, code, detail| {
                passed("log");
                log.engine(thread, code, detail);
            }),
            Box::new(move |event, detail| {
                passed("notify");
                toasts.call(event, detail);
                Ok(())
            }),
        );
        engine.apply_policy(&Value::Object(values.clone()), Some(managed.clone()));
        Ok(Box::new(Watched {
            engine: Driven(engine),
            sizes: Rc::clone(&self.sizes),
        }))
    }
    fn engine_state(&self) -> String {
        "verified".into()
    }
}

/// This PC's power as the days have it: it sleeps where a day says so, and is never asked to stay awake.
struct Power {
    clock: Clock,
    asleep: Arc<Mutex<f64>>,
}

struct Deaf;

impl Listener for Deaf {
    fn start(&mut self) -> bool {
        true
    }
    fn stop(&mut self) {}
}

impl PowerPort for Power {
    fn counts(&self) -> Counts {
        let (clock, asleep) = (self.clock.clone(), Arc::clone(&self.asleep));
        Arc::new(move || {
            let since = clock.now() - BASE + 1000.0;
            Some((since, since - *asleep.lock().unwrap()))
        })
    }
    fn listener(&self, _heard: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Listener> {
        Box::new(Deaf)
    }
    fn keep_awake(&self, _on: bool) -> bool {
        false
    }
    fn on_mains(&self) -> Option<bool> {
        Some(true)
    }
}

/// The notice's PowerShell, which shows nothing.
struct NoShell;

impl car_surface::seam::PowerShell for NoShell {
    fn available(&self) -> bool {
        true
    }
    fn run(
        &self,
        _script: &str,
        _values: &[(&str, &str)],
        _timeout: Duration,
    ) -> Result<i32, car_surface::seam::NotRun> {
        Ok(0)
    }
}

/// This PC as a card needs it, so that every notice goes to the host's stack and none to a toast.
fn no_toast() {
    let mut answers = Map::new();
    for (name, value) in [
        ("notification_state", Value::from(5)),
        ("notification_mode", Value::from(0)),
        ("app_notifications", Value::from(0)),
        ("screen_reader", Value::Bool(false)),
        ("remote_session", Value::Bool(false)),
        ("session_locked", Value::Bool(false)),
    ] {
        answers.insert(name.into(), value);
    }
    let answers = Value::Object(answers);
    car_watcher::notices::stand_in(Some(car_watcher::notices::StandIn {
        presence: Arc::new(move || Ok(answers.clone())),
        powershell: Arc::new(NoShell),
        clock: None,
    }));
}

/// Nothing of this PC is asked: no engine, process, launch, power action, network, secret, toast or registry of it.
pub fn no_pc(edition: &str) {
    let scratch = |what: &str| {
        std::env::temp_dir().join(format!("car-days-{what}-{edition}-{}", std::process::id()))
    };
    // SAFETY: called first by a program of one test; nothing else reads the environment yet.
    unsafe {
        for guard in [
            car_brand::names::ENV_CAR_NO_REAL_ENGINE,
            car_brand::names::ENV_CAR_NO_REAL_LAUNCH,
            car_brand::names::ENV_CAR_NO_REAL_POWER,
            car_brand::names::ENV_CAR_NO_REAL_SECRETS,
            car_brand::names::ENV_CAR_NO_REAL_NETWORK,
            car_brand::names::ENV_CAR_NO_REAL_PROCESSES,
            car_brand::names::ENV_CAR_NO_REAL_TOAST,
            car_brand::names::ENV_CAR_NO_REAL_IPC,
        ] {
            std::env::set_var(guard, "1");
        }
        std::env::set_var(car_brand::names::ENV_CAR_NO_REAL_REGISTRY, scratch("hives"));
        // The Codex home's lock is made under LOCALAPPDATA.
        std::env::set_var("LOCALAPPDATA", scratch("local"));
    }
    assert_eq!(
        car_platform::registry::private_for_this_process(),
        Ok(true),
        "no registry of this PC is read or written"
    );
    no_toast();
}

// ------------------------------------------------------------------ one event of a day

struct Due {
    kind: &'static str,
    thread: Option<String>,
    sends: u64,
    /// Sent while the app was closed.
    early: u64,
}

/// What is to happen at a moment inside an event's hour.
enum Later {
    Failure,
    Open,
}

/// What every day's events came to: how many of each kind were answered, and what went wrong.
#[derive(Default)]
pub struct Answers {
    pub answered: BTreeMap<&'static str, usize>,
    pub wrong: Vec<String>,
}

/// One reading at the end of a day.
#[derive(Clone, Debug, Default)]
pub struct Day {
    pub day: usize,
    pub blocks: i64,
    pub bytes: i64,
    pub sqlite: i64,
    pub native: i64,
    pub handles: i64,
    pub threads: i64,
    /// Every heap's committed bytes, held or not.
    pub committed: i64,
    pub private: i64,
    /// The recoveries state.sqlite keeps: a person's history, one row each, which nothing takes away but they.
    pub kept: i64,
    pub ticks: u64,
    pub files: BTreeMap<String, u64>,
    pub sizes: Vec<(&'static str, usize)>,
}

/// The loop's world: App, but for what the days turn.
struct Turned {
    app: App,
    side: Rc<Side>,
    events: Arc<Events>,
    store: Weak<Store>,
    settings: PathBuf,
    sizes: Sizes,
    asleep: Arc<Mutex<f64>>,
    style: usize,
    hour: usize,
    days: usize,
    due: Option<Due>,
    later: Vec<(f64, Later)>,
    answers: Answers,
    readings: Vec<Day>,
    pages: Vec<i64>,
    ticks: u64,
    /// The watcher's failures it recorded itself (`record_failure`), by label and class.
    recorded: RefCell<BTreeMap<String, usize>>,
    began: Instant,
    numbers: Option<car_watcher::numbers::Numbers>,
    quiet: f64,
    /// The hour from which a day's new blocks are sampled, to name what is held of them.
    name_from: Option<usize>,
    faults: bool,
    named: Vec<(usize, usize, String)>,
    /// Whether what the busiest moments hold is told (repeat/peak.rs).
    peaks: bool,
}

fn write_settings(file: &Path, style: usize) {
    std::fs::write(
        file,
        format!(
            "{{\"continuation_style\": \"{}\", \"show_tray\": true, \"retry_on_wake\": true}}",
            STYLES[style]
        ),
    )
    .expect("the settings");
}

impl Turned {
    fn sent(&self) -> u64 {
        self.side.sim.sends.load(Ordering::SeqCst)
    }

    fn failure(&mut self) {
        let now = self.side.clock.now();
        let thread = {
            let mut home = self.side.sim.home();
            let thread = home.new_id();
            home.fail_usage(&thread, now, now + 300.0);
            thread
        };
        if let Some(due) = self.due.as_mut() {
            due.thread = Some(thread);
        }
    }

    /// The hour's event happens. Whether the wake event was signalled.
    fn fire(&mut self, kind: &'static str) -> bool {
        let now = self.side.clock.now();
        self.due = Some(Due {
            kind,
            thread: None,
            sends: self.sent(),
            early: 0,
        });
        let code = match kind {
            "usage_limit" => {
                self.failure();
                return false;
            }
            "settings" => {
                self.style = (self.style + 1) % STYLES.len();
                write_settings(&self.settings, self.style);
                self.later.push((now + 45.0, Later::Failure));
                return false;
            }
            "app_cycle" => {
                self.side.sim.app.store(0, Ordering::SeqCst);
                self.later.push((now + 6.0, Later::Failure));
                self.later.push((now + 420.0, Later::Open));
                return false;
            }
            "wake" => {
                // This PC slept for half an hour, and Retry now is pressed as it comes back.
                self.side.clock.turn(SLEPT);
                *self.asleep.lock().unwrap() += SLEPT;
                return true;
            }
            "transient" => Some("serverOverloaded"),
            "unauthorized" => Some("unauthorized"),
            "bad_request" => Some("badRequest"),
            "other_error" => Some("other"),
            _ => None,
        };
        let thread = {
            let mut home = self.side.sim.home();
            let thread = home.new_id();
            match code {
                Some(code) => home.fail_with(&thread, now, code),
                None => home.complete(&thread, now),
            }
            thread
        };
        if let Some(due) = self.due.as_mut() {
            due.thread = Some(thread);
        }
        false
    }

    /// One answer of the state file, asked on a connection of the check's own with a cache of a few pages. What the
    /// check asks must not grow with the days: until 2026-12-24 it read every record whole once an hour, 7 KB each,
    /// just before the pages were read, and that was judged as the watcher's.
    fn asked<T: rusqlite::types::FromSql>(&self, sql: &str, with: &[&str]) -> Option<T> {
        let file = self.side.base.join("home").join("config/state.sqlite");
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
        let state = rusqlite::Connection::open_with_flags(file, flags).ok()?;
        state.busy_timeout(Duration::from_secs(10)).ok()?;
        state.execute_batch("PRAGMA cache_size=-32").ok()?;
        state
            .query_row(sql, rusqlite::params_from_iter(with), |row| row.get(0))
            .ok()
    }

    /// The state of the conversation's newest record.
    fn state_of(&self, thread: &str) -> Option<String> {
        self.asked(
            "SELECT state FROM interruptions WHERE thread_id=?1 ORDER BY detected_at DESC, interruption_id DESC LIMIT 1",
            &[thread],
        )
    }

    /// The hour is over: what its event came to.
    fn judge(&mut self) {
        let Some(due) = self.due.take() else { return };
        let sent = self.sent() - due.sends;
        let wanted = u64::from(RECOVERIES.contains(&due.kind));
        let state = due
            .thread
            .as_ref()
            .and_then(|thread| self.state_of(thread))
            .unwrap_or_default();
        // As soak.py's `check`: a recovery ends recovered with its one send, none of it while the app was closed; a
        // silence leaves nothing sent.
        let right = sent == wanted && due.early == 0 && (wanted == 0 || state == "recovered");
        if right {
            *self.answers.answered.entry(due.kind).or_default() += 1;
        } else {
            self.answers.wrong.push(format!(
                "day {} hour {}: {}: {sent} continuations, {} of them while the app was closed, and the state '{state}'",
                (self.hour - 1) / 24 + 1,
                (self.hour - 1) % 24,
                due.kind,
                due.early
            ));
        }
    }

    /// What the loop's next wait comes to: the clock goes on to the next thing that happens, or to the wait's end.
    fn turn(&mut self, seconds: f64) -> Fired {
        self.drained();
        let now = self.side.clock.now();
        let quiet = now - (BASE + (self.hour as f64 - 1.0) * HOUR) > BUSY;
        let until = now
            + if quiet {
                self.quiet.max(seconds)
            } else {
                seconds
            };
        loop {
            let now = self.side.clock.now();
            let hour_at = BASE + self.hour as f64 * HOUR;
            let next = self.later.iter().map(|(at, _)| *at).fold(hour_at, f64::min);
            if next > until {
                self.side.clock.turn((until - now).max(0.0));
                return Fired::Timeout;
            }
            self.side.clock.turn((next - now).max(0.0));
            if let Some(at) = self.later.iter().position(|(at, _)| *at <= next) {
                match self.later.remove(at).1 {
                    Later::Failure => self.failure(),
                    Later::Open => {
                        let early = self.sent() - self.due.as_ref().map_or(0, |due| due.sends);
                        if let Some(due) = self.due.as_mut() {
                            due.early = early;
                        }
                        self.side
                            .sim
                            .app
                            .store(1000 + 4 * self.hour as u64, Ordering::SeqCst);
                    }
                }
                continue;
            }
            self.judge();
            if self.hour > 0 && self.hour.is_multiple_of(DAY.len() / SAMPLES) {
                let busy = committed_now();
                let day = self.hour / DAY.len();
                if self.peaks {
                    // The last six hours of each day that is read.
                    let told = |day| READ.contains(&day) || day == self.days;
                    if self.hour.is_multiple_of(DAY.len()) && told(day) {
                        peak::turn(false);
                        peak::told(&format!("hour {}", self.hour), 30);
                    }
                    let next = self.hour + DAY.len() / SAMPLES;
                    if next.is_multiple_of(DAY.len()) && told(next / DAY.len()) {
                        peak::turn(true);
                    }
                }
                if self.hour.is_multiple_of(DAY.len())
                    && READ.contains(&day)
                    && let Ok(kept) = std::env::var("CAR_REPEAT_KEEP")
                {
                    copy(&self.side.base, &Path::new(&kept).join(day.to_string()));
                }
                let resting = if self.hour.is_multiple_of(DAY.len())
                    && (READ.contains(&day) || day == self.days)
                {
                    let read = self.read(day);
                    println!("    {}", told(&read, self.began.elapsed()));
                    let pages = read.committed;
                    self.readings.push(read);
                    pages
                } else {
                    std::thread::sleep(REST);
                    committed()
                };
                self.pages.push(resting);
                println!(
                    "    hour {}: committed {busy} before rest, {resting} after",
                    self.hour
                );
            }
            if std::env::var_os("CAR_REPEAT_SAY").is_some() {
                let took = self.began.elapsed().as_secs_f64();
                println!("    hour {}: {} ticks, {took:.1} s", self.hour, self.ticks);
            }
            if self.hour.is_multiple_of(24) {
                let day = self.hour / 24;
                if self.name_from.is_some_and(|from| from + 24 == self.hour) {
                    self.named = meter::sampled();
                }
                if day == self.days {
                    return Fired::Stop;
                }
            }
            if self.name_from == Some(self.hour) {
                meter::sample(SAMPLED);
            }
            let kind = DAY[self.hour % 24];
            self.hour += 1;
            let due = self.fire(kind);
            self.planted();
            if due {
                return Fired::Wake;
            }
        }
    }

    /// What the host does with the core's events: the icon is up, and each card is shown to its end.
    fn drained(&mut self) {
        while let Some(event) = self.events.next(Duration::ZERO) {
            let Value::Object(event) = &event else {
                continue;
            };
            passed("host event");
            // A notice's id is in its card, as the host reads it (src/gui/HostPump.cs).
            let id = match event.get("notice") {
                Some(Value::Object(card)) => card.get("id"),
                _ => None,
            };
            if let Some(notice) = id.and_then(|id| self.events.take_posted(id)) {
                car_watcher::notices::complete(&notice, &Value::Bool(true));
            }
        }
    }

    /// The faults planted beside each event (CAR_DAYS_FAULT): each the kind of one row of the verdict.
    fn planted(&mut self) {
        if !self.faults {
            return;
        }
        let home = self.side.base.join("home");
        std::fs::write(home.join(format!("config/left-{}.tmp", self.hour)), "left")
            .expect("a file");
        let mut log = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(home.join("logs/never-turned-over.log"))
            .expect("a log");
        std::io::Write::write_all(&mut log, &[b'x'; 100]).expect("a line");
        std::mem::forget(log);
        match self.hour {
            // A send nobody made, and one that Codex refuses.
            4 => {
                self.side.sim.sends.fetch_add(1, Ordering::SeqCst);
            }
            7 => self
                .side
                .sim
                .outcome
                .store(crate::world::NOT_STARTED, Ordering::SeqCst),
            8 => self
                .side
                .sim
                .outcome
                .store(crate::world::ACCEPTED, Ordering::SeqCst),
            _ => {}
        }
    }

    fn read(&mut self, day: usize) -> Day {
        // The notices' thread has gone, what it said is taken, and two readings are alike.
        std::thread::sleep(REST);
        self.drained();
        let store = self.store.upgrade();
        let cache = || {
            store
                .as_ref()
                .and_then(|store| store.cache_used())
                .unwrap_or(0)
        };
        let held = meter::settled(&cache);
        let committed = committed();
        let kept = self
            .asked("SELECT count(*) FROM interruptions", &[])
            .unwrap_or(0);
        Day {
            day,
            blocks: held.blocks,
            bytes: held.bytes,
            sqlite: held.sqlite,
            native: held.native,
            handles: held.handles,
            threads: car_platform::ownnumbers::threads().map_or(0, |n| n as i64),
            committed,
            kept,
            private: car_platform::ownprocess::memory().map_or(0, |(now, _)| now as i64),
            ticks: self.ticks,
            files: files(&self.side.base.join("home")),
            sizes: self.sizes.borrow().clone(),
        }
    }
}

fn committed_now() -> i64 {
    car_platform::ownnumbers::heap().expect("heap summary").1 as i64
}

/// Every heap's committed bytes, the least of five readings a fifth of a second apart: a heap gives pages back a
/// little after their blocks are freed, so one reading may still hold what the next has given back.
fn committed() -> i64 {
    (0..5)
        .map(|at| {
            if at > 0 {
                std::thread::sleep(Duration::from_millis(200));
            }
            committed_now()
        })
        .min()
        .unwrap_or(0)
}

/// What may grow, by name: the engine's own memories with a limit, whose entries a day adds and no twenty-four days fill
/// (each limit's own test fills it: repeat/events.rs BOUNDED). Any other of the sizes read may not grow at all.
pub const CAPPED: [(&str, usize); 9] = [
    ("passed_known", 20_000),
    ("skips_told", 20_000),
    ("announced", 4096),
    ("own_sends", 4096),
    ("no_trace", 4096),
    ("seen_queued", 4096),
    ("unadmitted", 512),
    ("loaded_cache", 512),
    ("back_refused", 512),
];

/// The most a day may add from the day before the last reading to the last, over what CAPPED's new entries hold.
pub struct Most {
    /// Blocks and bytes one new entry of CAPPED holds, its key and its share of the table included.
    pub entry: (i64, i64),
    pub blocks: i64,
    pub bytes: i64,
    pub sqlite: i64,
    /// What SQLite holds at any time over its connections' capped page caches.
    pub sqlite_at_rest: i64,
    pub native: i64,
    pub committed: i64,
    /// state.sqlite, a day, over what the recoveries it keeps take: its journal stands at its 5,000 entries.
    pub state: i64,
    /// state.sqlite for each recovery it keeps (`Day::kept`), with what the journal holds of it.
    pub recovery: i64,
    /// The state files, which grow by what they keep of each recovery.
    pub states: &'static [&'static str],
}

/// Each file of the home that may grow, and the most it may ever hold; any other may neither grow nor appear.
const CAPS: [(&str, u64); 4] = [
    (
        "logs/auto-resume.log",
        car_config::logbook::MAX_BYTES + 4096,
    ),
    (
        "logs/auto-resume.log.",
        car_config::logbook::MAX_BYTES + 4096,
    ),
    ("logs/numbers.log", car_watcher::numbers::LIMIT + 4096),
    ("logs/numbers.log.1", car_watcher::numbers::LIMIT + 4096),
];

/// What is wrong between two days' readings, after taking out the limited memories.
/// Committed pages have their own series of readings at rest.
pub fn judge(first: &Day, last: &Day, bound: &Most) -> Vec<String> {
    let days = (last.day - first.day) as i64;
    let mut wrong = Vec::new();
    let mut entries = 0;
    let before: BTreeMap<_, _> = first.sizes.iter().copied().collect();
    for (name, now) in &last.sizes {
        let was = before.get(name).copied().unwrap_or(0);
        match CAPPED.iter().find(|(capped, _)| capped == name) {
            Some((_, cap)) if *now <= *cap => entries += now.saturating_sub(was) as i64,
            Some((_, cap)) => wrong.push(format!("{name} holds {now}, over its limit of {cap}")),
            None if *now > was => wrong.push(format!("{name} rose from {was} to {now}")),
            None => {}
        }
    }
    let mut a_day = |what: &str, was: i64, now: i64, most: i64| {
        let grew = (now - was) / days;
        println!("    {what}: {was} -> {now}, {grew} a day (at most {most})");
        if grew > most {
            wrong.push(format!(
                "{what} grew by {grew} a day, from {was} on day {} to {now} on day {} (at most {most})",
                first.day, last.day
            ));
        }
    };
    println!("    {entries} new entries of the limited memories");
    a_day(
        "blocks",
        first.blocks,
        last.blocks,
        bound.blocks + entries * bound.entry.0 / days,
    );
    a_day(
        "bytes held",
        first.bytes,
        last.bytes,
        bound.bytes + entries * bound.entry.1 / days,
    );
    // SQLite's memory fills its connections' capped page caches as the files grow, slower each day, and stops at their
    // sum: what rises under `sqlite_at_rest` is a cache that has not yet filled, and only past it is growth (below).
    if last.sqlite > bound.sqlite_at_rest {
        a_day("sqlite", first.sqlite, last.sqlite, bound.sqlite);
    } else {
        println!(
            "    sqlite: {} -> {}, under its page caches' limit of {}",
            first.sqlite, last.sqlite, bound.sqlite_at_rest
        );
    }
    a_day("native", first.native, last.native, bound.native);
    a_day("handles", first.handles, last.handles, 0);
    a_day("threads", first.threads, last.threads, 0);
    let recoveries = (last.kept - first.kept) / days;
    println!(
        "    {recoveries} recoveries kept a day, {} in all",
        last.kept
    );
    // The states keep each recovery and may also have journals with limits of their own.
    for &state in bound.states {
        let size = |day: &Day| day.files.get(state).copied().unwrap_or(0) as i64;
        a_day(
            state,
            size(first),
            size(last),
            bound.state + recoveries * bound.recovery,
        );
    }
    // SQLite's memory over its capped page caches is the same on any day; a cache with no cap fills in the first.
    if last.sqlite > bound.sqlite_at_rest {
        wrong.push(format!(
            "sqlite holds {} over its page caches' limit (at most {})",
            last.sqlite, bound.sqlite_at_rest
        ));
    }
    for (name, now) in &last.files {
        let was = first.files.get(name).copied();
        let most = CAPS
            .iter()
            .find(|(capped, _)| {
                name == capped
                    || capped.ends_with('.')
                        && name.strip_prefix(capped).is_some_and(|number| {
                            number
                                .parse::<u32>()
                                .is_ok_and(|n| n <= car_config::logbook::BACKUP_COUNT)
                        })
            })
            .map(|(_, most)| *most);
        match (most, was) {
            (Some(most), _) if *now > most => {
                wrong.push(format!("{name} is {now} bytes, over its limit of {most}"));
            }
            (Some(_), _) => {}
            (None, None) => wrong.push(format!("{name} was not there on day {}", first.day)),
            // The settings the days write differ by the length of a word.
            (None, Some(was)) if !bound.states.contains(&name.as_str()) && *now > was + 16 => {
                wrong.push(format!("{name} grew from {was} to {now} bytes"));
            }
            _ => {}
        }
    }
    // The limits were met: each log turned over, as it does in weeks of a real day's lines.
    for name in ["logs/auto-resume.log.1", "logs/numbers.log.1"] {
        if !last.files.contains_key(name) {
            wrong.push(format!(
                "{name}: the log was never turned over, so its limit was not met"
            ));
        }
    }
    wrong
}

/// Every file under `root` by its path there, with its size.
pub fn files(root: &Path) -> BTreeMap<String, u64> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if let Ok(size) = std::fs::metadata(&path).map(|about| about.len()) {
                let name = path.strip_prefix(root).unwrap_or(&path);
                found.insert(name.to_string_lossy().replace('\\', "/"), size);
            }
        }
    }
    found
}

/// A whole folder, for the days kept (CAR_REPEAT_KEEP).
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a folder of its own");
    for entry in std::fs::read_dir(from).expect("the home").flatten() {
        let (path, there) = (entry.path(), to.join(entry.file_name()));
        if path.is_dir() {
            copy(&path, &there);
        } else {
            // A lock another handle holds is not the home's.
            let _ = std::fs::copy(&path, &there);
        }
    }
}

pub fn told(day: &Day, took: Duration) -> String {
    format!(
        "day {}: {} blocks, {} bytes held, sqlite {}, native {}, committed {}, private {}, {} handles, {} threads, {} \
         recoveries kept, {} ticks, {} files, {} bytes of files ({:.1} s)",
        day.day,
        day.blocks,
        day.bytes,
        day.sqlite,
        day.native,
        day.committed,
        day.private,
        day.handles,
        day.threads,
        day.kept,
        day.ticks,
        day.files.len(),
        day.files.values().sum::<u64>(),
        took.as_secs_f64()
    )
}

/// The journal stands at its limit from the first day on, as it does after weeks: the store then prunes as it writes.
fn fill_journal(base: &Path, now: f64) {
    let mut file = files(&base.join("home"))
        .into_keys()
        .filter(|name| name.ends_with("state.sqlite"));
    let file = base.join("home").join(file.next().expect("the state file"));
    let mut state = rusqlite::Connection::open(file).expect("the state file");
    let all = state.transaction().expect("a transaction");
    for number in 0..5_000 {
        all.execute(
            "INSERT INTO events (at, code, actor) VALUES (?1, 'detected', 'watcher')",
            [now - 86_400.0 + f64::from(number)],
        )
        .expect("an entry");
    }
    all.commit().expect("the entries");
}

impl HomesApp for Turned {
    fn values(&self) -> Value {
        self.app.values()
    }
    fn info(&self, line: &str) {
        self.app.info(line);
    }
    fn record_failure(&self, label: &str, failed: &Fault) {
        *self
            .recorded
            .borrow_mut()
            .entry(format!(
                "{label} failed ({} {})",
                failed.class(),
                failed.message()
            ))
            .or_default() += 1;
        self.app.record_failure(label, failed);
    }
    fn now(&mut self) -> f64 {
        self.side.clock.now()
    }
    fn monotonic(&mut self) -> f64 {
        self.side.clock.now() - BASE + 1_000_000.0
    }
    fn path_os(&self) -> Arc<dyn Os + Send + Sync> {
        self.app.path_os()
    }
    fn default_codex_exe(&mut self) -> Option<String> {
        self.app.default_codex_exe()
    }
    fn default_app_identity(&mut self) -> Res<Value> {
        self.app.default_app_identity()
    }
    fn default_lock_identity(&self) -> Option<String> {
        self.app.default_lock_identity()
    }
    fn codex_home(&self) -> String {
        self.app.codex_home()
    }
    fn extra_home_lock(&mut self, path: &str) -> Result<Box<dyn HeldLock>, Adapter> {
        self.app.extra_home_lock(path)
    }
    fn home_backend(&mut self, path: &str, exe: &str) -> Res<Box<dyn HomeBackend>> {
        self.app.home_backend(path, exe)
    }
    fn home_engine(
        &mut self,
        store: &Rc<Store>,
        path: &str,
        exe: &str,
        key: &str,
        held: Rc<RefCell<Box<dyn HeldLock>>>,
    ) -> Res<Box<dyn TickEngine>> {
        self.app.home_engine(store, path, exe, key, held)
    }
}

impl World for Turned {
    fn enter_mutex(&mut self) -> Result<bool, Adapter> {
        self.app.enter_mutex()
    }
    fn exit_mutex(&mut self) {
        self.app.exit_mutex();
    }
    fn enter_stop(&mut self) -> Result<(), Adapter> {
        self.app.enter_stop()
    }
    fn exit_stop(&mut self) {
        self.app.exit_stop();
    }
    fn enter_wake(&mut self) -> Result<(), Adapter> {
        self.app.enter_wake()
    }
    fn exit_wake(&mut self) {
        self.app.exit_wake();
    }
    fn enter_home_lock(&mut self) -> Result<(), Adapter> {
        self.app.enter_home_lock()
    }
    fn exit_home_lock(&mut self) {
        self.app.exit_home_lock();
    }
    fn wait_for(&mut self, _wake: bool, seconds: f64) -> Fired {
        self.turn(seconds)
    }
    fn sleep(&mut self, seconds: f64) {
        self.side.clock.turn(seconds);
    }
    fn pid(&self) -> u32 {
        self.app.pid()
    }
    fn session_id(&mut self) -> String {
        self.app.session_id()
    }
    fn clock_text(&self, seconds: f64) -> String {
        self.app.clock_text(seconds)
    }
    fn version(&self) -> String {
        World::version(&self.app)
    }
    fn state_dir(&self) -> String {
        self.app.state_dir()
    }
    fn edition_badge(&self) -> Option<String> {
        self.app.edition_badge()
    }
    fn open_store(&mut self) -> Res<(Rc<Store>, Option<i64>)> {
        let (store, from) = self.app.open_store()?;
        store.set_enabled(true, self.side.clock.now())?;
        self.store = Rc::downgrade(&store);
        if self.hour == 0 {
            fill_journal(&self.side.base, self.side.clock.now());
        }
        Ok((store, from))
    }
    fn engine_moved(&mut self) -> bool {
        self.app.engine_moved()
    }
    fn engine(&mut self, store: &Rc<Store>) -> Res<Box<dyn TickEngine>> {
        World::engine(&mut self.app, store)
    }
    fn compatibility_tick(&mut self) {
        self.app.compatibility_tick();
    }
    fn refresh_settings(&mut self, engine: Option<Reload<'_>>) {
        self.app.refresh_settings(engine);
    }
    fn engine_state(&self) -> String {
        self.app.engine_state()
    }
    fn managed(&self) -> Managed {
        World::managed(&self.app)
    }
    fn settings_good(&self) -> bool {
        self.app.settings_good()
    }
    fn failure_baseline(&mut self) {
        self.app.failure_baseline();
    }
    fn sweep_set_aside(&mut self) -> Res<()> {
        self.app.sweep_set_aside()
    }
    fn new_health(&mut self) -> Res<Health> {
        let clock = self.side.clock.clone();
        Ok(Health::new(
            &self.app.paths.status_file,
            &World::version(&self.app),
            Box::new(ThisProcess),
            Box::new(move || clock.now()),
        ))
    }
    fn new_waking(&mut self) -> Option<Waking> {
        let clock = self.side.clock.clone();
        Some(Waking::new(
            Box::new(Power {
                clock: self.side.clock.clone(),
                asleep: Arc::clone(&self.asleep),
            }),
            Arc::new(|| Ok(())),
            Box::new(move || clock.now()),
        ))
    }
    fn new_afterwork(&mut self) -> Res<AfterWork> {
        let clock = self.side.clock.clone();
        let host = car_control::host::SystemHost::new(&self.side.base.to_string_lossy());
        Ok(AfterWork::new(
            Box::new(car_control::Control::new(
                self.app.paths.clone(),
                Arc::new(host),
                Arc::new(Guarded::null()),
            )),
            Box::new(ThisPowerdown),
            Box::new(move || clock.now()),
        ))
    }
    fn watcher_notice(&self, event: &str, detail: Map, last: bool) -> Res<()> {
        self.app.watcher_notice(event, detail, last)
    }
    fn numbers(&mut self) -> Option<f64> {
        let now = self.monotonic();
        let wall = self.side.clock.now();
        let logs = &self.app.paths.logs_dir;
        let numbers = self.numbers.get_or_insert_with(|| {
            car_watcher::numbers::Numbers::new(
                logs,
                "0.0.0",
                false,
                &car_watcher::numbers::COUNTS,
                Box::new(car_watcher::numbers::ThisProcess),
                now,
            )
        });
        Some(numbers.look(now, wall))
    }
    fn start_tray(&mut self) -> bool {
        self.app.start_tray()
    }
    fn update_tray(&mut self, store: &Store, blocked: bool) {
        self.ticks += 1;
        self.app.update_tray(store, blocked);
    }
    fn edition_surface(&mut self, store: &Store) {
        self.app.edition_surface(store);
    }
    fn stop_tray(&mut self) {
        self.app.stop_tray();
    }
    fn os(&self) -> Arc<dyn Os + Send + Sync> {
        World::os(&self.app)
    }
    fn log_clock(&self) -> &dyn car_config::logbook::Clock {
        self.app.log_clock()
    }
    fn app_runs(&mut self) -> Option<bool> {
        Some(self.side.sim.app.load(Ordering::SeqCst) != 0)
    }
    fn recovery_facts(&mut self, store: &Store, engine: &mut dyn TickEngine) -> Res<RecoveryFacts> {
        World::recovery_facts(&mut self.app, store, engine)
    }
    fn layout(&mut self) -> Res<Value> {
        self.app.layout()
    }
    fn write_self_check(&mut self, written: &Value) -> Res<()> {
        self.app.write_self_check(written)
    }
}

// ------------------------------------------------------------------ the days

pub struct Lived {
    /// What the loop ended with, after the last day's stop.
    pub code: i32,
    pub answers: Answers,
    pub readings: Vec<Day>,
    pub pages: Vec<i64>,
    pub recorded: BTreeMap<String, usize>,
    /// What the last day's sampled blocks still held come from: blocks, bytes, frames.
    pub named: Vec<(usize, usize, String)>,
    pub took: Duration,
}

/// What every fault planted in two days must be answered with: the start of one line each.
const ANSWERED: [&str; 8] = [
    "committed grew by",
    "blocks grew by",
    "bytes held grew by",
    "handles grew by",
    "config/left-",
    "logs/never-turned-over.log",
    "day 1 hour 3: usage_limit: 2 continuations",
    "day 1 hour 6: usage_limit: 3 continuations",
];

/// At the end of a busy hour the segment heap still has pages it will soon give back.
/// In one clean advanced run 23 of 24 such readings rose by more than 100,000 from day
/// three to four. Take the four rests at the same times every day, after the event.
///
/// Compare daily minima after warm-up: pages returned even once that day
/// were not tied up all day. A bad minimum can affect only
/// 16 of the 136 day-to-day slopes in days 8..24. Adding k bytes a day adds
/// k to every slope. Two-day probes have only one pair of days, so compare
/// the four matching times instead.
///
/// Also charge a table that arrived once and stayed against the same budget
/// over the whole interval, or over eight days of a longer one: more days
/// read must not let a larger table by. At each day boundary discard the
/// highest reading before it and the lowest after it. Only a gap between the
/// two remaining ranges counts. A single spike or dip cannot open such a gap
/// on a flat heap.
///
/// Twenty-four days since v0.6.29-beta.4, sixteen and eight before: over days 4..8 one source scored 59,392 and 158,378
/// a day (GitHub, 2026-12-23), over days 8..16 the sources of three days between 0 and 123,562 (to 2026-12-26), while
/// what they held grew by the same 14,400 a day, because the pages at rest move by up to 1.9 MB within a day. Four runs
/// of 37 to 48 days (committed_long.txt) say what is left once that movement is spread out: 23,000 to 39,000 a day,
/// 15,000 of it recoveries kept. Over spans of 8 days 4 of their 111 windows passed the limit, of 12 days none of 95
/// but one came to 89,656, of 16 days none of 79 passed 54,886. The limit is the one it always was.
fn daily_growth(pages: &[i64]) -> i64 {
    assert!(pages.len() >= 2 * SAMPLES && pages.len().is_multiple_of(SAMPLES));
    let first = (pages.len() / SAMPLES / 2).saturating_sub(1).min(WARM);
    let rested = &pages[first * SAMPLES..];
    let (days, _) = rested.as_chunks::<SAMPLES>();
    let lows: Vec<_> = days.iter().map(|day| *day.iter().min().unwrap()).collect();
    let span = lows.len() - 1;
    let mut slopes = Vec::new();
    if span == 1 {
        slopes.extend((0..SAMPLES).map(|slot| rested[slot + SAMPLES] - rested[slot]));
    } else {
        for end in 1..=span {
            for start in 0..end {
                slopes.push((lows[end] - lows[start]).div_euclid((end - start) as i64));
            }
        }
    }
    slopes.sort_unstable();
    let mut grew = slopes[(slopes.len() - 1) / 2];
    for day in 1..=span {
        let (before, after) = rested.split_at(day * SAMPLES);
        let mut before = before.to_vec();
        let mut after = after.to_vec();
        before.sort_unstable();
        after.sort_unstable();
        let step = after[1] - before[before.len() - 2];
        grew = grew.max(step.div_euclid(span.min(8) as i64));
    }
    grew
}

fn committed_growth(pages: &[i64], most: i64) -> Option<String> {
    let grew = daily_growth(pages);
    let count = pages.len();
    println!(
        "    committed: {grew} a day by trend or lasting step ({count} rested readings, at most {most})"
    );
    (grew > most).then(|| {
        format!("committed grew by {grew} a day over {count} rested readings (at most {most})")
    })
}

#[test]
fn steady_growth_and_a_late_table_survive_one_bad_reading() {
    for days in [2, 8, 16, 24] {
        for rate in [0, 100_000, 100_001, 206_848, 226_304] {
            let mut samples: Vec<_> = (0..days * SAMPLES)
                .map(|i| 2_000_000 + (i % SAMPLES) as i64 * 4096 + rate * (i / SAMPLES) as i64)
                .collect();
            for step in [0, 1 << 20] {
                for value in &mut samples[(days - 1) * SAMPLES..] {
                    *value += step;
                }
                for at in 0..samples.len() {
                    let actual = samples[at];
                    for bad in [0, 64 << 20] {
                        samples[at] = bad;
                        if step == 0 {
                            assert_eq!(daily_growth(&samples), rate);
                        } else {
                            assert!(daily_growth(&samples) > 100_000);
                        }
                    }
                    samples[at] = actual;
                }
            }
        }
    }
}

/// The four long runs: every twenty-four days in a row of them are under the limit, and are over it with 100,000 a day more.
#[test]
fn long_runs_pass_from_any_day_and_fail_with_a_leak() {
    let mut read = 0;
    for trace in include_str!("committed_long.txt").lines() {
        let pages = trace.split_whitespace().skip(1);
        let pages: Vec<i64> = pages.map(|v| v.parse::<i64>().unwrap() * 1024).collect();
        assert_eq!(pages.len() % SAMPLES, 0);
        for from in (0..=pages.len() - 24 * SAMPLES).step_by(SAMPLES) {
            let window = &pages[from..from + 24 * SAMPLES];
            let grew = daily_growth(window);
            assert!(
                grew <= 60_000,
                "{trace:.12} from day {}: {grew}",
                from / SAMPLES
            );
            let rising: Vec<_> = window
                .iter()
                .enumerate()
                .map(|(i, page)| page + (i / SAMPLES) as i64 * 100_000)
                .collect();
            assert!(daily_growth(&rising) > 100_000);
            read += 1;
        }
    }
    assert!(read > 70, "{read}");
}

#[test]
fn a_high_day_that_returns_to_baseline_is_not_a_lasting_step() {
    for pulse in 3..7 {
        let mut pages = [2_000_000; SAMPLES * 8];
        pages[pulse * SAMPLES..(pulse + 1) * SAMPLES].fill(4_000_000);
        assert_eq!(daily_growth(&pages), 0);
        for (index, value) in pages.iter_mut().enumerate() {
            *value += (index / SAMPLES) as i64 * 100_001;
        }
        assert_eq!(daily_growth(&pages), 100_001);
    }
}

/// Four rested samples per day, in KiB. These are heap controls only: shortened
/// ticks (60 s busy, 1,800 s quiet) kept 128 recoveries but missed event deadlines.
/// The labels describe the extra busy measurements. Every trace includes
/// the same four rests regardless of how often the busy heap was read.
/// The full runs recorded only four midnights. Replay them at those exact times
/// in the controls, without interpolating the other 28 readings.
/// The six segment traces scored 28,672..66,560 bytes/day (88,064 at worst
/// with one reading replaced). The two defaults scored 240,640 and 377,856.
#[test]
fn recorded_committed_pages() {
    let endpoints = [
        // 50837432401 and 50877290238, standard then advanced
        [2_109_440, 2_101_248, 2_265_088, 2_359_296],
        [3_997_696, 3_739_648, 5_210_112, 4_177_920],
        [2_183_168, 2_150_400, 2_265_088, 3_489_792],
        [4_968_448, 3_821_568, 4_108_288, 6_086_656],
        // Local standard runs, two on each heap.
        [2_240_512, 2_338_816, 2_740_224, 2_564_096],
        [2_224_128, 2_375_680, 2_535_424, 2_662_400],
        [4_644_864, 5_349_376, 6_045_696, 6_647_808],
        [5_042_176, 5_570_560, 6_397_952, 6_942_720],
    ];
    for trace in include_str!("committed.txt").lines() {
        let mut fields = trace.split_whitespace();
        let name = fields.next().unwrap();
        let mut pages: Vec<_> = fields.map(|v| v.parse::<i64>().unwrap() * 1024).collect();
        assert_eq!(pages.len(), 8 * SAMPLES);
        let default = name.contains("default");
        let failed = |samples: &[i64]| daily_growth(samples) > 100_000;
        assert_eq!(failed(&pages), default, "{name}: {}", daily_growth(&pages));
        let check_outliers = |series: &mut [i64], expected| {
            for at in 0..series.len() {
                let saved = series[at];
                for bad in [0, 64 << 20] {
                    series[at] = bad;
                    assert_eq!(failed(series), expected, "{name}: reading {at}");
                }
                series[at] = saved;
            }
        };
        check_outliers(&mut pages, default);
        let runs = if default {
            &endpoints[6..]
        } else {
            &endpoints[..6]
        };
        for series in runs {
            let mut replay = pages.clone();
            for (day, value) in [1, 2, 4, 8].into_iter().zip(series) {
                replay[day * SAMPLES - 1] = *value;
            }
            assert_eq!(failed(&replay), default, "{name}: {series:?}");
        }
        if !default {
            // Smallest rate found on all six traces, then with any single
            // replacement below, then the two historical default-heap rates.
            for rate in [71_329, 132_769, 206_848, 226_304] {
                let mut rising: Vec<_> = pages
                    .iter()
                    .enumerate()
                    .map(|(i, value)| value + (i / SAMPLES) as i64 * rate)
                    .collect();
                assert_eq!(daily_growth(&rising), daily_growth(&pages) + rate);
                assert!(failed(&rising), "{name}: {rate}");
                if rate >= 132_769 {
                    check_outliers(&mut rising, true);
                }
            }
        }
    }
}

/// Two days' worth of samples after the watcher stops. Keep exactly the same blocks and bytes at
/// each reading, but spread the blocks over an increasing number of pages. All intervening blocks are
/// freed before HeapSummary runs. This exercises actual fragmentation independently of the tick leak.
fn fragmented() -> Vec<i64> {
    const PINS: usize = 128;
    let mut held = Vec::with_capacity(PINS);
    let mut samples = Vec::with_capacity(2 * SAMPLES);
    for step in 0..2 * SAMPLES {
        let spacing = 1 + 6 * step;
        let mut blocks: Vec<_> = (0..spacing * PINS)
            .map(|_| Box::new([0_u8; 1024]))
            .collect();
        blocks.sort_unstable_by_key(|block| block.as_ptr());
        held.clear();
        held.extend(blocks.into_iter().step_by(spacing));
        assert_eq!(held.len(), PINS);
        std::thread::sleep(REST);
        samples.push(committed());
        std::hint::black_box(&held);
    }
    println!("    committed with {PINS} KiB spread over more pages: {samples:?}");
    samples
}

/// The whole check for one edition, from a program of one test. It runs itself again on the host's own heap: twenty-four days
/// that are judged, and two with the faults planted, each of which must be named.
pub fn check(edition: &str, plug: &Plug, bound: &Most) {
    if crate::heap::mine().is_none() {
        let heap = std::env::var("CAR_REPEAT_DAYS_HEAP").unwrap_or_else(|_| "segment".into());
        let only = std::env::var("CAR_REPEAT_ONLY").unwrap_or_default();
        let runs: Vec<_> = ["days", "faults"]
            .into_iter()
            .filter(|run| only.is_empty() || only == *run)
            .collect();
        let alone = meter::asked(
            "CAR_REPEAT_JOBS",
            u64::from(std::env::var_os("CI").is_some()) + 1,
        );
        let one = |run: &str| crate::heap::again(&heap, &[("CAR_REPEAT_ONLY", run)]).0;
        let failed: Vec<&str> = if alone > 1 {
            std::thread::scope(|scope| {
                let running: Vec<_> = runs
                    .iter()
                    .map(|run| (*run, scope.spawn(|| one(run))))
                    .collect();
                running
                    .into_iter()
                    .filter_map(|(run, done)| (!done.join().unwrap_or(false)).then_some(run))
                    .collect()
            })
        } else {
            runs.into_iter().filter(|run| !one(run)).collect()
        };
        assert!(failed.is_empty(), "{edition}: failed: {failed:?}");
        return;
    }
    no_pc(edition);
    let faults = std::env::var("CAR_REPEAT_ONLY").as_deref() == Ok("faults");
    let days = meter::asked("CAR_REPEAT_DAYS", if faults { 2 } else { 24 }) as usize;
    if faults {
        meter::plant("tick");
    }
    let lived = live(edition, days, faults, plug);
    let mut wrong = lived.answers.wrong;
    let misses = wrong.len();
    if lived.code != 0 {
        wrong.push(format!("the loop ended with {}", lived.code));
    }
    wrong.extend(
        lived
            .recorded
            .iter()
            .map(|(what, n)| format!("{n} times: {what}")),
    );
    let answered: usize = lived.answers.answered.values().sum();
    println!("    answered: {:?}", lived.answers.answered);
    if answered + misses < days * DAY.len() {
        wrong.push(format!(
            "{answered} of {} events answered",
            days * DAY.len()
        ));
    }
    for day in &lived.readings {
        println!("    day {} files: {:?}", day.day, day.files);
        println!(
            "    day {} sizes: {:?}",
            day.day,
            day.sizes
                .iter()
                .filter(|(_, size)| *size > 0)
                .collect::<Vec<_>>()
        );
    }
    for (blocks, bytes, frames) in lived.named.iter().take(40) {
        println!("    held of the last day: {blocks} blocks, {bytes} bytes: {frames}");
    }
    if meter::asked("CAR_REPEAT_FROM", 0) > 0 {
        println!("    a part of the days, read and not judged: {wrong:#?}");
        return;
    }
    let at = lived.readings.len();
    wrong.extend(judge(
        &lived.readings[at - 2],
        &lived.readings[at - 1],
        bound,
    ));
    println!(
        "{edition}: {days} days in {:.0} s, {:.0} s a day",
        lived.took.as_secs_f64(),
        lived.took.as_secs_f64() / days as f64
    );
    assert_eq!(lived.pages.len(), days * SAMPLES);
    if faults {
        // The two-day tick leak also moves committed pages, unpredictably. Require the separate
        // constant-payload plant itself to trip the same rule as the live days.
        wrong.extend(committed_growth(&fragmented(), bound.committed));
    } else {
        wrong.extend(committed_growth(&lived.pages, bound.committed));
        wrong.extend(filled_caches());
    }
    for each in &wrong {
        println!("    {}{each}", if faults { "caught: " } else { "WRONG: " });
    }
    if faults {
        let missed: Vec<_> = ANSWERED
            .iter()
            .filter(|start| !wrong.iter().any(|line| line.starts_with(*start)))
            .collect();
        assert!(missed.is_empty(), "planted and not found: {missed:?}");
    } else {
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}

/// A ledger reads a file larger than either cache, as a long-lived installation eventually does. The simulated days
/// start with a small ledger file, so their readings alone cannot tell a capped cache from SQLite's default 2 MiB.
/// Read the file again after the first claim has attached it and core has had its chance to cap it.
fn filled_caches() -> Option<String> {
    use car_policy::plug::{Alternative, Answer, Hook, Ledger, Plug, Point};

    struct NoLinks;
    impl car_store::session::Links for NoLinks {
        fn is_symlink(&self, _path: &Path) -> bool {
            false
        }
    }

    struct Attaches(String, Arc<std::sync::atomic::AtomicUsize>);
    impl Plug for Attaches {
        fn claim_ledger(
            &self,
            connection: &mut dyn Ledger,
            _record: &Value,
            _now: f64,
            _carried: &[Point],
        ) -> Hook<Alternative> {
            let listed = connection
                .execute("PRAGMA database_list", &[])
                .expect("the list");
            if !listed.iter().any(|row| row[1] == Value::from("plugged")) {
                connection
                    .execute(&format!("ATTACH DATABASE '{}' AS plugged", self.0), &[])
                    .expect("attached");
            }
            let read = connection
                .execute("SELECT COUNT(*), SUM(LENGTH(body)) FROM plugged.big", &[])
                .expect("read");
            assert_eq!(read, vec![vec![Value::from(1000), Value::from(3_000_000)]]);
            self.1.fetch_add(1, Ordering::SeqCst);
            Ok(Answer::Defer)
        }
    }

    let folder = std::env::temp_dir().join(format!("car-days-cache-{}", std::process::id()));
    std::fs::create_dir(&folder).expect("a scratch folder");
    let file = folder.join("plugged.sqlite");
    let own = rusqlite::Connection::open(&file).expect("the ledger file");
    own.execute_batch(
        "CREATE TABLE big (body BLOB NOT NULL); \
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1000) \
         INSERT INTO big SELECT zeroblob(3000) FROM n;",
    )
    .expect("three megabytes");
    drop(own);
    let store = Store::open(&folder, Arc::new(NoLinks)).expect("a store");
    store.set_enabled(true, BASE).expect("recovery on");
    let scans = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let plug = Guarded::new(Box::new(Attaches(
        file.to_string_lossy().replace('\'', "''"),
        Arc::clone(&scans),
    )));
    let mut held = 0;
    for claim in 1..=2 {
        let mut record = Map::new();
        record.insert(
            car_machine::json::Str::new("record_id"),
            Value::from(format!("rec-{claim}").as_str()),
        );
        record.insert(
            car_machine::json::Str::new("thread_id"),
            Value::from(format!("0a1b2c3d-0001-7000-8000-00000000000{claim}").as_str()),
        );
        let claimed = store
            .reserve_record(&record, BASE, &plug, None)
            .expect("the claim");
        assert!(claimed.0, "{claimed:?}");
        assert_eq!(
            scans.load(Ordering::SeqCst),
            claim,
            "each claim read the whole file"
        );
        held = store.cache_used().expect("the connection's cache");
        println!("    sqlite: claim {claim}, {held} bytes in both page caches");
    }
    drop(store);
    std::fs::remove_dir_all(&folder).expect("the scratch folder is removed");
    // Two page caches of 256 KiB each, with their headers (as meter::CACHE_CAP allows 300 KiB for one).
    let most = 600 * 1024;
    (held > most).then(|| format!("sqlite holds {held} in two filled page caches (at most {most})"))
}

/// `days` days in a scratch installation of its own.
pub fn live(name: &str, days: usize, faults: bool, plug: &Plug) -> Lived {
    let peaks = std::env::var_os("CAR_REPEAT_PEAK").is_some();
    if peaks {
        peak::start();
    }
    // CAR_REPEAT_BASE names the folder, so that the days one run kept (CAR_REPEAT_KEEP) can go on in another, from
    // CAR_REPEAT_FROM on: Codex's databases hold its whole paths. `days` counts from the first day of all.
    let lived = meter::asked("CAR_REPEAT_FROM", 0) as usize;
    assert!(
        lived < days,
        "CAR_REPEAT_FROM must be earlier than the last day"
    );
    // Only a folder made here is ever used or removed. A process id comes back, and a run that was to fail leaves its
    // folder: the name made here is the first one nobody has; a named one must be new.
    let base = match std::env::var_os("CAR_REPEAT_BASE") {
        Some(named) => {
            let named = PathBuf::from(named);
            std::fs::create_dir(&named).expect("CAR_REPEAT_BASE must name a new scratch folder");
            named
        }
        None => (0..1000)
            .map(|turn| {
                std::env::temp_dir().join(format!("car-days-{name}-{}-{turn}", std::process::id()))
            })
            .find(|folder| std::fs::create_dir(folder).is_ok())
            .expect("a new scratch folder"),
    };
    let home = base.join("home");
    let side = Rc::new(if lived == 0 {
        std::fs::create_dir_all(home.join("config")).expect("a scratch home");
        Side::at(&base, BASE)
    } else {
        let kept = std::env::var("CAR_REPEAT_KEPT").expect("where the days are kept");
        copy(&Path::new(&kept).join(lived.to_string()), &base);
        let made = lived as u64 * 1_000_000;
        let codex = crate::world::CodexHome::lived(&base.join("codex"), made);
        let start = BASE + (lived * DAY.len()) as f64 * HOUR;
        Side::over(&base, start, codex, Vec::new())
    });
    let project = base.to_string_lossy().into_owned();
    let paths = car_watcher::app::paths(Some(&home.to_string_lossy()), &project).expect("paths");
    let settings = PathBuf::from(&paths.settings_file);
    // The files that have a limit begin a little under it: the first day crosses it, and the others go on.
    std::fs::create_dir_all(&paths.logs_dir).expect("logs");
    let line = "2028-09-05 00:00:00 +00:00 a line of the days before\n";
    for (file, limit) in [
        (
            PathBuf::from(&paths.log_file),
            car_config::logbook::MAX_BYTES,
        ),
        (
            Path::new(&paths.logs_dir).join(car_watcher::numbers::FILE),
            car_watcher::numbers::LIMIT,
        ),
    ] {
        if lived > 0 {
            continue;
        }
        let room = limit as usize - 3000;
        std::fs::write(file, line.repeat(room / line.len())).expect("a log");
    }
    let sizes: Sizes = Rc::default();
    let events = Arc::new(Events::new());
    events.tray_started(true);
    events.closed();
    events.attach_cards();
    write_settings(&settings, 0);
    let app = App::new(Start {
        paths,
        project_root: project.clone(),
        codex_home: side.codex().to_string_lossy().into_owned(),
        plug: plug(&base, &side.codex(), side.clock.clone()),
        host: Arc::new(car_control::host::SystemHost::new(&project)),
        events: Arc::clone(&events),
        maker: Box::new(Maker {
            side: Rc::clone(&side),
            bound: None,
            sizes: Rc::clone(&sizes),
        }),
        popup: car_watcher::surface::new_popup(),
    });
    let mut world = Turned {
        app,
        side,
        events,
        store: Weak::new(),
        settings,
        sizes,
        asleep: Arc::default(),
        style: 0,
        hour: lived * DAY.len(),
        days,
        due: None,
        later: Vec::new(),
        answers: Answers::default(),
        readings: Vec::new(),
        pages: Vec::with_capacity(days * SAMPLES),
        ticks: 0,
        recorded: RefCell::default(),
        began: Instant::now(),
        numbers: None,
        quiet: meter::asked("CAR_REPEAT_QUIET", QUIET) as f64,
        name_from: std::env::var_os("CAR_REPEAT_NAME").map(|_| (days - 1) * 24),
        named: Vec::new(),
        faults,
        peaks,
    };
    let code = watchloop::run(&mut world, &mut Loop::new(), false, None);
    let lived = Lived {
        code,
        named: std::mem::take(&mut world.named),
        answers: std::mem::take(&mut world.answers),
        readings: std::mem::take(&mut world.readings),
        pages: std::mem::take(&mut world.pages),
        recorded: world.recorded.take(),
        took: world.began.elapsed(),
    };
    drop(world);
    let _ = std::fs::remove_dir_all(&base);
    lived
}
