//! `runtime/app.py`: the composition root - the log, the settings, the state, the named objects, the health,
//! waking and power-action parts, and the icon's events - built once and handed to the loop as its [`World`].
//!
//! The engine and its adapters come through [`EngineMaker`]. The host draws the icon asynchronously
//! from the surfaces and snapshot events. Only shutdown waits for the icon thread.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use car_config::{Paths, Which};
use car_machine::json::{Map, Value};
use car_policy::settings::managed::{self, Managed};
use car_policy::settings::os::Os;
use car_store::Store;

use crate::afterwork::AfterWork;
use crate::events::Events;
use crate::fail::{Fault, Res};
use crate::health::Health;
use crate::homes::{HeldLock, HomeBackend, HomesApp};
use crate::waking::Waking;
use crate::watchloop::{Adapter, Fired, Reload, TickEngine, World};

/// Builds the default and extra homes' engines and checks their compatibility.
pub trait EngineMaker {
    /// Told once, as App is made: what the engine and its backend are built from.
    fn bind(&mut self, _bound: crate::join::Bound) {}
    fn failed_stamp(&self) -> Option<(u64, u128)> {
        None
    }
    fn refresh_codex_exe(&mut self, _codex_exe: Option<String>) {}
    /// `Engine(store, source, self.backend(), plug=self.plug, ...)` with `apply_policy(values, managed)`.
    fn engine(
        &mut self,
        store: &Rc<Store>,
        values: &Map,
        managed: &Managed,
        plug: Arc<car_policy::plug::Guarded>,
    ) -> Res<Box<dyn TickEngine>>;
    fn engine_moved(&mut self) -> bool {
        false
    }
    fn unmatched(&self) -> Option<&'static str> {
        None
    }
    fn compatibility_tick(&mut self) {}
    fn engine_state(&self) -> String {
        "unknown".into()
    }
    fn codex_exe(&mut self) -> Option<String> {
        None
    }
    fn app_identity(&mut self) -> Res<Value> {
        Err(Fault::named("EngineNotJoined", ""))
    }
    /// `_recovery_facts(store, engine)`.
    fn recovery_facts(
        &mut self,
        _store: &Store,
        _engine: &mut dyn TickEngine,
    ) -> Res<crate::watchloop::RecoveryFacts> {
        Ok((None, BTreeMap::new()))
    }
    fn home_backend(&mut self, _path: &str, _exe: &str) -> Res<Box<dyn HomeBackend>> {
        Err(Fault::named("EngineNotJoined", ""))
    }
    #[allow(clippy::too_many_arguments)]
    fn home_engine(
        &mut self,
        _store: &Rc<Store>,
        _path: &str,
        _exe: &str,
        _key: &str,
        _held: Rc<std::cell::RefCell<Box<dyn HeldLock>>>,
        _values: &Map,
        _managed: &Managed,
    ) -> Res<Box<dyn TickEngine>> {
        Err(Fault::named("EngineNotJoined", ""))
    }
}

/// The standard maker before the integration joins car-engine here: every build refused, typed.
pub struct NotJoined;

impl EngineMaker for NotJoined {
    fn engine(
        &mut self,
        _store: &Rc<Store>,
        _values: &Map,
        _managed: &Managed,
        _plug: Arc<car_policy::plug::Guarded>,
    ) -> Res<Box<dyn TickEngine>> {
        Err(Fault::named(
            "EngineNotJoined",
            "car-engine is joined to the watcher by the integration",
        ))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Probe;

impl car_store::session::Links for Probe {
    fn publish(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        car_platform::files::rename(from, to)
    }
    fn is_symlink(&self, path: &Path) -> bool {
        car_platform::links::is_symlink(path)
    }
    fn is_name_surrogate(&self, path: &Path) -> bool {
        car_platform::links::is_name_surrogate(path)
    }
}

impl car_config::Links for Probe {
    fn is_symlink(&self, path: &Path) -> bool {
        car_platform::links::is_symlink(path)
    }
    fn is_name_surrogate(&self, path: &Path) -> bool {
        car_platform::links::is_name_surrogate(path)
    }
    fn find_first_file(&self, path: &str) -> Result<String, i32> {
        car_platform::paths::find_first_file(path)
    }
    fn engine_refused(&self, path: &str) -> bool {
        car_platform::realengine::refused(cfg!(test), path)
    }
}

/// `config.Paths(home)` on this machine.
pub fn paths(home: Option<&str>, project_root: &str) -> Result<Paths, &'static str> {
    let env = |name: &str| std::env::var(name).ok();
    Paths::new(
        home,
        project_root,
        &env,
        car_config::Os::here(false, Arc::new(Probe)),
    )
}

struct PathLock(car_platform::homelock::HomeLock);

impl HeldLock for PathLock {
    fn identity(&self) -> Option<String> {
        self.0.identity.clone()
    }
    fn held(&self) -> bool {
        self.0.held()
    }
    fn exit(&mut self) {
        self.0.exit();
    }
}

/// What the watcher is started with.
pub struct Start {
    pub paths: Paths,
    pub project_root: String,
    /// `codex_home`: the argument, else `config.codex_home()`.
    pub codex_home: String,
    /// The process's one plug (`api::SharedPlug`): App's Controls hand it on, as `Control(self.paths, plug=self.plug)`.
    pub plug: Arc<car_policy::plug::Guarded>,
    pub host: Arc<dyn car_control::host::Host>,
    pub events: Arc<Events>,
    pub maker: Box<dyn EngineMaker>,
    /// The popup's model, shared with the Watcher (a click, a `strings` event): `surface::new_popup()`.
    pub popup: crate::surface::Popup,
}

/// App: the real world of the loop.
pub struct App {
    pub paths: Paths,
    project_root: String,
    codex_home: String,
    plug: Arc<car_policy::plug::Guarded>,
    host: Arc<dyn car_control::host::Host>,
    events: Arc<Events>,
    maker: Box<dyn EngineMaker>,
    log: crate::join::SharedLog,
    os: Arc<dyn Os + Send + Sync>,
    managed: Managed,
    stored: Map,
    settings: Map,
    settings_good: bool,
    settings_unread: bool,
    settings_stamp: Rc<std::cell::Cell<Option<car_policy::settings::Stamp>>>,
    mutex: Option<car_platform::sync::Mutex>,
    stop: Option<Rc<car_platform::sync::StopEvent>>,
    wake: Option<car_platform::sync::WakeEvent>,
    /// The Codex home's lock, shared with the engines' `home_lock` question.
    home_lock: Rc<RefCell<Option<car_platform::homelock::HomeLock>>>,
    lock_dir: String,
    tray: bool,
    baseline: Option<f64>,
    pending_words: Option<crate::surface::Catalog>,
    shared_settings: Arc<std::sync::Mutex<Map>>,
    notices: crate::plugnotices::PlugNotices,
    popup: crate::surface::Popup,
    acted: crate::surface::Acted,
    tray_control: car_control::Control,
    watcher_notices: std::sync::OnceLock<Arc<crate::notices::WatcherNotices>>,
    /// The icon's look at the demo event (`on_demo=self._demo`), while the surfaces are up.
    demo: Option<crate::demo::DemoLook>,
    /// `self._codex_exe_arg`: the command line's `--codex-exe` (`run`, seat coreport); the watcher the host starts has
    /// none.
    codex_exe_arg: Option<String>,
    /// The number line, from the first wait between two ticks on.
    pub(crate) numbers: Option<crate::numbers::Numbers>,
}

/// `logging.StreamHandler(sys.stderr)`: a line as the text stream writes it (each newline as CR LF), flushed; nothing
/// where stderr cannot be written (a windowless start has none).
fn stderr_console() -> car_config::logbook::Console {
    Arc::new(|line: &str| {
        use std::io::Write;
        let mut stderr = std::io::stderr().lock();
        let _ = stderr.write_all(line.replace('\n', "\r\n").as_bytes());
        let _ = stderr.flush();
    })
}

impl App {
    pub fn new(start: Start) -> App {
        App::with_codex_exe(start, None)
    }

    /// `App(paths, codex_exe=...)`: the command line's `run` (seat coreport), whose `--codex-exe` comes before the
    /// `codex_exe` setting, now and at every read of the settings after (`self._codex_exe_arg or ...`).
    pub fn with_codex_exe(start: Start, codex_exe: Option<String>) -> App {
        App::for_command_line(start, codex_exe, false)
    }

    /// `App(paths, codex_exe=..., console=not args.quiet)` of the command line's `run`: with `console`, every line of
    /// the watcher's log is mirrored on this process's stderr (`setup_logging(console=True)`, seat coreport2).
    pub fn for_command_line(start: Start, codex_exe: Option<String>, console: bool) -> App {
        let codex_exe_arg = codex_exe.filter(|named| !named.is_empty());
        let paths = &start.paths;
        let log_file = paths.ensure().ok().map(|()| paths.log_file.as_str());
        // The engine's transitions are said by their state (logbook.STATE_CODES), in the one log of the watcher.
        let log = crate::join::SharedLog::new(
            car_config::logbook::Logbook::checked(
                log_file,
                "",
                car_machine::vocab_gen::domain_states::STATES,
            )
            .with_rename(car_platform::files::rename)
            .with_console(console.then(stderr_console)),
            crate::clock::LogClock::here(),
        );
        let sink = log.clone();
        crate::api::set_log(Arc::new(move |line: &str| sink.info(line)));
        let os: Arc<dyn Os + Send + Sync> = Arc::new(car_control::host::PlatformOs);
        let managed = start.host.managed();
        let acted = crate::surface::held(&start.popup).acted.clone();
        let mut app = App {
            tray_control: car_control::Control::new(
                start.paths.clone(),
                start.host.clone(),
                start.plug.clone(),
            ),
            acted,
            paths: start.paths,
            project_root: start.project_root,
            codex_home: start.codex_home,
            plug: start.plug,
            host: start.host,
            notices: crate::plugnotices::PlugNotices::of(&start.events),
            events: start.events,
            maker: start.maker,
            log,
            os,
            managed,
            stored: car_policy::settings::defaults(),
            settings: Map::new(),
            settings_good: false,
            settings_unread: false,
            settings_stamp: Default::default(),
            mutex: None,
            stop: None,
            wake: None,
            home_lock: Rc::new(RefCell::new(None)),
            lock_dir: car_platform::names::lock_root(None).unwrap_or_default(),
            tray: false,
            baseline: None,
            pending_words: None,
            demo: None,
            shared_settings: Arc::new(std::sync::Mutex::new(Map::new())),
            popup: start.popup,
            watcher_notices: std::sync::OnceLock::new(),
            codex_exe_arg,
            numbers: None,
        };
        if let Some(stored) = app.read_settings() {
            app.settings_good = true;
            app.stored = stored;
        }
        app.settings = managed::clamp(&app.stored, &app.managed);
        *app.shared_settings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = app.settings.clone();
        let held = Rc::clone(&app.home_lock);
        let bound = crate::join::Bound {
            paths: app.paths.clone(),
            project_root: app.project_root.clone(),
            codex_home: app.codex_home.clone(),
            codex_exe: app
                .codex_exe_arg
                .clone()
                .or_else(|| codex_exe_setting(&app.settings)),
            host: Arc::clone(&app.host),
            log: app.log.clone(),
            home_lock: Rc::new(move || held.borrow().as_ref().is_some_and(|lock| lock.held())),
            announce: app.announce(),
            pending: app.events.pending.clone(),
            plug: Arc::clone(&app.plug),
        };
        app.maker.bind(bound);
        app
    }

    #[doc(hidden)]
    pub fn harness_settings(&self) -> (&Map, &Map) {
        (&self.settings, &self.stored)
    }

    #[doc(hidden)]
    pub fn harness_assign_settings(&mut self, settings: Option<Map>, stored: Option<Map>) {
        if let Some(settings) = settings {
            self.settings = settings;
            *self
                .shared_settings
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = self.settings.clone();
        }
        if let Some(stored) = stored {
            self.stored = stored;
        }
    }

    pub(crate) fn control(&self) -> car_control::Control {
        car_control::Control::new(
            self.paths.clone(),
            Arc::clone(&self.host),
            Arc::clone(&self.plug),
        )
    }

    /// `watcher_running()`: True/False, or None when the probe itself is unavailable.
    /// Asked off the calling thread, as control's probe is: on the thread holding the mutex it would be had again
    /// (seat popfix).
    pub fn watcher_running(state_dir: &str) -> Option<bool> {
        car_platform::sync::held_elsewhere(state_dir)
    }
}

impl HomesApp for App {
    fn values(&self) -> Value {
        Value::Object(self.settings.clone())
    }
    fn info(&self, line: &str) {
        self.log.info(line);
    }
    fn record_failure(&self, label: &str, failed: &Fault) {
        crate::join::record_failure(&self.log, &self.paths.error_log, label, failed);
    }
    fn now(&mut self) -> f64 {
        crate::clock::wall()
    }
    fn monotonic(&mut self) -> f64 {
        crate::clock::monotonic()
    }
    fn path_os(&self) -> Arc<dyn Os + Send + Sync> {
        Arc::clone(&self.os)
    }
    fn default_codex_exe(&mut self) -> Option<String> {
        self.maker.codex_exe()
    }
    fn default_app_identity(&mut self) -> Res<Value> {
        self.maker.app_identity()
    }
    fn default_lock_identity(&self) -> Option<String> {
        self.home_lock
            .borrow()
            .as_ref()
            .and_then(|lock| lock.identity.clone())
    }
    fn codex_home(&self) -> String {
        self.codex_home.clone()
    }
    fn default_record_keys(&self) -> Vec<String> {
        let keys = self.host.parts().record_keys(&self.codex_home, true);
        keys.unwrap_or_default()
    }
    fn extra_home_lock(&mut self, path: &str) -> Result<Box<dyn HeldLock>, Adapter> {
        let mut lock = car_platform::homelock::HomeLock::new(path, Some(&self.lock_dir), true)
            .map_err(|error| Adapter(error.0.to_owned()))?;
        lock.enter().map_err(|error| Adapter(error.0.to_owned()))?;
        Ok(Box::new(PathLock(lock)))
    }
    fn home_backend(&mut self, path: &str, exe: &str) -> Res<Box<dyn HomeBackend>> {
        self.maker.home_backend(path, exe)
    }
    fn home_engine(
        &mut self,
        store: &Rc<Store>,
        path: &str,
        exe: &str,
        key: &str,
        held: Rc<RefCell<Box<dyn HeldLock>>>,
    ) -> Res<Box<dyn TickEngine>> {
        let (values, managed) = (self.stored.clone(), self.managed.clone());
        let mut engine = self
            .maker
            .home_engine(store, path, exe, key, held, &values, &managed)?;
        engine.watch_stop(self.stop_check());
        Ok(engine)
    }
}

/// `time.strftime("[%Y-%m-%d %H:%M:%S] ")` now, in this PC's zone (the error log's stamp).
pub(crate) fn stamp_now() -> String {
    car_watcher_stamp(&crate::clock::LogClock::here())
}

/// `time.strftime("[%Y-%m-%d %H:%M:%S] ")` in this PC's zone.
fn car_watcher_stamp(_clock: &crate::clock::LogClock) -> String {
    use car_machine::localclock::LocalClock;
    let now = crate::clock::wall();
    match car_platform::localclock::Crt.localtime(now.floor()) {
        Ok(tm) => format!(
            "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] ",
            tm.year, tm.mon, tm.mday, tm.hour, tm.min, tm.sec
        ),
        Err(_) => "[0000-00-00 00:00:00] ".into(),
    }
}

use switches::{adapter, codex_exe_setting};

impl World for App {
    fn enter_mutex(&mut self) -> Result<bool, Adapter> {
        self.paths
            .ensure()
            .map_err(|error| Adapter(error.message()))?;
        let mut mutex =
            car_platform::sync::Mutex::new(&self.paths.state_dir, 0.0).map_err(adapter)?;
        mutex.enter().map_err(adapter)?;
        let abandoned = mutex.abandoned;
        self.mutex = Some(mutex);
        Ok(abandoned)
    }
    fn exit_mutex(&mut self) {
        if let Some(mut mutex) = self.mutex.take() {
            mutex.exit();
        }
    }
    fn enter_stop(&mut self) -> Result<(), Adapter> {
        let mut stop =
            car_platform::sync::StopEvent::new(&self.paths.state_dir).map_err(adapter)?;
        stop.enter().map_err(adapter)?;
        // REVRACE F1: replay a host request made before the event existed or while clearing an old event.
        if self.events.stop_asked() {
            let _ = stop.signal();
        }
        self.stop = Some(Rc::new(stop));
        Ok(())
    }
    fn exit_stop(&mut self) {
        self.stop = None;
    }
    fn enter_wake(&mut self) -> Result<(), Adapter> {
        let mut wake =
            car_platform::sync::WakeEvent::new(&self.paths.state_dir).map_err(adapter)?;
        wake.enter().map_err(adapter)?;
        self.wake = Some(wake);
        Ok(())
    }
    fn exit_wake(&mut self) {
        if let Some(mut wake) = self.wake.take() {
            wake.exit();
        }
    }
    fn enter_home_lock(&mut self) -> Result<(), Adapter> {
        let mut lock =
            car_platform::homelock::HomeLock::new(&self.codex_home, Some(&self.lock_dir), false)
                .map_err(adapter)?;
        lock.enter().map_err(adapter)?;
        *self.home_lock.borrow_mut() = Some(lock);
        Ok(())
    }
    fn exit_home_lock(&mut self) {
        self.home_lock.borrow_mut().take();
    }
    fn wait_for(&mut self, wake: bool, seconds: f64) -> Fired {
        let Some(stop) = self.stop.as_ref() else {
            std::thread::sleep(std::time::Duration::from_secs_f64(
                seconds.clamp(0.0, 3600.0),
            ));
            return Fired::Timeout;
        };
        if !wake || self.wake.is_none() {
            return if stop.wait(seconds) {
                Fired::Stop
            } else {
                Fired::Timeout
            };
        }
        let handles = [
            stop.raw(),
            self.wake
                .as_ref()
                .and_then(car_platform::sync::WakeEvent::raw),
        ];
        match car_platform::sync::wait_any(&handles, seconds) {
            Some(0) => Fired::Stop,
            Some(1) => Fired::Wake,
            _ => Fired::Timeout,
        }
    }
    fn sleep(&mut self, seconds: f64) {
        std::thread::sleep(std::time::Duration::from_secs_f64(seconds.max(0.0)));
    }
    fn pid(&self) -> u32 {
        std::process::id()
    }
    fn session_id(&mut self) -> String {
        car_machine::hash::hex(&car_control::host::std_random(6))
    }
    fn clock_text(&self, seconds: f64) -> String {
        use car_machine::localclock::LocalClock;
        match car_platform::localclock::Crt.localtime(seconds) {
            Ok(tm) => format!("{:02}:{:02}:{:02}", tm.hour, tm.min, tm.sec),
            Err(_) => "00:00:00".into(),
        }
    }
    fn version(&self) -> String {
        car_config::codex::version(&self.project_root, &mut |_| {})
    }
    fn state_dir(&self) -> String {
        self.paths.state_dir.clone()
    }
    fn edition_badge(&self) -> Option<String> {
        (!self.plug.is_null()).then(|| self.plug.badge().to_owned())
    }
    fn power_turned_off(&self) -> bool {
        car_platform::powerdown::turned_off()
    }
    fn open_store(&mut self) -> Res<(Rc<Store>, Option<i64>)> {
        let mut options = car_store::Options::new(Arc::new(Probe));
        let state = self.paths.path(Which::StateDir);
        options.migrate =
            !car_store::pick::pending(state) || !car_platform::homelock::install_in_progress();
        let store = Store::open_with(state, options)?;
        let from = store.migrated_from;
        Ok((Rc::new(store), from))
    }
    fn awake_seconds(&self) -> Option<f64> {
        car_platform::power::awake_seconds()
    }
    fn failed_stamp(&self) -> Option<(u64, u128)> {
        self.maker.failed_stamp()
    }
    fn refresh_waiting(&mut self, store: &Store) {
        self.refresh_settings(None);
        self.managed_pause(store);
        if self.settings_good
            && store.settings_facts().is_ok_and(|s| {
                s.observe_only
                    != matches!(self.settings.get("observe_only"), Some(Value::Bool(true)))
            })
        {
            self.observe_only(store);
        }
    }
    fn engine_moved(&mut self) -> bool {
        self.maker.engine_moved()
    }
    fn engine(&mut self, store: &Rc<Store>) -> Res<Box<dyn TickEngine>> {
        self.refresh_settings(None);
        self.managed_pause(store);
        if !self.settings_good {
            return Err(Fault::named("Unreadable", "not read yet"));
        }
        let named = self
            .codex_exe_arg
            .clone()
            .or_else(|| codex_exe_setting(&self.settings));
        self.maker.refresh_codex_exe(named);
        let held = &self.home_lock;
        if !held.borrow_mut().as_mut().is_some_and(|lock| lock.ready()) {
            return Err(Fault::named("AdapterError", "home_unavailable"));
        }
        self.observe_only(store);
        let mut engine =
            self.maker
                .engine(store, &self.stored, &self.managed, Arc::clone(&self.plug))?;
        engine.watch_stop(self.stop_check());
        Ok(engine)
    }
    fn compatibility_tick(&mut self) {
        self.maker.compatibility_tick();
    }
    fn refresh_settings(&mut self, engine: Option<Reload<'_>>) {
        // v0.6.11: the policy keys are asked every tick, the way the file's stamp is, and a Pause one holds is made
        // good before the tick whatever else changed.
        let held = self.host.managed();
        let now = car_policy::settings::stamp(self.paths.path(Which::SettingsFile)).ok();
        let reread = now.is_none() || self.settings_unread || now != self.settings_stamp.get();
        if !reread && held == self.managed {
            if let Some(store) = engine.and_then(|reload| reload.store) {
                self.managed_pause(store);
                if store.settings_facts().is_ok_and(|s| {
                    s.observe_only
                        != matches!(self.settings.get("observe_only"), Some(Value::Bool(true)))
                }) {
                    self.observe_only(store);
                }
            }
            return;
        }
        let keys_changed = held != self.managed;
        if keys_changed {
            let codes = held.codes().join(", ");
            let keys = if codes.is_empty() { "none" } else { &codes };
            self.info(&format!("administrator's policy keys: {keys}"));
            self.managed = held.clone();
        }
        let mut quiet_changed = false;
        if reread && let Some(stored) = self.read_settings() {
            // clamp shows only the first managed window. The engines also enforce the personal one.
            quiet_changed = ["quiet_hours_start", "quiet_hours_end", "quiet_hours_days"]
                .iter()
                .any(|name| self.stored.get(*name) != stored.get(*name));
            self.stored = stored;
            self.settings_good = true;
        }
        let values = managed::clamp(&self.stored, &held);
        if values == self.settings && !keys_changed && !quiet_changed {
            return;
        }
        let previous = self.settings.get("interface_language").cloned();
        self.settings = values;
        *self
            .shared_settings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = self.settings.clone();
        if let Some(reload) = engine {
            // runtime/app.py:432-438: the default home's engine, then every other home's in the order they were
            // started (a refusal ends the reload there, as the reference's raise does), then the two writes.
            let stored = Value::Object(self.stored.clone());
            reload.engine.apply_policy(&stored, &held);
            if let Some(homes) = reload.homes {
                homes.apply_policy(&stored, &held);
            }
            if let Some(store) = reload.store {
                self.observe_only(store);
                self.managed_pause(store);
            }
        }
        let settings = Value::Object(self.settings.clone());
        self.events.queue_settings(&settings);
        if self.settings.get("interface_language") != previous.as_ref() && self.tray {
            self.pending_words = Some(crate::surface::catalog_for(&self.settings));
            crate::surface::refresh_words(&self.popup, &mut self.pending_words, &self.events);
        }
        self.info("settings reloaded");
    }
    fn engine_state(&self) -> String {
        self.maker.engine_state()
    }
    fn refresh_built(&mut self, mut reload: Reload<'_>) {
        // Discovery can outlast a settings edit. Existing homes also need edits read before the build.
        let homes = reload.homes.take();
        self.refresh_settings(Some(reload));
        if let Some(homes) = homes {
            homes.apply_policy(&self.personal_settings(), &self.managed);
        }
    }
    fn managed(&self) -> Managed {
        self.managed.clone()
    }
    fn personal_settings(&self) -> Value {
        Value::Object(self.stored.clone())
    }
    fn settings_good(&self) -> bool {
        self.settings_good
    }
    fn failure_baseline(&mut self) {
        let started = *self.baseline.get_or_insert_with(crate::clock::wall);
        if let Err(failure) = self.tray_control.baseline_at(started) {
            let class = Fault::from(failure).class().to_owned();
            self.info(&format!("failure baseline not written ({class})"));
        }
    }
    fn sweep_set_aside(&mut self) -> Res<()> {
        let lines = std::cell::RefCell::new(Vec::new());
        let log = |line: &str| lines.borrow_mut().push(line.to_owned());
        let swept = crate::setaside::sweep_at_start(&self.paths, Some(&log));
        for line in lines.into_inner() {
            self.info(&line);
        }
        swept
    }
    fn uncaught(&mut self, failed: &Fault) {
        eprintln!("Traceback (most recent call last):\n{failed}");
    }
    fn new_health(&mut self) -> Res<Health> {
        Ok(Health::new(
            &self.paths.status_file,
            &self.version(),
            Box::new(crate::health::ThisProcess),
            Box::new(crate::clock::wall),
        ))
    }
    fn new_waking(&mut self) -> Option<Waking> {
        let state_dir = self.paths.state_dir.clone();
        Some(Waking::new(
            Box::new(crate::waking::ThisPower),
            Arc::new(move || {
                if let Ok(wake) = car_platform::sync::WakeEvent::new(&state_dir) {
                    wake.signal();
                }
                Ok(())
            }),
            Box::new(crate::clock::wall),
        ))
    }
    fn new_afterwork(&mut self) -> Res<AfterWork> {
        let stop = self.stop.clone();
        let events = self.events.clone();
        let stopped = move || events.stop_asked() || stop.as_ref().is_none_or(|s| s.wait(0.));
        let port = crate::afterwork::AtRequest(crate::afterwork::ThisPowerdown, stopped);
        Ok(AfterWork::new(
            Box::new(self.control()),
            Box::new(port),
            Box::new(crate::clock::wall),
        ))
    }
    fn watcher_notice(&self, event: &str, detail: Map, last: bool) -> Res<()> {
        self.watcher_notices()
            .notice(event, detail, last)
            .map(|_| ())
    }
    fn queue_warning(&self, event: &str, detail: Map) -> Res<bool> {
        self.watcher_notices().notice(event, detail, false)
    }
    fn numbers(&mut self) -> Option<f64> {
        let now = crate::clock::monotonic();
        if self.numbers.is_none() {
            self.numbers = Some(crate::numbers::Numbers::new(
                &self.paths.logs_dir,
                &World::version(self),
                !self.plug.is_null(),
                &crate::numbers::COUNTS,
                Box::new(crate::numbers::ThisProcess),
                now,
            ));
        }
        self.numbers
            .as_mut()
            .map(|numbers| numbers.look(now, crate::clock::wall()))
    }
    fn start_tray(&mut self) -> bool {
        if self.settings.get("show_tray") == Some(&Value::Bool(false)) {
            return self.events.hosted;
        }
        let icon = if self.paths.path(Which::IconFile).is_file() {
            self.paths.icon_file.clone()
        } else {
            Path::new(&self.project_root)
                .join("assets")
                .join(car_config::names::ICON)
                .to_string_lossy()
                .into_owned()
        };
        let edition = car_policy::plug::edition::shown(&self.plug);
        let catalog = crate::surface::catalog_for(&self.settings);
        crate::surface::held(&self.popup).adopt(&catalog);
        self.tray = self.events.start_surfaces(
            &icon,
            &catalog,
            &Value::Object(self.settings.clone()),
            edition,
            &self.paths.state_dir,
        );
        if self.tray {
            let log = self.log.clone();
            self.demo = Some(crate::demo::DemoLook::start(
                &self.paths.state_dir,
                Arc::clone(&self.events),
                Arc::clone(&self.shared_settings),
                Arc::new(move |line: &str| log.info(line)),
                Arc::new(|| {
                    crate::notices::presence().map_err(|raised| Fault::named(&raised.class, ""))
                }),
            ));
        }
        self.tray
    }
    fn update_tray(&mut self, store: &Store, blocked: bool) {
        self.update_surfaces(store, blocked, Value::Null);
    }
    fn unmatched(&self) -> Option<&'static str> {
        self.maker.unmatched()
    }
    fn warning_memory(&mut self) -> Option<&mut crate::plugnotices::PlugNotices> {
        Some(&mut self.notices)
    }
    fn previous_check(&self) -> Option<Value> {
        crate::watchloop::all_wait::previous_check(Path::new(&self.paths.self_check_file))
    }
    fn update_attention(&mut self, store: &Store, blocked: bool, wait: Value) {
        self.update_surfaces(store, blocked, wait);
    }
    fn edition_surface(&mut self, store: &Store) {
        self.offer_surface(store);
    }
    fn stop_tray(&mut self) {
        if let Some(look) = self.demo.take() {
            look.stop();
        }
        if self.tray {
            self.events.close_surfaces();
            self.tray = false;
        }
    }
    fn os(&self) -> Arc<dyn Os + Send + Sync> {
        Arc::clone(&self.os)
    }
    fn log_clock(&self) -> &dyn car_config::logbook::Clock {
        &*self.log.clock
    }
    /// None follows app presence. Some(None) means the product cannot tell yet.
    fn history_expected(&self) -> Option<Option<bool>> {
        self.host.history_expected()
    }
    fn app_runs(&mut self) -> Option<bool> {
        self.host.parts().app_running()
    }
    fn recovery_facts(
        &mut self,
        store: &Store,
        engine: &mut dyn TickEngine,
    ) -> Res<crate::watchloop::RecoveryFacts> {
        self.maker.recovery_facts(store, engine)
    }
    fn layout(&mut self) -> Res<Value> {
        Ok(self.host.parts().layout(&self.paths.codex_layout_file))
    }
    fn write_self_check(&mut self, written: &Value) -> Res<()> {
        let path = &self.paths.self_check_file;
        car_control::parts::shared::write_json_atomic(path, written, "selfcheck.")
            .map_err(|_| Fault::named("OSError", ""))
    }
}

mod announce;
mod switches;
mod traystore;
use traystore::StoreTray;
