//! A wake seen in the uptime counts before Windows posts its notification.
use car_machine::json::from_str;
use car_watcher::fail::{Fault, Res};
use car_watcher::waking::{Counts, Listener, PowerPort, Sleeper, Waking};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

struct Clock(Arc<AtomicU64>);
impl Listener for Clock {
    fn start(&mut self) -> bool {
        true
    }
    fn stop(&mut self) {}
}
impl PowerPort for Clock {
    fn counts(&self) -> Counts {
        let clock = self.0.clone();
        Arc::new(move || {
            let at = clock.load(Ordering::SeqCst) as f64;
            Some((at, if at > 3600. { at - 3600. } else { at }))
        })
    }
    fn listener(&self, _: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Listener> {
        Box::new(Clock(self.0.clone()))
    }
    fn keep_awake(&self, _: bool) -> bool {
        unreachable!()
    }
    fn on_mains(&self) -> Option<bool> {
        unreachable!()
    }
}

struct Busy(bool);
impl Sleeper for Busy {
    fn after_sleep(&mut self, _: f64, slept: f64, woke: f64) -> Res<()> {
        assert_eq!(slept, 3600.);
        assert_eq!(woke, 4601.);
        if std::mem::take(&mut self.0) {
            return Err(Fault::named("StoreError", "busy"));
        }
        Ok(())
    }
}

#[test]
fn a_second_look_keeps_the_first_wake_time() {
    let clock = Arc::new(AtomicU64::new(1000));
    let read = clock.clone();
    let mut waking = Waking::new(
        Box::new(Clock(read.clone())),
        Arc::new(|| Ok(())),
        Box::new(move || read.load(Ordering::SeqCst) as f64),
    );
    let policy = from_str(r#"{"ask_after_sleep_minutes":"m30"}"#).unwrap();
    let mut engine = Busy(true);
    let mut look = |at| {
        clock.store(at, Ordering::SeqCst);
        waking.before(Some(&mut engine), &policy, &|_| {})
    };
    assert_eq!(look(1000).unwrap(), 0.);
    assert!(look(4601).is_err());
    assert_eq!(look(4611).unwrap(), 3600.);
    assert_eq!(look(4612).unwrap(), 0.);
}
