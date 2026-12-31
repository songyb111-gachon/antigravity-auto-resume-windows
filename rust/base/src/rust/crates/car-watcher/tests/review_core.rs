//! Reproducers for REVIEW-CORE.md. No live listener, power request, or installed state.

use std::sync::{Arc, OnceLock};

use car_machine::json::from_str;
use car_watcher::fail::Res;
use car_watcher::waking::{Counts, Listener, PowerPort, Sleeper, Waking};

type Heard = Arc<dyn Fn() + Send + Sync>;
struct Power(Arc<OnceLock<Heard>>);
struct Listening;

impl Listener for Listening {
    fn start(&mut self) -> bool {
        true
    }
    fn stop(&mut self) {}
}

impl PowerPort for Power {
    fn counts(&self) -> Counts {
        Arc::new(|| None) // No second source of wake information.
    }
    fn listener(&self, heard: Heard) -> Box<dyn Listener> {
        assert!(self.0.set(heard).is_ok());
        Box::new(Listening)
    }
    fn keep_awake(&self, _: bool) -> bool {
        unreachable!()
    }
    fn on_mains(&self) -> Option<bool> {
        unreachable!()
    }
}

struct Engine {
    heard: Heard,
    invalidations: usize,
    /// Fails so many times first, the state being busy.
    busy: usize,
}

impl Sleeper for Engine {
    fn after_sleep(&mut self, _: f64, _: f64, _: f64) -> Res<()> {
        if self.busy > 0 {
            self.busy -= 1;
            return Err(car_watcher::fail::Fault::named("StoreError", "busy"));
        }
        self.invalidations += 1;
        if self.invalidations == 1 {
            // A second resume after this call has already invalidated the caches.
            std::thread::scope(|s| {
                s.spawn(|| (self.heard)());
            });
        }
        Ok(())
    }
}

#[test]
fn resume_during_after_sleep_reaches_the_next_tick() {
    let callback = Arc::new(OnceLock::new());
    let mut waking = Waking::new(
        Box::new(Power(callback.clone())),
        Arc::new(|| Ok(())),
        Box::new(|| 1000.0),
    );
    let settings = from_str(r#"{"ask_after_sleep_minutes":"m30"}"#).unwrap();
    waking.before(None, &settings, &|_| {}).unwrap();
    let mut engine = Engine {
        heard: callback.get().unwrap().clone(),
        invalidations: 0,
        busy: 0,
    };
    (engine.heard)();
    waking
        .before(Some(&mut engine), &settings, &|_| {})
        .unwrap();
    assert_eq!(engine.invalidations, 1);
    waking
        .before(Some(&mut engine), &settings, &|_| {})
        .unwrap();
    assert_eq!(engine.invalidations, 2);
}

/// A wake the engine could not be told of is told at the next look, and once.
#[test]
fn a_wake_the_engine_could_not_be_told_of_is_told_again() {
    let callback = Arc::new(OnceLock::new());
    let mut waking = Waking::new(
        Box::new(Power(callback.clone())),
        Arc::new(|| Ok(())),
        Box::new(|| 1000.0),
    );
    let settings = from_str(r#"{"ask_after_sleep_minutes":"m30"}"#).unwrap();
    waking.before(None, &settings, &|_| {}).unwrap();
    let mut engine = Engine {
        heard: Arc::new(|| {}),
        invalidations: 0,
        busy: 1,
    };
    (callback.get().unwrap())();
    let mut look = |engine: &mut Engine| waking.before(Some(engine), &settings, &|_| {}).is_ok();
    assert!(!look(&mut engine));
    assert!(look(&mut engine));
    assert!(look(&mut engine));
    assert_eq!(engine.invalidations, 1);
}
