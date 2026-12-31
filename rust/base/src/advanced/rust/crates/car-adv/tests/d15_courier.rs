//! D15 (seat d15b): a panic on one of the advanced edition's courier, Codex-session or self-check threads costs what
//! the v0.6.26 reference's `except` or `finally` cost there, and never more - the local API keeps answering after a
//! request whose handler panicked, the headless follower lets its run go whatever its session does on the way out,
//! and the self-check's scratch folder is removed after an engine check that panicked. Each test fails on the code
//! before the seat (D15-PANIC-PLAN.md section 3).

use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use car_adv::capabilities::Code;
use car_adv::runtime::{Options, Shared};
use car_adv_codex::codex::headless;
use car_adv_codex::codex::headless::{Follower, Run};
use car_adv_codex::codex::session::{Channel, SessionError};
use car_adv_courier::courier::api;
use car_adv_courier::courier::remote::{Failed, Layer};
use car_adv_courier::courier::resident::Served;
use car_adv_machine::vocabulary::{AutoResult, Measurement, OptionKey, RunEnd};
use car_adv_policy::measured::Table;
use car_adv_policy::registry;
use car_adv_policy::seam::{Edges, Unavailable};
use car_adv_policy::statement::Catalogs;
use car_machine::json::{Map, Value};
use car_policy::plug::Point;

#[derive(Debug)]
struct Links;

impl car_config::Links for Links {
    fn is_symlink(&self, path: &Path) -> bool {
        car_platform::links::is_symlink(path)
    }
}

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("car-adv-d15b-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("the scratch home");
    folder
}

fn paths_of(home: &Path) -> car_config::Paths {
    let text = home.to_string_lossy().into_owned();
    car_config::Paths::new(
        Some(&text),
        &text,
        &|_| None,
        car_config::Os::here(false, Arc::new(Links)),
    )
    .expect("the home's paths")
}

// ------------------------------------------------------------------------------------------------ the local API

struct Counter(Mutex<u64>);

impl car_adv_store::state::seam::Tokens for Counter {
    fn hex(&self, count: usize) -> String {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *held += 1;
        format!("{:0>width$x}", *held, width = count * 2)
    }
}

/// Nothing of the machine.
struct NoEdges;

impl Edges for NoEdges {
    fn default_view(&self) -> Result<Value, Unavailable> {
        Err(Unavailable)
    }
    fn default_live_view(&self) -> Result<Value, Unavailable> {
        Err(Unavailable)
    }
    fn table_for(&self, _engine: Option<&str>) -> Result<Table, Unavailable> {
        Ok(Table::new())
    }
    fn checked_for(
        &self,
        _engine: Option<&str>,
    ) -> Result<std::collections::BTreeMap<Measurement, AutoResult>, Unavailable> {
        Ok(Default::default())
    }
    fn sending_points(&self) -> Vec<Point> {
        Vec::new()
    }
    fn hook_follow(&self, _armed: bool) {}
    fn power_tasks_follow(&self, _armed: bool) {}
    fn account_forget(&self) {}
    fn usage_touched(&self, _key: OptionKey) -> Vec<i64> {
        Vec::new()
    }
    fn usage_order_problem(
        &self,
        _values: &std::collections::BTreeMap<String, std::collections::BTreeMap<OptionKey, i64>>,
        _windows: &[i64],
    ) -> (Option<String>, Option<String>) {
        (None, None)
    }
    fn usage_previews(&self, _now: f64) -> Vec<(i64, Option<String>)> {
        Vec::new()
    }
    fn wording_problem(&self, _words: &Value) -> Option<String> {
        None
    }
    fn wording_limit(&self) -> i64 {
        0
    }
    fn wording_placeholders(&self) -> Vec<String> {
        Vec::new()
    }
}

/// A runtime over the shipped registry on `home`; every capability stands off.
fn runtime_on(home: &Path) -> Arc<Shared> {
    let maker: Arc<car_adv::capabilities::Maker> = Arc::new(|_, _| None::<Box<dyn Code>>);
    Shared::new(
        paths_of(home),
        Options {
            registry: Arc::new(registry::shipped(false).expect("the shipped registry")),
            clock: Arc::new(|| 1_800_000_000.0),
            policy: Arc::new(|| Ok(car_adv_policy::policy::none())),
            view: Some(Arc::new(|| Ok(Value::Object(Map::new())))),
            measured: Some(Arc::new(|| Ok(Table::new()))),
            live: None,
            catalogs: Catalogs::new(String::new(), Box::new(|| "en".to_owned())),
            edges: Box::new(NoEdges),
            maker,
            tokens: Arc::new(Counter(Mutex::new(0))),
            log: None,
            auto_check: None,
        },
    )
}

/// A store that answers nothing: no request of these tests reaches it with a token.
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

/// The module's `DEADLINE` read where a connection is set up - a read that panics for the first `failing`
/// connections, as a handler's `setup` that raised; the module's own names otherwise.
struct SetupPanics {
    seen: AtomicUsize,
    failing: usize,
}

impl api::Replaced for SetupPanics {
    fn deadline(&self) -> Option<f64> {
        if self.seen.fetch_add(1, Ordering::SeqCst) < self.failing {
            panic!("a request's setup");
        }
        None
    }
    fn client_of(&self, _address: &str) -> Option<String> {
        None
    }
    fn host_allowed(&self, _header: &str, _port: i64, _lan: bool) -> Option<Result<bool, ()>> {
        None
    }
    fn compare(&self, _given: &[u8], _token: &[u8]) -> Option<bool> {
        None
    }
}

/// One request to the local API on `port`: what came back before the connection ended.
fn ask(port: i64) -> Vec<u8> {
    let mut stream = TcpStream::connect(("127.0.0.1", u16::try_from(port).expect("a port")))
        .expect("the local API takes the connection");
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .expect("a read timeout");
    let _ = stream
        .write_all(format!("GET /status HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes());
    let mut got = Vec::new();
    let _ = stream.read_to_end(&mut got);
    got
}

#[test]
fn the_local_api_answers_after_every_one_of_its_threads_had_a_request_that_panicked() {
    let home = scratch("api");
    let shared = runtime_on(&home);
    let service = api::Service {
        runtime: Arc::new(car_adv::product::courier_runtime::SharedAdapter::new(
            shared,
        )),
        port: 0,
        lan: false,
        layer: Arc::new(NoLayer),
        backend: Arc::new(car_platform::credman::Memory::default()),
        clock: Arc::new(|| 1_800_000_000.0),
        page: Arc::new(|| Err(())),
        replaced: Some(Arc::new(SetupPanics {
            seen: AtomicUsize::new(0),
            failing: api::THREADS,
        })),
    };
    let mut running = api::start_on(service, [127, 0, 0, 1], 0).expect("the local API starts");
    for _ in 0..api::THREADS {
        // the connection is ended unanswered, as `shutdown_request` ends one whose handler raised
        assert_eq!(ask(running.port), b"");
    }
    let answered = ask(running.port);
    running.close();
    assert!(
        answered.starts_with(b"HTTP/1.0 "),
        "a request after {} panicked ones is answered, not refused for want of a slot: {:?}",
        api::THREADS,
        String::from_utf8_lossy(&answered)
    );
    let _ = std::fs::remove_dir_all(&home);
}

// ------------------------------------------------------------------------------------------- the headless follower

/// A session whose turn has completed at once; its way out (the restore's and the unsubscribe's calls, its exit)
/// panics where a test says.
struct Ending {
    calls_panic: bool,
    exit_panics: bool,
}

impl Channel for Ending {
    fn enter(&mut self) -> Result<(), SessionError> {
        Ok(())
    }
    fn submit(&mut self, _method: &str, _params: Option<Value>) -> Result<i64, SessionError> {
        if self.calls_panic {
            panic!("a session's call");
        }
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
    fn exit(&mut self) {
        if self.exit_panics {
            panic!("a session's exit");
        }
    }
}

fn run(restore: Option<&str>) -> Run {
    Run {
        key: Value::from("key-1"),
        capability: "d15b".into(),
        thread_id: Value::from("thread-1"),
        turn_id: Some(Value::from("turn-1")),
        seconds: 600.0,
        mode: headless::TURN,
        restore: restore.map(str::to_owned),
        app_running: None,
    }
}

/// The follower's end once its run is let go, or None where it is still held after twenty seconds.
fn ended(follower: &Follower) -> Option<Vec<headless::Ended>> {
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        if follower.live().is_none() {
            let ends = follower.drain("d15b");
            if !ends.is_empty() {
                return Some(ends);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

#[test]
fn a_headless_run_whose_session_panics_on_its_exit_is_let_go_and_told() {
    let follower = Follower::new(Arc::new(|| 0.0), 0.01);
    let started = follower.start(
        Box::new(Ending {
            calls_panic: false,
            exit_panics: true,
        }),
        run(None),
        &|| 0.0,
    );
    assert!(started.is_ok());
    let ends = ended(&follower).expect("the run is let go and its end told");
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0].end, RunEnd::Completed);
    assert_eq!(ends[0].model_restored, None);
    // one at a time, and the next may start
    assert!(
        follower
            .start(
                Box::new(Ending {
                    calls_panic: false,
                    exit_panics: false,
                }),
                run(None),
                &|| 0.0,
            )
            .is_ok()
    );
    assert!(ended(&follower).is_some());
}

#[test]
fn a_restore_that_panics_is_a_model_not_restored() {
    let follower = Follower::new(Arc::new(|| 0.0), 0.01);
    let started = follower.start(
        Box::new(Ending {
            calls_panic: true,
            exit_panics: false,
        }),
        run(Some("gpt-example")),
        &|| 0.0,
    );
    assert!(started.is_ok());
    let ends = ended(&follower).expect("the run is let go and its end told");
    assert_eq!(ends[0].end, RunEnd::Completed);
    // `_restore`'s `except Exception: return False`
    assert_eq!(ends[0].model_restored, Some(false));
}

// ------------------------------------------------------------------------------------------------- the self-check

struct Nothing;

impl car_codex::system::System for Nothing {
    fn env(&self, _name: &str) -> Option<String> {
        None
    }
    fn processes_named(
        &self,
        _names: &[&str],
        _families: &[&str],
    ) -> car_codex::errors::Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> car_codex::errors::Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> car_codex::errors::Result<Value> {
        Ok(Value::Null)
    }
    fn signer(&self, _path: &str) -> Result<String, Option<&'static str>> {
        Err(None)
    }
    fn own_pid(&self) -> i64 {
        1
    }
    fn monotonic(&self) -> f64 {
        0.0
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> car_codex::errors::Result<Vec<String>> {
        Ok(Vec::new())
    }
}

/// The probe's engine as a test stands in for it: its engine check panics, noting the Codex home it was handed.
struct CheckPanics(Rc<RefCell<Option<String>>>);

impl car_adv_codex::autocheck::Hands for CheckPanics {
    fn official(&self, _exe: &str) -> Option<bool> {
        Some(true)
    }
    fn compatible(&self, backend: &car_codex::transport::Backend) -> Result<Value, &'static str> {
        *self.0.borrow_mut() = Some(backend.codex_home.clone());
        panic!("the engine check's bug");
    }
    fn child(
        &self,
        _argv: &[String],
        _cwd: &Path,
        _env: &[(std::ffi::OsString, std::ffi::OsString)],
        _keep: bool,
    ) -> Result<Option<(bool, String)>, &'static str> {
        Ok(None)
    }
}

#[test]
fn a_self_check_whose_engine_check_panics_leaves_the_attempt_and_no_scratch_folder() {
    let home = scratch("autocheck");
    let paths = paths_of(&home);
    let handed = Rc::new(RefCell::new(None));
    let _standing = car_adv_codex::autocheck::stand_in(Rc::new(CheckPanics(Rc::clone(&handed))));
    let world = car_adv_codex::autocheck::World {
        system: Arc::new(Nothing),
        product_version: "0.0.0".into(),
    };
    let clock: car_adv_codex::autocheck::Clock = Arc::new(|| 1_800_000_000.0);
    let record = Value::Object(Map::new());
    // `run_once`: nothing raises out of it - a run with no answer leaves the attempt
    let done = car_adv_codex::autocheck::run_once(
        &world,
        &paths,
        "C:\\missing\\codex.exe",
        &record,
        &clock,
    );
    assert_eq!(done, Ok(()));
    let codex_home = handed
        .borrow()
        .clone()
        .expect("the engine check was reached");
    let folder = Path::new(&codex_home)
        .parent()
        .expect("the scratch folder")
        .to_path_buf();
    assert!(
        !folder.exists(),
        "the scratch folder is removed in the reference's `finally`: {}",
        folder.display()
    );
    let _ = std::fs::remove_dir_all(&home);
}
