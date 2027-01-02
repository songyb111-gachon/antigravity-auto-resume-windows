//! The machine seat amend2's car-bin twins run the command line on, in process (tests/tag_amendments.json, class W-d;
//! DECISIONS.md "Two maintainer answers", 2026-12-01): the tag tests patch what the command line asks (`App.watcher_running`,
//! `windows.install_in_progress`, `edition.plug`, `startup._winreg`, `shortcut.uninstall`, `notifier.deliver`, ...),
//! which car-core-stub cannot see. Here the same questions are asked of a host and an outside of the twin's own:
//! [`Knobs`] answers as SystemHost does (files, the registry, the store, the clock), except where a twin sets a knob,
//! and starts nothing (a start is recorded); [`Recording`] is SystemOutside with every call it is asked written down,
//! and a Desktop removal whose PowerShell can be made to fail. [`guards`] puts every Rust-side guard of this process in
//! place first - a private registry (`CAR_NO_REAL_REGISTRY`), scratch homes, every refusal recorded - as
//! tests/bridge_set_aside.rs and tests/twin_edition_from.rs do; nothing here reaches this PC's real per-user state.

#![allow(dead_code)]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use car_bin::cli::{App, Io, Machine, Plugs};
use car_bin::seam::{
    Backend, History, Opens, Outside, Paired, Raised, ShortcutFailure, SystemOutside,
};
use car_control::host::{Boot, Event, Host, Launched, SystemHost};
use car_machine::json::{Map, Str, Value};
use car_policy::settings::managed::Managed;
use car_policy::settings::os::Os;
use car_store::open::{AdapterError, Windows};

/// One twin at a time in a test binary: the private registry, the environment and the Start Menu are the process's.
pub static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// The repository's root (car-bin's project root here, as twin_edition_from.rs takes it).
pub fn root() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("the repository")
        .to_string_lossy()
        .into_owned()
}

/// Called under ONE_AT_A_TIME at the start of each fixture. A setup can leave
/// Run and Apps entries installed, so only the environment is process-wide.
pub fn guards(name: &str) -> PathBuf {
    let place = process_place(name);
    assert_eq!(car_platform::registry::private_for_this_process(), Ok(true));
    place
}

fn process_place(name: &str) -> PathBuf {
    static PLACE: OnceLock<PathBuf> = OnceLock::new();
    PLACE
        .get_or_init(|| {
            // Earlier runs' folders go (a hive another live run still holds is left to it).
            let prefix = format!("car-v0627-amend2-{name}-");
            if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
                for entry in entries.flatten() {
                    if entry.file_name().to_string_lossy().starts_with(&prefix) {
                        let _ = std::fs::remove_dir_all(entry.path());
                    }
                }
            }
            let place = std::env::temp_dir()
                .join(format!("car-v0627-amend2-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&place);
            std::fs::create_dir_all(&place).unwrap();
            // SAFETY: set once, before any twin of this binary asks the product anything (ONE_AT_A_TIME held after).
            unsafe {
                std::env::set_var(car_config::names::ENV_CAR_NO_REAL_ENGINE, "1");
                std::env::set_var(car_config::names::ENV_CAR_NO_REAL_IPC, "1");
                std::env::set_var(car_config::names::ENV_CAR_NO_POWER_ACTION, "1");
                std::env::set_var(
                    car_config::names::ENV_CAR_NO_REAL_POWER,
                    place.join("power.txt"),
                );
                std::env::set_var(
                    car_config::names::ENV_CAR_NO_REAL_LAUNCH,
                    place.join("launches.txt"),
                );
                std::env::set_var(
                    car_config::names::ENV_CAR_NO_REAL_TOAST,
                    place.join("toasts.txt"),
                );
                std::env::set_var(
                    car_config::names::ENV_CAR_NO_REAL_PROCESSES,
                    place.join("processes.txt"),
                );
                std::env::set_var(
                    car_config::names::ENV_CAR_NO_REAL_SECRETS,
                    place.join("secrets.txt"),
                );
                std::env::set_var(
                    car_config::names::ENV_CAR_NO_REAL_NETWORK,
                    place.join("network.txt"),
                );
                std::env::set_var(
                    car_config::names::ENV_CAR_NO_REAL_REGISTRY,
                    place.join("registry"),
                );
                std::env::set_var(
                    "CODEX_AUTO_RESUME_CODEX_EXE",
                    place.join("no-codex").join("codex.exe"),
                );
                std::env::set_var("CODEX_AUTO_RESUME_DESKTOP", place.join("Desktop"));
                std::env::remove_var("CODEX_AUTO_RESUME_HOME");
                std::env::remove_var(car_platform::addremove::KEEP_ENTRY_ENV);
                // Setup refuses program files in AppData. Give those folders their own scratch paths.
                std::env::set_var("LOCALAPPDATA", place.join("local"));
                std::env::set_var("APPDATA", place.join("roaming"));
                for name in ["USERPROFILE", "HOME"] {
                    std::env::set_var(name, &place);
                }
                std::env::set_var("CODEX_HOME", place.join("codex"));
            }
            place
        })
        .clone()
}

/// The toasts this process's guard refused so far (one line each).
pub fn toasts_refused(place: &Path) -> usize {
    std::fs::read_to_string(place.join("toasts.txt"))
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

/// What every guard recorded beside the toasts: no power action, no window, no secret, no network was reached.
pub fn nothing_else_reached(place: &Path) {
    for file in ["power.txt", "launches.txt", "secrets.txt", "network.txt"] {
        assert!(
            !place.join(file).exists(),
            "{file}: {:?}",
            std::fs::read_to_string(place.join(file))
        );
    }
}

/// The registry this process sees (its private hives).
pub fn registry() -> car_platform::registry::WinRegistry {
    car_platform::registry::WinRegistry::current_user()
}

// ------------------------------------------------------------------------------------------------------ the host

/// SystemHost, with the answers a twin turns.
pub struct Knobs {
    inner: SystemHost,
    /// `App.watcher_running` as the tag patched it: Some(answer), or None for the real probe.
    pub watcher_running: Mutex<Option<Option<bool>>>,
    /// `windows.install_in_progress` (`homelock.INSTALL_LOCK` held by the test): Some(answer), or None for the real one.
    pub install_in_progress: Mutex<Option<Option<bool>>>,
    /// `managed_policy()`: Some(the administrator's keys), or None for SystemHost's.
    pub managed: Mutex<Option<Managed>>,
    /// `edition.name()`: Some(name), or None for SystemHost's.
    pub edition: Mutex<Option<String>>,
    /// Every start asked of this host: recorded, never made.
    pub launched: Mutex<Vec<Vec<String>>>,
    /// The thread each `process_context()` was asked on (the first question of a start for Codex): its name, if any.
    pub contexts: Mutex<Vec<Option<String>>>,
    /// How long `process_context()` takes before it answers (a slow start for Codex), or None for at once.
    pub context_delay: Mutex<Option<Duration>>,
    /// Each codex-start log a Control wrote its line through, as that Control spells it (`_note_line` asks whether the
    /// log is a link before it writes): the home the line was made for.
    pub start_logs: Mutex<Vec<String>>,
}

impl Knobs {
    pub fn new() -> Arc<Knobs> {
        Arc::new(Knobs {
            inner: SystemHost::new(&root()),
            watcher_running: Mutex::new(None),
            install_in_progress: Mutex::new(None),
            managed: Mutex::new(None),
            edition: Mutex::new(None),
            launched: Mutex::new(Vec::new()),
            contexts: Mutex::new(Vec::new()),
            context_delay: Mutex::new(None),
            start_logs: Mutex::new(Vec::new()),
        })
    }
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

impl Windows for Knobs {
    fn install_in_progress(&self) -> Option<bool> {
        match *self.install_in_progress.lock().unwrap() {
            Some(answer) => answer,
            None => self.inner.install_in_progress(),
        }
    }
    fn watcher_mutex(&self, state_dir: &Path) -> Result<Box<dyn std::any::Any>, AdapterError> {
        self.inner.watcher_mutex(state_dir)
    }
    fn links(&self) -> Arc<dyn car_store::session::Links> {
        self.inner.links()
    }
}

impl Host for Knobs {
    fn now(&self) -> f64 {
        self.inner.now()
    }
    fn text_size(&self) -> Value {
        self.inner.text_size()
    }
    fn ui_face(&self) -> Option<String> {
        self.inner.ui_face()
    }
    fn face_lacks(&self, face: &str, text: &str) -> String {
        self.inner.face_lacks(face, text)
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
        let held = self.managed.lock().unwrap().clone();
        held.unwrap_or_else(|| self.inner.managed())
    }
    fn environ(&self, name: &str) -> Option<String> {
        self.inner.environ(name)
    }
    fn windows_languages(&self) -> Vec<String> {
        self.inner.windows_languages()
    }
    fn watcher_running(&self, state_dir: &Path) -> Option<bool> {
        match *self.watcher_running.lock().unwrap() {
            Some(answer) => answer,
            None => self.inner.watcher_running(state_dir),
        }
    }
    fn startup_value(&self) -> Option<String> {
        self.inner.startup_value()
    }
    fn boot(&self) -> Boot {
        self.inner.boot()
    }
    fn compat_view(&self, state_dir: &Path, settings: &Map) -> Value {
        self.inner.compat_view(state_dir, settings)
    }
    fn compat_live_view(
        &self,
        state_dir: &Path,
        codex_home: &str,
        explicit: &Value,
    ) -> Result<Value, car_control::host::Raised> {
        self.inner.compat_live_view(state_dir, codex_home, explicit)
    }
    fn compat_import(
        &self,
        state_dir: &Path,
        target: &Str,
        origin: &Value,
    ) -> Result<Value, car_control::host::Raised> {
        self.inner.compat_import(state_dir, target, origin)
    }
    fn state_access(&self, path: &Path) -> String {
        self.inner.state_access(path)
    }
    fn host_app(&self, pid: Option<u32>, started_by: Option<f64>) -> Value {
        self.inner.host_app(pid, started_by)
    }
    fn edition_name(&self) -> String {
        self.edition
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| self.inner.edition_name())
    }
    fn superseded(&self) -> bool {
        self.inner.superseded()
    }
    fn installed(&self) -> bool {
        self.inner.installed()
    }
    fn account_codex_home(&self) -> Option<String> {
        self.inner.account_codex_home()
    }
    fn app_homes(&self) -> Vec<car_machine::json::Str> {
        self.inner.app_homes()
    }
    fn local_clock(&self) -> Box<dyn car_policy::classify::clock::LocalClock> {
        self.inner.local_clock()
    }
    fn is_symlink(&self, path: &Path) -> bool {
        if path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("codex-start.log"))
        {
            self.start_logs
                .lock()
                .unwrap()
                .push(path.to_string_lossy().into_owned());
        }
        Host::is_symlink(&self.inner, path)
    }
    fn file_id(&self, path: &Path) -> Option<u128> {
        self.inner.file_id(path)
    }
    fn read_file(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        self.inner.read_file(path)
    }
    fn open_file(&self, path: &Path) -> std::io::Result<File> {
        self.inner.open_file(path)
    }
    fn create_file(&self, path: &Path) -> std::io::Result<File> {
        self.inner.create_file(path)
    }
    fn replace(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        Host::replace(&self.inner, from, to)
    }
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.inner.rename(from, to)
    }
    fn lock(&self, name: &str, timeout: f64) -> Result<Box<dyn std::any::Any>, AdapterError> {
        self.inner.lock(name, timeout)
    }
    fn monotonic(&self) -> f64 {
        self.inner.monotonic()
    }
    fn sleep(&self, seconds: f64) {
        self.inner.sleep(seconds)
    }
    fn signal(&self, event: Event, state_dir: &Path) -> Result<bool, car_control::host::Raised> {
        self.inner.signal(event, state_dir)
    }
    fn startup_read(&self) -> Result<Option<String>, car_control::host::Raised> {
        self.inner.startup_read()
    }
    fn startup_install(&self, command: &str) -> Result<bool, car_control::host::Raised> {
        self.inner.startup_install(command)
    }
    fn startup_uninstall(&self) -> Result<bool, car_control::host::Raised> {
        self.inner.startup_uninstall()
    }
    fn protocol_value(&self) -> Result<Option<String>, car_control::host::Raised> {
        self.inner.protocol_value()
    }
    fn notification_identity_owner(
        &self,
        home: &str,
    ) -> Result<Option<bool>, car_control::host::Raised> {
        self.inner.notification_identity_owner(home)
    }
    fn python_launcher(&self) -> Result<PathBuf, car_control::host::Raised> {
        self.inner.python_launcher()
    }
    fn launch(
        &self,
        argv: &[String],
        _cwd: &Path,
        _flags: u32,
    ) -> Result<Box<dyn Launched>, car_control::host::Raised> {
        self.launched.lock().unwrap().push(argv.to_vec());
        Ok(Box::new(Ended))
    }
    fn launch_without(
        &self,
        argv: &[String],
        cwd: &Path,
        flags: u32,
        _removed: &str,
    ) -> Result<Box<dyn Launched>, car_control::host::Raised> {
        self.launch(argv, cwd, flags)
    }
    fn power_available(
        &self,
        action: &str,
    ) -> Result<(bool, Option<String>), car_control::host::Raised> {
        self.inner.power_available(action)
    }
    fn internet(&self) -> Result<Option<bool>, car_control::host::Raised> {
        self.inner.internet()
    }
    fn process_context(&self) -> Result<Value, car_control::host::Raised> {
        self.contexts
            .lock()
            .unwrap()
            .push(std::thread::current().name().map(str::to_owned));
        let delay = *self.context_delay.lock().unwrap();
        if let Some(delay) = delay {
            std::thread::sleep(delay);
        }
        self.inner.process_context()
    }
    fn process_there(&self, pid: u32) -> bool {
        self.inner.process_there(pid)
    }
    fn system(&self) -> Value {
        self.inner.system()
    }
}

// --------------------------------------------------------------------------------------------------- the outside

/// A shell that answers `code` to everything (`pwsh.run` patched to answer it): no shortcut is made or read.
pub struct EndsWith(pub i32);

impl car_platform::shortcut::Shell for EndsWith {
    fn ask(
        &self,
        _ask: &car_platform::shortcut::Ask,
        _limit: Duration,
    ) -> Result<i32, car_platform::shortcut::NoAnswer> {
        Ok(self.0)
    }
}

/// SystemOutside, every call written down (`name` or `name\targument`).
pub struct Recording {
    inner: SystemOutside,
    pub calls: Mutex<Vec<String>>,
    /// The Desktop removal's shell answers this code instead of reading (`patch.object(pwsh, "run", ...)`).
    pub desktop_shell: Mutex<Option<i32>>,
    /// `patch.object(App, "backend", lambda _self: Stand())` (seat core5): the engine found, and the look its
    /// `app_identity()` took ("unmatched", "closed", or "" for none) - no identity; the doctor's live view of it refused
    /// (the stand-in's own checks are none). None: SystemOutside's.
    pub backend: Mutex<Option<(Backend, String)>>,
    /// `_app_paired(app, backend)` as the pairing answered it (seat heldfix: the app's main and server pids, and the
    /// engine whose look that was - another official one where the app serves from it), over `backend`'s. None: as
    /// `backend` says (no identity), or SystemOutside's.
    pub paired: Mutex<Option<car_bin::seam::Paired>>,
    /// `app.source().latest_failures(now - 60)` as the doctor reads it: a Codex home whose history reads (the tag
    /// fixture's), or None for SystemOutside's.
    pub history: Mutex<Option<History>>,
}

impl Recording {
    pub fn new() -> Arc<Recording> {
        Arc::new(Recording {
            inner: SystemOutside,
            calls: Mutex::new(Vec::new()),
            desktop_shell: Mutex::new(None),
            backend: Mutex::new(None),
            paired: Mutex::new(None),
            history: Mutex::new(None),
        })
    }
    fn note(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }
    /// The calls named `name` (with or without an argument).
    pub fn called(&self, name: &str) -> Vec<String> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|each| each.as_str() == name || each.starts_with(&format!("{name}\t")))
            .cloned()
            .collect()
    }
    pub fn forget(&self) {
        self.calls.lock().unwrap().clear();
    }
}

impl Outside for Recording {
    fn register_aumid(&self, icon: Option<&str>) -> Result<bool, Raised> {
        self.note("register_aumid".into());
        self.inner.register_aumid(icon)
    }
    fn unregister_aumid(&self) -> Result<bool, Raised> {
        self.note("unregister_aumid".into());
        self.inner.unregister_aumid()
    }
    fn install_protocol(&self, command: &str) -> Result<bool, Raised> {
        self.note("install_protocol".into());
        self.inner.install_protocol(command)
    }
    fn uninstall_protocol(&self) -> Result<bool, Raised> {
        self.note("uninstall_protocol".into());
        self.inner.uninstall_protocol()
    }
    fn shortcut_install(&self, opens: &Opens) -> Result<bool, ShortcutFailure> {
        self.note("shortcut_install".into());
        self.inner.shortcut_install(opens)
    }
    fn shortcut_uninstall(&self) -> std::io::Result<bool> {
        self.note("shortcut_uninstall".into());
        self.inner.shortcut_uninstall()
    }
    fn desktop_install(&self, home: &str, opens: &Opens) -> Result<bool, ShortcutFailure> {
        self.note("desktop_install".into());
        self.inner.desktop_install(home, opens)
    }
    fn desktop_uninstall(&self, home: &str) -> Result<bool, ShortcutFailure> {
        self.note("desktop_uninstall".into());
        match *self.desktop_shell.lock().unwrap() {
            // car-platform's own removal, its shell answering `code`; failures named as SystemOutside names them.
            Some(code) => {
                car_platform::shortcut::uninstall_desktop(&EndsWith(code), Path::new(home)).map_err(
                    |error| match error {
                        car_platform::shortcut::ShortcutError::DesktopTaken => {
                            ShortcutFailure::Taken(error.to_string())
                        }
                        other => ShortcutFailure::Failed(other.to_string()),
                    },
                )
            }
            None => self.inner.desktop_uninstall(home),
        }
    }
    fn addremove_register(
        &self,
        home: &str,
        edition: &str,
        version: &str,
        name: &str,
    ) -> Result<(), Raised> {
        self.note("addremove_register".into());
        self.inner.addremove_register(home, edition, version, name)
    }
    fn addremove_unregister(&self, home: &str) -> Result<bool, Raised> {
        self.note("addremove_unregister".into());
        self.inner.addremove_unregister(home)
    }
    fn addremove_remove_kept(&self, home: &str) -> bool {
        self.note("addremove_remove_kept".into());
        self.inner.addremove_remove_kept(home)
    }
    fn backend(&self, app: &App) -> Result<Backend, Raised> {
        match &*self.backend.lock().unwrap() {
            Some((stand, _look)) => Ok(stand.clone()),
            None => self.inner.backend(app),
        }
    }
    fn backend_logged(&self) -> Vec<String> {
        self.inner.backend_logged()
    }
    fn engine_word(&self, app: &App, version: &str) -> Option<String> {
        self.inner.engine_word(app, version)
    }
    fn app_paired(&self, app: &App, backend: &Backend) -> Paired {
        if let Some(paired) = &*self.paired.lock().unwrap() {
            return paired.clone();
        }
        match &*self.backend.lock().unwrap() {
            Some((_stand, look)) => Paired {
                identity: None,
                looked: backend.clone(),
                app_look: look.clone(),
            },
            None => self.inner.app_paired(app, backend),
        }
    }
    fn app_running_now(&self) -> Option<bool> {
        self.inner.app_running_now()
    }
    fn resource_users(&self, path: &Path) -> Option<String> {
        self.inner.resource_users(path)
    }
    fn history(&self, app: &App, since: f64) -> History {
        if let Some(history) = &*self.history.lock().unwrap() {
            return history.clone();
        }
        self.inner.history(app, since)
    }
    fn run_watcher(&self, app: &App, once: bool, poll: Option<i128>) -> i32 {
        self.note("run_watcher".into());
        self.inner.run_watcher(app, once, poll)
    }
    fn announce_request(&self, app: &App, thread_id: &str) {
        self.note(format!("announce_request\t{thread_id}"));
        self.inner.announce_request(app, thread_id)
    }
    fn activation_failed(&self, app: &App, uri: &str) {
        self.inner.activation_failed(app, uri)
    }
    fn announce_cancelled(&self, app: &App, thread_id: &str, open_codex: bool) {
        self.note(format!("announce_cancelled\t{thread_id}"));
        self.inner.announce_cancelled(app, thread_id, open_codex)
    }
    fn open_dashboard(&self, home: &str, page: &str) -> Result<bool, Raised> {
        self.note("open_dashboard".into());
        self.inner.open_dashboard(home, page)
    }
    fn open_chat(&self, home: &str, thread_id: &str) -> Result<bool, Raised> {
        self.note("open_chat".into());
        self.inner.open_chat(home, thread_id)
    }
    fn power_stop(&self, app: &App, uri: &str, log: &mut dyn FnMut(&str)) -> String {
        self.note("power_stop".into());
        self.inner.power_stop(app, uri, log)
    }
    fn official_engine(&self, path: &Path) -> Option<(bool, String)> {
        self.inner.official_engine(path)
    }
    fn doctor_live_view(&self, app: &App, backend: &Backend) -> Result<Value, Raised> {
        if self.backend.lock().unwrap().is_some() {
            return Err(Raised::new(
                "AdapterError",
                "a stand-in engine has no live checks",
            ));
        }
        self.inner.doctor_live_view(app, backend)
    }
}

// ---------------------------------------------------------------------------------------------- the command line

/// A machine over `host` and `outside`, the edition's plugs made by `factory`, the environment the process's with
/// `extra` over it (a value of "" unsets the name).
pub fn machine(
    host: Arc<Knobs>,
    outside: Arc<Recording>,
    factory: car_watcher::api::Factory,
    extra: &[(&str, &str)],
) -> Machine {
    let extra: Vec<(String, String)> = extra
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    Machine {
        host,
        outside,
        project_root: root(),
        env: Arc::new(move |name: &str| {
            match extra
                .iter()
                .find(|(each, _)| each.eq_ignore_ascii_case(name))
            {
                Some((_, value)) if value.is_empty() => None,
                Some((_, value)) => Some(value.clone()),
                None => std::env::var(name).ok(),
            }
        }),
        plugs: Arc::new(Plugs::new(factory)),
    }
}

/// `codex-auto-resume <words>` in process on `machine`: (code, stdout, stderr), CRLF read as LF.
pub fn cli(machine: &Machine, words: &[&str]) -> (i32, String, String) {
    let all: Vec<String> = words.iter().map(|each| (*each).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = {
        let mut io = Io {
            out: &mut out,
            err: &mut err,
            silent: false,
        };
        match car_bin::argparse::parse_args(
            car_bin::parsers_gen::PARSERS,
            car_bin::parsers_gen::CLI,
            &all,
        ) {
            Ok(args) => car_bin::cli::run(machine, &args, &mut io),
            Err(exit) => car_bin::roles::shown(exit, &mut io),
        }
    };
    (
        code,
        String::from_utf8_lossy(&out).replace("\r\n", "\n"),
        String::from_utf8_lossy(&err).replace("\r\n", "\n"),
    )
}

/// A fresh folder `name` under the scratch place (removed first).
pub fn fresh(place: &Path, name: &str) -> PathBuf {
    let folder = place.join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}
