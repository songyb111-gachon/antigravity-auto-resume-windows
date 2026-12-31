//! Rust twin of tests/test_control.py BridgeTests `test_a_dashboard_part_that_fails_costs_only_that_part` (seat amend,
//! tests/tag_amendments.json class W-d; DECISIONS.md "Two maintainer answers", 2026-12-01). The tag test makes `Store.history`
//! raise a StoreError whose text is the home's path, a Python patch no Rust store can see; it expects the Overview ok
//! with the status, the pending list and the week, the history alone `history_error` with the generic words, and no
//! path anywhere. No stored value fails the history alone on the Rust store: what the history reads, the pending list or
//! the week reads too. So the history fails here twice, for two stored reasons whose path is the home's (seat heldfix):
//!
//! * a finished record the store refuses (its thread id is the home's path): the history and the week read it, the
//!   pending list does not - the status and the pending list stay;
//! * a conversation tier the store refuses (the home's path), which every described list reads and the week does not:
//!   the history and the pending list fail, the status and the week stay.
//!
//! Between them, with the history failed, each of the status, the pending list and the week is still answered.

mod twin_common;

use car_control::bridge::Command;

use car_control::bridge::GENERIC_ERROR;
use car_control::commands::run;
use car_machine::json::{Map, Str, Value};
use car_store::records::Register;
use car_store::session::Store;

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const OTHER: &str = "0a1b2c3d-0003-7000-8000-000000000003";

fn detection(key: char, thread: &str) -> Map {
    let mut map = Map::new();
    let mut put = |name: &str, value: Value| {
        map.insert(Str::new(name), value);
    };
    put("thread_id", Value::from(thread));
    put(
        "turn_id",
        Value::from("0a1b2c3d-0002-7000-8000-000000000002"),
    );
    put("completed_at", Value::Float(110.0));
    put("started_at", Value::Float(105.0));
    put("ordinal", Value::from(2));
    put("interruption_id", Value::from(key.to_string().repeat(64)));
    put("reset_at", Value::Float(150.0));
    put("limit_type", Value::from("codex.primary"));
    put("uncertain", Value::Bool(false));
    put("category", Value::from("usage_limit"));
    map
}

fn keyed(key: char) -> Map {
    let mut map = Map::new();
    map.insert(
        Str::new("interruption_id"),
        Value::from(key.to_string().repeat(64)),
    );
    map
}

fn opened(name: &str) -> (twin_common::Made, String, std::path::PathBuf) {
    let made = twin_common::made(name);
    let home = made.control.paths.home.clone();
    run(&made.control, Command::Status, &Map::new()).expect("a status opens the state");
    let state = std::path::PathBuf::from(&made.control.paths.state_dir);
    {
        let store = Store::open(&state, made.control.host.links()).expect("the state");
        store
            .register(&detection('a', THREAD), 100.0, &Register::default())
            .unwrap();
        store
            .register(&detection('b', OTHER), 100.0, &Register::default())
            .unwrap();
    }
    run(&made.control, Command::Cancel, &keyed('b')).expect("the second record is cancelled");
    (made, home, state)
}

fn overview(control: &car_control::Control, home: &str) -> Map {
    let Ok(reply) = run(control, Command::Dashboard, &Map::new())
        .expect("the Overview answers")
        .into_value()
        .into_object()
    else {
        panic!("an object")
    };
    assert_eq!(reply.get("ok"), Some(&Value::Bool(true)));
    assert!(
        matches!(reply.get("status"), Some(Value::Object(_))),
        "the status stays: {reply:?}"
    );
    assert!(!reply.contains_key("history"), "{reply:?}");
    assert_eq!(
        reply.get("history_error"),
        Some(&Value::from(GENERIC_ERROR))
    );
    assert!(
        !format!("{reply:?}").contains(home),
        "no path in the Overview"
    );
    reply
}

#[test]
fn a_failed_history_costs_neither_the_status_nor_the_pending_list() {
    let (made, home, state) = opened("dashboard");
    let database = rusqlite::Connection::open(state.join("state.sqlite")).unwrap();
    database
        .execute(
            "UPDATE interruptions SET thread_id = ?1 WHERE thread_id = ?2",
            (home.as_str(), OTHER),
        )
        .unwrap();
    drop(database);
    let reply = overview(&made.control, &home);
    let Some(Value::Array(pending)) = reply.get("pending") else {
        panic!("the pending part stays: {reply:?}")
    };
    assert_eq!(pending.len(), 1);
    assert!(!reply.contains_key("pending_error"), "{reply:?}");
}

#[test]
fn a_failed_history_costs_neither_the_status_nor_the_week() {
    let (made, home, state) = opened("dashboard-week");
    {
        let store = Store::open(&state, made.control.host.links()).expect("the state");
        store
            .set_thread_tier(OTHER, &Value::from("notify_only"), 120.0, "gui")
            .expect("a tier is set");
    }
    let database = rusqlite::Connection::open(state.join("state.sqlite")).unwrap();
    database
        .execute(
            "UPDATE threads SET tier = ?1 WHERE thread_id = ?2",
            (home.as_str(), OTHER),
        )
        .unwrap();
    drop(database);
    let reply = overview(&made.control, &home);
    let Some(Value::Object(week)) = reply.get("week") else {
        panic!("the week stays: {reply:?}")
    };
    assert_eq!(week.get("period_days"), Some(&Value::from(7)), "{week:?}");
    assert!(!reply.contains_key("week_error"), "{reply:?}");
}

#[test]
fn delayed_seen_leaves_a_later_failure_unseen_across_restart() {
    let (made, _, state) = opened("seen-through");
    let control = &made.control;
    control.acknowledge_failure(Some(100.), true).unwrap();
    let db = rusqlite::Connection::open(state.join("state.sqlite")).unwrap();
    let fail = |thread, at: f64| {
        db.execute(
            "UPDATE interruptions SET state='failed', outcome_at=?1 WHERE thread_id=?2",
            (at, thread),
        )
        .unwrap()
    };
    let args = Map::from([("editing".into(), true.into())]);
    let status = |cmd| {
        run(control, cmd, &args)
            .unwrap()
            .into_value()
            .into_object()
            .unwrap()["status"]
            .clone()
            .into_object()
            .unwrap()
    };
    fail(THREAD, 201.5);
    let shown = status(Command::Dashboard);
    assert_eq!(shown.get("failure_through"), Some(&Value::Float(201.5)));
    fail(OTHER, 202.);
    assert_eq!(
        status(Command::Status)["failure_through"],
        Value::Float(202.)
    );
    let seen = |through| {
        run(
            control,
            Command::FailureSeen,
            &Map::from([("through".into(), through)]),
        )
    };
    assert!(seen(Value::Null).is_err());
    seen(shown["failure_through"].clone()).unwrap();
    let restarted = car_control::Control::new(
        control.paths.clone(),
        made.host.clone(),
        std::sync::Arc::new(car_policy::plug::Guarded::null()),
    );
    assert_eq!(restarted.failure_seen_at().unwrap(), Some(201.5));
    let status = restarted.get_status().unwrap().into_object().unwrap();
    assert_eq!(status["failure_unseen"], Value::Bool(true));
}
