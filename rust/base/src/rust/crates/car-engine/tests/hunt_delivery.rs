mod r6_world;
use car_engine::py::{get, text_of};
use car_machine::json::Value;
use r6_world::{NOW, World, record};

#[test]
fn a_busy_retry_lookup_defers_the_wake_decision() {
    let w = World {
        wake_test: true,
        ..World::default()
    };
    let mut row = record();
    row.insert("next_retry_at".into(), Value::Float(NOW - 1.0));
    w.current.replace(Some(row));
    let mut engine = w.engine();
    engine
        .policy_values
        .insert("ask_after_sleep_minutes".into(), "m30".into());
    let mut wake = || engine.after_sleep(NOW - 3605., 3600., NOW - 5.);
    let first = wake();
    assert!(called(&w, "retried_at"));
    assert!(!called(&w, "hold_waiting"));
    assert_eq!(first, Err("StoreError"));
    assert_eq!(wake(), Ok(0));
    assert!(!called(&w, "hold_waiting"));
}

#[test]
fn retry_now_cannot_lift_a_reset_on_a_reading_from_before_the_failure() {
    for (age, reads) in [(20.0, 1), (5.0, 1), (4.5, 1), (4.0, 0), (2.0, 0)] {
        let w = World {
            usage_reset: Some(NOW + 60.0),
            ..World::default()
        };
        let mut before = record();
        before.insert("category".into(), "usage_limit".into());
        before.insert("state".into(), "waiting_reset".into());
        before.insert("completed_at".into(), Value::Float(NOW - 5.0));
        before.insert("next_retry_at".into(), Value::Float(NOW));
        before.insert("reset_at".into(), Value::Float(NOW + 60.0));
        w.current.replace(Some(before.clone()));
        let mut engine = w.engine();
        let available = car_engine::py::row(vec![("available", Value::Bool(true))]);
        engine.set_usage_cache(Some((NOW - age, Value::Object(available))));
        engine.attempt(&before).unwrap();
        assert!(called(&w, "usage_answered"));
        assert_eq!(
            w.calls.borrow().iter().filter(|s| *s == "usage").count(),
            reads,
            "{age}"
        );
    }
}

#[test]
fn corroboration_requires_a_post_failure_reading() {
    for age in [10.0, 5.0, 4.25] {
        let w = World {
            unknown_age: Some(5.0),
            ..World::default()
        };
        let mut engine = w.engine();
        engine.set_usage_cache(Some((
            NOW - age,
            Value::Object(car_engine::py::row(vec![("available", true.into())])),
        )));
        engine.collect().unwrap();
        assert!(called(&w, "usage"), "{age}");
    }
}

#[test]
fn an_unavailable_reading_does_not_rule_out_the_next_one() {
    let w = World {
        unknown_age: Some(5.),
        ..World::default()
    };
    let mut engine = w.engine();
    let reading = |fields| Some((NOW, Value::Object(car_engine::py::row(fields))));
    engine.set_usage_cache(reading(vec![("available", Value::Null)]));
    engine.collect().unwrap();
    assert!(!called(&w, "register"));
    let spent = car_engine::py::row(vec![
        ("bucket", "codex".into()),
        ("used_percent", 100.into()),
    ]);
    engine.set_usage_cache(reading(vec![
        ("available", false.into()),
        ("windows", Value::Array(vec![Value::Object(spent)])),
    ]));
    engine.collect().unwrap();
    assert!(called(&w, "register"));
}

#[test]
fn only_a_recent_failure_can_ask_for_usage_to_confirm_a_high_snapshot() {
    for (age, expected) in [(900.0, true), (901.0, false), (0.0, true), (-1.0, false)] {
        let w = World {
            unknown_age: Some(age),
            ..World::default()
        };
        w.engine().collect().unwrap();
        assert!(called(&w, "failure_snapshot"));
        assert_eq!(called(&w, "usage"), expected, "{age}");
    }
}

fn chain(state: &str) -> World {
    let mut parent = record();
    parent.insert("state".into(), state.into());
    parent.insert("home_key".into(), "".into());
    parent.insert("interruption_id".into(), "parent".into());
    if state != "submission_unknown" {
        parent.insert("recovery_turn_id".into(), "child".into());
    }
    World {
        parent: Some(parent),
        listed: true,
        progress: Some(true),
        ..World::default()
    }
}

fn called(w: &World, name: &str) -> bool {
    w.calls.borrow().iter().any(|s| s == name)
}

#[test]
fn a_turn_with_two_matches_is_never_assigned_to_the_first_parent() {
    let mut w = chain("submission_unknown");
    w.duplicate_proof = true;
    assert!(w.engine().owner("fixture-thread", "child").is_err());
    let mut engine = w.engine();
    for _ in 0..2 {
        engine.collect().unwrap();
    }
    assert!(!called(&w, "register"));
    w.parent
        .as_mut()
        .unwrap()
        .insert("last_error".into(), "duplicate_marker".into());
    assert!(
        w.engine()
            .owner("fixture-thread", "child")
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_failed_marker_lookup_cannot_start_a_new_chain() {
    let mut w = chain("submission_unknown");
    w.markers_error = true;
    w.parent
        .as_mut()
        .unwrap()
        .insert("cancel_requested".into(), Value::Bool(true));
    assert!(w.engine().owner("fixture-thread", "child").is_err());
    let result = w.engine().collect();
    assert!(called(&w, "turn_markers"));
    assert!(!called(&w, "register"), "orphaned child");
    result.unwrap();
    w.markers_error = false;
    // Found now, and still not this look: the next watch ties the turn to its record first (the test below).
    w.engine().collect().unwrap();
    assert!(!called(&w, "register"));
    let parent = w.parent.as_mut().unwrap();
    parent.insert("state".into(), "cancelled".into());
    w.engine().collect().unwrap();
    assert!(called(&w, "register"));
}

#[test]
fn a_child_waits_until_the_failed_turn_was_observed_for_handover() {
    for state in [
        "turn_started",
        "submitting",
        "queued",
        "submission_unknown",
        "withdrawn_unconfirmed",
    ] {
        a_child_waits(state);
    }
}

/// Registration may proceed with inherited limits even without a confirmed receipt.
#[test]
fn a_child_of_a_receipt_that_cannot_be_told_is_registered() {
    for why in ["ambiguous_receipt", "duplicate_marker"] {
        let mut w = chain("submission_unknown");
        let parent = w.parent.as_mut().unwrap();
        parent.insert("last_error".into(), why.into());
        w.engine().collect().unwrap();
        assert!(called(&w, "register"), "{why}");
        assert!(called(&w, "inherited"), "{why}");
    }
}

/// The watch lets go of an unknown send after a day: nobody will tie a turn that turns up then, and its failure is
/// recovered. One it still follows, or whose item may be in the queue, is waited for.
#[test]
fn a_child_of_a_send_the_watch_let_go_of_is_registered() {
    for (hours, queue, registered) in [
        (25.0, Value::Null, true),
        (23.0, Value::Null, false),
        (25.0, Value::from("an item"), false),
    ] {
        let mut w = chain("submission_unknown");
        let parent = w.parent.as_mut().unwrap();
        parent.insert("queue_id".into(), queue);
        parent.insert("detected_at".into(), Value::Float(NOW - 100_000.0));
        parent.insert("submitted_at".into(), Value::Float(NOW - hours * 3600.0));
        parent.insert("last_error".into(), "no_receipt_do_not_resend".into());
        w.engine().collect().unwrap();
        assert_eq!(called(&w, "register"), registered, "{hours} hours");
    }
}

fn a_child_waits(state: &str) {
    let mut w = chain(state);
    w.engine().collect().unwrap();
    assert!(!called(&w, "register"), "{state}");
    let parent = w.parent.as_mut().unwrap();
    parent.insert("user_joined".into(), Value::Bool(true));
    parent.insert("state".into(), "handed_over".into());
    w.engine().collect().unwrap();
    assert!(called(&w, "register"));
}

#[test]
fn failed_progress_reads_defer_only_the_affected_turn() {
    let mut w = chain("turn_completed");
    w.during_preflight = Some("progress");
    let mut engine = w.engine();
    for _ in 0..2 {
        engine.collect().unwrap();
    }
    assert_eq!(
        w.calls
            .borrow()
            .iter()
            .filter(|name| *name == "turn_progress")
            .count(),
        2
    );
    assert!(!called(&w, "register"));
}

#[test]
fn unreadable_progress_does_not_spend_a_childs_budget() {
    let mut w = chain("turn_completed");
    w.progress = None;
    w.engine().collect().unwrap();
    assert!(!called(&w, "register"));
    w.progress = Some(true);
    w.engine().collect().unwrap();
    assert!(called(&w, "register"));
}

#[test]
fn lag_at_the_first_look_is_durable_before_settle() {
    let w = World::default();
    let mut row = record();
    row.insert("state".into(), "withdrawn_unconfirmed".into());
    row.insert("withdraw_reason".into(), "paused".into());
    row.insert("withdraw_deleted".into(), Value::Bool(true));
    row.insert("withdrawn_at".into(), Value::Float(NOW - 1.0));
    w.current.replace(Some(row));
    w.lagging.set(true);
    let mut engine = w.engine();
    engine.observe_projections().unwrap();
    w.lagging.set(false);
    engine.watch().unwrap();
    assert_eq!(
        text_of(w.current.borrow().as_ref().unwrap(), "withdraw_reason"),
        Some("projection_stale")
    );
}

#[test]
fn missing_history_is_not_a_later_turn() {
    let mut w = World {
        missing: true,
        ..World::default()
    };
    w.current.replace(Some(record()));
    w.lagging.set(true);
    w.engine().tick().unwrap();
    assert!(!called(&w, "send"));
    assert_ne!(
        get(w.current.borrow().as_ref().unwrap(), "state"),
        &Value::from("superseded")
    );
    // It waits for its next look with the lag's own reason, and is not due before (this world's clock stands still).
    let next = get(w.current.borrow().as_ref().unwrap(), "next_retry_at").clone();
    assert_eq!(next, Value::Float(NOW + 60.0));
    let due = Value::Float(NOW - 1.0);
    let waits = w
        .current
        .borrow_mut()
        .as_mut()
        .unwrap()
        .insert("next_retry_at".into(), due);
    assert!(waits.is_some());
    w.missing = false;
    w.lagging.set(false);
    w.engine().tick().unwrap();
    assert!(called(&w, "send"));
}

#[test]
fn incompatible_queue_waits_before_spending_a_daily_claim() {
    let w = World {
        during_preflight: Some("old_cli"),
        ..World::default()
    };
    w.current.replace(Some(record()));
    w.engine().tick().unwrap();
    assert!(!called(&w, "reserve_ledgered"));
    assert!(!called(&w, "send"));
    let state = w.current.borrow();
    let row = state.as_ref().unwrap();
    assert_eq!(row["state"], Value::from("waiting_for_app"));
    assert_eq!(row["last_error"], Value::from("engine_incompatible"));
}

#[test]
fn changes_during_transport_preparation_return_the_claim_before_launch() {
    for change in [
        "app",
        "loaded",
        "latest",
        "queued",
        "error",
        "lag",
        "lock",
        "drained",
        "lag_after_queue",
        "reprojected",
        "daemon",
        "unchanged",
    ] {
        let w = World {
            during_preflight: Some(change),
            ..World::default()
        };
        w.current.replace(Some(record()));
        w.engine().tick().unwrap();
        assert!(called(&w, "send"));
        assert_eq!(called(&w, "launch"), change == "unchanged", "{change}");
        assert_eq!(
            called(&w, "release_claim"),
            change != "unchanged",
            "{change}"
        );
    }
}

#[test]
fn a_failed_last_marker_read_gives_the_claim_back() {
    let w = World {
        marker_error: true,
        ..World::default()
    };
    w.current.replace(Some(record()));
    w.engine().tick().unwrap();
    assert!(called(&w, "marker_presence"));
    assert!(!called(&w, "send"));
    assert!(called(&w, "release_claim"));
}

#[test]
fn already_removed_words_cannot_be_spent_again() {
    let w = World::default();
    w.current.replace(Some(record()));
    w.once.replace(Some("Only for the first attempt".into()));
    w.engine().tick().unwrap();
    assert!(called(&w, "unchanged"));
    let sent = w.sent.borrow();
    let words = sent.as_ref().unwrap().as_str().unwrap();
    assert!(!words.contains("Only for the first attempt"));
    assert!(!called(&w, "log.once_words_sent"));
    assert!(!called(&w, "restore"));
}

#[test]
fn a_failed_claim_reread_releases_only_the_claim_we_just_made() {
    let w = World::default();
    w.current.replace(Some(record()));
    w.fail_claim_read.set(true);
    w.engine().tick().unwrap();
    assert!(!w.fail_claim_read.get());
    assert!(!called(&w, "send"));
    assert!(called(&w, "release_claim"));
    // A fresh engine observing an existing claim cannot know that the launch never started.
    w.calls.borrow_mut().clear();
    w.engine().watch().unwrap();
    assert!(!called(&w, "release_claim"));
    assert!(!called(&w, "send"));
}

#[test]
fn a_failed_reread_reports_the_new_claim_to_the_ledger() {
    use car_policy::classify::gates::RESEND_RETURNED;
    use car_policy::plug::{Answer, Guarded, Hook, Plug};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Ledger(Arc<Mutex<Vec<(Value, Value)>>>);
    impl Plug for Ledger {
        fn moved(&self, record: &Value, state: &str) -> Hook<()> {
            // A second send that never left is told by its own word, never as a delivery nobody can prove.
            assert_ne!(state, "submission_unknown");
            if state == RESEND_RETURNED
                && let Value::Object(row) = record
            {
                self.0.lock().unwrap().push((
                    get(row, "submitted_at").clone(),
                    get(row, "last_claim_at").clone(),
                ));
            }
            Ok(Answer::Defer)
        }
    }
    let w = World::default();
    let ledger = Ledger::default();
    let mut engine = w.engine();
    engine.plug = Arc::new(Guarded::new(Box::new(ledger.clone())));
    let mut before = record();
    let (a, b) = engine.resend_window();
    let old = Value::Float(NOW - (a + b) / 2.0);
    before.insert("state".into(), "submission_unknown".into());
    before.insert(
        "last_error".into(),
        "queue_result_unknown_do_not_resend".into(),
    );
    before.insert("submitted_at".into(), old.clone());
    before.insert("last_claim_at".into(), old);
    w.current.replace(Some(before.clone()));
    w.fail_claim_read.set(true);
    let limits = engine.limits();
    engine
        .dispatch(
            &before,
            &"fixture-app".into(),
            &mut Default::default(),
            &limits,
            None,
            None,
            true,
            false,
        )
        .unwrap();
    assert!(!w.fail_claim_read.get(), "{:?}", w.calls.borrow());
    assert!(!called(&w, "send"));
    assert_eq!(
        *ledger.0.lock().unwrap(),
        vec![(Value::Float(NOW), Value::Float(NOW))]
    );
}

#[test]
fn an_ambiguous_parent_waits_for_handover_evidence_even_after_restart() {
    let mut w = chain("submission_unknown");
    w.parent
        .as_mut()
        .unwrap()
        .insert("last_error".into(), "ambiguous_receipt".into());
    w.observation_missing = true;
    for _ in 0..2 {
        w.engine().collect().unwrap();
        assert!(called(&w, "turn_observation"));
        assert!(!called(&w, "register"));
    }
    w.observation_missing = false;
    w.engine().collect().unwrap();
    assert!(called(&w, "register"));
    assert!(called(&w, "inherited"));
}
