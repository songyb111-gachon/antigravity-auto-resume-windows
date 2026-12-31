//! What a person has to look at is told once, whichever app stopped.
use crate::rig::Rig;
use crate::world::*;
use car_machine::app::evidence::TurnOutcome;
use car_machine::app::ids::CategoryId;
use car_machine::app::spec::{FailureKind, FailureRule, Spec, UNKNOWN_CATEGORY};
use car_machine::json::Value;
use std::time::Duration;

static PERSON: Spec = Spec {
    failures: &[
        FailureRule {
            category: CategoryId::lit("usage_limit"),
            kind: FailureKind::Limit,
            minimum: Duration::ZERO,
        },
        FailureRule {
            category: CategoryId::lit("terminal_auth"),
            kind: FailureKind::NeedsPerson,
            minimum: Duration::ZERO,
        },
        FailureRule {
            category: UNKNOWN_CATEGORY,
            kind: FailureKind::Unknown,
            minimum: Duration::ZERO,
        },
    ],
    ..SPEC
};

#[test]
fn a_stop_for_a_person_and_a_stalled_turn_are_each_told_once() {
    let world = World::new(&PERSON);
    let thread = world.stopped(1, PLAN);
    world.with(&thread, |talk| talk.turns[0].reset = None);
    world.blank.borrow_mut().insert("signed_in");
    let quiet = world.stopped(2, PLAN);
    world.end(&quiet, TurnOutcome::Completed, STOP, None, true);
    world.begin(&quiet, None, STOP);
    world.clock.set(STOP + 30.0);
    let mut rig = Rig::new(&world);
    for (name, value) in [
        ("notifications", Value::Bool(true)),
        ("notify_needs_you", Value::Bool(true)),
        ("notify_needs_you_auth", Value::Bool(true)),
        ("stall_after", Value::from("m10")),
    ] {
        rig.engine.policy_values.insert(name.into(), value);
    }
    let told = |rig: &Rig| {
        let log = rig.log.borrow();
        let count = |word: &str| log.iter().filter(|event| *event == word).count();
        (count("needs_you_notice"), count("needs_you_unavailable"))
    };
    rig.tick();
    assert_eq!(told(&rig), (1, 0), "{:?}", rig.log.borrow());
    assert!(rig.records().is_empty(), "nothing here is continued");
    rig.run(STOP + 1200.0, 60.0);
    assert_eq!(told(&rig), (2, 0), "{:?}", rig.log.borrow());
}
