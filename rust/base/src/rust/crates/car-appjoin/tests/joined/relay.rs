//! Handing the request to this relay does not deliver the message.
use super::*;
use crate::rig::Rig;
use car_appjoin::hands::Delivery;

struct Relay(Rc<World>, String);

pub(super) fn hand_over(world: &Rc<World>, text: String) -> Did {
    Did::Done(Box::new(Relay(world.clone(), text)))
}

impl Answering for Relay {
    fn reply(self: Box<Self>, _: Duration) -> Option<Reply> {
        let Self(world, text) = *self;
        if !world.told("timeout") {
            return None;
        }
        let thread = text.split_once(' ').unwrap().0;
        if !world.told("person") {
            world.begin(thread, None, world.clock.get());
        }
        let stopped = world.with(thread, |talk| {
            talk.turns.len() == 1 && talk.turns[0].outcome == TurnOutcome::Failed
        });
        let bytes = if world.told("conditional") && !stopped || !world.told("private_undo") {
            b"refused".to_vec()
        } else {
            format!("taken {}", world.arrive(&text)).into_bytes()
        };
        Some(Reply { bytes, exit: None })
    }

    fn finish(self: Box<Self>, wait: Duration) -> Delivery {
        if !self.0.told("timeout") && self.0.told("taken_first") {
            Delivery::Claimed
        } else {
            self.reply(wait).map_or(Delivery::Unclear, Delivery::Reply)
        }
    }
}

fn new_relay(flags: &[&'static str]) -> (Rc<World>, String, Rig) {
    let world = World::new(&TWO);
    world
        .blank
        .borrow_mut()
        .extend(["pending_part", "no_queue", "receipt_id", "deferred"]);
    world.blank.borrow_mut().extend(flags.iter().copied());
    world.dedicated.set(true);
    let thread = world.stopped(1, FIRST_POOL);
    let mut rig = Rig::new(&world);
    rig.tick();
    world.clock.set(RESET + 120.0);
    rig.tick();
    (world, thread, rig)
}

#[test]
fn the_relay_itself_checks_immediately_before_sending() {
    for flags in [&[][..], &["person"][..], &["conditional"][..]] {
        let (world, thread, _rig) = new_relay(flags);
        assert_eq!(world.sent(), usize::from(!flags.contains(&"conditional")));
        let ours = world.with(&thread, |talk| {
            talk.turns
                .iter()
                .filter(|turn| turn.marker.is_some())
                .count()
        });
        assert_eq!(ours, usize::from(flags.is_empty()));
    }
}

#[test]
fn only_a_proven_withdrawal_keeps_the_wait() {
    for (flags, retry) in [
        (&["timeout", "exclusive"][..], true),
        (&["timeout", "exclusive", "taken_first"][..], false),
        (&["timeout"][..], false),
        (&["private_undo"][..], true),
    ] {
        let (world, thread, mut rig) = new_relay(flags);
        assert_eq!(world.sent(), 1);
        assert_eq!(rig.state(0) == "submission_unknown", !retry, "{flags:?}");
        world.blank.borrow_mut().remove("timeout");
        world.blank.borrow_mut().remove("private_undo");
        rig = rig.restarted();
        rig.run(RESET + 7200.0, 300.0);
        assert_eq!(world.sent(), 1 + usize::from(retry), "{flags:?}");
        assert_eq!(
            world.with(&thread, |talk| talk.turns.len()),
            1 + usize::from(retry)
        );
    }
}
