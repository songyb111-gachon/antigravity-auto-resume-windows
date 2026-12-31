use super::*;

fn check(delay: bool, sighted: bool, replace: bool) {
    let w = World {
        uncertain: true,
        during_preflight: delay.then_some("delay"),
        ..World::default()
    };
    let mut e = w.engine();
    let requests = Requests::default();
    e.plug = Arc::new(Guarded::new(Box::new(requests.clone())));
    let before = record();
    w.current.replace(Some(before.clone()));
    e.clock = Box::new(|| NOW + 1.);
    let limits = e.limits();
    e.dispatch(
        &before,
        &"fixture-app".into(),
        &mut Default::default(),
        &limits,
        None,
        None,
        false,
        false,
    )
    .unwrap();
    let original = w.current.borrow().clone().unwrap();
    let key = car_engine::Engine::key_of(&original);
    let now = NOW + 1000.;
    e.clock = Box::new(move || now);
    // A pending settings change is visible only inside final consent.
    e.stop_pending = Box::new(|launching| launching);
    e.traceless(&original, now);
    e.resend_uncertain();
    assert_eq!(requests.0.load(Ordering::Relaxed), 1);
    let count = |name: &str| w.calls.borrow().iter().filter(|s| *s == name).count();
    assert_eq!(count("submission_guard"), 2, "{:?}", w.calls.borrow());
    assert_eq!(count("launch"), 1);
    if delay {
        assert_eq!(count("refund_attempt"), 1);
        e.watch().unwrap();
        if sighted {
            e.sighted(&key);
        }
        if replace {
            let mut parked = Default::default();
            e.exchange_refunds(&mut parked);
            e = w.engine();
            e.plug = Arc::new(Guarded::new(Box::new(requests.clone())));
            e.exchange_refunds(&mut parked);
        }
        e.clock = Box::new(move || now + 65.);
        e.watch().unwrap();
        assert_eq!(count("refund_attempt"), 2);
    }
    let after = w.current.borrow().clone().unwrap();
    for name in ["state", "submitted_at", "attempt_count", "gate_eval"] {
        assert_eq!(
            car_engine::py::get(&after, name),
            car_engine::py::get(&original, name),
            "{name}"
        );
    }
    // The edition hears that the second send never left, and no unproven delivery after the first.
    let told = requests.1.lock().unwrap().clone();
    assert_eq!(
        told.iter().filter(|s| *s == "resend_returned").count(),
        1,
        "{told:?}"
    );
    assert_eq!(
        told.iter().filter(|s| *s == "submission_unknown").count(),
        1,
        "{told:?}"
    );
    e.stop_pending = Box::new(|_| false);
    e.clock = Box::new(move || now + 130.);
    e.traceless(&after, now + 130.);
    e.resend_uncertain();
    let expected = if sighted || replace { 1 } else { 2 };
    assert_eq!(requests.0.load(Ordering::Relaxed), expected);
    assert_eq!(count("launch"), expected);
}

#[test]
fn immediate() {
    check(false, false, false);
}
#[test]
fn parked() {
    check(true, false, false);
}
#[test]
fn queue_sighting() {
    check(true, true, false);
}
#[test]
fn replacement() {
    check(true, false, true);
}
