//! One real loop, with the icon's waits answered in advance and a scripted engine.
//! Each case has its own process environment, registry, installation and Codex home.
use std::cell::RefCell;
pub(super) mod isolated;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};

use car_machine::json::{Map, Value};
use car_policy::plug::{Answer, Guarded, Hook, Plug, Surface};
use car_policy::settings::managed::Managed;
use car_store::session::Store;
use car_watcher::app::{App, EngineMaker};
use car_watcher::fail::{Fault, Res};
use car_watcher::watchloop::{self, Loop, TickEngine};

struct Questions(Arc<Mutex<Vec<Surface>>>);
impl Plug for Questions {
    fn surface(&self, name: Surface, _: &Value) -> Hook<Value> {
        self.0.lock().unwrap().push(name);
        Ok(Answer::Defer)
    }
}

struct Make {
    prepare: fn(&Store),
    build: Option<&'static str>,
    tick: Option<&'static str>,
    store: Rc<RefCell<Weak<Store>>>,
}

impl EngineMaker for Make {
    fn engine(
        &mut self,
        store: &Rc<Store>,
        _: &Map,
        _: &Managed,
        _: Arc<Guarded>,
    ) -> Res<Box<dyn TickEngine>> {
        (self.prepare)(store);
        *self.store.borrow_mut() = Rc::downgrade(store);
        if let Some(word) = self.build {
            return Err(Fault::named(word, "detail"));
        }
        Ok(Box::new(Engine {
            store: store.clone(),
            failure: self.tick,
            policy: None,
        }))
    }
}

pub(super) struct Engine {
    pub(super) store: Rc<Store>,
    pub(super) policy: Option<Rc<RefCell<Vec<Value>>>>,
    pub(super) failure: Option<&'static str>,
}
impl Drop for Engine {
    fn drop(&mut self) {
        // When this engine lets go, only the loop's reference may remain for try_unwrap.
        assert_eq!(Rc::strong_count(&self.store), 2);
    }
}
impl car_watcher::waking::Sleeper for Engine {
    fn after_sleep(&mut self, _: f64, _: f64, _: f64) -> Res<()> {
        Ok(())
    }
}
impl car_watcher::afterwork::Activity for Engine {
    fn activity(&mut self, _: &[String]) -> Res<Value> {
        Ok(Value::Null)
    }
    fn follow_option(&self) -> Option<Value> {
        None
    }
}
impl TickEngine for Engine {
    fn tick(&mut self) -> Res<()> {
        if let Some(policy) = &self.policy {
            policy.borrow_mut().push("tick".into());
        }
        match self.failure {
            Some(word) => Err(Fault::named(word, "detail")),
            None => Ok(()),
        }
    }
    fn watch_needed(&mut self) -> Res<bool> {
        Ok(false)
    }
    fn watch(&mut self) -> Res<()> {
        Ok(())
    }
    fn last_usage(&mut self) -> Res<Option<(Value, Value)>> {
        Ok(None)
    }
    fn detection_failed(&self) -> Option<bool> {
        Some(false)
    }
    fn handed_waits(&self) -> Map {
        Map::new()
    }
    fn apply_policy(&mut self, values: &Value, _: &Managed) {
        if let Some(policy) = &self.policy {
            let Value::Object(map) = values else {
                panic!("settings")
            };
            policy
                .borrow_mut()
                .push(map.get("quiet_hours_start").cloned().unwrap_or(Value::Null));
        }
    }
    fn set_retiring(&mut self, _: bool) {}
    fn latest_failures(&mut self, _: f64) -> Res<Vec<Value>> {
        Ok(Vec::new())
    }
}

pub fn check(
    test: &str,
    build: Option<&'static str>,
    tick: Option<&'static str>,
    verify: impl FnOnce(i32, &str, &[Surface]),
) {
    check_with(test, build, tick, |_| {}, |_| {}, verify)
}

pub fn check_with(
    test: &str,
    build: Option<&'static str>,
    tick: Option<&'static str>,
    before: fn(&mut App),
    prepare: fn(&Store),
    verify: impl FnOnce(i32, &str, &[Surface]),
) {
    let store = Rc::new(RefCell::new(Weak::new()));
    let Some(mut start) = isolated::start(
        test,
        Box::new(Make {
            prepare,
            build,
            tick,
            store: store.clone(),
        }),
    ) else {
        return;
    };
    let calls = Arc::new(Mutex::new(Vec::new()));
    start.plug = Arc::new(Guarded::new(Box::new(Questions(calls.clone()))));
    let events = start.events.clone();
    let mut app = App::new(start);
    before(&mut app);
    let mut state = Loop::new();
    let code = watchloop::run(&mut app, &mut state, false, None);
    let log = std::fs::read_to_string(&app.paths.log_file).unwrap();
    assert!(log.contains("watcher stopped"), "{log}");
    assert_eq!(store.borrow().strong_count(), 0);
    if code == 0 {
        let mut snapshots = 0;
        let mut unavailable = 0;
        while let Some(Value::Object(event)) = &events.next(std::time::Duration::ZERO) {
            if event.get("kind") == Some(&Value::from("snapshot")) {
                if event.get("snapshot")
                    == Some(&Value::Object(Map::from([(
                        "unavailable".into(),
                        true.into(),
                    )])))
                {
                    unavailable += 1;
                    let Some(Value::Object(popup)) = event.get("popup") else {
                        panic!("missing read failure")
                    };
                    assert_eq!(popup.get("read"), Some(&true.into()));
                    assert_eq!(popup.get("menus"), Some(&Value::Array(Vec::new())));
                } else {
                    snapshots += 1;
                }
            }
        }
        // Exactly one ordinary snapshot or an explicit failure, never a stale display.
        assert_eq!(snapshots + unavailable, 1, "{log}");
        assert_eq!(
            snapshots,
            usize::from(calls.lock().unwrap().contains(&Surface::Tray)),
            "{log}"
        );
        // Even a failure before engine construction reaches the heartbeat on a non-exiting tick.
        // Inspect the heartbeat directly, even when the deliberately odd settings prohibit reopening.
        let path = app
            .paths
            .path(car_config::Which::StateDir)
            .join("state.sqlite");
        let db = car_store::session::connect(&path).unwrap();
        let ok: bool = db
            .query_row(
                "SELECT last_tick_ok FROM watcher_status WHERE singleton=1",
                [],
                |row| row.get(0),
            )
            .expect("one heartbeat");
        assert_eq!(
            ok,
            build.is_none() && tick.is_none() && !log.contains("tick failed ("),
            "{log}"
        );
    }
    verify(code, &log, &calls.lock().unwrap());
}
