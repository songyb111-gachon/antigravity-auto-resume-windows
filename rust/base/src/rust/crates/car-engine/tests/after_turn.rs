//! The position a history read counts from belongs to exactly one turn.
mod r6_world;

use car_engine::Row;
use car_engine::py::with;
use car_machine::json::Value;
use car_scheduler::watch::{correlate, watch_record, withdraw_reason};
use r6_world::{NOW, World, record};

fn failure(turn: &str, ordinal: i64) -> Row {
    with(
        &record(),
        vec![("turn_id", turn.into()), ("ordinal", ordinal.into())],
    )
}

fn checked(world: &World, ordinal: i64, turn: Option<&str>) {
    assert_eq!(
        world.after.take(),
        Some((Value::from(ordinal), turn.map(str::to_owned))),
        "{:?}",
        world.calls.borrow()
    );
}

#[test]
fn progress_uses_the_failure_even_after_a_recovery() {
    let world = World::default();
    let mut engine = world.engine();
    let row = with(
        &failure("failed", 17),
        vec![("recovery_turn_id", "ran".into())],
    );
    world.calls.borrow_mut().clear();
    assert_eq!(engine.supersede_reason(&row).0, "superseded");
    assert_eq!(*world.calls.borrow(), ["progress"]);
    checked(&world, 17, Some("failed"));
}

#[test]
fn carry_asks_about_the_resumed_predecessor_not_the_new_failure() {
    let world = World {
        listed: true,
        parent: Some(with(
            &failure("previous", 12),
            vec![
                ("interruption_id", "parent".into()),
                ("state", "resumed".into()),
                ("home_key", "".into()),
                ("recovery_turn_id", "ran".into()),
                ("no_progress_count", 1.into()),
            ],
        )),
        ..World::default()
    };
    world.engine().collect().unwrap();
    checked(&world, 12, Some("previous"));
}

#[test]
fn compaction_counts_from_the_failure_not_the_newest_turn() {
    let world = World::default();
    let engine = world.engine();
    let row = with(
        &failure("failed", 41),
        vec![("category", "terminal_invalid".into())],
    );
    world.calls.borrow_mut().clear();
    assert!(
        !engine
            .compacted_since(&row, &failure("latest", 67))
            .unwrap()
    );
    assert_eq!(*world.calls.borrow(), ["later_turns"]);
    checked(&world, 41, Some("failed"));
}

#[test]
fn correlation_counts_from_the_record_not_the_receipt() {
    let world = World::default();
    let row = failure("failed", 30);
    let receipt = failure("received", 35);
    world.current.replace(Some(row.clone()));
    world.receipt.replace(Some(receipt.clone()));
    correlate(&mut world.engine(), &row, &receipt).unwrap();
    checked(&world, 30, Some("failed"));
}

#[test]
fn withdrawal_reads_the_current_pair_each_time() {
    let world = World::default();
    let mut engine = world.engine();
    let mut row = failure("first", 8);
    let _ = withdraw_reason(&mut engine, &row).unwrap();
    checked(&world, 8, Some("first"));
    row.extend(failure("next", 14));
    let _ = withdraw_reason(&mut engine, &row).unwrap();
    checked(&world, 14, Some("next"));
    row.shift_remove("turn_id");
    let _ = withdraw_reason(&mut engine, &row).unwrap();
    checked(&world, 14, None);
}

#[test]
fn settling_a_withdrawal_still_counts_from_the_failed_turn() {
    let world = World::default();
    let row = with(
        &failure("failed", 63),
        vec![
            ("state", "withdrawn_unconfirmed".into()),
            ("withdraw_reason", "paused".into()),
            ("withdraw_deleted", true.into()),
            ("withdrawn_at", Value::Float(NOW - 3600.0)),
        ],
    );
    world.current.replace(Some(row.clone()));
    watch_record(&mut world.engine(), &row).unwrap();
    checked(&world, 63, Some("failed"));
}

#[test]
fn an_ordinal_alone_cannot_borrow_the_latest_id() {
    let world = World {
        latest_turn: Some(with(
            &failure("newest", 21),
            vec![("status", "completed".into())],
        )),
        ..World::default()
    };
    let row = with(
        &record(),
        vec![("purpose", "continuation".into()), ("ordinal", 21.into())],
    );
    assert!(
        world
            .engine()
            .record_problem_own(&row, &"fixture-app".into())
            .unwrap()
            .is_none()
    );
    checked(&world, 21, None);
}
