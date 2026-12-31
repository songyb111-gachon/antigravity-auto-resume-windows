//! Issue 85: real matching and engine gates, scratch rollouts/queue and a simulated send.
#[path = "repeat/world.rs"]
mod world;
mod meter {
    pub fn passed(_: &str) {}
}

use car_codex::{
    errors::{Error, Result},
    pairing,
    system::{System, object},
    transport,
};
use car_engine::{Backend, LaunchGuard};
use car_machine::{
    json::{Str, Value},
    pyval::Py,
};
use car_policy::plug::Guarded;
use car_watcher::join::codex::Transport;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use world::{BASE, Sim, World};

const MAIN: &str =
    r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1218.6710.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe";

struct Desktop {
    engine: String,
    lock: String,
    churn: bool,
    second: bool,
    looks: AtomicU64,
    transient: Mutex<i64>,
}

fn holder(pid: i64) -> Value {
    object(vec![("pid", pid.into()), ("created", (pid * 10).into())])
}

impl System for Desktop {
    fn env(&self, _: &str) -> Option<String> {
        None
    }
    fn resolve(&self, path: &str) -> Option<String> {
        Some(path.to_owned())
    }
    fn signer(&self, path: &str) -> std::result::Result<String, Option<&'static str>> {
        (path == self.engine)
            .then(|| pairing::OPENAI_SIGNER.to_owned())
            .ok_or(None)
    }
    fn own_pid(&self) -> i64 {
        9999
    }
    fn restart_manager_available(&self) -> bool {
        true
    }
    fn monotonic(&self) -> f64 {
        1000.
    }
    fn package_roots(&self, _: &str) -> Result<Vec<String>> {
        Ok(vec![])
    }
    fn processes_named(&self, _: &[&str], _: &[&str]) -> Result<Vec<Value>> {
        let look = self.looks.fetch_add(1, Ordering::SeqCst);
        let row = |pid, parent, path: &str| pairing::row(pid, parent, path, Some(pid * 10), None);
        let mut rows = vec![row(10, 1, MAIN)];
        rows.extend((11..=26).map(|pid| row(pid, 10, MAIN)));
        rows.extend([
            row(30, 10, &self.engine),
            row(31, 11, &self.engine),
            row(32, 26, &self.engine),
        ]);
        if self.churn {
            let transient = 100 + look as i64;
            *self.transient.lock().unwrap() = transient;
            rows.push(row(transient, 11, &self.engine));
        }
        Ok(rows)
    }
    fn process_identity(&self, pid: &Value) -> Result<Value> {
        let Value::Int(n) = pid else {
            return Err(Error::Os);
        };
        let n = n.as_i64().unwrap();
        if n >= 100 && n != *self.transient.lock().unwrap() {
            return Err(Error::Os);
        }
        let path = if n == 10 { MAIN } else { &self.engine };
        Ok(object(vec![
            ("pid", pid.clone()),
            ("created", (n * 10).into()),
            ("path", path.to_lowercase().as_str().into()),
        ]))
    }
    fn resource_users(&self, paths: &[String]) -> Result<Vec<Value>> {
        if let [path] = paths
            && path.ends_with(".lock")
        {
            assert_eq!(path, &self.lock);
            return Ok(vec![holder(32)]);
        }
        Ok(if self.second {
            vec![]
        } else if self.churn {
            vec![holder(*self.transient.lock().unwrap())]
        } else {
            vec![holder(30), holder(31)]
        })
    }
}

struct Joined(Transport, Sim);
impl Backend for Joined {
    fn app_identity(&self) -> Py<Value> {
        pairing::forget_inventory();
        self.0.app_identity()
    }
    fn app_for_thread(&self, id: &str) -> Py<Value> {
        pairing::forget_inventory();
        self.0.app_for_thread(id)
    }
    fn loaded(&self, thread: &str, app: &Value) -> Py<Value> {
        self.0.loaded(thread, app)
    }
    fn usage(&self) -> Py<Value> {
        self.1.usage()
    }
    fn send(&self, id: &str, prompt: &Str, guard: &dyn LaunchGuard) -> Py<Value> {
        self.1.send(id, prompt, guard)
    }
    fn delete_queue(&self, id: &str, key: &str) -> Py<Value> {
        self.1.delete_queue(id, key)
    }
}

#[test]
fn issue_85_and_a_new_short_lived_engine_at_every_look_each_send_once() {
    for (churn, second) in [(false, false), (true, false), (false, true)] {
        pairing::reset();
        let mut w = World::new("issue-85", &|_, _, _| Arc::new(Guarded::null()));
        let id = w.new_conversation();
        let home = w.sim.home().root.clone();
        let exe = home.join("codex.exe");
        std::fs::copy(env!("CARGO_BIN_EXE_car-fake-codex"), &exe).unwrap();
        std::fs::write(home.join("fake.json"),r#"{"version":{"stdout":"codex-cli 0.180.0-alpha.5.1"},"help":{"stdout":"Usage: codex queue --thread <THREAD> --message <MESSAGE>"}}"#).unwrap();
        let lock = home.join("thread-writer-locks").join(format!("{id}.lock"));
        std::fs::write(&lock, []).unwrap();
        let desk = Arc::new(Desktop {
            engine: exe.to_string_lossy().into_owned(),
            lock: lock.to_string_lossy().into_owned(),
            churn,
            second,
            looks: AtomicU64::new(0),
            transient: Mutex::new(0),
        });
        let backend = transport::Backend::new(
            desk.clone(),
            &home.to_string_lossy(),
            &desk.engine,
            second,
            "1",
        );
        w.engine.backend = Box::new(Joined(Transport::new(backend), w.sim.clone()));
        w.codex(|h| h.fail_usage(&id, BASE, BASE + 60.));
        w.tick(1.);
        assert_eq!(w.state(&id).0, "waiting_reset");
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
        w.tick(125.);
        assert_eq!(
            w.sim.sends.load(Ordering::SeqCst),
            1,
            "churn={churn} {:?}",
            w.state(&id)
        );
        for _ in 0..4 {
            w.tick(60.);
        }
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
        assert!(desk.looks.load(Ordering::SeqCst) >= 2);
    }
}
