//! Observe the real store boundary of an actual bridge request, including the columns returned.
use super::*;
use car_machine::json::{self, Options};
use car_store::records::Register;
use std::cell::{Cell, RefCell};

thread_local! {
    pub(super) static HEARTBEATS: Cell<usize> = const { Cell::new(0) };
    pub(super) static PROJECTIONS: RefCell<Vec<Vec<Vec<Str>>>> = const { RefCell::new(Vec::new()) };
}

fn queued(name: &str) -> crate::twin_common::Made {
    let made = crate::twin_common::made(name);
    let store = made.control.open_current().unwrap();
    let row = Map::from([
        (
            "thread_id".into(),
            Value::from("0a1b2c3d-0001-7000-8000-000000000001"),
        ),
        (
            "turn_id".into(),
            Value::from("0a1b2c3d-0002-7000-8000-000000000002"),
        ),
        ("completed_at".into(), Value::Float(110.0)),
        ("started_at".into(), Value::Float(105.0)),
        ("ordinal".into(), Value::from(2)),
        ("interruption_id".into(), Value::from("a".repeat(64))),
        ("reset_at".into(), Value::Float(150.0)),
        ("limit_type".into(), Value::from("codex.primary")),
        ("uncertain".into(), Value::Bool(false)),
        ("category".into(), Value::from("usage_limit")),
    ]);
    store.register(&row, 100.0, &Register::default()).unwrap();
    made
}

#[test]
fn one_bridge_status_reads_one_heartbeat_and_only_code_columns() {
    let made = queued("r7-projection");
    let mut output = Vec::new();
    let mut line = br#"{"id":1,"command":"status"}"#.as_slice();
    HEARTBEATS.set(0);
    PROJECTIONS.with_borrow_mut(Vec::clear);
    assert_eq!(
        crate::bridge::serve(&made.control, &mut line, &mut output),
        0
    );
    use car_surface::wire::{Envelope, Reply, StatusSnapshot};
    let envelope = Envelope::from_value(json::from_slice(&output).unwrap()).unwrap();
    let Reply::Ok(mut reply) = envelope.reply else {
        panic!("status refused")
    };
    let status = StatusSnapshot::read(reply.shift_remove("status").unwrap()).unwrap();
    assert_eq!(status.pending().typed(), Some(&1));
    assert_eq!(
        status.codes().unwrap().get("waiting_reset"),
        Some(&Value::from(1))
    );
    assert_eq!(HEARTBEATS.get(), 1);
    assert_eq!(
        PROJECTIONS.take(),
        vec![vec![vec![
            Str::from("state"),
            Str::from("last_error"),
            Str::from("queue_id")
        ]]]
    );
}

#[test]
fn the_same_look_supplies_both_readers_and_keeps_errors_local() {
    let made = queued("r7-look");
    let control = &made.control;
    let store = control.open_current().unwrap();
    let status = control.get_status().unwrap();
    let rows = control.list_pending(false, None).unwrap();
    assert_eq!(rows.len(), 1);
    HEARTBEATS.set(0);
    PROJECTIONS.with_borrow_mut(Vec::clear);
    let mut look = control.look(&store).unwrap();
    let bytes = |v: &Value| json::to_string(v, &Options::wire()).unwrap();
    assert_eq!(
        bytes(&control.get_status_with(&store, &look).unwrap()),
        bytes(&status)
    );
    assert_eq!(
        bytes(&Value::Array(
            control.pending_with(&store, &look, None).unwrap()
        )),
        bytes(&Value::Array(rows))
    );
    let failed = crate::Failure::Other("StoreError".to_owned());
    let tiers = std::mem::replace(&mut look.tiers, Err(failed.clone()));
    assert!(control.pending_with(&store, &look, None).is_err());
    assert_eq!(control.get_status_with(&store, &look).unwrap(), status);
    look.tiers = tiers;
    let states = std::mem::replace(&mut look.states, Err(failed.clone()));
    assert!(control.observe_with(&store, &look).is_err());
    assert!(control.pending_with(&store, &look, None).is_ok());
    look.states = states;
    look.heartbeat = Err(failed);
    assert!(control.observe_with(&store, &look).is_err());
    assert!(control.pending_with(&store, &look, None).is_ok());
    assert_eq!(HEARTBEATS.get(), 1);
    assert!(PROJECTIONS.take().is_empty());
}

#[test]
fn only_the_rendered_status_asks_the_edition_and_uses_its_newer_reading() {
    use car_policy::plug::{Answer, EXTRA, Guarded, Hook, Plug, Surface};
    use car_surface::wire::StatusSnapshot;
    use std::sync::{Arc, Mutex};

    struct Meter(Arc<Mutex<Vec<Value>>>);
    impl Plug for Meter {
        fn surface(&self, name: Surface, facts: &Value) -> Hook<Value> {
            if name != Surface::Status {
                return Ok(Answer::Defer);
            }
            self.0.lock().unwrap().push(facts.clone());
            let bucket = car_machine::domain::profiles::THIS
                .pools
                .first()
                .copied()
                .unwrap_or("codex");
            Ok(Answer::Is(json::from_str(&r#"{"meter":{"read_at":1700000000,"windows":[{"bucket":"codex","window_minutes":300,"used_percent":21}]}}"#.replace("codex", bucket)).unwrap()))
        }
    }
    let calls = Arc::new(Mutex::new(Vec::new()));
    let made = crate::twin_common::made_with(
        "r7-look-edition",
        Guarded::new(Box::new(Meter(calls.clone()))),
    );
    let control = &made.control;
    let store = control.open_current().unwrap();
    let look = control.look(&store).unwrap();
    let facts = control.observe_with(&store, &look).unwrap();
    assert!(calls.lock().unwrap().is_empty());
    let status = control.get_status_with(&store, &look).unwrap();
    assert_eq!(*calls.lock().unwrap(), [facts.to_value()]);
    let wire = StatusSnapshot::read(status.clone()).unwrap();
    assert_eq!(wire.as_map().keys().last().unwrap().as_str(), Some(EXTRA));
    assert_eq!(
        wire.watcher()
            .unwrap()
            .usage()
            .unwrap()
            .read_at()
            .to_value(),
        Value::from(1700000000)
    );
    assert_eq!(control.get_status().unwrap(), status);
    assert_eq!(calls.lock().unwrap().len(), 2);
}
