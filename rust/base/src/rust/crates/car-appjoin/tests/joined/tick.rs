//! The ordinary case: it has to go through, or a refusal would be all that is tested.

use crate::rig::{Rig, text};
use crate::world::*;
use car_machine::app::evidence::TurnOutcome;

const HOUR: f64 = 3_600.0;

#[test]
fn a_used_up_limit_is_waited_for_and_continued_once() {
    let world = World::new(&ONE);
    let thread = world.stopped(1, PLAN);
    let mut rig = Rig::new(&world);
    rig.tick();
    assert_eq!(rig.records().len(), 1, "{:?}", rig.log.borrow());
    assert_eq!(rig.state(0), "waiting_reset");
    rig.run(RESET - 1.0, 60.0);
    assert_eq!(world.sent(), 0, "before the reset nothing is sent");
    rig.run(RESET + 300.0, 15.0);
    assert_eq!(world.sent(), 1, "{:?}", rig.log.borrow());
    let (_, act) = world.acts.borrow()[0].clone();
    assert!(act.starts_with(&format!("{thread} ")), "{act}");
    let record = rig.records().remove(0);
    assert!(act.ends_with(&text(&record, "marker")), "{act}");
    world.pass(20.0);
    world.end(
        &thread,
        TurnOutcome::Completed,
        world.clock.get(),
        None,
        true,
    );
    rig.run(RESET + 2.0 * HOUR, 60.0);
    assert_eq!(rig.state(0), "recovered", "{:?}", rig.log.borrow());
    rig.run(RESET + 12.0 * HOUR, 600.0);
    assert_eq!((world.sent(), rig.records().len()), (1, 1));
}

/// Antigravity never says "this turn did nothing": only "it did something", or nothing at all.
#[test]
fn a_turn_that_does_not_say_what_it_did_is_continued_once_and_not_called_recovered() {
    let world = World::new(&ONE);
    let thread = world.stopped(1, PLAN);
    world.blank.borrow_mut().insert("progress");
    let mut rig = Rig::new(&world);
    rig.run(RESET + 300.0, 30.0);
    let log = format!("{:?}", rig.log.borrow());
    assert_eq!((world.sent(), rig.records().len()), (1, 1), "{log}");
    let now = world.clock.get();
    let again = RESET + 5.0 * HOUR;
    world.pools.borrow_mut().get_mut(PLAN).unwrap().reset = again;
    world.end(&thread, TurnOutcome::Failed, now, Some(again), false);
    rig.run(again + HOUR, 600.0);
    assert_eq!(world.sent(), 1);
    rig.run(again + 48.0 * HOUR, HOUR);
    let log = format!("{:?}", rig.log.borrow());
    assert_eq!((world.sent(), rig.records().len()), (1, 1), "{log}");
    assert_eq!(rig.state(0), "outcome_unverified", "{log}");
}

#[test]
fn only_a_conversation_whose_kind_is_known_and_watched_is_taken_up() {
    for (kind, taken) in [
        (Some("persons"), 1),
        (Some("command_line"), 0),
        (Some("subagent"), 0),
        (None, 0),
    ] {
        let world = World::new(&ONE);
        let thread = world.stopped(1, PLAN);
        match kind {
            Some(kind) => world.with(&thread, |talk| talk.kind = kind),
            None => {
                world.blank.borrow_mut().insert("kind");
            }
        }
        let mut rig = Rig::new(&world);
        rig.run(RESET + HOUR, 300.0);
        assert_eq!(
            (rig.records().len(), world.sent()),
            (taken, taken),
            "{kind:?}"
        );
    }
}

#[test]
fn a_large_scan_keeps_every_reset_until_collection() {
    use car_appjoin::{AppSource, Source};
    use car_machine::json::Value;
    let world = World::new(&ONE);
    for n in 1..=4097 {
        world.stopped(n, PLAN);
    }
    let source = AppSource(crate::rig::join(&world));
    for _ in 0..2 {
        let rows = source
            .latest_failures(STOP - 1.0, &[], false, false)
            .unwrap();
        assert_eq!(rows.len(), 4097);
        for row in rows {
            let thread = text(&row, "thread_id");
            let turn = text(&row, "turn_id");
            let hint = source.reset_hint(&thread, &turn).unwrap();
            assert_eq!(hint.get("reset_at"), Some(&Value::Float(RESET)));
        }
    }
    let mut rig = Rig::new(&world);
    rig.engine.collect().unwrap();
    assert_eq!(rig.records().len(), 4097);
}

#[test]
fn an_ordinary_collection_still_dispatches() {
    let world = World::new(&ONE);
    world.stopped(1, PLAN);
    let mut rig = Rig::new(&world);
    rig.tick();
    world.clock.set(RESET);
    rig.run(RESET + 300.0, 30.0);
    assert_eq!(world.sent(), 1);
}

#[test]
fn card_boundary_unknown_stays_out_of_detection() {
    use car_appjoin::{AppSource, Source};
    use car_machine::json::Value;
    let world = World::new(&ONE);
    world.blank.borrow_mut().insert("known_code");
    world.stopped(1, PLAN);
    let source = AppSource(crate::rig::join(&world));
    assert!(
        source
            .latest_failures(STOP - 10., &[], true, true)
            .unwrap()
            .is_empty()
    );
    let rows = source.health_failures(STOP - 10.).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get("native_code"), Some(&Value::from("NewFault")));
    assert!(source.health_failures(STOP + 1.).unwrap().is_empty());
    let mut rig = Rig::new(&world);
    rig.tick();
    assert!(rig.records().is_empty());
    assert_eq!(world.sent(), 0);
}
