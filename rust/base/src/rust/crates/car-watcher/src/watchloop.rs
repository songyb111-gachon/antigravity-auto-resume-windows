//! What the watcher does every few seconds, and how long it waits before doing it again.
//!
//! D15: the span each `try:` of the reference covers is also where a panic is caught (`fail::guarded`), so a panic
//! in one tick costs that tick and nothing more; the newer-version errors stay typed (`Fault::is_newer`).

use std::collections::BTreeMap;

use car_engine::impossible;
use car_machine::json::{Map, Value};
use std::rc::Rc;

use car_store::Store;

use crate::afterwork::AfterWork;
use crate::fail::{Fault, Res, guarded};
use crate::health::Health;
use crate::homes::{Homes, HomesApp};
use crate::waking::Waking;

pub(crate) mod all_wait;
mod selfcheck;
use selfcheck::*;

pub mod log;
pub const EXIT_OK: i32 = 0;
pub const EXIT_ERROR: i32 = 1;
pub const EXIT_BUSY: i32 = 3;
/// The state was written by a newer version of this tool; the launcher re-reads the installation once.
pub const EXIT_SCHEMA_NEWER: i32 = 4;
/// v0.6.11: the memory guard stopped the watcher, between two ticks.
pub const EXIT_MEMORY_GUARD: i32 = 5;

/// Long enough that a status probe, which holds the single-instance mutex for microseconds, has let go.
pub const MUTEX_RETRY_SECONDS: f64 = 0.25;
pub const MIN_POLL: i64 = 5;
pub const MAX_POLL: i64 = 3600;
pub const DEFAULT_POLL: i64 = 30;
/// While anything of ours may be sitting in Codex's queue, look this often.
pub const WATCH_SECONDS: f64 = 1.0;
/// However often Retry Now is pressed, at most one extra tick per this many seconds.
pub const WAKE_COALESCE_SECONDS: f64 = 5.0;
/// A store that cannot be opened is retried with a growing wait, up to this.
pub const OPEN_RETRY_MAX_SECONDS: f64 = 60.0;

/// `(app runs, {rule: held})`: one look of the recovery rules.
pub type RecoveryFacts = (Option<bool>, BTreeMap<&'static str, Option<bool>>);

/// What `_wait_for` saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fired {
    Stop,
    Wake,
    Timeout,
}

/// `AdapterError(word)`: a named object that could not be had, by its word (`mutex_busy`, `home_lock_busy`, ...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter(pub String);

/// The engine as the loop drives it (car-engine's `Engine` in the product, a script in a test).
pub use driver::TickEngine;
mod driver;
pub(crate) use driver::replace;

/// Engines and state that receive a policy reload.
pub struct Reload<'a> {
    pub engine: &'a mut dyn TickEngine,
    /// The loop's store, absent only on a harness engine built without state.
    pub store: Option<&'a Store>,
    pub homes: Option<&'a mut Homes>,
}

/// What `App` hands the loop: every call it makes of `self`.
pub trait World: crate::homes::HomesApp {
    /// `self.mutex(timeout=0.0).__enter__()`: whether the mutex was abandoned by the watcher before, or why not.
    fn enter_mutex(&mut self) -> Result<bool, Adapter>;
    fn exit_mutex(&mut self);
    fn enter_stop(&mut self) -> Result<(), Adapter>;
    fn exit_stop(&mut self);
    fn enter_wake(&mut self) -> Result<(), Adapter>;
    fn exit_wake(&mut self);
    fn enter_home_lock(&mut self) -> Result<(), Adapter>;
    fn exit_home_lock(&mut self);
    /// `_wait_for(stop, wake, seconds)`, with or without the wake event.
    fn wait_for(&mut self, wake: bool, seconds: f64) -> Fired;
    fn sleep(&mut self, seconds: f64);

    fn pid(&self) -> u32;
    fn session_id(&mut self) -> String;
    fn clock_text(&self, seconds: f64) -> String;
    fn version(&self) -> String;

    fn state_dir(&self) -> String;
    /// The edition's badge, for a plug that is not NULL (None for the standard edition, which writes no line).
    fn edition_badge(&self) -> Option<String>;
    /// O4: CAR_NO_POWER_ACTION is set for this watcher (car-platform `powerdown::turned_off`); a stand-in world says no.
    fn power_turned_off(&self) -> bool {
        false
    }

    /// `Store(state_dir, migrate=True, check=True)`, and the schema it was upgraded from.
    fn open_store(&mut self) -> Res<(Rc<Store>, Option<i64>)>;
    fn engine_moved(&mut self) -> bool;
    fn awake_seconds(&self) -> Option<f64> {
        None
    }
    fn failed_stamp(&self) -> Option<(u64, u128)> {
        None
    }
    fn refresh_waiting(&mut self, _store: &Store) {}
    fn engine(&mut self, store: &Rc<Store>) -> Res<Box<dyn TickEngine>>;
    fn compatibility_tick(&mut self);
    /// Adopt edits, update engines and persist Observe only and the administrator's pause.
    fn refresh_settings(&mut self, engine: Option<Reload<'_>>);
    fn refresh_built(&mut self, _reload: Reload<'_>) {}
    fn engine_state(&self) -> String;
    fn managed(&self) -> car_policy::settings::managed::Managed;
    fn personal_settings(&self) -> Value {
        self.values()
    }
    fn settings_good(&self) -> bool;
    fn failure_baseline(&mut self);
    /// `sweep_set_aside(self.paths, self.logger.info)`: `Err` is an exception the reference's sweep does not catch
    /// (`owns_home`'s RecursionError), which leaves `_loop`.
    fn sweep_set_aside(&mut self) -> Res<()>;
    /// What the process says of an exception that left `_loop` (the traceback, on stderr).
    fn uncaught(&mut self, _failed: &Fault) {}
    fn new_health(&mut self) -> Res<Health>;
    fn new_waking(&mut self) -> Option<Waking>;
    fn new_afterwork(&mut self) -> Res<AfterWork>;
    fn watcher_notice(&self, event: &str, detail: Map, last: bool) -> Res<()>;
    fn queue_warning(&self, event: &str, detail: Map) -> Res<bool> {
        self.watcher_notice(event, detail, false).map(|_| true)
    }
    /// The watcher's number line (`numbers`), written when it is due, between two ticks: the seconds until the next one,
    /// or None in a world that keeps none (every stand-in).
    fn numbers(&mut self) -> Option<f64> {
        None
    }
    fn start_tray(&mut self) -> bool;
    fn update_tray(&mut self, store: &Store, blocked: bool);
    fn edition_surface(&mut self, store: &Store);
    fn stop_tray(&mut self);
    fn os(&self) -> std::sync::Arc<dyn car_policy::settings::os::Os + Send + Sync>;
    fn log_clock(&self) -> &dyn car_config::logbook::Clock;

    /// None follows app presence. Some(None) means the product cannot tell yet.
    fn history_expected(&self) -> Option<Option<bool>> {
        None
    }
    /// `_app_runs()`: whether a process of the Codex app's package runs, or None.
    fn app_runs(&mut self) -> Option<bool>;
    /// `_recovery_facts(store, engine)`: (app runs, {rule: held}), from the backend and the Restart Manager.
    fn recovery_facts(&mut self, store: &Store, engine: &mut dyn TickEngine) -> Res<RecoveryFacts>;
    fn layout(&mut self) -> Res<Value>;
    fn unmatched(&self) -> Option<&'static str> {
        None
    }
    fn warning_memory(&mut self) -> Option<&mut crate::plugnotices::PlugNotices> {
        None
    }
    fn previous_check(&self) -> Option<Value> {
        None
    }
    fn update_attention(&mut self, store: &Store, blocked: bool, _wait: Value) {
        self.update_tray(store, blocked);
    }
    fn write_self_check(&mut self, written: &Value) -> Res<()>;
    fn how_it_ended(
        &self,
        status: Option<&Map>,
        sign_in: Option<&str>,
        booted_at: Option<f64>,
    ) -> (Value, Value) {
        car_control::status::how_it_ended(status, Some(false), sign_in, booted_at)
    }
}

pub struct Loop {
    build_retry: driver::Retry,
    refunds: car_engine::announce::Refunds,
    reading_kept: Option<Value>,
    judge: Option<impossible::Judge>,
    judged_at: f64,
    unknown_error: Value,
    labels: Labels,
    told_labels: Vec<String>,
    retry: selfcheck::Retry,
    pub self_check_written: Option<Value>,
    pub homes: Homes,
}

impl Default for Loop {
    fn default() -> Loop {
        Loop::new()
    }
}
impl Loop {
    pub fn new() -> Loop {
        Loop {
            build_retry: Default::default(),
            refunds: Default::default(),
            reading_kept: None,
            judge: None,
            judged_at: 0.0,
            unknown_error: Value::Null,
            labels: Labels::default(),
            told_labels: Vec::new(),
            retry: Default::default(),
            self_check_written: None,
            homes: Homes::new(),
        }
    }
}

/// `run(once=, poll=)`: busy is checked twice, a moment apart, before it is believed.
pub fn run(world: &mut dyn World, state: &mut Loop, once: bool, poll: Option<i64>) -> i32 {
    let pid = world.pid();
    let mut abandoned = false;
    for attempt in 0..2 {
        match world.enter_mutex() {
            Ok(was) => {
                abandoned = was;
                break;
            }
            Err(Adapter(word)) => {
                if word != "mutex_busy" {
                    world.info(&format!(
                        "single-instance mutex unavailable ({word}); refusing to run (pid {pid})"
                    ));
                    return EXIT_ERROR;
                }
                if attempt == 0 {
                    world.sleep(MUTEX_RETRY_SECONDS);
                    continue;
                }
                world.info(&format!(
                    "another watcher already holds the single-instance mutex; exiting (pid {pid})"
                ));
                return EXIT_BUSY;
            }
        }
    }
    let code = with_stop(world, state, abandoned, once, poll);
    world.exit_mutex();
    code
}

/// The stop event held (or the run refused for want of it), then the wake event and the Codex home's lock.
fn with_stop(
    world: &mut dyn World,
    state: &mut Loop,
    abandoned: bool,
    once: bool,
    poll: Option<i64>,
) -> i32 {
    let pid = world.pid();
    if let Err(Adapter(word)) = world.enter_stop() {
        // A stop event planted by a lower-integrity process would let that process stop the watcher at will.
        world.info(&format!(
            "stop event unavailable ({word}); refusing to run (pid {pid})"
        ));
        return EXIT_ERROR;
    }
    let code = with_wake(world, state, abandoned, once, poll);
    world.exit_stop();
    code
}

/// The wake event (only Retry Now loses its immediacy without it), then the Codex home's lock and the loop.
fn with_wake(
    world: &mut dyn World,
    state: &mut Loop,
    abandoned: bool,
    once: bool,
    poll: Option<i64>,
) -> i32 {
    let pid = world.pid();
    let wake = match world.enter_wake() {
        Ok(()) => true,
        Err(Adapter(word)) => {
            world.info(&format!(
                "wake event unavailable ({word}); Retry Now waits for the next poll"
            ));
            false
        }
    };
    let code = match world.enter_home_lock() {
        Err(Adapter(word)) => {
            world.info(&log::busy(&word, pid));
            EXIT_BUSY
        }
        Ok(()) => {
            let code = run_loop(world, state, abandoned, wake, once, poll);
            world.exit_home_lock();
            code
        }
    };
    if wake {
        world.exit_wake();
    }
    code
}

/// `_poll_interval(store, poll)`: a transient store read here must NOT end the watcher.
pub fn poll_interval(world: &mut dyn World, store: &Store, poll: Option<i64>) -> i64 {
    let interval = poll
        .filter(|poll| *poll != 0)
        .map_or_else(|| guarded(|| Ok(store.settings_facts()?.poll_seconds)), Ok)
        .unwrap_or_else(|failed| {
            world.record_failure("poll interval read", &failed);
            DEFAULT_POLL
        });
    interval.clamp(MIN_POLL, MAX_POLL)
}

/// `_open_for_watcher(stop)`: the watcher's store, upgraded under the mutex it holds, retried with backoff. A Store,
/// or an exit code.
fn open_for_watcher(world: &mut dyn World) -> Result<Rc<Store>, i32> {
    let mut delay: f64 = 1.0;
    loop {
        match guarded(|| world.open_store()) {
            Ok((store, migrated_from)) => {
                if let Some(from) = migrated_from {
                    world.info(&format!(
                        "state upgraded from schema {from} to {}",
                        car_store::SCHEMA_VERSION
                    ));
                }
                return Ok(store);
            }
            Err(Fault::Newer {
                kind: crate::fail::Newer::State,
                ..
            }) => {
                world.info("schema_newer_than_watcher; exiting so the installed version can start");
                return Err(EXIT_SCHEMA_NEWER);
            }
            Err(failed) => world.record_failure("opening state", &failed),
        }
        if world.wait_for(false, delay) == Fired::Stop {
            return Err(EXIT_OK);
        }
        delay = (delay * 2.0).min(OPEN_RETRY_MAX_SECONDS);
    }
}

/// `_heartbeat(...)`: the heartbeat reports health; it must never be the thing that fails.
#[allow(clippy::too_many_arguments)]
fn heartbeat(
    world: &mut dyn World,
    state: &mut Loop,
    store: &Store,
    session: &str,
    started: f64,
    ok: bool,
    engine: Option<&mut Box<dyn TickEngine>>,
    awake: Option<f64>,
    health: Option<&Health>,
) {
    let usage = new_reading(state, engine);
    let now = world.now();
    let beat = car_store::watcher::Beat {
        pid: i64::from(world.pid()),
        session_id: session.to_owned(),
        started_at: Value::Float(started),
        ok,
        engine_state: world.engine_state(),
        code_version: world.version(),
        usage,
        awake_since: awake.map_or(Value::Null, Value::Float),
        memory_peak: health
            .and_then(|health| health.peak)
            .map_or(Value::Null, Value::from),
        sign_in: health
            .and_then(|health| health.sign_in.clone())
            .map_or(Value::Null, Value::from),
        booted_at: health
            .and_then(|health| health.booted_at)
            .map_or(Value::Null, Value::Float),
        homes: state.homes.heartbeat(world),
    };
    let _ = guarded(|| Ok(store.heartbeat(now, &beat)?));
}

/// `_predecessor(store, health)`: one line for the watcher before this one where it ended without stopping, in this
/// sign-in of this start of Windows. A reading that fails costs the line.
fn predecessor(world: &mut dyn World, store: &Store, health: Option<&Health>) {
    let _ = guarded(|| {
        let status = store.watcher_status()?;
        let (ended, seen) = world.how_it_ended(
            status.as_ref(),
            health.and_then(|health| health.sign_in.as_deref()),
            health.and_then(|health| health.booted_at),
        );
        if car_machine::pyval::is(&ended, "unexpected") {
            let pid = status
                .as_ref()
                .and_then(|status| status.get("pid"))
                .map_or("None".to_owned(), car_machine::pytext::py_str);
            let seen =
                car_machine::pytext::to_float(&seen).map_err(|class| Fault::named(class, ""))?;
            world.info(&format!(
                "the watcher before this one (pid {pid}, last seen {}) ended without stopping, in this start of Windows",
                world.clock_text(seen)
            ));
        }
        Ok(())
    });
}

/// `_memory(health, guard=)`: True when the memory guard stops the watcher now - never for a single tick. A failure
/// here costs the look, never the watcher.
fn memory(world: &mut dyn World, health: Option<&mut Health>, guard: bool) -> bool {
    let Some(health) = health else {
        return false;
    };
    let values = world.values();
    let seen: &dyn World = world;
    let result = guarded(|| {
        health.look();
        if !guard {
            return Ok(false);
        }
        let log = |line: &str| seen.info(line);
        let notice =
            |event: &str, detail: Map, last: bool| seen.watcher_notice(event, detail, last);
        health.over(&values, &log, &notice)
    });
    match result {
        Ok(stop) => stop,
        Err(failed) => {
            seen.record_failure("memory guard", &failed);
            false
        }
    }
}

/// `_status(health, store, running=)`: the status file for other tools, while its setting is on.
fn status(world: &mut dyn World, health: Option<&mut Health>, store: &Store, running: bool) {
    let Some(health) = health else {
        return;
    };
    let values = world.values();
    let engine = world.engine_state();
    let os = world.os();
    let seen: &dyn World = world;
    let log = |line: &str| seen.info(line);
    let result = guarded(|| health.status(store, &values, running, &engine, &*os, &log));
    if let Err(failed) = result {
        seen.record_failure("status file", &failed);
    }
}

/// `_ended(health, store, end)`: that the watcher stops on purpose, and how, and the status file's last word.
fn ended(world: &mut dyn World, health: Option<&mut Health>, store: &Store, end: Option<&str>) {
    let (Some(health), Some(end)) = (health, end) else {
        return;
    };
    if let Err(failed) = guarded(|| health.ended(store, end)) {
        world.record_failure("recording how the watcher stopped", &failed);
    }
    status(world, Some(health), store, false);
}

/// `_keep_awake(waking, store, ok)`: since when this PC is kept awake, or None. A failure lets go.
fn keep_awake(
    world: &mut dyn World,
    waking: Option<&mut Waking>,
    store: &Store,
    ok: bool,
) -> Option<f64> {
    let waking = waking?;
    let values = world.values();
    let managed = world.managed();
    let seen: &dyn World = world;
    let log = |line: &str| seen.info(line);
    let result = guarded(|| {
        // Off (the default): `after` only lets go, so no settings row is read for it.
        let paused = car_policy::classify::power::keep_awake(&values) != "off"
            && (!store.settings_facts()?.enabled || managed.disable_auto_resume);
        waking.after(store, &values, ok, paused, &log)
    });
    match result {
        Ok(since) => since,
        Err(failed) => {
            seen.record_failure("keeping this PC awake", &failed);
            guarded(|| Ok(waking.let_go(&log))).unwrap_or(None)
        }
    }
}

/// Any failure checking the PC and all homes ends the countdown.
fn after_work(
    world: &mut dyn World,
    afterwork: Option<&mut AfterWork>,
    store: &Store,
    engine: Option<&mut Box<dyn TickEngine>>,
    homes: &mut Homes,
    ok: bool,
    waking: Option<&mut Waking>,
) {
    let Some(afterwork) = afterwork else {
        return;
    };
    let values = world.values();
    let managed = world.managed();
    let seen: &dyn World = world;
    let log = |line: &str| seen.info(line);
    let notice = |event: &str, detail: Map, last: bool| seen.watcher_notice(event, detail, last);
    let clock = LinesClock(seen.log_clock());
    let mut every = homes.power_activity(engine);
    let result = guarded(|| {
        afterwork.look(crate::afterwork::Look {
            store,
            engine: every
                .as_mut()
                .map(|all| all as &mut dyn crate::afterwork::Activity),
            ok,
            waking,
            settings: &values,
            managed: &managed,
            log: &log,
            notice: &notice,
            clock: &clock,
        })
    });
    if let Err(failed) = result {
        seen.record_failure("the power action", &failed);
        crate::fail::quietly(|| afterwork.halt(&log, &clock));
    }
}

/// The world's logbook clock, borrowed for one look.
struct LinesClock<'a>(&'a dyn car_config::logbook::Clock);

impl car_config::logbook::Clock for LinesClock<'_> {
    fn now(&self) -> f64 {
        self.0.now()
    }
    fn utc_offset(&self, seconds: i64) -> Option<i32> {
        self.0.utc_offset(seconds)
    }
}

/// `_new_reading(engine)`: the engine's last usage reading, the first time the heartbeat is handed it.
fn new_reading(
    state: &mut Loop,
    engine: Option<&mut Box<dyn TickEngine>>,
) -> Option<(Value, Value)> {
    let reading = match engine {
        Some(engine) => guarded(|| engine.last_usage()).ok().flatten(),
        None => None,
    }?;
    if state
        .reading_kept
        .as_ref()
        .is_some_and(|kept| car_machine::pyval::eq(kept, &reading.0))
    {
        return None;
    }
    state.reading_kept = Some(reading.0.clone());
    Some(reading)
}

mod wait;
use wait::between_ticks;

/// The tick's own body: what the reference's one `try:` covers.
fn tick_body(
    world: &mut dyn World,
    state: &mut Loop,
    store: &Rc<Store>,
    engine: &mut Option<Box<dyn TickEngine>>,
    last_enabled: &mut Option<bool>,
    mut waking: Option<&mut Waking>,
) -> Res<()> {
    if store.schema_version()? > car_store::SCHEMA_VERSION
        && store.readable_from()? > car_store::SCHEMA_VERSION
    {
        return Err(Fault::named("StateFromNewerVersion", "newer schema"));
    }
    let building = engine.is_none() || world.engine_moved();
    if building && let Err(error) = state.rebuild(world, store, engine) {
        if !error.is_newer() && world.settings_good() {
            state.neighbors(world, store, waking)?;
        }
        return Err(error);
    }
    let engine = engine.as_mut().expect("built above");
    let reload = Reload {
        engine: &mut **engine,
        store: Some(store),
        homes: Some(&mut state.homes),
    };
    if building {
        world.refresh_built(reload);
    } else {
        world.refresh_settings(Some(reload));
        world.compatibility_tick();
    }
    driver::enabled(world, store, last_enabled)?;
    driver::before(
        world,
        waking.as_deref_mut(),
        &mut **engine,
        &mut state.homes,
    )?;
    engine.tick()?;
    #[cfg(feature = "soak-probe")]
    crate::probe::after_tick(&engine.probe_sizes(), store);
    state.homes.look(world, store, &mut |world, homes| {
        driver::before(world, waking.as_deref_mut(), &mut **engine, homes)
    })
}

/// O4: the one line a watcher logs at its start while CAR_NO_POWER_ACTION is set (English, as every log line).
pub const POWER_TURNED_OFF_LINE: &str = "power action turned off: CAR_NO_POWER_ACTION is set for this watcher, so it never puts this PC to sleep, hibernates it or shuts it down";

/// `_loop(mutex, stop, wake, once=, poll=)`.
fn run_loop(
    world: &mut dyn World,
    state: &mut Loop,
    abandoned: bool,
    wake: bool,
    once: bool,
    poll: Option<i64>,
) -> i32 {
    let pid = world.pid();
    let state_dir = world.state_dir();
    world.info(&format!("watcher started (pid {pid}, state {state_dir})"));
    if let Some(badge) = world.edition_badge() {
        world.info(&format!("edition {badge}"));
    }
    if world.power_turned_off() {
        world.info(POWER_TURNED_OFF_LINE);
    }
    if abandoned {
        world.info(
            "previous watcher exited without releasing the mutex; reconciling before any send",
        );
    }
    let store = match open_for_watcher(world) {
        Ok(store) => store,
        Err(code) => return code,
    };
    let session = world.session_id();
    let started = world.now();
    let mut engine: Option<Box<dyn TickEngine>> = None;
    let mut last_enabled: Option<bool> = None;
    let mut exit_code = EXIT_OK;
    let mut end: Option<&'static str> = None;
    let mut health = match guarded(|| world.new_health()) {
        Ok(health) => Some(health),
        Err(failed) => {
            world.record_failure("the watcher's own health", &failed);
            None
        }
    };
    predecessor(world, &store, health.as_ref());
    if !once {
        world.failure_baseline();
        // Outside every `try` of `_loop`: an exception from the sweep ends the run (code 1, the locks released as
        // `run`'s `finally`s release them) with nothing after it done.
        if let Err(failed) = world.sweep_set_aside() {
            world.uncaught(&failed);
            return EXIT_ERROR;
        }
    }
    let icon = !once && world.start_tray();
    let mut waking = if once { None } else { world.new_waking() };
    let mut afterwork = if once {
        None
    } else {
        match guarded(|| world.new_afterwork()) {
            Ok(found) => Some(found),
            Err(failed) => {
                world.record_failure("the power action", &failed);
                None
            }
        }
    };
    state.homes = Homes::new();
    loop {
        let mut ok = false;
        let result = guarded(|| {
            crate::trip::wire("tick");
            tick_body(
                world,
                state,
                &store,
                &mut engine,
                &mut last_enabled,
                waking.as_mut(),
            )
        });
        crate::numbers::COUNTS.tick(result.is_ok());
        match result {
            Ok(()) => ok = true,
            Err(failed) if failed.is_newer() => {
                world.info("schema_newer_than_watcher; exiting so the installed version can start");
                exit_code = EXIT_SCHEMA_NEWER;
                break;
            }
            Err(failed @ Fault::Unreadable { .. }) => {
                if engine.is_some() {
                    world.record_failure("tick", &failed);
                }
            }
            Err(failed) if failed.is_store_refusal() => world.record_failure("tick", &failed),
            Err(failed) => world.record_failure(
                if engine.is_none() {
                    log::LOG_ADAPTER
                } else {
                    "tick"
                },
                &failed,
            ),
        }
        let awake = keep_awake(world, waking.as_mut(), &store, ok);
        after_work(
            world,
            afterwork.as_mut(),
            &store,
            engine.as_mut(),
            &mut state.homes,
            ok,
            waking.as_mut(),
        );
        let stopping = memory(world, health.as_mut(), !once);
        heartbeat(
            world,
            state,
            &store,
            &session,
            started,
            ok,
            engine.as_mut(),
            awake,
            health.as_ref(),
        );
        if !once {
            let power = afterwork.as_ref().is_some_and(AfterWork::counting);
            self_check(world, state, &store, engine.as_mut(), started, power);
        }
        status(world, health.as_mut(), &store, true);
        if !once {
            world.failure_baseline();
        }
        if icon {
            let blocked = state.blocked();
            world.update_attention(&store, blocked, all_wait::shown(state));
        } else {
            world.edition_surface(&store);
        }
        let last_tick = world.monotonic();
        if once {
            if engine.is_none() {
                exit_code = EXIT_ERROR;
            }
            end = Some("clean");
            break;
        }
        if stopping {
            end = Some("memory_guard");
            exit_code = EXIT_MEMORY_GUARD;
            break;
        }
        let mut interval = poll_interval(world, &store, poll) as f64;
        if let Some(afterwork) = &afterwork {
            interval = afterwork.cap(interval);
        }
        let fired = between_ticks(world, state, wake, engine.as_mut(), interval, last_tick);
        state.build_retry.wake = fired == Fired::Wake;
        if fired == Fired::Stop {
            world.info("stop requested; watcher exiting");
            end = Some("clean");
            break;
        }
    }
    {
        let seen: &dyn World = world;
        let log = |line: &str| seen.info(line);
        if let Some(afterwork) = afterwork.as_mut() {
            let clock = LinesClock(seen.log_clock());
            // A countdown simply ends: nothing is done.
            if let Err(failed) = guarded(|| {
                afterwork.stop(&log, &clock);
                Ok(())
            }) {
                seen.record_failure("the power action", &failed);
            }
        }
        if let Some(waking) = waking.as_mut() {
            // On the thread that made the request, which holds it.
            if let Err(failed) = guarded(|| {
                waking.stop(&log);
                Ok(())
            }) {
                seen.record_failure("letting this PC sleep", &failed);
            }
        }
    }
    if !once && end == Some("clean") {
        flush_receipts(world, state);
        state.stop_refunds(&mut engine, &store);
    }
    if icon {
        world.stop_tray();
    }
    state.homes.close(world);
    ended(world, health.as_mut(), &store, end);
    // `store.close()`: the engines hold the same store (`Rc`); theirs go with them, and the connection with the last.
    drop(engine);
    if let Ok(mut store) = Rc::try_unwrap(store) {
        store.close();
    }
    world.info("watcher stopped");
    exit_code
}
