//! A real watcher transport and one engine tick keep their cached evidence through a change.
use super::{THREAD, desktop::*, r6_world::*};
use car_codex::transport::Backend as Codex;
use car_engine::{Backend, LaunchGuard, caught::Caught, py};
use car_machine::{
    json::{Str, Value},
    pyval::Py,
};
use car_watcher::join::codex::Transport;
use std::{
    cell::RefCell,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, atomic::Ordering::Relaxed},
};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

struct Transition {
    transport: Arc<Transport>,
    system: Arc<Stand>,
    world: World,
    change: RefCell<Option<&'static str>>,
    observed: Rc<RefCell<Vec<(String, Value)>>>,
    exe: PathBuf,
    lock: String,
    other: PathBuf,
}

impl Backend for Transition {
    fn app_identity(&self) -> Py<Value> {
        self.transport.app_identity()
    }
    fn app_for_thread(&self, id: &str) -> Py<Value> {
        let answer = self.transport.app_for_thread(id)?;
        self.observed
            .borrow_mut()
            .push(("app".into(), answer.clone()));
        Ok(answer)
    }
    fn loaded(&self, id: &str, app: &Value) -> Py<Value> {
        let answer = self.transport.loaded(id, app)?;
        self.observed
            .borrow_mut()
            .push(("loaded".into(), answer.clone()));
        Ok(answer)
    }
    fn app_look(&self) -> Value {
        self.transport.app_look()
    }
    fn app_unmatched_reason(&self) -> Value {
        self.transport.app_unmatched_reason()
    }
    fn usage(&self) -> Py<Value> {
        self.world.usage()
    }
    fn delete_queue(&self, _: &str, _: &str) -> Py<Value> {
        panic!("unexpected withdrawal")
    }
    fn send(&self, id: &str, prompt: &Str, guard: &dyn LaunchGuard) -> Py<Value> {
        let change = self.change.take();
        if change == Some("replace") {
            fs::rename(&self.exe, self.exe.with_extension("old")).unwrap();
            fs::write(&self.exe, b"replacement that cannot answer probes").unwrap();
        }
        let answer = self.transport.send(
            id,
            prompt,
            &BeforeLaunch {
                transition: self,
                change,
                guard,
            },
        )?;
        if change == Some("replace") {
            let checks = self.transport.0.lock().unwrap().last_checks().unwrap();
            self.observed
                .borrow_mut()
                .push(("version_runs".into(), checks["version_runs"].clone()));
        }
        self.observed
            .borrow_mut()
            .push(("send".into(), answer.clone()));
        Ok(answer)
    }
}

struct BeforeLaunch<'a> {
    transition: &'a Transition,
    change: Option<&'static str>,
    guard: &'a dyn LaunchGuard,
}

impl LaunchGuard for BeforeLaunch<'_> {
    fn prepared(&self) -> bool {
        let world = self.transition;
        let mut rows = world.system.rows.clone();
        match self.change {
            Some("detach") => world.system.disconnected.store(true, Relaxed),
            Some("restart") => {
                rows[0] = row(11, 1, &main_path("26.1218.6710.0"), 140, true);
                *world.system.live_rows.lock().unwrap() = Some(rows);
            }
            Some("second-main") => {
                rows.push(row(30, 1, &main_path("26.1229.0.0"), 140, true));
                *world.system.live_rows.lock().unwrap() = Some(rows);
            }
            Some("other-home") => {
                rows.push(row(31, 1, world.other.to_str().unwrap(), 150, false));
                *world.system.live_rows.lock().unwrap() = Some(rows);
                world.system.set_lock(&world.lock, vec![(31, 150)]);
            }
            Some("replace") | None => {}
            Some(case) => panic!("{case}"),
        }
        self.guard.prepared()
    }

    fn enter(&self, body: &mut dyn FnMut(bool) -> Value) -> Py<Value> {
        self.guard.enter(body)
    }
}

fn check_one(case: &'static str) {
    let first = Scratch(home());
    let other = Scratch(home());
    let root = &first.0;
    let exe = root.join("codex.exe");
    let outside_exe = other
        .0
        .join(r"packages\app-server-daemon\releases\1\bin\codex.exe");
    fs::create_dir_all(outside_exe.parent().unwrap()).unwrap();
    fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    fs::copy(&exe, &outside_exe).unwrap();
    let outside = matches!(case, "detach" | "restart" | "second-main");
    let image = exe.to_str().unwrap();
    let lock = root
        .join("thread-writer-locks")
        .join(format!("{THREAD}.lock"));
    fs::create_dir(lock.parent().unwrap()).unwrap();
    fs::write(&lock, []).unwrap();
    let lock = lock.to_str().unwrap();
    let mut stand = Stand::new(
        vec![
            row(10, 1, &main_path("26.1218.6710.0"), 100, true),
            row(20, if outside { 1 } else { 10 }, image, 110, false),
        ],
        &[20],
    );
    stand.signed_engines = vec![image.into(), outside_exe.to_str().unwrap().into()];
    if outside {
        stand.client_listener = Some((10, 20));
    }
    stand.set_lock(lock, vec![(20, 110)]);
    *stand.resource_log.lock().unwrap() = Some(Vec::new());
    let system = Arc::new(stand);
    let transport = Arc::new(Transport::new(Codex::new(
        system.clone(),
        root.to_str().unwrap(),
        image,
        true,
        "1",
    )));
    let world = World::default();
    let observed = Rc::new(RefCell::new(Vec::new()));
    let mut engine = world.engine();
    engine.backend = Box::new(Caught::<dyn Backend>(Box::new(Transition {
        transport,
        system: system.clone(),
        world: world.clone(),
        change: RefCell::new((case != "ordinary").then_some(case)),
        observed: observed.clone(),
        exe: exe.clone(),
        lock: lock.into(),
        other: outside_exe,
    })));
    world.current.replace(Some(for_thread(THREAD.into())));
    engine.tick().unwrap();
    let state = || py::s(world.current.borrow().as_ref().unwrap(), "state");
    let calls = observed.borrow();
    let first_app = calls.iter().find(|(name, _)| name == "app").unwrap();
    assert_ne!(first_app.1, Value::Null, "{case}: {calls:?}");
    assert!(
        calls
            .iter()
            .any(|(name, answer)| name == "loaded" && answer == &"loaded".into()),
        "{case}: {calls:?}"
    );
    let starts = root.join("starts.txt");
    let db = ["queue_1.sqlite", "state_5.sqlite"]
        .map(|name| root.join(name).to_str().unwrap().to_owned());
    let questions = || {
        std::mem::take(system.resource_log.lock().unwrap().as_mut().unwrap())
            .into_iter()
            .map(|paths| {
                if paths == db {
                    'D'
                } else {
                    assert_eq!(paths, [lock], "{case}");
                    'L'
                }
            })
            .collect::<String>()
    };
    let queried = questions();
    let asks = system.inventories.load(Relaxed);
    let expected = match case {
        "ordinary" => "DLLDLLDLL",
        "replace" => "DLLDLL",
        "other-home" => "DLLDLLDLD",
        _ => "LLLLLLLLL",
    };
    assert_eq!(
        queried, expected,
        "{case}: D=home databases, L=exact conversation lock; {calls:?}"
    );
    assert_eq!(asks, if case == "replace" { 1 } else { 3 }, "{case}");
    eprintln!("{case}: {asks} inventories, {queried}, state={}", state());
    if case == "ordinary" {
        assert_eq!(state(), "queued");
        assert_eq!(
            fs::read_to_string(starts)
                .unwrap()
                .lines()
                .collect::<Vec<_>>(),
            [THREAD]
        );
    } else {
        assert!(!starts.exists(), "{case}: {calls:?}");
        assert!(
            world
                .calls
                .borrow()
                .iter()
                .any(|call| call == "release_claim"),
            "{case}: {:?}",
            world.calls
        );
        assert_eq!(
            state(),
            "submitting",
            "{case}: the scripted store records the release without applying it"
        );
        if case == "replace" {
            assert!(
                calls.contains(&("version_runs".into(), "UNAVAILABLE".into())),
                "{calls:?}"
            );
        }
        let Value::Object(reply) = &calls.last().unwrap().1 else {
            panic!("{calls:?}");
        };
        let code = if case == "replace" {
            "engine_incompatible"
        } else {
            "queue_consent_refused"
        };
        assert_eq!(
            reply.get("error_code"),
            Some(&code.into()),
            "{case}: {calls:?}"
        );
        drop(calls);
        world.current.replace(Some(for_thread(THREAD.into())));
        engine.clock = Box::new(|| NOW + 60.);
        engine.tick().unwrap();
        let current = world.current.borrow();
        let row = current.as_ref().unwrap();
        eprintln!(
            "{case}: retry state={}, reason={}",
            py::s(row, "state"),
            py::s(row, "last_error")
        );
        let (wanted_state, reason) = match case {
            "replace" => ("waiting_for_app", "desktop_app_unavailable"),
            "other-home" => ("waiting_for_loaded_thread", "loaded_state_unknown"),
            _ => ("waiting_for_app", "app_server_unmatched"),
        };
        assert_eq!(
            (
                py::s(row, "state").as_str(),
                py::s(row, "last_error").as_str()
            ),
            (wanted_state, reason),
            "{case}"
        );
        drop(current);
        let retry_queries = questions();
        if case == "replace" {
            assert!(retry_queries.is_empty(), "{case}: {retry_queries}");
        } else {
            assert!(retry_queries.contains('L'), "{case}: {retry_queries}");
        }
        assert!(!starts.exists(), "{case}");
        if case == "other-home" {
            *system.live_rows.lock().unwrap() = None;
            system.set_lock(lock, vec![(20, 110)]);
            system.advance.store(4, Relaxed);
            engine.clock = Box::new(|| NOW + 120.);
            engine.tick().unwrap();
            assert_eq!(state(), "queued");
            assert!(questions().contains('L'));
            assert_eq!(
                fs::read_to_string(starts)
                    .unwrap()
                    .lines()
                    .collect::<Vec<_>>(),
                [THREAD]
            );
        }
    }
}

pub fn check(only: Option<&str>) {
    let mut failed = Vec::new();
    for case in [
        "ordinary",
        "detach",
        "restart",
        "replace",
        "second-main",
        "other-home",
    ] {
        if only.is_none_or(|only| only == case)
            && std::panic::catch_unwind(|| check_one(case)).is_err()
        {
            failed.push(case);
        }
    }
    assert!(failed.is_empty(), "failed cases: {failed:?}");
}
