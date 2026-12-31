use super::*;

#[test]
fn three_consecutive_failures_then_exponential_to_fifteen_minutes() {
    let mut held = Retry::default();
    for wait in [0., 0., 60., 120., 240., 480., 900., 900.] {
        let now = held.retry;
        held.failed(now);
        assert_eq!(held.retry - now, wait);
    }
}

#[test]
fn expire_even_when_no_caller_comes_back() {
    let held = Held {
        last: 100.,
        ..Held::default()
    };
    assert!(!held.idle(159.99));
    assert!(held.idle(160.));
    assert!(held.idle(90.));
}
#[test]
fn hold_ends_at_the_deadline_and_oldest_failure_is_evicted() {
    let mut held = Held::default();
    for _ in 0..3 {
        held.failed("a", 10.);
    }
    assert!(held.conversations["a"].retry > 69.);
    assert!(held.conversations["a"].retry <= 70.);
    for i in 1..=64 {
        held.failed(&i.to_string(), 10. + i as f64);
    }
    assert_eq!(held.conversations.len(), 64);
    assert!(!held.conversations.contains_key("a"));
}

#[test]
fn cold_checks_share_the_worker_deadline_and_cannot_start_a_late_helper() {
    use std::sync::atomic::AtomicBool;
    let checked = Arc::new(AtomicBool::new(false));
    let seen = checked.clone();
    let caller = std::thread::current().id();
    let reader = Reader::configured(
        Arc::new(crate::system::Platform::new()),
        "absent",
        "absent",
        "test",
        Some(LiveProbe),
        Some(Box::new(move |_| {
            seen.store(std::thread::current().id() != caller, Ordering::SeqCst);
            Err(Error::unavailable())
        })),
    );
    let scope = Scope {
        threads: vec!["0a1b2c3d-0001-7000-8000-00000000000a".to_owned()],
        ..Scope::default()
    };
    let kind = crate::paths::kind("history").unwrap();
    assert!(reader.tables_until(kind, &scope, Instant::now()).is_err());
    assert!(reader.worker.lock().unwrap().is_none());
    assert!(reader.tables(kind, &scope).is_err());
    assert!(checked.load(Ordering::SeqCst));
    assert_eq!(reader.config.calls.load(Ordering::Relaxed), 0);
}
