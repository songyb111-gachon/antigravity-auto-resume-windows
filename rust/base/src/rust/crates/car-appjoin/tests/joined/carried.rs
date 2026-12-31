use crate::rig::{Rig, text};
use crate::world::*;
use car_machine::json::Value;

#[test]
fn dash_is_padded_only_on_an_argument_route_before_recording() {
    for argument in [true, false] {
        for message in ["- go on with the list", "go on"] {
            let mut spec = ONE;
            let mut route = spec.routes[0].clone();
            route.as_argument = argument;
            spec.routes = Box::leak(Box::new([route]));
            let world = World::new(Box::leak(Box::new(spec)));
            world.stopped(1, PLAN);
            let mut rig = Rig::new(&world);
            let settings = &mut rig.engine.policy_values;
            settings.insert("continuation_style".into(), Value::from("custom"));
            settings.insert("custom_message_mode".into(), Value::from("global"));
            settings.insert("custom_message".into(), Value::from(message));
            rig.tick();
            world.clock.set(RESET + 120.0);
            rig.tick();
            assert_eq!(
                world.sent(),
                1,
                "{argument} {message} {:?}",
                rig.log.borrow()
            );
            let acts = world.acts.borrow();
            let (_, words) = acts[0].1.split_once(' ').unwrap();
            let prefix = if argument && message.starts_with('-') {
                " "
            } else {
                ""
            };
            assert!(
                words.starts_with(&format!("{prefix}{message}")),
                "{words:?}"
            );
            let digest = car_machine::hash::hex(&car_machine::hash::sha256(words.as_bytes()));
            assert!(text(&rig.records()[0], "gate_eval").contains(&digest));
        }
    }
}
