//! The scalar defaults have no read-ahead and preserve each caller's class.
mod r6_world;
use car_engine::caught::Caught;
use car_engine::py::s;
use car_engine::{Source, Store};
use car_machine::json::Value;
use r6_world::{NOW, World};

#[test]
fn one_call_per_item_including_duplicates_and_empty_ids() {
    let world = World::default();
    let source: Caught<dyn Source> = Caught(Box::new(world.clone()));
    for reader in [&world as &dyn Source, &source] {
        let ids = ["b", "", "a", "b"].map(String::from);
        let mut readings = reader.projections(&ids);
        assert!(world.calls.borrow().is_empty());
        for (index, id) in ids.iter().enumerate() {
            assert_eq!(s(&readings.next().unwrap().unwrap(), "id"), *id);
            assert_eq!(*world.calls.borrow(), vec!["projection"; index + 1]);
        }
        assert!(readings.next().is_none());
        assert_eq!(world.calls.take(), ["projection"; 4]);
    }
}

#[test]
fn consent_is_not_speculatively_read_and_requests_come_from_the_map() {
    let world = World::default();
    let store: Caught<dyn Store> = Caught(Box::new(world.clone()));
    for reader in [&world as &dyn Store, &store] {
        assert!(reader.record_facts("id", "thread").is_none());
        assert!(world.calls.borrow().is_empty());
        for (key, expected) in [("other", Value::Float(NOW)), ("absent", Value::Null)] {
            assert_eq!(reader.usage_check_asked(key, NOW), Ok(expected));
            assert_eq!(world.calls.take(), ["usage_checks_asked"]);
        }
        let session = reader.session().unwrap();
        assert!(session.enabled);
        assert!(!session.observe_only);
        assert_eq!(session.armed_at, Value::Float(NOW - 60.0));
        assert_eq!(session.poll_seconds, Value::Null);
        assert_eq!(world.calls.take(), ["settings"]);
    }
}

#[test]
fn session_keeps_non_boolean_truthiness_and_setting_errors() {
    let mut world = World {
        odd_settings: true,
        ..World::default()
    };
    let session = world.session().unwrap();
    assert!(!session.enabled);
    assert!(session.observe_only);
    assert_eq!(session.armed_at, Value::Null);
    assert_eq!(session.poll_seconds, Value::from("odd"));
    world.settings_error = true;
    let caught: Caught<dyn Store> = Caught(Box::new(world));
    assert!(matches!(caught.session(), Err("StoreError")));
}
