mod r6_world;
use car_machine::json::Value;
use car_policy::plug::{Alternative, Answer, Guarded, Hook, Plug};
use r6_world::{NOW, World, record};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
#[derive(Default, Clone)]
struct Requests(Arc<AtomicUsize>, Arc<std::sync::Mutex<Vec<String>>>);
impl Plug for Requests {
    fn schedule(&self, _: &Value, _: &Value) -> Hook<Alternative> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(Answer::Is(Alternative::Resend))
    }
    fn moved(&self, _: &Value, state: &str) -> Hook<()> {
        self.1.lock().unwrap().push(state.into());
        Ok(Answer::Defer)
    }
}
#[test]
fn a_clock_rolled_back_before_restart_cannot_establish_continuity() {
    let w = World::default();
    let mut row = record();
    let sent = NOW + 3600.;
    row.insert("state".into(), "submission_unknown".into());
    row.insert(
        "last_error".into(),
        "queue_result_unknown_do_not_resend".into(),
    );
    row.insert("submitted_at".into(), Value::Float(sent));
    w.current.replace(Some(row.clone()));
    let mut e = w.engine();
    let requests = Requests::default();
    e.plug = Arc::new(Guarded::new(Box::new(requests.clone())));
    let now = sent + 900.;
    e.clock = Box::new(move || now);
    assert!(car_policy::classify::gates::resend_candidate(
        &row,
        now,
        e.resend_window()
    ));
    e.traceless(&row, now);
    e.resend_uncertain();
    assert_eq!(requests.0.load(Ordering::Relaxed), 0);
}

fn outage(state: &str) -> (World, car_engine::Engine, std::rc::Rc<std::cell::Cell<f64>>) {
    let w = World::default();
    let mut row = record();
    row.insert("state".into(), state.into());
    row.insert("queue_id".into(), "q".into());
    row.insert("submitted_at".into(), Value::Float(NOW));
    w.current.replace(Some(row));
    w.history_down.set(true);
    let mut e = w.engine();
    let awake = std::rc::Rc::new(std::cell::Cell::new(0.));
    let clock = awake.clone();
    e.monotonic = Box::new(move || clock.get());
    (w, e, awake)
}
#[test]
fn only_fifteen_minutes_of_failed_reads() {
    for state in [
        "queued",
        "submitting",
        "withdrawn_unconfirmed",
        "submission_unknown",
    ] {
        let (w, mut e, awake) = outage(state);
        e.watch().unwrap();
        awake.set(899.);
        e.clock = Box::new(|| NOW - 3600.);
        e.watch().unwrap();
        assert!(e.watch_needed().unwrap());
        awake.set(900.);
        e.watch().unwrap();
        assert!(!e.watch_needed().unwrap(), "{state}");
        w.history_down.set(false);
        e.clock = Box::new(|| NOW + 10.);
        e.watch().unwrap();
        if state == "queued" {
            assert!(e.watch_needed().unwrap());
        }
    }
}
#[test]
fn a_day_without_history() {
    let (w, mut e, awake) = outage("queued");
    let mut reads = 0;
    for second in 0..86400 {
        awake.set(second as f64);
        if second % 30 == 0 || e.watch_needed().unwrap() {
            e.watch().unwrap();
            reads += w
                .calls
                .borrow()
                .iter()
                .filter(|s| *s == "marker_rows")
                .count();
        }
        w.calls.borrow_mut().clear();
    }
    assert_eq!(reads, 900 + 2850);
}
#[test]
fn a_success_between_outages_restarts_the_limit() {
    let (w, mut e, awake) = outage("queued");
    e.watch().unwrap();
    awake.set(899.);
    w.history_down.set(false);
    e.watch().unwrap();
    w.queue_down.set(true);
    awake.set(900.);
    e.watch().unwrap();
    awake.set(1799.);
    e.watch().unwrap();
    assert!(e.watch_needed().unwrap());
    awake.set(1800.);
    e.watch().unwrap();
    assert!(!e.watch_needed().unwrap());
}

#[test]
fn another_home_waking_does_not_retry_a_deferred_record() {
    let (w, mut e, awake) = outage("queued");
    e.watch().unwrap();
    awake.set(901.);
    w.calls.borrow_mut().clear();
    e.between_polls().unwrap();
    assert!(!w.calls.borrow().iter().any(|s| s == "marker_rows"));
    e.watch().unwrap();
    assert!(w.calls.borrow().iter().any(|s| s == "marker_rows"));
}
#[test]
fn a_visible_item_under_pause_stays_on_the_fast_watch() {
    let (w, mut e, awake) = outage("queued");
    w.current
        .borrow_mut()
        .as_mut()
        .unwrap()
        .insert("cancel_requested".into(), true.into());
    w.visible.set(true);
    for t in [0., 5., 899., 900., 901., 3600.] {
        awake.set(t);
        e.watch().unwrap();
        assert!(e.watch_needed().unwrap());
    }
    assert!(w.calls.borrow().iter().any(|s| s == "delete_queue"));
}
#[test]
fn only_the_live_sender_with_the_same_claim_can_ask() {
    let w = World {
        uncertain: true,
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
    let row = w.current.borrow().clone().unwrap();
    assert_eq!(row.get("state"), Some(&Value::from("submission_unknown")));
    let now = NOW + 1000.;
    e.clock = Box::new(move || now);
    let mut other = row.clone();
    other.insert("submitted_at".into(), Value::Float(NOW + 10.));
    w.current.replace(Some(other.clone()));
    e.traceless(&other, now);
    e.resend_uncertain();
    assert_eq!(requests.0.load(Ordering::Relaxed), 0);
    w.current.replace(Some(row.clone()));
    e.traceless(&row, now);
    e.resend_uncertain();
    assert_eq!(requests.0.load(Ordering::Relaxed), 1);
    e.moved(&row, "turn_started");
    e.traceless(&row, now);
    e.resend_uncertain();
    assert_eq!(requests.0.load(Ordering::Relaxed), 1);
}

#[path = "lasting/refunded.rs"]
mod refunded;

#[path = "lasting/sightings.rs"]
mod sightings;
