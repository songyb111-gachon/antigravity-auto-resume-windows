//! The threads this edition starts again and again for something outside this PC's Codex - a request to the local API, a
//! headless turn followed, a helper program's output, a check begun - each begun and ended for real, N, 2N and 4N times,
//! with what it asks for stood in (v0.6.28's fast check; tests/data/repeat_coverage.json names each as an answer). What is
//! given back is blocks, bytes, native memory, handles and threads (src/rust/crates/car-harness/tests/repeat/meter.rs).

#[path = "../../../../../rust/crates/car-harness/tests/repeat/meter.rs"]
mod meter;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use car_adv_codex::codex::headless;
use car_adv_codex::codex::headless::{Follower, Run};
use car_adv_codex::codex::session::{Channel, SessionError};
use car_adv_courier::courier::api;
use car_adv_courier::courier::remote::{Failed, Layer};
use car_adv_courier::courier::resident::Served;
use car_machine::json::{Map, Value};
use car_platform::spawn::{Spawn, Stream, SystemStarter};

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

/// The actions, one after another: each name is the answer of a line of tests/data/repeat_coverage.json.
/// What makes an action: its state, and the round it does again.
type Made = fn() -> Box<dyn FnMut()>;

const THREADS: [(&str, Made); 5] = [
    ("thread-api-request", api_request),
    ("thread-headless-run", headless_run),
    ("thread-fleet-access", fleet_access),
    ("thread-check-begun", check_begun),
    ("thread-child-output", child_output),
];

/// Asked again until it is so, for at most a minute.
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < end, "{what}: not within a minute");
        std::thread::sleep(Duration::from_millis(1));
    }
}

// ------------------------------------------------------------------------------------------- the local API

/// A store that answers nothing: a request here carries no token and is refused before it is read.
struct NoLayer;

impl Layer for NoLayer {
    fn pending_rows(&self) -> Result<Vec<Value>, Failed> {
        Err(Failed::Raised("Exception".into()))
    }
    fn status_document(&self, _now: f64) -> Result<Value, Failed> {
        Err(Failed::Raised("Exception".into()))
    }
    fn set_enabled(&self, _enabled: bool) -> Result<Value, Failed> {
        Err(Failed::Raised("Exception".into()))
    }
    fn cancel_interruption(&self, _id: &Value, _actor: &str) -> Result<Value, Failed> {
        Err(Failed::Raised("Exception".into()))
    }
    fn release_hold(&self, _id: &Value, _thread: &Value, _actor: &str) -> Result<Value, Failed> {
        Err(Failed::Raised("Exception".into()))
    }
    fn watcher_running(&self) -> Option<bool> {
        None
    }
}

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("car-repeat-threads-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch home");
    folder
}

/// The local API started on a port of this PC alone, asked once and closed: its own thread and one for each request.
fn api_request() -> Box<dyn FnMut()> {
    let root = car_adv::product::project_root();
    let home = scratch("api").to_string_lossy().into_owned();
    let paths = car_adv::product::hook::paths_of(&home, &root).expect("paths");
    let shared =
        car_adv::runtime::Shared::new(paths.clone(), car_adv::product::options(&paths, &root));
    Box::new(move || {
        let service = api::Service {
            runtime: Arc::new(car_adv::product::courier_runtime::SharedAdapter::new(
                Arc::clone(&shared),
            )),
            port: 0,
            lan: false,
            layer: Arc::new(NoLayer),
            backend: Arc::new(car_platform::credman::Memory::default()),
            clock: Arc::new(|| 1_800_000_000.0),
            page: Arc::new(|| Err(())),
            replaced: None,
        };
        let mut running = api::start_on(service, [127, 0, 0, 1], 0).expect("the local API starts");
        let port = u16::try_from(running.port).expect("a port");
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("it takes a connection");
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .expect("a read timeout");
        stream
            .write_all(format!("GET /status HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes())
            .expect("the request is sent");
        let mut got = Vec::new();
        let _ = stream.read_to_end(&mut got);
        assert!(got.starts_with(b"HTTP/1.0 "), "answered");
        running.close();
    })
}

// ------------------------------------------------------------------------------------------- a headless turn

/// A session whose turn has completed at once.
struct Done;

impl Channel for Done {
    fn enter(&mut self) -> Result<(), SessionError> {
        Ok(())
    }
    fn submit(&mut self, _method: &str, _params: Option<Value>) -> Result<i64, SessionError> {
        Ok(1)
    }
    fn receive(
        &mut self,
        _method: &str,
        _sequence: i64,
        _params: Option<&Value>,
    ) -> Result<Value, SessionError> {
        Ok(Value::Null)
    }
    fn drain_events(&mut self) -> Vec<Value> {
        let mut turn = Map::new();
        turn.insert("id".into(), Value::from("turn-1"));
        turn.insert("status".into(), Value::from("completed"));
        let mut params = Map::new();
        params.insert("threadId".into(), Value::from("thread-1"));
        params.insert("turn".into(), Value::Object(turn));
        let mut event = Map::new();
        event.insert("method".into(), Value::from("turn/completed"));
        event.insert("params".into(), Value::Object(params));
        vec![Value::Object(event)]
    }
    fn exit(&mut self) {}
}

/// One turn followed to its end on the follower's thread, and its end taken.
fn headless_run() -> Box<dyn FnMut()> {
    let follower = Follower::new(Arc::new(|| 0.0), 0.001);
    Box::new(move || {
        let run = Run {
            key: Value::from("key-1"),
            capability: "repeat".into(),
            thread_id: Value::from("thread-1"),
            turn_id: Some(Value::from("turn-1")),
            seconds: 600.0,
            mode: headless::TURN,
            restore: None,
            app_running: None,
        };
        assert!(follower.start(Box::new(Done), run, &|| 0.0).is_ok());
        until("the run is let go", || follower.live().is_none());
        assert_eq!(follower.drain("repeat").len(), 1, "its end is told once");
    })
}

// ------------------------------------------------------------------------------------------- a helper's output

/// A program of Windows that prints one line on each of its two outputs and ends: both read by threads of their own, the
/// way a request of the anchor's is waited for and the way a notice's or the power action's program is.
fn child_output() -> Box<dyn FnMut()> {
    // Windows' own cmd.exe printing two words is the one program started here, so the guard against starting any is taken
    // off for it: this action is the last one.
    // SAFETY: the other actions' threads have ended.
    unsafe { std::env::remove_var("CAR_NO_REAL_LAUNCH") };
    let windows = std::env::var_os("SystemRoot").expect("SystemRoot");
    let cmd = PathBuf::from(windows)
        .join("System32")
        .join("cmd.exe")
        .to_string_lossy()
        .into_owned();
    let started = move || {
        let spawn = Spawn::new(
            [cmd.as_str(), "/d", "/c", "echo one& echo two 1>&2"]
                .map(str::to_owned)
                .to_vec(),
        )
        .with_streams(Stream::Null, Stream::Piped, Stream::Piped);
        SystemStarter.start_listed(&spawn).expect("cmd started")
    };
    Box::new(move || {
        let finished = car_adv::engine::anchor::finish_request(started(), 60.0);
        assert!(!finished.timed_out, "it ended");
        let output = started().wait_with_output().expect("its output");
        assert!(output.stdout.starts_with(b"one") && output.stderr.starts_with(b"two"));
    })
}

// ------------------------------------------------------------------------------------------- what is begun beside a tick

/// One access of the fleet's shared folder, waited for with its limit.
fn fleet_access() -> Box<dyn FnMut()> {
    Box::new(|| {
        assert_eq!(
            car_adv_control::control::fleet::bounded(|| 7, Some(60.0)),
            Ok(7)
        );
    })
}

/// The starts the watcher's jobs use beside its tick: the anchor's request, the update check, the watch that wakes the PC
/// and the fleet's pass, each with a job that only says it ran.
fn check_begun() -> Box<dyn FnMut()> {
    use car_adv::engine::{anchor, fleet, updatecheck, wake};
    Box::new(|| {
        static LEFT: AtomicUsize = AtomicUsize::new(0);
        let (tell, heard) = mpsc::channel();
        LEFT.store(4, Ordering::SeqCst);
        let job = || -> Box<dyn FnOnce() + Send> {
            let tell = tell.clone();
            Box::new(move || {
                LEFT.fetch_sub(1, Ordering::SeqCst);
                let _ = tell.send(());
            })
        };
        assert!(anchor::thread_begin(job()).is_ok());
        assert!(updatecheck::thread_start(job()).is_ok());
        assert!(wake::thread_start(job()).is_ok());
        let pass = fleet::thread_spawn(job()).map_err(|_| ()).expect("a pass");
        for _ in 0..4 {
            heard.recv_timeout(Duration::from_secs(60)).expect("it ran");
        }
        assert_eq!(LEFT.load(Ordering::SeqCst), 0);
        until("the pass has ended", || !(pass.0)());
    })
}

/// The seam of this test's own fault: what each round passes.
const SEAM: &str = "threads";

#[test]
fn every_thread_gives_back_what_it_takes() {
    // SAFETY: this program has this one test, and nothing else reads the environment yet.
    unsafe {
        for guard in [
            "ENGINE",
            "LAUNCH",
            "POWER",
            "SECRETS",
            "NETWORK",
            "PROCESSES",
            "TOAST",
            "IPC",
        ] {
            std::env::set_var(format!("CAR_NO_REAL_{guard}"), "1");
        }
        std::env::set_var(
            "CAR_NO_REAL_REGISTRY",
            std::env::temp_dir().join(format!("car-repeat-hives-{}", std::process::id())),
        );
    }
    // Winsock reads which providers there are from HKEY_LOCAL_MACHINE at a process's first socket and keeps them. The
    // private registry below is empty, so a first socket after it is refused (WSAESOCKTNOSUPPORT, 10044; CI run
    // 50747828229, thread-api-request): this one comes before it.
    drop(std::net::TcpListener::bind("127.0.0.1:0").expect("this machine gives a socket"));
    assert_eq!(
        car_platform::registry::private_for_this_process(),
        Ok(true),
        "no registry of this PC is read or written"
    );
    if meter::spread(THREADS.iter().map(|each| each.0)) {
        return;
    }
    let mut wrong = Vec::new();
    for (name, made) in THREADS {
        if !meter::wanted(name) {
            continue;
        }
        let mut act = made();
        let mut round = || {
            act();
            meter::passed(SEAM);
        };
        let found = meter::check(name, 16, &[], &|| 0, &mut round);
        println!("{}", found.told());
        if !found.kept.is_empty() {
            wrong.push(found.told());
        }
        meter::plant(SEAM);
        let found = meter::check(name, 8, &[], &|| 0, &mut round);
        meter::plant("");
        if found.kept.is_empty() || !found.named("planted_leak") {
            wrong.push(format!(
                "{name}: the planted fault was not caught: {}",
                found.told()
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}
