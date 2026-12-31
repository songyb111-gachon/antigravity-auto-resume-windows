//! Seat ui5: car-watcher's own `App` over a test's scratch home (`app.new`, `app.refresh`, `app.engine`, `app.announce`,
//! `app.inbox`, `app.close`; seat ui6: `app.start_tray`, `app.notice_action`; seat covstd: `app.watcher_notice`), for tests/rustdiff/appproxy.py: the reference's `codex_auto_resume.app.App` under
//! `CODEX_AR_CORE=rust` asks these instead of deciding itself.
//!
//! What is the watcher's here is car-watcher's, unchanged: `App::new` (the first read, the clamp, the stamp), the World
//! steps `refresh_settings` and `engine` (the settings gate, the adoption, what an engine is handed), the announce App
//! binds into its engine maker (`_notifier(source)`'s), and the card inbox of its events. What is the test's comes in
//! with each request: the administrator's keys in force (the test's `_read_managed()`, which the reference asks every
//! tick; this host answers it), and whether an engine was handed. The harness's own engine maker builds a recorder (a
//! `TickEngine` that records `apply_policy`), so nothing of Codex is asked; the proxy then builds the test's engine as
//! the reference does. Nothing here opens a window, starts a program or raises a toast (the proxy's harness runs with a
//! `SystemRoot` that holds no PowerShell).
//!
//! Seat watchfix: `app.new {homes: N, store: true}` gives App's reloads N other homes (car-watcher's `Homes`, each
//! run's engine a recorder) and opens the state at the home's state folder once (`engine.store`, where Observe only and
//! the administrator's pause are written), and `app.refresh {engine, store, homes, refuse}` hands a reload that state,
//! those homes, and which of their
//! engines refuse (a panic in `apply_policy`, as a reference engine raises); the reply says `refused` and what each
//! home's engine was handed (`homes_applied`). Without those fields a refresh is ui5's, unchanged: no state, no homes.
//! Seat core5: `app.refresh {engine, store: true}` on an App made without `store` opens the state for that step alone
//! (the App proxy's refresh, whose test's engine holds the state at this home: test_managed ManagedWatcherTests).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use car_control::host::{Boot, Host, SystemHost};
use car_machine::json::{Map, Value};
use car_machine::localclock::{LocalClock, Tm};
use car_policy::settings::managed::Managed;
use car_policy::settings::os::Os;
use car_store::Store;
use car_store::open::{AdapterError, Windows};
use car_surface::seam::{NotRun, PowerShell};
use car_watcher::app::{App, EngineMaker, Start};
use car_watcher::dashboard::{OpenError, ValueError};
use car_watcher::events::Events;
use car_watcher::fail::{Fault, Res};
use car_watcher::homes::{HeldLock, HomeBackend, HomeRun, Homes};
use car_watcher::join::{Announce, Bound};
use car_watcher::surface::Press;
use car_watcher::watchloop::{Reload, TickEngine, World};

use crate::object;

/// This PC's host, but for the administrator's keys: those are the test's, handed in with every request.
struct AppHost {
    inner: SystemHost,
    managed: Mutex<Managed>,
}

impl Windows for AppHost {
    fn install_in_progress(&self) -> Option<bool> {
        self.inner.install_in_progress()
    }
    fn watcher_mutex(&self, state_dir: &Path) -> Result<Box<dyn std::any::Any>, AdapterError> {
        self.inner.watcher_mutex(state_dir)
    }
    fn links(&self) -> Arc<dyn car_store::session::Links> {
        self.inner.links()
    }
}

impl Host for AppHost {
    fn now(&self) -> f64 {
        self.inner.now()
    }
    fn os(&self) -> Arc<dyn Os + Send + Sync> {
        self.inner.os()
    }
    fn version(&self) -> String {
        self.inner.version()
    }
    fn codex_home(&self) -> String {
        self.inner.codex_home()
    }
    fn managed(&self) -> Managed {
        self.managed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    fn environ(&self, name: &str) -> Option<String> {
        self.inner.environ(name)
    }
    fn windows_languages(&self) -> Vec<String> {
        self.inner.windows_languages()
    }
    fn watcher_running(&self, state_dir: &Path) -> Option<bool> {
        self.inner.watcher_running(state_dir)
    }
    fn startup_value(&self) -> Option<String> {
        None
    }
    fn boot(&self) -> Boot {
        self.inner.boot()
    }
    fn compat_view(&self, state_dir: &Path, settings: &Map) -> Value {
        self.inner.compat_view(state_dir, settings)
    }
    fn state_access(&self, path: &Path) -> String {
        self.inner.state_access(path)
    }
    fn host_app(&self, pid: Option<u32>, started_by: Option<f64>) -> Value {
        self.inner.host_app(pid, started_by)
    }
    fn edition_name(&self) -> String {
        self.inner.edition_name()
    }
    fn superseded(&self) -> bool {
        self.inner.superseded()
    }
    fn installed(&self) -> bool {
        false
    }
    fn account_codex_home(&self) -> Option<String> {
        None
    }
    fn app_homes(&self) -> Vec<car_machine::json::Str> {
        Vec::new()
    }
    fn local_clock(&self) -> Box<dyn car_policy::classify::clock::LocalClock> {
        self.inner.local_clock()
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

type Calls = Rc<RefCell<Vec<Value>>>;
/// Each other home's engine: what it was handed, and whether it refuses.
type HomeCalls = Vec<(Calls, Rc<Cell<bool>>)>;

fn managed_value(managed: &Managed) -> Value {
    Value::Array(managed.codes().into_iter().map(Value::from).collect())
}

/// The engine App was handed: it records what `apply_policy` was given and does nothing else; one whose refusal is
/// set panics there instead, recording nothing.
struct Recorder(Calls, Rc<Cell<bool>>);

impl Recorder {
    fn new(calls: &Calls) -> Recorder {
        Recorder(Rc::clone(calls), Rc::default())
    }
}

/// Another home's lock and backend, which a reload never asks.
struct NoLock;

impl HeldLock for NoLock {
    fn identity(&self) -> Option<String> {
        None
    }
    fn held(&self) -> bool {
        true
    }
    fn exit(&mut self) {}
}

struct NoBackend;

impl HomeBackend for NoBackend {
    fn app_identity(&mut self) -> Res<Value> {
        Ok(Value::Null)
    }
}

impl car_watcher::waking::Sleeper for Recorder {
    fn after_sleep(&mut self, _since: f64, _slept: f64, _woke: f64) -> Res<()> {
        Ok(())
    }
}

impl car_watcher::afterwork::Activity for Recorder {
    fn activity(&mut self, _threads: &[String]) -> Res<Value> {
        Ok(Value::Null)
    }
    fn follow_option(&self) -> Option<Value> {
        None
    }
}

impl TickEngine for Recorder {
    fn tick(&mut self) -> Res<()> {
        Ok(())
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
        None
    }
    fn handed_waits(&self) -> Map {
        Map::new()
    }
    fn apply_policy(&mut self, values: &Value, managed: &Managed) {
        if self.1.get() {
            std::panic::panic_any("this home's engine refuses the policy");
        }
        self.0
            .borrow_mut()
            .push(Value::Array(vec![values.clone(), managed_value(managed)]));
    }
    fn set_retiring(&mut self, _retiring: bool) {}
    fn latest_failures(&mut self, _since: f64) -> Res<Vec<Value>> {
        Ok(Vec::new())
    }
}

/// The maker App builds its engine with: each build recorded (the values and keys it was handed), a recorder made.
struct Maker {
    made: Calls,
    applied: Calls,
    announce: Rc<RefCell<Option<Announce>>>,
}

impl EngineMaker for Maker {
    fn bind(&mut self, bound: Bound) {
        *self.announce.borrow_mut() = Some(bound.announce);
    }
    fn engine(
        &mut self,
        _store: &Rc<Store>,
        values: &Map,
        managed: &Managed,
        _plug: Arc<car_policy::plug::Guarded>,
    ) -> Res<Box<dyn TickEngine>> {
        self.made.borrow_mut().push(Value::Array(vec![
            Value::Object(values.clone()),
            managed_value(managed),
        ]));
        Ok(Box::new(Recorder::new(&self.applied)))
    }
}

/// The toast's PowerShell as the test has it (seat ui6): `available` is the test's `pwsh.executable() is not None`;
/// every run is recorded, answered 0 (the exit code the test's own stub answers), and handed back for the proxy to
/// make on the test's `pwsh.run`.
struct ToastShell {
    available: bool,
    runs: Mutex<Vec<Value>>,
}

impl ToastShell {
    fn runs(&self) -> Value {
        Value::Array(std::mem::take(
            &mut *self.runs.lock().unwrap_or_else(PoisonError::into_inner),
        ))
    }
    fn count(&self) -> usize {
        self.runs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

impl PowerShell for ToastShell {
    fn available(&self) -> bool {
        self.available
    }
    fn run(&self, script: &str, values: &[(&str, &str)], timeout: Duration) -> Result<i32, NotRun> {
        let mut named = Map::new();
        for (name, value) in values {
            named.insert((*name).into(), Value::from(*value));
        }
        self.runs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Value::Array(vec![
                Value::from(script),
                Value::Object(named),
                Value::Float(timeout.as_secs_f64()),
            ]));
        Ok(0)
    }
}

/// `notify._local_time` as the test has it (seat ui6): for each moment the proxy asked it about, the hour and minute
/// it said; every other moment, and every other field, this PC's clock (car-platform's Crt).
struct TestClock(Vec<(f64, i64, i64)>);

impl TestClock {
    fn of(times: Option<&Value>) -> Option<Arc<dyn LocalClock + Send + Sync>> {
        let Some(Value::Array(times)) = times else {
            return None;
        };
        let mut said = Vec::new();
        for each in times {
            let Value::Array(pair) = each else { continue };
            let (Some(when), Some(Value::Str(text))) = (pair.first(), pair.get(1)) else {
                continue;
            };
            let when = match when {
                Value::Float(x) => *x,
                Value::Int(int) => int.as_i64().map_or(f64::NAN, |whole| whole as f64),
                _ => continue,
            };
            let digits: String = text
                .as_str()
                .unwrap_or_default()
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == ':')
                .collect();
            if let Some((hour, minute)) = digits.split_once(':')
                && let (Ok(hour), Ok(minute)) = (hour.parse(), minute.parse())
            {
                said.push((when, hour, minute));
            }
        }
        Some(Arc::new(TestClock(said)))
    }
}

impl LocalClock for TestClock {
    fn localtime(&self, seconds: f64) -> car_machine::pyval::Py<Tm> {
        let mut tm = car_platform::localclock::Crt.localtime(seconds)?;
        if let Some((_, hour, minute)) = self.0.iter().find(|(when, _, _)| *when == seconds) {
            tm.hour = *hour;
            tm.min = *minute;
        }
        Ok(tm)
    }
    fn mktime(
        &self,
        year: i64,
        mon: i64,
        mday: i64,
        hour: i64,
        min: i64,
        sec: i64,
    ) -> car_machine::pyval::Py<f64> {
        car_platform::localclock::Crt.mktime(year, mon, mday, hour, min, sec)
    }
}

struct Held {
    app: App,
    host: Arc<AppHost>,
    events: Arc<Events>,
    made: Calls,
    applied: Calls,
    announce: Rc<RefCell<Option<Announce>>>,
    woken: Arc<AtomicUsize>,
    /// The other homes a reload hands the policy to, and each one's engine's calls and refusal.
    homes: Homes,
    home_calls: HomeCalls,
    store: Option<Store>,
}

thread_local! {
    static APPS: RefCell<HashMap<i64, Held>> = RefCell::new(HashMap::new());
}

fn text(request: &Map, name: &str) -> Option<String> {
    match request.get(name) {
        Some(Value::Str(found)) => found.as_str().map(str::to_owned),
        _ => None,
    }
}

fn raised(class: &str) -> Value {
    object([("raised", Value::from(class))])
}

fn drain(calls: &Calls) -> Value {
    Value::Array(std::mem::take(&mut *calls.borrow_mut()))
}

/// What the proxy reads back after every call: the settings in force and stored, whether a good read was had, the
/// events App queued for its host (oldest first), and how often the card inbox's wake was called.
fn state(held: &Held) -> Map {
    let (settings, stored) = held.app.harness_settings();
    let mut events = Vec::new();
    while let Some(event) = held.events.next(Duration::ZERO) {
        events.push(event);
    }
    let mut map = Map::new();
    map.insert("settings".into(), Value::Object(settings.clone()));
    map.insert("stored".into(), Value::Object(stored.clone()));
    map.insert("good".into(), Value::Bool(World::settings_good(&held.app)));
    map.insert("managed".into(), managed_value(&World::managed(&held.app)));
    map.insert("events".into(), Value::Array(events));
    map.insert(
        "woken".into(),
        Value::from(held.woken.swap(0, Ordering::SeqCst) as i64),
    );
    map.insert("made".into(), drain(&held.made));
    map.insert("applied".into(), drain(&held.applied));
    if !held.home_calls.is_empty() {
        let each = held.home_calls.iter().map(|(calls, _)| drain(calls));
        map.insert("homes_applied".into(), Value::Array(each.collect()));
    }
    map
}

/// `app.new {homes: N}`: N other homes (at most three), each run's engine a recorder.
fn other_homes(request: &Map) -> (Homes, HomeCalls) {
    let count = match request.get("homes") {
        Some(Value::Int(number)) => number.as_i64().unwrap_or(0).clamp(0, 3),
        _ => 0,
    };
    let mut homes = Homes::default();
    let mut calls = Vec::new();
    for index in 0..count {
        let recorder = Recorder(Rc::default(), Rc::default());
        calls.push((Rc::clone(&recorder.0), Rc::clone(&recorder.1)));
        homes.runs.push(HomeRun {
            key: format!("home-{index}"),
            path: format!("home-{index}"),
            alias: Value::Null,
            lock: Rc::new(RefCell::new(Box::new(NoLock))),
            backend: Box::new(NoBackend),
            engine: Box::new(recorder),
            retiring: false,
            other_home: false,
            asked_at: f64::NEG_INFINITY,
        });
    }
    (homes, calls)
}

fn open(request: &Map) -> Result<Held, String> {
    let home = text(request, "home").ok_or("home is required")?;
    let root = text(request, "project_root").unwrap_or_default();
    let mut paths = car_watcher::app::paths(Some(&home), &root).map_err(str::to_owned)?;
    // The reference's App with enable_logging=False writes no log: App's own is kept out of the test's home.
    if let Some(log) = text(request, "log_file") {
        paths.log_file = log;
    }
    let host = Arc::new(AppHost {
        inner: SystemHost::new(&root),
        managed: Mutex::new(crate::bridge::managed_of(request.get("managed"))),
    });
    let events = Arc::new(Events::new());
    let made: Calls = Rc::default();
    let applied: Calls = Rc::default();
    let announce = Rc::new(RefCell::new(None));
    let (homes, home_calls) = other_homes(request);
    let app = App::new(Start {
        paths,
        project_root: root,
        codex_home: text(request, "codex_home").unwrap_or_default(),
        plug: Arc::new(car_policy::plug::Guarded::null()),
        host: Arc::clone(&host) as Arc<dyn Host>,
        events: Arc::clone(&events),
        maker: Box::new(Maker {
            made: Rc::clone(&made),
            applied: Rc::clone(&applied),
            announce: Rc::clone(&announce),
        }),
        popup: car_watcher::surface::new_popup(),
    });
    // `engine.store` (`app.new {store: true}`): opened once, as the engine the reference builds holds its own.
    let store = if matches!(request.get("store"), Some(Value::Bool(true))) {
        let options = car_store::Options::new(Arc::new(car_watcher::app::Probe));
        let opened = Store::open_with(Path::new(&app.paths.state_dir), options);
        Some(opened.map_err(|error| Fault::from(error).class().to_owned())?)
    } else {
        None
    };
    Ok(Held {
        app,
        host,
        events,
        made,
        applied,
        announce,
        woken: Arc::new(AtomicUsize::new(0)),
        homes,
        home_calls,
        store,
    })
}

fn failed(failure: &Fault) -> Value {
    raised(failure.class())
}

/// One call on an App already made.
fn step(call: &str, held: &mut Held, request: &Map) -> Value {
    if request.contains_key("managed") {
        *held
            .host
            .managed
            .lock()
            .unwrap_or_else(PoisonError::into_inner) =
            crate::bridge::managed_of(request.get("managed"));
    }
    // Seat core5: what the test assigned of App's `settings` / `_stored` since the last answer (the App proxy sends
    // only those it changed), taken before the step as the reference's attributes are.
    if let Some(Value::Object(assigned)) = request.get("assigned") {
        let map = |name: &str| match assigned.get(name) {
            Some(Value::Object(values)) => Some(values.clone()),
            _ => None,
        };
        held.app
            .harness_assign_settings(map("settings"), map("stored"));
    }
    let mut answer = Map::new();
    match call {
        "app.refresh" => {
            if matches!(request.get("engine"), Some(Value::Bool(true))) {
                let refused: Vec<i64> = match request.get("refuse") {
                    Some(Value::Array(items)) => items
                        .iter()
                        .filter_map(|item| match item {
                            Value::Int(number) => number.as_i64(),
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                for (index, (_, refuse)) in held.home_calls.iter().enumerate() {
                    refuse.set(refused.contains(&(index as i64)));
                }
                let wants_store = matches!(request.get("store"), Some(Value::Bool(true)));
                // Seat core5: an App made without `store` (the App proxy's) whose test handed an engine holding the
                // state at this home's state folder: that state opened for this one step, as the reference writes
                // Observe only and the administrator's pause through `engine.store` - and closed after it, so a
                // test's folder is never held past the call. One that cannot be opened writes nothing, as the
                // reference's `_record_failure` keeps the step going.
                let step_store = if wants_store && held.store.is_none() {
                    let options = car_store::Options::new(Arc::new(car_watcher::app::Probe));
                    Store::open_with(Path::new(&held.app.paths.state_dir), options).ok()
                } else {
                    None
                };
                let store = held
                    .store
                    .as_ref()
                    .or(step_store.as_ref())
                    .filter(|_| wants_store);
                let with_homes = matches!(request.get("homes"), Some(Value::Bool(true)));
                let mut engine: Box<dyn TickEngine> = Box::new(Recorder::new(&held.applied));
                let (app, homes) = (&mut held.app, &mut held.homes);
                let reload = Reload {
                    engine: &mut *engine,
                    store,
                    homes: with_homes.then_some(homes),
                };
                // A refusal ends the reload as the reference's raise ends `refresh_settings` (the loop records it).
                let ended = catch_unwind(AssertUnwindSafe(|| {
                    World::refresh_settings(app, Some(reload));
                }));
                answer.insert("refused".into(), Value::Bool(ended.is_err()));
            } else {
                World::refresh_settings(&mut held.app, None);
            }
        }
        "app.engine" => {
            let state_dir = held.app.paths.state_dir.clone();
            let options = car_store::Options::new(Arc::new(car_watcher::app::Probe));
            match Store::open_with(Path::new(&state_dir), options) {
                Ok(store) => {
                    let store = Rc::new(store);
                    // The watcher holds its home's lock from its start, and its engine asks for it (v0.6.29).
                    let _ = World::enter_home_lock(&mut held.app);
                    match World::engine(&mut held.app, &store) {
                        Ok(_engine) => {
                            answer.insert("built".into(), Value::Bool(true));
                        }
                        Err(failure) => {
                            answer.insert("built".into(), Value::Bool(false));
                            answer.insert("raised".into(), Value::from(failure.class()));
                        }
                    }
                }
                Err(error) => {
                    answer.insert("built".into(), Value::Bool(false));
                    answer.insert("raised".into(), Value::from(Fault::from(error).class()));
                }
            }
        }
        "app.announce" => {
            let Some(announce) = held.announce.borrow().clone() else {
                return raised("no_announce");
            };
            let event = text(request, "event").unwrap_or_default();
            let detail = match request.get("detail") {
                Some(Value::Object(map)) => map.clone(),
                _ => Map::new(),
            };
            let identity = request.get("identity").cloned().unwrap_or(Value::Null);
            // Seat ui6: the test's presence and PowerShell in place of this PC's for this one announce.
            let toasts = stand_in(request);
            let result = catch_unwind(AssertUnwindSafe(|| {
                announce(&event, &detail, &|| identity.clone())
            }));
            car_watcher::notices::stand_in(None);
            answer.insert("runs".into(), toasts.runs());
            match result {
                Ok(Ok(shown)) => {
                    answer.insert("shown".into(), Value::Bool(shown));
                }
                Ok(Err(failure)) => return failed(&failure),
                Err(_) => return raised("panic"),
            }
        }
        "app.start_tray" => {
            // Seat ui6: World::start_tray as the loop calls it; the host's answer to its `surfaces` event is the
            // test's (asked back on the pipe from a thread of this step while start_tray waits for `tray_started`).
            let events = Arc::clone(&held.events);
            let stop = Arc::new(AtomicBool::new(false));
            let stopping = Arc::clone(&stop);
            let host = std::thread::spawn(move || {
                let mut seen = Vec::new();
                while !stopping.load(Ordering::SeqCst) {
                    let Some(event) = events.next(Duration::from_millis(20)) else {
                        continue;
                    };
                    let surfaces = matches!(&event, Value::Object(map)
                        if map.get("kind") == Some(&Value::from("surfaces")));
                    seen.push(event.clone());
                    if surfaces {
                        let started = crate::engine::ask("surfaces", vec![event]);
                        events.tray_started(matches!(started, Ok(Value::Bool(true))));
                        break;
                    }
                }
                seen
            });
            let started = World::start_tray(&mut held.app);
            stop.store(true, Ordering::SeqCst);
            let seen = host.join().unwrap_or_default();
            answer.insert("started".into(), Value::Bool(started));
            answer.insert("seen".into(), Value::Array(seen));
        }
        "app.notice_action" => {
            // Seat ui6: car-watcher's card press (surface::activate_with) with this App's events and paths; the log,
            // the Dashboard's and the chat's openers are the test's (its log lines handed back, the openers asked
            // back), and the presence, toast and clock of a notice the press announces are the test's, as at
            // app.announce.
            let uri = request.get("uri").cloned().unwrap_or(Value::Null);
            let toasts = stand_in(request);
            let lines = RefCell::new(Vec::new());
            let opener = |name: &str, home: &Path, what: &str| -> Result<bool, OpenError> {
                let asked = crate::engine::ask(
                    name,
                    vec![
                        Value::from(home.to_string_lossy().as_ref()),
                        Value::from(what),
                    ],
                );
                match asked {
                    Ok(Value::Bool(done)) => Ok(done),
                    Ok(other) => Ok(car_machine::pyval::truthy(&other)),
                    Err("ValueError") => Err(OpenError::Value(ValueError("asked back"))),
                    Err(class) => Err(OpenError::Os(class)),
                }
            };
            let control = car_control::Control::new(
                held.app.paths.clone(),
                Arc::clone(&held.host) as Arc<dyn Host>,
                Arc::new(car_policy::plug::Guarded::null()),
            );
            let paths = held.app.paths.clone();
            let result = {
                let log = |line: &str| lines.borrow_mut().push(Value::from(line));
                let open_dashboard = |home: &Path, page: &str| opener("open_dashboard", home, page);
                let open_chat = |home: &Path, thread: &str| opener("open_chat", home, thread);
                let press = Press {
                    log: &log,
                    events: &held.events,
                    open_dashboard: &open_dashboard,
                    open_chat: &open_chat,
                };
                catch_unwind(AssertUnwindSafe(|| {
                    car_watcher::surface::activate_with(&press, &control, &paths, &uri)
                }))
            };
            car_watcher::notices::stand_in(None);
            answer.insert("runs".into(), toasts.runs());
            answer.insert("lines".into(), Value::Array(lines.take()));
            match result {
                Ok(word) => {
                    answer.insert("result".into(), Value::from(word.as_str()));
                }
                Err(_) => return raised("panic"),
            }
        }
        "app.watcher_notice" => {
            // Seat covstd: a notice about the watcher itself. `via` "show" is `_show_watcher_notice(event, detail,
            // final)` (what the queue runs for each; its bool), "final" is `_watcher_notice(..., final=True)` (raised
            // at once), "queue" is `_watcher_notice(...)` on the watcher's own queue, waited for up to `wait` seconds
            // until a toast ran. The presence, toast and clock are the test's, as at app.announce.
            let event = text(request, "event").unwrap_or_default();
            let detail = match request.get("detail") {
                Some(Value::Object(map)) => map.clone(),
                _ => Map::new(),
            };
            let last = matches!(request.get("final"), Some(Value::Bool(true)));
            let via = text(request, "via").unwrap_or_default();
            let wait = match request.get("wait") {
                Some(Value::Int(seconds)) => seconds.as_i64().unwrap_or(0),
                _ => 0,
            };
            let toasts = stand_in(request);
            let result = catch_unwind(AssertUnwindSafe(|| match via.as_str() {
                "final" => World::watcher_notice(&held.app, &event, detail.clone(), true)
                    .map(|()| Value::Null),
                "queue" => {
                    let queued = World::watcher_notice(&held.app, &event, detail.clone(), false);
                    let until = std::time::Instant::now()
                        + Duration::from_secs(u64::try_from(wait).unwrap_or(0));
                    while toasts.count() == 0 && std::time::Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    queued.map(|()| Value::Null)
                }
                _ => held
                    .app
                    .harness_show_watcher_notice(&event, &detail, last)
                    .map(Value::Bool),
            }));
            car_watcher::notices::stand_in(None);
            answer.insert("runs".into(), toasts.runs());
            match result {
                Ok(Ok(shown)) => {
                    answer.insert("shown".into(), shown);
                }
                Ok(Err(failure)) => {
                    answer.insert("failed".into(), Value::from(failure.class()));
                }
                Err(_) => return raised("panic"),
            }
        }
        "app.inbox" => {
            let inbox = held.events.inbox();
            match text(request, "op").as_deref() {
                Some("attach") => {
                    let woken = Arc::clone(&held.woken);
                    inbox.attach(Arc::new(move || {
                        woken.fetch_add(1, Ordering::SeqCst);
                        true
                    }));
                }
                Some("take") => {
                    let taken = inbox
                        .take()
                        .iter()
                        .map(|notice| notice.to_value())
                        .collect();
                    answer.insert("notices".into(), Value::Array(taken));
                }
                Some("detach") => {
                    let left = inbox
                        .detach()
                        .iter()
                        .map(|notice| notice.to_value())
                        .collect();
                    answer.insert("notices".into(), Value::Array(left));
                }
                _ => {}
            }
            answer.insert("attached".into(), Value::Bool(inbox.attached()));
        }
        _ => return raised("not_ported"),
    }
    let mut map = state(held);
    // Events a step's own thread took off the queue (app.start_tray's `surfaces`, and any before it) come first.
    let array = |value: Value| value.into_array().ok();
    if let Some(mut seen) = answer.shift_remove("seen").and_then(array) {
        if let Some(later) = map.shift_remove("events").and_then(array) {
            seen.extend(later);
        }
        map.insert("events".into(), Value::Array(seen));
    }
    map.extend(answer);
    Value::Object(map)
}

/// Seat ui6: the test's presence, PowerShell and clock in place of this PC's (car-watcher notices.rs StandIn) until
/// `stand_in(None)`; the PowerShell's runs are handed back with the reply.
fn stand_in(request: &Map) -> Arc<ToastShell> {
    let toasts = Arc::new(ToastShell {
        available: matches!(request.get("powershell"), Some(Value::Bool(true))),
        runs: Mutex::new(Vec::new()),
    });
    let presence = request.get("presence").cloned().unwrap_or(Value::Null);
    car_watcher::notices::stand_in(Some(car_watcher::notices::StandIn {
        presence: Arc::new(move || Ok(presence.clone())),
        powershell: Arc::clone(&toasts) as Arc<dyn PowerShell + Send + Sync>,
        clock: TestClock::of(request.get("times")),
    }));
    toasts
}

/// `app.new`, `app.close` and the steps between: the reply's value.
pub fn answer(call: &str, request: &Map) -> Value {
    let id = match request.get("session") {
        Some(Value::Int(number)) => number.as_i64().unwrap_or(0),
        _ => 0,
    };
    match call {
        "app.new" => match catch_unwind(AssertUnwindSafe(|| open(request))) {
            Ok(Ok(held)) => {
                let reply = Value::Object(state(&held));
                APPS.with(|apps| apps.borrow_mut().insert(id, held));
                reply
            }
            Ok(Err(why)) => raised(&why),
            Err(_) => raised("panic"),
        },
        "app.close" => {
            APPS.with(|apps| apps.borrow_mut().remove(&id));
            Value::Null
        }
        _ => APPS.with(|apps| {
            let mut apps = apps.borrow_mut();
            let Some(held) = apps.get_mut(&id) else {
                return raised("no_session");
            };
            // D15: a panic is caught at the boundary, and said.
            catch_unwind(AssertUnwindSafe(|| step(call, held, request)))
                .unwrap_or_else(|_| raised("panic"))
        }),
    }
}
