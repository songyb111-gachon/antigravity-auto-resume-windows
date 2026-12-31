//! A plug requests a second act while the first is still in transit.

use crate::rig::Rig;
use crate::world::*;
use car_machine::app::evidence::TurnOutcome;
use car_machine::app::ids::Marker;
use car_machine::json::Value;
use car_policy::plug::{Alternative, Answer, Guarded, Hook, HookFailed, Plug, Point};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Retry(Arc<AtomicUsize>);

impl Plug for Retry {
    fn wants(&self, point: Point) -> Result<bool, HookFailed> {
        Ok(point == Point::Schedule)
    }

    fn schedule(&self, row: &Value, _: &Value) -> Hook<Alternative> {
        if matches!(row, Value::Object(row) if row.get("state") == Some(&Value::from("submission_unknown")))
        {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(Answer::Is(Alternative::Resend))
        } else {
            Ok(Answer::Defer)
        }
    }
}

fn plugged(answer: Answers) -> (Rig, Arc<AtomicUsize>) {
    let world = World::new(&ONE);
    world.stopped(1, "plan");
    world.answers.set(answer);
    let mut rig = Rig::new(&world);
    let calls = Arc::new(AtomicUsize::new(0));
    rig.engine.options.resend_until_seconds = 1200.0;
    rig.engine.plug = Arc::new(Guarded::new(Box::new(Retry(calls.clone()))));
    rig.tick();
    world.clock.set(RESET);
    rig.run(RESET + 60.0, 5.0);
    assert_eq!(world.sent(), 1, "{:?}", rig.log.borrow());
    (rig, calls)
}

#[test]
fn a_plug_cannot_resend_an_act_still_in_transit() {
    let (mut rig, calls) = plugged(Answers::Silent(false));
    assert_eq!(rig.state(0), "submission_unknown");
    let world = rig.world.clone();
    let sent = world.acts.borrow()[0].clone();
    let (after, until) = rig.engine.resend_window();
    world.clock.set(sent.0 + after.max(120.0));
    rig.run(sent.0 + until + 60.0, 30.0);
    assert!(calls.load(Ordering::Relaxed) > 0, "{:?}", rig.log.borrow());
    assert_eq!(world.sent(), 1, "{:?}", rig.log.borrow());
    let marker = Marker::read(P, sent.1.split_whitespace().next_back().unwrap()).unwrap();
    world.begin(&uuid(1, 1), Some(marker), world.clock.get());
    rig.run(world.clock.get() + 300.0, 15.0);
    world.end(
        &uuid(1, 1),
        TurnOutcome::Completed,
        world.clock.get(),
        None,
        true,
    );
    rig.run(world.clock.get() + 3600.0, 60.0);
    assert_eq!(rig.state(0), "recovered", "{:?}", rig.log.borrow());
    assert_eq!(world.sent(), 1);
}

#[test]
fn a_plug_does_not_block_ordinary_delivery() {
    let (mut rig, _) = plugged(Answers::Taken);
    let world = rig.world.clone();
    world.end(
        &uuid(1, 1),
        TurnOutcome::Completed,
        world.clock.get(),
        None,
        true,
    );
    rig.run(world.clock.get() + 600.0, 60.0);
    assert_eq!(rig.state(0), "recovered");
    assert_eq!(world.sent(), 1);
}
