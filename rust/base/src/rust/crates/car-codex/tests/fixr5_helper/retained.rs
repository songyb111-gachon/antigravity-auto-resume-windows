//! A descendant keeps stdout open after the helper has seen EOF and exited.
use super::*;
use car_codex::documented::{self, Reader, Scope, Tables};
use car_codex::{pairing, paths::kind};
use car_platform::spawn::{Spawn, Stream, SystemStarter};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn leave_child(home: &Path) {
    let runner = std::fs::read_to_string(home.join("runner")).unwrap();
    let spawn = Spawn::new([runner.as_str(), "hold-output", home.to_str().unwrap()])
        .with_cwd(std::env::temp_dir())
        .with_streams(Stream::Null, Stream::Inherit, Stream::Null);
    let _child = SystemStarter.start_listed_guarded(&spawn, true).unwrap();
}

pub(super) fn hold(home: &Path) {
    let start = Instant::now();
    if std::fs::write(home.join("holding"), "").is_err() {
        return;
    }
    while home.exists() && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[derive(Default)]
struct Clock(AtomicU64);
impl System for Clock {
    fn env(&self, _: &str) -> Option<String> {
        None
    }
    fn processes_named(&self, _: &[&str], _: &[&str]) -> Result<Vec<Value>> {
        panic!()
    }
    fn resource_users(&self, _: &[String]) -> Result<Vec<Value>> {
        panic!()
    }
    fn process_identity(&self, pid: &Value) -> Result<Value> {
        Ok(car_codex::system::object(vec![
            ("pid", pid.clone()),
            ("created", Value::from(42)),
        ]))
    }
    fn signer(&self, _: &str) -> std::result::Result<String, Option<&'static str>> {
        Ok("OpenAI OpCo, LLC".into())
    }
    fn own_pid(&self) -> i64 {
        i64::from(std::process::id())
    }
    fn monotonic(&self) -> f64 {
        self.0.load(Ordering::SeqCst) as f64
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.into())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _: &str) -> Result<Vec<String>> {
        Ok(vec![])
    }
}

pub(super) fn run() {
    documented::set_on(true);
    for case in ["shutdown", "idle", "replacement", "protocol"] {
        let world = World::new(case);
        std::fs::write(world.0.join("bin/mode"), "retained").unwrap();
        let home = world.0.join("home");
        std::fs::write(
            home.join("runner"),
            std::env::current_exe().unwrap().to_str().unwrap(),
        )
        .unwrap();
        let clock = Arc::new(Clock::default());
        let engine = world.0.join("bin/codex.exe");
        let open = |exe: &Path| {
            Reader::new(
                clock.clone(),
                home.to_str().unwrap(),
                exe.to_str().unwrap(),
                "test",
            )
        };
        let read = |reader: &Reader| {
            reader
                .tables(
                    kind("queue").unwrap(),
                    &Scope {
                        threads: vec![THREAD.into()],
                        ..Scope::default()
                    },
                )
                .unwrap();
        };
        let elapsed = if case == "protocol" {
            let mut backend = world.backend();
            let session = Protocol::open(&mut backend).unwrap();
            let start = Instant::now();
            drop(session);
            start.elapsed()
        } else {
            let reader = open(&engine);
            read(&reader);
            assert_eq!(pairing::own_pids().len(), 1);
            let start = Instant::now();
            if case == "idle" {
                std::fs::write(engine.with_file_name("mode"), "nu12").unwrap();
                clock.0.store(60, Ordering::SeqCst);
                read(&reader);
                let calls = std::fs::read_to_string(home.join("calls")).unwrap();
                assert_eq!(calls.lines().filter(|s| *s == "start").count(), 2);
            }
            drop(reader);
            let elapsed = start.elapsed();
            assert!(pairing::own_pids().is_empty());
            if case == "replacement" {
                let replacement = World::new("nu12");
                read(&open(&replacement.0.join("bin/codex.exe")));
            }
            elapsed
        };
        let start = Instant::now();
        while !home.join("holding").exists() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(home.join("holding").exists());
        assert!(
            elapsed < Duration::from_secs(12),
            "{case} waited {elapsed:?}"
        );
        println!("ok retained {case}");
    }
    documented::set_on(false);
}
