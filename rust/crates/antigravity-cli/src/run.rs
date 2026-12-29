//! Lifecycle of one live `agy` run: atomic live count, hour ceiling, `tend`, `stop` and `Drop`
//! (`CliBackend._follow`, `tend`, `close`).
use crate::job::{Stopper, Tree};
use app_antigravity::cli::run::{self, RunEnd, Waited};
use app_contract::ids::{EventId, Time};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Facts about the current or most recent run of `agy` started through [`crate::Cli`].
#[derive(Clone, Debug, PartialEq)]
pub struct RunFacts {
    /// The failed turn's id (`Occurrence::failed`).
    pub run: EventId,
    pub started_at: Time,
    pub ends_by: Time,
    /// `None` while the run is live; set once it has ended.
    pub end: Option<RunEnd>,
}

/// Read-only view of the run facts that remains readable after `Cli` is dropped.
#[derive(Clone)]
pub struct RunWatch(Arc<Mutex<Option<RunFacts>>>);
impl RunWatch {
    pub fn current(&self) -> Option<RunFacts> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Thread-safe handle that stops a prepared, submitting, or running child of this [`crate::Cli`].
#[derive(Clone)]
pub struct StopHandle(Arc<Tracker>);
impl StopHandle {
    pub fn stop(&self) {
        let _ = self.0.stop(0.0);
    }
}

/// Holds one live-run slot in the shared atomic counter until released or dropped.
pub(crate) struct LiveSlot {
    counter: Arc<AtomicUsize>,
    active: AtomicBool,
}
impl LiveSlot {
    pub(crate) fn enter(counter: Arc<AtomicUsize>) -> Arc<Self> {
        counter.fetch_add(1, Ordering::AcqRel);
        Arc::new(Self {
            counter,
            active: AtomicBool::new(true),
        })
    }
    pub(crate) fn leave(&self) {
        if self.active.swap(false, Ordering::AcqRel) {
            self.counter.fetch_sub(1, Ordering::AcqRel);
        }
    }
}
impl Drop for LiveSlot {
    fn drop(&mut self) {
        self.leave();
    }
}

struct FollowerState {
    cancelled: bool,
    ended: Option<RunEnd>,
}

struct Shared {
    stopper: Arc<Stopper>,
    state: Mutex<FollowerState>,
    wake: Condvar,
}

struct Active {
    facts: RunFacts,
    shared: Arc<Shared>,
    follower: Option<JoinHandle<()>>,
}

struct PreparedStop {
    id: u64,
    stopper: Option<Arc<Stopper>>,
    stopped: Arc<AtomicBool>,
    submitting: bool,
}

pub(crate) struct Tracker {
    live: Arc<AtomicUsize>,
    facts: Arc<Mutex<Option<RunFacts>>>,
    prepared: Mutex<Option<PreparedStop>>,
    active: Mutex<Option<Active>>,
}

impl Tracker {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            live: Arc::new(AtomicUsize::new(0)),
            facts: Arc::new(Mutex::new(None)),
            prepared: Mutex::new(None),
            active: Mutex::new(None),
        })
    }

    pub(crate) fn stop_handle(self: &Arc<Self>) -> StopHandle {
        StopHandle(Arc::clone(self))
    }

    /// Reserve a stop slot before `job::start` so `stop()` reaches the child as soon as it starts.
    pub(crate) fn arm_prepared(&self, id: u64) -> Arc<AtomicBool> {
        let stopped = Arc::new(AtomicBool::new(false));
        *self.prepared.lock().unwrap_or_else(|e| e.into_inner()) = Some(PreparedStop {
            id,
            stopper: None,
            stopped: Arc::clone(&stopped),
            submitting: false,
        });
        stopped
    }

    /// Attach the started child's job stopper; if `stop()` already fired, terminates it immediately.
    pub(crate) fn attach_stopper(&self, id: u64, stopper: Arc<Stopper>) {
        let mut slot = self.prepared.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_mut().filter(|p| p.id == id) {
            Some(prep) if !prep.stopped.load(Ordering::Acquire) => {
                prep.stopper = Some(stopper);
            }
            _ => stopper.stop(),
        }
    }

    /// Transition a registered prepared child into submission if `stop()` has not fired.
    pub(crate) fn begin_submit(&self, id: u64) -> bool {
        let mut slot = self.prepared.lock().unwrap_or_else(|e| e.into_inner());
        let Some(prep) = slot.as_mut().filter(|p| p.id == id) else {
            return false;
        };
        if prep.stopped.load(Ordering::Acquire) {
            return false;
        }
        prep.submitting = true;
        true
    }

    pub(crate) fn clear_prepared(&self, id: u64) {
        let mut slot = self.prepared.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_some_and(|p| p.id == id) {
            *slot = None;
        }
    }

    pub(crate) fn live_counter(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.live)
    }

    pub(crate) fn live_count(&self) -> usize {
        self.live.load(Ordering::Acquire)
    }

    pub(crate) fn watch(&self) -> RunWatch {
        RunWatch(Arc::clone(&self.facts))
    }

    /// Follow a started run until it exits, exceeds `cap`, or is stopped via `tend`/`stop`/`Drop`.
    /// `guard_resources` stays alive until the process has ended so `run.guard` is held throughout.
    /// The stop slot of `id` is given up only once the run itself can be stopped, so no stop falls between the two.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn follow<R: Send + 'static>(
        &self,
        id: u64,
        run: EventId,
        started_at: Time,
        ends_by: Time,
        cap: Duration,
        live: Arc<LiveSlot>,
        mut tree: Tree,
        guard_resources: R,
    ) {
        // Held to the end: a stop waits here and then finds the run.
        let mut slot = self.prepared.lock().unwrap_or_else(|e| e.into_inner());
        let mut facts = RunFacts {
            run,
            started_at,
            ends_by,
            end: None,
        };
        let stopper = tree.stopper();
        let shared = Arc::new(Shared {
            stopper,
            state: Mutex::new(FollowerState {
                cancelled: false,
                ended: None,
            }),
            wake: Condvar::new(),
        });
        let worker_shared = Arc::clone(&shared);
        let spawned = thread::Builder::new()
            .name("agy-run".into())
            .spawn(move || {
                let _resources = guard_resources;
                let _live = live;
                let start = Instant::now();
                let end = loop {
                    let cancelled = worker_shared
                        .state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .cancelled;
                    if cancelled {
                        worker_shared.stopper.stop();
                        let _ = tree.child.wait();
                        break Waited::Failed.end();
                    }
                    match tree.child.try_wait() {
                        Ok(Some(status)) => {
                            let waited = status
                                .code()
                                .map_or(Waited::Failed, |code| Waited::Exited(i64::from(code)));
                            break waited.end();
                        }
                        Err(_) => break Waited::Failed.end(),
                        Ok(None) => {
                            if start.elapsed() >= cap {
                                worker_shared.stopper.stop();
                                let _ = tree.child.wait();
                                break Waited::TimedOut.end();
                            }
                            let wait = cap
                                .saturating_sub(start.elapsed())
                                .min(Duration::from_millis(25));
                            let guard = worker_shared
                                .state
                                .lock()
                                .unwrap_or_else(|e| e.into_inner());
                            if !guard.cancelled {
                                let _ = worker_shared.wake.wait_timeout(guard, wait);
                            }
                        }
                    }
                };
                worker_shared.stopper.stop();
                let mut state = worker_shared
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                state.ended.get_or_insert(end);
            });
        match spawned {
            Ok(handle) => {
                *self.facts.lock().unwrap_or_else(|e| e.into_inner()) = Some(facts.clone());
                *self.active.lock().unwrap_or_else(|e| e.into_inner()) = Some(Active {
                    facts,
                    shared,
                    follower: Some(handle),
                });
            }
            Err(_) => {
                shared.stopper.stop();
                facts.end = Some(RunEnd::Lost);
                *self.facts.lock().unwrap_or_else(|e| e.into_inner()) = Some(facts);
            }
        }
        if slot.as_ref().is_some_and(|p| p.id == id) {
            *slot = None;
        }
    }

    /// Evaluate the active run against `now` and `stop_requested` using `app_antigravity::cli::run::tend`.
    pub(crate) fn tend(&self, now: f64, stop_requested: bool) -> Option<RunFacts> {
        let mut slot = self.active.lock().unwrap_or_else(|e| e.into_inner());
        let Some(active) = slot.as_mut() else {
            return self.facts.lock().unwrap_or_else(|e| e.into_inner()).clone();
        };
        let follower_end = active
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ended;
        let ended = run::tend(
            true,
            follower_end,
            stop_requested,
            now,
            active.facts.ends_by.seconds(),
        );
        if let Some(end) = ended {
            {
                let mut state = active
                    .shared
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                state.cancelled = true;
            }
            active.shared.stopper.stop();
            active.shared.wake.notify_all();
            if let Some(handle) = active.follower.take() {
                let _ = handle.join();
            }
            let mut finished = active.facts.clone();
            finished.end = Some(end);
            *slot = None;
            *self.facts.lock().unwrap_or_else(|e| e.into_inner()) = Some(finished.clone());
            Some(finished)
        } else {
            Some(active.facts.clone())
        }
    }

    pub(crate) fn stop(&self, now: f64) -> Option<RunFacts> {
        {
            let slot = self.prepared.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(prep) = slot.as_ref() {
                prep.stopped.store(true, Ordering::Release);
                if let Some(stopper) = prep.stopper.as_ref() {
                    stopper.stop();
                }
            }
        }
        self.tend(now, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::job;
    use app_contract::ids::ProductId;
    use std::process::{Command, Stdio};

    fn waiting_child() -> Tree {
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 120"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        job::start(&mut cmd, false).expect("start job")
    }
    fn failed_turn() -> EventId {
        EventId::read(
            ProductId::Antigravity,
            "0a1b2c3d-0001-4000-8000-000000000001",
        )
        .unwrap()
    }

    /// The message is out and the follower not there yet: a stop in between, and one right after, both end the run.
    #[test]
    fn a_stop_between_the_write_and_the_follower_ends_the_run() {
        let start = Time::new(1_797_768_000.0).unwrap();
        let ends = Time::new(1_797_771_600.0).unwrap();
        for before in [true, false] {
            let tracker = Tracker::new();
            let tree = waiting_child();
            tracker.arm_prepared(7);
            tracker.attach_stopper(7, tree.stopper());
            assert!(tracker.begin_submit(7));
            let live = LiveSlot::enter(tracker.live_counter());
            let hour = Duration::from_secs(3600);
            if before {
                tracker.stop(start.seconds());
            }
            tracker.follow(7, failed_turn(), start, ends, hour, live, tree, ());
            assert!(tracker.prepared.lock().unwrap().is_none());
            if !before {
                let facts = tracker.stop(start.seconds()).unwrap();
                assert_eq!(facts.end, Some(RunEnd::Interrupted));
            }
            let deadline = Instant::now() + Duration::from_secs(60);
            while tracker.live_count() > 0 {
                assert!(Instant::now() < deadline, "the run went on after a stop");
                thread::sleep(Duration::from_millis(20));
            }
            assert!(tracker.tend(start.seconds(), false).unwrap().end.is_some());
        }
    }

    #[test]
    fn follower_caps_process_when_duration_expires() {
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 30"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let tree = job::start(&mut cmd, false).expect("start job");
        let tracker = Tracker::new();
        let live = LiveSlot::enter(tracker.live_counter());
        assert_eq!(tracker.live_count(), 1);
        let run = EventId::read(
            ProductId::Antigravity,
            "0a1b2c3d-0001-4000-8000-000000000001",
        )
        .unwrap();
        let start = Time::new(1_797_768_000.0).unwrap();
        let ends = Time::new(1_797_771_600.0).unwrap();
        tracker.follow(
            0,
            run.clone(),
            start,
            ends,
            Duration::from_millis(120),
            live,
            tree,
            (),
        );
        let deadline = Instant::now() + Duration::from_secs(15);
        while tracker.live_count() > 0 {
            assert!(Instant::now() < deadline, "follower did not cap child");
            thread::sleep(Duration::from_millis(20));
        }
        let facts = tracker.tend(start.seconds() + 1.0, false).unwrap();
        assert_eq!(facts.run, run);
        assert_eq!(facts.started_at, start);
        assert_eq!(facts.ends_by, ends);
        assert_eq!(facts.end, Some(RunEnd::Capped));
    }
}
