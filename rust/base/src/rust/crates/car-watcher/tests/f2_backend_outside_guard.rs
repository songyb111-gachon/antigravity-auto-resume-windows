//! REVRACE F2: a launch worker inside the submission guard never waits for the backend the tick thread holds.
//!
//! A P12 worker sends with a launch guard on a store of its own: `store.submission_guard(key)` is SQLite's write lock
//! (`BEGIN IMMEDIATE`) around the one start of `codex queue`. The tick thread shares the worker's backend
//! (`join::codex::Transport`, car-engine's until seat a1b17: one `Mutex` around car-codex's `Backend`) and holds it
//! across each whole App Server call (`usage()`, `loaded()`, `app_identity()`: up to 25 s). Where the worker took the
//! backend again inside its guard, it waited there for the tick's call with the write lock held, and every other writer
//! of state.sqlite - a Pause, a Cancel, a Postpone from the tray, the Dashboard or the console - waited SQLite's 10 s
//! busy time and failed ("State transaction failed"). v0.6.26's pool shared its backend with no lock, so a Pause that
//! comes after the guard commits as soon as the launch has started; one that commits first refuses the launch (I6, the
//! guard's own check).
//!
//! Here the tick thread's call is a stand-in that holds the backend CALL_SECONDS (25 s), taken while the worker is
//! inside its guard; a Pause from a third connection must commit within 5 s (it waits only for one process to start),
//! and the worker's send is still accepted. First, through the guard's own checks on a claimed record: a Pause that
//! committed first refuses the launch and starts no process (I6), and after release a new claim for the same send is accepted.
//!
//! This file is its own harness (`harness = false`): run with no arguments it is the test; started as `codex.exe` (a
//! copy in a scratch bin folder) it answers `--version`, `queue --help` and a send.
//! Run: `cargo test --locked -p car-watcher --test f2_backend_outside_guard` (in src/rust/; about 2 s, 25 s on failure).

#[path = "../../car-codex/tests/support/desktop.rs"]
mod desktop;
#[path = "../../car-engine/tests/r6_world/mod.rs"]
mod r6_world;
#[path = "support/recovery_questions.rs"]
mod recovery_questions;
#[path = "support/retained_pairing.rs"]
mod retained_pairing;

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use car_codex::errors::{Error, Result};
use car_codex::system::System;
use car_codex::transport::Backend as Codex;
use car_engine::seam::{Backend, LaunchGuard};
use car_machine::json::{Map, Str, Value};
use car_machine::pyval::Py;
use car_store::claims::Claim;
use car_store::records::Register;
use car_store::session::Links;
use car_store::{Options, Store};
use car_watcher::join::codex::Transport;

const THREAD: &str = "11111111-2222-4333-8444-555555555555";
const KEY: &str = "22222222-3333-4444-8555-666666666666";
/// The claimed record of the I6 part.
const CLAIMED: &str = "0303030303030303030303030303030303030303030303030303030303030303";
const QUEUED: &str = "66666666-7777-4888-8999-aaaaaaaaaaaa";
/// How long the tick thread's stand-in call holds the backend: an App Server call's longest (car-codex CALL_SECONDS),
/// well past SQLite's 10 s busy time.
const TICK_CALL: Duration = Duration::from_secs(25);
/// A Pause waits for the launch guard at most while it starts one process: far less than the busy time.
const PAUSE_WITHIN: Duration = Duration::from_secs(5);

struct Stand;

impl System for Stand {
    fn env(&self, _name: &str) -> Option<String> {
        None
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> Result<Value> {
        Err(Error::Os)
    }
    fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
        Ok("OpenAI OpCo, LLC".to_owned())
    }
    fn own_pid(&self) -> i64 {
        i64::from(std::process::id())
    }
    fn monotonic(&self) -> f64 {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64()
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

struct NoLinks;

impl Links for NoLinks {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
}

/// The engine's part: what `codex.exe` answers.
fn engine(args: &[String]) {
    if args.iter().any(|each| each == "--version") {
        println!("codex-cli 0.0.0-f2");
        return;
    }
    if args.iter().any(|each| each == "--help") {
        println!("Usage: codex queue --thread <THREAD> --message <MESSAGE>");
        return;
    }
    if let Some(at) = args.iter().position(|each| each == "--thread") {
        let thread = args.get(at + 1).cloned().unwrap_or_default();
        // One line in the Codex home for each process a send started.
        if let Some(home) = std::env::var_os("CODEX_HOME") {
            use std::io::Write;
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(Path::new(&home).join("starts.txt"))
            {
                let _ = writeln!(file, "{thread}");
            }
        }
        println!("Queued message {QUEUED} for thread {thread}.");
    }
}

fn open(state: &Path) -> Store {
    let mut options = Options::new(Arc::new(NoLinks));
    options.migrate = true;
    Store::open_with(state, options).expect("a scratch store")
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1.0, |since| since.as_secs_f64())
}

/// The worker's launch guard: the store's own `submission_guard`. With `tick` it permits this launch whatever the
/// record says (what is tested is the lock, not the consent) and lets the tick thread take the backend once the write
/// lock is held - before the process is started inside it; without, it is the guard as it is.
struct Gate<'a> {
    store: &'a Store,
    key: &'a str,
    tick: Option<(mpsc::Sender<()>, Mutex<mpsc::Receiver<()>>)>,
}

impl LaunchGuard for Gate<'_> {
    fn enter(&self, body: &mut dyn FnMut(bool) -> Value) -> Py<Value> {
        self.store
            .submission_guard(self.key, |permitted| match &self.tick {
                Some((inside, tick_holds)) => {
                    let _ = inside.send(());
                    let _ = tick_holds
                        .lock()
                        .map(|waiting| waiting.recv_timeout(Duration::from_secs(30)));
                    body(true)
                }
                None => body(permitted),
            })
            .map_err(|_| "StoreError")
    }
    fn key(&self) -> Option<&str> {
        Some(self.key)
    }
}

/// A claimed record, as the tick hands it to a worker: registered, then reserved (state `submitting`).
fn claimed(store: &Store, at: f64) {
    let mut record = Map::new();
    let mut put = |name: &str, value: Value| {
        record.insert(Str::new(name), value);
    };
    put("thread_id", Value::from(THREAD));
    put(
        "turn_id",
        Value::from("0a1b2c3d-0002-7000-8000-000000000003"),
    );
    put("completed_at", Value::Float(at - 20.0));
    put("started_at", Value::Float(at - 25.0));
    put("ordinal", Value::from(3_i64));
    put("interruption_id", Value::from(CLAIMED));
    put("reset_at", Value::Null);
    put("limit_type", Value::from("x"));
    put("uncertain", Value::Bool(false));
    put("category", Value::from("server_5xx"));
    assert!(
        store
            .register(&record, at, &Register::default())
            .expect("the record registers"),
        "a new record"
    );
    let (granted, gate, why) = store
        .reserve_detailed(CLAIMED, at + 10.0, &Claim::default())
        .expect("the claim");
    assert!(granted, "the record is claimed: {gate:?} {why:?}");
}

/// A worker's send of the claimed record through the guard as it is, on a store of its own.
fn worker_send(send: &car_engine::seam::WorkerSend, state: &Path) -> Py<Value> {
    let send = Arc::clone(send);
    let state = state.to_path_buf();
    std::thread::spawn(move || {
        let store = open(&state);
        let gate = Gate {
            store: &store,
            key: CLAIMED,
            tick: None,
        };
        send(THREAD, &Str::from("keep going"), &gate)
    })
    .join()
    .expect("the worker ends")
}

fn field(answer: &Py<Value>, key: &str) -> Value {
    match answer {
        Ok(Value::Object(map)) => map.get(key).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// How many processes the sends started (the stand-in engine writes a line for each).
fn starts(home: &Path) -> usize {
    std::fs::read_to_string(home.join("starts.txt")).map_or(0, |text| text.lines().count())
}

fn fail(scratch: &Path, why: String) -> ! {
    eprintln!("FAILED: {why}");
    let _ = std::fs::remove_dir_all(scratch);
    std::process::exit(1);
}

fn main() {
    if !car_config::names::IS_CODEX {
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args
        .iter()
        .any(|each| ["--version", "--help", "--thread"].contains(&each.as_str()))
    {
        engine(&args);
        return;
    }
    if let Some(case) = args.iter().find_map(|arg| arg.strip_prefix("--pairing=")) {
        retained_pairing::check(Some(case));
        return;
    }
    recovery_questions::check();
    retained_pairing::check(None);
    let scratch: PathBuf =
        std::env::temp_dir().join(format!("car-v0627-f2-guard-{}", std::process::id()));
    let bin = scratch.join("bin");
    let home = scratch.join("home");
    let state = scratch.join("state");
    std::fs::create_dir_all(&bin).expect("a scratch bin");
    std::fs::create_dir_all(&home).expect("a scratch home");
    let exe = bin.join("codex.exe");
    std::fs::copy(std::env::current_exe().expect("this test"), &exe).expect("the engine copy");
    drop(open(&state));

    let transport = Transport::new(Codex::new(
        Arc::new(Stand),
        &home.to_string_lossy(),
        &exe.to_string_lossy(),
        false,
        "0.6.27-beta.2",
    ));
    let send = transport.worker_send().expect("a send a worker can make");

    // I6: a Pause that commits first refuses the launch, and no process is started; after a Resume it goes.
    let tray = open(&state);
    let at = now();
    tray.set_enabled(true, at).expect("armed");
    claimed(&tray, at);
    tray.set_enabled(false, now()).expect("paused");
    let refused = worker_send(&send, &state);
    println!("send after a Pause answered {refused:?}");
    if field(&refused, "error_code") != Value::from("queue_consent_refused") || starts(&home) != 0 {
        fail(
            &scratch,
            format!("a Pause that committed first did not refuse the launch: {refused:?}"),
        );
    }
    tray.set_enabled(true, now()).expect("resumed");
    // A quick Resume cannot revive that worker. Settle its confirmed not-started result
    // as delivery does, then claim the same record again for the resumed worker.
    let stale = worker_send(&send, &state);
    assert_eq!(
        field(&stale, "error_code"),
        Value::from("queue_consent_refused")
    );
    assert_eq!(starts(&home), 0);
    assert!(
        tray.release_claim(
            CLAIMED,
            "waiting_retry",
            "released_before_send",
            at + 11.,
            None,
            "engine"
        )
        .unwrap()
    );
    assert!(tray.reserve(CLAIMED, at + 20., &Claim::default()).unwrap());
    let resumed = worker_send(&send, &state);
    println!("send after a Resume answered {resumed:?}");
    if field(&resumed, "outcome") != Value::from("accepted") || starts(&home) != 1 {
        fail(
            &scratch,
            format!("the send after a Resume was not accepted once: {resumed:?}"),
        );
    }
    drop(tray);

    // F2: the tick thread holds the backend across an App Server call while a worker is inside its guard.
    let (inside_tx, inside_rx) = mpsc::channel();
    let (holds_tx, holds_rx) = mpsc::channel();
    let worker_state = state.clone();
    let worker = std::thread::spawn(move || {
        let store = open(&worker_state);
        let gate = Gate {
            store: &store,
            key: KEY,
            tick: Some((inside_tx, Mutex::new(holds_rx))),
        };
        send(THREAD, &Str::from("keep going"), &gate)
    });

    // The tick thread: its next App Server call takes the backend once the worker is inside its guard.
    inside_rx
        .recv_timeout(Duration::from_secs(60))
        .expect("the worker enters its launch guard");
    let backend = Arc::clone(&transport.0);
    let (taken_tx, taken_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let held = backend
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = taken_tx.send(());
        std::thread::sleep(TICK_CALL);
        drop(held);
    });
    taken_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("the tick thread takes the backend");
    let _ = holds_tx.send(());
    std::thread::sleep(Duration::from_millis(300));

    // A Pause from the tray: another connection, SQLite's 10 s busy time.
    let tray = open(&state);
    let started = Instant::now();
    let paused = tray.set_enabled(false, now());
    let took = started.elapsed();
    println!("pause answered {paused:?} after {took:?}");

    let answer = worker.join().expect("the worker ends");
    println!("send answered {answer:?}");
    let accepted = match &answer {
        Ok(Value::Object(map)) => {
            map.get("outcome") == Some(&Value::from("accepted"))
                && map.get("queue_id") == Some(&Value::from(QUEUED))
        }
        _ => false,
    };
    let settings = tray.settings().expect("the settings");
    let off = settings.get("enabled") == Some(&Value::Bool(false));
    drop(tray);
    if paused.is_err() || !off || took > PAUSE_WITHIN {
        fail(
            &scratch,
            format!(
                "a Pause from another connection did not commit within {PAUSE_WITHIN:?} ({paused:?} after \
                 {took:?}): the launch worker held the write lock while it waited for the backend the tick thread \
                 held"
            ),
        );
    }
    if !accepted || starts(&home) != 2 {
        fail(
            &scratch,
            format!("the worker's send was not accepted once: {answer:?}"),
        );
    }
    let _ = std::fs::remove_dir_all(&scratch);
    println!("ok");
    std::process::exit(0);
}
