//! One scripted tick through the actual watcher transport, then the marker in history.
//! Only the free usage answer is scripted on the transport. The CLI is this test's copy.
use super::{THREAD, desktop::*, r6_world::*};
use car_codex::transport::Backend as Codex;
use car_engine::{Backend, LaunchGuard, caught::Caught, py};
use car_machine::{
    json::{Str, Value},
    pyval::Py,
};
use car_watcher::join::codex::Transport;
use std::{cell::RefCell, fs, path::PathBuf, rc::Rc, sync::Arc};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Count {
    real: Arc<Transport>,
    system: Arc<Stand>,
    trace: Rc<RefCell<Vec<String>>>,
    db: Vec<String>,
    lock: String,
    switch: Option<&'static str>,
}

impl Count {
    fn move_writer(&self, at: &str) {
        if self.switch == Some(at) {
            self.system.set_lock(&self.lock, vec![(31, 150)]);
        }
    }

    fn note(&self, seam: &str) {
        let mut log = self.system.resource_log.lock().unwrap();
        let mut trace = self.trace.borrow_mut();
        for paths in log.as_mut().unwrap().drain(..) {
            assert!(trace.len() < 64);
            let kind = if paths == self.db {
                "D"
            } else {
                assert_eq!(paths, [self.lock.as_str()]);
                "L"
            };
            trace.push(format!("{seam}.{kind}"));
        }
    }
}

impl Backend for Count {
    fn app_identity(&self) -> Py<Value> {
        let app = self.real.app_identity();
        self.note("identity");
        app
    }
    fn app_for_thread(&self, id: &str) -> Py<Value> {
        // Preparation happens inside send, before it calls back into the guard.
        self.note("send");
        let app = self.real.app_for_thread(id);
        self.note("guard");
        app
    }
    fn app_with_writer(&self, id: &str) -> Py<(Value, bool)> {
        let answer = self.real.app_with_writer(id);
        self.note("app");
        answer
    }
    fn loaded(&self, id: &str, app: &Value) -> Py<Value> {
        let state = self.real.loaded(id, app);
        self.note("loaded");
        state
    }
    fn app_look(&self) -> Value {
        self.real.app_look()
    }
    fn app_unmatched_reason(&self) -> Value {
        self.real.app_unmatched_reason()
    }
    fn usage(&self) -> Py<Value> {
        self.move_writer("usage");
        World::default().usage()
    }
    fn send(&self, id: &str, prompt: &Str, guard: &dyn LaunchGuard) -> Py<Value> {
        self.move_writer("preparation");
        let answer = self.real.send(id, prompt, guard);
        self.note("send");
        answer
    }
    fn delete_queue(&self, _: &str, _: &str) -> Py<Value> {
        panic!("unexpected withdrawal")
    }
}

pub fn check() {
    let primary = Scratch(home());
    let second = Scratch(home());
    let image = primary.0.join("codex.exe");
    fs::copy(std::env::current_exe().unwrap(), &image).unwrap();
    let exe = image.to_str().unwrap();
    for (day, expected, queries) in [
        ("idle", "waiting_retry", ""),
        ("closed", "waiting_for_app", ""),
        ("two_roots_no_folder", "waiting_for_app", ""),
        ("opening", "waiting_for_app", "app.L"),
        (
            "nowhere",
            "waiting_for_loaded_thread",
            "app.D loaded.L loaded.D",
        ),
        (
            "usage",
            "waiting_for_loaded_thread",
            "app.D app.L app.L app.D app.L app.D",
        ),
        (
            "preparation",
            "submitting",
            "app.D app.L app.L app.D app.L app.L guard.D guard.L guard.D",
        ),
        (
            "ordinary",
            "queued",
            "app.D loaded.L loaded.L app.D loaded.L loaded.L guard.D loaded.L loaded.L",
        ),
        (
            "second",
            "queued",
            "app.D app.L app.L app.D app.L app.L guard.D guard.L guard.L loaded.L loaded.L",
        ),
    ] {
        let other = matches!(day, "second" | "usage" | "preparation");
        let root = if other { &second.0 } else { &primary.0 };
        if !matches!(day, "idle" | "closed" | "two_roots_no_folder") {
            fs::create_dir_all(root.join("thread-writer-locks")).unwrap();
        }
        let lock = root
            .join("thread-writer-locks")
            .join(format!("{THREAD}.lock"));
        let lock = lock.to_str().unwrap();
        let mut rows = vec![
            row(10, 1, &main_path("26.1218.6710.0"), 100, true),
            row(20, 10, exe, 110, false),
        ];
        if day == "closed" {
            rows.clear();
        } else if day == "opening" {
            rows.pop();
        } else if day == "two_roots_no_folder" {
            rows.push(row(30, 1, &main_path("26.1229.0.0"), 140, true));
        } else if other {
            rows.push(row(31, 1, exe, 150, false));
        }
        let mut system = Stand::new(rows, if other { &[] } else { &[20] });
        system.signed_engines.push(exe.into());
        if expected == "queued" || other {
            fs::write(lock, []).unwrap();
            system.set_lock(lock, vec![(20, 110)]);
        }
        system.resource_log = std::sync::Mutex::new(Some(Vec::new()));
        let system = Arc::new(system);
        let trace = Rc::new(RefCell::new(Vec::new()));
        let world = World::default();
        let mut due = for_thread(THREAD.into());
        if day == "idle" {
            due.insert("next_retry_at".into(), Value::Float(NOW + 60.));
        }
        world.current.replace(Some(due));
        let mut engine = world.engine();
        let counted = Count {
            real: Arc::new(Transport::new(Codex::new(
                system.clone(),
                root.to_str().unwrap(),
                exe,
                other,
                "1",
            ))),
            system: system.clone(),
            trace: trace.clone(),
            db: ["queue_1.sqlite", "state_5.sqlite"]
                .map(|name| root.join(name).to_str().unwrap().to_owned())
                .to_vec(),
            lock: lock.into(),
            switch: other.then_some(day),
        };
        engine.backend = Box::new(Caught::<dyn Backend>(Box::new(counted)));
        let state = || py::s(world.current.borrow().as_ref().unwrap(), "state");
        engine.tick().unwrap();
        assert_eq!(
            state(),
            expected,
            "{day} {:?} {:?}",
            world.current,
            world.calls
        );
        let starts = root.join("starts.txt");
        if expected == "queued" {
            world.receipt.replace(Some(py::row(vec![
                ("ordinal", 1.into()),
                ("turn_id", "delivered".into()),
                ("starts_turn", true.into()),
                ("status", "inProgress".into()),
            ])));
            engine.watch().unwrap();
            assert_eq!(state(), "turn_started");
            assert_eq!(
                fs::read_to_string(starts)
                    .unwrap()
                    .lines()
                    .collect::<Vec<_>>(),
                [THREAD]
            );
        } else {
            assert!(!starts.exists());
            if day == "preparation" {
                // The scripted store records release_claim but does not apply the refund.
                assert!(
                    world
                        .calls
                        .borrow()
                        .iter()
                        .any(|call| call == "release_claim")
                );
            }
            if matches!(
                day,
                "closed" | "two_roots_no_folder" | "opening" | "nowhere"
            ) {
                let reason = match day {
                    "closed" => "desktop_app_unavailable",
                    "nowhere" => "notLoaded",
                    _ => "app_server_unmatched",
                };
                {
                    let current = world.current.borrow();
                    let row = current.as_ref().unwrap();
                    assert_eq!(py::s(row, "last_error"), reason);
                    assert_eq!(row["next_retry_at"], Value::Float(NOW + 60.));
                }
                engine.clock = Box::new(|| NOW + 30.);
                engine.tick().unwrap();
                assert_eq!(state(), expected);
            }
        }
        assert!(
            system
                .resource_log
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .is_empty()
        );
        assert_eq!(trace.borrow().join(" "), queries, "{day}");
    }
}
