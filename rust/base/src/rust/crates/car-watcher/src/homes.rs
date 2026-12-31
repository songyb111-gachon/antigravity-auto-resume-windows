//! Each extra home keeps its own lock, reader and engine with the watcher's dispatch lock.
//! Busy, duplicate or unreadable homes retry every RETRY_SECONDS. On removal, cancel waiting
//! records and retain the lock without new sends until everything already queued has settled.

use car_machine::json::{Map, Str, Value};
use car_machine::vocab_gen::domain_states::{OBSERVING, WAITING, WATCHED};
use car_policy::settings::homes as configured;
use std::rc::Rc;

use car_store::Store;

use crate::fail::{Fault, Res, guarded};
use crate::waking::Sleeper;
use crate::watchloop::{Adapter, TickEngine, World, replace};

/// Retry interval for unavailable homes and home-wide app checks.
pub const RETRY_SECONDS: f64 = 600.0;
pub const REMOVED: &str = "home_removed";

/// The key of the default home's folder, noted beside the state: a folder that changes its part later is known again by
/// it. Where that cannot be written it is only not known, as in v0.6.28.
pub(crate) fn default_home(store: &Store, path: &str) -> Res<String> {
    let key = configured::key(&car_control::host::PlatformOs, &Str::from(path))
        .map_err(|class| Fault::named(class, ""))?;
    let _ = store.note_default_home(&key);
    Ok(key)
}

pub trait HeldLock {
    /// The folder's identity, as `HomeLock.identity` reads it.
    fn identity(&self) -> Option<String>;
    fn held(&self) -> bool;
    fn exit(&mut self);
}

pub trait HomeBackend {
    fn refresh(&mut self, _now: f64, _rebuild: &mut dyn FnMut() -> Res<()>) -> Res<()> {
        Ok(())
    }
    fn app_identity(&mut self) -> Res<Value>;
}

/// What a home's run is built from and asked of the watcher (`App`'s methods `Homes` calls).
pub trait HomesApp {
    /// `self.settings`, as in force.
    fn values(&self) -> Value;
    fn info(&self, line: &str);
    /// `_record_failure(label)`.
    fn record_failure(&self, label: &str, failed: &Fault);
    fn now(&mut self) -> f64;
    fn monotonic(&mut self) -> f64;
    /// The settings' questions about paths.
    fn path_os(&self) -> std::sync::Arc<dyn car_policy::settings::os::Os + Send + Sync>;
    /// `self.app.backend().codex_exe`, or None where no backend can be had.
    fn default_codex_exe(&mut self) -> Option<String>;
    /// `self.app.backend().app_identity()`.
    fn default_app_identity(&mut self) -> Res<Value>;
    /// The identity of the default home's lock.
    fn default_lock_identity(&self) -> Option<String>;
    /// `self.app.codex_home`.
    fn codex_home(&self) -> String;
    /// The keys the default home's records carry where the product gives them one: never another home's to answer for.
    fn default_record_keys(&self) -> Vec<String> {
        Vec::new()
    }
    /// `self.app.extra_home_lock(path).__enter__()`.
    fn extra_home_lock(&mut self, path: &str) -> Result<Box<dyn HeldLock>, Adapter>;
    /// `home_backend(path, exe)`.
    fn home_backend(&mut self, path: &str, exe: &str) -> Res<Box<dyn HomeBackend>>;
    /// `home_engine(store, source, backend, key, held)`: the engine of that home, its lock read through `held`.
    fn home_engine(
        &mut self,
        store: &Rc<Store>,
        path: &str,
        exe: &str,
        key: &str,
        held: std::rc::Rc<std::cell::RefCell<Box<dyn HeldLock>>>,
    ) -> Res<Box<dyn TickEngine>>;
}

/// `HomeRun`: one extra Codex home this watcher holds.
pub struct HomeRun {
    pub key: String,
    pub path: String,
    pub alias: Value,
    pub lock: std::rc::Rc<std::cell::RefCell<Box<dyn HeldLock>>>,
    pub backend: Box<dyn HomeBackend>,
    pub engine: Box<dyn TickEngine>,
    pub retiring: bool,
    pub other_home: bool,
    pub asked_at: f64,
}

impl HomeRun {
    fn close(&mut self) {
        let lock = std::rc::Rc::clone(&self.lock);
        crate::fail::quietly(move || lock.borrow_mut().exit());
    }
}

/// `Homes`: every extra Codex home of one watcher, ticked after the default home's engine, on the same thread.
#[derive(Default)]
pub struct Homes {
    pub runs: Vec<HomeRun>,
    /// The default home's own keys ([`HomesApp::default_record_keys`]), as of the last look.
    own: Vec<String>,
    /// key -> HomeState of a configured home not watched now.
    pub states: Vec<(String, &'static str)>,
    activity_failed: bool,
    tried: Vec<(String, f64)>,
    saved: retiring::Saved,
    swept: bool,
    // Remember configured homes even where the Codex database could not be opened.
    previous: Vec<(String, Str)>,
    /// Homes out of Settings whose waiting recoveries are still to be cancelled: a busy store leaves one for the next look.
    removed: std::collections::BTreeSet<String>,
    /// Those of them whose removal is still to be said, with how many it cancelled.
    unsaid: std::collections::BTreeSet<String>,
    /// Homes that are not in Settings because the list was lost with a file nobody could read (`configured::LOST`): not
    /// sent to and not cancelled, until each one is back.
    lost: std::collections::BTreeSet<String>,
    exe: Option<String>,
    // At most one retry per open home. Never run an old permission cache
    // against a replacement executable.
    failed: std::collections::BTreeMap<String, refresh::Retry>,
}

/// Every engine of one watcher as `Waking` tells them of a sleep: the default home's holds what fell due in every home,
/// under one notice, and each other one forgets what it read before.
pub struct EveryHome<'a> {
    pub default: &'a mut dyn Sleeper,
    pub homes: &'a mut Homes,
}

impl Sleeper for EveryHome<'_> {
    fn watch_wake(&mut self, pending: crate::waking::WakeCheck) {
        self.default.watch_wake(pending.clone());
        for run in &mut self.homes.runs {
            run.engine.watch_wake(pending.clone());
        }
    }
    fn after_sleep(&mut self, since: f64, slept: f64, woke: f64) -> Res<()> {
        self.woken();
        self.default.after_sleep(since, slept, woke)
    }
    fn woken(&mut self) {
        for run in &mut self.homes.runs {
            run.engine.woken();
        }
    }
}

/// `Path(text)`'s `str`.
fn path_of(text: &Str) -> String {
    car_machine::winpath::path_str(&crate::fail::lossy(text))
}

fn put<T>(list: &mut Vec<(String, T)>, key: &str, value: T) {
    match list.iter_mut().find(|(each, _)| each == key) {
        Some(slot) => slot.1 = value,
        None => list.push((key.to_owned(), value)),
    }
}

fn find<'a, T>(list: &'a [(String, T)], key: &str) -> Option<&'a T> {
    list.iter()
        .find(|(each, _)| each == key)
        .map(|(_, value)| value)
}

impl Homes {
    pub fn new() -> Homes {
        Homes::default()
    }

    /// `configured()`: key -> (path, alias) for each home Settings name beside the default, as the settings coerced
    /// them, in Settings' order (a key named twice keeps its first place and its last value).
    pub fn configured(app: &dyn HomesApp) -> Vec<(String, (String, Value))> {
        Self::listed(app, app.values())
    }

    fn listed(app: &dyn HomesApp, values: Value) -> Vec<(String, (String, Value))> {
        let field = match &values {
            Value::Object(map) => map
                .get(configured::FIELD)
                .cloned()
                .unwrap_or(Value::Array(Vec::new())),
            _ => Value::Array(Vec::new()),
        };
        let os = app.path_os();
        let entries = configured::coerce(&*os, &field, &Value::Array(Vec::new()));
        let mut found: Vec<(String, (String, Value))> = Vec::new();
        if let Value::Array(entries) = &entries {
            for entry in entries {
                let Value::Object(entry) = entry else {
                    continue;
                };
                let Some(Value::Str(path)) = entry.get("path") else {
                    continue;
                };
                let Ok(key) = configured::key(&*os, path) else {
                    continue;
                };
                let alias = entry.get("alias").cloned().unwrap_or(Value::Null);
                put(&mut found, &key, (path_of(path), alias));
            }
        }
        found
    }

    /// `sync(store)`: bring the runs in line with Settings - retire what was removed, let go of what has settled,
    /// start what can be started (each at most every RETRY_SECONDS), and rebuild every engine on a new codex.exe.
    pub fn sync(&mut self, app: &mut dyn HomesApp, store: &Rc<Store>) -> Res<()> {
        use car_policy::settings::products::{THIS, Use};
        // A single home's historical keys are not evidence of removal from Settings.
        if THIS.homes != Use::Active {
            return Ok(());
        }
        let wanted = Homes::configured(app);
        let now = app.monotonic();
        let os = app.path_os();
        if self.saved.load(store, &mut self.removed, &*os, now) {
            self.swept = false;
        }
        let written = |path: &str| configured::as_written(&*os, &Str::from(path));
        let named: Vec<Str> = wanted.iter().map(|(_, (path, _))| written(path)).collect();
        // A folder that is away has another key than when it is there, and is no less in Settings. A path that leads to
        // another folder now is: the folder it led to is out of Settings.
        let changed = |key: &str| find(&wanted, key).is_none();
        let away: Vec<&Str> = if self.previous.iter().any(|(key, _)| changed(key))
            || self.runs.iter().any(|run| changed(&run.key))
        {
            let missing = |(_, (path, _)): &&(String, (String, Value))| {
                configured::problem(&*os, &Str::from(path.as_str())) == Some(configured::MISSING)
            };
            let pairs = wanted.iter().zip(&named);
            pairs
                .filter(|(each, _)| missing(each))
                .map(|(_, path)| path)
                .collect()
        } else {
            Vec::new()
        };
        for (key, path) in &self.previous {
            if changed(key) && !away.contains(&path) {
                self.removed.insert(key.clone());
            }
        }
        self.previous = wanted
            .iter()
            .zip(&named)
            .map(|((key, _), path)| (key.clone(), path.clone()))
            .collect();
        if !self.swept {
            let orphans: Vec<String> = store
                .home_keys()?
                .iter()
                .map(car_machine::pytext::py_str)
                .chain(self.saved.keys().cloned())
                .filter(|key| find(&wanted, key).is_none())
                .collect();
            if orphans.is_empty()
                || !wanted.iter().any(|(_, (path, _))| {
                    configured::problem(&*os, &Str::from(path.as_str()))
                        == Some(configured::MISSING)
                })
            {
                self.swept = true;
                self.removed.extend(orphans);
            }
        }
        // Back after their list was lost: watched as before. A home a person did take out is not, when it is put back while
        // its cancelling is still to be tried again: that a state was busy for a moment changes nothing of the order.
        let (runs, unsaid) = (&mut self.runs, &mut self.unsaid);
        self.lost.retain(|key| {
            if changed(key) {
                return true;
            }
            if let Some(run) = runs.iter_mut().find(|run| run.key == *key) {
                run.retiring = false;
                run.engine.set_retiring(false);
            }
            unsaid.remove(key);
            false
        });
        self.removed.append(&mut self.lost); // judged anew at each look
        // Retiring before anything that can fail: nothing new is taken up or sent there from this look on.
        for run in &mut self.runs {
            // A busy receipts database may reveal a removal after the run reopened.
            if !run.retiring
                && (self.saved.removing(&run.key)
                    || changed(&run.key) && !away.contains(&&written(&run.path)))
            {
                self.saved.keep(&run.key, &run.path);
                run.retiring = true;
                run.engine.set_retiring(true);
                self.removed.insert(run.key.clone());
                self.unsaid.insert(run.key.clone());
            }
        }
        // A withdrawal under Pause may have just put a queued item back in waiting: only such a one is written about again.
        let waiting: Vec<String> = WAITING.iter().map(|each| (*each).to_owned()).collect();
        for run in self.runs.iter().filter(|run| run.retiring) {
            if !store.records_in(&waiting, Some(&run.key))?.is_empty() {
                self.removed.insert(run.key.clone());
            }
        }
        if !self.removed.is_empty() {
            // A restore and the next Add can both finish during the default engine's
            // tick. Check the saved list and its loss note under the same settings hold.
            let path = store.state_dir.join(car_config::names::SETTINGS_FILE);
            let edit = car_policy::settings::hold(&path);
            let saved = edit
                .as_ref()
                .ok()
                .and_then(|_| car_policy::settings::read(&*os, &path).ok())
                .map(|map| Self::listed(app, Value::Object(map)));
            let missing = car_control::aside::unresolved_homes(&store.state_dir);
            self.lost = self
                .removed
                .extract_if(.., |key| {
                    !self.saved.removing(key)
                        && (missing.as_ref().is_none_or(|keys| keys.contains(key))
                            || (changed(key)
                                && saved.as_ref().is_none_or(|list| find(list, key).is_some())))
                })
                .collect();
            self.saved.removals(store, &self.removed, now);
            drop(edit);
            // Before any engine can be watched again. An error leaves the key for the next look.
            while let Some(key) = self.removed.first() {
                let cancelled = retiring::cancel_removed(store, key, app.now(), &waiting)?;
                if !changed(key) && !retiring::in_flight(store, key, app.now())? {
                    self.saved.settled(key);
                }
                if self.unsaid.remove(key) {
                    app.info(&format!(
                    "a Codex home was removed from Settings; {cancelled} waiting recover{} cancelled, and it is watched until what was sent there settles",
                    if cancelled == 1 { "y" } else { "ies" }
                ));
                }
                self.removed.pop_first();
            }
        }
        self.finish_retiring(app, store)?;
        let exe = guarded(|| Ok(app.default_codex_exe())).unwrap_or(None);
        if let Some(exe) = &exe {
            self.refresh_runs(app, store, exe, now)?;
        }
        for (key, (path, alias)) in &wanted {
            if let Some(run) = self.runs.iter_mut().find(|run| &run.key == key) {
                run.alias = alias.clone();
                run.engine.set_retiring(run.retiring);
                run.engine.set_removal_pending(self.saved.busy);
                if now - run.asked_at >= RETRY_SECONDS {
                    run.asked_at = now;
                    let asked = guarded(|| {
                        let default = app.default_app_identity()?;
                        if !car_machine::pyval::truthy(&default) {
                            return Ok(false);
                        }
                        Ok(!car_machine::pyval::truthy(&run.backend.app_identity()?))
                    });
                    run.other_home = asked.unwrap_or(false);
                }
                continue;
            }
            if find(&self.tried, key).is_some_and(|at| now - at < RETRY_SECONDS) {
                continue;
            }
            put(&mut self.tried, key, now);
            let state = match guarded(|| self.start(app, store, key, path, alias, exe.as_deref())) {
                Ok(state) => state,
                Err(error) if error.is_newer() => return Err(error),
                Err(error) => {
                    app.record_failure("other Codex homes", &error);
                    self.activity_failed = true;
                    "unavailable"
                }
            };
            put(&mut self.states, key, state);
        }
        self.states.retain(|(key, _)| find(&wanted, key).is_some());
        self.resume_retiring(app, store, &wanted, now, exe.as_deref())
    }

    /// `_start(store, key, path, alias, exe)`: watch one home, or say why it is not watched.
    pub(crate) fn start(
        &mut self,
        app: &mut dyn HomesApp,
        store: &Rc<Store>,
        key: &str,
        path: &str,
        alias: &Value,
        exe: Option<&str>,
    ) -> Res<&'static str> {
        let os = app.path_os();
        let Some(exe) = exe else {
            return Ok("unavailable");
        };
        if configured::problem(&*os, &Str::from(path)).is_some() {
            return Ok("unavailable");
        }
        let mut taken: Vec<Option<String>> = vec![app.default_lock_identity()];
        taken.extend(self.runs.iter().map(|run| run.lock.borrow().identity()));
        if configured::key(&*os, &Str::from(app.codex_home().as_str()))
            .ok()
            .as_deref()
            == Some(key)
        {
            return Ok("duplicate");
        }
        let lock = match app.extra_home_lock(path) {
            Ok(lock) => lock,
            Err(Adapter(word)) => {
                return Ok(if word == "home_lock_busy" {
                    "lock_busy"
                } else {
                    "unavailable"
                });
            }
        };
        let lock = std::rc::Rc::new(std::cell::RefCell::new(lock));
        if taken.contains(&lock.borrow().identity()) {
            lock.borrow_mut().exit();
            return Ok("duplicate");
        }
        if configured::key(&*os, &Str::from(path)).as_deref() != Ok(key) {
            lock.borrow_mut().exit();
            return Ok("unavailable");
        }
        let built = (|| -> Res<_> {
            let backend = app.home_backend(path, exe)?;
            let engine = app.home_engine(store, path, exe, key, std::rc::Rc::clone(&lock))?;
            // The engine retries a busy bind before its first queue check.
            match store.prepare_folders() {
                Err(e) if !e.is_busy() => return Err(e.into()),
                _ => {}
            }
            Ok((backend, engine))
        })();
        let (backend, mut engine) = built.inspect_err(|_| lock.borrow_mut().exit())?;
        let retiring = self.saved.removing(key);
        engine.set_retiring(retiring);
        engine.set_removal_pending(self.saved.busy);
        self.runs.push(HomeRun {
            key: key.to_owned(),
            path: path.to_owned(),
            alias: alias.clone(),
            lock,
            backend,
            engine,
            retiring,
            other_home: false,
            asked_at: f64::NEG_INFINITY,
        });
        self.states.retain(|(each, _)| each != key);
        app.info("another Codex home is watched beside the default one");
        Ok("watched")
    }

    /// `_other_homes(store)`: the other Codex homes' tick, after the default home's, `first` before each. What fails here
    /// is logged and costs the default home nothing.
    pub fn look(
        &mut self,
        world: &mut dyn World,
        store: &Rc<Store>,
        first: &mut dyn FnMut(&dyn HomesApp, &mut Homes) -> Res<()>,
    ) -> Res<()> {
        self.activity_failed = false;
        self.own = world.default_record_keys();
        let result = guarded(|| {
            self.sync(world, store)?;
            self.tick(world, first)?;
            self.requests_left(store, world.now())
        });
        match result {
            Err(failed) if failed.is_newer() => Err(failed),
            Err(failed) => {
                self.activity_failed = true;
                world.record_failure("other Codex homes", &failed);
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }

    /// `tick()`: each home's engine; what fails costs that home alone. `first` is done before each: a look may take as
    /// long as a send does, and this PC may have slept since the one before.
    pub fn tick(
        &mut self,
        app: &mut dyn HomesApp,
        first: &mut dyn FnMut(&dyn HomesApp, &mut Homes) -> Res<()>,
    ) -> Res<()> {
        for index in 0..self.runs.len() {
            if self.failed.contains_key(&self.runs[index].key) {
                self.activity_failed = true;
                continue;
            }
            first(&*app, self)?;
            if let Err(failed) = guarded(|| self.runs[index].engine.tick()) {
                self.activity_failed = true;
                app.record_failure("tick of another Codex home", &failed);
            }
        }
        Ok(())
    }

    /// A person's request to read usage for a recovery of a home no engine of this watcher looks at (its lock is another
    /// watcher's, its folder cannot be read): taken and said not checked, once every home watched has had its look.
    pub fn requests_left(&self, store: &Store, now: f64) -> Res<()> {
        for (key, token) in &store.usage_snapshot()? {
            let Some(key) = key.as_str() else {
                continue;
            };
            let id = car_machine::domain::newtypes::InterruptionId::new(key.into());
            let Some(row) = store.record(&id)? else {
                continue; // no recovery of any home: the default engine takes it
            };
            let home = match row.field("home_key") {
                Value::Str(home) => home.as_str().unwrap_or_default(),
                _ => "",
            };
            let ours = home.is_empty() || self.own.iter().any(|key| key == home);
            if !ours && self.runs.iter().all(|run| run.key != home) {
                store.usage_left(key, token, now, Some("held"))?;
            }
        }
        Ok(())
    }

    pub fn watch_needed(&mut self) -> Res<bool> {
        for run in &mut self.runs {
            if run.engine.watch_needed()? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn watch(&mut self, app: &mut dyn HomesApp) {
        for run in &mut self.runs {
            if let Err(failed) = guarded(|| run.engine.watch()) {
                app.record_failure("watch of another Codex home", &failed);
            }
        }
    }

    pub fn apply_policy(
        &mut self,
        values: &Value,
        managed: &car_policy::settings::managed::Managed,
    ) {
        for run in &mut self.runs {
            run.engine.apply_policy(values, managed);
        }
    }

    /// `heartbeat()`: what the heartbeat keeps of each home; None with the default alone.
    pub fn heartbeat(&self, app: &dyn HomesApp) -> Value {
        let entry = |key: &str, state: &str| {
            let mut map = Map::new();
            map.insert("key".into(), Value::from(key));
            map.insert("state".into(), Value::from(state));
            Value::Object(map)
        };
        let mut listed = vec![("".to_owned(), entry("", "watched"))];
        for (key, _) in Homes::configured(app) {
            let state = match self.runs.iter().find(|run| run.key == key) {
                None => find(&self.states, &key).copied().unwrap_or("unavailable"),
                Some(run) if run.retiring => "retiring",
                Some(_) if self.failed.contains_key(&key) => "unavailable",
                Some(run) if run.other_home => "other_home",
                Some(_) => "watched",
            };
            listed.push((key.clone(), entry(&key, state)));
        }
        for run in &self.runs {
            if run.retiring && listed.iter().all(|(key, _)| *key != run.key) {
                listed.push((run.key.clone(), entry(&run.key, "retiring")));
            }
        }
        if listed.len() > 1 {
            Value::Array(listed.into_iter().take(4).map(|(_, value)| value).collect())
        } else {
            Value::Null
        }
    }

    /// `close()`.
    pub fn close(&mut self, _app: &mut dyn HomesApp) {
        for run in &mut self.runs {
            run.close();
        }
        self.runs.clear();
    }
}

/// The default home and the other homes share one PC.
pub(crate) struct PowerActivity<'a> {
    pub default: &'a mut dyn crate::afterwork::Activity,
    pub homes: &'a mut Homes,
}

impl Homes {
    pub(crate) fn power_activity<'a>(
        &'a mut self,
        engine: Option<&'a mut Box<dyn TickEngine>>,
    ) -> Option<PowerActivity<'a>> {
        engine.map(|engine| PowerActivity {
            default: &mut **engine,
            homes: self,
        })
    }
}

impl crate::afterwork::Activity for PowerActivity<'_> {
    fn activity(&mut self, threads: &[String]) -> Res<Value> {
        use car_policy::settings::poweraction::judge_activity;
        let homes = &mut self.homes;
        if homes.activity_failed
            || !homes.lost.is_empty()
            || homes
                .states
                .iter()
                .any(|(_, state)| !matches!(*state, "watched" | "duplicate"))
            || homes
                .previous
                .iter()
                .map(|(key, _)| key)
                .chain(homes.saved.keys())
                .any(|key| {
                    !homes.runs.iter().any(|run| run.key == *key)
                        && find(&homes.states, key) != Some(&"duplicate")
                })
        {
            return Ok(Value::Null);
        }
        let default = self.default.activity(threads)?;
        if judge_activity(&default).is_none() {
            for run in &mut homes.runs {
                if !run.lock.borrow().held() {
                    return Ok(Value::Null);
                }
                let found = run.engine.activity(threads)?;
                if judge_activity(&found).is_some() {
                    return Ok(found);
                }
            }
        }
        Ok(default)
    }

    fn follow_option(&self) -> Option<Value> {
        self.default.follow_option()
    }
}

#[cfg(test)]
mod power_tests {
    use super::*;
    use crate::afterwork::Activity;

    struct Idle;
    impl Activity for Idle {
        fn activity(&mut self, _: &[String]) -> Res<Value> {
            Ok(Value::Object(Map::from([
                ("history".into(), true.into()),
                ("running".into(), 0.into()),
                ("queued".into(), 0.into()),
            ])))
        }
        fn follow_option(&self) -> Option<Value> {
            None
        }
    }

    #[test]
    fn an_unreadable_extra_home_cannot_be_counted_as_idle() {
        let mut homes = Homes::new();
        homes.states.push(("other".into(), "unavailable"));
        assert_unknown(&mut homes);
    }

    #[test]
    fn a_retiring_home_waiting_for_its_lock_cannot_be_counted_as_idle() {
        let mut homes = Homes::new();
        homes.saved.keep(&"a".repeat(64), "D:/test");
        assert_unknown(&mut homes);
    }

    fn assert_unknown(homes: &mut Homes) {
        let mut every = PowerActivity {
            default: &mut Idle,
            homes,
        };
        let found = every.activity(&[]).unwrap();
        assert_eq!(
            car_policy::settings::poweraction::judge_activity(&found),
            Some("codex_unknown")
        );
    }
}

mod refresh;
mod retiring;
