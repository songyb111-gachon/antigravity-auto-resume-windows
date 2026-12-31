//! Seat auditbugs (REVRACE-FINDINGS, inherited 2; v0.6.26 `engine/wake.py` `_loop`): the wake timer's watch is one
//! thread at a time, held by `watching`. A look whose cancel of the timer raised (Windows refused `CancelWaitableTimer`)
//! ended the watch's thread with `watching` still set - v0.6.26's `_loop` has no `finally` - so no watch was started again
//! until the watcher restarted, and a wake set after that was never taken back when the capability was turned off or the
//! watcher stopped ticking: the PC woke for nothing. (A panic there lets go of the watch since seat d15a; a raise did not.)
//!
//! The case runs the watch's thread as the product does, on a thread of its own, joined - no wait is timed.

#[path = "../examples/advtime/common.rs"]
#[allow(dead_code)]
mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use car_adv::capabilities::Raised;
use car_adv::engine::wake::{Timer, WakeForReset};
use car_machine::json::Value;

use common::{Case, lock};

const NOW: i64 = 1_800_000_000;

fn scratch(name: &str) -> std::path::PathBuf {
    let home =
        std::env::temp_dir().join(format!("car-v0627-auditbugs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a scratch home");
    home
}

/// wake_for_reset's case in `home`, standing on or not.
fn case(home: &std::path::Path, armed: bool) -> Case {
    let home = car_machine::json::to_string(
        &Value::Str(home.to_string_lossy().as_ref().into()),
        &car_machine::json::Options::new(),
    )
    .expect("the home as JSON");
    let armed = if armed { r#""wake_for_reset""# } else { "" };
    let text = format!(
        r#"{{"capability": "wake_for_reset", "now": {NOW}.0, "home": {home}, "armed": [{armed}], "setup": []}}"#
    );
    match &car_machine::compat::loads(&text).expect("the case") {
        Value::Object(map) => Case::new(map),
        other => panic!("not an object: {other:?}"),
    }
}

/// A timer that takes every time and whose first cancel raises (as `CancelWaitableTimer` failing does), keeping its time.
struct RefusingTimer {
    due: Option<f64>,
    cancels: Arc<AtomicUsize>,
}

impl Timer for RefusingTimer {
    fn due(&self) -> Option<f64> {
        self.due
    }
    fn set(&mut self, at: f64) -> Result<bool, Raised> {
        self.due = Some(at);
        Ok(true)
    }
    fn cancel(&mut self) -> Result<bool, Raised> {
        if self.cancels.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(Raised::new("OSError"));
        }
        let had = self.due.is_some();
        self.due = None;
        Ok(had)
    }
    fn allowed(&mut self) -> Result<bool, Raised> {
        Ok(true)
    }
}

type Threads = Arc<Mutex<Vec<JoinHandle<()>>>>;

fn joined(threads: &Threads) -> Vec<bool> {
    let handles: Vec<JoinHandle<()>> = lock(threads).drain(..).collect();
    handles
        .into_iter()
        .map(|handle| handle.join().is_ok())
        .collect()
}

#[test]
fn a_wake_watch_whose_cancel_raised_is_started_again_at_the_next_tick() {
    let home = scratch("wake-raise");
    // wake_for_reset not standing on: the watch's first look takes the timer back, and that cancel raises.
    let made = case(&home, false);
    let threads: Threads = Arc::default();
    let starts = Arc::new(AtomicUsize::new(0));
    let (counted, spawned) = (starts.clone(), threads.clone());
    let code = WakeForReset::new(
        made.paths.clone(),
        Some(Box::new(RefusingTimer {
            due: None,
            cancels: Arc::new(AtomicUsize::new(0)),
        })),
        Some(Box::new(move |target| {
            counted.fetch_add(1, Ordering::SeqCst);
            lock(&spawned).push(std::thread::spawn(target));
            Ok(())
        })),
    );
    code.bind_to(made.bound());
    let due = Some((NOW + 3600) as f64);
    assert!(code.apply(due).is_ok());
    assert_eq!(
        starts.load(Ordering::SeqCst),
        1,
        "the timer set, its watch started"
    );
    assert_eq!(
        joined(&threads),
        vec![true],
        "the watch's thread ended (its look raised)"
    );
    assert!(
        code.due().is_some(),
        "the cancel raised before the timer forgot its time"
    );
    // The timer kept its time (the cancel raised before it forgot it): the next tick finds it set and must watch again.
    assert!(code.apply(due).is_ok());
    assert_eq!(
        starts.load(Ordering::SeqCst),
        2,
        "`watching` stayed set after the raise: no watch runs, and the wake is never taken back"
    );
    assert_eq!(joined(&threads), vec![true]);
    assert_eq!(code.due(), None, "the second watch took the timer back");
    made.close();
}
