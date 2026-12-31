//! The `Watcher` API car-host's exports drive (S6.2b; P6-DESIGN 1.2, 1.5): start, stop, next_event, act,
//! bridge. Nothing here is an export: car-host's `abi.rs` holds the six and their wire (the contracts), and maps each
//! of these calls onto them.
//!
//! * `start(request, factory)`: `{"argv": [...], "home": ..., "image": ...}`. The launcher's logic
//!   (`launcher::guarded`) runs on a thread of its own, every panic caught (D15); its watcher is the watch loop over
//!   [`App`](crate::app::App), in this process; `ended {exit_code}` is queued last, always.
//! * `stop()`: the in-process stop - `StopEvent(state_dir).signal()`, what the icon's Stop item does.
//! * `next_event(timeout)`: the next of the event table's events (`events::Events`).
//! * `act(action)`: the closed action table with actors (`toast`, `tray`).
//! * `bridge(line)`: one `bridge serve` request answered in process by car-control, the same bytes.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;

use crate::app::{App, EngineMaker, NotJoined, Start};
use crate::events::Events;
use crate::launcher::{Child, LauncherWorld};
use crate::parts::AppParts;

mod act;
pub use act::Act;
mod system;
use system::*;

/// How an edition's plug is made for a home: `edition.load(paths)` (the standard edition's: [`null`]). The home is
/// handed in because the reference makes a plug per home (`edition.plug(paths)`, `plug.create(paths)`).
pub type Factory = fn(&car_config::Paths) -> Guarded;

/// The standard edition's factory: NULL whatever the home.
pub fn null(_paths: &car_config::Paths) -> Guarded {
    Guarded::null()
}

/// A program's path as v0.6.26 spells the module's path it finds `config.PROJECT_ROOT` from (`Path(__file__).resolve()`,
/// `os.path.realpath` non-strict: long names for 8.3 ones, links followed, the real letter case), for car-host's project
/// root: the host's image is its path as it was started, which can be an 8.3 one or another letter case. An empty text
/// is left as it is.
pub fn resolved(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    car_platform::paths::realpath(path)
}

/// The process's logbook as an edition's code writes to it (`logging.getLogger(LOGGER_NAME).info`): the watcher's log
/// once its App made it; nothing in a process with no watcher (CLI, bridge, MCP server), as the reference's has no handler.
pub type LogLine = Arc<dyn Fn(&str) + Send + Sync>;

fn log_cell() -> &'static Mutex<Option<LogLine>> {
    static SINK: Mutex<Option<LogLine>> = Mutex::new(None);
    &SINK
}

/// The watcher's App hands its log here as it is made; the App Server reader's lines go there too (v0.6.26's do).
pub fn set_log(sink: LogLine) {
    crate::parts::codex::set_log(Arc::clone(&sink));
    *log_cell().lock().unwrap_or_else(PoisonError::into_inner) = Some(sink);
}

/// One INFO line in the process's logbook, or nothing where the process has none.
pub fn log(line: &str) {
    let sink = log_cell()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if let Some(sink) = sink {
        sink(line);
    }
}

/// `edition.plug(paths)`: this process's plug, made the first time a part of the watcher asks for it and the same
/// object every time after - the launcher's P13 questions, App (the engine's, the icon's and the cards' control
/// layer), the icon's actions and the bridge all hold this one, so what a plug keeps is seen by every part.
pub struct SharedPlug {
    factory: Factory,
    made: OnceLock<Arc<Guarded>>,
    /// The app's parts, which the program brought beside its plug.
    parts: Arc<dyn AppParts>,
}

impl SharedPlug {
    pub fn new(factory: Factory) -> SharedPlug {
        SharedPlug {
            factory,
            made: OnceLock::new(),
            parts: crate::parts::codex::parts(),
        }
    }

    /// The same of a program for another app than Codex.
    fn with_parts(mut self, parts: Arc<dyn AppParts>) -> SharedPlug {
        self.parts = parts;
        self
    }

    /// The one plug, made now for `paths` if no part asked before (one process runs one home: the first home's plug
    /// is every later caller's, as `edition.plug`'s cache keyed by the home answers it).
    pub fn get(&self, paths: &car_config::Paths) -> Arc<Guarded> {
        Arc::clone(self.made.get_or_init(|| Arc::new((self.factory)(paths))))
    }

    /// The plug already made, if a part asked for it.
    pub fn made(&self) -> Option<Arc<Guarded>> {
        self.made.get().cloned()
    }

    /// The plug for a home the launcher names: `edition.plug(Paths(home))`; NULL where no paths can be made of it (no
    /// plug is made then, so a later part with a home still makes the edition's).
    fn for_home(&self, home: &Path, project_root: &str) -> Arc<Guarded> {
        match home_paths(home, project_root) {
            Some(paths) => self.get(&paths),
            None => self.made().unwrap_or_else(|| Arc::new(Guarded::null())),
        }
    }
}

/// What a request could not be started with (car-host answers it in its own words).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    BadRequest,
    AlreadyStarted,
    WrongProduct,
}

/// One watcher process's core.
pub struct Watcher {
    events: Arc<Events>,
    state: Arc<Mutex<Option<String>>>,
    home: Option<String>,
    project_root: String,
    plug: Arc<SharedPlug>,
    popup: crate::surface::Popup,
    acted: crate::surface::Acted,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

fn texts(value: &Value) -> Option<Vec<String>> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|each| car_machine::pyval::text(each).map(str::to_owned))
            .collect(),
        _ => None,
    }
}

impl Watcher {
    /// `car_start`'s request read: `argv` a list of texts (required), `home` a text or absent, `image` the host's own
    /// path. The launcher runs on its own thread; this returns once it is started.
    pub fn start(
        request: &Value,
        factory: Factory,
        project_root: &str,
    ) -> Result<Watcher, Refused> {
        Watcher::start_with(request, factory, project_root, None)
    }

    /// The same, with the engine maker the integration joins (S6.2b).
    pub fn start_with(
        request: &Value,
        factory: Factory,
        project_root: &str,
        maker: Option<Box<dyn FnOnce() -> Box<dyn EngineMaker> + Send>>,
    ) -> Result<Watcher, Refused> {
        let parts = crate::parts::codex::parts();
        Watcher::start_over(request, factory, project_root, maker, parts)
    }

    /// The same for the app whose parts these are: its engine join, and every question of the watcher's surfaces.
    pub fn start_app(
        request: &Value,
        factory: Factory,
        project_root: &str,
        parts: Arc<dyn AppParts>,
    ) -> Result<Watcher, Refused> {
        let joined = Arc::clone(&parts);
        let maker = Box::new(move || joined.maker());
        Watcher::start_over(request, factory, project_root, Some(maker), parts)
    }

    fn start_over(
        request: &Value,
        factory: Factory,
        project_root: &str,
        maker: Option<Box<dyn FnOnce() -> Box<dyn EngineMaker> + Send>>,
        parts: Arc<dyn AppParts>,
    ) -> Result<Watcher, Refused> {
        if !crate::parts::accepts(&*parts) {
            return Err(Refused::WrongProduct);
        }
        let Value::Object(map) = request else {
            return Err(Refused::BadRequest);
        };
        let argv = map.get("argv").and_then(texts).ok_or(Refused::BadRequest)?;
        let image = match map.get("image") {
            Some(Value::Str(text)) => PathBuf::from(text.as_str().unwrap_or_default()),
            _ => std::env::current_exe().unwrap_or_default(),
        };
        let home = match map.get("home") {
            Some(Value::Str(text)) => text.as_str().map(str::to_owned),
            _ => None,
        };
        // An explicit --home takes precedence over the launcher folder.
        let (argv, home) = match argv.as_slice() {
            [flag, named, rest @ ..] if flag == "--home" => (rest.to_vec(), Some(named.clone())),
            _ => (argv, home),
        };
        let here = match &home {
            Some(home) => PathBuf::from(home),
            None => image
                .parent()
                .and_then(Path::parent)
                .and_then(Path::parent)
                .map(Path::to_path_buf)
                .unwrap_or_default(),
        };
        let events = Arc::new(Events::for_host());
        let state = Arc::new(Mutex::new(None));
        let plug = Arc::new(SharedPlug::new(factory).with_parts(parts));
        let popup = crate::surface::new_popup();
        let acted = crate::surface::held(&popup).acted.clone();
        let mut world = SystemLauncher {
            here,
            image,
            project_root: project_root.to_owned(),
            plug: Arc::clone(&plug),
            events: Arc::clone(&events),
            state: Arc::clone(&state),
            maker,
            popup: Arc::clone(&popup),
        };
        let ended = Arc::clone(&events);
        // The watcher reads the state, the settings and Codex's lines: a deep stack (car-machine `stack`).
        let thread = car_machine::stack::try_spawn_deep("watcher", move || {
            let code = car_machine::caught::catch(std::panic::AssertUnwindSafe(|| {
                crate::launcher::guarded(&mut world, &argv)
            }))
            .unwrap_or(crate::watchloop::EXIT_ERROR);
            ended.end(code);
        })
        .map_err(|_| Refused::BadRequest)?;
        Ok(Watcher {
            events,
            state,
            home,
            project_root: project_root.to_owned(),
            plug,
            popup,
            acted,
            thread: Mutex::new(Some(thread)),
        })
    }

    /// `car_stop`: the stop event signalled, as the icon's Stop item does; 0 when nothing ran to be stopped. The stop
    /// is kept whatever the answer (REVRACE F1): one asked while the launcher waits ends its wait and starts no
    /// watcher, and one asked before the watcher's stop event exists, or before its reset, is signalled by the watcher
    /// itself right after (`App::enter_stop`). Kept first, then signalled: a watcher that did not see it kept has made
    /// its event by then, so the signal here reaches it.
    pub fn stop(&self) -> i32 {
        self.events.ask_stop();
        let state = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match state {
            Some(state_dir) => match car_platform::sync::StopEvent::new(&state_dir) {
                Ok(stop) => i32::from(stop.signal()),
                Err(_) => 0,
            },
            None => 0,
        }
    }

    /// `car_next_event(timeout)`.
    pub fn next_event(&self, timeout: Duration) -> Option<Value> {
        self.events.next(timeout)
    }

    /// The event queue and the card stack's inbox.
    pub fn events(&self) -> &Events {
        &self.events
    }

    /// One line of the watcher's log, from the host's side (`self.logger.info`).
    pub fn info(&self, line: &str) {
        self.log(line);
    }

    /// The popup's names, as App reads them (`App.source()`).
    fn names(&self) -> Option<Box<dyn car_control::parts::Names>> {
        let paths = self.paths()?;
        crate::surface::names(&self.host(), &paths.split_chains_file)
    }

    /// This machine, asked about this watcher's app.
    fn host(&self) -> car_control::host::SystemHost {
        car_control::host::SystemHost::for_app(&self.project_root, self.plug.parts.clone())
    }

    /// Refresh the last tray snapshot from the popup's post-action state.
    fn snapshot_now(&self, control: &car_control::Control, popup: &mut crate::surface::Shared) {
        let Some(mut last) = popup.snapshot.clone() else {
            return;
        };
        crate::surface::icon_answers(control, &mut last);
        popup.sync_counts(&mut last);
        popup.snapshot = Some(last.clone());
        let mut field = popup.field(crate::clock::wall()).map;
        field.insert("revision".into(), popup.acted.count().into());
        self.events
            .queue_snapshot(Value::Object(last), Value::Object(field));
    }

    /// The watcher's paths, once it runs.
    fn paths(&self) -> Option<car_config::Paths> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()?;
        let home = Path::new(&state).parent()?.to_string_lossy().into_owned();
        crate::app::paths(Some(&home), &self.project_root).ok()
    }

    /// One line in the watcher's log, where it runs.
    fn log(&self, line: &str) {
        if let Some(paths) = self.paths() {
            log_line(&paths, line);
        }
    }

    /// `App._record_failure(label)` for a failure the host's boundary caught (D15): the class alone in the main log,
    /// the detail in the rotating `errors.log` - once the watcher has a home; nothing before.
    pub fn record_failure(&self, label: &str, class: &str, detail: &str) {
        let Some(paths) = self.paths() else {
            return;
        };
        self.log(&format!("{label} failed ({class}); no submission was made"));
        let path = std::path::PathBuf::from(&paths.error_log);
        let _ = (|| -> std::io::Result<()> {
            use std::io::Write;
            let mut stream = car_machine::pyfile::options()
                .create(true)
                .append(true)
                .open(&path)?;
            let when = crate::app::stamp_now();
            let text = format!("{when}{label}\n{class}: {detail}\n");
            stream.write_all(text.replace('\n', "\r\n").as_bytes())?;
            drop(stream);
            if std::fs::metadata(&path)?.len() > 2_000_000 {
                car_platform::files::replace(&path, &path.with_extension("log.1"))?;
            }
            Ok(())
        })();
    }

    /// The control layer bound to the watcher's home, once the watcher runs.
    fn control(&self) -> Option<car_control::Control> {
        let paths = self.paths()?;
        let plug = self.plug.get(&paths);
        Some(car_control::Control::new(
            paths,
            Arc::new(self.host()),
            plug,
        ))
    }

    /// `car_bridge`: one `bridge serve` request, its reply bytes as `bridge serve` writes them.
    pub fn bridge(&self, line: &[u8]) -> Vec<u8> {
        let home = self.home.clone().or_else(|| {
            let state = self
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()?;
            Some(Path::new(&state).parent()?.to_string_lossy().into_owned())
        });
        let Ok(paths) = crate::app::paths(home.as_deref(), &self.project_root) else {
            return Vec::new();
        };
        // S6.2b4: the bridge's host answers Diagnostics' check and Rescan's judge by the watcher's own rules.
        let plug = self.plug.get(&paths);
        let host = crate::checkhost::WatcherHost::system(
            Arc::new(self.host()),
            Arc::clone(&plug),
            &self.project_root,
        )
        .with_parts(Arc::clone(&self.plug.parts));
        let control = car_control::Control::new(paths, Arc::new(host), plug);
        let mut input: &[u8] = line;
        let mut output = Vec::new();
        car_control::bridge::serve(&control, &mut input, &mut output);
        output
    }

    /// Whether `ended` has been queued.
    pub fn ended(&self) -> bool {
        self.events.is_ended()
    }

    /// Wait for the launcher's thread (after `ended`).
    pub fn join(&self) {
        if let Some(thread) = self
            .thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_policy::plug::{HookFailed, Plug};

    /// D15: a notice the card stack never took whose completion panics costs that notice alone - said as the stack's
    /// `_quietly` said it - and the notices after it are still completed.
    #[test]
    fn a_panic_completing_one_untaken_notice_costs_that_notice_alone() {
        let completed: Mutex<Vec<&str>> = Mutex::new(Vec::new());
        let lines: Mutex<Vec<String>> = Mutex::new(Vec::new());
        complete_untaken(
            vec!["first", "second", "third"],
            |notice| {
                if *notice == "first" {
                    panic!("KeyError: 'id'");
                }
                completed.lock().unwrap().push(notice);
                true
            },
            |line| lines.lock().unwrap().push(line.to_owned()),
        );
        assert_eq!(*completed.lock().unwrap(), ["second", "third"]);
        assert_eq!(
            *lines.lock().unwrap(),
            ["notification card callback failed (KeyError)"]
        );
    }
    use std::sync::atomic::{AtomicI64, Ordering};

    /// A plug with state of its own: each `supervise_held` answers how many times this one plug object was asked.
    struct Counting(AtomicI64);

    impl Plug for Counting {
        fn supervise_held(&self) -> Result<Value, HookFailed> {
            Ok(Value::Int(
                (self.0.fetch_add(1, Ordering::SeqCst) + 1).into(),
            ))
        }
    }

    fn counting(_paths: &car_config::Paths) -> Guarded {
        Guarded::new(Box::new(Counting(AtomicI64::new(0))))
    }

    fn count(asked: i64) -> Value {
        Value::Int(asked.into())
    }

    /// REVIEW-std N3: a supervised start or the relaunch that Windows refuses says what the reference's `"%s" % exc`
    /// says of subprocess.Popen's OSError - `[WinError N] <Windows' message>`, its trailing full stop off - never
    /// SpawnError's Display ("the program could not be started: ... (os error N)"). The program is a text file named
    /// .exe in a scratch folder: Windows refuses it (216, as v0.6.26's Popen is refused for the same bytes), nothing runs.
    #[test]
    fn a_refused_start_says_what_pythons_oserror_says() {
        let base = std::env::temp_dir().join(format!("car-watcher-refused-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("scratch");
        let fake = base.join("fake.exe");
        std::fs::write(&fake, b"not a program\n").expect("fake");
        let mut launcher = SystemLauncher {
            here: base.clone(),
            image: fake.clone(),
            project_root: base.to_string_lossy().into_owned(),
            plug: Arc::new(SharedPlug::new(counting)),
            events: Arc::new(Events::new()),
            state: Arc::new(Mutex::new(None)),
            maker: None,
            popup: crate::surface::new_popup(),
        };
        let program = fake.to_string_lossy().into_owned();
        let expected = car_control::host::os_error_text(&std::io::Error::from_raw_os_error(216));
        assert!(expected.starts_with("[WinError 216] "), "{expected}");
        assert!(!expected.ends_with('.'), "{expected}");
        let relaunched = launcher.relaunch(&[program.clone(), "run".to_owned()]);
        assert_eq!(relaunched, Err(expected.clone()));
        let started = launcher.start_child(&[program, "run".to_owned()]).err();
        assert_eq!(started, Some(expected));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// `edition.plug(paths)` is the same object every time after the first: the launcher's P13 question, each of
    /// App's Controls (`Control(self.paths, plug=self.plug)`) and the icon's control layer ask one plug, so a plug's
    /// state is seen by every Control. A fresh plug per Control would answer 1 each time.
    #[test]
    fn every_control_of_one_watcher_sees_the_one_plugs_state() {
        // REVIEW-std F3: App hands the real power port; refused before it is made (car-platform's cfg!(test) is its own).
        car_platform::powerdown::refuse_power_actions();
        let base =
            std::env::temp_dir().join(format!("car-watcher-sharedplug-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let home = base.join("home");
        std::fs::create_dir_all(&home).expect("scratch home");
        let home_text = home.to_string_lossy().into_owned();
        let project_root = base.join("app").to_string_lossy().into_owned();
        let paths = crate::app::paths(Some(&home_text), &project_root).expect("paths");
        let plug = Arc::new(SharedPlug::new(counting));
        let events = Arc::new(Events::new());
        let state = Arc::new(Mutex::new(Some(paths.state_dir.clone())));
        let mut launcher = SystemLauncher {
            here: home.clone(),
            image: PathBuf::new(),
            project_root: project_root.clone(),
            plug: Arc::clone(&plug),
            events: Arc::clone(&events),
            state: Arc::clone(&state),
            maker: None,
            popup: crate::surface::new_popup(),
        };
        let watcher = Watcher {
            events: Arc::clone(&events),
            state,
            home: Some(home_text.clone()),
            project_root: project_root.clone(),
            plug: Arc::clone(&plug),
            popup: crate::surface::new_popup(),
            acted: Default::default(),
            thread: Mutex::new(None),
        };
        let made = plug.get(&paths);
        let app = App::new(Start {
            paths,
            project_root: project_root.clone(),
            codex_home: base.join("codex").to_string_lossy().into_owned(),
            plug: made,
            host: Arc::new(car_control::host::SystemHost::new(&project_root)),
            events,
            maker: Box::new(NotJoined),
            popup: crate::surface::new_popup(),
        });
        assert_eq!(launcher.supervise_held(&home), count(1));
        assert_eq!(app.control().plug().supervise_held(), count(2));
        assert_eq!(app.control().plug().supervise_held(), count(3));
        let icon = watcher.control().expect("the watcher's home");
        assert_eq!(icon.plug().supervise_held(), count(4));
        assert_eq!(launcher.supervise_held(&home), count(5));
        drop(app);
        let _ = std::fs::remove_dir_all(&base);
    }

    mod tray;
    /// Check missing profile errors in an isolated child process.
    #[test]
    fn without_a_profile_the_launchers_codex_home_and_the_apps_lock_folder_raise_runtime_error() {
        const CHILD: &str = "CAR_WATCHER_NO_HOME_CHILD";
        const THIS: &str = "api::tests::without_a_profile_the_launchers_codex_home_and_the_apps_lock_folder_raise_runtime_error";
        let runtime_error = |body: &mut dyn FnMut()| {
            let caught = car_machine::caught::catch(std::panic::AssertUnwindSafe(body));
            match caught {
                Ok(()) => false,
                Err(payload) => {
                    let found = car_machine::caught::raised(&*payload).expect("a Raised");
                    assert_eq!(
                        (found.class, found.message.as_str()),
                        ("RuntimeError", "Could not determine home directory.")
                    );
                    true
                }
            }
        };
        if let Ok(mode) = std::env::var(CHILD) {
            car_platform::powerdown::refuse_power_actions();
            let base =
                std::env::temp_dir().join(format!("car-watcher-nohome-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            let home = base.join("home");
            std::fs::create_dir_all(&home).expect("scratch home");
            let home_text = home.to_string_lossy().into_owned();
            let project_root = base.join("app").to_string_lossy().into_owned();
            let launcher = SystemLauncher {
                here: home.clone(),
                image: PathBuf::new(),
                project_root: project_root.clone(),
                plug: Arc::new(SharedPlug::new(counting)),
                events: Arc::new(Events::new()),
                state: Arc::new(Mutex::new(None)),
                maker: None,
                popup: crate::surface::new_popup(),
            };
            let raising = mode == "none";
            // The launcher's codex home: CODEX_HOME unset, set, and set to a `~` nobody can expand.
            assert_eq!(
                runtime_error(&mut || {
                    let _ = launcher.codex_home();
                }),
                raising,
                "no CODEX_HOME"
            );
            unsafe { std::env::set_var(car_config::names::ENV_CODEX_HOME, base.join("codex")) };
            assert!(
                !runtime_error(&mut || {
                    let _ = launcher.codex_home();
                }),
                "CODEX_HOME named"
            );
            unsafe { std::env::set_var(car_config::names::ENV_CODEX_HOME, "~nobody") };
            assert!(
                runtime_error(&mut || {
                    let _ = launcher.codex_home();
                }),
                "an unexpandable ~"
            );
            if !raising {
                unsafe { std::env::set_var(car_config::names::ENV_CODEX_HOME, base.join("codex")) };
                assert_eq!(launcher.codex_home(), base.join("codex"));
            }
            // The App's lock folder, with and without LOCALAPPDATA.
            let paths = crate::app::paths(Some(&home_text), &project_root).expect("paths");
            let plug = Arc::new(SharedPlug::new(counting));
            let make = || {
                let made = plug.get(&paths);
                let _app = App::new(Start {
                    paths: paths.clone(),
                    project_root: project_root.clone(),
                    codex_home: base.join("codex").to_string_lossy().into_owned(),
                    plug: made,
                    host: Arc::new(car_control::host::SystemHost::new(&project_root)),
                    events: Arc::new(Events::new()),
                    maker: Box::new(NotJoined),
                    popup: crate::surface::new_popup(),
                });
            };
            assert_eq!(
                runtime_error(&mut || make()),
                raising,
                "App::new with no LOCALAPPDATA"
            );
            unsafe { std::env::set_var("LOCALAPPDATA", base.join("local")) };
            assert!(!runtime_error(&mut || make()), "App::new with LOCALAPPDATA");
            let _ = std::fs::remove_dir_all(&base);
            return;
        }
        for (mode, strip) in [("none", true), ("profile", false)] {
            // This binary again, through car-platform's one starter (no `Command::new` outside spawn.rs), in an
            // environment made here: the profile variables gone, or only USERPROFILE given.
            let removed = [
                "USERPROFILE",
                "HOMEPATH",
                "HOMEDRIVE",
                "LOCALAPPDATA",
                car_config::names::ENV_CODEX_HOME,
            ];
            let mut env: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os()
                .filter(|(name, _)| !removed.iter().any(|gone| name.eq_ignore_ascii_case(gone)))
                .collect();
            env.push((CHILD.into(), mode.into()));
            env.push((car_platform::powerdown::NO_POWER_ACTION.into(), "1".into()));
            if !strip {
                env.push(("USERPROFILE".into(), std::env::temp_dir().into_os_string()));
            }
            let exe = std::env::current_exe().expect("this test binary");
            let spawn = car_platform::spawn::Spawn::new([
                exe.to_string_lossy().into_owned(),
                "--exact".to_owned(),
                THIS.to_owned(),
                "--test-threads=1".to_owned(),
                "--quiet".to_owned(),
            ])
            .with_env(env)
            .with_streams(
                car_platform::spawn::Stream::Null,
                car_platform::spawn::Stream::Piped,
                car_platform::spawn::Stream::Piped,
            );
            let done = car_platform::spawn::SystemStarter
                .start_listed(&spawn)
                .expect("the child starts")
                .wait_with_output()
                .expect("the child runs");
            assert!(
                done.status.success(),
                "{mode}: {} {}",
                String::from_utf8_lossy(&done.stdout),
                String::from_utf8_lossy(&done.stderr)
            );
        }
    }
}
