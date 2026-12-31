//! The backend must check a handed-over record just as late as a core record.
mod r6_world;
use car_machine::json::Value;
use car_policy::plug::{Answer, Edition, Guarded, Hook, Plug, View};
use r6_world::{NOW, World};
use std::sync::Arc;

struct Records;
impl Plug for Records {
    fn edition(&self) -> Edition {
        Edition::Advanced
    }
    fn records(&self, _: &dyn View) -> Hook<Vec<Value>> {
        let id = "b".repeat(64);
        Ok(Answer::Is(vec![Value::Object(car_engine::py::row(vec![
            ("thread_id", "0a1b2c3d-0001-7000-8000-000000000001".into()),
            ("record_id", id.as_str().into()),
            (
                "marker",
                car_machine::domain::ids::short_marker(&id).as_str().into(),
            ),
            ("state", "waiting".into()),
            ("words", "hello".into()),
            ("sent_at", Value::Null),
        ]))]))
    }
}

fn run(change: &'static str, looks: usize) -> Vec<String> {
    let world = World {
        channel: true,
        during_preflight: Some(change),
        ..World::default()
    };
    let mut engine = world.engine();
    engine.plug = Arc::new(Guarded::new(Box::new(Records)));
    for _ in 0..looks {
        engine.plug_records(NOW);
    }
    world.calls.borrow().clone()
}

#[test]
fn a_known_refusal_never_claims_or_logs_on_each_look() {
    let calls = run("old_cli", 2);
    assert!(calls.iter().any(|s| s == "loaded"), "{calls:?}");
    assert!(
        !calls
            .iter()
            .any(|s| s == "reserve_record" || s.starts_with("log.")),
        "{calls:?}"
    );
}

#[test]
fn a_changed_conversation_releases_before_the_process_starts() {
    for change in [
        "unchanged",
        "reprojected",
        "drained",
        "lag_after_queue",
        "queued",
        "latest",
        "app",
        "loaded",
        "error",
        "lock",
    ] {
        let calls = run(change, 1);
        let called = |name| calls.iter().any(|s| s == name);
        assert!(called("send"), "{change}: {calls:?}");
        assert_eq!(
            called("launch"),
            change == "unchanged",
            "{change}: {calls:?}"
        );
        assert_eq!(
            called("log.plug_record_released"),
            change != "unchanged",
            "{change}: {calls:?}"
        );
    }
}

#[test]
fn the_shared_channel_rechecks_after_opening_even_for_an_ordinary_claim() {
    use car_policy::plug::{Channel, Still};
    struct Forward;
    impl Plug for Forward {
        fn edition(&self) -> Edition {
            Edition::Advanced
        }
        fn sender(&self, _: &Value) -> Hook<Box<dyn Channel>> {
            Ok(Answer::Is(Box::new(Forward)))
        }
    }
    impl Channel for Forward {
        fn send(
            &self,
            _: &str,
            _: &car_machine::json::Str,
            _: Option<&str>,
            still: Still,
        ) -> Value {
            let result = if still() { "accepted" } else { "not_started" };
            Value::Object(car_engine::py::row(vec![("outcome", result.into())]))
        }
    }
    for (change, expected) in [("unchanged", 2), ("channel_queue", 1)] {
        let world = World {
            during_preflight: Some(change),
            ..World::default()
        };
        world.current.replace(Some(r6_world::record()));
        let mut engine = world.engine();
        engine.plug = Arc::new(Guarded::new(Box::new(Forward)));
        engine.tick().unwrap();
        let calls = world.calls.borrow();
        assert_eq!(
            calls.iter().any(|s| s == "log.continuation_submitted"),
            expected == 2
        );
        assert_eq!(
            calls.iter().filter(|s| *s == "submission_guard").count(),
            expected,
            "{change}: {calls:?}"
        );
    }
}
