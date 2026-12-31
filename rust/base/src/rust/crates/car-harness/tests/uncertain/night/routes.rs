use super::*;
use car_policy::plug::{Alternative, Answer, Hook, Plug, Route, Unloaded};
use std::sync::atomic::AtomicU64;

#[test]
fn an_unwritten_session_binding_refunds_the_reservation() {
    struct Session(world::Sim);
    impl Plug for Session {
        fn unloaded(&self, _: &Value) -> Hook<Unloaded> {
            Ok(Answer::Is(Unloaded::Queued(Alternative::ToSession)))
        }
    }
    impl Backend for Session {
        fn app_identity(&self) -> Py<Value> {
            self.0.app_identity()
        }
        fn loaded(&self, _: &str, _: &Value) -> Py<Value> {
            Ok("elsewhere".into())
        }
        fn usage(&self) -> Py<Value> {
            self.0.usage()
        }
        fn session_holder(&self) -> Value {
            Value::Array(vec![42.into(), 11.into(), "1.0.0".into()])
        }
        fn send(&self, t: &str, p: &Str, g: &dyn LaunchGuard) -> Py<Value> {
            self.0.send(t, p, g)
        }
        fn delete_queue(&self, t: &str, q: &str) -> Py<Value> {
            self.0.delete_queue(t, q)
        }
    }
    let mut w = scratch("session-binding");
    w.engine.plug = Arc::new(Guarded::new(Box::new(Session(w.sim.clone()))));
    w.engine.backend = Box::new(Session(w.sim.clone()));
    let (_, id) = due(&mut w, world::QUEUED);
    let db = Connection::open(&w.store.path).unwrap();
    db.execute_batch(
        "CREATE TRIGGER refuse BEFORE UPDATE OF gate_eval ON interruptions
        WHEN NEW.gate_eval LIKE '%session_owner%' BEGIN SELECT RAISE(ABORT,'busy'); END",
    )
    .unwrap();
    w.tick(130.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    let row = w.store.get(&id).unwrap().unwrap();
    assert_eq!(row["attempt_count"], 0.into());
    assert_eq!(row["last_claim_at"], Value::Null);
    db.execute_batch("DROP TRIGGER refuse").unwrap();
    w.tick(130.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}

struct Opening(bool, Arc<AtomicU64>, world::Clock);
impl Plug for Opening {
    fn unloaded(&self, _: &Value) -> Hook<Unloaded> {
        Ok(Answer::Is(if self.0 {
            Unloaded::Queued(Alternative::QueueForOpen)
        } else {
            Unloaded::Route(Box::new(Opening(false, self.1.clone(), self.2.clone())))
        }))
    }
}
impl Route for Opening {
    fn resume(
        &self,
        _: &str,
        still: Option<&dyn Fn() -> bool>,
        _: Option<&Str>,
        _: Option<&str>,
    ) -> Value {
        self.2.turn(31.);
        let ok = still.unwrap()();
        if ok {
            self.1.fetch_add(1, Ordering::SeqCst);
        }
        Value::Object(Map::from([(
            "outcome".into(),
            if ok { "unknown" } else { "not_started" }.into(),
        )]))
    }
}
#[test]
fn usage_is_dated_when_the_read_finishes() {
    let mut w = scratch("usage-finished");
    w.engine.backend = Box::new(Slow(w.sim.clone(), w.clock.clone()));
    w.engine.clear_usage_cache();
    w.engine.usage().unwrap();
    assert_eq!(w.engine.usage_cached().unwrap().0, w.clock.now());
}

fn slow_open(queued: bool) {
    let calls = Arc::new(AtomicU64::new(0));
    let mut w = World::new(&format!("slow-route-{queued}"), &|_, _, clock| {
        Arc::new(Guarded::new(Box::new(Opening(
            queued,
            calls.clone(),
            clock,
        ))))
    });
    let (thread, id) = due(&mut w, world::QUEUED);
    w.sim.unloaded.lock().unwrap().insert(thread);
    w.engine.backend = Box::new(Slow(w.sim.clone(), w.clock.clone()));
    let clock = w.clock.clone();
    w.engine.presend_problem_replaced = Some(Box::new(move |_, _| {
        clock.turn(31.);
        Ok(None)
    }));
    w.tick(130.);
    assert_eq!(
        calls.load(Ordering::SeqCst) + w.sim.sends.load(Ordering::SeqCst),
        1,
        "{:?}",
        w.store.get(&id).unwrap().unwrap()["state"]
    );
}

#[test]
fn queue_for_open_refreshes_after_a_slow_last_look() {
    slow_open(true)
}
#[test]
fn a_route_refreshes_both_before_and_after_opening() {
    slow_open(false)
}
