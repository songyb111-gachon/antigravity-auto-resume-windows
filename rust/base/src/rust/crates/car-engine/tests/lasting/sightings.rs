use super::*;

/// Only one look, between two ordinary watches, sees the first message queued. The next watch finds the queue empty: the
/// person has taken the message back, and it must not come again.
fn removed_after(look: Option<usize>, recorded_only: bool) {
    let w = World {
        uncertain: true,
        recorded_only,
        during_preflight: Some("unchanged"),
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
    let launches = || w.calls.borrow().iter().filter(|s| *s == "launch").count();
    assert_eq!(launches(), 1);
    let mut after = |at: f64, look: Option<usize>| {
        e.clock = Box::new(move || at);
        e.watch().unwrap();
        let row = w.current.borrow().clone().unwrap();
        e.traceless(&row, at);
        w.flash.set(look);
        e.resend_uncertain();
        assert_eq!(w.flash.get(), None, "nobody looked");
        (launches(), requests.0.load(Ordering::Relaxed))
    };
    let sent = if look.is_some() { 1 } else { 2 };
    assert_eq!(after(NOW + 1000., look), (sent, 1));
    assert_eq!(after(NOW + 2000., None), (sent, 1));
}

#[test]
fn seen_while_it_is_weighed() {
    removed_after(Some(1), false);
}
#[test]
fn seen_after_the_claim() {
    removed_after(Some(2), false);
}
#[test]
fn seen_before_the_launch() {
    removed_after(Some(3), false);
}
#[test]
fn seen_by_the_last_look_at_documented_answers() {
    removed_after(Some(3), true);
}
#[test]
fn never_seen() {
    removed_after(None, false);
    removed_after(None, true);
}
