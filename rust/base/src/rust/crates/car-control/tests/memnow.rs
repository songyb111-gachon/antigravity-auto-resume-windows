//! Seat memnow: the Dashboard's Diagnostics shows the watcher's memory now beside its peak (`memory_now`).
//!
//! The key is an optional addition to the `watcher` of the `dashboard` reply (never of `status`, which every other
//! reader asks): there only while the mutex says the watcher runs, only when the heartbeat records the id and the start
//! the host is asked about, and only when the host answers - otherwise the reply is v0.6.26's own, byte for byte. The
//! host reads the process by that id and start (car-platform's `kernel::watcher_private_bytes`, tested there).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use car_control::Control;
use car_control::host::{Boot, Host, Probe, SystemHost};
use car_machine::json::{Map, Str, Value};
use car_policy::plug::Guarded;
use car_policy::settings::managed::Managed;
use car_policy::settings::os::Os;
use car_store::open::{AdapterError, Windows};
use car_store::session::Links;
use car_store::watcher::Beat;
use car_store::{Options, Store};

struct NoLinks;

impl Links for NoLinks {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
}

/// A host over a scratch folder whose mutex probe and process reading say what the test wants, and which counts the
/// reads it was asked.
struct Scratch {
    inner: SystemHost,
    codex: String,
    running: Option<bool>,
    memory: Option<u64>,
    edition: &'static str,
    asked: Mutex<Vec<(u32, f64)>>,
    reads: AtomicUsize,
    /// What the screenshots' capture pins, and how often a process's host was looked at.
    pinned: Mutex<Option<&'static str>>,
    probes: AtomicUsize,
}

impl Windows for Scratch {
    fn install_in_progress(&self) -> Option<bool> {
        Some(false)
    }
    fn watcher_mutex(&self, state_dir: &Path) -> Result<Box<dyn std::any::Any>, AdapterError> {
        self.inner.watcher_mutex(state_dir)
    }
    fn links(&self) -> Arc<dyn Links> {
        self.inner.links()
    }
}

impl Host for Scratch {
    fn now(&self) -> f64 {
        1_790_000_000.0
    }
    fn os(&self) -> Arc<dyn Os + Send + Sync> {
        self.inner.os()
    }
    fn version(&self) -> String {
        "0.6.27".into()
    }
    fn codex_home(&self) -> String {
        self.codex.clone()
    }
    fn local_clock(&self) -> Box<dyn car_policy::classify::clock::LocalClock> {
        Box::new(car_control::localclock::UtcClock)
    }
    fn managed(&self) -> Managed {
        Managed::default()
    }
    fn environ(&self, name: &str) -> Option<String> {
        let pinned = self.pinned.lock().unwrap();
        (name == car_config::names::ENV_CODEX_AR_STILL_HOST)
            .then(|| pinned.map(str::to_owned))
            .flatten()
    }
    fn windows_languages(&self) -> Vec<String> {
        Vec::new()
    }
    fn watcher_running(&self, _state_dir: &Path) -> Option<bool> {
        self.running
    }
    fn startup_value(&self) -> Option<String> {
        None
    }
    fn boot(&self) -> Boot {
        Boot::default()
    }
    fn watcher_memory(&self, pid: u32, started_at: f64) -> Option<u64> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.asked.lock().unwrap().push((pid, started_at));
        self.memory
    }
    fn compat_view(&self, _state_dir: &Path, _settings: &Map) -> Value {
        Value::Null
    }
    fn state_access(&self, _path: &Path) -> String {
        "owner_only".into()
    }
    fn host_app(&self, _pid: Option<u32>, _started_by: Option<f64>) -> Value {
        self.probes.fetch_add(1, Ordering::SeqCst);
        let mut inside = Map::new();
        inside.insert(Str::from("state"), Value::from("inside"));
        Value::Object(inside)
    }
    fn edition_name(&self) -> String {
        self.edition.into()
    }
    fn superseded(&self) -> bool {
        false
    }
    fn installed(&self) -> bool {
        false
    }
    fn account_codex_home(&self) -> Option<String> {
        None
    }
    fn app_homes(&self) -> Vec<Str> {
        Vec::new()
    }
    fn is_symlink(&self, path: &Path) -> bool {
        self.inner.is_symlink(path)
    }
    fn file_id(&self, path: &Path) -> Option<u128> {
        self.inner.file_id(path)
    }
    fn read_file(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        self.inner.read_file(path)
    }
    fn open_file(&self, path: &Path) -> std::io::Result<std::fs::File> {
        self.inner.open_file(path)
    }
    fn create_file(&self, path: &Path) -> std::io::Result<std::fs::File> {
        self.inner.create_file(path)
    }
    fn replace(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.inner.replace(from, to)
    }
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.inner.rename(from, to)
    }
    fn lock(&self, name: &str, timeout: f64) -> Result<Box<dyn std::any::Any>, AdapterError> {
        self.inner.lock(name, timeout)
    }
}

struct World {
    folder: PathBuf,
    host: Arc<Scratch>,
    control: Control,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn world(name: &str, running: Option<bool>, memory: Option<u64>) -> World {
    world_of(name, "standard", running, memory)
}

fn world_of(
    name: &str,
    edition: &'static str,
    running: Option<bool>,
    memory: Option<u64>,
) -> World {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-memnow-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("home").join("config")).unwrap();
    std::fs::create_dir_all(folder.join("codex")).unwrap();
    let home = folder.join("home").to_string_lossy().into_owned();
    let no_env = |_: &str| None;
    let os = car_config::Os::here(false, Arc::new(Probe));
    let paths = car_config::Paths::new(Some(&home), &home, &no_env, os).expect("scratch paths");
    let host = Arc::new(Scratch {
        inner: SystemHost::new(&home),
        codex: folder.join("codex").to_string_lossy().into_owned(),
        running,
        memory,
        edition,
        asked: Mutex::new(Vec::new()),
        reads: AtomicUsize::new(0),
        pinned: Mutex::new(None),
        probes: AtomicUsize::new(0),
    });
    let control = Control::new(paths, host.clone(), Arc::new(Guarded::null()));
    World {
        folder,
        host,
        control,
    }
}

/// The watcher's heartbeat as the watcher writes it, in the state the control opens.
fn beat(world: &World, pid: i64, started_at: f64) {
    let store = Store::open_with(
        &world.control.state_dir(),
        Options {
            migrate: true,
            check: true,
            clock: Box::new(|| 1_790_000_000.0),
            links: Arc::new(NoLinks),
        },
    )
    .unwrap();
    store
        .heartbeat(
            1_790_000_000.0,
            &Beat {
                pid,
                session_id: "s".into(),
                started_at: Value::Float(started_at),
                ok: true,
                engine_state: "running".into(),
                code_version: "0.6.27".into(),
                usage: None,
                awake_since: Value::Null,
                memory_peak: Value::from(90_000_000i64),
                sign_in: Value::Null,
                booted_at: Value::Null,
                homes: Value::Null,
            },
        )
        .unwrap();
}

fn answer(world: &World, command: &str) -> Value {
    let line = format!("{{\"id\": 1, \"command\": \"{command}\"}}\n");
    let mut output: Vec<u8> = Vec::new();
    car_control::bridge::serve(
        &world.control,
        &mut std::io::Cursor::new(line.into_bytes()),
        &mut output,
    );
    let text = String::from_utf8(output).unwrap();
    car_machine::compat::loads(text.lines().next().unwrap()).expect("one reply line")
}

fn watcher(reply: &Value) -> &Map {
    let Value::Object(top) = reply else {
        panic!("not an object")
    };
    let Some(Value::Object(reply)) = top.get("reply") else {
        panic!("no reply: {top:?}")
    };
    let Some(Value::Object(status)) = reply.get("status") else {
        panic!("no status: {reply:?}")
    };
    let Some(Value::Object(watcher)) = status.get("watcher") else {
        panic!("no watcher: {status:?}")
    };
    watcher
}

#[test]
fn the_dashboard_carries_the_memory_now_of_a_running_watcher_beside_its_peak_in_both_editions() {
    for edition in ["standard", "advanced"] {
        let world = world_of(
            &format!("shown-{edition}"),
            edition,
            Some(true),
            Some(48_234_496),
        );
        beat(&world, 4242, 1_789_999_990.5);
        let reply = answer(&world, "dashboard");
        let watcher = watcher(&reply);
        assert_eq!(
            watcher.get("memory_now"),
            Some(&Value::from(48_234_496i64)),
            "{edition}"
        );
        assert_eq!(
            watcher.get("memory_peak"),
            Some(&Value::from(90_000_000i64)),
            "{edition}"
        );
        // by the id and the start the heartbeat recorded, and read once
        assert_eq!(
            &*world.host.asked.lock().unwrap(),
            &[(4242, 1_789_999_990.5)],
            "{edition}"
        );
    }
}

#[test]
fn no_value_no_key_never_a_zero() {
    // the host cannot say (not the watcher's process, refused, gone)
    let world = world("refused", Some(true), None);
    beat(&world, 4242, 1_789_999_990.5);
    let reply = answer(&world, "dashboard");
    assert!(!watcher(&reply).contains_key("memory_now"));
    assert_eq!(world.host.reads.load(Ordering::SeqCst), 1);
}

#[test]
fn a_watcher_that_does_not_run_or_cannot_be_told_is_not_read() {
    for running in [Some(false), None] {
        let world = world("not-running", running, Some(48_234_496));
        beat(&world, 4242, 1_789_999_990.5);
        let reply = answer(&world, "dashboard");
        assert!(!watcher(&reply).contains_key("memory_now"), "{running:?}");
        assert_eq!(world.host.reads.load(Ordering::SeqCst), 0, "{running:?}");
    }
}

#[test]
fn without_a_heartbeat_there_is_no_process_to_ask() {
    let world = world("no-beat", Some(true), Some(48_234_496));
    let reply = answer(&world, "dashboard");
    assert!(!watcher(&reply).contains_key("memory_now"));
    assert_eq!(world.host.reads.load(Ordering::SeqCst), 0);
}

#[test]
fn only_the_dashboards_read_asks_for_it() {
    // `status` is every other reader's (the panel, the command line, the tray): the reference's answer, no process read.
    let world = world("status", Some(true), Some(48_234_496));
    beat(&world, 4242, 1_789_999_990.5);
    let reply = answer(&world, "status");
    assert!(!watcher(&reply).contains_key("memory_now"));
    assert_eq!(world.host.reads.load(Ordering::SeqCst), 0);
}

/// The screenshots' capture pins the host question (tests/test_diagnostics_v0617.py; ledger LED4): only `host_app`
/// reads the pin, and under it neither process is looked at.
#[test]
fn the_captures_pin_answers_host_app_outside_without_looking_at_a_process() {
    let world = world("pinned", Some(true), None);
    beat(&world, 4242, 1_789_999_990.5);
    let states = || {
        let Value::Object(answer) = &world.control.host_app().unwrap() else {
            panic!("not an object")
        };
        ["watcher", "bridge"].map(|part| {
            let Some(Value::Object(part)) = answer.get(part) else {
                panic!("no {part}: {answer:?}")
            };
            part.get("state").cloned()
        })
    };
    let inside = Some(Value::from("inside"));
    assert_eq!(states(), [inside.clone(), inside]);
    assert_eq!(world.host.probes.load(Ordering::SeqCst), 2);
    *world.host.pinned.lock().unwrap() = Some("outside");
    let outside = Some(Value::from("outside"));
    assert_eq!(states(), [outside.clone(), outside]);
    assert_eq!(
        world.host.probes.load(Ordering::SeqCst),
        2,
        "a process was looked at"
    );
}
