use crate::evening::*;

#[test]
fn a_used_up_limit_is_waited_for_and_continued_once_by_the_relay() {
    let evening = Evening::new("ordinary");
    let mut rig = Rig::new(&evening);
    assert_eq!(rig.join.shut(), None);
    rig.tick();
    assert_eq!(
        rig.state(),
        "waiting_reset",
        "{:?} {:?}",
        rig.told(),
        rig.join.unread()
    );
    rig.run(RESET - 1.0, 60.0);
    assert_eq!(
        evening.sent.borrow().len(),
        0,
        "before the reset nothing is sent"
    );
    rig.run(RESET + 600.0, 15.0);
    let log = format!("{} {:?} {:?}", rig.state(), rig.told(), rig.join.unread());
    assert_eq!(evening.sent.borrow().len(), 1, "{log}");
    rig.run(RESET + 7200.0, 60.0);
    let log = format!("{} {:?} {:?}", rig.state(), rig.told(), rig.join.unread());
    assert_eq!(evening.sent.borrow().len(), 1, "{log}");
    assert_eq!(rig.state(), "recovered", "{log}");
}

/// What the engine asks before it sends, each question for itself: one of them without an answer would stop every send.
#[test]
fn every_question_before_a_send_has_an_answer() {
    use car_appjoin::{AppBackend, AppSource, Backend, Source};
    use car_machine::json::Value;
    let evening = Evening::new("questions");
    let mut rig = Rig::new(&evening);
    rig.tick();
    evening.clock.set(RESET + 60.0);
    evening.beat();
    let thread = evening.talk.borrow().id.as_str().to_owned();
    let backend = AppBackend(rig.join.clone());
    let source = AppSource(rig.join.clone());
    let latest = source.latest(&thread).unwrap().expect("it still stands");
    assert_eq!(
        latest.get("turn_id"),
        rig.records()[0].get("turn_id"),
        "the stop that was recorded"
    );
    assert_eq!(source.gone(&thread), Some(false));
    let facts = source.task_facts(&thread, true, true).unwrap();
    assert!(text(&facts, "print").len() > 16, "{facts:?}");
    assert_eq!(facts.get("tokens"), Some(&Value::from(15)));
    let view = source.projection(&thread).unwrap();
    assert_eq!(view.get("table"), Some(&Value::Bool(true)));
    assert_eq!(view.get("fresh"), Some(&Value::Bool(true)));
    // The app's files name no process: the watcher asks the relay for one, and a send is bound by what was prepared.
    assert!(backend.app_identity().is_err());
    let serves = backend.app_for_thread(&thread).unwrap();
    assert_eq!(serves, Value::from("process_not_named"));
    assert_eq!(
        backend.loaded(&thread, &serves).unwrap(),
        Value::from("loaded")
    );
    backend.usage_about(&thread);
    let usage = backend.usage().unwrap();
    let Value::Object(usage) = &usage else {
        panic!("a reading")
    };
    assert_eq!(usage.get("available"), Some(&Value::Bool(true)));
    assert_eq!(usage.get("limit_type"), Some(&Value::from("gemini")));
    assert!(backend.queue_ready());
}

/// What the record says once a scene is over: state, last error, and how often it was sent.
fn over(name: &str, set: impl Fn(&Evening)) -> (String, String, usize) {
    let evening = Evening::new(name);
    let mut rig = Rig::new(&evening);
    rig.tick();
    set(&evening);
    rig.run(RESET + 7200.0, 60.0);
    let records = rig.records();
    for one in &records {
        println!(
            "{name}: {} {} pools {} {} attempts {:?}",
            text(one, "state"),
            text(one, "last_error"),
            text(one, "conversation_pool"),
            text(one, "blocked_pool"),
            one.get("attempt_count")
        );
    }
    println!("{name}: {:?}", rig.told());
    let last = records.first().expect("a record");
    let sent = evening.sent.borrow().len();
    (text(last, "state"), text(last, "last_error"), sent)
}

/// The turn we started stops at the limit once more.
#[test]
fn a_continuation_that_stops_again() {
    let (_, _, sent) = over("again", |evening| evening.relay.set(Relay::StopsAgain));
    assert_eq!(sent, 1, "its own limit has not reset yet");
}

#[test]
fn a_passed_written_reset_only_substitutes_for_a_missing_reading() {
    assert_eq!(over("no relay", |evening| evening.beats.set(false)).2, 0);
    assert_eq!(over("no reading", |evening| evening.left.set(None)).2, 1);
    assert_eq!(
        over("still used up", |evening| evening.left.set(Some(0.0))).2,
        0
    );
    assert_eq!(
        over("refused", |evening| evening.relay.set(Relay::Expired)).2,
        0
    );
}
