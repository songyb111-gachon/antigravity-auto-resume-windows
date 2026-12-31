//! Installer and updater commands, on the runtime home, with the exit codes older updaters read.
//! Setup claims the home and writes runtime.json and the icon. The sign-in value runs the watcher
//! host, and the link handler runs the core.

use car_config::Which;
use std::path::{Path, PathBuf};

use car_machine::json::{Map, Options, Str, Value, to_string};
use car_machine::pyval;

use crate::argparse::Namespace;
use crate::cli::{self, App, CliError, Io, Machine, progress};

mod claim;
mod first;
mod repair;
pub use claim::OCCUPIED_NAMES;

pub const PLUGIN_NAME: &str = car_config::names::SLUG;
pub const LAUNCHER_NAME: &str = "watcher-launcher.py";
pub const RUNTIME_CONFIG: &str = car_config::names::RUNTIME;
pub const ICON_NAME: &str = car_config::names::ICON;
pub const ENV_RUNTIME_HOME: &str = car_config::names::ENV_PLUGIN_HOME;
pub const ENV_WILL_LOOK_AGAIN: &str = car_config::names::ENV_SETUP_WILL_LOOK_AGAIN;
pub const ENV_SAYS_LEFT_STOPPED: &str = car_config::names::ENV_SETUP_SAYS_LEFT_STOPPED;
pub const ENV_SAYS_STARTED_AGAIN: &str = car_config::names::ENV_SETUP_SAYS_STARTED_AGAIN;
pub const ENV_ENGLISH: &str = car_config::names::ENV_SETUP_ENGLISH;
pub const RUNTIME_DIR_NAME: &str = car_config::names::INSTALL_ROOT;
pub const CHECK: &str = "\u{2713}";
pub const EXIT_OK: i32 = 0;
pub const EXIT_ERROR: i32 = 1;
pub const EXIT_UNCONFIRMED: i32 = 2;
pub const EXIT_DESKTOP_TAKEN: i32 = 3;
pub const EXIT_LEFT_STOPPED: i32 = 4;
pub const EXIT_STARTED_AGAIN: i32 = 5;
pub const SETUP_STEPS: i64 = 7;
/// `--edition-from`'s word where the advanced edition is entered: its features have to be off before it runs.
const FROM_STANDARD: &str = "standard";
/// `WATCHER_WAIT` (`control.WATCHER_START_TIMEOUT`).
pub const WATCHER_WAIT: f64 = car_control::lifecycle::WATCHER_START_TIMEOUT;
/// The watcher host, beside this program (PLAN 1.7).
pub const HOST: &str = car_config::names::HOST;

/// `words(key)`: English where the caller's log is, else the language this process speaks.
fn words(machine: &Machine, key: &str) -> String {
    let full = format!("msg.{key}");
    if machine.env(ENV_ENGLISH).as_deref() == Some("1") {
        return car_words::l10n::text(&full, "en", &[]).unwrap_or(full);
    }
    let host = &machine.host;
    let environ = |name: &str| host.environ(name);
    let windows = || host.windows_languages();
    car_words::l10n::message(key, &environ, &windows).unwrap_or(full)
}

fn say(machine: &Machine, io: &mut Io, key: &str) {
    let text = words(machine, key);
    io.say(&text);
}

/// What `Path.home()` raises where neither USERPROFILE nor HOMEPATH is there: the traceback's last line.
pub const NO_HOME: &str = "RuntimeError: Could not determine home directory.";

/// An exception the reference does not catch, as the dispatcher ends with it: `class: text`.
fn recursion(class: &'static str) -> CliError {
    CliError(format!("{class}: {}", car_machine::compat::RECURSION_TEXT))
}

/// Resolve the configured home or expand the profile. A missing profile must fail before any write.
pub fn runtime_home_text(env: &dyn Fn(&str) -> Option<String>) -> Result<String, CliError> {
    if let Some(given) = env(ENV_RUNTIME_HOME).filter(|each| !each.is_empty()) {
        // `Path(override).expanduser()` raises the same RuntimeError for a `~` it cannot expand.
        let home = car_config::winpath::expanduser(&given, env)
            .map_err(|_| CliError(NO_HOME.to_owned()))?;
        return claim::location(home, env);
    }
    let profile = match env("USERPROFILE").filter(|each| !each.is_empty()) {
        Some(profile) => profile,
        None => {
            car_config::winpath::expanduser("~", env).map_err(|_| CliError(NO_HOME.to_owned()))?
        }
    };
    Ok(Path::new(&profile)
        .join(RUNTIME_DIR_NAME)
        .to_string_lossy()
        .into_owned())
}

/// `runtime_home()`.
pub fn runtime_home(machine: &Machine) -> Result<String, CliError> {
    let env = |name: &str| machine.env(name);
    let text = runtime_home_text(&env)?;
    let wide: Vec<u16> = text.encode_utf16().collect();
    machine
        .host
        .os()
        .resolve(&wide)
        .map(|resolved| String::from_utf16_lossy(&resolved))
        .map_err(|_| CliError(NO_HOME.to_owned()))
}

/// `installed(home)`: both interpreters' names and the package's folder, as every published updater lays them.
pub fn installed(home: &str) -> bool {
    let runtime = Path::new(home).join("runtime");
    runtime.join("python.exe").is_file()
        && runtime.join("pythonw.exe").is_file()
        && Path::new(home)
            .join(car_config::names::APP_DIR)
            .join("src")
            .join(car_config::names::PACKAGE)
            .is_dir()
}

/// `bootstrap_command()`.
fn bootstrap_command(machine: &Machine) -> String {
    let script = Path::new(&machine.project_root)
        .join("scripts")
        .join("bootstrap.ps1");
    format!(
        "powershell -NoProfile -ExecutionPolicy Bypass -File \"{}\"",
        script.display()
    )
}

/// `installed_as_plugin()`.
fn installed_as_plugin(machine: &Machine) -> bool {
    let parts: Vec<String> = Path::new(&machine.project_root)
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.iter().any(|each| each == "plugins") && parts.iter().any(|each| each == "cache")
}

/// `install_launcher(home, mode)`, without the Python launcher a Rust installation does not have.
fn install_launcher(machine: &Machine, home: &str, mode: &str) -> Result<(), CliError> {
    claim::before_launcher(machine, home)?;
    let icon = Path::new(&machine.project_root)
        .join("assets")
        .join(ICON_NAME);
    if icon.is_file() {
        std::fs::copy(&icon, Path::new(home).join(ICON_NAME))
            .map_err(|error| CliError(error.to_string()))?;
    }
    let mut payload = Map::new();
    payload.insert(Str::from("mode"), Value::from(mode));
    payload.insert(Str::from("plugin_name"), Value::from(PLUGIN_NAME));
    payload.insert(
        Str::from("plugin_root"),
        Value::from(machine.project_root.as_str()),
    );
    payload.insert(Str::from("home"), Value::from(home));
    let text = to_string(&Value::Object(payload), &Options::new().indent(2))
        .map_err(|_| CliError("ValueError".to_owned()))?;
    // `write_text` in text mode: each line ends CRLF on disk.
    std::fs::write(
        Path::new(home).join(RUNTIME_CONFIG),
        text.replace('\n', "\r\n").as_bytes(),
    )
    .map_err(|error| CliError(error.to_string()))?;
    Ok(())
}

fn quiet_app(machine: &Machine, home: &str) -> Result<App, CliError> {
    let paths = machine.paths(Some(home)).map_err(CliError)?;
    App::new(machine, paths, None, None, false, false, "")
}

/// `start_watcher(home)`: "running", "already-running", "exited", "unconfirmed" or "not-started".
pub fn start_watcher(machine: &Machine, home: &str) -> Result<String, CliError> {
    let app = quiet_app(machine, home)?;
    if app.watcher_running() == Some(true) {
        return Ok("already-running".to_owned());
    }
    let host = Path::new(home)
        .join(car_config::names::APP_DIR)
        .join(car_config::names::APP_BIN)
        .join(HOST);
    if !host.is_file() {
        return Ok("not-started".to_owned());
    }
    let argv = car_platform::startup::host_argv(home);
    // The watcher outlives the window and its progress pipe (review install2 S1).
    let mut process = match app.host().launch_without(
        &argv,
        Path::new(home),
        car_control::lifecycle::DETACHED,
        cli::PROGRESS_LINES,
    ) {
        Ok(process) => process,
        Err(raised) => return Err(CliError(raised.message)),
    };
    let timeout = car_control::lifecycle::start_timeout(Path::new(home), Some(WATCHER_WAIT));
    let done = car_control::lifecycle::await_watcher(
        &app.control,
        Some(&mut *process),
        timeout,
        car_control::lifecycle::WATCHER_START_INTERVAL,
    );
    Ok(match done.get("state") {
        Some(Value::Str(state)) => state.as_str().unwrap_or("unconfirmed").to_owned(),
        _ => "unconfirmed".to_owned(),
    })
}

/// `watcher_seen(home)`.
pub fn watcher_seen(machine: &Machine, home: &str) -> Result<Option<bool>, CliError> {
    Ok(quiet_app(machine, home)?.watcher_running())
}

/// `ended_by_itself(home)`.
fn ended_by_itself(machine: &Machine, home: &str) -> bool {
    let Ok(paths) = machine.paths(Some(home)) else {
        return false;
    };
    let state = paths
        .path(Which::StateDir)
        .join(car_config::names::DATABASE);
    if !state.is_file() {
        return false;
    }
    let host = &machine.host;
    let Ok(store) = car_store::Store::open_with(
        paths.path(Which::StateDir),
        car_store::Options {
            migrate: false,
            check: false,
            clock: Box::new(car_store::session::wall_clock),
            links: host.links(),
        },
    ) else {
        return false;
    };
    let Ok(Some(status)) = store.watcher_status() else {
        return false;
    };
    let mark = match status.get("end_mark") {
        Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
        _ => return false,
    };
    if mark != "running" && mark != "memory_guard" {
        return false;
    }
    let mut status = status.clone();
    status.insert(Str::from("end_mark"), Value::from("running"));
    let boot = host.boot();
    let (ended, _at) = car_control::status::how_it_ended(
        Some(&status),
        Some(false),
        boot.sign_in.as_deref(),
        boot.booted_at,
    );
    ended == Value::from("unexpected")
}

/// `looked_again(home, started)`.
fn looked_again(machine: &Machine, home: &str, started: String) -> String {
    if started == "unconfirmed" && watcher_seen(machine, home).ok().flatten() == Some(true) {
        return "running".to_owned();
    }
    started
}

/// `_cli(home, argv)`: the command line on the runtime home, its prints shown or dropped.
fn run_cli(machine: &Machine, home: &str, argv: &[&str], io: &mut Io, silent: bool) -> i32 {
    let mut words: Vec<String> = vec!["--home".to_owned(), home.to_owned()];
    words.extend(argv.iter().map(|each| (*each).to_owned()));
    let parsed =
        crate::argparse::parse_args(crate::parsers_gen::PARSERS, crate::parsers_gen::CLI, &words);
    let was = io.silent;
    io.silent = silent || was;
    let code = match parsed {
        Ok(args) => cli::run(machine, &args, io),
        Err(exit) => crate::roles::shown(exit, io),
    };
    io.silent = was;
    code
}

fn cmd_setup(machine: &Machine, args: &Namespace, io: &mut Io) -> Result<i32, CliError> {
    let _repair = repair::enter(machine)?;
    let home = runtime_home(machine)?;
    if !installed(&home) {
        say(machine, io, "not_installed");
        io.say("");
        io.say(&format!("  {}", bootstrap_command(machine)));
        io.say("");
        say(machine, io, "not_installed_hint");
        return Ok(EXIT_ERROR);
    }
    if let Some(conflict) = claim::conflicting_autostart(machine, &home)
        && !args.get("replace_existing").on()
        && claim::active_run(&conflict)
    {
        say(machine, io, "conflict");
        io.say(&format!("  {conflict}"));
        io.say("  setup --replace-existing");
        return Ok(EXIT_ERROR);
    }
    if let Some(other) = claim::second(machine, &home) {
        claim::refuse(machine, io, &other);
        return Ok(EXIT_ERROR);
    }
    let mode = if installed_as_plugin(machine) {
        "plugin"
    } else {
        "local"
    };
    install_launcher(machine, &home, mode)?;
    progress(machine, io, "setup", 1, SETUP_STEPS);
    let keep_state = args.get("keep_state").on();
    let first = first::read(&home)?;
    // A reinstall can have kept state even when no program files were left. Check before install creates it.
    let paths = machine.paths(Some(&home)).map_err(CliError)?;
    let state = paths
        .path(Which::StateDir)
        .join(car_config::names::DATABASE);
    let retained = state.try_exists().map_err(|e| CliError(e.to_string()))?;
    let mut prepare = vec!["--quiet", "install"];
    let edition_from = args.get("edition_from").text().map(str::to_owned);
    if let Some(edition) = &edition_from {
        prepare.push("--edition-from");
        prepare.push(edition);
    }
    let mut incomplete = run_cli(machine, &home, &prepare, io, true) != cli::EXIT_OK;
    if incomplete && edition_from.as_deref() == Some(FROM_STANDARD) {
        // Nothing may run settings left armed by the previous edition (REV-INST-3).
        say(machine, io, "setup_incomplete");
        io.say(&format!("state: {home}"));
        return Ok(EXIT_ERROR);
    }
    progress(machine, io, "setup", 2, SETUP_STEPS);
    if !keep_state && first.as_ref().map_or(!retained, |install| install.fresh) {
        incomplete |= run_cli(machine, &home, &["--quiet", "enable"], io, true) != cli::EXIT_OK;
    }
    if incomplete && first.is_some() {
        return Err(CliError(words(machine, "setup_incomplete")));
    }
    progress(machine, io, "setup", 3, SETUP_STEPS);
    let register_startup = !args.get("no_startup").on()
        && (!keep_state
            || repair::startup_enabled(machine, &home)
            || repair::restore_sign_in(&paths)?);
    if register_startup {
        machine
            .host
            .startup_install(&cli::watcher_command(&home))
            .map_err(|raised| CliError(raised.message))?;
    } else if first.is_some() && !keep_state {
        first::clear_startup(machine, &home)?;
    }
    progress(machine, io, "setup", 4, SETUP_STEPS);
    let _ = machine
        .outside
        .install_protocol(&cli::protocol_command(&home));
    progress(machine, io, "setup", 5, SETUP_STEPS);
    let manifest = Path::new(&machine.project_root)
        .join(car_config::names::PLUGIN_DIR)
        .join(car_config::names::PLUGIN_FILE);
    // The registry writer needs text. Replace lone surrogates in the display name (fix4).
    let name = car_platform::addremove::display_name(&manifest).map_err(recursion)?;
    let name = name
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| String::from_utf8_lossy(name.as_bytes()).into_owned());
    let version = machine.host.version();
    let pick_stopped = crate::left::restore_uninstaller(Path::new(&home), &version);
    let edition = machine.host.edition_name();
    machine
        .outside
        .addremove_register(&home, &edition, &version, &name)
        .map_err(|_| CliError(words(machine, "setup_incomplete")))?;
    progress(machine, io, "setup", 6, SETUP_STEPS);
    if keep_state && !incomplete {
        repair::retire_removal(&paths)?;
    }
    let was_stopped = keep_state && args.get("watcher_was_stopped").on();
    let started_again = was_stopped && !pick_stopped && ended_by_itself(machine, &home);
    let left_stopped =
        was_stopped && !started_again && (pick_stopped || !repair::startup_enabled(machine, &home));
    // Only the archive can settle a reinstall with retained choices. Repair leaves the first record intact.
    if first.is_some() && (!keep_state || machine.env(ENV_WILL_LOOK_AGAIN).as_deref() == Some("1"))
    {
        first::commit(&home, &edition, &version, register_startup, !left_stopped)?;
    }
    let started = if left_stopped {
        "left-stopped".to_owned()
    } else {
        start_watcher(machine, &home)?
    };
    progress(machine, io, "setup", 7, SETUP_STEPS);
    say(machine, io, "ready_title");
    io.say("");
    say(machine, io, "ready_defaults");
    for key in ["ready_b1", "ready_b2", "ready_b3", "ready_b4"] {
        let text = words(machine, key);
        io.say(&format!("  {CHECK} {text}"));
    }
    io.say("");
    let started = looked_again(machine, &home, started);
    let confirmed = started == "running" || started == "already-running";
    let unconfirmed_word = if machine.env(ENV_WILL_LOOK_AGAIN).as_deref() == Some("1") {
        "setup_unconfirmed_yet"
    } else {
        "setup_unconfirmed"
    };
    if incomplete {
        say(machine, io, "setup_incomplete");
    } else {
        say(
            machine,
            io,
            if confirmed && started_again {
                "setup_started_again"
            } else if confirmed {
                "setup_done"
            } else if left_stopped {
                "setup_left_stopped"
            } else {
                unconfirmed_word
            },
        );
    }
    if register_startup {
        say(machine, io, "setup_autostart");
    }
    io.say("");
    io.say(&format!("state: {home}"));
    if incomplete {
        return Ok(EXIT_ERROR);
    }
    if confirmed {
        return Ok(
            if started_again && machine.env(ENV_SAYS_STARTED_AGAIN).as_deref() == Some("1") {
                EXIT_STARTED_AGAIN
            } else {
                EXIT_OK
            },
        );
    }
    if left_stopped {
        return Ok(
            if machine.env(ENV_SAYS_LEFT_STOPPED).as_deref() == Some("1") {
                EXIT_LEFT_STOPPED
            } else {
                EXIT_OK
            },
        );
    }
    Ok(EXIT_UNCONFIRMED)
}

fn running_word(running: Option<bool>) -> &'static str {
    match running {
        Some(true) => "watcher_running",
        Some(false) => "watcher_stopped",
        None => "watcher_unknown",
    }
}

fn cmd_enable(machine: &Machine, io: &mut Io) -> Result<i32, CliError> {
    let home = runtime_home(machine)?;
    let code = run_cli(machine, &home, &["--quiet", "enable"], io, true);
    if code != EXIT_OK {
        // Refused (the state is busy, an administrator paused recovery): the command has said why, and nothing is on.
        return Ok(code);
    }
    let started = start_watcher(machine, &home)?;
    let started = looked_again(machine, &home, started);
    say(machine, io, "enabled");
    if started != "running" && started != "already-running" {
        say(machine, io, "setup_unconfirmed");
        return Ok(EXIT_UNCONFIRMED);
    }
    Ok(EXIT_OK)
}

fn cmd_status(machine: &Machine, io: &mut Io) -> Result<i32, CliError> {
    let home = runtime_home(machine)?;
    let running = watcher_seen(machine, &home)?;
    say(machine, io, running_word(running));
    if let Some(conflict) = claim::conflicting_autostart(machine, &home) {
        say(machine, io, "conflict_other");
        io.say(&format!("  {conflict}"));
    }
    io.say("");
    Ok(run_cli(machine, &home, &["--quiet", "status"], io, false))
}

fn cmd_watcher_running(machine: &Machine, io: &mut Io) -> Result<i32, CliError> {
    let home = runtime_home(machine)?;
    let running = watcher_seen(machine, &home)?;
    if machine.env(ENV_ENGLISH).as_deref() == Some("1") {
        let host = &machine.host;
        let environ = |name: &str| host.environ(name);
        let windows = || host.windows_languages();
        car_words::l10n::set_preference(Some("en"), &environ, &windows);
    }
    say(machine, io, running_word(running));
    Ok(watcher_running_code(running))
}

/// 0 means running, 1 means definitely stopped, and 2 means unknown.
pub fn watcher_running_code(running: Option<bool>) -> i32 {
    match running {
        Some(true) => EXIT_OK,
        Some(false) => EXIT_ERROR,
        None => EXIT_UNCONFIRMED,
    }
}

fn cmd_pending(machine: &Machine, io: &mut Io) -> Result<i32, CliError> {
    let home = runtime_home(machine)?;
    let app = quiet_app(machine, &home)?;
    let store = app.open_store()?;
    let rows = store.pending().map_err(cli::store_error)?;
    drop(store);
    if rows.is_empty() {
        say(machine, io, "no_pending");
        return Ok(EXIT_OK);
    }
    Ok(run_cli(machine, &home, &["--quiet", "pending"], io, false))
}

fn cmd_verify_home(machine: &Machine, io: &mut Io) -> Result<i32, CliError> {
    let home = runtime_home(machine)?;
    let paths = machine.paths(Some(&home)).map_err(CliError)?;
    if let Some(token) = machine.env(car_config::names::ENV_REMOVE_CONFIRM)
        && !token.is_empty()
        && !token.split_once('|').is_some_and(|(id, _)| {
            car_platform::addremove::installation_id(Path::new(&home)).as_deref() == Some(id)
        })
    {
        io.say("changed");
        io.say(&home);
        return Ok(EXIT_ERROR);
    }
    if !paths.owns_home().map_err(recursion)? {
        io.say("not-owned");
        io.say(&home);
        return Ok(EXIT_ERROR);
    }
    io.say("owned");
    io.say(&paths.home);
    Ok(EXIT_OK)
}

fn cmd_uninstall(machine: &Machine, args: &Namespace, io: &mut Io) -> Result<i32, CliError> {
    let home = runtime_home(machine)?;
    let purge = args.get("purge").on();
    let code = cli::uninstall(machine, Some(&home), purge, !purge, io);
    if code != EXIT_OK {
        return Ok(code);
    }
    let paths = machine.paths(Some(&home)).map_err(CliError)?;
    for name in [LAUNCHER_NAME, RUNTIME_CONFIG] {
        let path = Path::new(&home).join(name);
        let text = path.to_string_lossy().into_owned();
        if paths.plain(&text) {
            let _ = std::fs::remove_file(&path);
        }
    }
    let empty = std::fs::read_dir(&home).is_ok_and(|mut entries| entries.next().is_none());
    if Path::new(&home).is_dir() && empty {
        let _ = std::fs::remove_dir(&home);
    }
    say(machine, io, "uninstalled");
    Ok(EXIT_OK)
}

fn cmd_remove_entry(machine: &Machine, io: &mut Io) -> Result<i32, CliError> {
    let home = runtime_home(machine)?;
    let removed = match machine.outside.addremove_unregister(&home) {
        Ok(removed) => removed,
        Err(raised) => {
            io.say(&format!("entry: failed {}", raised.message));
            return Ok(EXIT_ERROR);
        }
    };
    let kept = machine.outside.addremove_remove_kept(&home);
    if !kept && car_platform::addremove::kept_uninstaller_present(Path::new(&home)) {
        io.say("entry: failed");
        return Ok(EXIT_ERROR);
    }
    io.say(if removed || kept {
        "entry: removed"
    } else {
        "entry: none"
    });
    Ok(EXIT_OK)
}

fn cmd_desktop_shortcut(machine: &Machine, args: &Namespace, io: &mut Io) -> Result<i32, CliError> {
    let paths = machine
        .paths(Some(&runtime_home(machine)?))
        .map_err(CliError)?;
    let done = if args.get("action").text() == Some("make") {
        machine
            .outside
            .desktop_install(&paths.home, &cli::what_the_entry_opens(&paths))
            .map(|_| ())
    } else {
        machine.outside.desktop_uninstall(&paths.home).map(|_| ())
    };
    match done {
        Ok(()) => Ok(EXIT_OK),
        Err(crate::seam::ShortcutFailure::Taken(text)) => {
            io.say(&text);
            Ok(EXIT_DESKTOP_TAKEN)
        }
        Err(crate::seam::ShortcutFailure::Failed(text)) => {
            io.say(&text);
            Ok(EXIT_ERROR)
        }
    }
}

/// `plugin_setup.main(argv)` over parsed arguments.
pub fn run(machine: &Machine, args: &Namespace, io: &mut Io) -> i32 {
    let command = args.get("command").text().unwrap_or_default().to_owned();
    let home = || runtime_home(machine);
    let done = match command.as_str() {
        "setup" => cmd_setup(machine, args, io),
        "status" => cmd_status(machine, io),
        "pending" => cmd_pending(machine, io),
        "enable" => cmd_enable(machine, io),
        "disable" => home().map(|home| {
            let code = run_cli(machine, &home, &["--quiet", "disable"], io, true);
            if code == EXIT_OK {
                say(machine, io, "disabled");
            }
            code
        }),
        "cancel" => home().map(|home| {
            let thread = args.get("thread_id").text().unwrap_or_default().to_owned();
            let code = run_cli(machine, &home, &["--quiet", "cancel", &thread], io, false);
            if code == EXIT_OK {
                say(machine, io, "cancelled");
            }
            code
        }),
        "uninstall" => cmd_uninstall(machine, args, io),
        "verify-home" => cmd_verify_home(machine, io),
        "watcher-running" => cmd_watcher_running(machine, io),
        "claim-home" => claim::cmd_claim_home(machine, io),
        "downgrade-state" => home().map(|home| {
            let to = args.get("to").int().unwrap_or(0).to_string();
            let mut argv = vec!["--quiet", "downgrade-state", "--to", to.as_str()];
            if args.get("stop_watcher").on() {
                argv.push("--stop-watcher");
            }
            run_cli(machine, &home, &argv, io, false)
        }),
        "remove-entry" => cmd_remove_entry(machine, io),
        "desktop-shortcut" => cmd_desktop_shortcut(machine, args, io),
        "stop" | "doctor" => {
            home().map(|home| run_cli(machine, &home, &["--quiet", &command], io, false))
        }
        "logs" => home().map(|home| {
            let lines = args.get("lines").int().unwrap_or(0).to_string();
            run_cli(
                machine,
                &home,
                &["--quiet", "logs", "-n", &lines],
                io,
                false,
            )
        }),
        _ => Err(CliError(format!("unknown command {command}"))),
    };
    match done {
        Ok(code) => code,
        Err(CliError(message)) => {
            // An exception the reference does not catch here ends the process with its traceback and code 1.
            io.warn(&format!("Traceback (most recent call last):\n{message}"));
            EXIT_ERROR
        }
    }
}

/// Where this program's own installation is: `<home>\app\bin\<exe>` gives `<home>\app`, spelled as [`resolved_root`]
/// spells it. v0.6.26's `config.PROJECT_ROOT` is found from `Path(__file__).resolve()`, and `GetModuleFileNameW` (std's
/// `current_exe`) gives the program's path as it was started - an 8.3 spelling where it was started through one.
pub fn project_root_of(exe: &Path) -> PathBuf {
    let exe = PathBuf::from(resolved_root(&exe.to_string_lossy()));
    exe.parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// Resolve short names and links as Python does, leaving an absent root empty.
pub fn resolved_root(root: &str) -> String {
    if root.is_empty() {
        return String::new();
    }
    car_platform::paths::realpath(root)
}

/// What the store's settings say of one switch, for tests.
pub fn truthy(value: &Value) -> bool {
    pyval::truthy(value)
}
