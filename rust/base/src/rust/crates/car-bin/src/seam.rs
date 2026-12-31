//! What the command line asks of the machine beyond car-control's Host, behind one trait, so that a test stands in
//! for every answer and nothing here writes the registry, a shortcut or the real installation (brief rule 3).
//!
//! Two kinds of method:
//!
//! * **the registrations** (`startup.register_aumid`, `install_protocol`, `shortcut.*`, `addremove.*`): car-platform's,
//!   which [`SystemOutside`] calls over `WinRegistry::current_user()` and PowerShell;
//! * **the engine and the watcher** (`App.backend()`, the app's pairing, `compatio.engine_word`, the Restart Manager,
//!   the history's readability, `App.run`, the notifier, opening the Dashboard): S3.3's (car-codex `codex/pairing`,
//!   `compat/*`), P6's (car-watcher `runtime/app.py`) and car-surface's, not ported yet. [`SystemOutside`] refuses each
//!   as the reference meets a failure of that call, and the integration hands the real ones in (GROUNDWORK, S5.2).
//!
//! Every method says which Python call it answers.

use std::path::Path;
use std::sync::Arc;

use car_machine::json::Value;
use car_watcher::parts::{AppParts, CommandLine, Lines, Report};

use crate::cli::App;

mod app;
use app::{command_app, no_engine};

/// What a call raised: the Python class and `str(exc)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raised {
    pub class: String,
    pub message: String,
}

impl Raised {
    pub fn new(class: &str, message: impl Into<String>) -> Self {
        Self {
            class: class.to_owned(),
            message: message.into(),
        }
    }
}

/// `shortcut`'s two failures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShortcutFailure {
    /// `DesktopTaken`: another shortcut has the name; `str(exc)`.
    Taken(String),
    /// `ShortcutError`: `str(exc)`.
    Failed(String),
}

/// What the Start-menu entry and a Desktop shortcut open (`_what_the_entry_opens`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opens {
    pub target: String,
    pub arguments: Option<String>,
    pub icon: Option<String>,
    pub description: String,
}

/// `App.backend()`: the engine found and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backend {
    pub codex_exe: String,
    pub engine_version: String,
}

/// `backend.app_identity()` and the look it took (`app_look`: "closed", "unmatched", ...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    /// `(identity["pid"], identity["server"]["pid"])`.
    pub identity: Option<(i64, i64)>,
    /// The backend whose look that was (`_app_paired`'s second answer).
    pub looked: Backend,
    pub app_look: String,
}

/// `app.source().latest_failures(now - 60)`, as `doctor` reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum History {
    Readable,
    /// `HistoryNotYet`.
    NotYet,
    /// Any other exception: its class.
    Failed(String),
}

/// The outside world of the command line.
pub trait Outside: Send + Sync {
    // ------------------------------------------------------------------ registrations (car-platform)
    /// `startup.register_aumid(icon)`.
    fn register_aumid(&self, icon: Option<&str>) -> Result<bool, Raised>;
    /// `startup.unregister_aumid()`.
    fn unregister_aumid(&self) -> Result<bool, Raised>;
    /// `startup.install_protocol(command)`.
    fn install_protocol(&self, command: &str) -> Result<bool, Raised>;
    /// `startup.uninstall_protocol()`.
    fn uninstall_protocol(&self) -> Result<bool, Raised>;
    /// `shortcut.install(**opens)`.
    fn shortcut_install(&self, opens: &Opens) -> Result<bool, ShortcutFailure>;
    /// `shortcut.uninstall()`.
    fn shortcut_uninstall(&self) -> std::io::Result<bool>;
    /// `shortcut.shortcut_path().name`.
    fn shortcut_name(&self) -> String {
        car_platform::shortcut::SHORTCUT_NAME.to_owned()
    }
    /// `shortcut.install_desktop(home, **opens)`.
    fn desktop_install(&self, home: &str, opens: &Opens) -> Result<bool, ShortcutFailure>;
    /// `shortcut.uninstall_desktop(home)`.
    fn desktop_uninstall(&self, home: &str) -> Result<bool, ShortcutFailure>;
    /// `addremove.register(home, edition, version, name)`.
    fn addremove_register(
        &self,
        home: &str,
        edition: &str,
        version: &str,
        name: &str,
    ) -> Result<(), Raised>;
    /// `addremove.unregister(home)`: whether an entry was removed.
    fn addremove_unregister(&self, home: &str) -> Result<bool, Raised>;
    /// `addremove.remove_kept(home)`.
    fn addremove_remove_kept(&self, home: &str) -> bool;

    /// `app.mutex(timeout)` entered: a guard holding the watcher's mutex until dropped, or `str(AdapterError)`
    /// ("mutex_busy" when another holds it past the wait).
    fn watcher_mutex(
        &self,
        state_dir: &Path,
        timeout: f64,
    ) -> Result<Box<dyn std::any::Any>, Raised> {
        let mut mutex = car_platform::sync::Mutex::new(&state_dir.to_string_lossy(), timeout)
            .map_err(|error| Raised::new("AdapterError", error.0))?;
        mutex
            .enter()
            .map_err(|error| Raised::new("AdapterError", error.0))?;
        Ok(Box::new(Held(mutex)))
    }

    // ------------------------------------------------------------------ the engine and the watcher (S3.3, P6)
    fn product_lines(&self, _app: &App, _report: Report<'_>) -> Option<Lines> {
        None
    }
    /// `app.backend()`: the engine, or the ConfigError/AdapterError it raised (`str(exc)`). `app` names the override
    /// (`app.codex_exe_override`) and the Codex home.
    fn backend(&self, app: &App) -> Result<Backend, Raised>;
    /// The lines the last [`Outside::backend`] logged through `app.logger` (in order), each once: the caller logs
    /// them, so that the console mirrors them as it mirrors every line of the App's.
    fn backend_logged(&self) -> Vec<String> {
        Vec::new()
    }
    /// `compatio.engine_word(app.paths, version)`.
    fn engine_word(&self, app: &App, version: &str) -> Option<String> {
        let _ = (app, version);
        None
    }
    /// NU11: whether the engine [`Outside::backend`] found was accepted on the second route (Codex's app server,
    /// `codex queue` having changed), for the words of `status` and `doctor`. A seam that has no engine says false.
    fn engine_on_app_server(&self) -> bool {
        false
    }
    /// `_app_paired(app, backend)`: the lines the App logged meanwhile are [`Outside::backend_logged`]'s after it.
    fn app_paired(&self, app: &App, backend: &Backend) -> Paired {
        let _ = app;
        Paired {
            identity: None,
            looked: backend.clone(),
            app_look: "unmatched".to_owned(),
        }
    }
    /// `codex.pairing.app_running_now()`: True, False, or None where it cannot be told.
    fn app_running_now(&self) -> Option<bool> {
        None
    }
    /// `windows.resource_users(path)`: None when the Restart Manager answered, else `str(AdapterError)`.
    fn resource_users(&self, path: &Path) -> Option<String>;
    /// `app.source().latest_failures(now - 60)`: `app.source()` is `LocalSource(app.codex_home,
    /// chains=chain_memory(app.paths.split_chains_file))`.
    fn history(&self, app: &App, since: f64) -> History {
        let _ = (app, since);
        History::Failed("NotImplementedError".to_owned())
    }
    /// `app.run(once=..., poll=...)`: the watcher in the foreground.
    fn run_watcher(&self, app: &App, once: bool, poll: Option<i128>) -> i32 {
        let _ = (app, once, poll);
        1
    }
    fn announce_request(&self, app: &App, thread_id: &str);
    fn activation_failed(&self, app: &App, uri: &str);
    /// `notifier.deliver(notifier.with_open_codex(notifier.build_cancelled(thread, notice_kinds.chosen(app.settings)),
    /// open_codex), inbox=None, setting=False)`: Windows' toast, never a card (this process has no icon).
    fn announce_cancelled(&self, app: &App, thread_id: &str, open_codex: bool) {
        let _ = (app, thread_id, open_codex);
    }
    /// `tray.open_dashboard(home, page)` (cut C6) and `tray.open_chat(home, thread)`: whether a window took it or was
    /// started, or what they raised (which ends the reference's command).
    fn open_dashboard(&self, home: &str, page: &str) -> Result<bool, Raised> {
        let _ = (home, page);
        Ok(false)
    }
    fn open_chat(&self, home: &str, thread_id: &str) -> Result<bool, Raised> {
        let _ = (home, thread_id);
        Ok(false)
    }
    /// `notifier.activate(uri, control=Control(app.paths), announce=lambda notice: notifier.deliver(notice, inbox=None,
    /// setting=False), log=app.logger.info, stay=notice_kinds.chosen(app.settings))` for a power-stop URI: its word
    /// ("stopped" or another), each line it logged handed to `log`.
    fn power_stop(&self, app: &App, uri: &str, log: &mut dyn FnMut(&str)) -> String {
        let _ = (app, uri, log);
        "refused".to_owned()
    }
    /// `codex.pairing.official_engine(path)`: (official, reason), or None where it cannot be told (S3.3's).
    fn official_engine(&self, path: &Path) -> Option<(bool, String)> {
        let _ = path;
        None
    }
    /// `compatio.live_view(app.paths, app.codex_home, backend=backend, discovery={}, source=app.source())`.
    fn doctor_live_view(&self, app: &App, backend: &Backend) -> Result<Value, Raised>;
    /// The engine join of a watcher run in this process. Codex's unless the machine was made for another app.
    fn engine_maker(&self) -> Box<dyn car_watcher::app::EngineMaker> {
        car_watcher::parts::codex::parts().maker()
    }
    /// Whether setup finds the app here, and one it can be added to (`setup-answers`).
    fn setup_finds_app(&self) -> bool {
        car_watcher::parts::codex::parts().setup_finds_app()
    }
}

/// A held mutex, let go when dropped.
struct Held(car_platform::sync::Mutex);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.exit();
    }
}

/// The real machine: car-platform's registrations over `HKCU`; the engine found, checked and asked as the reference's
/// command line does (car-watcher `cliengine`, seat coreport), the watcher run in this process, and the cancel's
/// notice raised as Windows' toast. The pairing, the Restart Manager, the history, the Dashboard and the power stop are
/// still the trait's defaults (GROUNDWORK "Seat coreport"); seat coreport2 hands each of them in, one by one.
pub struct SystemOutside {
    /// None: Codex's, as for every caller that names this machine plainly.
    parts: Option<Arc<dyn AppParts>>,
}

/// This machine, asked about Codex: the name callers used while there was no other app.
#[allow(non_upper_case_globals)]
pub const SystemOutside: SystemOutside = SystemOutside { parts: None };

/// The lines the last `backend()` of this process logged, until the caller takes them.
static LOGGED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn raised(refusal: car_watcher::cliengine::Refusal) -> Raised {
    Raised::new(&refusal.class, refusal.message)
}

/// `_app_paired`'s answer as `status` and `doctor` read it: the app's `(identity["pid"], identity["server"]["pid"])`
/// (`%d`; none unless both are integers), the backend whose look that was, and its `app_look` - "matched",
/// "unmatched", "closed", or "None" where the look was never taken (the reference's `str(None)`; only "unmatched"
/// changes the line, so "closed" and "None" both say "not running / not paired").
pub(crate) fn paired_of(pairing: car_watcher::cliengine::Pairing) -> Paired {
    let pid = |value: Option<&Value>| match value {
        Some(Value::Int(number)) => number.as_i64(),
        _ => None,
    };
    let identity = pairing.identity.as_ref().and_then(|found| {
        let Value::Object(map) = found else {
            return None;
        };
        let server = match map.get("server") {
            Some(Value::Object(server)) => pid(server.get("pid")),
            _ => None,
        };
        Some((pid(map.get("pid"))?, server?))
    });
    Paired {
        identity,
        looked: Backend {
            codex_exe: pairing.looked.codex_exe,
            engine_version: pairing.looked.engine_version,
        },
        app_look: pairing.app_look.unwrap_or("None").to_owned(),
    }
}

fn startup_error(error: car_platform::startup::StartupError) -> Raised {
    Raised::new("StartupError", error.0)
}

fn shortcut_failure(error: car_platform::shortcut::ShortcutError) -> ShortcutFailure {
    match error {
        car_platform::shortcut::ShortcutError::DesktopTaken => {
            ShortcutFailure::Taken(error.to_string())
        }
        other => ShortcutFailure::Failed(other.to_string()),
    }
}

impl Outside for SystemOutside {
    fn register_aumid(&self, icon: Option<&str>) -> Result<bool, Raised> {
        car_platform::startup::register_aumid(
            &car_platform::registry::WinRegistry::current_user(),
            icon.map(Path::new),
        )
        .map_err(startup_error)
    }
    fn unregister_aumid(&self) -> Result<bool, Raised> {
        Ok(car_platform::startup::unregister_aumid(
            &car_platform::registry::WinRegistry::current_user(),
        ))
    }
    fn install_protocol(&self, command: &str) -> Result<bool, Raised> {
        car_platform::startup::install_protocol(
            &car_platform::registry::WinRegistry::current_user(),
            command,
        )
        .map_err(startup_error)
    }
    fn uninstall_protocol(&self) -> Result<bool, Raised> {
        Ok(car_platform::startup::uninstall_protocol(
            &car_platform::registry::WinRegistry::current_user(),
        ))
    }
    fn shortcut_install(&self, opens: &Opens) -> Result<bool, ShortcutFailure> {
        car_platform::shortcut::install(
            &car_platform::shortcut::SystemShell,
            Path::new(&opens.target),
            opens.arguments.as_deref().unwrap_or(""),
            opens.icon.as_deref().map(Path::new),
            Some(car_platform::startup::AUMID),
            &opens.description,
        )
        .map_err(shortcut_failure)
    }
    fn shortcut_uninstall(&self) -> std::io::Result<bool> {
        car_platform::shortcut::try_uninstall()
    }
    fn desktop_install(&self, home: &str, opens: &Opens) -> Result<bool, ShortcutFailure> {
        car_platform::shortcut::install_desktop(
            &car_platform::shortcut::SystemShell,
            Path::new(home),
            Path::new(&opens.target),
            opens.arguments.as_deref().unwrap_or(""),
            opens.icon.as_deref().map(Path::new),
            Some(car_platform::startup::AUMID),
            &opens.description,
        )
        .map_err(shortcut_failure)
    }
    fn desktop_uninstall(&self, home: &str) -> Result<bool, ShortcutFailure> {
        car_platform::shortcut::uninstall_desktop(
            &car_platform::shortcut::SystemShell,
            Path::new(home),
        )
        .map_err(shortcut_failure)
    }
    fn addremove_register(
        &self,
        home: &str,
        edition: &str,
        version: &str,
        name: &str,
    ) -> Result<(), Raised> {
        car_platform::addremove::register(
            &car_platform::registry::WinRegistry::current_user(),
            Path::new(home),
            edition,
            &["standard", "advanced"],
            version,
            Some(name),
        )
        .map(|_| ())
        .map_err(startup_error)
    }
    fn addremove_unregister(&self, home: &str) -> Result<bool, Raised> {
        car_platform::addremove::unregister(
            &car_platform::registry::WinRegistry::current_user(),
            Path::new(home),
            &["standard", "advanced"],
        )
        .map(|removed| !removed.is_empty())
        .map_err(startup_error)
    }
    fn addremove_remove_kept(&self, home: &str) -> bool {
        car_platform::addremove::remove_kept(Path::new(home))
    }

    fn product_lines(&self, app: &App, report: Report<'_>) -> Option<Lines> {
        self.parts()
            .commands()?
            .lines(&command_app(app, &app.state_dir()), report)
    }

    fn backend(&self, app: &App) -> Result<Backend, Raised> {
        let parts = self.parts();
        let commands = parts.commands().ok_or_else(no_engine)?;
        let (found, logged) = commands.backend(
            &command_app(app, &app.state_dir()),
            &app.machine.plugs.get(&app.paths),
        );
        *LOGGED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = logged;
        found
            .map(|found| Backend {
                codex_exe: found.codex_exe,
                engine_version: found.engine_version,
            })
            .map_err(raised)
    }
    fn app_paired(&self, app: &App, backend: &Backend) -> Paired {
        let parts = self.parts();
        let Some(commands) = parts.commands() else {
            // As a look that was never taken: no app found, and none claimed to be closed.
            return Paired {
                identity: None,
                looked: backend.clone(),
                app_look: "None".to_owned(),
            };
        };
        let (pairing, logged) = commands.paired(
            &command_app(app, &app.state_dir()),
            &app.machine.plugs.get(&app.paths),
            &car_watcher::cliengine::Found {
                codex_exe: backend.codex_exe.clone(),
                engine_version: backend.engine_version.clone(),
            },
        );
        LOGGED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(logged);
        paired_of(pairing)
    }
    fn app_running_now(&self) -> Option<bool> {
        self.parts().app_running()
    }
    fn official_engine(&self, path: &Path) -> Option<(bool, String)> {
        let parts = self.parts();
        Some(parts.commands()?.official_engine(&path.to_string_lossy()))
    }
    fn history(&self, app: &App, since: f64) -> History {
        let parts = self.parts();
        let Some(commands) = parts.commands() else {
            return History::Failed("NotImplementedError".to_owned());
        };
        match commands.history(&command_app(app, &app.state_dir()), since) {
            Ok(()) => History::Readable,
            Err(class) if class == "HistoryNotYet" => History::NotYet,
            Err(class) => History::Failed(class),
        }
    }
    fn resource_users(&self, path: &Path) -> Option<String> {
        car_platform::inventory::resource_users(&[&path.to_string_lossy()])
            .err()
            .map(|refused| refused.0.to_owned())
    }
    fn backend_logged(&self) -> Vec<String> {
        std::mem::take(
            &mut *LOGGED
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
    fn engine_word(&self, app: &App, version: &str) -> Option<String> {
        let parts = self.parts();
        parts.commands()?.engine_word(
            &command_app(app, &app.state_dir()),
            version,
            self.engine_on_app_server(),
        )
    }
    fn engine_on_app_server(&self) -> bool {
        let parts = self.parts();
        parts.commands().is_some_and(CommandLine::on_app_server)
    }
    fn doctor_live_view(&self, app: &App, backend: &Backend) -> Result<Value, Raised> {
        let parts = self.parts();
        let commands = parts.commands().ok_or_else(no_engine)?;
        commands
            .live_view(&command_app(app, &app.state_dir()), &backend.codex_exe)
            .map_err(|class| Raised::new(&class, ""))
    }
    fn engine_maker(&self) -> Box<dyn car_watcher::app::EngineMaker> {
        self.parts().maker()
    }
    fn setup_finds_app(&self) -> bool {
        self.parts().setup_finds_app()
    }
    fn run_watcher(&self, app: &App, once: bool, poll: Option<i128>) -> i32 {
        // Seat guardfix (REVIEW-gate2 NOTE 1): a `run` that would draw the watcher's icon runs it in the home's host,
        // which alone draws it in the Rust product; where the host cannot be started, here as before.
        let setting = match app.settings.get("codex_exe") {
            Some(car_machine::json::Value::Str(named)) => named.as_str().map(str::to_owned),
            _ => None,
        };
        let argument = app.codex_exe_override.is_some() && app.codex_exe_override != setting;
        let show_tray = app
            .settings
            .get("show_tray")
            .is_none_or(car_machine::pyval::truthy);
        let host_there = car_platform::startup::host_program(Path::new(&app.paths.home)).is_file();
        if car_watcher::cliengine::hands_to_host(
            once,
            poll.map(|_| 0),
            argument,
            show_tray,
            host_there,
        ) && let Some(code) = car_watcher::cliengine::run_through_host(
            &app.paths.home,
            &app.paths.state_dir,
            &app.paths.log_file,
            &app.codex_home,
            app.console(),
        ) {
            return code;
        }
        car_watcher::cliengine::run(
            app.paths.clone(),
            &app.machine.project_root,
            &app.codex_home,
            app.codex_exe_override.as_deref(),
            app.machine.plugs.get(&app.paths),
            std::sync::Arc::clone(&app.machine.host),
            self.engine_maker(),
            once,
            poll.map(|each| {
                i64::try_from(each).unwrap_or(if each < 0 { i64::MIN } else { i64::MAX })
            }),
            app.console(),
        )
    }
    fn open_dashboard(&self, home: &str, page: &str) -> Result<bool, Raised> {
        car_watcher::dashboard::open_dashboard(Path::new(home), Some(page), None)
            .map_err(|refused| Raised::new(refused.class(), ""))
    }
    fn open_chat(&self, home: &str, thread_id: &str) -> Result<bool, Raised> {
        car_watcher::dashboard::open_chat(Path::new(home), &Value::from(thread_id))
            .map_err(|refused| Raised::new(refused.class(), ""))
    }
    fn power_stop(&self, app: &App, uri: &str, log: &mut dyn FnMut(&str)) -> String {
        let host = std::sync::Arc::clone(&app.machine.host);
        let environ = |name: &str| host.environ(name);
        let windows = || host.windows_languages();
        let locale = car_words::l10n::current(&environ, &windows);
        let clock = car_platform::localclock::Crt;
        let speech = car_surface::speech::Speech::new(locale, &clock);
        let stay = Value::Array(
            car_policy::settings::notice_kinds::chosen(&Value::Object(app.settings.clone()))
                .into_iter()
                .map(Value::from)
                .collect(),
        );
        let said = std::cell::RefCell::new(Vec::new());
        let logged = |line: &str| {
            said.borrow_mut().push(line.to_owned());
            Ok(())
        };
        let announce = |notice: car_surface::notifier::Notice| {
            car_watcher::notices::deliver(&notice, None, &Value::Bool(false))
                .map(|_| ())
                .map_err(|failed| car_surface::seam::Raised::new(failed.class()))
        };
        let buttons = crate::uris::StopButton(app);
        let with = car_surface::notifier::Activation {
            control: Some(&buttons),
            open_dashboard: None,
            announce: Some(&announce),
            log: Some(&logged),
            open_link: None,
            stay,
            open_chat: None,
        };
        let word = car_surface::notifier::activate(&speech, &Value::from(uri), &with)
            .unwrap_or_else(|class| class.to_owned());
        for line in said.into_inner() {
            log(&line);
        }
        word
    }
    fn activation_failed(&self, app: &App, uri: &str) {
        let host = app.host();
        let locale =
            car_words::l10n::current(&|name| host.environ(name), &|| host.windows_languages());
        let speech = car_surface::speech::Speech::new(locale, &car_platform::localclock::Crt);
        if let Some(content) = crate::uris::failure(&speech, uri) {
            let shell = car_surface::seam::SystemPowerShell::system();
            let _ = car_surface::notify::show_content(&shell, &content, false);
        }
    }
    fn announce_cancelled(&self, app: &App, thread_id: &str, open_codex: bool) {
        cancel_notice(app, thread_id, open_codex, false);
    }
    fn announce_request(&self, app: &App, thread_id: &str) {
        cancel_notice(app, thread_id, false, true);
    }
}
fn cancel_notice(app: &App, thread_id: &str, open_codex: bool, requested: bool) {
    let host = std::sync::Arc::clone(&app.machine.host);
    let environ = |name: &str| host.environ(name);
    let windows = || host.windows_languages();
    let locale = car_words::l10n::current(&environ, &windows);
    let clock = car_platform::localclock::Crt;
    let speech = car_surface::speech::Speech::new(locale, &clock);
    let stay = Value::Array(
        car_policy::settings::notice_kinds::chosen(&Value::Object(app.settings.clone()))
            .into_iter()
            .map(Value::from)
            .collect(),
    );
    let Ok(notice) =
        car_surface::notifier::cancel_receipt(&speech, &Value::from(thread_id), &stay, requested)
    else {
        return;
    };
    let Ok(notice) = car_surface::notifier::with_open_codex(&notice, open_codex) else {
        return;
    };
    let _ = car_watcher::notices::deliver(&notice, None, &Value::Bool(false));
}

#[cfg(test)]
mod paired_tests {
    //! `paired_of`: what car-bin's real outside makes of the pairing car-watcher found, before `status` and `doctor`
    //! turn it into their "ChatGPT app" line (the twin tests/twin_app_server_lines.rs stands in for this step).
    use super::paired_of;
    use car_machine::json::from_str;
    use car_watcher::cliengine::{Found, Pairing};

    fn pairing(identity: Option<&str>, app_look: Option<&'static str>) -> Pairing {
        Pairing {
            identity: identity.map(|text| from_str(text).unwrap()),
            looked: Found {
                codex_exe: "C:/codex/codex.exe".to_owned(),
                engine_version: "0.99.0".to_owned(),
            },
            app_look,
        }
    }

    #[test]
    fn a_look_never_taken_is_none_and_the_others_are_kept() {
        for (look, said) in [
            (None, "None"),
            (Some("closed"), "closed"),
            (Some("unmatched"), "unmatched"),
            (Some("matched"), "matched"),
        ] {
            let paired = paired_of(pairing(None, look));
            assert_eq!(paired.app_look, said);
            assert_eq!(paired.identity, None);
            assert_eq!(
                (
                    paired.looked.codex_exe.as_str(),
                    paired.looked.engine_version.as_str()
                ),
                ("C:/codex/codex.exe", "0.99.0")
            );
        }
    }

    #[test]
    fn the_identity_is_the_apps_pid_and_its_servers_both_integers() {
        let paired = paired_of(pairing(
            Some(r#"{"pid": 4321, "server": {"pid": 8765, "exe": "x"}}"#),
            Some("matched"),
        ));
        assert_eq!(paired.identity, Some((4321, 8765)));
        for identity in [
            r#"{"pid": 4321}"#,
            r#"{"pid": 4321, "server": null}"#,
            r#"{"pid": 4321, "server": {"pid": "8765"}}"#,
            r#"{"pid": 43.5, "server": {"pid": 8765}}"#,
            r#"{"server": {"pid": 8765}}"#,
            r#"[4321, 8765]"#,
        ] {
            let paired = paired_of(pairing(Some(identity), Some("unmatched")));
            assert_eq!(paired.identity, None, "{identity}");
            assert_eq!(paired.app_look, "unmatched");
        }
    }
}
