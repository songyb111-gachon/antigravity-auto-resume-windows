//! What the command line asks of the engine (seat coreport): `App.backend()` of the App a command builds
//! (`commands/base._app`), `compatio.engine_word(app.paths, version)` and the doctor's
//! `compatio.live_view(app.paths, app.codex_home, backend=backend, discovery={}, source=app.source())`, for car-bin's
//! `SystemOutside` (`status`, `doctor`).
//!
//! A command's App is fresh: it has seen no app serving from elsewhere. Since decision 16 (the maintainer, 2026-12-10)
//! discovery asks the app which engine it runs whenever the app runs, and otherwise only where none passes
//! (`ask_app_if_none=True`), as [`crate::join::maker`]'s `discover` asks it for a watcher that has seen nothing yet
//! (`car_codex::compat::probes::discover_asking_app`). The backend found is kept for the rest of the process (`self._backend`),
//! and the doctor's live check reads its checks from that very backend, as the reference hands it on. The real-engine
//! guard is car-config's discovery's and car-codex's own (`CAR_NO_REAL_ENGINE`): this module adds no way around it.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use car_codex::system::System;
use car_codex::transport::Backend as Codex;
use car_machine::json::Value;

use crate::enginemoved::{Stamp, file_stamp};

pub mod installer;
mod pairing;
pub use pairing::*;

/// NU11 (NU11-13-DESIGN 1.8): what the log says of an engine accepted on the second route, `codex queue` no longer
/// offering `--thread`/`--message` and Codex's app server offering `thread/queue/add`: the compatible word's sentence...
pub const ENGINE_LOG_ROUTE_COMPATIBLE: &str = "is compatible: its local checks pass (`codex queue` no longer offers --thread/--message; Codex's app server offers thread/queue/add, so continuations go through it), and the registry data in force does not verify this build";
/// ...and the checks-only form. car-control's own report places records under both (`ownreport::evidence`).
pub const ENGINE_LOG_ROUTE_CHECKS_ONLY: &str = "passes its local checks (Codex's app server offers thread/queue/add; `codex queue` no longer offers --thread/--message)";

/// `ENGINE_LOG_WORDS.get(word, ENGINE_LOG_CHECKS_ONLY)` (runtime/loop.py), the words App.backend() logs. `app_server`:
/// the engine was accepted on the second route (`Backend::last_route()`, NU11); the route is capped at COMPATIBLE, so
/// only the compatible word and the checks-only form say it, and every other word is as it was.
pub fn engine_log_words(word: Option<&str>, app_server: bool) -> &'static str {
    match word {
        Some("verified") => {
            "is verified: its local checks pass, and the registry data in force verifies this build"
        }
        Some("structurally_compatible") if app_server => ENGINE_LOG_ROUTE_COMPATIBLE,
        Some("structurally_compatible") => {
            "is compatible: its local checks pass (`codex queue` still offers --thread/--message), and the registry data in force does not verify this build"
        }
        Some("incompatible") => {
            "passes its local checks, but the registry data in force marks it incompatible; nothing is sent while that data is in force"
        }
        Some("checked") => {
            "is checked: its local checks pass, and the registry data in force records the maintainer's checks passing on this build; no real recovery has verified it yet"
        }
        _ if app_server => ENGINE_LOG_ROUTE_CHECKS_ONLY,
        _ => "passes its local checks (`codex queue` still offers --thread/--message)",
    }
}

/// The line App.backend() logs once discovery asked the app which server it runs.
pub const ASKED_THE_APP: &str = "the ChatGPT app was asked which Codex server it runs; where more than one official Codex engine passes the engine checks, the one it runs is the one driven";

/// The engine a command found: `backend.codex_exe` and `backend.engine_version` as `"%s"` writes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub codex_exe: String,
    pub engine_version: String,
}

/// What `app.backend()` raised: the class and `str(exc)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub class: String,
    pub message: String,
}

/// The backend this process found (`self._backend` of its one App), for the doctor's live check and the app's
/// pairing, with its file's stamp (`self._backend_stamp`).
static KEPT: Mutex<Option<(Codex, Stamp)>> = Mutex::new(None);

fn kept() -> std::sync::MutexGuard<'static, Option<(Codex, Stamp)>> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `data/<file>` beside the package of the copy at `project_root` (`compat/files.BUNDLED`, `compat/reported.BUNDLED`).
fn data_file(project_root: &str, file: &str) -> String {
    Path::new(project_root)
        .join("src")
        .join(car_config::names::PACKAGE)
        .join("data")
        .join(file)
        .to_string_lossy()
        .into_owned()
}

fn product_version(project_root: &str) -> String {
    car_config::codex::version(project_root, &mut |_| {})
}

/// `compatio.engine_word(paths, version)`: None where it raised (`_engine_words`' `except Exception`).
pub fn engine_word(project_root: &str, state_dir: &Path, version: &str) -> Option<String> {
    engine_word_on(project_root, state_dir, version, false)
}

/// [`engine_word`] for an engine accepted on the route `app_server` says (NU11): on the second route the word is the
/// gate's for an engine whose `codex queue` flags are gone and whose app server offers the add - at most COMPATIBLE.
pub fn engine_word_on(
    project_root: &str,
    state_dir: &Path,
    version: &str,
    app_server: bool,
) -> Option<String> {
    let cache = state_dir.join(car_config::names::CACHE);
    let word = word_on(
        &data_file(project_root, car_config::names::COMPAT_DATA),
        &cache.to_string_lossy(),
        &Value::from(version),
        &product_version(project_root),
        crate::clock::wall(),
        app_server,
    );
    Some(word.to_owned())
}

/// `compatio.engine_word` for the registry files given, on the route `app_server` says: `cache::engine_word`'s read of
/// the data in force, weighed with the route's own checks (`standing::accepted_word_on`, as the evaluator's `acting_for`
/// does for the same backend), so the log, the status and the report never disagree about what the data can lift.
pub fn word_on(
    bundled: &str,
    cache_file: &str,
    version: &Value,
    product: &str,
    now: f64,
    app_server: bool,
) -> &'static str {
    if !app_server {
        return car_codex::compat::cache::engine_word(bundled, cache_file, version, product, now);
    }
    let (document, cache) =
        car_codex::compat::cache::data_in_force(bundled, cache_file, product, now);
    if cache.unreadable {
        return "unknown";
    }
    car_codex::compat::standing::accepted_word_on(
        version,
        &car_codex::compat::cache::sources_of(document.as_ref(), &cache),
        true,
    )
}

/// Whether the engine this process kept (`backend()`'s) was accepted on the second route, for the status and the
/// doctor's words; false where none is kept.
pub fn kept_on_app_server() -> bool {
    kept().as_ref().is_some_and(|(backend, _)| {
        backend.last_route() == Some(car_codex::transport::Route::AppServer)
    })
}

/// `app.backend()` of a fresh App: the engine, with the lines it logged (in order) - or what it raised. `codex_exe` is
/// the App's override (the argument, else the `codex_exe` setting); a named engine is never second-guessed.
pub fn backend(
    project_root: &str,
    state_dir: &Path,
    codex_exe: Option<&str>,
    codex_home: &str,
    plug: &car_policy::plug::Guarded,
) -> (Result<Found, Refusal>, Vec<String>) {
    let mut logged = Vec::new();
    let found = discover(
        project_root,
        state_dir,
        codex_exe,
        codex_home,
        plug,
        false,
        &mut logged,
    );
    (found, logged)
}

/// `App.backend()` with `ask_app=bool(self._elsewhere_seen)` (and, decision 16, whenever the app runs): the lines it
/// logs pushed onto `logged`.
fn discover(
    project_root: &str,
    state_dir: &Path,
    codex_exe: Option<&str>,
    codex_home: &str,
    plug: &car_policy::plug::Guarded,
    ask_app: bool,
    logged: &mut Vec<String>,
) -> Result<Found, Refusal> {
    let system: Arc<dyn System> = Arc::new(car_codex::system::Platform::new());
    let version = product_version(project_root);
    let compatible = |path: &str| -> Result<(), String> {
        let mut probe = Codex::new(Arc::clone(&system), codex_home, path, false, &version);
        probe.compatible().map_err(|error| error.message())
    };
    let env = |name: &str| std::env::var(name).ok();
    let config = car_config::Os::here(false, Arc::new(crate::app::Probe));
    let (chosen, asked) = car_codex::compat::probes::discover_asking_app(
        (system.as_ref(), codex_home),
        codex_exe,
        &compatible,
        ask_app,
        true,
        &env,
        &config,
    );
    let exe = match chosen {
        Ok(exe) => exe,
        Err(car_config::codex::DiscoverError::Config(error)) => {
            return Err(refusal("ConfigError", error.0));
        }
        Err(car_config::codex::DiscoverError::Check(message)) => {
            return Err(refusal("AdapterError", message));
        }
    };
    if asked {
        logged.push(ASKED_THE_APP.to_owned());
    }
    let mut found = Codex::new(Arc::clone(&system), codex_home, &exe, false, &version);
    found.named_engine = codex_exe.is_some_and(|named| !named.is_empty())
        || env(car_config::paths::ENV_CODEX_EXE).is_some_and(|named| !named.is_empty());
    if let Err(error) = found.compatible() {
        return Err(refusal(error.class(), error.message()));
    }
    let engine_version = found
        .engine_version
        .clone()
        .unwrap_or_else(|| "None".to_owned());
    let app_server = found.last_route() == Some(car_codex::transport::Route::AppServer);
    let word = engine_word_on(project_root, state_dir, &engine_version, app_server);
    logged.push(format!(
        "engine {engine_version} {}. Delivery is still proven per interruption before anything is marked resumed.",
        engine_log_words(word.as_deref(), app_server)
    ));
    let answer = Found {
        codex_exe: found.codex_exe.clone(),
        engine_version,
    };
    // v0.6.11: the edition's plug is told the Codex found here; NULL is told nothing.
    plug.codex(&found.codex_exe, &found.codex_home);
    let stamp = file_stamp(&found.codex_exe);
    *kept() = Some((found, stamp));
    Ok(answer)
}

/// The doctor's `app.source().latest_failures(now - 60)`: Ok where the history was read, else the class of what it
/// raised (`HistoryNotYet` where Codex has made no history yet).
pub fn history(split_chains_file: &str, codex_home: &str, since: f64) -> Result<(), String> {
    let chains = car_codex::chains::memory(Some(Path::new(split_chains_file)), true);
    let source = car_codex::source::LocalSource::new(
        Arc::new(car_control::host::PlatformOs),
        codex_home,
        Some(chains),
    )
    .map_err(|error| error.class().to_owned())?;
    source
        .latest_failures(
            &Value::Float(since),
            &std::collections::BTreeSet::new(),
            false,
            false,
        )
        .map(|_| ())
        .map_err(|error| error.class().to_owned())
}

/// `codex.pairing.official_engine(path)`: (official, why). The file's signature is read; nothing is started.
pub fn official_engine(path: &str) -> (bool, String) {
    car_codex::pairing::official_engine(&car_codex::system::Platform::new(), path)
}

fn refusal(class: &str, message: impl Into<String>) -> Refusal {
    Refusal {
        class: class.to_owned(),
        message: message.into(),
    }
}

/// The doctor's `compatio.live_view(app.paths, app.codex_home, backend=backend, discovery={}, source=app.source())`
/// over the backend [`backend`] kept: the view, or the class of what it raised.
pub fn doctor_live_view(
    project_root: &str,
    state_dir: &Path,
    codex_home: &str,
    codex_exe: &str,
) -> Result<Value, String> {
    let mut held = kept();
    let backend = held
        .as_mut()
        .map(|(found, _)| found)
        .filter(|found| found.codex_exe == codex_exe)
        .ok_or_else(|| "AttributeError".to_owned())?;
    let system = Arc::clone(&backend.system);
    car_codex::compat::views::live_view(
        &registry(project_root, state_dir, system),
        codex_home,
        Some(backend),
        Some(Vec::new()),
        None,
        crate::clock::wall(),
    )
    .map_err(|error| error.class().to_owned())
}

fn registry(
    project_root: &str,
    state_dir: &Path,
    system: Arc<dyn System>,
) -> car_codex::compat::views::Registry {
    car_codex::compat::views::Registry {
        system,
        config: car_config::Os::here(false, Arc::new(crate::app::Probe)),
        bundled: data_file(project_root, car_config::names::COMPAT_DATA),
        reported: data_file(project_root, car_config::names::REPORTED),
        cache_file: state_dir
            .join(car_config::names::CACHE)
            .to_string_lossy()
            .into_owned(),
        report_file: state_dir
            .join(car_config::names::COMPATIBILITY)
            .to_string_lossy()
            .into_owned(),
        version: product_version(project_root),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn joined_app(
    paths: car_config::Paths,
    project_root: &str,
    codex_home: &str,
    codex_exe: Option<&str>,
    plug: Arc<car_policy::plug::Guarded>,
    host: Arc<dyn car_control::host::Host>,
    maker: Box<dyn crate::app::EngineMaker>,
    console: bool,
) -> crate::app::App {
    crate::app::App::for_command_line(
        crate::app::Start {
            paths,
            project_root: project_root.to_owned(),
            codex_home: codex_home.to_owned(),
            plug,
            host,
            events: Arc::new(crate::events::Events::new()),
            maker,
            popup: crate::surface::new_popup(),
        },
        codex_exe.map(str::to_owned),
        console,
    )
}

/// `app.run(once=..., poll=...)` of the App `run` builds (`commands/watcher.cmd_run`): the watch loop in this process,
/// in the foreground, over the engine `maker` joins (the host's own: `AppParts::maker`), with the edition's plug
/// of the home and the command line's `--codex-exe` and `--codex-home`. No icon: nothing draws one here. `console`
/// (not `--quiet`): the watcher's log mirrored on stderr.
#[allow(clippy::too_many_arguments)]
pub fn run(
    paths: car_config::Paths,
    project_root: &str,
    codex_home: &str,
    codex_exe: Option<&str>,
    plug: Arc<car_policy::plug::Guarded>,
    host: Arc<dyn car_control::host::Host>,
    maker: Box<dyn crate::app::EngineMaker>,
    once: bool,
    poll: Option<i64>,
    console: bool,
) -> i32 {
    let mut app = joined_app(
        paths,
        project_root,
        codex_home,
        codex_exe,
        plug,
        host,
        maker,
        console,
    );
    let mut state = crate::watchloop::Loop::new();
    crate::watchloop::run(&mut app, &mut state, once, poll)
}

/// Whether the command line's `run` is handed to the installation's host (seat guardfix, REVIEW-gate2 NOTE 1): v0.6.26's
/// `run` without `--once` drew the watcher's icon in its own process (`_start_tray`, where `show_tray` is on), which in
/// the Rust product only the host draws. So a `run` that would draw it - not `--once`, `show_tray` on, no `--poll` and no
/// `--codex-exe` of its own (which the host's start cannot carry), the home's host there - runs the watcher in the host;
/// any other runs here, as before.
pub fn hands_to_host(
    once: bool,
    poll: Option<i64>,
    codex_exe_argument: bool,
    show_tray: bool,
    host_there: bool,
) -> bool {
    !once && poll.is_none() && !codex_exe_argument && show_tray && host_there
}

/// `run` handed to the host ([`hands_to_host`]): the home's host started as setup starts it (`--home <home> run`, Codex's
/// home in `CODEX_HOME`), detached - so car-platform's launch guard keeps it from a test - and waited for: its icon and
/// its watcher are the run's, each line it logs mirrored on stderr unless `console` is off (as this process's own log
/// would be), Ctrl+C or the console closing signals its stop event (v0.6.26's KeyboardInterrupt), and its exit code is
/// the run's. None where it could not be started: the run then goes on here, without the icon, as v0.6.26's did where
/// its tray could not start.
pub fn run_through_host(
    home: &str,
    state_dir: &str,
    log_file: &str,
    codex_home: &str,
    console: bool,
) -> Option<i32> {
    use car_platform::spawn::{Spawn, Stream, SystemStarter};
    let argv = car_platform::startup::host_argv(home);
    let mut env: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os()
        .filter(|(name, _)| {
            !name
                .to_string_lossy()
                .eq_ignore_ascii_case(car_config::names::ENV_CODEX_HOME)
        })
        .collect();
    env.push((car_config::names::ENV_CODEX_HOME.into(), codex_home.into()));
    let mut seen = std::fs::metadata(log_file).map_or(0, |found| found.len());
    let spawn = Spawn::new(argv)
        .with_env(env)
        .with_streams(Stream::Null, Stream::Null, Stream::Null)
        .with_cwd(home);
    let mut host = SystemStarter.start_detached(&spawn, cfg!(test)).ok()?;
    car_platform::console::interrupts_stop(state_dir);
    loop {
        let ended = host.try_wait().ok().flatten();
        let mut stderr = std::io::stderr();
        seen = mirror(
            log_file,
            seen,
            console.then_some(&mut stderr as &mut dyn std::io::Write),
        );
        if let Some(code) = ended {
            return Some(code);
        }
        car_platform::console::interrupt_again();
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// The lines `log_file` gained past `seen` bytes, each as the console mirror writes it (CR LF), where
/// `console` hands a sink (stderr); where the file is shorter (rolled over), from its start. The bytes read up to the
/// last whole line.
fn mirror(log_file: &str, seen: u64, console: Option<&mut dyn std::io::Write>) -> u64 {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(log_file) else {
        return seen;
    };
    let length = file.metadata().map_or(0, |found| found.len());
    let from = if length < seen { 0 } else { seen };
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(from)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return seen;
    }
    let Some(last) = bytes.iter().rposition(|byte| *byte == b'\n') else {
        return from;
    };
    if let Some(sink) = console {
        let text = String::from_utf8_lossy(&bytes[..=last]);
        for line in text.lines() {
            let _ = sink.write_all(format!("{line}\r\n").as_bytes());
        }
        let _ = sink.flush();
    }
    from + last as u64 + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(exe: &str) -> Found {
        Found {
            codex_exe: exe.to_owned(),
            engine_version: "0.155.0".to_owned(),
        }
    }

    fn identity() -> Value {
        let mut server = car_machine::json::Map::new();
        server.insert("pid".into(), Value::from(20));
        let mut found = car_machine::json::Map::new();
        found.insert("pid".into(), Value::from(10));
        found.insert("server".into(), Value::Object(server));
        Value::Object(found)
    }

    /// `_app_paired`'s three questions, answered from a script; what was asked, in order.
    struct Script {
        looks: Vec<(Option<Value>, Found, Option<&'static str>)>,
        moved: bool,
        again: Result<(), Refusal>,
        asked: Vec<&'static str>,
    }

    impl PairingSteps for Script {
        fn identity(&mut self) -> (Option<Value>, Found, Option<&'static str>) {
            self.asked.push("identity");
            self.looks.remove(0)
        }
        fn moved(&mut self) -> bool {
            self.asked.push("moved");
            self.moved
        }
        fn again(&mut self) -> Result<(), Refusal> {
            self.asked.push("again");
            self.again.clone()
        }
    }

    fn script(looks: Vec<(Option<Value>, Found, Option<&'static str>)>, moved: bool) -> Script {
        Script {
            looks,
            moved,
            again: Ok(()),
            asked: Vec::new(),
        }
    }

    #[test]
    fn a_paired_app_is_answered_at_once_and_the_engine_never_asked_again() {
        let mut steps = script(vec![(Some(identity()), found("A"), Some("matched"))], true);
        let paired = pairing_of(&mut steps);
        assert_eq!(paired.identity, Some(identity()));
        assert_eq!(paired.looked, found("A"));
        assert_eq!(steps.asked, ["identity"]);
    }

    #[test]
    fn an_unmatched_app_with_the_engine_where_it_was_is_the_first_look() {
        for look in [Some("unmatched"), Some("closed"), None] {
            let mut steps = script(vec![(None, found("A"), look)], false);
            let paired = pairing_of(&mut steps);
            assert_eq!((paired.identity, paired.app_look), (None, look));
            assert_eq!(steps.asked, ["identity", "moved"]);
        }
        // An empty identity is no identity (`if identity`).
        let empty = Value::Object(car_machine::json::Map::new());
        let mut steps = script(vec![(Some(empty), found("A"), Some("matched"))], false);
        assert_eq!(pairing_of(&mut steps).identity, None);
        assert_eq!(steps.asked, ["identity", "moved"]);
    }

    #[test]
    fn a_moved_engine_is_looked_for_again_and_paired_with_the_one_found_now() {
        let mut steps = script(
            vec![
                (None, found("A"), Some("unmatched")),
                (Some(identity()), found("B"), Some("matched")),
            ],
            true,
        );
        let paired = pairing_of(&mut steps);
        assert_eq!(paired.identity, Some(identity()));
        assert_eq!(paired.looked, found("B"));
        assert_eq!(paired.app_look, Some("matched"));
        assert_eq!(steps.asked, ["identity", "moved", "again", "identity"]);
        // The second look's own answer, whatever it is.
        let mut steps = script(
            vec![
                (None, found("A"), Some("unmatched")),
                (None, found("B"), Some("closed")),
            ],
            true,
        );
        let paired = pairing_of(&mut steps);
        assert_eq!(
            (paired.looked, paired.app_look),
            (found("B"), Some("closed"))
        );
    }

    #[test]
    fn discovery_failing_again_answers_the_first_backend_unpaired() {
        let mut steps = script(vec![(None, found("A"), Some("unmatched"))], true);
        steps.again = Err(refusal("AdapterError", "codex_binary_unavailable"));
        let paired = pairing_of(&mut steps);
        assert_eq!(paired.identity, None);
        assert_eq!(paired.looked, found("A"));
        assert_eq!(paired.app_look, Some("unmatched"));
        assert_eq!(steps.asked, ["identity", "moved", "again"]);
    }

    /// Seat guardfix (REVIEW-gate2 NOTE 1): which `run` goes to the host - the one that would draw the icon.
    #[test]
    fn only_a_run_that_draws_the_icon_goes_to_the_host() {
        assert!(hands_to_host(false, None, false, true, true));
        assert!(
            !hands_to_host(true, None, false, true, true),
            "--once draws none"
        );
        assert!(
            !hands_to_host(false, Some(30), false, true, true),
            "--poll is this process's"
        );
        assert!(
            !hands_to_host(false, None, true, true, true),
            "--codex-exe is this process's"
        );
        assert!(
            !hands_to_host(false, None, false, false, true),
            "show_tray off draws none"
        );
        assert!(
            !hands_to_host(false, None, false, true, false),
            "no host here"
        );
    }

    /// The host's lines mirrored as this process's own console mirror writes them: whole lines only, once each, from
    /// the start again after a rollover, nothing where the console is off.
    #[test]
    fn the_hosts_log_is_mirrored_line_by_line() {
        let folder =
            std::env::temp_dir().join(format!("car-guardfix-mirror-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let log = folder.join("watcher.log");
        let log = log.to_string_lossy().into_owned();
        std::fs::write(&log, "old line\n").unwrap();
        let start = std::fs::metadata(&log).unwrap().len();
        std::fs::write(&log, "old line\nwatcher started (pid 7)\nhalf").unwrap();
        let mut said: Vec<u8> = Vec::new();
        let seen = mirror(&log, start, Some(&mut said));
        assert_eq!(said, b"watcher started (pid 7)\r\n");
        assert_eq!(seen, start + "watcher started (pid 7)\n".len() as u64);
        std::fs::write(&log, "old line\nwatcher started (pid 7)\nhalf done\n").unwrap();
        said.clear();
        let seen = mirror(&log, seen, Some(&mut said));
        assert_eq!(said, b"half done\r\n");
        std::fs::write(&log, "rolled\n").unwrap();
        said.clear();
        assert_eq!(mirror(&log, seen, Some(&mut said)), 7);
        assert_eq!(said, b"rolled\r\n");
        std::fs::write(&log, "rolled\nquiet\n").unwrap();
        assert_eq!(mirror(&log, 7, None), 13);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
