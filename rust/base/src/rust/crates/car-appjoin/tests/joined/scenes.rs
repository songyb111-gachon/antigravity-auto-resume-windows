//! A product whose turn ids name reusable positions in the conversation.
use crate::rig::{Rig, text};
use crate::world::*;
use car_machine::json::{Map, Value};

#[test]
fn edited_step_stops_again() {
    for watched in [true, false] {
        let world = World::new(&TWO);
        world.blank.borrow_mut().insert("step_identity");
        let thread = world.stopped(1, FIRST_POOL);
        let mut rig = Rig::new(&world);
        rig.tick();
        assert_eq!(rig.state(0), "waiting_reset");
        let old = text(&rig.records()[0], "marker");
        world.with(&thread, |talk| {
            talk.turns[0].began += 600.0;
            talk.turns[0].ended = Some(STOP + 600.0);
        });
        if watched {
            world.pass(660.0);
            rig.tick();
        } else {
            rig = rig.restarted();
        }
        world.clock.set(RESET);
        rig.run(RESET + 1200.0, 60.0);
        assert_eq!(world.sent(), 1, "{watched} {:?}", rig.log.borrow());
        assert_eq!(rig.records().len(), 2);
        assert!(!world.acts.borrow()[0].1.ends_with(&old));
    }
}

/// An installation knows its folder: the record of the attempt before is then no second owner of the new one.
#[test]
fn an_edited_step_is_continued_where_the_folder_is_known() {
    for named in [true, false] {
        for watched in [true, false] {
            let world = World::new(&TWO);
            world.blank.borrow_mut().insert("step_identity");
            if named {
                world.blank.borrow_mut().insert("named_home");
            }
            let open = |rig: &mut Rig| {
                if !named {
                    rig.engine.default_home_key = "b".repeat(64);
                }
            };
            let thread = world.stopped(1, FIRST_POOL);
            let mut rig = Rig::new(&world);
            open(&mut rig);
            rig.tick();
            let old = text(&rig.records()[0], "marker");
            world.with(&thread, |talk| {
                talk.turns[0].began += 600.0;
                talk.turns[0].ended = Some(STOP + 600.0);
            });
            if watched {
                world.pass(660.0);
                rig.tick();
            } else {
                rig = rig.restarted();
                open(&mut rig);
            }
            world.clock.set(RESET);
            rig.run(RESET + 1200.0, 60.0);
            assert_eq!(world.sent(), 1, "{named} {watched} {:?}", rig.log.borrow());
            assert_eq!(rig.records().len(), 2);
            assert!(!world.acts.borrow()[0].1.ends_with(&old));
        }
    }
}

/// Two watchers' records of one stop have one time: an edited step's rule never lets either of them send.
#[test]
fn two_records_of_one_stop_still_hold_each_other() {
    let world = World::new(&TWO);
    let folder = "a".repeat(64);
    world
        .blank
        .borrow_mut()
        .extend(["step_identity", "named_home"]);
    world.stopped(1, FIRST_POOL);
    let mut rig = Rig::new(&world);
    rig.tick();
    world.blank.borrow_mut().remove("named_home");
    rig = rig.restarted();
    rig.engine.default_home_key = folder.clone();
    rig.tick();
    let records = rig.records();
    assert_eq!(records.len(), 2);
    assert_eq!(
        records[0].get("completed_at"),
        records[1].get("completed_at")
    );
    world.clock.set(RESET);
    rig.run(RESET + 1200.0, 60.0);
    assert_eq!(world.sent(), 0, "{:?}", rig.log.borrow());
}

#[test]
fn legacy_completion_after_a_long_pause() {
    for completed in [STOP, STOP - 60.0] {
        let world = World::new(&TWO);
        world.blank.borrow_mut().insert("step_identity");
        let thread = world.stopped(1, FIRST_POOL);
        let rig = Rig::new(&world);
        let event = world.with(&thread, |talk| talk.turns[0].event.to_string());
        let id = car_machine::domain::ids::interruption_id(
            &Value::from(thread.as_str()),
            &Value::from(event.as_str()),
            &Value::Float(STOP - 60.0),
            &Value::from(10),
            &Value::Null,
        )
        .unwrap();
        let mut row = Map::new();
        for (key, value) in [
            ("thread_id", Value::from(thread.as_str())),
            ("turn_id", Value::from(event.as_str())),
            ("interruption_id", Value::from(id.as_str())),
            ("completed_at", Value::Float(completed)),
            ("started_at", Value::Float(STOP - 60.0)),
            ("ordinal", Value::from(10)),
            ("reset_at", Value::Float(RESET)),
            ("limit_type", Value::from("5h")),
            ("uncertain", Value::Bool(false)),
        ] {
            row.insert(key.into(), value);
        }
        let options = car_store::records::Register {
            next_retry_at: Some(RESET),
            ..Default::default()
        };
        assert!(
            rig.store
                .register(&row, world.clock.get(), &options)
                .unwrap()
        );
        let mut rig = rig.restarted();
        rig.store.set_enabled(false, STOP + 100.0).unwrap();
        let back = STOP + 28800.0;
        world.clock.set(back);
        rig.store.set_enabled(true, back).unwrap();
        rig.run(back + 600.0, 60.0);
        assert_eq!(world.sent(), 1, "{completed} {:?}", rig.log.borrow());
        world.end(
            &thread,
            car_machine::app::evidence::TurnOutcome::Completed,
            world.clock.get(),
            None,
            true,
        );
        rig.run(back + 1200.0, 60.0);
        assert_eq!(rig.state(0), "recovered", "{:?}", rig.log.borrow());
        let saved = rig.store.get(&id).unwrap().unwrap();
        assert_eq!(saved.get("completed_at"), Some(&Value::Float(completed)));
    }
}

#[test]
fn new_step_records_preserve_completion() {
    let world = World::new(&TWO);
    world.blank.borrow_mut().insert("step_identity");
    world.stopped(1, FIRST_POOL);
    let mut rig = Rig::new(&world);
    rig.tick();
    assert_eq!(
        rig.records()[0].get("completed_at"),
        Some(&Value::Float(STOP))
    );
}

fn passing(earlier: bool) -> (std::rc::Rc<World>, Rig) {
    use car_machine::app::evidence::TurnOutcome;
    let world = World::new(&TWO);
    world.blank.borrow_mut().insert("passing");
    let thread = world.stopped(1, FIRST_POOL);
    if earlier {
        world.begin(&thread, None, STOP + 2.0);
        world.end(&thread, TurnOutcome::Failed, STOP + 10.0, None, true);
    } else {
        world.with(&thread, |talk| talk.turns[0].reset = None);
    }
    world.pools.borrow_mut().get_mut(FIRST_POOL).unwrap().left = 1.0;
    world.clock.set(STOP + 30.0);
    let mut rig = Rig::new(&world);
    rig.tick();
    assert_eq!(text(&rig.records()[0], "category"), "server_5xx");
    (world, rig)
}

#[test]
fn a_fresh_reading_lifts_an_earlier_limit_for_a_passing_error() {
    let (world, mut rig) = passing(true);
    rig.run(STOP + 1200.0, 60.0);
    assert_eq!(world.sent(), 1, "{:?}", rig.log.borrow());
}

#[test]
fn a_passing_error_without_a_reading_still_waits() {
    let (world, mut rig) = passing(true);
    world.blank.borrow_mut().insert("live");
    rig.run(STOP + 1200.0, 60.0);
    assert_eq!(world.sent(), 0);
}

#[test]
fn a_passing_error_needs_a_sample_since_detection() {
    let (world, mut rig) = passing(false);
    world.sample.set(Some(STOP + 5.0));
    rig.run(STOP + 240.0, 30.0);
    assert!(world.count(Call::Usage) > 0);
    assert_eq!(world.sent(), 0);
    world.sample.set(None);
    rig.run(STOP + 1800.0, 60.0);
    assert_eq!(world.sent(), 1);
}

#[test]
fn sample_age_is_bounded_even_after_detection_and_restart() {
    for age in [301.0, 300.0] {
        let (world, rig) = passing(false);
        let mut rig = rig.restarted();
        world.clock.set(STOP + 600.0);
        world.sample.set(Some(world.clock.get() - age));
        rig.tick();
        assert_eq!(
            world.sent(),
            usize::from(age == 300.0),
            "{age} {:?}",
            rig.log.borrow()
        );
    }
}

#[test]
fn a_lower_bound_or_conflicting_resets_are_not_a_written_reset() {
    for mode in ["lower_bound", "conflict", "exact"] {
        let world = World::new(&TWO);
        world.stopped(1, FIRST_POOL);
        world.pools.borrow_mut().get_mut(FIRST_POOL).unwrap().told = false;
        if mode == "conflict" {
            let second = world.stopped(2, FIRST_POOL);
            world.with(&second, |talk| talk.turns[0].reset = Some(RESET - 60.0));
        } else if mode == "lower_bound" {
            world.blank.borrow_mut().insert("exact");
        }
        let mut rig = Rig::new(&world);
        rig.tick();
        world.clock.set(RESET);
        rig.run(RESET + 300.0, 60.0);
        assert_eq!(world.sent(), usize::from(mode == "exact"), "{mode}");
        world.pools.borrow_mut().get_mut(FIRST_POOL).unwrap().told = true;
        rig.run(RESET + 1800.0, 60.0);
        assert_eq!(world.sent(), if mode == "conflict" { 2 } else { 1 });
    }
}

#[test]
fn anonymous_meter_requires_permission_and_never_overrides_disagreement() {
    for (allow, other, expected) in [(true, false, 1), (false, false, 0), (true, true, 0)] {
        let world = World::new(&TWO);
        world.stopped(1, FIRST_POOL);
        world.blank.borrow_mut().insert("single_account");
        if allow {
            world.blank.borrow_mut().insert("allow_anonymous");
        }
        if other {
            world
                .blank
                .borrow_mut()
                .extend(["anonymous", "other_account"]);
        }
        let mut rig = Rig::new(&world);
        rig.tick();
        world.clock.set(RESET);
        rig.run(RESET + 300.0, 60.0);
        assert_eq!(world.sent(), expected, "{allow} {other}");
    }
}

#[test]
fn an_absent_pending_reader_needs_a_product_without_a_queue() {
    for no_queue in [false, true] {
        let world = World::new(&TWO);
        world.stopped(1, FIRST_POOL);
        world.blank.borrow_mut().insert("pending_part");
        if no_queue {
            world.blank.borrow_mut().insert("no_queue");
            world.blank.borrow_mut().insert("receipt_id");
        }
        let mut rig = Rig::new(&world);
        rig.tick();
        world.clock.set(RESET);
        rig.run(RESET + 600.0, 60.0);
        assert_eq!(
            world.sent(),
            usize::from(no_queue),
            "{no_queue} {:?}",
            rig.log.borrow()
        );
        assert_eq!(world.count(Call::Pending), 0);
    }
}

#[test]
fn the_engine_keeps_usage_windows_even_without_a_reset() {
    for known in [true, false] {
        let world = World::new(&ONE);
        world.stopped(1, PLAN);
        if !known {
            world.blank.borrow_mut().insert("window_reset");
        }
        let mut rig = Rig::new(&world);
        rig.tick();
        world.clock.set(RESET + 120.0);
        rig.tick();
        assert_eq!(world.sent(), 1);
        let (_, windows) = rig
            .engine
            .last_usage()
            .expect("usage reached the heartbeat");
        let Value::Object(window) = &windows[0] else {
            panic!()
        };
        assert_eq!(text(window, "bucket"), BUCKET);
        assert_eq!(text(window, "window"), "primary");
        assert_eq!(window.get("window_minutes"), Some(&Value::from(300)));
        assert_eq!(
            window.get("reset_at"),
            Some(&if known {
                Value::from(RESET as i64)
            } else {
                Value::Null
            })
        );
    }
}

#[test]
fn only_a_pending_read_is_polled_soon_and_uncached() {
    for pending in [true, false] {
        let (world, mut rig) = passing(false);
        let missing = if pending { "refresh" } else { "live" };
        world.blank.borrow_mut().insert(missing);
        let now = STOP + 600.0;
        world.clock.set(now);
        rig.tick();
        assert_eq!(world.sent(), 0);
        assert_eq!(rig.state(0), "waiting_for_usage");
        let wait = if pending { 15.0 } else { 900.0 };
        assert_eq!(
            rig.records()[0].get("next_retry_at"),
            Some(&Value::Float(now + wait))
        );
        assert_eq!(rig.engine.usage_cached().is_none(), pending);
        world.blank.borrow_mut().remove(missing);
        world.pass(wait);
        rig.tick();
        assert_eq!(world.sent(), 1);
    }
}

#[test]
fn fractional_retry_after_is_rounded_up() {
    use car_appjoin::{AppSource, Source};
    let world = World::new(&TWO);
    world.blank.borrow_mut().extend(["fractional", "passing"]);
    let thread = world.stopped(1, FIRST_POOL);
    world.with(&thread, |talk| talk.turns[0].reset = None);
    let source = AppSource(crate::rig::join(&world));
    let rows = source
        .latest_failures(STOP - 100.0, &[], false, false)
        .unwrap();
    assert_eq!(rows[0].get("retry_after"), Some(&Value::from(181)));
    world.pools.borrow_mut().get_mut(FIRST_POOL).unwrap().left = 1.0;
    let mut rig = Rig::new(&world);
    rig.tick();
    world.pass(180.0);
    rig.tick();
    assert_eq!(world.sent(), 0);
    world.pass(1.0);
    rig.tick();
    assert_eq!(world.sent(), 1);
}

#[test]
fn the_smallest_table_wait_is_still_a_wait() {
    use car_appjoin::{AppSource, Source};
    use car_machine::app::ids::CategoryId;
    use car_machine::app::spec::*;
    use std::time::Duration;
    static SHORT: Spec = Spec {
        failures: &[
            FailureRule {
                category: CategoryId::lit("usage_limit"),
                kind: FailureKind::Limit,
                minimum: Duration::from_nanos(1),
            },
            FailureRule {
                category: UNKNOWN_CATEGORY,
                kind: FailureKind::Unknown,
                minimum: Duration::ZERO,
            },
        ],
        ..crate::world::SPEC
    };
    let world = World::new(&SHORT);
    world.stopped(1, PLAN);
    let source = AppSource(crate::rig::join(&world));
    let rows = source
        .latest_failures(STOP - 100.0, &[], false, false)
        .unwrap();
    assert_eq!(rows[0].get("retry_after"), Some(&Value::from(1)));
    let mut rig = Rig::new(&world);
    rig.tick();
    world.clock.set(RESET + 120.0);
    rig.tick();
    assert_eq!(world.sent(), 1);
}

#[test]
fn reusing_a_step_invalidates_the_previous_usage_sample() {
    use car_appjoin::{AppBackend, AppSource, Backend, Source};
    let world = World::new(&TWO);
    world.blank.borrow_mut().insert("step_identity");
    let thread = world.stopped(1, FIRST_POOL);
    let join = crate::rig::join(&world);
    let source = AppSource(join.clone());
    let backend = AppBackend(join);
    source
        .latest_failures(STOP - 100.0, &[], false, false)
        .unwrap();
    backend.usage_about(&thread);
    backend.usage().unwrap();
    let first = backend.usage_image().unwrap();
    world.with(&thread, |talk| {
        talk.turns[0].began += 5.0;
        talk.turns[0].ended = Some(STOP + 5.0);
    });
    world.pass(6.0);
    source
        .latest_failures(STOP - 100.0, &[], false, false)
        .unwrap();
    assert!(backend.usage_image() != Some(first));
}

#[test]
fn a_step_without_a_current_identity_cannot_release_either_attempt() {
    let world = World::new(&TWO);
    world.blank.borrow_mut().insert("step_identity");
    world.stopped(1, FIRST_POOL);
    let mut rig = Rig::new(&world);
    rig.tick();
    world.blank.borrow_mut().insert("identity");
    world.clock.set(RESET);
    rig.run(RESET + 300.0, 60.0);
    assert_eq!(world.sent(), 0);
    world.blank.borrow_mut().remove("identity");
    rig.run(RESET + 2400.0, 60.0);
    assert_eq!(world.sent(), 1);
}

#[test]
fn a_fixed_turn_keeps_the_native_identity_drift_guard() {
    let world = World::new(&TWO);
    let thread = world.stopped(1, FIRST_POOL);
    let mut rig = Rig::new(&world);
    rig.tick();
    world.with(&thread, |talk| talk.turns[0].ended = Some(STOP + 5.0));
    world.pass(6.0);
    rig.tick();
    world.clock.set(RESET);
    rig.run(RESET + 300.0, 60.0);
    assert_eq!(rig.records().len(), 1);
    assert_eq!(world.sent(), 0);
}

#[test]
fn a_limit_in_another_conversation_keeps_its_own_wait() {
    let world = World::new(&TWO);
    world
        .blank
        .borrow_mut()
        .extend(["passing", "step_identity"]);
    world.stopped(1, FIRST_POOL);
    let thread = world.stopped(3, FIRST_POOL);
    world.with(&thread, |talk| {
        let turn = &mut talk.turns[0];
        turn.began = STOP + 30.0;
        turn.ended = Some(STOP + 32.0);
        turn.reset = None;
    });
    world.pools.borrow_mut().get_mut(FIRST_POOL).unwrap().left = 1.0;
    world.clock.set(STOP + 60.0);
    let mut rig = Rig::new(&world);
    rig.tick();
    assert_eq!(rig.records().len(), 2);
    rig.run(RESET - 60.0, 60.0);
    assert_eq!(world.sent(), 1, "{:?}", rig.log.borrow());
    assert!(world.acts.borrow()[0].1.starts_with(&thread));
    assert_eq!(
        rig.records()
            .iter()
            .filter(|row| text(row, "state") == "waiting_reset")
            .count(),
        1
    );
}

#[test]
fn a_named_home_keys_the_attempt_by_message_time_across_restart() {
    let world = World::new(&TWO);
    world
        .blank
        .borrow_mut()
        .extend(["step_identity", "named_home"]);
    let thread = world.stopped(1, FIRST_POOL);
    let mut rig = Rig::new(&world);
    rig.tick();
    let event = world.with(&thread, |talk| talk.turns[0].event.to_string());
    let id = car_machine::domain::ids::interruption_id(
        &Value::from(thread.as_str()),
        &Value::from(event.as_str()),
        &Value::Float(STOP - 60.0),
        &Value::from(10),
        &Value::from("a".repeat(64)),
    )
    .unwrap();
    assert_eq!(text(&rig.records()[0], "interruption_id"), id);
    rig = rig.restarted();
    world.clock.set(RESET + 60.0);
    rig.tick();
    assert_eq!(world.sent(), 1, "{:?}", rig.log.borrow());
}

#[test]
fn a_scan_cannot_replace_the_blocked_pool_saved_at_detection() {
    use car_appjoin::{AppBackend, AppSource, Backend, Source, WatchSource};
    for saved in [SECOND_POOL, "unknown", FIRST_POOL] {
        for record_first in [false, true] {
            let world = World::new(&TWO);
            let thread = world.stopped(1, FIRST_POOL);
            let mut rig = Rig::new(&world);
            rig.tick();
            let mut row = rig.records().remove(0);
            row.insert("blocked_pool".into(), Value::from(saved));
            world.clock.set(RESET + 10.0);
            let join = crate::rig::join(&world);
            let source = AppSource(join.clone());
            let backend = AppBackend(join);
            let restore = || source.recorded_turns(&mut [&row].into_iter());
            if record_first {
                restore();
            }
            source
                .latest_failures(STOP - 100.0, &[], false, false)
                .unwrap();
            if !record_first {
                restore();
            }
            backend.usage_about(&thread);
            for live in [false, true] {
                world.pools.borrow_mut().get_mut(FIRST_POOL).unwrap().told = live;
                let Value::Object(ref answer) = backend.usage().unwrap() else {
                    panic!()
                };
                assert_eq!(
                    answer.get("available") == Some(&Value::Bool(true)),
                    live || saved == FIRST_POOL,
                    "{saved} {record_first} {live}"
                );
            }
        }
    }
}
