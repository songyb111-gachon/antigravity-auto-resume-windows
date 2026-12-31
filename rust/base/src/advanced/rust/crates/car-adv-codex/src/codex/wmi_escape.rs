//! `codex/wmi_escape.py`: measurement MW's launcher - re-prove that a process can leave Codex's kind of job through WMI
//! (seat adv72d). **Never run by a seat or a test** (P7-DESIGN section 4): the diff compares what it would start and
//! ask, through a stand-in [`Chain`], and starts nothing.
//!
//! The chain, as the reference runs it: a job object with KILL_ON_JOB_CLOSE and no breakaway; a helper started
//! suspended (`CREATE_NO_WINDOW | CREATE_SUSPENDED`), assigned to the job and resumed; the helper asks WMI
//! `Win32_Process.Create` (through `pwsh.run`, [`WMI_SCRIPT`], ShowWindow = 0, never CreateFlags) to start the heartbeat,
//! which lands outside the job and writes its job words; the job is closed; the heartbeat must still be alive. Only
//! booleans are kept ([`Facts`]).
//!
//! What is the reference's own interpreter - `startup.python_launcher()`, the bootstrap file, the import roots - is a
//! parameter here ([`Route`], [`Launch`]): the reference's route ([`Route::Python`]) names pythonw and its two-line
//! bootstrap ([`BOOTSTRAP`]); the Rust edition's ([`Route::Role`], seat mwhelper) names the windowless measurement
//! program [`ROLE_PROGRAM`] (car-adv-bin, GUI subsystem as pythonw is), whose own `helper` and `heartbeat` roles are
//! [`role`], [`helper_main`] and [`heartbeat_main`] over [`RoleHands`]. The Rust route writes no bootstrap (there is no
//! interpreter to hand off to) and hands on no import roots; every other step, file, flag, timeout and fact is the
//! reference's. car-adv's `product::measuring::SystemChain` fills [`Chain`] with car-platform's job and process calls
//! and `SystemRoleHands` fills [`RoleHands`]; the diffs' stand-ins record every call.

use std::sync::{Mutex, PoisonError};

use car_machine::json::{Map, Value};
use car_platform::cmdline::quote_argument;
use car_platform::paths::pathlib_text;
use car_platform::startup::NO_REMOTE_DEBUG;

/// Started suspended so the helper is in the job before it fires WMI; it does not void CREATE_NO_WINDOW.
pub const CREATE_SUSPENDED: u32 = 0x0000_0004;
/// `subprocess.CREATE_NO_WINDOW` (core's `win/kernel.NO_WINDOW`).
pub const NO_WINDOW: u32 = 0x0800_0000;
/// `win/kernel.JOB_KILL_ON_CLOSE`.
pub const JOB_KILL_ON_CLOSE: u32 = 0x2000;
pub const JOB_EXTENDED_LIMIT_INFORMATION: i32 = 9;
pub const HEARTBEAT_SECONDS: f64 = 30.0;
pub const HELPER_SECONDS: f64 = 12.0;
pub const WMI_TIMEOUT: f64 = 30.0;
pub const SETTLE_SECONDS: f64 = 3.0;
/// SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, `_alive`'s access.
pub const ALIVE_ACCESS: u32 = 0x0010_0000 | 0x1000;
pub const PROCESS_TERMINATE: u32 = 0x0001;
pub const PROCESS_ALL_ACCESS: u32 = 0x1F_0FFF;
pub const WAIT_TIMEOUT: u32 = 0x0000_0102;
/// The module's waits as a test has them patched (`patch.object(wmi_escape, "_HEARTBEAT_SECONDS", 0.0)`): a test seam of
/// the advanced proxy (seat proxy5d), read at each use as the reference reads its module's globals. Nothing in the
/// product sets it ([`tune`]), so every use is the constant above there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuned {
    pub heartbeat_seconds: f64,
    pub helper_seconds: f64,
    pub wmi_timeout: f64,
    pub settle_seconds: f64,
}

impl Tuned {
    pub const SHIPPED: Tuned = Tuned {
        heartbeat_seconds: HEARTBEAT_SECONDS,
        helper_seconds: HELPER_SECONDS,
        wmi_timeout: WMI_TIMEOUT,
        settle_seconds: SETTLE_SECONDS,
    };
}

static TUNED: Mutex<Option<Tuned>> = Mutex::new(None);

/// From now on these waits (None: the shipped ones); the ones before, for the caller to put back.
pub fn tune(found: Option<Tuned>) -> Option<Tuned> {
    std::mem::replace(
        &mut *TUNED.lock().unwrap_or_else(PoisonError::into_inner),
        found,
    )
}

/// The waits in force.
pub fn tuned() -> Tuned {
    TUNED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .unwrap_or(Tuned::SHIPPED)
}

/// The temporary folder's prefix (`tempfile.mkdtemp(prefix=...)`).
pub const WORKDIR_PREFIX: &str = "car-mw-";

/// The WMI create, a constant `pwsh.run` script; the command line arrives as an environment variable.
pub const WMI_SCRIPT: &str = concat!(
    "\n$cmd = $env:",
    car_config::product_text!(env_arg),
    "HEARTBEAT_CMD\n$startup = New-CimInstance -Namespace root/cimv2 -ClassName Win32_ProcessStartup -ClientOnly -Property @{ ShowWindow = [uint16]0 }\n$r = Invoke-CimMethod -Namespace root/cimv2 -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $cmd; ProcessStartupInformation = $startup }\nif ($null -eq $r -or $r.ReturnValue -ne 0) { exit 3 }\nexit 0\n"
);

/// The reference route's bootstrap file: the import roots on the path, then the module's own role.
pub const BOOTSTRAP: &str = concat!(
    "import os, sys\nsys.path[:0] = sys.argv[2].split(os.pathsep)\nfrom ",
    car_config::product_text!(advanced_package),
    ".codex import wmi_escape\nwmi_escape._role(sys.argv[1], sys.argv[2], sys.argv[3:])\n"
);

/// The value `pwsh.run` is handed the command line under.
pub const HEARTBEAT_VALUE: &str = "HEARTBEAT_CMD";

/// The Rust edition's windowless measurement program, beside the core in `<home>\app\bin` (car-adv-bin's
/// `codex-auto-resume-measure`): it plays the helper and the heartbeat where the reference started pythonw.
pub const ROLE_PROGRAM: &str = car_config::names::MEASURE;
/// `_role`'s two words.
pub const HELPER_ROLE: &str = "helper";
pub const HEARTBEAT_ROLE: &str = "heartbeat";
/// The heartbeat's record in the scratch folder, and the name it is written under first.
pub const HEARTBEAT_FILE: &str = "heartbeat.json";
pub const TEMPORARY_SUFFIX: &str = ".tmp";

/// Which program plays the helper and the heartbeat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The reference's: `startup.python_launcher()` with `NO_REMOTE_DEBUG`, the bootstrap file and the import roots.
    Python,
    /// The Rust edition's: [`ROLE_PROGRAM`]'s own roles; no bootstrap, no import roots.
    Role,
}

/// What starts the helper and the heartbeat: the launcher, the options after it, and the import roots handed on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub launcher: String,
    pub options: Vec<String>,
    pub src_paths: String,
}

impl Launch {
    /// The reference's route: pythonw with `NO_REMOTE_DEBUG`.
    pub fn python(launcher: &str, src_paths: &str) -> Launch {
        Launch {
            launcher: launcher.to_owned(),
            options: NO_REMOTE_DEBUG
                .iter()
                .map(|each| (*each).to_owned())
                .collect(),
            src_paths: src_paths.to_owned(),
        }
    }
}

/// The helper's argv: `[launcher, *options, bootstrap, "helper", src_paths, workdir, launcher, bootstrap]`.
pub fn helper_argv(launch: &Launch, bootstrap: &str, workdir: &str) -> Vec<String> {
    let mut argv = vec![launch.launcher.clone()];
    argv.extend(launch.options.iter().cloned());
    argv.extend([
        bootstrap.to_owned(),
        "helper".to_owned(),
        launch.src_paths.clone(),
        workdir.to_owned(),
        launch.launcher.clone(),
        bootstrap.to_owned(),
    ]);
    argv
}

/// The Rust route's helper argv: `[program, "helper", workdir, program]` - the reference's minus the interpreter's
/// options, the bootstrap and the import roots (the helper is handed the program it starts the heartbeat with, as the
/// reference's is handed pythonw).
pub fn role_helper_argv(program: &str, workdir: &str) -> Vec<String> {
    vec![
        program.to_owned(),
        HELPER_ROLE.to_owned(),
        workdir.to_owned(),
        program.to_owned(),
    ]
}

/// The Rust route's heartbeat tokens: `[program, "heartbeat", os.path.join(workdir, "heartbeat.json")]`.
pub fn role_heartbeat_tokens(program: &str, workdir: &str) -> Vec<String> {
    vec![
        program.to_owned(),
        HEARTBEAT_ROLE.to_owned(),
        os_path_join(workdir, HEARTBEAT_FILE),
    ]
}

/// The Rust route's `HEARTBEAT_CMD`: every token of [`role_heartbeat_tokens`] quoted always, joined by a space.
pub fn role_heartbeat_command_line(program: &str, workdir: &str) -> String {
    role_heartbeat_tokens(program, workdir)
        .iter()
        .map(|token| quote_argument(token))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `os.path.join(workdir, "heartbeat.json")`, as the helper names the heartbeat's record.
fn os_path_join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        return name.to_owned();
    }
    if folder.ends_with(['\\', '/']) || (folder.len() == 2 && folder.ends_with(':')) {
        return format!("{folder}{name}");
    }
    format!("{folder}\\{name}")
}

/// What the helper hands `pwsh.run`: the heartbeat's command line (`HEARTBEAT_CMD`), every token quoted always.
pub fn heartbeat_command_line(
    launcher: &str,
    options: &[String],
    bootstrap: &str,
    src_paths: &str,
    workdir: &str,
) -> String {
    let out = os_path_join(workdir, "heartbeat.json");
    let mut tokens: Vec<String> = vec![launcher.to_owned()];
    tokens.extend(options.iter().cloned());
    tokens.extend([
        bootstrap.to_owned(),
        "heartbeat".to_owned(),
        src_paths.to_owned(),
        out,
    ]);
    tokens
        .iter()
        .map(|token| quote_argument(token))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `_heartbeat_main`'s record, as `json.dump` writes it: `{"pid": ..., "in_job": ..., "kill_on_close": ...}`.
pub fn heartbeat_record(pid: i64, in_job: &Value, kill_on_close: &Value) -> String {
    let mut map = Map::new();
    map.insert("pid".into(), Value::from(pid));
    map.insert("in_job".into(), in_job.clone());
    map.insert("kill_on_close".into(), kill_on_close.clone());
    car_machine::json::to_string(&Value::Object(map), &car_machine::json::Options::new())
        .unwrap_or_default()
}

/// What the probe reports: content-free booleans.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub started: bool,
    pub in_job: Option<bool>,
    pub job_kills_on_close: Option<bool>,
    pub kill_on_close: bool,
    pub survived: bool,
}

/// What a step of the chain raised: the probe lets it out, after its cleanup, as the reference does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raised(pub &'static str);

/// A handle, 0 for none.
pub type Handle = isize;

/// Everything the chain asks of Windows and of the process: the kernel calls `_kernel()` makes, starting the helper,
/// resuming it, the heartbeat's record, the clock, and the scratch folder. The diff's stand-in records each call.
pub trait Chain {
    /// Which program plays the helper and the heartbeat: the reference's pythonw unless the chain says otherwise.
    fn route(&self) -> Route {
        Route::Python
    }
    /// `os.name == "nt"`.
    fn windows(&self) -> bool;
    /// `startup.python_launcher()`, or None where it raises; on [`Route::Role`], [`ROLE_PROGRAM`] where it is there.
    fn launcher(&mut self) -> Option<String>;
    /// `tempfile.mkdtemp(prefix="car-mw-")`.
    fn make_workdir(&mut self, prefix: &str) -> Result<String, Raised>;
    /// `Path(...).write_text(text, encoding="utf-8")`.
    fn write_text(&mut self, path: &str, text: &str) -> Result<(), Raised>;
    fn create_job_object(&mut self) -> Handle;
    fn set_information_job_object(&mut self, job: Handle, class: i32, limit_flags: u32) -> bool;
    fn assign_process_to_job_object(&mut self, job: Handle, process: Handle) -> bool;
    fn open_process(&mut self, access: u32, inherit: bool, pid: i64) -> Handle;
    fn terminate_process(&mut self, process: Handle, code: u32) -> bool;
    fn wait_for_single_object(&mut self, handle: Handle, millis: u32) -> u32;
    fn close_handle(&mut self, handle: Handle) -> bool;
    /// `subprocess.Popen(argv, creationflags=flags, ...)`: the child's pid.
    fn spawn(&mut self, argv: &[String], flags: u32) -> Result<i64, Raised>;
    /// `helper.wait(timeout=...)`: Err where it did not end in time.
    fn wait_child(&mut self, pid: i64, timeout: f64) -> Result<(), Raised>;
    /// `NtResumeProcess(handle)`.
    fn resume_process(&mut self, process: Handle);
    /// `_await_json(path, timeout)`: the heartbeat's record once whole, or None.
    fn await_json(&mut self, path: &str, timeout: f64) -> Option<Value>;
    fn sleep(&mut self, seconds: f64);
    /// `shutil.rmtree(directory, ignore_errors=True)`.
    fn remove(&mut self, directory: &str);
}

/// `_alive(k, pid)`.
pub fn alive(chain: &mut dyn Chain, pid: i64) -> bool {
    let handle = chain.open_process(ALIVE_ACCESS, false, pid);
    if handle == 0 {
        return false;
    }
    let running = chain.wait_for_single_object(handle, 0) == WAIT_TIMEOUT;
    chain.close_handle(handle);
    running
}

/// `_terminate(k, pid)`.
pub fn terminate(chain: &mut dyn Chain, pid: i64) {
    let handle = chain.open_process(PROCESS_TERMINATE, false, pid);
    if handle != 0 {
        chain.terminate_process(handle, 1);
        chain.close_handle(handle);
    }
}

/// Python's `bool(value)` of a JSON value.
fn truthy(value: Option<&Value>) -> bool {
    value.is_some_and(car_machine::pyval::truthy)
}

/// `isinstance(value, int)` (a bool is one): the pid it names.
fn int_pid(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Int(n) => n.as_i64(),
        Value::Bool(flag) => Some(i64::from(*flag)),
        _ => None,
    }
}

/// `probe(paths)`: run the whole chain once and report the heartbeat's job words. `src_paths` is what the reference's
/// `_src_paths()` answers (its own import roots; unused on [`Route::Role`]).
pub fn probe(chain: &mut dyn Chain, src_paths: &str) -> Result<Facts, Raised> {
    let route = chain.route();
    let mut facts = Facts::default();
    if !chain.windows() {
        return Ok(facts);
    }
    let Some(launcher) = chain.launcher() else {
        return Ok(facts);
    };
    let launch = Launch::python(&launcher, src_paths);
    let workdir = pathlib_text(&chain.make_workdir(WORKDIR_PREFIX)?);
    let bootstrap = car_machine::winpath::join(&workdir, "bootstrap.py");
    if route == Route::Python {
        chain.write_text(&bootstrap, BOOTSTRAP)?;
    }
    let heartbeat_out = car_machine::winpath::join(&workdir, HEARTBEAT_FILE);

    let mut job = chain.create_job_object();
    let mut helper: Option<i64> = None;
    let mut helper_handle: Handle = 0;
    let mut heartbeat_pid: Option<i64> = None;
    let outcome = (|| -> Result<Facts, Raised> {
        if job == 0
            || !chain.set_information_job_object(
                job,
                JOB_EXTENDED_LIMIT_INFORMATION,
                JOB_KILL_ON_CLOSE,
            )
        {
            return Ok(facts.clone());
        }
        let argv = match route {
            Route::Python => helper_argv(&launch, &bootstrap, &workdir),
            Route::Role => role_helper_argv(&launcher, &workdir),
        };
        let pid = chain.spawn(&argv, NO_WINDOW | CREATE_SUSPENDED)?;
        helper = Some(pid);
        helper_handle = chain.open_process(PROCESS_ALL_ACCESS, false, pid);
        if helper_handle == 0 || !chain.assign_process_to_job_object(job, helper_handle) {
            return Ok(facts.clone());
        }
        chain.resume_process(helper_handle);
        let Some(heartbeat) = chain
            .await_json(&heartbeat_out, tuned().wmi_timeout)
            .filter(|found| !matches!(found, Value::Null))
        else {
            return Ok(facts.clone());
        };
        facts.started = true;
        let Value::Object(heartbeat) = &heartbeat else {
            return Err(Raised("AttributeError"));
        };
        heartbeat_pid = int_pid(heartbeat.get("pid"));
        facts.in_job = Some(truthy(heartbeat.get("in_job")));
        facts.job_kills_on_close = Some(truthy(heartbeat.get("kill_on_close")));
        let helper_alive_before = alive(chain, pid);
        chain.close_handle(job);
        job = 0;
        chain.sleep(tuned().settle_seconds);
        facts.kill_on_close = helper_alive_before && !alive(chain, pid);
        facts.survived = match heartbeat_pid {
            Some(pid) => alive(chain, pid),
            None => false,
        };
        Ok(facts.clone())
    })();
    if let Some(pid) = heartbeat_pid {
        terminate(chain, pid);
    }
    if let Some(pid) = helper
        && chain.wait_child(pid, 1.0).is_err()
    {
        terminate(chain, pid);
    }
    if helper_handle != 0 {
        chain.close_handle(helper_handle);
    }
    if job != 0 {
        chain.close_handle(job);
    }
    chain.remove(&workdir);
    outcome
}

/// What `_helper_main` hands `pwsh.run`, then sleeps: the script, the values and the timeout.
pub struct HelperPlan {
    pub script: &'static str,
    pub values: Vec<(String, String)>,
    pub timeout: f64,
    pub then_sleep: f64,
}

/// `_helper_main(src_paths, workdir, pythonw, bootstrap)`, as a plan: nothing is run.
pub fn helper_plan(src_paths: &str, workdir: &str, launcher: &str, bootstrap: &str) -> HelperPlan {
    let options: Vec<String> = NO_REMOTE_DEBUG
        .iter()
        .map(|each| (*each).to_owned())
        .collect();
    HelperPlan {
        script: WMI_SCRIPT,
        values: vec![(
            HEARTBEAT_VALUE.to_owned(),
            heartbeat_command_line(launcher, &options, bootstrap, src_paths, workdir),
        )],
        timeout: tuned().wmi_timeout,
        then_sleep: tuned().helper_seconds,
    }
}

/// `_helper_main(src_paths, workdir, pythonw, bootstrap)` on the reference's route: its plan ([`helper_plan`]) run
/// over `hands` - `pwsh.run`, then the wait; whatever `pwsh.run` raised ends it at once, without the wait.
pub fn python_helper_main(
    hands: &mut dyn RoleHands,
    src_paths: &str,
    workdir: &str,
    launcher: &str,
    bootstrap: &str,
) {
    let plan = helper_plan(src_paths, workdir, launcher, bootstrap);
    if hands
        .pwsh_run(plan.script, &plan.values, plan.timeout)
        .is_err()
    {
        return;
    }
    hands.sleep(plan.then_sleep);
}

/// Which hand `_role(role, src_paths, rest)` calls on the reference's route, nothing run: `_helper_main(src_paths,
/// rest[0], rest[1], rest[2])`, `_heartbeat_main(rest[0])`, or nothing for another word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PythonRole {
    Helper,
    Heartbeat,
    Nothing,
}

/// `_role`'s dispatch on the reference's route over `rest`'s length: IndexError where the hand's words are not all there.
pub fn python_role(role: &Value, rest: usize) -> Result<PythonRole, Raised> {
    match role {
        Value::Str(word) if word.as_str() == Some(HELPER_ROLE) => {
            if rest < 3 {
                Err(Raised("IndexError"))
            } else {
                Ok(PythonRole::Helper)
            }
        }
        Value::Str(word) if word.as_str() == Some(HEARTBEAT_ROLE) => {
            if rest < 1 {
                Err(Raised("IndexError"))
            } else {
                Ok(PythonRole::Heartbeat)
            }
        }
        _ => Ok(PythonRole::Nothing),
    }
}

// ------------------------------------------------------------------------------------------------ the started roles
/// Everything the helper and the heartbeat ask of Windows and of the process (`_helper_main`'s `pwsh.run` and sleep,
/// `_heartbeat_main`'s `kernel.process_context()`, `os.getpid()`, the record's write and `os.replace`). car-adv's
/// `product::measuring::SystemRoleHands` is car-platform's; the tests' stand-ins record each call.
pub trait RoleHands {
    /// `pwsh.run(script, values, timeout=...)`: the exit code, or the class of what it raised.
    fn pwsh_run(
        &mut self,
        script: &str,
        values: &[(String, String)],
        timeout: f64,
    ) -> Result<i32, Raised>;
    fn sleep(&mut self, seconds: f64);
    /// `kernel.process_context()`'s `in_job` and `kill_on_close`, each None where Windows would not say.
    fn process_context(&mut self) -> (Option<bool>, Option<bool>);
    /// `os.getpid()`.
    fn pid(&mut self) -> i64;
    /// `open(path, "w", encoding="utf-8")` and `json.dump`'s text into it.
    fn write_text(&mut self, path: &str, text: &str) -> Result<(), Raised>;
    /// `os.replace(from, to)`.
    fn replace(&mut self, from: &str, to: &str) -> Result<(), Raised>;
}

/// `_helper_main` on the Rust route: inside the job, ask WMI (through `pwsh.run`, [`WMI_SCRIPT`], ShowWindow = 0) to
/// start `program`'s heartbeat outside it, then wait [`HELPER_SECONDS`] so the job still holds a live member when the
/// harness closes it. Whatever `pwsh.run` raised ends the helper at once, without the wait; any exit code it answered
/// (3 where WMI refused) is waited after, as the reference does.
pub fn helper_main(hands: &mut dyn RoleHands, workdir: &str, program: &str) {
    let values = vec![(
        HEARTBEAT_VALUE.to_owned(),
        role_heartbeat_command_line(program, workdir),
    )];
    if hands
        .pwsh_run(WMI_SCRIPT, &values, tuned().wmi_timeout)
        .is_err()
    {
        return;
    }
    hands.sleep(tuned().helper_seconds);
}

/// `_heartbeat_main(out_path)`: outside the job, write this process's own job words to `out_path + ".tmp"`, replace
/// `out_path` with it (so the harness never reads half a record), then wait [`HEARTBEAT_SECONDS`]. A write or a replace
/// that fails raises out of the role, before the wait.
pub fn heartbeat_main(hands: &mut dyn RoleHands, out_path: &str) -> Result<(), Raised> {
    let (in_job, kill_on_close) = hands.process_context();
    let maybe = |found: Option<bool>| found.map_or(Value::Null, Value::Bool);
    let record = heartbeat_record(hands.pid(), &maybe(in_job), &maybe(kill_on_close));
    let temporary = format!("{out_path}{TEMPORARY_SUFFIX}");
    hands.write_text(&temporary, &record)?;
    hands.replace(&temporary, out_path)?;
    hands.sleep(tuned().heartbeat_seconds);
    Ok(())
}

/// What [`role`] ends the process with: 0, or 1 where the reference's pythonw would have ended on an uncaught exception
/// (an argument missing - IndexError - or the heartbeat's record not written).
pub const ROLE_DONE: i32 = 0;
pub const ROLE_RAISED: i32 = 1;

/// `_role(role, src_paths, rest)` on the Rust route, over the program's arguments after its name: `helper <workdir>
/// <program>` or `heartbeat <out_path>`; arguments past those are ignored and a role word neither is does nothing, both
/// as the reference's. No import roots travel (the Rust route has none), so the words after the role are the
/// reference's `rest` less the bootstrap.
pub fn role(hands: &mut dyn RoleHands, arguments: &[String]) -> i32 {
    match arguments.first().map(String::as_str) {
        None => ROLE_RAISED,
        Some(HELPER_ROLE) => match (arguments.get(1), arguments.get(2)) {
            (Some(workdir), Some(program)) => {
                helper_main(hands, workdir, program);
                ROLE_DONE
            }
            _ => ROLE_RAISED,
        },
        Some(HEARTBEAT_ROLE) => match arguments.get(1) {
            Some(out_path) => match heartbeat_main(hands, out_path) {
                Ok(()) => ROLE_DONE,
                Err(_) => ROLE_RAISED,
            },
            None => ROLE_RAISED,
        },
        Some(_) => ROLE_DONE,
    }
}

#[cfg(test)]
mod role_tests {
    //! The reference's own `WmiEscapeTests` (src/advanced/tests/test_advanced_measure.py at v0.6.26), over stand-ins: the
    //! heartbeat writes only its job words, the helper asks WMI with ShowWindow = 0 and never CreateFlags, the role
    //! dispatcher routes to each hand; and the Rust route's probe writes no bootstrap and starts the program's roles.
    use super::*;

    #[derive(Default)]
    struct Hands {
        calls: Vec<String>,
        pwsh: Option<Result<i32, Raised>>,
        context: (Option<bool>, Option<bool>),
        written: Vec<(String, String)>,
        write_fails: bool,
        replace_fails: bool,
    }

    impl RoleHands for Hands {
        fn pwsh_run(
            &mut self,
            script: &str,
            values: &[(String, String)],
            timeout: f64,
        ) -> Result<i32, Raised> {
            self.calls.push(format!("pwsh {timeout} {values:?}"));
            self.written.push(("script".into(), script.into()));
            self.pwsh.clone().unwrap_or(Ok(0))
        }
        fn sleep(&mut self, seconds: f64) {
            self.calls.push(format!("sleep {seconds}"));
        }
        fn process_context(&mut self) -> (Option<bool>, Option<bool>) {
            self.calls.push("context".into());
            self.context
        }
        fn pid(&mut self) -> i64 {
            5150
        }
        fn write_text(&mut self, path: &str, text: &str) -> Result<(), Raised> {
            self.calls.push(format!("write {path}"));
            if self.write_fails {
                return Err(Raised("FileNotFoundError"));
            }
            self.written.push((path.into(), text.into()));
            Ok(())
        }
        fn replace(&mut self, from: &str, to: &str) -> Result<(), Raised> {
            self.calls.push(format!("replace {from} {to}"));
            if self.replace_fails {
                return Err(Raised("PermissionError"));
            }
            Ok(())
        }
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|each| (*each).to_owned()).collect()
    }

    #[test]
    fn the_heartbeat_writes_only_its_job_words() {
        let mut hands = Hands {
            context: (Some(false), Some(false)),
            ..Hands::default()
        };
        assert_eq!(heartbeat_main(&mut hands, "C:\\w\\heartbeat.json"), Ok(()));
        assert_eq!(
            hands.written,
            vec![(
                "C:\\w\\heartbeat.json.tmp".to_owned(),
                "{\"pid\": 5150, \"in_job\": false, \"kill_on_close\": false}".to_owned()
            )]
        );
        assert_eq!(
            hands.calls,
            words(&[
                "context",
                "write C:\\w\\heartbeat.json.tmp",
                "replace C:\\w\\heartbeat.json.tmp C:\\w\\heartbeat.json",
                "sleep 30"
            ])
        );
    }

    #[test]
    fn a_heartbeat_windows_would_not_describe_writes_nulls_and_a_failed_write_raises_before_the_wait()
     {
        let mut hands = Hands::default();
        heartbeat_main(&mut hands, "o").unwrap();
        assert!(
            hands.written[0]
                .1
                .contains("\"in_job\": null, \"kill_on_close\": null")
        );
        let mut failing = Hands {
            write_fails: true,
            ..Hands::default()
        };
        assert_eq!(
            heartbeat_main(&mut failing, "o"),
            Err(Raised("FileNotFoundError"))
        );
        assert!(!failing.calls.iter().any(|each| each.starts_with("sleep")));
        let mut unreplaced = Hands {
            replace_fails: true,
            ..Hands::default()
        };
        assert_eq!(role(&mut unreplaced, &words(&["heartbeat", "o"])), 1);
        assert!(
            !unreplaced
                .calls
                .iter()
                .any(|each| each.starts_with("sleep"))
        );
    }

    #[test]
    fn the_helper_asks_wmi_with_showwindow_zero_and_never_createflags() {
        let program = "C:\\app\\bin\\codex-auto-resume-measure.exe";
        let mut hands = Hands::default();
        helper_main(&mut hands, "C:\\tmp\\work", program);
        let script = &hands.written[0].1;
        assert!(script.contains("ShowWindow"));
        assert!(!script.contains("CreateFlags"));
        let command = role_heartbeat_command_line(program, "C:\\tmp\\work");
        assert_eq!(
            command,
            "\"C:\\app\\bin\\codex-auto-resume-measure.exe\" \"heartbeat\" \"C:\\tmp\\work\\heartbeat.json\""
        );
        assert!(command.contains("heartbeat.json"));
        assert!(hands.calls[0].starts_with("pwsh 30 [(\"HEARTBEAT_CMD\", "));
        assert_eq!(hands.calls[1], "sleep 12");
    }

    #[test]
    fn a_helper_whose_powershell_raised_ends_at_once_and_one_that_answered_waits() {
        for (answer, waits) in [
            (Err(Raised("PowerShellError")), false),
            (Err(Raised("TimeoutExpired")), false),
            (Ok(3), true),
            (Ok(0), true),
        ] {
            let mut hands = Hands {
                pwsh: Some(answer),
                ..Hands::default()
            };
            assert_eq!(role(&mut hands, &words(&["helper", "w", "p"])), 0);
            assert_eq!(hands.calls.len(), if waits { 2 } else { 1 });
        }
    }

    #[test]
    fn the_role_dispatcher_routes_to_each_hand() {
        let mut hands = Hands::default();
        assert_eq!(
            role(&mut hands, &words(&["helper", "work", "program", "more"])),
            0
        );
        let line = role_heartbeat_command_line("program", "work");
        assert!(hands.calls[0].contains(&format!("{line:?}")));
        let mut beat = Hands::default();
        assert_eq!(role(&mut beat, &words(&["heartbeat", "out.json"])), 0);
        assert_eq!(beat.calls[1], "write out.json.tmp");
        for (arguments, code) in [
            (words(&[]), 1),
            (words(&["helper"]), 1),
            (words(&["helper", "work"]), 1),
            (words(&["heartbeat"]), 1),
            (words(&["other"]), 0),
            (words(&["Helper", "w", "p"]), 0),
        ] {
            let mut none = Hands::default();
            assert_eq!(role(&mut none, &arguments), code, "{arguments:?}");
            assert!(none.calls.is_empty(), "{arguments:?}");
        }
    }

    /// A chain that answers every step as a working Windows would, and records the writes and the start.
    #[derive(Default)]
    struct Steps {
        route: Option<Route>,
        launcher: Option<String>,
        writes: Vec<String>,
        spawned: Vec<Vec<String>>,
    }

    impl Chain for Steps {
        fn route(&self) -> Route {
            self.route.unwrap_or(Route::Python)
        }
        fn windows(&self) -> bool {
            true
        }
        fn launcher(&mut self) -> Option<String> {
            self.launcher.clone()
        }
        fn make_workdir(&mut self, _prefix: &str) -> Result<String, Raised> {
            Ok("C:\\T\\car-mw-1".into())
        }
        fn write_text(&mut self, path: &str, _text: &str) -> Result<(), Raised> {
            self.writes.push(path.into());
            Ok(())
        }
        fn create_job_object(&mut self) -> Handle {
            300
        }
        fn set_information_job_object(&mut self, _job: Handle, _class: i32, _flags: u32) -> bool {
            true
        }
        fn assign_process_to_job_object(&mut self, _job: Handle, _process: Handle) -> bool {
            true
        }
        fn open_process(&mut self, _access: u32, _inherit: bool, _pid: i64) -> Handle {
            77
        }
        fn terminate_process(&mut self, _process: Handle, _code: u32) -> bool {
            true
        }
        fn wait_for_single_object(&mut self, _handle: Handle, _millis: u32) -> u32 {
            WAIT_TIMEOUT
        }
        fn close_handle(&mut self, _handle: Handle) -> bool {
            true
        }
        fn spawn(&mut self, argv: &[String], _flags: u32) -> Result<i64, Raised> {
            self.spawned.push(argv.to_vec());
            Ok(4100)
        }
        fn wait_child(&mut self, _pid: i64, _timeout: f64) -> Result<(), Raised> {
            Ok(())
        }
        fn resume_process(&mut self, _process: Handle) {}
        fn await_json(&mut self, _path: &str, _timeout: f64) -> Option<Value> {
            car_machine::compat::loads(
                "{\"pid\": 5150, \"in_job\": true, \"kill_on_close\": false}",
            )
            .ok()
        }
        fn sleep(&mut self, _seconds: f64) {}
        fn remove(&mut self, _directory: &str) {}
    }

    #[test]
    fn the_rust_route_writes_no_bootstrap_and_starts_the_programs_helper() {
        let program = "C:\\app\\bin\\codex-auto-resume-measure.exe";
        let mut chain = Steps {
            route: Some(Route::Role),
            launcher: Some(program.into()),
            ..Steps::default()
        };
        let facts = probe(&mut chain, "ignored").unwrap();
        assert!(chain.writes.is_empty());
        assert_eq!(
            chain.spawned,
            vec![words(&[program, "helper", "C:\\T\\car-mw-1", program])]
        );
        assert_eq!(
            facts,
            Facts {
                started: true,
                in_job: Some(true),
                job_kills_on_close: Some(false),
                kill_on_close: false,
                survived: true,
            }
        );
        let mut python = Steps {
            launcher: Some("C:\\Py\\pythonw.exe".into()),
            ..Steps::default()
        };
        assert_eq!(probe(&mut python, "S").unwrap(), facts);
        assert_eq!(python.writes, words(&["C:\\T\\car-mw-1\\bootstrap.py"]));
        assert_eq!(python.spawned[0][4], "helper");
    }

    #[test]
    fn without_a_windowless_program_nothing_is_started() {
        for route in [Route::Role, Route::Python] {
            let mut chain = Steps {
                route: Some(route),
                ..Steps::default()
            };
            assert_eq!(probe(&mut chain, "S").unwrap(), Facts::default());
            assert!(chain.spawned.is_empty() && chain.writes.is_empty());
        }
    }
}
