//! `agy usage` in the background (`quota.QuotaReader`): a look never waits for it.
//!
//! Measured on a busy PC (2026-12-30): 8 to 30 seconds, where Python gives up at 30 and says nothing for its next 15 minutes.
//! So one reading may take [`USAGE_LIMIT`], a failed one is tried a second time by itself, and why it failed is kept.
use crate::{
    process::Program,
    usage::{LiveQuota, USAGE_LIMIT, is_successful, said},
};
use antigravity_io::{clock::Clock, meter::Reading};
use app_antigravity::{cli::gate::READING_SECONDS, quota::QuotaReason};
use app_contract::ids::Time;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// How old a reading may be to be shown at all, with its age (`quota.STALE_SECONDS`), and to hold a send back where it says
/// that nothing is left. None this old opens one.
pub const STALE_SECONDS: f64 = 1200.0;
/// How long after a failure the second try begins.
const SECOND_TRY: Duration = Duration::from_secs(60);

/// Why the last try gave no reading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trouble {
    pub reason: QuotaReason,
    pub at: Time,
}

/// What is known now, for the window to show and for a look to wait on.
#[derive(Clone, Debug)]
pub struct Glance {
    /// The last good reading, at most [`STALE_SECONDS`] old. Its `age` is always given.
    pub reading: Option<LiveQuota>,
    /// Whether one is being taken now, the wait for a second try included.
    pub refreshing: bool,
    /// Kept until a reading succeeds.
    pub trouble: Option<Trouble>,
}
impl Glance {
    /// What a send may go by: a reading of the last 300 seconds, or why there is none. Where the wait is for something
    /// first seen at `since`, one from before it is none (`livequota._oldest_reading`).
    ///
    /// Without such a wait an older one that says nothing is left still holds its pool until the next came or failed
    /// (`QuotaReader.read`): a limit's own reset has passed then, and the weekly quota may be what is used up.
    pub fn fresh(&self, now: Time, since: Option<Time>) -> (Reading, Time) {
        match &self.reading {
            Some(live) if usable(live, READING_SECONDS, since) => {
                (live.reading.clone(), live.read_at)
            }
            _ => {
                let why = match self.trouble {
                    Some(trouble) if !self.refreshing => trouble.reason,
                    _ => QuotaReason::AgyReadingPending,
                };
                let held = self.reading.as_ref();
                held.filter(|_| since.is_none() && self.trouble.is_none())
                    .and_then(|live| Some((live.reading.used_up(why)?, live.read_at)))
                    .unwrap_or_else(|| (Reading::missing(why, now), now))
            }
        }
    }
}

fn usable(live: &LiveQuota, longest: f64, since: Option<Time>) -> bool {
    live.age.is_some_and(|age| age <= longest) && since.is_none_or(|since| live.read_at >= since)
}

#[derive(Default)]
struct State {
    running: bool,
    trouble: Option<Trouble>,
}
struct Shared(Mutex<State>);
impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}
/// Ends the reading however its thread ends.
struct Running(Arc<Shared>);
impl Running {
    fn begin(shared: &Arc<Shared>) -> Option<Self> {
        let mut state = shared.state();
        if state.running {
            return None;
        }
        state.running = true;
        Some(Self(Arc::clone(shared)))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.state().running = false;
    }
}

pub struct QuotaReader<'a> {
    program: Arc<Program>,
    clock: &'a dyn Clock,
    second_try: Duration,
    shared: Arc<Shared>,
}
impl<'a> QuotaReader<'a> {
    pub fn new(program: Arc<Program>, clock: &'a dyn Clock) -> Self {
        Self {
            program,
            clock,
            second_try: SECOND_TRY,
            shared: Arc::new(Shared(Mutex::default())),
        }
    }
    pub fn with_second_try(mut self, after: Duration) -> Self {
        self.second_try = after;
        self
    }
    /// What is held, starting nothing (`QuotaReader.newest`).
    pub fn newest(&self) -> Glance {
        let state = self.shared.state();
        Glance {
            reading: Time::new(self.clock.wall())
                .and_then(|now| self.program.held(now, STALE_SECONDS)),
            refreshing: state.running,
            trouble: state.trouble,
        }
    }
    /// What is held. One older than `longest` seconds, or than 300, starts a refresh unless one runs
    /// (`QuotaReader.read`).
    pub fn read(&self, longest: Option<f64>) -> Glance {
        self.ask(longest, None)
    }
    /// The same for a wait that began at `since`: a reading from before it starts another at once.
    pub fn read_since(&self, since: Option<Time>) -> Glance {
        self.ask(None, since)
    }
    fn ask(&self, longest: Option<f64>, since: Option<Time>) -> Glance {
        let found = self.newest();
        let longest = longest.map_or(READING_SECONDS, |limit| limit.min(READING_SECONDS));
        if found
            .reading
            .as_ref()
            .is_some_and(|live| usable(live, longest, since))
        {
            return found;
        }
        if let Some(now) = Time::new(self.clock.wall()) {
            self.start(now);
        }
        // Not read again: the answer of this look is what stood before it.
        let refreshing = self.shared.state().running;
        Glance {
            refreshing,
            ..found
        }
    }
    fn start(&self, now: Time) {
        let Some(running) = Running::begin(&self.shared) else {
            return;
        };
        let (program, second_try) = (Arc::clone(&self.program), self.second_try);
        // A thread that cannot be started drops `running` with its closure.
        let _ = thread::Builder::new()
            .name("agy-usage".into())
            .spawn(move || {
                let begun = Instant::now();
                let tell = |reading: &Reading, at: Time| {
                    let reason = said(reading);
                    // Another process is reading: nothing is known of how it ends.
                    if reason != QuotaReason::AgyReadingPending {
                        running.0.state().trouble =
                            (!is_successful(reading)).then_some(Trouble { reason, at });
                    }
                };
                let asked = program.ask_first(now, USAGE_LIMIT);
                tell(&asked.reading, now);
                if !asked.worth_another {
                    return;
                }
                thread::sleep(second_try);
                if let Some(at) = Time::new(now.seconds() + begun.elapsed().as_secs_f64()) {
                    tell(&program.ask_again(at, USAGE_LIMIT), at);
                }
            });
    }
}

#[test]
fn a_refresh_whose_thread_never_started_can_be_tried_again() {
    let shared = Arc::new(Shared(Mutex::default()));
    let guard = Running::begin(&shared).unwrap();
    let work = move || drop(guard);
    assert!(Running::begin(&shared).is_none());
    // Builder::spawn drops the closure on refusal. No worker body runs.
    drop(work);
    assert!(!shared.state().running);
    assert!(Running::begin(&shared).is_some());
}
