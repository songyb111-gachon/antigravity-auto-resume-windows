//! Script the replacement after the second admission check, with the conversation unchanged.
#[path = "../r6_world/mod.rs"]
mod r6_world;

use car_engine::{Backend, LaunchGuard, py::row, seam::UsageImage};
use car_machine::{
    json::{Str, Value},
    pyval::Py,
};
use car_policy::plug::{Answer, Edition, Guarded, Hook, Plug, View};
use r6_world::{NOW, World};
use std::{cell::Cell, rc::Rc, sync::Arc};

struct Records;
impl Plug for Records {
    fn edition(&self) -> Edition {
        Edition::Advanced
    }
    fn records(&self, _: &dyn View) -> Hook<Vec<Value>> {
        let id = "b".repeat(64);
        Ok(Answer::Is(vec![Value::Object(row(vec![
            ("thread_id", "0a1b2c3d-0001-7000-8000-000000000001".into()),
            ("record_id", id.as_str().into()),
            (
                "marker",
                car_machine::domain::ids::short_marker(&id).as_str().into(),
            ),
            ("purpose", "message".into()),
            ("ordinal", Value::Null),
            ("state", "waiting".into()),
            ("words", "hello".into()),
            ("sent_at", Value::Null),
        ]))]))
    }
}

#[derive(Default, Clone)]
struct Transport {
    replace: &'static str,
    changed: Rc<Cell<bool>>,
    reads: Rc<Cell<usize>>,
    starts: Rc<Cell<usize>>,
    age: Rc<Cell<u32>>,
}

impl Backend for Transport {
    fn app_identity(&self) -> Py<Value> {
        Ok("fixture-app".into())
    }
    fn loaded(&self, _: &str, _: &Value) -> Py<Value> {
        Ok("loaded".into())
    }
    fn usage_image(&self) -> Option<UsageImage> {
        Some(UsageImage::File((
            "fixture.exe".into(),
            7,
            self.changed.get().into(),
        )))
    }
    fn usage(&self) -> Py<Value> {
        self.reads.set(self.reads.get() + 1);
        if self.reads.get() > 1 {
            match self.replace {
                "refused" => return Ok(Value::Object(row(vec![("available", false.into())]))),
                "unreadable" => return Err("AdapterError"),
                _ => {}
            }
        }
        Ok(Value::Object(row(vec![(
            "available",
            Value::Bool(!self.changed.get()),
        )])))
    }
    fn send(&self, _: &str, _: &Str, guard: &dyn LaunchGuard) -> Py<Value> {
        let refused = || {
            Value::Object(row(vec![
                ("outcome", "not_started".into()),
                ("error_code", "queue_consent_refused".into()),
            ]))
        };
        if matches!(self.replace, "refused" | "unreadable") {
            self.age.set(16);
        }
        self.changed.set(self.replace == "preflight");
        if !guard.prepared() {
            return Ok(refused());
        }
        self.changed
            .set(self.replace == "guard" || self.changed.get());
        guard.enter(&mut |allowed| {
            if !allowed {
                return refused();
            }
            self.starts.set(self.starts.get() + 1);
            Value::Object(row(vec![("outcome", "accepted".into())]))
        })
    }
    fn delete_queue(&self, _: &str, _: &str) -> Py<Value> {
        unreachable!()
    }
}

fn run(replace: &'static str) {
    let world = World {
        channel: true,
        ..World::default()
    };
    let mut engine = world.engine();
    let transport = Transport {
        replace,
        ..Default::default()
    };
    engine.backend = Box::new(transport.clone());
    engine.plug = Arc::new(Guarded::new(Box::new(Records)));
    engine.plug_records(NOW);
    assert!(world.calls.borrow().iter().any(|c| c == "reserve_record"));
    assert_eq!(transport.reads.get(), 1);
    assert_eq!(transport.starts.get(), usize::from(replace.is_empty()));
    assert_eq!(
        world.calls.borrow().iter().any(|c| c == "record_guard"),
        replace != "preflight"
    );
    if !replace.is_empty() {
        assert!(
            world
                .calls
                .borrow()
                .iter()
                .any(|c| c == "log.plug_record_released")
        );
        engine.plug_records(NOW + 1.);
        assert_eq!(transport.reads.get(), 2);
        assert_eq!(transport.starts.get(), 0);
        assert_eq!(
            world
                .calls
                .borrow()
                .iter()
                .filter(|c| *c == "reserve_record")
                .count(),
            1
        );
    }
}
#[test]
fn unchanged_image_starts_once() {
    run("");
}
#[test]
fn changed_during_preflight() {
    run("preflight");
}
#[test]
fn changed_after_preparation() {
    run("guard");
}

#[test]
fn final_usage_refusal_ends_the_older_approval_for_the_next_conversation() {
    for replace in ["refused", "unreadable", "ordinary"] {
        let world = World {
            channel: true,
            during_preflight: Some("refund"),
            ..World::default()
        };
        world.current.replace(Some(r6_world::record()));
        let transport = Transport {
            replace,
            ..Default::default()
        };
        let mut engine = world.engine();
        let age = transport.age.clone();
        engine.clock = Box::new(move || NOW + f64::from(age.get()));
        engine.backend = Box::new(transport.clone());
        engine.plug = Arc::new(Guarded::new(Box::new(Records)));
        engine.tick().unwrap();
        let calls = world.calls.borrow();
        assert!(calls.iter().any(|c| c == "reserve_ledgered"), "{calls:?}");
        if replace == "ordinary" {
            assert_eq!(transport.reads.get(), 1);
            assert_eq!(transport.starts.get(), 2, "{calls:?}");
        } else {
            assert!(calls.iter().any(|c| c == "release_claim"), "{calls:?}");
            assert_eq!(transport.starts.get(), 0, "{replace} {calls:?}");
            assert!(transport.reads.get() >= 2);
        }
    }
}
