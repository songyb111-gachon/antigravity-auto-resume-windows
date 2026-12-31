mod r6_world;
use car_machine::json::Value;
use car_policy::plug::{Answer, Guarded, Hook, Plug, Unloaded};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[test]
fn a_restarted_app_offers_the_unopened_conversation_to_the_route() {
    struct Recorder(Arc<AtomicBool>);
    impl Plug for Recorder {
        fn unloaded(&self, record: &Value) -> Hook<Unloaded> {
            if let Value::Object(map) = record
                && map.get("holder") == Some(&Value::from("app_free"))
            {
                self.0.store(true, Ordering::Relaxed);
            }
            // Record the offer, leaving the mock backend idle.
            Ok(Answer::Defer)
        }
    }
    for (status, expected) in [("notLoaded", true), ("unknown", false)] {
        let world = r6_world::World {
            app_status: Some(status),
            ..Default::default()
        };
        world.current.replace(Some(r6_world::record()));
        let mut engine = world.engine();
        let called = Arc::new(AtomicBool::new(false));
        engine.plug = Arc::new(Guarded::new(Box::new(Recorder(called.clone()))));
        engine.tick().unwrap();
        assert_eq!(
            called.load(Ordering::Relaxed),
            expected,
            "{:?}",
            world.calls.borrow()
        );
        assert!(!world.calls.borrow().iter().any(|name| name == "send"));
    }
}
