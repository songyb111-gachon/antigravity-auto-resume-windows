//! `control/watcher.py`'s acting half: starting the watcher, asking it to stop, and its sign-in entry.
//!
//! A stop is a request and never a kill: the watcher finishes the tick it is in. A start launches what the
//! installer and sign-in launch, through [`Host::launch`](crate::host::Host), and then waits, by the clock, for the
//! single-instance mutex to say whether it came up. Nothing here kills, sends or decides about an interruption.

use std::path::{Path, PathBuf};

use car_machine::json::{Map, Str, Value};

use crate::error::{Failure, Res, refuse};
use crate::host::{Event, Host, Launched, Raised};
use crate::layer::Control;

/// `WATCHER_START_TIMEOUT`: how long a launched watcher is waited for.
pub const WATCHER_START_TIMEOUT: f64 = 45.0;
/// `WATCHER_START_INTERVAL`.
pub const WATCHER_START_INTERVAL: f64 = 0.1;
/// `CHOSEN_ASK_SECONDS`.
pub const CHOSEN_ASK_SECONDS: f64 = 48.0;
/// `INTERPRETER_STARTS_SECONDS`.
pub const INTERPRETER_STARTS_SECONDS: f64 = 15.0;
/// `CHOSEN_START_TIMEOUT`.
pub const CHOSEN_START_TIMEOUT: f64 =
    WATCHER_START_TIMEOUT + CHOSEN_ASK_SECONDS + INTERPRETER_STARTS_SECONDS;
/// `WATCHER_STOP_TIMEOUT`.
pub const WATCHER_STOP_TIMEOUT: f64 = 10.0;
/// `WATCHER_STOP_INTERVAL`.
pub const WATCHER_STOP_INTERVAL: f64 = 0.25;
/// `INSTALLING`: the start's refusal while an installation holds its lock.
pub const INSTALLING: &str =
    "could not start the watcher: an installation is in progress; start it once it has finished";
/// `chosen_runtime.FOLDER` and `RECORD`: where a choice of Python is recorded.
pub const CHOSEN_FOLDER: &str = "runtimes";
pub const CHOSEN_RECORD: &str = car_config::names::CHOSEN;
/// `subprocess.DETACHED_PROCESS | subprocess.CREATE_NEW_PROCESS_GROUP`.
pub const DETACHED: u32 =
    car_platform::spawn::DETACHED_PROCESS | car_platform::spawn::CREATE_NEW_PROCESS_GROUP;
/// The stable launcher's file name in the installation's home.
pub const LAUNCHER: &str = "watcher-launcher.py";

/// The classes an `except OSError` catches.
pub const OS_ERRORS: &[&str] = &[
    "OSError",
    "FileNotFoundError",
    "FileExistsError",
    "PermissionError",
    "NotADirectoryError",
    "IsADirectoryError",
    "BlockingIOError",
    "ChildProcessError",
    "ConnectionError",
    "InterruptedError",
    "ProcessLookupError",
    "TimeoutError",
];

fn object(pairs: Vec<(&str, Value)>) -> Map {
    let mut map = Map::new();
    for (name, value) in pairs {
        map.insert(Str::from(name), value);
    }
    map
}

/// `start_timeout(home, wait=None)`: how long a start of the watcher of the installation at `home` is waited for. The
/// time to ask a chosen Python is added only where a Python would be started: a Rust installation starts its host
/// (`launch_watcher`), whatever record of a choice an older version left behind (v0.6.29) - waiting 108 seconds there
/// held the plugin's server longer than Codex waits for a tool.
pub fn start_timeout(home: &Path, wait: Option<f64>) -> f64 {
    let wait = wait.unwrap_or(WATCHER_START_TIMEOUT);
    if !car_platform::startup::host_program(home).is_file()
        && home.join(CHOSEN_FOLDER).join(CHOSEN_RECORD).is_file()
    {
        wait + CHOSEN_ASK_SECONDS + INTERPRETER_STARTS_SECONDS
    } else {
        wait
    }
}

/// `await_watcher(probe, process, timeout=..., interval=...)`: wait, by the clock, for a launched watcher to be real.
pub fn await_watcher(
    control: &Control,
    process: Option<&mut dyn Launched>,
    timeout: f64,
    interval: f64,
) -> Map {
    let host = &*control.host;
    let deadline = host.monotonic() + timeout;
    let mut process = process;
    loop {
        if control.watcher_running() == Some(true) {
            return object(vec![
                ("confirmed", Value::Bool(true)),
                ("state", Value::from("running")),
                ("reason", Value::Null),
            ]);
        }
        if let Some(child) = process.as_deref_mut()
            && child.poll().is_some()
        {
            return object(vec![
                ("confirmed", Value::Bool(false)),
                ("state", Value::from("exited")),
                ("reason", Value::from("exited")),
            ]);
        }
        if host.monotonic() >= deadline {
            return object(vec![
                ("confirmed", Value::Bool(false)),
                ("state", Value::from("unconfirmed")),
                ("reason", Value::from("unconfirmed")),
            ]);
        }
        host.sleep(interval);
    }
}

/// `await_stopped(probe, timeout=..., interval=...)`: wait, by the clock, for a signalled watcher to let go.
pub fn await_stopped(control: &Control, timeout: f64, interval: f64) -> Map {
    await_stopped_with(control, timeout, interval, &mut |_| {})
}

/// [`await_stopped`], with `again(running)` asked after each wait, before the next look (`running`: what the look
/// before the wait said).
fn await_stopped_with(
    control: &Control,
    timeout: f64,
    interval: f64,
    again: &mut dyn FnMut(Option<bool>),
) -> Map {
    let host = &*control.host;
    let deadline = host.monotonic() + timeout;
    let mut looked = None;
    loop {
        if let Some(running) = looked {
            again(running);
        }
        let answer = control.watcher_running();
        looked = Some(answer);
        if answer == Some(false) {
            return object(vec![
                ("stopped", Value::Bool(true)),
                ("state", Value::from("stopped")),
                ("reason", Value::Null),
            ]);
        }
        if host.monotonic() >= deadline {
            let state = if answer == Some(true) {
                "still-finishing"
            } else {
                "unknown"
            };
            return object(vec![
                ("stopped", Value::Bool(false)),
                ("state", Value::from(state)),
                ("reason", Value::from(state)),
            ]);
        }
        host.sleep(interval);
    }
}

/// A stop asked of the watcher: signalled once, as v0.6.26 does, and again - [`StopAsking::again`] - after a look that
/// found the mutex held while no signal has found the watcher's event (seat auditbugs, REVRACE inherited 3; seat stopfix
/// for the command line's callers). A watcher in its first moments holds the mutex before it makes its stop event, so a
/// stop asked then found nothing to open. Each signal opens the event and creates none, so no stop is left lying for a
/// later watcher; the asking ends at the first that lands, and after a signal that raised (one asked again would raise
/// again). Stop watcher, the CLI's `stop` (an update's stop of the old watcher), `uninstall` and `downgrade-state
/// --stop-watcher` all ask through this one.
pub struct StopAsking<'a> {
    host: &'a dyn Host,
    state_dir: PathBuf,
    signalled: bool,
    asking: bool,
}

impl<'a> StopAsking<'a> {
    /// The first signal (`app.stop_event().signal()`).
    pub fn first(host: &'a dyn Host, state_dir: PathBuf) -> Self {
        let first = host.signal(Event::Stop, &state_dir);
        StopAsking {
            host,
            state_dir,
            signalled: matches!(first, Ok(true)),
            asking: matches!(first, Ok(false)),
        }
    }

    /// Whether a signal found the watcher's stop event.
    pub fn signalled(&self) -> bool {
        self.signalled
    }

    /// After a wait whose look before it said `running`: the stop asked again, while it is still being asked.
    pub fn again(&mut self, running: Option<bool>) {
        if self.asking && !self.signalled && running == Some(true) {
            match self.host.signal(Event::Stop, &self.state_dir) {
                Ok(landed) => self.signalled = landed,
                Err(_) => self.asking = false,
            }
        }
    }

    /// The command line's counted wait after a first signal that found no event: look; while the mutex is held and the
    /// stop is still asked, wait `interval`, ask again and look, at most `tries` waits. Returns the last look (None where
    /// nothing was looked: the first signal landed or raised, as v0.6.26 looked nowhere then) and the waits taken. A
    /// signal that lands ends it before the look after it: the caller's own wait for the mutex looks next.
    pub fn while_held(&mut self, tries: u32, interval: f64) -> (Option<Option<bool>>, u32) {
        if !self.asking || self.signalled {
            return (None, 0);
        }
        let mut running = self.host.watcher_running(&self.state_dir);
        let mut waited = 0;
        while running == Some(true) && self.asking && waited < tries {
            self.host.sleep(interval);
            waited += 1;
            self.again(running);
            if self.signalled {
                break;
            }
            running = self.host.watcher_running(&self.state_dir);
        }
        (Some(running), waited)
    }
}

/// A completed installation whose watcher could not be confirmed leaves a retry
/// record without the app tag. An explicit stop supersedes that request, even
/// when the watcher has already exited. Shutdown of the host alone does not.
pub fn cancel_owed_start(paths: &car_config::Paths) {
    use car_config::paths::is_link;
    use std::{fs, io::Read};
    const NAME: &str = car_config::names::INSTALLING;
    let root = Path::new(&paths.home);
    let record = root.join(NAME);
    let app = root.join(car_config::names::APP_DIR);
    if !paths.owns(&paths.home)
        || is_link(&app.to_string_lossy())
        || is_link(&record.to_string_lossy())
        || !paths.confined(&record.to_string_lossy())
        || !fs::symlink_metadata(&record).is_ok_and(|m| m.is_file() && m.len() <= 512)
    {
        return;
    }
    let Some(id) = car_platform::files::file_identity(&record) else {
        return;
    };
    let mut line = String::new();
    if fs::File::open(&record)
        .and_then(|f| f.take(513).read_to_string(&mut line))
        .is_err()
        || line.len() > 512
    {
        return;
    }
    let mut words = line.split(' ');
    if matches!(words.next(), Some("standard" | "advanced"))
        && words.next() == Some("running")
        && matches!(words.next(), Some("on" | "off"))
        && words.next().is_some_and(|v| {
            !v.is_empty()
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b))
        })
        && words.next().is_none()
        && fs::symlink_metadata(app.join(NAME))
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        && car_platform::files::file_identity(&record) == Some(id)
    {
        let _ = fs::remove_file(record);
    }
}

/// The CLI's `stop` and `uninstall`: the stop asked ([`StopAsking`]), then, where a signal landed, v0.6.26's wait - a
/// look, and a wait of `interval` after each that found the mutex held, `tries` waits in all, the asking's included -
/// and a last look. Returns whether a signal landed and the last look, if any was made.
pub fn stop_and_wait(
    host: &dyn Host,
    state_dir: PathBuf,
    tries: u32,
    interval: f64,
) -> (bool, Option<Option<bool>>) {
    let mut ask = StopAsking::first(host, state_dir.clone());
    let (looked, waited) = ask.while_held(tries, interval);
    if !ask.signalled() {
        return (false, looked);
    }
    for _ in waited..tries {
        if host.watcher_running(&state_dir) == Some(false) {
            break;
        }
        host.sleep(interval);
    }
    (true, Some(host.watcher_running(&state_dir)))
}

/// A `StartupError` met as the control layer meets it: the registry layer's own sentence.
fn startup_refused(raised: Raised, code: &str) -> Failure {
    if raised.class == "StartupError" {
        crate::error::ControlError::new(raised.message, code).into()
    } else {
        Failure::Other(raised.class)
    }
}

impl Control {
    pub fn home_dir(&self) -> PathBuf {
        PathBuf::from(&self.paths.home)
    }

    /// `startup.watcher_python(home)`: the installation's bundled windowless runtime, else the one beside this
    /// interpreter (`python_launcher`).
    pub fn watcher_python(&self) -> Result<PathBuf, Raised> {
        match car_platform::startup::bundled_pythonw(&self.home_dir()) {
            Some(bundled) => Ok(bundled),
            None => self.host.python_launcher(),
        }
    }

    /// `set_startup_enabled(enabled)`: the sign-in entry written or, when it is this installation's own, removed.
    pub fn set_startup_enabled(&self, enabled: bool) -> Res<bool> {
        let home = self.home_dir();
        if enabled
            && let Some(current) = self
                .host
                .startup_read()
                .map_err(|raised| startup_refused(raised, "request_failed"))?
            && !current.is_empty()
            && !car_platform::startup::run_belongs_to(&current, &self.paths.home)
        {
            return Ok(false);
        }
        if enabled && car_platform::startup::host_program(&home).is_file() {
            // A Rust installation's sign-in value is the one its setup writes (`cli::watcher_command`), so the two
            // writers of the value cannot disagree (`plugin_setup.py`'s rule; review install2 S2): never a
            // Python-shaped value naming an auto_resume.py the installation does not have.
            self.host
                .startup_install(&car_platform::startup::host_command(&self.paths.home))
                .map_err(|raised| startup_refused(raised, "request_failed"))?;
        } else if enabled {
            let launcher = home.join(LAUNCHER);
            let found = launcher.is_file();
            let entry = if found {
                launcher
            } else {
                PathBuf::from(&self.paths.entry_script)
            };
            let python = self
                .watcher_python()
                .map_err(|raised| startup_refused(raised, "request_failed"))?;
            let command = car_platform::startup::command_line(
                &entry,
                if found { None } else { Some(home.as_path()) },
                &python.to_string_lossy(),
                &[],
            );
            self.host
                .startup_install(&command)
                .map_err(|raised| startup_refused(raised, "request_failed"))?;
        } else {
            let value = self
                .host
                .startup_read()
                .map_err(|raised| startup_refused(raised, "request_failed"))?;
            if let Some(value) = value
                && !value.is_empty()
                && car_platform::startup::run_belongs_to(&value, &self.paths.home)
            {
                self.host
                    .startup_uninstall()
                    .map_err(|raised| startup_refused(raised, "request_failed"))?;
            }
        }
        Ok(self.startup_enabled())
    }

    /// `start_watcher()`: start the watcher if it is not already running, and report what the mutex says.
    pub fn start_watcher(&self) -> Res<Value> {
        self.start_watcher_with(|| self.launch_watcher(0, false))
    }

    pub(crate) fn start_watcher_with(
        &self,
        launch: impl FnOnce() -> Res<Result<Box<dyn Launched>, Raised>>,
    ) -> Res<Value> {
        if self.watcher_running() == Some(true) {
            return Ok(Value::Object(object(vec![
                ("started", Value::Bool(false)),
                ("confirmed", Value::Bool(true)),
                ("state", Value::from("already-running")),
                ("reason", Value::from("already running")),
            ])));
        }
        if self.host.install_in_progress() != Some(false) {
            return refuse(INSTALLING, "start_failed");
        }
        let mut process = match launch()? {
            Ok(process) => process,
            Err(raised) => {
                return refuse(
                    format!("could not start the watcher: {}", raised.message),
                    "start_failed",
                );
            }
        };
        let timeout = start_timeout(&self.home_dir(), None);
        let mut result = await_watcher(self, Some(&mut *process), timeout, WATCHER_START_INTERVAL);
        result.insert(Str::from("started"), Value::Bool(true));
        Ok(Value::Object(result))
    }

    /// `_launch_watcher(extra_flags=0, launcher_only=False)`: the watcher started the way the installer and sign-in
    /// start it. The outer `Err` is a refusal or another exception; the inner one the `OSError` Windows raised.
    pub fn launch_watcher(
        &self,
        extra_flags: u32,
        launcher_only: bool,
    ) -> Res<Result<Box<dyn Launched>, Raised>> {
        let home = self.home_dir();
        let flags = DETACHED | extra_flags;
        // A Rust installation's watcher is its host, started as `setup` starts it (PLAN 6.4; review install2 B2):
        // what `_launch_watcher` starts in a Python one - the stable launcher under the bundled pythonw.exe - is not
        // there, and a launcher a Python version left beside the host is not the installed watcher. Where the host is
        // missing, the reference's refusals follow in its order.
        if car_platform::startup::host_program(&home).is_file() {
            let arguments = car_platform::startup::host_argv(&self.paths.home);
            return match self.host.launch(&arguments, &home, flags) {
                Ok(process) => Ok(Ok(process)),
                Err(raised) if OS_ERRORS.contains(&raised.class.as_str()) => Ok(Err(raised)),
                Err(raised) => Err(Failure::Other(raised.class)),
            };
        }
        let launcher = home.join(LAUNCHER);
        let found = launcher.is_file();
        if launcher_only && !found {
            return refuse("the watcher is not installed here", "not_installed");
        }
        let entry = if found {
            launcher.clone()
        } else {
            PathBuf::from(&self.paths.entry_script)
        };
        if !entry.is_file() {
            return refuse("the watcher is not installed here", "not_installed");
        }
        let interpreter = match self.host.python_launcher() {
            Ok(found) => found,
            Err(raised) => return Err(startup_refused(raised, "not_installed")),
        };
        let mut arguments: Vec<String> = vec![interpreter.to_string_lossy().into_owned()];
        arguments.extend(
            car_platform::startup::NO_REMOTE_DEBUG
                .iter()
                .map(|each| (*each).to_owned()),
        );
        arguments.push(entry.to_string_lossy().into_owned());
        if !found {
            arguments.push("--home".into());
            arguments.push(self.paths.home.clone());
            arguments.push("--quiet".into());
        }
        arguments.push("run".into());
        match self.host.launch(&arguments, &home, flags) {
            Ok(process) => Ok(Ok(process)),
            Err(raised) if OS_ERRORS.contains(&raised.class.as_str()) => Ok(Err(raised)),
            Err(raised) => Err(Failure::Other(raised.class)),
        }
    }

    /// `stop_watcher()`: ask a running watcher to stop, and report only what the probe can prove.
    pub fn stop_watcher(&self) -> Res<Value> {
        cancel_owed_start(&self.paths);
        if self.watcher_running() == Some(false) {
            return Ok(Value::Object(object(vec![
                ("stopped", Value::Bool(false)),
                ("signalled", Value::Bool(false)),
                ("state", Value::from("not-running")),
                ("reason", Value::from("not-running")),
            ])));
        }
        // Signalled once, and again after each wait while the mutex is held and no signal has landed ([`StopAsking`]):
        // the wait would otherwise run its whole time and say "still-finishing" while a watcher in its first moments ran on.
        let mut asking = StopAsking::first(&*self.host, self.state_dir());
        let mut again = |running: Option<bool>| asking.again(running);
        let mut result = await_stopped_with(
            self,
            WATCHER_STOP_TIMEOUT,
            WATCHER_STOP_INTERVAL,
            &mut again,
        );
        result.insert(Str::from("signalled"), Value::Bool(asking.signalled()));
        Ok(Value::Object(result))
    }
}
