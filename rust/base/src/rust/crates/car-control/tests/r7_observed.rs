//! Exercise the producer and the window's reader together.
mod twin_common;

use car_machine::json::{Options, Value, to_string};
use car_surface::wire::StatusSnapshot;

#[test]
fn observed_facts_reach_the_window_in_wire_order() {
    let made = twin_common::made("r7-observed");
    let facts = made.control.observe().unwrap();
    let original = facts.to_value();
    let wire = StatusSnapshot::read(original.clone()).unwrap();
    assert_eq!(wire.enabled().typed(), Some(&facts.enabled));
    assert_eq!(wire.observe_only().typed(), Some(&facts.observe_only));
    assert_eq!(wire.watcher_running().typed(), Some(&facts.watcher.running));
    assert_eq!(wire.pending().typed(), Some(&facts.pending));
    assert_eq!(wire.settings(), Some(&facts.settings));
    assert_eq!(wire.managed(), facts.managed.as_ref());
    assert_eq!(wire.power_action(), facts.power_action.as_ref());
    let watcher = wire.watcher().unwrap();
    assert_eq!(watcher.running().typed(), Some(&facts.watcher.running));
    assert_eq!(watcher.ticking().typed(), Some(&facts.watcher.ticking));
    assert_eq!(watcher.pid().to_value(), facts.watcher.pid.to_value());
    let bytes = |value: &Value| to_string(value, &Options::wire()).unwrap();
    assert_eq!(bytes(&wire.into_value()), bytes(&original));
    assert_eq!(bytes(&made.control.get_status().unwrap()), bytes(&original));
    let Value::Object(map) = &original else {
        panic!()
    };
    let mut expected = vec![
        "version",
        "edition",
        "enabled",
        "observe_only",
        "watcher_running",
        "watcher",
        "upgrade_pending",
        "startup_enabled",
        "pending",
        "states",
        "codes",
        "failure_unseen",
        "unconfirmed_unseen",
        "settings",
    ];
    if !car_config::names::lacks("homes") {
        expected.push("codex_homes");
    }
    assert_eq!(
        map.keys().map(|k| k.as_str().unwrap()).collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn an_odd_heartbeat_is_copied_verbatim() {
    let made = twin_common::made("r7-heartbeat");
    let mut facts = made.control.observe().unwrap();
    facts.watcher.pid = car_machine::lax::Lax::decode(Value::from("odd"));
    let wire = StatusSnapshot::read(facts.to_value()).unwrap();
    assert_eq!(wire.watcher().unwrap().pid().to_value(), Value::from("odd"));
}
