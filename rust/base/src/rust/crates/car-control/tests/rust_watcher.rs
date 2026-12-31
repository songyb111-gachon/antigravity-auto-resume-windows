//! In a Rust installation the watcher is its host, `app\bin\CodexAutoResume.exe --home <home> run`: the Dashboard's
//! Start watcher (and the MCP tool) and the start with Codex start it, and the Dashboard's Start at sign-in writes the
//! value `setup` writes (seat instfix, review install2 B2 and S2). Where neither the host nor a Python watcher is
//! there, the reference's refusals stand, in its order.
//!
//! A host over a scratch folder: launches are recorded (and end at once, as a watcher that exits does), the sign-in
//! value is written to car-platform's registry stand-in by the real writer, and nothing of this machine's installation,
//! Codex home or registry is asked.
//!
//! Seat cxstart (the first beta's live acceptance, finding 1): where Codex's job would end what its plugin starts, the
//! start with Codex hands a plug's route the command line it builds. On a Rust installation that line is the host's,
//! as the sign-in value names it - v0.6.26's pythonw.exe line has no pythonw.exe there and every start said
//! `failed: StartupError` - and a Rust installation counts as installed by its host and runtime.json.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use car_control::Control;
use car_control::host::{Boot, Host, Launched, Probe, Raised, SystemHost};
use car_machine::json::{Map, Str, Value};
use car_platform::registry::FakeRegistry;
use car_policy::plug::{Answer, Guarded, Hook, Plug, StartRoute};
use car_policy::settings::managed::Managed;
use car_policy::settings::os::Os;
use car_store::open::{AdapterError, Windows};

struct Scratch {
    inner: SystemHost,
    codex: String,
    launched: Mutex<Vec<(Vec<String>, PathBuf, u32)>>,
    registry: Mutex<FakeRegistry>,
    /// What `windows.process_context()` answers; Null refuses, as the trait's default does.
    context: Value,
    /// What `startup.python_launcher()` answers; None is the core's own answer (no pythonw.exe beside it).
    pythonw: Option<PathBuf>,
    launcher_asked: Mutex<u32>,
}

struct Ended;

impl Launched for Ended {
    fn pid(&self) -> u32 {
        4242
    }
    fn poll(&mut self) -> Option<i64> {
        Some(0)
    }
}

impl Windows for Scratch {
    fn install_in_progress(&self) -> Option<bool> {
        Some(false)
    }
    fn watcher_mutex(&self, state_dir: &Path) -> Result<Box<dyn std::any::Any>, AdapterError> {
        self.inner.watcher_mutex(state_dir)
    }
    fn links(&self) -> Arc<dyn car_store::session::Links> {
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
        "0.6.27-alpha".into()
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
    fn environ(&self, _name: &str) -> Option<String> {
        None
    }
    fn windows_languages(&self) -> Vec<String> {
        Vec::new()
    }
    fn watcher_running(&self, _state_dir: &Path) -> Option<bool> {
        Some(false)
    }
    fn startup_value(&self) -> Option<String> {
        self.startup_read().ok().flatten()
    }
    fn boot(&self) -> Boot {
        Boot::default()
    }
    fn compat_view(&self, _state_dir: &Path, _settings: &Map) -> Value {
        Value::Null
    }
    fn state_access(&self, _path: &Path) -> String {
        "owner_only".into()
    }
    fn host_app(&self, _pid: Option<u32>, _started_by: Option<f64>) -> Value {
        Value::Null
    }
    fn edition_name(&self) -> String {
        "standard".into()
    }
    fn superseded(&self) -> bool {
        false
    }
    fn installed(&self) -> bool {
        true
    }
    fn account_codex_home(&self) -> Option<String> {
        None
    }
    fn app_homes(&self) -> Vec<car_machine::json::Str> {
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
    fn startup_read(&self) -> Result<Option<String>, Raised> {
        car_platform::startup::current_value(&*self.registry.lock().unwrap())
            .map_err(|error| Raised::new("StartupError", error.0))
    }
    fn startup_install(&self, command: &str) -> Result<bool, Raised> {
        car_platform::startup::install(&*self.registry.lock().unwrap(), command)
            .map_err(|error| Raised::new("StartupError", error.0))
    }
    fn startup_uninstall(&self) -> Result<bool, Raised> {
        car_platform::startup::uninstall(&*self.registry.lock().unwrap())
            .map_err(|error| Raised::new("StartupError", error.0))
    }
    fn python_launcher(&self) -> Result<PathBuf, Raised> {
        *self.launcher_asked.lock().unwrap() += 1;
        match &self.pythonw {
            Some(found) => Ok(found.clone()),
            // The core's own answer: no pythonw.exe beside it.
            None => self.inner.python_launcher(),
        }
    }
    fn process_context(&self) -> Result<Value, Raised> {
        match &self.context {
            Value::Null => Err(Raised::refused("windows.process_context")),
            context => Ok(context.clone()),
        }
    }
    fn launch(&self, argv: &[String], cwd: &Path, flags: u32) -> Result<Box<dyn Launched>, Raised> {
        self.launched
            .lock()
            .unwrap()
            .push((argv.to_vec(), cwd.to_path_buf(), flags));
        Ok(Box::new(Ended))
    }
}

struct Made {
    folder: PathBuf,
    host: Arc<Scratch>,
    control: Control,
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A scratch installation: `rust` lays the host at app\bin; `launcher` leaves a Python version's watcher-launcher.py.
fn made(name: &str, rust: bool, launcher: bool) -> Made {
    made_with(
        name,
        Shape {
            rust,
            launcher,
            runtime: false,
            pythonw: None,
            context: Value::Null,
        },
        Guarded::null(),
    )
}

/// What a scratch installation holds and what its host answers.
struct Shape {
    /// The host at app\bin\CodexAutoResume.exe.
    rust: bool,
    /// A watcher-launcher.py (a Python version's, or one v0.6.26 left beside the host).
    launcher: bool,
    /// The runtime.json `setup` writes.
    runtime: bool,
    /// What python_launcher answers (None: the core's own refusal).
    pythonw: Option<PathBuf>,
    /// What process_context answers.
    context: Value,
}

fn made_with(name: &str, shape: Shape, plug: Guarded) -> Made {
    let Shape {
        rust,
        launcher,
        runtime,
        pythonw,
        context,
    } = shape;
    let folder =
        std::env::temp_dir().join(format!("car-v0627-instfix-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let home = folder.join("home");
    std::fs::create_dir_all(home.join("config")).unwrap();
    std::fs::create_dir_all(folder.join("codex")).unwrap();
    if rust {
        std::fs::create_dir_all(home.join("app").join("bin")).unwrap();
        std::fs::write(
            home.join("app").join("bin").join(car_config::names::HOST),
            b"host",
        )
        .unwrap();
    }
    if launcher {
        std::fs::write(home.join("watcher-launcher.py"), b"# left by v0.6.26\n").unwrap();
    }
    if runtime {
        std::fs::write(home.join("runtime.json"), b"{}\r\n").unwrap();
    }
    let text = home.to_string_lossy().into_owned();
    let no_env = |_: &str| None;
    let os = car_config::Os::here(false, Arc::new(Probe));
    let paths = car_config::Paths::new(Some(&text), &text, &no_env, os).expect("scratch paths");
    let host = Arc::new(Scratch {
        inner: SystemHost::new(&text),
        codex: folder.join("codex").to_string_lossy().into_owned(),
        launched: Mutex::new(Vec::new()),
        registry: Mutex::new(FakeRegistry::new()),
        context,
        pythonw,
        launcher_asked: Mutex::new(0),
    });
    let control = Control::new(paths, host.clone(), Arc::new(plug));
    Made {
        folder,
        host,
        control,
    }
}

/// The host's start as v0.6.26 makes its watcher's: from the resolved home (`Path(home).resolve()`, the control's
/// paths), not the folder as the test spelled it - a runner's TEMP is an 8.3 name (`RUNNER~1`).
fn the_host_start(made: &Made) -> Vec<String> {
    let home = made.control.paths.home.clone();
    vec![
        Path::new(&home)
            .join("app")
            .join("bin")
            .join(car_config::names::HOST)
            .to_string_lossy()
            .into_owned(),
        "--home".into(),
        home,
        "run".into(),
    ]
}

fn json(value: &Value) -> String {
    car_machine::json::to_string(value, &car_machine::json::Options::wire()).unwrap()
}

#[test]
fn start_watcher_starts_the_host_of_a_rust_installation() {
    for launcher in [false, true] {
        let made = made(&format!("start-{launcher}"), true, launcher);
        let answer = made.control.start_watcher().expect("started");
        // What v0.6.26 answers for a watcher that ended before it took the mutex.
        assert_eq!(
            json(&answer),
            "{\"confirmed\": false, \"state\": \"exited\", \"reason\": \"exited\", \"started\": true}"
        );
        let launched = made.host.launched.lock().unwrap().clone();
        assert_eq!(launched.len(), 1, "one start");
        assert_eq!(launched[0].0, the_host_start(&made));
        // v0.6.26's Popen(cwd=str(self.paths.home)): the resolved home.
        assert_eq!(launched[0].1, PathBuf::from(&made.control.paths.home));
        assert_eq!(launched[0].2, car_control::lifecycle::DETACHED);
    }
}

#[test]
fn the_start_with_codex_starts_the_host_of_a_rust_installation() {
    let made = made("codex", true, false);
    let started = made
        .control
        .launch_watcher(car_platform::spawn::CREATE_BREAKAWAY_FROM_JOB, true)
        .expect("not refused")
        .expect("started");
    assert_eq!(started.pid(), 4242);
    let launched = made.host.launched.lock().unwrap().clone();
    assert_eq!(launched[0].0, the_host_start(&made));
    assert_eq!(
        launched[0].2,
        car_control::lifecycle::DETACHED | car_platform::spawn::CREATE_BREAKAWAY_FROM_JOB
    );
}

#[test]
fn start_at_sign_in_writes_the_value_setup_writes() {
    for launcher in [false, true] {
        let made = made(&format!("sign-in-{launcher}"), true, launcher);
        assert!(!made.control.startup_enabled());
        assert!(made.control.set_startup_enabled(true).expect("written"));
        let home = made.control.paths.home.clone();
        let value = car_platform::startup::current_value(&*made.host.registry.lock().unwrap())
            .unwrap()
            .expect("a Run value");
        // startup.command_line's `Path(...).resolve()`: the resolved home's host, as the --home after it.
        let host = Path::new(&home)
            .join("app")
            .join("bin")
            .join(car_config::names::HOST);
        assert_eq!(
            value,
            format!("\"{}\" \"--home\" \"{home}\" \"run\"", host.display())
        );
        assert_eq!(value, car_platform::startup::host_command(&home));
        // Off removes this installation's own value, as the reference does.
        assert!(!made.control.set_startup_enabled(false).expect("removed"));
        assert_eq!(
            car_platform::startup::current_value(&*made.host.registry.lock().unwrap()).unwrap(),
            None
        );
    }
}

#[test]
fn with_no_watcher_at_all_the_refusals_are_the_references() {
    let made = made("none", false, false);
    let refused = made.control.start_watcher().unwrap_err();
    assert_eq!(
        refused,
        car_control::error::Failure::Control(car_control::error::ControlError::new(
            "the watcher is not installed here",
            "not_installed"
        ))
    );
    assert!(made.control.launch_watcher(0, true).is_err());
    assert!(made.host.launched.lock().unwrap().is_empty());
    // A Python version's launcher with no host and no pythonw.exe beside the core: python_launcher's sentence.
    let made = self::made("launcher-only", false, true);
    let refused = format!("{:?}", made.control.start_watcher().unwrap_err());
    assert!(refused.contains("no pythonw.exe beside"), "{refused}");
    assert!(refused.contains("not_installed"), "{refused}");
    assert!(made.host.launched.lock().unwrap().is_empty());
}

/// Codex's MCP server as every line of the acceptance's codex-start.log read it: in a job that kills on close, no leaving.
fn kill_on_close() -> Value {
    let mut context = Map::new();
    for (key, value) in [
        ("in_job", true),
        ("kill_on_close", true),
        ("breakaway_ok", false),
        ("silent_breakaway_ok", false),
        ("packaged", false),
    ] {
        context.insert(Str::from(key), Value::Bool(value));
    }
    Value::Object(context)
}

/// A process in no job at all: core launches the watcher itself.
fn no_job() -> Value {
    let mut context = Map::new();
    for key in [
        "in_job",
        "kill_on_close",
        "breakaway_ok",
        "silent_breakaway_ok",
        "packaged",
    ] {
        context.insert(Str::from(key), Value::Bool(false));
    }
    Value::Object(context)
}

/// The advanced edition's armed start_with_codex, as core meets it: a plug that names a route at P9. The route records
/// each command line it is handed and answers WMI's pid 4242; what core made of it is recorded too.
struct RoutePlug {
    commands: Arc<Mutex<Vec<Vec<String>>>>,
    told: Arc<Mutex<Vec<String>>>,
}

struct Recording {
    commands: Arc<Mutex<Vec<Vec<String>>>>,
    told: Arc<Mutex<Vec<String>>>,
}

impl StartRoute for Recording {
    fn start(&self, command: &[String]) -> Value {
        self.commands.lock().unwrap().push(command.to_vec());
        let mut answer = Map::new();
        answer.insert(Str::from("pid"), Value::from(4242));
        Value::Object(answer)
    }
    fn told(&self, word: &str) {
        self.told.lock().unwrap().push(word.to_owned());
    }
}

impl Plug for RoutePlug {
    fn start_route(&self, _request: &Value) -> Hook<Box<dyn StartRoute>> {
        Ok(Answer::Is(Box::new(Recording {
            commands: self.commands.clone(),
            told: self.told.clone(),
        })))
    }
}

struct Routed {
    made: Made,
    commands: Arc<Mutex<Vec<Vec<String>>>>,
    told: Arc<Mutex<Vec<String>>>,
}

fn routed(name: &str, shape: Shape) -> Routed {
    let commands = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::new(Mutex::new(Vec::new()));
    let plug = Guarded::new(Box::new(RoutePlug {
        commands: commands.clone(),
        told: told.clone(),
    }));
    Routed {
        made: made_with(name, shape, plug),
        commands,
        told,
    }
}

impl Routed {
    /// start_for_codex(0)'s decision: the line after `pid <n>; <the job's words>; `.
    fn decision(&self) -> String {
        let line = self.made.control.start_for_codex(0.0);
        line.splitn(3, "; ").nth(2).unwrap_or_default().to_owned()
    }
    fn commands(&self) -> Vec<Vec<String>> {
        self.commands.lock().unwrap().clone()
    }
    fn told(&self) -> Vec<String> {
        self.told.lock().unwrap().clone()
    }
    fn launcher_asked(&self) -> u32 {
        *self.made.host.launcher_asked.lock().unwrap()
    }
}

/// a. A Rust installation v0.6.26 left its watcher-launcher.py in (this PC after the update): the route is handed the
/// host's line, the sign-in value's, and python_launcher is never asked - before the fix it refused and the note said
/// `failed: StartupError`.
#[test]
fn the_start_with_codex_hands_the_route_the_hosts_line_beside_a_left_launcher() {
    let routed = routed(
        "cx-left",
        Shape {
            rust: true,
            launcher: true,
            runtime: true,
            pythonw: None,
            context: kill_on_close(),
        },
    );
    assert_eq!(routed.decision(), "started through WMI pid 4242");
    let home = routed.made.control.paths.home.clone();
    assert_eq!(
        routed.commands(),
        vec![vec![car_platform::startup::host_command(&home)]]
    );
    assert_eq!(routed.launcher_asked(), 0, "no pythonw.exe is looked for");
    assert_eq!(routed.told(), vec!["started".to_owned()]);
    assert!(routed.made.host.launched.lock().unwrap().is_empty());
}

/// b. A Rust installation with no watcher-launcher.py (a fresh v0.6.27 install, or one reinstalled after an uninstall):
/// its host and runtime.json make it installed, and the route gets the host's line - before the fix the note said
/// `not started: not installed`.
#[test]
fn the_start_with_codex_starts_a_rust_installation_that_has_no_launcher() {
    let routed = routed(
        "cx-fresh",
        Shape {
            rust: true,
            launcher: false,
            runtime: true,
            pythonw: None,
            context: kill_on_close(),
        },
    );
    assert_eq!(routed.decision(), "started through WMI pid 4242");
    let home = routed.made.control.paths.home.clone();
    assert_eq!(
        routed.commands(),
        vec![vec![car_platform::startup::host_command(&home)]]
    );
    // The line is the one the Run value holds: the host, `--home <home>`, `run`, every word quoted.
    let host = Path::new(&home)
        .join("app")
        .join("bin")
        .join(car_config::names::HOST);
    assert_eq!(
        routed.commands()[0][0],
        format!("\"{}\" \"--home\" \"{home}\" \"run\"", host.display())
    );
    assert_eq!(routed.launcher_asked(), 0);
}

/// c. The program files an uninstall from Codex leaves (it removes watcher-launcher.py and runtime.json): not
/// installed, as the reference says where its launcher is gone - a start must not bring back a watcher just removed.
#[test]
fn the_start_with_codex_does_not_start_what_an_uninstall_removed() {
    let routed = routed(
        "cx-removed",
        Shape {
            rust: true,
            launcher: false,
            runtime: false,
            pythonw: None,
            context: kill_on_close(),
        },
    );
    assert_eq!(routed.decision(), "not started: not installed");
    assert!(routed.commands().is_empty());
    assert_eq!(routed.told(), vec!["not_installed".to_owned()]);
    // runtime.json alone, with no host, is no installation either.
    let routed = self::routed(
        "cx-record-only",
        Shape {
            rust: false,
            launcher: false,
            runtime: true,
            pythonw: None,
            context: kill_on_close(),
        },
    );
    assert_eq!(routed.decision(), "not started: not installed");
    assert!(routed.commands().is_empty());
}

/// d. A Python installation (no host): v0.6.26's line, the windowless interpreter python_launcher finds and the stable
/// launcher, unchanged; and where none is found its refusal is the decision, as the reference's.
#[test]
fn the_start_with_codex_keeps_the_python_line_in_a_python_installation() {
    let pythonw = PathBuf::from(r"C:\Program Files\Example\pythonw.exe");
    let routed = routed(
        "cx-python",
        Shape {
            rust: false,
            launcher: true,
            runtime: true,
            pythonw: Some(pythonw.clone()),
            context: kill_on_close(),
        },
    );
    assert_eq!(routed.decision(), "started through WMI pid 4242");
    let home = PathBuf::from(&routed.made.control.paths.home);
    assert_eq!(
        routed.commands(),
        vec![vec![car_platform::startup::command_line(
            &home.join("watcher-launcher.py"),
            None,
            &pythonw.to_string_lossy(),
            &car_platform::startup::NO_REMOTE_DEBUG,
        )]]
    );
    assert_eq!(routed.launcher_asked(), 1);
    let routed = self::routed(
        "cx-python-none",
        Shape {
            rust: false,
            launcher: true,
            runtime: false,
            pythonw: None,
            context: kill_on_close(),
        },
    );
    assert_eq!(routed.decision(), "failed: StartupError");
    assert!(routed.commands().is_empty());
    assert_eq!(routed.launcher_asked(), 1);
}

/// e. No job that ends what this process starts: core launches the watcher itself (v0.6.26's `_launch_watcher(0,
/// launcher_only=True)`), the host in a Rust installation, launcher or not; the route is named but carries nothing out.
#[test]
fn outside_a_kill_on_close_job_core_launches_the_host_itself() {
    for launcher in [true, false] {
        let routed = routed(
            &format!("cx-nojob-{launcher}"),
            Shape {
                rust: true,
                launcher,
                runtime: true,
                pythonw: None,
                context: no_job(),
            },
        );
        assert_eq!(routed.decision(), "started pid 4242");
        assert!(routed.commands().is_empty(), "the route starts nothing");
        let launched = routed.made.host.launched.lock().unwrap().clone();
        assert_eq!(launched.len(), 1);
        assert_eq!(launched[0].0, the_host_start(&routed.made));
        assert_eq!(launched[0].2, car_control::lifecycle::DETACHED);
        assert_eq!(routed.launcher_asked(), 0);
        assert_eq!(routed.told(), vec!["started".to_owned()]);
    }
}
