//! The measurements' live builders (seat S7.3d2): `measure.py`'s `live_backend`, `live_session_factory`,
//! `live_launcher`, `live_cli`, `live_ipc` and `live_hands`, as `runtime::measurement::Live` asks for them.
//!
//! | here | the reference |
//! |---|---|
//! | [`SystemLive::backend`] | `live_backend(paths)` = `inuse.backend(paths)`: the told engine, else the one the watcher would find |
//! | [`LiveFactory`] | `live_session_factory(paths, backend)`: `Session(used, measurement[, config=...])`, `home=` a scratch home's |
//! | [`SystemLive::launcher`] | `live_launcher(paths)`: `wmi_escape.probe(paths)` over [`SystemChain`] |
//! | [`SystemLive::cli`], [`SystemLive::ipc`] | `live_cli`, `live_ipc` (`_ipc_look`: car-platform `ipc_pipe::look`) |
//! | [`SystemLive::hands`] | `live_hands`: open_link, power, wake_after, scratch_cli, anchor_request, stop_hook, steer_ipc, m4_hook_note, profile_read, account_swap, auto_check |
//! | [`SystemLive::restart`] | `live_hands`' `codex_restart` (MALR) |
//!
//! A measurement is a person's (the maintainer's Q2): nothing here is run by a seat or a test. Every hand reaches this PC
//! (the engine, Windows' power settings, a wake timer, the Desktop's pipe, the person's Codex home), so the tests
//! prove the pure parts only - what a hand makes of what Windows or the engine answered ([`wake_after_with`],
//! [`power_look_with`], [`facts_value`], [`finished_value`], [`stdout_text`], [`hook_notes`], [`raised_of`]) - over
//! stand-ins that record their calls. The engine is started only through car-platform's guarded starter, which
//! refuses this PC's Codex wherever `CAR_NO_REAL_ENGINE` is set.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use car_config::Paths;
use car_machine::json::{Map, Str, Value};

use crate::codex::authfile::Fault;
use crate::codex::inuse::BackendError;
use crate::measure::{
    BackendView, Cli, Hand, Look, MeasureSession, Raised, Res, RestartHand, SessionFactory,
    SharedOpen,
};
use crate::runtime::measurement::Live;
use crate::vocabulary::Measurement;

mod mswap;
use mswap::*;

/// `_CLI_HELP_SECONDS`, `_SCRATCH_CLI_SECONDS`, `_IPC_WAIT_MS`.
pub const CLI_HELP_SECONDS: f64 = 20.0;
pub const SCRATCH_CLI_SECONDS: f64 = 60.0;
pub const IPC_WAIT_MS: u32 = 2000;
/// `M4_HOOK_NOTE`: the measurement-only Stop hook's notes, under the temporary folder.
pub const M4_HOOK_NOTE: [&str; 3] = ["car-measure", "m4-hook", car_config::names::NOTES];
/// `MSWAP_LOOK_FILE`, `MSWAP_LOOK_SECONDS`.
pub const MSWAP_LOOK_FILE: &str = "mswap-looked";
pub const MSWAP_LOOK_SECONDS: f64 = 180.0;

fn key(name: &str) -> Str {
    Str::new(name)
}

fn text(value: &str) -> Value {
    Value::Str(Str::new(value))
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (name, value) in pairs {
        map.insert(key(name), value);
    }
    Value::Object(map)
}

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map.get(name),
        _ => None,
    }
}

fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::Str(found) => Some(car_machine::pytext::py_str(&Value::Str(found.clone()))),
        _ => None,
    }
}

// ------------------------------------------------------------------------------------------------ what was raised
/// Core's error as the measurement sees it raised: `AdapterError(code)` with its code, else the class.
pub fn raised_of(error: &car_codex::errors::Error) -> Raised {
    use car_codex::errors::Error;
    match error {
        Error::Adapter(code) => Raised::Adapter {
            class: "AdapterError".into(),
            method: None,
            code: text(code),
        },
        Error::Python(class) => Raised::Other((*class).into()),
        Error::Os => Raised::Other("OSError".into()),
        Error::Sqlite => Raised::Other("Error".into()),
        Error::Source(_) => Raised::Other("SourceError".into()),
    }
}

/// `inuse.backend(paths)`'s refusal, raised.
pub fn backend_raised(error: BackendError) -> Raised {
    match error {
        BackendError::Adapter(code) | BackendError::Check(code) => Raised::Adapter {
            class: "AdapterError".into(),
            method: None,
            code: text(&code),
        },
        BackendError::Config(_) => Raised::Other("ConfigError".into()),
        BackendError::Raised(class) => Raised::Other(class.into()),
    }
}

fn fault_raised(fault: Fault) -> Raised {
    Raised::Other(fault.class)
}

fn raised_fault(raised: &Raised) -> Fault {
    Fault::new(&raised.class(), "raised by the measurement")
}

// ------------------------------------------------------------------------------------------------ the engine
/// What a session, the CLI and the hands make of the backend the record names: the engine, its Codex home, the
/// product's version, and Windows as core's pairing asks it. A fresh core Backend is made of it per use (the
/// reference hands its one Backend object to each; a session reads only its argv, environment, home and system).
#[derive(Clone)]
pub struct Engine {
    pub system: Arc<dyn car_codex::system::System>,
    pub codex_home: String,
    pub codex_exe: String,
    pub product_version: String,
}

impl Engine {
    fn of(backend: &car_codex::transport::Backend) -> Engine {
        Engine {
            system: Arc::clone(&backend.system),
            codex_home: backend.codex_home.clone(),
            codex_exe: backend.codex_exe.clone(),
            product_version: backend.product_version.clone(),
        }
    }

    /// `Backend(home, codex_exe)` (`home` None: the record's own home).
    fn backend(&self, home: Option<&Path>) -> car_codex::transport::Backend {
        let home = home.map_or_else(
            || self.codex_home.clone(),
            |home| home.to_string_lossy().into_owned(),
        );
        car_codex::transport::Backend::new(
            Arc::clone(&self.system),
            &home,
            &self.codex_exe,
            false,
            &self.product_version,
        )
    }
}

/// `live_backend(paths)`: the Codex the installation drives, checked.
pub fn live_backend(paths: &Paths) -> Res<car_codex::transport::Backend> {
    crate::engine::usage::system_backend(paths).map_err(backend_raised)
}

/// The engine of `backend` where one was made, else `live_backend(paths)`'s (made at each use, as the reference's
/// `used = backend if backend is not None else live_backend(paths)`).
#[derive(Clone)]
struct Used {
    engine: Option<Engine>,
    paths: Paths,
}

impl Used {
    fn engine(&self) -> Res<Engine> {
        match &self.engine {
            Some(engine) => Ok(engine.clone()),
            None => live_backend(&self.paths).map(|made| Engine::of(&made)),
        }
    }
}

/// The view a record reads of a core Backend: its version, home and engine, and its `app_identity()` and `loaded()`
/// on that one Backend.
pub fn view_of(backend: car_codex::transport::Backend) -> BackendView {
    let engine_version = backend.engine_version.as_deref().map_or(Value::Null, text);
    let codex_home = Some(PathBuf::from(&backend.codex_home));
    let codex_exe = Some(text(&backend.codex_exe));
    let held = Rc::new(RefCell::new(backend));
    let identity = Rc::clone(&held);
    let loading = Rc::clone(&held);
    BackendView {
        engine_version,
        codex_home,
        app_identity: Some(Rc::new(move || {
            identity
                .borrow_mut()
                .app_identity()
                .map(|found| found.unwrap_or(Value::Null))
                .map_err(|error| raised_of(&error))
        })),
        loaded: Some(Rc::new(move |thread: &str, identity: &Value| {
            loading
                .borrow_mut()
                .loaded(thread, identity)
                .map(text)
                .map_err(|error| raised_of(&error))
        })),
        codex_exe,
    }
}

// ------------------------------------------------------------------------------------------------ the sessions
struct Opened(crate::codex::session::Session);

impl MeasureSession for Opened {
    fn enter(&mut self) -> Res<()> {
        <crate::codex::session::Session as MeasureSession>::enter(&mut self.0)
    }
    fn call(&mut self, method: &str, params: Option<Value>) -> Res<Value> {
        <crate::codex::session::Session as MeasureSession>::call(&mut self.0, method, params)
    }
    fn drain_events(&mut self) -> Vec<Value> {
        <crate::codex::session::Session as MeasureSession>::drain_events(&mut self.0)
    }
    fn declined_count(&mut self) -> Value {
        <crate::codex::session::Session as MeasureSession>::declined_count(&mut self.0)
    }
    fn exit(&mut self) {
        <crate::codex::session::Session as MeasureSession>::exit(&mut self.0);
    }
}

/// The config a measurement's session starts with: the caller's (MB2), HEADLESS_CONFIG for M6B, else none.
pub fn config_for(
    measurement: Measurement,
    config: Option<Vec<(String, String)>>,
) -> Vec<(String, String)> {
    match config {
        Some(given) => given,
        None if measurement == Measurement::M6b => crate::codex::headless::HEADLESS_CONFIG
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        None => Vec::new(),
    }
}

fn open_with(
    used: &Used,
    measurement: Measurement,
    home: Option<&Path>,
    config: Option<Vec<(String, String)>>,
) -> Res<Opened> {
    let engine = used.engine()?;
    let backend = engine.backend(home);
    crate::codex::session::Session::new(
        backend,
        Some(measurement),
        None,
        config_for(measurement, config),
    )
    .map(Opened)
    .map_err(Raised::from)
}

/// `live_session_factory(paths, backend)`: a real one-turn session against the installed Codex, restricted to the
/// measurement's own methods; `home=` puts the same Codex on a scratch home the probe made (MB), `config=` starts it
/// with the route's settings (MB2). Shared: MQP's adds open theirs on threads of their own.
pub struct LiveFactory {
    used: Used,
}

impl SessionFactory for LiveFactory {
    fn open(
        &mut self,
        measurement: Measurement,
        home: Option<&Path>,
        config: Option<Vec<(String, String)>>,
    ) -> Res<Box<dyn MeasureSession>> {
        open_with(&self.used, measurement, home, config)
            .map(|opened| Box::new(opened) as Box<dyn MeasureSession>)
    }
    fn takes_home(&self) -> bool {
        true
    }
    fn takes_config(&self) -> bool {
        true
    }
    fn shared(&mut self) -> Option<SharedOpen> {
        let used = self.used.clone();
        Some(Arc::new(move |measurement: Measurement| {
            open_with(&used, measurement, None, None)
                .map(|opened| Box::new(opened) as Box<dyn MeasureSession + Send>)
        }))
    }
}

// ------------------------------------------------------------------------------------------------ processes
/// `subprocess.run(..., text=True, encoding="utf-8", errors="replace")`'s stdout: decoded with replacement, newlines
/// translated as universal newlines do (`\r\n` and `\r` to `\n`).
pub fn stdout_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// `result.stdout if result.returncode == 0 else None`.
pub fn answer_of(code: i64, stdout: &[u8]) -> Value {
    if code == 0 {
        text(&stdout_text(stdout))
    } else {
        Value::Null
    }
}

/// `subprocess.run(argv, stdout=PIPE, stderr=DEVNULL, timeout=seconds, creationflags=NO_WINDOW)`: the exit code and
/// stdout, or None where it could not start or did not end in time (killed, as `run` kills it).
fn run_engine(
    argv: Vec<String>,
    env: Option<Vec<(std::ffi::OsString, std::ffi::OsString)>>,
    stdin_null: bool,
    seconds: f64,
) -> Option<(i64, Vec<u8>)> {
    use car_platform::spawn::{Spawn, Stream};
    let mut spawn = Spawn::new(argv).with_streams(
        if stdin_null {
            Stream::Null
        } else {
            Stream::Inherit
        },
        Stream::Piped,
        Stream::Null,
    );
    if let Some(env) = env {
        spawn = spawn.with_env(env);
    }
    let child = car_codex::pairing::start_engine_here(&spawn, cfg!(test)).ok()?;
    match crate::engine::updatecheck::communicate(child, seconds) {
        Ok((code, printed, _)) => Some((code, printed)),
        Err(late) => {
            // `run` kills the child and then `communicate()`s without a limit (Windows): where a program the child
            // started holds its stdout the answer waits for it. None either way.
            let crate::engine::updatecheck::Late { mut child, back } = *late;
            let _ = child.kill();
            let _ = child.wait();
            let _ = back.finish();
            None
        }
    }
}

/// This process's environment with `CODEX_HOME` set (`dict(os.environ, CODEX_HOME=str(home))`).
fn environment_with_home(home: &str) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    let mut env: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os()
        .filter(|(name, _)| {
            !name
                .to_string_lossy()
                .eq_ignore_ascii_case(car_config::names::ENV_CODEX_HOME)
        })
        .collect();
    env.push((car_config::names::ENV_CODEX_HOME.into(), home.into()));
    env
}

// ------------------------------------------------------------------------------------------------ MW
/// `probe(paths)`'s facts as the launcher answers them.
pub fn facts_value(facts: &crate::codex::wmi_escape::Facts) -> Value {
    let maybe = |found: Option<bool>| found.map_or(Value::Null, Value::Bool);
    object(vec![
        ("started", Value::Bool(facts.started)),
        ("in_job", maybe(facts.in_job)),
        ("job_kills_on_close", maybe(facts.job_kills_on_close)),
        ("kill_on_close", Value::Bool(facts.kill_on_close)),
        ("survived", Value::Bool(facts.survived)),
    ])
}

/// `_kernel()` and the process calls MW's chain makes, on this PC: car-platform's kernel calls, the helper started
/// through the guarded starter (windowless, with the chain's flags). The Rust route (seat mwhelper): where the
/// reference started `startup.python_launcher()`'s pythonw on its bootstrap, this starts the installation's own
/// windowless measurement program ([`role_program`]: `<app>\bin\codex-auto-resume-measure.exe`) on its `helper` role,
/// and the helper starts the same program's `heartbeat` through WMI; where the program is not there, nothing is started
/// (MW: not started), as the reference where no windowless interpreter is.
pub struct SystemChain {
    program: PathBuf,
    children: BTreeMap<i64, car_platform::spawn::Detached>,
}

/// The installation's windowless measurement program: `<project_root>\bin\codex-auto-resume-measure.exe`, beside the
/// core (PLAN 1.7).
pub fn role_program(project_root: &Path) -> PathBuf {
    project_root
        .join(car_config::names::APP_BIN)
        .join(crate::codex::wmi_escape::ROLE_PROGRAM)
}

impl SystemChain {
    pub fn new(project_root: &Path) -> SystemChain {
        SystemChain::with_program(&role_program(project_root))
    }

    /// The chain over a named program (the opt-in live proof's: the one the build made).
    pub fn with_program(program: &Path) -> SystemChain {
        SystemChain {
            program: program.to_path_buf(),
            children: BTreeMap::new(),
        }
    }
}

impl crate::codex::wmi_escape::Chain for SystemChain {
    fn route(&self) -> crate::codex::wmi_escape::Route {
        crate::codex::wmi_escape::Route::Role
    }
    fn windows(&self) -> bool {
        cfg!(windows)
    }
    fn launcher(&mut self) -> Option<String> {
        if !self.program.is_file() {
            return None;
        }
        Some(car_platform::paths::realpath(
            &self.program.to_string_lossy(),
        ))
    }
    fn make_workdir(&mut self, prefix: &str) -> Result<String, crate::codex::wmi_escape::Raised> {
        crate::autocheck::mkdtemp(prefix)
            .map(|path| path.to_string_lossy().into_owned())
            .map_err(|_| crate::codex::wmi_escape::Raised("OSError"))
    }
    fn write_text(
        &mut self,
        path: &str,
        text: &str,
    ) -> Result<(), crate::codex::wmi_escape::Raised> {
        std::fs::write(path, text.as_bytes())
            .map_err(|_| crate::codex::wmi_escape::Raised("OSError"))
    }
    fn create_job_object(&mut self) -> isize {
        car_platform::measurehands::create_job_object()
    }
    fn set_information_job_object(&mut self, job: isize, class: i32, limit_flags: u32) -> bool {
        car_platform::measurehands::set_information_job_object(job, class, limit_flags)
    }
    fn assign_process_to_job_object(&mut self, job: isize, process: isize) -> bool {
        car_platform::measurehands::assign_process_to_job_object(job, process)
    }
    fn open_process(&mut self, access: u32, inherit: bool, pid: i64) -> isize {
        car_platform::measurehands::open_process(access, inherit, pid)
    }
    fn terminate_process(&mut self, process: isize, code: u32) -> bool {
        car_platform::measurehands::terminate_process(process, code)
    }
    fn wait_for_single_object(&mut self, handle: isize, millis: u32) -> u32 {
        car_platform::measurehands::wait_for_single_object(handle, millis)
    }
    fn close_handle(&mut self, handle: isize) -> bool {
        car_platform::measurehands::close_handle(handle)
    }
    fn spawn(
        &mut self,
        argv: &[String],
        flags: u32,
    ) -> Result<i64, crate::codex::wmi_escape::Raised> {
        use car_platform::spawn::{Spawn, Stream, SystemStarter};
        let spawn = Spawn::new(argv.to_vec()).with_flags(flags).with_streams(
            Stream::Null,
            Stream::Null,
            Stream::Null,
        );
        // Detached: the helper inherits only its three NUL streams, never its caller's pipes (seat instfix's audit of
        // every start that outlives its caller; the reference's Popen(close_fds=True)).
        let child = SystemStarter
            .start_detached(&spawn, cfg!(test))
            .map_err(|_| crate::codex::wmi_escape::Raised("OSError"))?;
        let pid = i64::from(child.id());
        self.children.insert(pid, child);
        Ok(pid)
    }
    fn wait_child(
        &mut self,
        pid: i64,
        timeout: f64,
    ) -> Result<(), crate::codex::wmi_escape::Raised> {
        let Some(child) = self.children.get_mut(&pid) else {
            return Ok(());
        };
        let started = std::time::Instant::now();
        loop {
            if matches!(child.try_wait(), Ok(Some(_))) {
                self.children.remove(&pid);
                return Ok(());
            }
            if started.elapsed().as_secs_f64() >= timeout {
                return Err(crate::codex::wmi_escape::Raised("TimeoutExpired"));
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    fn resume_process(&mut self, process: isize) {
        car_platform::measurehands::resume_process(process);
    }
    fn await_json(&mut self, path: &str, timeout: f64) -> Option<Value> {
        let started = std::time::Instant::now();
        while started.elapsed().as_secs_f64() < timeout {
            if let Ok(found) = std::fs::read(path)
                && let Ok(found) = std::str::from_utf8(&found)
                && let Ok(value) = car_machine::compat::loads(found)
            {
                return Some(value);
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        None
    }
    fn sleep(&mut self, seconds: f64) {
        if seconds.is_finite() && seconds > 0.0 {
            std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
        }
    }
    fn remove(&mut self, directory: &str) {
        let _ = std::fs::remove_dir_all(directory);
    }
}

/// What MW's helper and heartbeat ask of this PC (`wmi_escape::RoleHands`): car-platform's `pwsh::run` (the in-box
/// PowerShell, `CREATE_NO_WINDOW`, the values beside the script) and `kernel::process_context`, `os.replace` as
/// CPython makes it (car-platform `files::replace`), and this process's id. Only the measurement program's roles use
/// it, inside the chain a person's MW run starts.
pub struct SystemRoleHands;

impl crate::codex::wmi_escape::RoleHands for SystemRoleHands {
    fn pwsh_run(
        &mut self,
        script: &str,
        values: &[(String, String)],
        timeout: f64,
    ) -> Result<i32, crate::codex::wmi_escape::Raised> {
        use car_platform::pwsh::RunError;
        use car_platform::spawn::SpawnError;
        let borrowed: Vec<(&str, Option<&str>)> = values
            .iter()
            .map(|(name, value)| (name.as_str(), Some(value.as_str())))
            .collect();
        let timeout = if timeout.is_finite() && timeout > 0.0 {
            std::time::Duration::from_secs_f64(timeout)
        } else {
            std::time::Duration::ZERO
        };
        car_platform::pwsh::run(
            &car_platform::spawn::SystemStarter,
            script,
            &borrowed,
            timeout,
        )
        .map_err(|error| {
            crate::codex::wmi_escape::Raised(match error {
                RunError::PowerShell(_) => "PowerShellError",
                RunError::Spawn(SpawnError::Timeout) => "TimeoutExpired",
                RunError::Spawn(SpawnError::Os(_)) => "OSError",
            })
        })
    }
    fn sleep(&mut self, seconds: f64) {
        if seconds.is_finite() && seconds > 0.0 {
            std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
        }
    }
    fn process_context(&mut self) -> (Option<bool>, Option<bool>) {
        let found = car_platform::kernel::process_context();
        (found.in_job, found.kill_on_close)
    }
    fn pid(&mut self) -> i64 {
        i64::from(std::process::id())
    }
    fn write_text(
        &mut self,
        path: &str,
        text: &str,
    ) -> Result<(), crate::codex::wmi_escape::Raised> {
        role_write_text(path, text)
    }
    fn replace(&mut self, from: &str, to: &str) -> Result<(), crate::codex::wmi_escape::Raised> {
        role_replace(from, to)
    }
}

/// The heartbeat's `open(path, "w", encoding="utf-8")` and `json.dump`: the text written whole (a record has no newline
/// for text mode to change), or the OSError subclass Python raises.
pub fn role_write_text(path: &str, text: &str) -> Result<(), crate::codex::wmi_escape::Raised> {
    std::fs::write(path, text.as_bytes())
        .map_err(|error| crate::codex::wmi_escape::Raised(crate::evidence::os_class(&error)))
}

/// The heartbeat's `os.replace(temporary, out_path)`: MoveFileExW(MOVEFILE_REPLACE_EXISTING) alone, as CPython.
pub fn role_replace(from: &str, to: &str) -> Result<(), crate::codex::wmi_escape::Raised> {
    car_platform::files::replace(Path::new(from), Path::new(to))
        .map_err(|error| crate::codex::wmi_escape::Raised(crate::evidence::os_class(&error)))
}

/// The measurement program's whole run (car-adv-bin's `codex-auto-resume-measure.exe`): its arguments after its name,
/// `wmi_escape::role` over [`SystemRoleHands`], the exit code. An argument that is not Unicode cannot come from the
/// chain (it builds every word from Rust strings) and ends the run as a missing one does.
pub fn measure_program_main(arguments: Vec<std::ffi::OsString>) -> i32 {
    let words: Option<Vec<String>> = arguments
        .into_iter()
        .map(|each| each.into_string().ok())
        .collect();
    match words {
        Some(words) => crate::codex::wmi_escape::role(&mut SystemRoleHands, &words),
        None => crate::codex::wmi_escape::ROLE_RAISED,
    }
}

// ------------------------------------------------------------------------------------------------ MWAKE
/// What MWAKE's two hands ask of Windows (`_power_look`, `_wake_after`): car-platform's in the product, a stand-in
/// that records its calls in the tests.
pub trait PowerHands {
    /// `PowerGetActiveScheme`: its code, and the scheme where one was handed out.
    fn active_scheme(&mut self) -> (u32, Option<car_platform::wake::Scheme>);
    /// `PowerRead{AC,DC}ValueIndex(None, scheme, SLEEP, RTC_WAKE)`: the code and the value.
    fn read_wake(&mut self, dc: bool, scheme: &car_platform::wake::Scheme) -> (u32, u32);
    fn local_free(&mut self, scheme: &car_platform::wake::Scheme);
    /// `GetSystemPowerStatus`: the ACLineStatus, or None where it answered FALSE.
    fn power_status(&mut self) -> Option<u8>;
    /// `GetPwrCapabilities`: (lid, Modern Standby), or None where it answered FALSE.
    fn capabilities(&mut self) -> Option<(bool, bool)>;
    /// `CreateWaitableTimerW(NULL, TRUE, NULL)`: 0 where none.
    fn create_timer(&mut self) -> isize;
    fn set_timer(&mut self, timer: isize, due: i64) -> bool;
    fn wait(&mut self, timer: isize, millis: u32) -> u32;
    fn cancel_and_close(&mut self, timer: isize);
    /// `time.time()`.
    fn wall(&mut self) -> f64;
    /// `QueryUnbiasedInterruptTime` in seconds.
    fn unbiased(&mut self) -> f64;
}

/// Windows' own [`PowerHands`].
pub struct SystemPower;

impl PowerHands for SystemPower {
    fn active_scheme(&mut self) -> (u32, Option<car_platform::wake::Scheme>) {
        use car_platform::wake::PowerSettings;
        car_platform::wake::SystemPower
            .active_scheme()
            .unwrap_or((1, None))
    }
    fn read_wake(&mut self, dc: bool, scheme: &car_platform::wake::Scheme) -> (u32, u32) {
        use car_platform::wake::PowerSettings;
        car_platform::wake::SystemPower
            .read_value_index(
                dc,
                scheme,
                car_platform::wake::GUID_SLEEP_SUBGROUP,
                car_platform::wake::GUID_ALLOW_RTC_WAKE,
            )
            .unwrap_or((1, 0))
    }
    fn local_free(&mut self, scheme: &car_platform::wake::Scheme) {
        use car_platform::wake::TimerKernel;
        let _ = car_platform::wake::SystemTimer.local_free(scheme);
    }
    fn power_status(&mut self) -> Option<u8> {
        use car_platform::wake::TimerKernel;
        car_platform::wake::SystemTimer
            .system_power_status()
            .ok()
            .flatten()
    }
    fn capabilities(&mut self) -> Option<(bool, bool)> {
        car_platform::measurehands::power_capabilities()
            .map(|found| (found.lid_present, found.modern_standby))
    }
    fn create_timer(&mut self) -> isize {
        car_platform::measurehands::manual_timer()
    }
    fn set_timer(&mut self, timer: isize, due: i64) -> bool {
        car_platform::measurehands::set_timer(timer, due, true)
    }
    fn wait(&mut self, timer: isize, millis: u32) -> u32 {
        car_platform::measurehands::wait_for_single_object(timer, millis)
    }
    fn cancel_and_close(&mut self, timer: isize) {
        car_platform::measurehands::cancel_timer(timer);
        car_platform::measurehands::close_handle(timer);
    }
    fn wall(&mut self) -> f64 {
        super::now()
    }
    fn unbiased(&mut self) -> f64 {
        car_platform::measurehands::unbiased_seconds()
    }
}

/// `_power_look()`: Allow wake timers on mains and on battery, on battery now, a lid, Modern Standby - what cannot be
/// read is left out.
pub fn power_look_with(hands: &mut dyn PowerHands) -> Value {
    let mut found = Map::new();
    let (code, scheme) = hands.active_scheme();
    if code == 0
        && let Some(scheme) = scheme
    {
        for (name, dc) in [("wake_ac", false), ("wake_dc", true)] {
            let (answered, value) = hands.read_wake(dc, &scheme);
            if answered == 0 {
                found.insert(key(name), Value::from(i64::from(value)));
            }
        }
        hands.local_free(&scheme);
    }
    if let Some(line) = hands.power_status()
        && line <= 1
    {
        found.insert(key("on_battery"), Value::Bool(line == 0));
    }
    if let Some((lid, standby)) = hands.capabilities() {
        found.insert(key("lid_present"), Value::Bool(lid));
        found.insert(key("modern_standby"), Value::Bool(standby));
    }
    Value::Object(found)
}

/// A number as Python's `float(...)` takes it, or the TypeError a probe's odd argument raises.
fn seconds_of(value: Option<&Value>) -> Res<f64> {
    match value {
        Some(Value::Int(number)) => number
            .as_i64()
            .map(|number| number as f64)
            .ok_or_else(|| Raised::Other("OverflowError".into())),
        Some(Value::Float(number)) => Ok(*number),
        Some(Value::Bool(flag)) => Ok(f64::from(u8::from(*flag))),
        _ => Err(Raised::Other("TypeError".into())),
    }
}

/// `_wake_after(seconds, bound)`: one wake timer `seconds` on with resume, waited for at most `bound` seconds, then
/// cancelled and closed: whether it was set and fired, how long the PC slept (wall time less interrupt time), and how
/// late it fired.
pub fn wake_after_with(hands: &mut dyn PowerHands, seconds: f64, bound: f64) -> Res<Value> {
    let mut found = Map::new();
    found.insert(key("set"), Value::Bool(false));
    found.insert(key("fired"), Value::Bool(false));
    found.insert(key("slept_seconds"), Value::Float(0.0));
    found.insert(key("late_seconds"), Value::Null);
    let timer = hands.create_timer();
    if timer == 0 {
        return Ok(Value::Object(found));
    }
    let answer = (|| -> Res<()> {
        let ticks = (seconds * 10_000_000.0).trunc();
        if !ticks.is_finite() {
            return Err(Raised::Other("OverflowError".into()));
        }
        let due = (-ticks) as i64;
        let (wall, interrupt) = (hands.wall(), hands.unbiased());
        let set = hands.set_timer(timer, due);
        found.insert(key("set"), Value::Bool(set));
        if !set {
            return Ok(());
        }
        let millis = (bound * 1000.0).trunc();
        if !millis.is_finite() {
            return Err(Raised::Other("OverflowError".into()));
        }
        let millis = millis.clamp(0.0, f64::from(u32::MAX)) as u32;
        let fired = hands.wait(timer, millis) == 0;
        found.insert(key("fired"), Value::Bool(fired));
        let (spent_wall, spent_interrupt) = (hands.wall() - wall, hands.unbiased() - interrupt);
        found.insert(
            key("slept_seconds"),
            Value::Float((spent_wall - spent_interrupt).max(0.0)),
        );
        found.insert(
            key("late_seconds"),
            if fired {
                Value::Float(spent_wall - seconds)
            } else {
                Value::Null
            },
        );
        Ok(())
    })();
    hands.cancel_and_close(timer);
    answer.map(|()| Value::Object(found))
}

// ------------------------------------------------------------------------------------------------ the other hands
/// `not any(folder.iterdir())`: where the folder cannot be listed (gone, say) `iterdir` raises, out of the hand (its
/// answer is then None).
fn folder_is_empty(folder: &Path) -> Result<bool, Raised> {
    let raised = |error: std::io::Error| {
        Raised::Other(
            match error.kind() {
                std::io::ErrorKind::NotFound => "FileNotFoundError",
                std::io::ErrorKind::PermissionDenied => "PermissionError",
                std::io::ErrorKind::NotADirectory => "NotADirectoryError",
                _ => "OSError",
            }
            .into(),
        )
    };
    let mut entries = std::fs::read_dir(folder).map_err(raised)?;
    match entries.next() {
        None => Ok(true),
        Some(Ok(_)) => Ok(false),
        Some(Err(error)) => Err(raised(error)),
    }
}

/// `finish_request`'s answer as the hand gives it, with `folder_empty_after`.
pub fn finished_value(
    finished: &crate::engine::anchor::Finished,
    folder_empty_after: bool,
) -> Value {
    let count = |found: Option<i64>| found.map_or(Value::Null, Value::from);
    object(vec![
        (
            "end",
            text(if finished.timed_out {
                "timed_out"
            } else {
                "exited"
            }),
        ),
        ("code", finished.code.map_or(Value::Null, Value::from)),
        ("input", count(finished.tokens[0])),
        ("cached", count(finished.tokens[1])),
        ("output", count(finished.tokens[2])),
        ("refused", Value::Bool(finished.refused)),
        ("folder_empty_after", Value::Bool(folder_empty_after)),
    ])
}

/// `tempfile.gettempdir()`: car-codex's (the same code `autocheck::mkdtemp` makes its folders under).
pub use car_codex::schema::gettempdir;

/// `m4_hook_note()`'s reading of the notes file: one JSON value a line, lines that are not JSON skipped. Err where
/// the file is not UTF-8 (the reference's UnicodeDecodeError, which its `except OSError` does not catch).
pub fn hook_notes(bytes: &[u8]) -> Res<Vec<Value>> {
    let whole =
        std::str::from_utf8(bytes).map_err(|_| Raised::Other("UnicodeDecodeError".into()))?;
    let whole = whole.replace("\r\n", "\n").replace('\r', "\n");
    Ok(crate::engine::anchor::splitlines(&whole)
        .into_iter()
        .filter_map(|line| car_machine::compat::loads(line).ok())
        .collect())
}

/// `(email or "").lower()` of a saved account or an account read; AttributeError where it is no text.
fn email_lower(found: &Value) -> Res<Value> {
    match get(found, "email") {
        None | Some(Value::Null) => Ok(text("")),
        Some(found) if !car_machine::pyval::truthy(found) => Ok(text("")),
        Some(Value::Str(email)) => {
            let points = car_codex::refold::lower_points(&car_codex::refold::points(
                &car_machine::pytext::py_str(&Value::Str(email.clone())),
            ));
            Ok(text(
                &points
                    .iter()
                    .filter_map(|point| char::from_u32(*point))
                    .collect::<String>(),
            ))
        }
        Some(_) => Err(Raised::Other("AttributeError".into())),
    }
}

/// `swap.default_backend_for(paths, exe)` and `default_session_for(paths, exe, measurement)`: core's Backend on any
/// Codex home with the engine the record names, checked; a session of the measurement's own methods there.
pub struct MeasureSessions {
    used: Used,
    measurement: Measurement,
}

struct Account(crate::codex::session::Session);

impl crate::codex::account::Session for Account {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, Fault> {
        crate::codex::session::Channel::call(&mut self.0, method, Some(params))
            .map_err(|error| Fault::new(error.class(), error.text()))
    }
}

impl Drop for Account {
    fn drop(&mut self) {
        crate::codex::session::Channel::exit(&mut self.0);
    }
}

impl MeasureSessions {
    fn checked(&self, home: Option<&Path>) -> Result<car_codex::transport::Backend, Fault> {
        let engine = self.used.engine().map_err(|raised| raised_fault(&raised))?;
        let mut made = engine.backend(home);
        made.compatible()
            .map_err(|error| Fault::new("AdapterError", &format!("{error:?}")))?;
        Ok(made)
    }
}

impl crate::codex::swap::BackendFor for MeasureSessions {
    fn backend(&self, home: &Path) -> Result<Box<dyn crate::codex::account::Backend + '_>, Fault> {
        self.checked(Some(home))
            .map(|made| Box::new(made) as Box<dyn crate::codex::account::Backend>)
    }
}

impl crate::codex::account::Opener for MeasureSessions {
    fn open(
        &self,
        home: Option<&Path>,
    ) -> Result<Box<dyn crate::codex::account::Session + '_>, Fault> {
        let backend = self.checked(home)?;
        let mut session =
            crate::codex::session::Session::new(backend, Some(self.measurement), None, Vec::new())
                .map_err(|error| Fault::new(error.class(), error.text()))?;
        crate::codex::session::Channel::enter(&mut session)
            .map_err(|error| Fault::new(error.class(), error.text()))?;
        Ok(Box::new(Account(session)))
    }
}

fn read_on(sessions: &MeasureSessions, home: &Path, method: &str) -> Res<Value> {
    use crate::codex::account::Opener;
    let mut session = sessions.open(Some(home)).map_err(fault_raised)?;
    session
        .call(method, Value::Object(Map::new()))
        .map_err(fault_raised)
}

/// The real sign-in file pictured: (its SHA-256, its mtime in ns), or None where it cannot be read.
fn picture(real: &Path) -> Option<(String, u128)> {
    let bytes = std::fs::read(real).ok()?;
    let modified = std::fs::metadata(real).ok()?.modified().ok()?;
    let ns = modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((
        car_machine::hash::hex(&car_machine::hash::sha256(&bytes)),
        ns,
    ))
}

/// The app main's pid, read afresh; None where the app does not run or it cannot be read.
fn app_main_pid(system: &dyn car_codex::system::System) -> Option<Value> {
    car_codex::pairing::forget_inventory();
    let rows = car_codex::pairing::inventory(system).ok()?;
    if !car_codex::pairing::app_running(system, &rows).ok()? {
        return None;
    }
    get(car_codex::pairing::app_main(system, &rows).ok()?, "pid").cloned()
}

/// `_profile_read(backend, paths, home)`: MPROFILE's hand.
fn profile_read(used: &Used, paths: &Paths, home: &Path) -> Res<Value> {
    use crate::codex::{authfile, swap};
    let sessions = MeasureSessions {
        used: used.clone(),
        measurement: Measurement::Mprofile,
    };
    let word = authfile::usable(home).map_err(fault_raised)?;
    let mut found = Map::new();
    found.insert(key("store_word"), text(word));
    if word != authfile::USABLE {
        return Ok(Value::Object(found));
    }
    let real = home.join(authfile::NAME);
    let system = car_codex::system::Platform::new();
    let signed_in = || -> Res<Option<Value>> {
        let reply = read_on(&sessions, home, swap::ACCOUNT_READ)?;
        crate::codex::account::identity(&crate::codex::account::parse(&reply)).map_err(fault_raised)
    };
    let store = crate::codex::live_profiles::live_profiles(Path::new(&paths.home));
    let Some(current) = signed_in()? else {
        return Ok(Value::Object(found));
    };
    let others = || -> Res<Vec<String>> {
        let mut listed = Vec::new();
        for each in store.ids() {
            let saved = store
                .get(&text(&each))
                .map_err(|error| fault_raised(error.into()))?;
            if !car_machine::pyval::eq(&email_lower(&Value::Object(saved))?, &current) {
                listed.push(each);
            }
        }
        Ok(listed)
    };
    let live = swap::Live::new();
    let world = live.world();
    if others()?.is_empty() {
        let added = swap::add_by_login(
            &world,
            &store,
            &sessions,
            &sessions,
            &super::account_runner::ProcessRunner,
            None,
        )
        .map_err(fault_raised)?;
        found.insert(key("added_by_login"), Value::Bool(added.is_some()));
    }
    let listed = others()?;
    let Some(first) = listed.first() else {
        found.insert(key("profile_given"), Value::Bool(false));
        return Ok(Value::Object(found));
    };
    let (before, app) = (picture(&real), app_main_pid(&system));
    let read =
        swap::read_profile(&world, &store, &text(first), &sessions, None).map_err(fault_raised)?;
    let (after, app_after) = (picture(&real), app_main_pid(&system));
    let field = |name: &str| read.get(name).cloned().unwrap_or(Value::Null);
    found.insert(key("profile_given"), Value::Bool(true));
    found.insert(
        key("account_read"),
        Value::Bool(matches!(field("present"), Value::Bool(true))),
    );
    found.insert(
        key("own_account"),
        Value::Bool(matches!(field("own"), Value::Bool(true))),
    );
    found.insert(
        key("usage_read"),
        Value::Bool(!matches!(field("available"), Value::Null)),
    );
    found.insert(key("real_file_unchanged"), Value::Bool(after == before));
    found.insert(
        key("app_unchanged"),
        match (app, app_after) {
            (Some(app), Some(app_after)) => Value::Bool(car_machine::pyval::eq(&app_after, &app)),
            _ => Value::Null,
        },
    );
    let still = signed_in()?;
    found.insert(
        key("real_still_signed_in"),
        Value::Bool(still.is_some_and(|still| car_machine::pyval::eq(&still, &current))),
    );
    Ok(Value::Object(found))
}

/// `restarts.Hands(paths, home=home, read=read)`: the product's hands with the probe's home and account read.
struct ProbeHands<'r> {
    live: crate::codex::restart::LiveHands,
    read: RefCell<&'r mut dyn FnMut() -> Res<Value>>,
}

impl crate::codex::restart::Hands for ProbeHands<'_> {
    fn system(&self) -> &dyn car_codex::system::System {
        self.live.system()
    }
    fn inventory(&self) -> Result<Vec<Value>, Fault> {
        self.live.inventory()
    }
    fn created(&self, pid: &Value) -> Result<Value, Fault> {
        self.live.created(pid)
    }
    fn ask_close(&self, pid: &Value, created: &Value) -> Result<Value, Fault> {
        self.live.ask_close(pid, created)
    }
    fn end_process(&self, pid: &Value, created: &Value) -> Result<Value, Fault> {
        self.live.end_process(pid, created)
    }
    fn newest_conversation(&self) -> Result<Value, Fault> {
        self.live.newest_conversation()
    }
    fn open(&self, link: &str) -> Result<Value, Fault> {
        self.live.open(link)
    }
    fn read(&self) -> Result<Value, Fault> {
        (self.read.borrow_mut())().map_err(|raised| raised_fault(&raised))
    }
    fn now(&self) -> f64 {
        self.live.now()
    }
    fn sleep(&self, seconds: f64) {
        self.live.sleep(seconds);
    }
}

fn probe_hands<'r>(
    paths: &Paths,
    home: &Path,
    read: &'r mut dyn FnMut() -> Res<Value>,
) -> ProbeHands<'r> {
    let mut live = crate::codex::restart::LiveHands::new(paths);
    live.home = home.to_string_lossy().into_owned();
    ProbeHands {
        live,
        read: RefCell::new(read),
    }
}

/// `restarts.busy(paths, source=LocalSource(home), store=_NoRecords())`: no records of core's, Windows' boot time.
fn busy_on(home: &Path) -> Result<Vec<&'static str>, Fault> {
    use crate::codex::restart::{self, Activity, BusyStore};
    struct NoRecords;
    impl BusyStore for NoRecords {
        fn pending(&self) -> Result<Vec<Value>, Fault> {
            Ok(Vec::new())
        }
        fn watcher_status(&self) -> Result<Value, Fault> {
            Ok(object(vec![(
                "booted_at",
                car_platform::ownprocess::booted_at().map_or(Value::Null, Value::Float),
            )]))
        }
    }
    struct Source(car_codex::source::LocalSource);
    impl Activity for Source {
        fn activity(&self, now: &Value, booted: &Value) -> Result<Value, Fault> {
            self.0
                .activity(&[], now, &Value::Float(3600.0), booted)
                .map(Value::Object)
                .map_err(|error| Fault::new("OSError", &format!("{error:?}")))
        }
    }
    // `LocalSource(Path(home))` is made before `busy` is called: what it raises leaves the hand (None), it is not the
    // source's error `busy` would answer `unknown` for.
    let source = car_codex::source::LocalSource::new(
        Arc::new(car_codex::system::PolicyOs),
        &home.to_string_lossy(),
        None,
    )
    .map(Source)
    .map_err(|error| Fault::new("OSError", &format!("{error:?}")))?;
    let source: Result<&dyn Activity, Fault> = Ok(&source);
    restart::busy(Ok(&NoRecords), source, &Value::Float(super::now()), false)
}

/// `codex_restart(home, read)`: MALR's hand - the card's busy rule on the probe's home, then the product's restart
/// with the probe's home and read.
pub fn codex_restart(
    paths: &Paths,
    home: Option<&Path>,
    read: &mut dyn FnMut() -> Res<Value>,
) -> Res<Value> {
    let Some(home) = home else {
        return Ok(Value::Object(Map::new()));
    };
    let busy = busy_on(home).map_err(fault_raised)?;
    if !busy.is_empty() {
        return Ok(object(vec![(
            "busy",
            Value::Array(busy.into_iter().map(text).collect()),
        )]));
    }
    let hands = probe_hands(paths, home, read);
    let (outcome, how) = crate::codex::restart::restart(&hands, None).map_err(fault_raised)?;
    Ok(object(vec![
        ("outcome", text(outcome)),
        ("how", how.map_or(Value::Null, text)),
    ]))
}

/// `_wait_for_look(home)`: whether the person said they looked (the file appeared) within MSWAP_LOOK_SECONDS; the
/// file taken away either way.
fn wait_for_look(home: &Path) -> bool {
    let marker = home.join(MSWAP_LOOK_FILE);
    let started = std::time::Instant::now();
    let looked = loop {
        if marker.exists() {
            break true;
        }
        if started.elapsed().as_secs_f64() >= MSWAP_LOOK_SECONDS {
            break false;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    };
    let _ = std::fs::remove_file(&marker);
    looked
}

fn home_of(arguments: &[Value]) -> Option<PathBuf> {
    arguments.first().and_then(text_of).map(PathBuf::from)
}

// ------------------------------------------------------------------------------------------------ the builders
/// The product's [`Live`]: the measurements' seams over this PC, for the installation whose `app` is `project_root`.
pub struct SystemLive {
    pub project_root: PathBuf,
    /// The engine of the backend this Live made last (the record's), which its factory, CLI and hands use.
    engine: Option<Engine>,
}

impl SystemLive {
    pub fn new(project_root: &Path) -> SystemLive {
        SystemLive {
            project_root: project_root.to_path_buf(),
            engine: None,
        }
    }

    fn used(&self, backend: Option<&BackendView>, paths: &Paths) -> Used {
        Used {
            engine: backend.and(self.engine.clone()),
            paths: paths.clone(),
        }
    }
}

impl Live for SystemLive {
    fn backend(&mut self, paths: &Paths) -> Res<BackendView> {
        let made = live_backend(paths)?;
        self.engine = Some(Engine::of(&made));
        Ok(view_of(made))
    }

    fn session_factory(
        &mut self,
        paths: &Paths,
        backend: Option<&BackendView>,
    ) -> Box<dyn SessionFactory> {
        Box::new(LiveFactory {
            used: self.used(backend, paths),
        })
    }

    fn launcher(&mut self, _paths: &Paths) -> Look {
        let root = self.project_root.clone();
        Box::new(move || {
            let src = root.join("src").to_string_lossy().into_owned();
            let mut chain = SystemChain::new(&root);
            crate::codex::wmi_escape::probe(&mut chain, &src)
                .map(|facts| facts_value(&facts))
                .map_err(|raised| Raised::Other(raised.0.into()))
        })
    }

    fn route(
        &mut self,
        backend: Option<&BackendView>,
        paths: &Paths,
    ) -> Option<crate::measure::RouteMaker> {
        let used = self.used(backend, paths);
        Some(Box::new(move || {
            used.engine().map(|engine| engine.backend(None))
        }))
    }

    fn cli(&mut self, backend: Option<&BackendView>, paths: &Paths) -> Cli {
        let used = self.used(backend, paths);
        Box::new(move |arguments: &[String]| {
            let engine = used.engine()?;
            let mut argv = vec![engine.codex_exe];
            argv.extend(arguments.iter().cloned());
            Ok(run_engine(argv, None, false, CLI_HELP_SECONDS)
                .map_or(Value::Null, |(code, printed)| answer_of(code, &printed)))
        })
    }

    fn ipc(&mut self) -> Look {
        Box::new(|| {
            let found =
                car_platform::ipc_pipe::look(car_platform::ipc_pipe::DESKTOP_PIPE, IPC_WAIT_MS);
            Ok(object(vec![
                ("exists", Value::Bool(found.exists)),
                ("opened", Value::Bool(found.opened)),
                ("frame_read", Value::Bool(found.frame_read)),
                ("no_answer", Value::Bool(found.no_answer)),
            ]))
        })
    }

    fn hands(&mut self, backend: Option<&BackendView>, paths: &Paths) -> BTreeMap<String, Hand> {
        let used = self.used(backend, paths);
        let mut hands: BTreeMap<String, Hand> = BTreeMap::new();
        let given = used.clone();
        hands.insert(
            "auto_check".into(),
            Box::new(move |_: &[Value]| {
                let engine = given.engine()?;
                let world = crate::autocheck::World {
                    system: Arc::clone(&engine.system),
                    product_version: engine.product_version.clone(),
                };
                Ok(crate::autocheck::probe_engine(&world, &engine.codex_exe))
            }),
        );
        hands.insert(
            "open_link".into(),
            Box::new(|arguments: &[Value]| {
                let thread = arguments.first().cloned().unwrap_or(Value::Null);
                let Some(link) = car_surface::codex_link::codex_thread_uri(&thread) else {
                    return Ok(Value::Bool(false));
                };
                let root = std::env::var("SystemRoot").ok();
                car_surface::codex_link::open_in_codex(
                    &text(&link),
                    root.as_deref(),
                    &car_surface::seam::SystemLaunch,
                )
                .map(Value::Bool)
                .map_err(|class| Raised::Other(class.into()))
            }),
        );
        hands.insert(
            "power".into(),
            Box::new(|_: &[Value]| Ok(power_look_with(&mut SystemPower))),
        );
        hands.insert(
            "wake_after".into(),
            Box::new(|arguments: &[Value]| {
                let seconds = seconds_of(arguments.first())?;
                let bound = seconds_of(arguments.get(1))?;
                wake_after_with(&mut SystemPower, seconds, bound)
            }),
        );
        let given = used.clone();
        hands.insert(
            "scratch_cli".into(),
            Box::new(move |arguments: &[Value]| {
                let home = arguments.first().and_then(text_of).unwrap_or_default();
                let listed = match arguments.get(1) {
                    Some(Value::Array(items)) => items
                        .iter()
                        .map(|each| text_of(each).unwrap_or_default())
                        .collect(),
                    _ => Vec::new(),
                };
                let Ok(engine) = given.engine() else {
                    return Ok(Value::Null);
                };
                let mut argv = vec![engine.codex_exe];
                argv.extend(listed);
                Ok(run_engine(
                    argv,
                    Some(environment_with_home(&home)),
                    true,
                    SCRATCH_CLI_SECONDS,
                )
                .map_or(Value::Null, |(code, printed)| answer_of(code, &printed)))
            }),
        );
        let given = used.clone();
        hands.insert(
            "anchor_request".into(),
            Box::new(move |_: &[Value]| {
                let engine = given.engine()?;
                let folder = crate::autocheck::mkdtemp("car-manchor-")
                    .map_err(|_| Raised::Other("OSError".into()))?;
                let backend = engine.backend(None);
                let Ok(child) = crate::engine::anchor::start_request(&backend, &folder, false)
                else {
                    return Ok(Value::Null);
                };
                let finished =
                    crate::engine::anchor::finish_request(child, crate::engine::anchor::TIMEOUT);
                let empty = folder_is_empty(&folder)?;
                Ok(finished_value(&finished, empty))
            }),
        );
        let stopping = paths.clone();
        hands.insert(
            "stop_hook".into(),
            Box::new(move |_: &[Value]| {
                let env = |name: &str| std::env::var(name).ok();
                let os = car_codex::system::Platform::new().config;
                let home = crate::codex::inuse::home(Some(&stopping.home), &env, &os)
                    .map_err(|class| Raised::Other(class.into()))?;
                let declared = crate::control::hookplugin::present(
                    &stopping,
                    Some(Path::new(&home)),
                    &crate::hook::format::FORMAT,
                );
                let mut commands = crate::control::hookplugin::ours(&stopping);
                commands.sort();
                Ok(object(vec![
                    ("declared", Value::Bool(declared)),
                    (
                        "commands",
                        Value::Array(commands.iter().map(|each| text(each)).collect()),
                    ),
                ]))
            }),
        );
        hands.insert(
            "steer_ipc".into(),
            Box::new(|arguments: &[Value]| {
                let at = |index: usize| arguments.get(index).cloned().unwrap_or(Value::Null);
                let mut ids = car_platform::ipc_pipe::uuid4;
                Ok(text(crate::codex::ipc::steer_turn(
                    &at(0),
                    &at(1),
                    &at(2),
                    None,
                    None,
                    &mut ids,
                )))
            }),
        );
        hands.insert(
            "m4_hook_note".into(),
            Box::new(|_: &[Value]| {
                // `except OSError: return []`: no usable temporary folder is FileNotFoundError.
                let Ok(mut path) = gettempdir() else {
                    return Ok(Value::Array(Vec::new()));
                };
                for part in M4_HOOK_NOTE {
                    path.push(part);
                }
                match std::fs::read(&path) {
                    Ok(bytes) => hook_notes(&bytes).map(Value::Array),
                    Err(_) => Ok(Value::Array(Vec::new())),
                }
            }),
        );
        let (given, reading) = (used.clone(), paths.clone());
        hands.insert(
            "profile_read".into(),
            Box::new(move |arguments: &[Value]| match home_of(arguments) {
                Some(home) => profile_read(&given, &reading, &home),
                None => Ok(Value::Object(Map::new())),
            }),
        );
        let (given, swapping) = (used, paths.clone());
        hands.insert(
            "account_swap".into(),
            Box::new(move |arguments: &[Value]| match home_of(arguments) {
                Some(home) => account_swap(&given, &swapping, &home),
                None => Ok(Value::Object(Map::new())),
            }),
        );
        hands
    }

    fn restart(&mut self, _backend: Option<&BackendView>, paths: &Paths) -> Option<RestartHand> {
        let paths = paths.clone();
        Some(Box::new(
            move |home: Option<&Path>, read: &mut dyn FnMut() -> Res<Value>| {
                codex_restart(&paths, home, read)
            },
        ))
    }

    fn product_version(&self) -> String {
        car_config::codex::version(&self.project_root.to_string_lossy(), &mut |_| {})
    }

    fn windows_build(&self) -> Option<String> {
        car_platform::measurehands::windows_build()
    }
}

/// The runtime's measurement seams of an installed edition: none given, the live builders handed in (the reference's
/// `Runtime(paths)` with no `measure_*=`), the evidence where the package's records are.
pub fn measuring(project_root: &Path) -> crate::runtime::measurement::Measuring {
    crate::runtime::measurement::Measuring {
        live: Some(Box::new(SystemLive::new(project_root))),
        ..crate::runtime::measurement::Measuring::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        calls: Vec<String>,
        scheme_code: u32,
        read_codes: (u32, u32),
        status: Option<u8>,
        capabilities: Option<(bool, bool)>,
        timer: isize,
        set: bool,
        waited: u32,
        walls: Vec<f64>,
        unbiased: Vec<f64>,
    }

    impl PowerHands for Fake {
        fn active_scheme(&mut self) -> (u32, Option<car_platform::wake::Scheme>) {
            self.calls.push("active_scheme".into());
            (
                self.scheme_code,
                Some(car_platform::wake::Scheme {
                    pointer: 7,
                    guid: 1,
                }),
            )
        }
        fn read_wake(&mut self, dc: bool, _: &car_platform::wake::Scheme) -> (u32, u32) {
            self.calls.push(format!("read {dc}"));
            if dc {
                (self.read_codes.1, 0)
            } else {
                (self.read_codes.0, 2)
            }
        }
        fn local_free(&mut self, scheme: &car_platform::wake::Scheme) {
            self.calls.push(format!("free {}", scheme.pointer));
        }
        fn power_status(&mut self) -> Option<u8> {
            self.status
        }
        fn capabilities(&mut self) -> Option<(bool, bool)> {
            self.capabilities
        }
        fn create_timer(&mut self) -> isize {
            self.calls.push("create".into());
            self.timer
        }
        fn set_timer(&mut self, timer: isize, due: i64) -> bool {
            self.calls.push(format!("set {timer} {due}"));
            self.set
        }
        fn wait(&mut self, timer: isize, millis: u32) -> u32 {
            self.calls.push(format!("wait {timer} {millis}"));
            self.waited
        }
        fn cancel_and_close(&mut self, timer: isize) {
            self.calls.push(format!("close {timer}"));
        }
        fn wall(&mut self) -> f64 {
            self.walls.remove(0)
        }
        fn unbiased(&mut self) -> f64 {
            self.unbiased.remove(0)
        }
    }

    fn keys(found: &Value) -> Vec<String> {
        match found {
            Value::Object(map) => map
                .iter()
                .map(|(name, _)| car_machine::pytext::py_str(&Value::Str(name.clone())))
                .collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn the_power_look_leaves_out_what_cannot_be_read() {
        let mut all = Fake {
            status: Some(0),
            capabilities: Some((true, false)),
            ..Fake::default()
        };
        let found = power_look_with(&mut all);
        assert_eq!(
            keys(&found),
            [
                "wake_ac",
                "wake_dc",
                "on_battery",
                "lid_present",
                "modern_standby"
            ]
        );
        assert_eq!(get(&found, "wake_ac"), Some(&Value::from(2i64)));
        assert_eq!(get(&found, "on_battery"), Some(&Value::Bool(true)));
        assert_eq!(
            all.calls,
            ["active_scheme", "read false", "read true", "free 7"]
        );
        let mut none = Fake {
            scheme_code: 5,
            status: Some(255),
            ..Fake::default()
        };
        assert!(keys(&power_look_with(&mut none)).is_empty());
        assert_eq!(none.calls, ["active_scheme"]);
        let mut half = Fake {
            read_codes: (0, 87),
            status: Some(1),
            ..Fake::default()
        };
        let found = power_look_with(&mut half);
        assert_eq!(keys(&found), ["wake_ac", "on_battery"]);
        assert_eq!(get(&found, "on_battery"), Some(&Value::Bool(false)));
    }

    #[test]
    fn the_wake_timer_is_set_waited_for_and_always_closed() {
        let mut none = Fake::default();
        let found = wake_after_with(&mut none, 120.0, 900.0).unwrap();
        assert_eq!(get(&found, "set"), Some(&Value::Bool(false)));
        assert_eq!(get(&found, "late_seconds"), Some(&Value::Null));
        assert_eq!(none.calls, ["create"]);
        let mut refused = Fake {
            timer: 9,
            walls: vec![100.0],
            unbiased: vec![5.0],
            ..Fake::default()
        };
        let found = wake_after_with(&mut refused, 1.5, 900.0).unwrap();
        assert_eq!(get(&found, "set"), Some(&Value::Bool(false)));
        assert_eq!(refused.calls, ["create", "set 9 -15000000", "close 9"]);
        let mut fired = Fake {
            timer: 9,
            set: true,
            walls: vec![100.0, 230.0],
            unbiased: vec![5.0, 25.0],
            ..Fake::default()
        };
        let found = wake_after_with(&mut fired, 120.0, 900.5).unwrap();
        assert_eq!(get(&found, "fired"), Some(&Value::Bool(true)));
        assert_eq!(get(&found, "slept_seconds"), Some(&Value::Float(110.0)));
        assert_eq!(get(&found, "late_seconds"), Some(&Value::Float(10.0)));
        assert_eq!(fired.calls[2], "wait 9 900500");
        assert_eq!(fired.calls.last().map(String::as_str), Some("close 9"));
        let mut late = Fake {
            timer: 3,
            set: true,
            waited: 258,
            walls: vec![0.0, 1.0],
            unbiased: vec![0.0, 2.0],
            ..Fake::default()
        };
        let found = wake_after_with(&mut late, 120.0, 1.0).unwrap();
        assert_eq!(get(&found, "fired"), Some(&Value::Bool(false)));
        assert_eq!(get(&found, "slept_seconds"), Some(&Value::Float(0.0)));
        assert_eq!(get(&found, "late_seconds"), Some(&Value::Null));
        let mut odd = Fake {
            timer: 4,
            walls: vec![0.0],
            unbiased: vec![0.0],
            ..Fake::default()
        };
        assert!(wake_after_with(&mut odd, f64::INFINITY, 1.0).is_err());
        assert_eq!(odd.calls, ["create", "close 4"]);
        assert!(seconds_of(Some(&text("x"))).is_err());
        assert_eq!(seconds_of(Some(&Value::from(120i64))).unwrap(), 120.0);
    }

    #[test]
    fn what_the_hands_make_of_their_answers() {
        assert_eq!(stdout_text(b"a\r\nb\rc\n\xff"), "a\nb\nc\n\u{fffd}");
        assert_eq!(answer_of(0, b"help"), text("help"));
        assert_eq!(answer_of(1, b"help"), Value::Null);
        let facts = crate::codex::wmi_escape::Facts {
            started: true,
            in_job: Some(false),
            job_kills_on_close: None,
            kill_on_close: true,
            survived: false,
        };
        let found = facts_value(&facts);
        assert_eq!(
            keys(&found),
            [
                "started",
                "in_job",
                "job_kills_on_close",
                "kill_on_close",
                "survived"
            ]
        );
        assert_eq!(get(&found, "job_kills_on_close"), Some(&Value::Null));
        let finished = crate::engine::anchor::Finished {
            timed_out: false,
            code: Some(0),
            tokens: [Some(10), None, Some(3)],
            refused: false,
        };
        let found = finished_value(&finished, true);
        assert_eq!(
            keys(&found),
            [
                "end",
                "code",
                "input",
                "cached",
                "output",
                "refused",
                "folder_empty_after"
            ]
        );
        assert_eq!(get(&found, "end"), Some(&text("exited")));
        assert_eq!(get(&found, "cached"), Some(&Value::Null));
        let notes = hook_notes(b"{\"a\": 1}\n\nnot json\r\n[1]\r2\n").unwrap();
        assert_eq!(notes.len(), 3);
        assert!(hook_notes(b"\xff\n").is_err());
        assert!(hook_notes(b"").unwrap().is_empty());
    }

    #[test]
    fn the_session_config_and_what_was_raised() {
        assert_eq!(
            config_for(Measurement::M6b, None).len(),
            crate::codex::headless::HEADLESS_CONFIG.len()
        );
        assert!(config_for(Measurement::M2, None).is_empty());
        assert!(config_for(Measurement::M6b, Some(Vec::new())).is_empty());
        let given = vec![("a".to_owned(), "b".to_owned())];
        assert_eq!(config_for(Measurement::Mb2, Some(given.clone())), given);
        assert_eq!(
            raised_of(&car_codex::errors::Error::Adapter("x")).class(),
            "AdapterError"
        );
        assert_eq!(
            raised_of(&car_codex::errors::Error::Python("KeyError")).class(),
            "KeyError"
        );
        assert_eq!(raised_of(&car_codex::errors::Error::Os).class(), "OSError");
        assert_eq!(
            backend_raised(BackendError::Check("engine".into())).class(),
            "AdapterError"
        );
        assert_eq!(
            backend_raised(BackendError::Config("bad".into())).class(),
            "ConfigError"
        );
        assert_eq!(
            backend_raised(BackendError::Raised("OSError")).class(),
            "OSError"
        );
        assert_eq!(
            email_lower(&object(vec![("email", text("A@B.Example"))])).unwrap(),
            text("a@b.example")
        );
        assert_eq!(
            email_lower(&object(vec![("email", Value::Null)])).unwrap(),
            text("")
        );
        assert_eq!(email_lower(&object(vec![])).unwrap(), text(""));
        assert!(email_lower(&object(vec![("email", Value::from(3i64))])).is_err());
    }

    #[test]
    fn the_live_builders_hand_every_named_hand_and_a_shared_factory() {
        let base = std::env::temp_dir().join(format!("car-adv-measuring-{}", std::process::id()));
        let env = |name: &str| match name {
            "USERPROFILE" | "HOME" => Some(base.to_string_lossy().into_owned()),
            _ => None,
        };
        let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
        let paths = Paths::new(Some(&base.to_string_lossy()), "", &env, os).expect("paths");
        let mut live = SystemLive::new(&base);
        let names: Vec<String> = live.hands(None, &paths).into_keys().collect();
        assert_eq!(
            names,
            [
                "account_swap",
                "anchor_request",
                "auto_check",
                "m4_hook_note",
                "open_link",
                "power",
                "profile_read",
                "scratch_cli",
                "steer_ipc",
                "stop_hook",
                "wake_after"
            ]
        );
        assert!(live.restart(None, &paths).is_some());
        let mut factory = live.session_factory(&paths, None);
        assert!(factory.takes_home() && factory.takes_config());
        assert!(factory.shared().is_some());
        let measuring = measuring(&base);
        assert!(
            measuring.live.is_some()
                && measuring.session_factory.is_none()
                && measuring.evidence_dir.is_none()
        );
    }

    #[test]
    fn mws_chain_names_the_installations_measurement_program_and_starts_nothing_without_it() {
        use crate::codex::wmi_escape::{Chain, Facts, ROLE_PROGRAM, Route};
        let base = std::env::temp_dir().join(format!("car-mw-chain-{}", std::process::id()));
        let app = base.join("app");
        std::fs::create_dir_all(app.join("bin")).unwrap();
        assert_eq!(role_program(&app), app.join("bin").join(ROLE_PROGRAM));
        let mut chain = SystemChain::new(&app);
        assert_eq!(chain.route(), Route::Role);
        assert_eq!(chain.launcher(), None);
        assert_eq!(
            crate::codex::wmi_escape::probe(&mut chain, "").unwrap(),
            Facts::default()
        );
        std::fs::write(app.join("bin").join(ROLE_PROGRAM), b"").unwrap();
        assert!(chain.launcher().unwrap().ends_with(ROLE_PROGRAM));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// REVIEW-adv2 P1: an account read that raised inside MSWAP's switch is carried out as it was raised (its class and
    /// code), never read as the unknown account.
    #[test]
    fn a_read_that_raised_leaves_the_switch_as_it_was_raised() {
        let carried = Carried::default();
        let raised = Raised::Adapter {
            class: "AdapterError".into(),
            method: None,
            code: text("no_backend"),
        };
        let fault = carried
            .read(Err(raised.clone()))
            .expect_err("the read's raise is the read's answer");
        assert_eq!(fault.class, "AdapterError");
        assert!(
            matches!(carried.out(fault), Raised::Adapter { code, .. } if code == text("no_backend"))
        );
        // What the switch itself raises (a store's error) is its own, and the kept raise is gone once used.
        assert!(
            matches!(carried.out(Fault::new("OSError", "x")), Raised::Other(class) if class == "OSError")
        );
        assert!(carried.read(Ok(Value::Null)).is_ok());
        // A class that is not the read's is not given the read's raise.
        let _ = carried.read(Err(raised));
        assert!(
            matches!(carried.out(Fault::new("ValueError", "x")), Raised::Other(class) if class == "ValueError")
        );
    }

    /// REVIEW-adv2: `not any(folder.iterdir())` raises where the folder cannot be listed - the hand answers None - and
    /// answers by what is in it where it can.
    #[test]
    fn the_anchor_folder_that_cannot_be_listed_is_a_raise_not_a_folder_with_something_in_it() {
        let base =
            std::env::temp_dir().join(format!("car-adv-anchor-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        assert!(matches!(folder_is_empty(&base), Ok(true)));
        std::fs::write(base.join("left"), b"x").unwrap();
        assert!(matches!(folder_is_empty(&base), Ok(false)));
        let gone = base.join("gone");
        assert!(
            matches!(folder_is_empty(&gone), Err(Raised::Other(class)) if class == "FileNotFoundError")
        );
        assert!(matches!(
            folder_is_empty(&base.join("left")),
            Err(Raised::Other(class)) if class == "NotADirectoryError" || class == "OSError"
        ));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// `subprocess.run(..., timeout=)`: a child past the limit is killed and answers None, one that ends in time answers
    /// its exit code and what it printed. (The reference then waits, without a limit, for a program the child started
    /// that holds the pipe: `run_engine` joins its readers as that does. Not shown here: a grandchild of cmd.exe or of
    /// any std-spawned child never inherits std's pipe - measured, GROUNDWORK "Seat adv2fix" - so no program at hand
    /// can hold it.) PING.EXE asks loopback only.
    #[test]
    fn a_child_past_the_limit_answers_none_and_one_in_time_its_output() {
        let argv =
            |words: &[&str]| -> Vec<String> { words.iter().map(|word| word.to_string()).collect() };
        let started = std::time::Instant::now();
        let answer = run_engine(
            argv(&["PING.EXE", "-n", "30", "127.0.0.1"]),
            None,
            true,
            1.0,
        );
        assert!(answer.is_none());
        assert!(started.elapsed().as_secs_f64() < 20.0);
        let answer = run_engine(argv(&["cmd.exe", "/d", "/c", "echo ok"]), None, true, 30.0);
        let printed = answer.map(|(code, printed)| (code, stdout_text(&printed)));
        assert_eq!(printed, Some((0, String::from("ok\n"))));
    }
}
