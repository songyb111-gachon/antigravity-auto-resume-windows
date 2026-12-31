//! [`Joined`]: what `runtime/app.py` builds the engine from, on this machine.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use car_codex::system::System;
use car_codex::transport::Backend as Codex;
use car_engine::{Engine, Given};
use car_machine::json::{Map, Value};
use car_platform::paths::normcase;
use car_policy::plug::Guarded;
use car_policy::settings::managed::Managed;
use car_store::Store;

use super::Bound;
use super::codex::{CodexSource, Transport};
use super::engine::{Driven, Words};
use super::store::EngineStore;
use crate::app::EngineMaker;
use crate::fail::{Fault, Res, guarded};
use crate::homes::{HeldLock, HomeBackend};
use crate::watchloop::{RecoveryFacts, TickEngine};

mod history;
mod timed;

/// v0.6.13: a minute, then twice as long each time, up to every 15 minutes.
pub const ELSEWHERE_FIRST_WAIT: f64 = 60.0;
pub const ELSEWHERE_LONGEST_WAIT: f64 = 15.0 * 60.0;

use crate::enginemoved::{Stamp, file_stamp};

/// The stamp as the layout file keeps it (`[size, mtime_ns]`, or null).
fn stamp_value(stamp: Stamp) -> Value {
    match stamp {
        Some((size, ns)) => Value::Array(vec![
            Value::from(size),
            Value::from(i64::try_from(ns).unwrap_or(i64::MAX)),
        ]),
        None => Value::Null,
    }
}

fn codex_failed(error: &car_codex::errors::Error) -> Fault {
    Fault::named(error.class(), error.message())
}

fn held(transport: &Transport) -> MutexGuard<'_, Codex> {
    transport.0.lock().unwrap_or_else(PoisonError::into_inner)
}

fn draw() -> f64 {
    let bytes = car_control::host::std_random(8);
    let mut word = [0u8; 8];
    for (slot, byte) in word.iter_mut().zip(bytes) {
        *slot = byte;
    }
    (u64::from_le_bytes(word) >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}

mod extra;
pub use extra::HomeTransport;

pub(crate) fn served_or_plugs(served: Vec<String>, plug: &Guarded) -> Vec<String> {
    if served.is_empty() {
        plug.served_elsewhere()
    } else {
        served
    }
}

#[derive(Default)]
pub struct Joined {
    bound: Option<Bound>,
    system: Option<Arc<dyn System>>,
    backend: Rc<RefCell<Option<Arc<Transport>>>>,
    backend_stamp: Stamp,
    last_exe: Option<String>,
    discovery_failed: bool,
    history: history::Watch,
    discovery: Vec<(String, Value)>,
    elsewhere_seen: BTreeSet<(String, (u64, u128))>,
    elsewhere_thread: Option<String>,
    elsewhere_due: f64,
    elsewhere_wait: f64,
    compat: Rc<RefCell<Option<car_codex::compat::evaluator::Evaluator>>>,
    layout: Option<car_codex::layout::Watch>,
    word_wait: car_engine::delivery::WordWait,
    state: Rc<RefCell<Option<String>>>,
    dispatch_lock: Arc<Mutex<()>>,
    /// The backends `home_backend` made, by home path, for the engine `home_engine` makes next.
    homes: HashMap<String, Arc<Transport>>,
    breaks: RefCell<car_codex::source::BreakHistory>,
}

impl Joined {
    pub fn new() -> Joined {
        Joined {
            elsewhere_wait: ELSEWHERE_FIRST_WAIT,
            ..Joined::default()
        }
    }

    fn bound(&self) -> Res<&Bound> {
        self.bound
            .as_ref()
            .ok_or_else(|| Fault::named("EngineNotJoined", "not bound"))
    }

    fn system(&mut self) -> Arc<dyn System> {
        Arc::clone(
            self.system
                .get_or_insert_with(|| Arc::new(car_codex::system::Platform::new())),
        )
    }

    fn version(bound: &Bound) -> String {
        car_config::codex::version(&bound.project_root, &mut |_| {})
    }

    /// The named engine, never second-guessed: the override or `CODEX_AUTO_RESUME_CODEX_EXE`.
    fn named(bound: &Bound) -> bool {
        bound.codex_exe.is_some()
            || std::env::var(car_config::paths::ENV_CODEX_EXE).is_ok_and(|found| !found.is_empty())
    }

    fn backend(&mut self) -> Res<Arc<Transport>> {
        if let Some(found) = self.backend.borrow().as_ref() {
            return Ok(Arc::clone(found));
        }
        let Some(bound) = self.bound.take() else {
            return Err(Fault::named("EngineNotJoined", "not bound"));
        };
        let system = self.system();
        let found = self.discover(&system, &bound);
        self.bound = Some(bound);
        self.discovery_failed = found.is_err();
        if found.is_err() {
            self.elsewhere_seen.clear();
        }
        found
    }

    fn discover(&mut self, system: &Arc<dyn System>, bound: &Bound) -> Res<Arc<Transport>> {
        let version = Self::version(bound);
        let compatible = |path: &str| {
            let mut probe =
                Codex::new(Arc::clone(system), &bound.codex_home, path, false, &version);
            let answer = probe.compatible();
            let checks = probe.last_checks().map_or(Value::Null, Value::Object);
            (answer.map_err(|error| error.message()), checks)
        };
        let env = |name: &str| std::env::var(name).ok();
        let config = car_config::Os::here(false, Arc::new(crate::app::Probe));
        let thread = self.elsewhere_thread.take();
        let preferred = self
            .elsewhere_seen
            .first()
            .filter(|_| self.elsewhere_seen.len() == 1);
        let ((chosen, asked), record) = car_codex::compat::probes::recorded_recovery(
            (system.as_ref(), &bound.codex_home),
            bound.codex_exe.as_deref(),
            compatible,
            preferred.map(|(path, _)| (path.as_str(), thread.as_deref())),
            &env,
            &config,
        );
        self.discovery = record;
        if asked {
            bound.log.info("the ChatGPT app was asked which Codex server it runs; where more than one official Codex engine passes the engine checks, the one it runs is the one driven");
        }
        let exe = chosen.map_err(|error| match error {
            car_config::codex::DiscoverError::Config(error) => Fault::named("ConfigError", error.0),
            car_config::codex::DiscoverError::Check(msg) => Fault::named("AdapterError", msg),
        })?;
        self.last_exe = Some(exe.clone());
        let mut backend = Codex::new(Arc::clone(system), &bound.codex_home, &exe, false, &version);
        backend.named_engine = Self::named(bound);
        backend.compatible().map_err(|error| codex_failed(&error))?;
        let engine_version = backend.engine_version.clone();
        // NU11: acting_for caps the second route at COMPATIBLE.
        let app_server = backend.last_route() == Some(car_codex::transport::Route::AppServer);
        let word = crate::cliengine::word_on(
            &registry_of(bound, Arc::clone(system)).bundled,
            &bound.paths.compat_cache_file,
            &engine_version.as_deref().map_or(Value::Null, Value::from),
            &version,
            crate::clock::wall(),
            app_server,
        );
        bound.log.info(&format!(
            "engine {} {}. Delivery is still proven per interruption before anything is marked resumed.",
            engine_version.as_deref().filter(|v| car_codex::layout::version_label(v)).unwrap_or("None"),
            crate::cliengine::engine_log_words(Some(word), app_server)
        ));
        self.backend_stamp = file_stamp(&backend.codex_exe);
        let (exe, home) = (backend.codex_exe.clone(), backend.codex_home.clone());
        let transport = Arc::new(Transport::new(backend));
        *self.backend.borrow_mut() = Some(Arc::clone(&transport));
        // v0.6.11: the edition's plug is told the Codex found here; NULL is told nothing.
        bound.plug.codex(&exe, &home);
        Ok(transport)
    }

    fn served_elsewhere(&mut self) -> BTreeSet<(String, (u64, u128))> {
        let Some(bound) = self.bound.as_ref() else {
            return BTreeSet::new();
        };
        if Self::named(bound) {
            return BTreeSet::new();
        }
        let served = match self.backend.borrow().as_ref() {
            Some(transport) => {
                served_or_plugs(held(transport).served_elsewhere.clone(), &bound.plug)
            }
            None => return BTreeSet::new(),
        };
        let system = self.system();
        let mut stamps: BTreeMap<String, Stamp> = BTreeMap::new();
        for path in served {
            if car_codex::pairing::official_engine(system.as_ref(), &path).0 {
                stamps.insert(normcase(&path), file_stamp(&path));
            }
        }
        stamps
            .into_iter()
            .filter_map(|(key, stamp)| stamp.map(|stamp| (key, stamp)))
            .collect()
    }

    fn source(&self, bound: &Bound, home: &str) -> Res<car_codex::source::LocalSource> {
        let chains =
            car_codex::chains::memory(Some(Path::new(&bound.paths.split_chains_file)), true);
        car_codex::source::LocalSource::new(
            Arc::new(car_control::host::PlatformOs),
            home,
            Some(chains),
        )
        .map_err(|error| codex_failed(&error))
    }

    fn given(
        &self,
        bound: &Bound,
        home: &str,
        home_key: &str,
        home_lock: Box<dyn Fn() -> car_machine::pyval::Py<bool>>,
        plug: Arc<Guarded>,
    ) -> Res<Given> {
        let notifier = self.source(bound, home)?;
        let announce = Arc::clone(&bound.announce);
        let toast_log = bound.log.clone();
        let toasts = crate::toasts::Toasts::new(
            Arc::new(move |event: &str, detail: &Map| {
                let identity = || {
                    let thread = detail.get("thread_id").and_then(super::text).unwrap_or("");
                    notifier.identity(thread).map_or(Value::Null, Value::Object)
                };
                announce(event, detail, &identity)
            }),
            Arc::new(move |line: &str| toast_log.info(line)),
        )
        .tracked(&bound.pending);
        let state = Rc::clone(&self.state);
        let backend = Rc::clone(&self.backend);
        let host = Arc::clone(&bound.host);
        let options = Map::from_iter([(
            "delivery_timeout_seconds".into(),
            Value::from(car_engine::DELIVERY_TIMEOUT),
        )]);
        let environ = |name: &str| std::env::var(name).ok();
        let language = car_words::interface::language(
            &environ,
            &car_platform::languages::preferred_ui_languages,
        )
        .to_owned();
        Ok(Given {
            dispatch_lock: Some(Arc::clone(&self.dispatch_lock)),
            clock: Box::new(crate::clock::wall),
            log: Some(bound.log.sink()),
            options,
            notify: Some(Box::new(move |event, detail| {
                toasts.call(event, detail);
                Ok(())
            })),
            language: Some(language),
            home_lock: Some(home_lock),
            engine_state: Some(Box::new(move || {
                Ok(Value::from(engine_state(
                    state.borrow().as_deref(),
                    backend.borrow().as_ref(),
                )))
            })),
            plug,
            connectivity: Some(Box::new(move || {
                Ok(match host.internet() {
                    Ok(Some(found)) => Value::Bool(found),
                    _ => Value::Null,
                })
            })),
            home_key: home_key.to_owned(),
            open_store: true,
            once_words: Some(Box::new(Words::of(
                bound.paths.once_words_file.clone(),
                Arc::clone(&bound.host),
            ))),
            draw: Box::new(draw),
            local: bound.host.local_clock(),
            environ: Box::new(|name| std::env::var(name).ok()),
            // `l10n._windows_preferred()`: the continuation's language where the setting is `system` (D12).
            windows_languages: Box::new(car_platform::languages::preferred_ui_languages),
            os: Arc::new(car_control::host::PlatformOs),
        })
    }

    fn layout_look(&mut self) {
        let _ = guarded(|| {
            let bound = self.bound()?;
            if self.layout.is_none() {
                let log = bound.log.clone();
                self.layout = Some(car_codex::layout::Watch::new(
                    &bound.paths.codex_layout_file,
                    &Value::from(Self::version(bound)),
                    Box::new(move |line: &str| log.info(line)),
                    Box::new(crate::clock::monotonic),
                    std::process::id(),
                ));
            }
            let (found, engine_version) = match self.backend.borrow().as_ref() {
                Some(transport) => {
                    let backend = held(transport);
                    (
                        backend.layout.clone(),
                        backend
                            .engine_version
                            .as_deref()
                            .map_or(Value::Null, Value::from),
                    )
                }
                None => (None, Value::Null),
            };
            let stamp = stamp_value(self.backend_stamp);
            if let Some(watch) = self.layout.as_mut() {
                let _ = watch.look(found.as_ref(), &stamp, &engine_version);
            }
            Ok(())
        });
    }
}

/// The Compatibility Registry's files, as `compatio` finds them (`SystemHost::compat_view`'s).
fn registry_of(bound: &Bound, system: Arc<dyn System>) -> car_codex::compat::views::Registry {
    let data = Path::new(&bound.project_root)
        .join("src")
        .join(car_config::names::PACKAGE)
        .join("data");
    let text = |path: std::path::PathBuf| path.to_string_lossy().into_owned();
    car_codex::compat::views::Registry {
        system,
        config: car_config::Os::here(false, Arc::new(crate::app::Probe)),
        bundled: text(data.join(car_config::names::COMPAT_DATA)),
        reported: text(data.join(car_config::names::REPORTED)),
        cache_file: bound.paths.compat_cache_file.clone(),
        report_file: bound.paths.compat_report_file.clone(),
        version: Joined::version(bound),
    }
}

/// `engine_state()`: the evaluator's word, else the answer before it.
fn engine_state(state: Option<&str>, backend: Option<&Arc<Transport>>) -> String {
    if let Some(state) = state {
        return state.to_owned();
    }
    match backend {
        None => "unknown".into(),
        Some(transport) if held(transport).engine_verified => "verified".into(),
        Some(_) => "structurally_compatible".into(),
    }
}

impl EngineMaker for Joined {
    fn failed_stamp(&self) -> Stamp {
        self.last_exe
            .as_deref()
            .or_else(|| self.bound.as_ref()?.codex_exe.as_deref())
            .or_else(|| self.discovery.first().map(|(p, _)| p.as_str()))
            .and_then(file_stamp)
    }
    fn unmatched(&self) -> Option<&'static str> {
        self.backend.borrow().as_ref()?.recent_unmatched()
    }
    fn bind(&mut self, bound: Bound) {
        self.bound = Some(bound);
    }
    fn refresh_codex_exe(&mut self, codex_exe: Option<String>) {
        if self.backend.borrow().is_none()
            && let Some(bound) = self.bound.as_mut()
        {
            bound.codex_exe = codex_exe;
        }
    }
    fn engine(
        &mut self,
        store: &Rc<Store>,
        values: &Map,
        managed: &Managed,
        plug: Arc<Guarded>,
    ) -> Res<Box<dyn TickEngine>> {
        let bound = self.bound()?;
        let source = self.source(bound, &bound.codex_home)?;
        let key = crate::homes::default_home(store, &bound.codex_home)?;
        let backend = self.backend()?;
        let bound = self.bound()?;
        let home_lock = Rc::clone(&bound.home_lock);
        let given = self.given(
            bound,
            &bound.codex_home,
            "",
            Box::new(move || Ok(home_lock())),
            plug,
        )?;
        let (source, timer) = timed::attach(source, &backend, &mut self.breaks.borrow_mut());
        let mut engine = Engine::new(
            Box::new(EngineStore(Rc::clone(store), None)),
            Box::new(CodexSource(source)),
            Box::new(backend),
            given,
        );
        engine.default_home_key = key;
        engine.word_wait = self.word_wait.clone();
        engine.reconciliation_log = Some(bound.log.reconciliation());
        engine.awake = Some(car_platform::power::awake_seconds);
        engine.monotonic = Box::new(crate::clock::monotonic);
        engine.apply_policy(&Value::Object(values.clone()), Some(managed.clone()));
        Ok(timed::drive(Driven(engine), timer))
    }
    fn engine_moved(&mut self) -> bool {
        let (Some(transport), Some(bound)) = (self.backend.borrow().clone(), &self.bound) else {
            return false;
        };
        let exe = held(&transport).codex_exe.clone();
        let log = bound.log.clone();
        if file_stamp(&exe) != self.backend_stamp {
            log.info(
                "the Codex engine found earlier is gone or was replaced; looking for it again",
            );
        } else {
            let elsewhere = self.served_elsewhere();
            if elsewhere.is_empty() {
                return false;
            }
            let now = crate::clock::monotonic();
            if elsewhere != self.elsewhere_seen {
                self.elsewhere_wait = ELSEWHERE_FIRST_WAIT;
            } else if now < self.elsewhere_due {
                return false;
            } else {
                self.elsewhere_wait = (self.elsewhere_wait * 2.0).min(ELSEWHERE_LONGEST_WAIT);
            }
            self.elsewhere_thread = elsewhere
                .first()
                .and_then(|(path, _)| held(&transport).writer_for(path).map(str::to_owned));
            self.elsewhere_seen = elsewhere;
            self.elsewhere_due = now + self.elsewhere_wait;
            log.info("the ChatGPT app runs its Codex server from another official Codex engine than the one found earlier; looking for it again");
        }
        *self.backend.borrow_mut() = None;
        self.discovery = Vec::new();
        true
    }
    fn compatibility_tick(&mut self) {
        let result = guarded(|| {
            let bound = self.bound()?;
            if self.compat.borrow().is_none() {
                let explicit = bound.codex_exe.clone().or_else(|| {
                    std::env::var(car_config::paths::ENV_CODEX_EXE)
                        .ok()
                        .filter(|found| !found.is_empty())
                });
                let log = bound.log.clone();
                let codex_home = bound.codex_home.clone();
                let system = Arc::clone(
                    self.system
                        .get_or_insert_with(|| Arc::new(car_codex::system::Platform::new())),
                );
                let registry = registry_of(self.bound()?, system);
                *self.compat.borrow_mut() = Some(car_codex::compat::evaluator::Evaluator::new(
                    registry,
                    &codex_home,
                    explicit.as_deref(),
                    None,
                    Box::new(move |line: &str| log.info(line)),
                    Box::new(crate::clock::wall),
                    None,
                ));
            }
            let transport = self.backend.borrow().clone();
            let mut guard = transport.as_ref().map(|found| held(found));
            let mut evaluator = self.compat.borrow_mut();
            let compat = evaluator.as_mut().expect("made above");
            let word = compat
                .tick(guard.as_deref_mut(), &self.discovery)
                .map_err(|error| codex_failed(&error))?;
            Ok(word.to_owned())
        });
        match result {
            Ok(word) => *self.state.borrow_mut() = Some(word),
            Err(failed) => {
                *self.state.borrow_mut() = Some("unknown".into());
                if let Some(bound) = self.bound.as_ref() {
                    super::record_failure(
                        &bound.log,
                        &bound.paths.error_log,
                        "compatibility check",
                        &failed,
                    );
                }
            }
        }
        self.layout_look();
    }
    fn engine_state(&self) -> String {
        engine_state(
            self.state.borrow().as_deref(),
            self.backend.borrow().as_ref(),
        )
    }
    fn codex_exe(&mut self) -> Option<String> {
        if self.discovery_failed {
            return None;
        }
        let transport = self.backend().ok()?;
        let exe = held(&transport).codex_exe.clone();
        Some(exe)
    }
    fn app_identity(&mut self) -> Res<Value> {
        if self.discovery_failed {
            return Ok(Value::Null);
        }
        let transport = self.backend()?;
        let found = held(&transport).app_identity();
        found
            .map(|found| found.unwrap_or(Value::Null))
            .map_err(|error| codex_failed(&error))
    }
    fn recovery_facts(&mut self, store: &Store, engine: &mut dyn TickEngine) -> Res<RecoveryFacts> {
        let transport = self.backend()?;
        let system = self.system();
        recovery_facts(
            store,
            engine,
            &transport,
            system.as_ref(),
            &mut self.history,
        )
    }
    fn home_backend(&mut self, path: &str, exe: &str) -> Res<Box<dyn HomeBackend>> {
        self.make_home_backend(path, exe)
    }
    fn home_engine(
        &mut self,
        store: &Rc<Store>,
        path: &str,
        exe: &str,
        key: &str,
        lock: Rc<RefCell<Box<dyn HeldLock>>>,
        values: &Map,
        managed: &Managed,
    ) -> Res<Box<dyn TickEngine>> {
        self.build_home(store, path, exe, key, lock, (values, managed))
    }
}

/// `_recovery_facts(store, engine)`: (app runs, {rule: held}) for one look of the recovery rules.
fn recovery_facts(
    store: &Store,
    engine: &mut dyn TickEngine,
    transport: &Transport,
    system: &dyn System,
    watch: &mut history::Watch,
) -> Res<RecoveryFacts> {
    use car_engine::impossible::{ELSEWHERE_REASONS, Look, USAGE_BROKEN_REASONS, history_wait};
    let mut waiting = Vec::new();
    let pending = store.visit_default_waits(
        crate::clock::wall(),
        engine.reset_grace(),
        |thread, reason| waiting.push((Some(thread.to_owned()), Some(reason.to_owned()))),
    )?;
    // Review V6: and every record the running edition's plug handed over that waits now (sorted by conversation).
    for (thread, reason) in engine.handed_waits() {
        if let (Some(thread), Value::Str(reason)) = (thread.as_str(), &reason)
            && let Some(reason) = reason.as_str()
        {
            waiting.push((Some(thread.to_owned()), Some(reason.to_owned())));
        }
    }
    let reasons: BTreeSet<String> = waiting
        .iter()
        .filter_map(|(_, reason)| reason.clone())
        .collect();
    let mut facts = BTreeMap::new();
    let usage = USAGE_BROKEN_REASONS
        .iter()
        .any(|each| reasons.contains(*each));
    facts.insert("usage_protocol", Some(usage));
    if !reasons.iter().any(|reason| history_wait(reason)) {
        if !pending && waiting.is_empty() && engine.detection_failed() == Some(false) {
            if let Some(stale) = watch.silent(transport, system) {
                facts.insert("stale_database", Some(stale));
                return Ok((Some(true), facts));
            }
        } else {
            *watch = history::Watch::default();
        }
        let runs = usage
            .then(|| car_codex::pairing::app_running_now(system))
            .flatten();
        return Ok((runs, facts));
    }
    let mut backend = held(transport);
    let identity = backend
        .app_identity()
        .map_err(|error| codex_failed(&error))?;
    let look = backend.app_look;
    let runs = matches!(look, Some("matched" | "unmatched"));
    let home = backend.codex_home.clone();
    drop(backend);
    let os = car_control::host::PlatformOs;
    let files = car_codex::paths::desktop_databases(&os, &home)
        .map_err(|_| codex_failed(&car_codex::errors::Error::Os))?;
    let paths: Vec<String> = files
        .iter()
        .filter_map(|file| file.newest.clone())
        .collect();
    let database_holders = system
        .resource_users(&paths)
        .ok()
        .map(|users| history::pids(&users));
    let locks = car_codex::paths::child(&home, "thread-writer-locks");
    let mut lock_holders: Vec<i64> = Vec::new();
    let elsewhere = waiting.iter().filter(|(_, reason)| {
        reason
            .as_deref()
            .is_some_and(|reason| ELSEWHERE_REASONS.contains(&reason))
    });
    for (thread, _) in elsewhere.take(5) {
        let Some(thread) = thread else { continue };
        let lock = car_codex::paths::child(&locks, &format!("{thread}.lock"));
        if let Ok(users) = system.resource_users(&[lock]) {
            lock_holders.extend(history::pids(&users));
        }
    }
    lock_holders.sort_unstable();
    lock_holders.dedup();
    let older = database_holders
        .as_ref()
        .map_or_else(Vec::new, |_| history::older(system, &files));
    let server = identity
        .as_ref()
        .and_then(history::server)
        .map(|(pid, _)| pid);
    let locks_folder = Path::new(&locks).is_dir();
    let observation = Look {
        matched: look == Some("matched") && identity.is_some(),
        server,
        reasons: &reasons,
        lock_holders: &lock_holders,
        database_holders: database_holders.as_deref(),
        locks_folder: Some(locks_folder),
        older_holders: &older,
    };
    facts.extend(
        watch.facts(&observation, &home, identity.as_ref(), &waiting, |path| {
            system.resource_users(&[path]).ok()
        }),
    );
    Ok((Some(runs), facts))
}

#[cfg(test)]
mod served_tests;
