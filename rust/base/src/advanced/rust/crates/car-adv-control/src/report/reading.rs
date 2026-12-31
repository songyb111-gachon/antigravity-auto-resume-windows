//! `ownreport/reading.py` (core's, which the advanced report reads through): car-control's `ownreport::reading`, the
//! one port of it. Integration 8 folded S7.3c's copy into car-control: the functions `records.py` imports take the home's
//! `Paths`, the local clock and the watcher's report ([`WatcherView`], the seam S3.3's `compatio.reader_view` fills) as
//! arguments there, so no `Control` is needed here; this module re-exports them under the name `report/` uses.

pub use car_control::ownreport::reading::*;

use super::github::GhError;
use crate::vocabulary::ReportRefusal;

pub(super) fn pause_reason(paused: Option<bool>) -> Option<ReportRefusal> {
    match paused {
        None => Some(ReportRefusal::StateUnreadable),
        Some(true) => Some(ReportRefusal::Paused),
        Some(false) => None,
    }
}

// Admission preceded the wait for the home mutex. Check again before the first external read.
pub(super) fn inspect_after_lock<T>(
    paused: Option<bool>,
    inspect: impl FnOnce() -> Result<T, GhError>,
) -> Result<T, GhError> {
    match pause_reason(paused) {
        Some(reason) => Err(GhError::Refused(reason)),
        None => inspect(),
    }
}

#[test]
fn a_pause_while_waiting_for_the_report_mutex_prevents_even_the_first_read() {
    for (paused, why) in [
        (Some(true), ReportRefusal::Paused),
        (None, ReportRefusal::StateUnreadable),
    ] {
        let mut called = false;
        let result = inspect_after_lock(paused, || {
            called = true;
            Ok(())
        });
        assert!(!called);
        assert_eq!(result, Err(GhError::Refused(why)));
    }
    assert_eq!(inspect_after_lock(Some(false), || Ok(42)), Ok(42));
}

use super::github::{Answer, Call, RunError, Runner};
pub(super) struct Guard<'a> {
    runner: &'a dyn Runner,
    paused: &'a (dyn Fn() -> Option<bool> + Sync),
}
pub(super) fn guard<'a>(
    runner: &'a dyn Runner,
    paused: &'a (dyn Fn() -> Option<bool> + Sync),
) -> Guard<'a> {
    Guard { runner, paused }
}
impl Runner for Guard<'_> {
    fn run(&self, call: &Call) -> Result<Answer, RunError> {
        if let Some(reason) = pause_reason((self.paused)()) {
            return Err(RunError::Refused(reason));
        }
        self.runner.run(call)
    }
}

#[test]
fn a_pause_after_auth_prevents_the_next_request() {
    use super::github::GhSession;
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Auth(AtomicUsize);
    impl Runner for Auth {
        fn run(&self, _: &Call) -> Result<Answer, RunError> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok((0, String::new(), String::new()))
        }
    }
    let auth = Auth(AtomicUsize::new(0));
    let check = || Some(auth.0.load(Ordering::Relaxed) > 0);
    let guard = guard(&auth, &check);
    let client = GhSession {
        exe: "stub".into(),
        cwd: ".".into(),
        runner: &guard,
    };
    client.run(&["auth"], None).unwrap();
    assert_eq!(
        client.run(&["user"], None),
        Err(GhError::Refused(ReportRefusal::Paused))
    );
    assert_eq!(auth.0.load(Ordering::Relaxed), 1);
}
