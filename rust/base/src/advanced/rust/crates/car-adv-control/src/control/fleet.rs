//! `control/fleet.py` (seat S7.3a): See your other PCs, on the Dashboard (fleet_view, v0.6.22) - `advanced-fleet` reads
//! what the watcher's last pass kept (never the synced folder itself), `advanced-fleet-save` keeps the alias and the
//! folder chosen, each checked, looking at the folder on a thread of its own waited on a few seconds at most
//! ([`bounded`], `engine/fleet.py`'s, which S7.2e2 left for this card).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use car_machine::json::{Str, Value};

use super::context::Context;
use super::kit::{field, int, object, text};
use super::resets::{Result, call, generation, refused_here, stale, standing};
use crate::vocabulary::{ArmingState, OptionKey, Refusal, WordingKey};

pub mod peers;
use peers::{HELD, LATE, OK, UNSET, alias_valid, casefold};

pub const CAPABILITY: &str = "fleet_view";
/// The fleet's calls on this PC's files, the engine's (`runtime.fleet()`).
pub trait Files: Send + Sync {
    /// The homes a synced folder may not be inside of.
    fn guarded(&self, paths: &car_config::Paths) -> Vec<String>;
    /// `fleet.folder_problem(folder, guarded)`: why the folder cannot be used, or None.
    fn folder_problem(&self, folder: &Value, guarded: &[String]) -> Option<&'static str>;
    /// `fleet.read_seen(paths)`: what the last pass kept, or None.
    fn read_seen(&self, paths: &car_config::Paths) -> Option<Value>;
    fn forget_seen(&self, paths: &car_config::Paths);
    fn remove_old_name(&self, folder: &str, alias: &str, proof: &Value) -> bool;
}

/// `fleet.BOUND`: how long the save waits for the folder, in seconds.
pub const BOUND: f64 = 5.0;

/// How an access is started: the product's is a thread of its own named `car-fleet-access`.
pub type AccessSpawn = Rc<dyn Fn(Box<dyn FnOnce() + Send>) -> std::io::Result<JoinHandle<()>>>;

// Seat proxy5k (test seams; the product sets neither): the bound a test patched (`fleet.BOUND`, read where `bounded`
// is called, as the reference reads its module's global) and how an access is started (the advanced proxy's starts
// the access with the test's file calls asked on a thread of the test's own), for the calls `body` makes on this thread.
thread_local! {
    static BOUND_SET: RefCell<Option<f64>> = const { RefCell::new(None) };
    static SPAWN_SET: RefCell<Option<AccessSpawn>> = const { RefCell::new(None) };
}

/// `body` with `bound` as `fleet.BOUND` and `spawn` as the access's start, for this thread (a harness's).
pub fn with_access<R>(
    bound: Option<f64>,
    spawn: Option<AccessSpawn>,
    body: impl FnOnce() -> R,
) -> R {
    struct Back(Option<f64>, Option<AccessSpawn>);
    impl Drop for Back {
        fn drop(&mut self) {
            let (bound, spawn) = (self.0.take(), self.1.take());
            BOUND_SET.with(|held| *held.borrow_mut() = bound);
            SPAWN_SET.with(|held| *held.borrow_mut() = spawn);
        }
    }
    let _back = Back(
        BOUND_SET.with(|held| std::mem::replace(&mut *held.borrow_mut(), bound)),
        SPAWN_SET.with(|held| std::mem::replace(&mut *held.borrow_mut(), spawn)),
    );
    body()
}

fn spawn_access(run: Box<dyn FnOnce() + Send>) -> std::io::Result<JoinHandle<()>> {
    match SPAWN_SET.with(|held| held.borrow().clone()) {
        Some(spawn) => spawn(run),
        // on the deep stack, as every product thread that can hold a parsed document (Integration 14's portfixb)
        None => car_machine::stack::try_spawn_deep("car-fleet-access", run),
    }
}

/// The access before this one, while it may still run.
fn access() -> &'static Mutex<Option<JoinHandle<()>>> {
    static ACCESS: OnceLock<Mutex<Option<JoinHandle<()>>>> = OnceLock::new();
    ACCESS.get_or_init(|| Mutex::new(None))
}

/// `bounded(call, bound=None)`: call()'s answer from a thread of its own waited on `bound` seconds at most; Err (the
/// reference's TimeoutError) where it did not answer in time, or where the access before it is still held past the same
/// bound - at most one is in flight.
#[allow(clippy::result_unit_err)] // the reference raises; what it raises is not read
pub fn bounded<T: Send + 'static>(
    call: impl FnOnce() -> T + Send + 'static,
    bound: Option<f64>,
) -> std::result::Result<T, ()> {
    let bound = bound
        .or_else(|| BOUND_SET.with(|held| *held.borrow()))
        .unwrap_or(BOUND);
    let deadline = Instant::now() + Duration::from_secs_f64(bound.max(0.0));
    let (send, receive) = mpsc::channel();
    let mut call = Some(call);
    loop {
        let mut held = access().lock().unwrap_or_else(PoisonError::into_inner);
        let free = held.as_ref().is_none_or(JoinHandle::is_finished);
        if free {
            let call = call.take().expect("started once");
            let send = send.clone();
            let worker = spawn_access(Box::new(move || {
                let _ = send.send(call());
            }))
            .map_err(|_| ())?;
            *held = Some(worker);
            break;
        }
        drop(held);
        if Instant::now() >= deadline {
            return Err(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let left = deadline.saturating_duration_since(Instant::now());
    receive.recv_timeout(left).map_err(|_| ())
}

fn wording(words: &Value, key: WordingKey) -> Value {
    field(words, key.as_str())
}

/// `view(runtime, now=None)`: advanced-fleet.
pub fn view(runtime: &dyn Context) -> Result<Value> {
    view_at(runtime, None)
}

/// `view(runtime, now=now)`: advanced-fleet at the time a caller names (the runtime's clock where it names none).
pub fn view_at(runtime: &dyn Context, now: Option<f64>) -> Result<Value> {
    let read = || -> Result<(ArmingState, Value, Value)> {
        let state = runtime.states(true, &[]).state_of(CAPABILITY);
        let words = call(runtime, "wordings", &[text(CAPABILITY)], &[])?;
        Ok((state, words, generation(runtime)?))
    };
    let Ok((state, words, generation)) = read() else {
        return Ok(refused_here(Refusal::StateUnavailable, runtime));
    };
    let (alias, folder) = (
        wording(&words, WordingKey::FleetAlias),
        wording(&words, WordingKey::FleetFolder),
    );
    let mut found = object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("state", text(state.as_str())),
        ("alias", alias.clone()),
        ("folder", folder.clone()),
        ("stand", text(UNSET)),
        ("peers", Value::Array(Vec::new())),
        ("ignored", int(0)),
        ("generation", generation),
    ])
    .into_object()
    .unwrap_or_else(|_| unreachable!("an object"));
    if state != ArmingState::Armed || !alias_valid(&alias) || !car_machine::pyval::truthy(&folder) {
        return Ok(Value::Object(found));
    }
    let now = now.unwrap_or_else(|| runtime.now());
    let stamp = call(
        runtime,
        "stamped",
        &[text(CAPABILITY), text(OptionKey::FleetWaiting.as_str())],
        &[],
    )?;
    let waiting = peers::waiting_word(&stamp);
    let seen = runtime
        .fleet()
        .read_seen(runtime.paths())
        .unwrap_or_else(|| {
            object(vec![
                ("ignored", int(0)),
                ("held", int(0)),
                ("peers", Value::Array(Vec::new())),
            ])
        });
    let stand = waiting.unwrap_or(if car_machine::pyval::truthy(&field(&seen, "held")) {
        HELD
    } else {
        OK
    });
    let mine = casefold(&crate::state::py::py_str(&alias));
    let peers: Vec<Value> = match &field(&seen, "peers") {
        Value::Array(items) => items
            .iter()
            .filter(|each| casefold(&crate::state::py::py_str(&field(each, "alias"))) != mine)
            .map(|each| peers::shown(each, now))
            .collect(),
        _ => Vec::new(),
    };
    found.insert(Str::new("stand"), text(stand));
    found.insert(Str::new("ignored"), field(&seen, "ignored"));
    found.insert(Str::new("peers"), Value::Array(peers));
    Ok(Value::Object(found))
}

/// `save(runtime, alias, folder, generation)`: advanced-fleet-save.
pub fn save(runtime: &dyn Context, alias: &Value, folder: &Value, asked: &Value) -> Result<Value> {
    if stale(runtime, asked) {
        return Ok(refused_here(Refusal::StaleGeneration, runtime));
    }
    if !standing(runtime, CAPABILITY) {
        return Ok(refused_here(Refusal::NotOn, runtime));
    }
    let problem = if !alias_valid(alias) {
        Some("alias")
    } else {
        let guarded = runtime.fleet().guarded(runtime.paths());
        let (chosen, files) = (folder.clone(), runtime.fleet());
        bounded(move || files.folder_problem(&chosen, &guarded), None).unwrap_or(Some(LATE))
    };
    if let Some(problem) = problem {
        let mut found = refused_here(Refusal::WordingInvalid, runtime)
            .into_object()
            .unwrap_or_else(|_| unreachable!("an object"));
        found.insert(Str::new("problem"), text(problem));
        return Ok(Value::Object(found));
    }
    let wrote = (|| -> Result<(Value, Value, Value)> {
        let words = call(runtime, "wordings", &[text(CAPABILITY)], &[])?;
        let (was_alias, was_folder) = (
            wording(&words, WordingKey::FleetAlias),
            wording(&words, WordingKey::FleetFolder),
        );
        // What this PC wrote last, and when its last pass began: the file a pass wrote before the watcher took up what
        // it came to is known by the second.
        let mut proof = Vec::new();
        for key in [OptionKey::FleetWroteAt, OptionKey::LastFleetWrite] {
            proof.push(
                runtime
                    .state()
                    .stamped(&text(CAPABILITY), &text(key.as_str()))?,
            );
        }
        let proof = Value::Array(proof);
        runtime.faulted("set_wording")?;
        runtime.state().save_fleet(alias, folder, asked)?;
        if !car_machine::pyval::eq(&was_folder, folder) {
            runtime.fleet().forget_seen(runtime.paths());
        }
        Ok((was_alias, was_folder, proof))
    })();
    let (was_alias, was_folder, proof) = match wrote {
        Ok(found) => found,
        Err(error) if error.is_state() => {
            return Ok(refused_here(super::kit::unwritten(&error), runtime));
        }
        Err(error) => return Err(error),
    };
    if car_machine::pyval::truthy(&was_alias)
        && !car_machine::pyval::eq(&was_alias, alias)
        && car_machine::pyval::eq(&was_folder, folder)
        && alias_valid(&was_alias)
    {
        let (folder, old) = (
            crate::state::py::py_str(folder),
            crate::state::py::py_str(&was_alias),
        );
        let files = runtime.fleet();
        let _ = bounded(move || files.remove_old_name(&folder, &old, &proof), None);
    }
    view(runtime)
}
