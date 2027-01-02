//! car-engine's `Engine` as the loop drives it ([`TickEngine`]), and car-control's words for this time as the engine
//! reads them ([`car_engine::OnceWords`]).

use std::sync::Arc;

use car_engine::Engine;
use car_machine::json::{Map, Value};
use car_machine::pyval::Py;
use car_policy::settings::managed::Managed;

use crate::fail::{Fault, Res};
use crate::watchloop::TickEngine;

/// An exception the engine let out, by its class.
pub fn raised(class: &'static str) -> Fault {
    Fault::named(class, "")
}

fn py<T>(found: Py<T>) -> Res<T> {
    found.map_err(raised)
}

/// The engine of one Codex home, driven by the loop.
pub struct Driven(pub Engine);

impl Driven {
    /// Whether this engine holds a usage-limit record corroborated from `entry`'s unknown tag (NU6).
    fn corroborated(&self, entry: &Map) -> bool {
        let Ok(Some(keyed)) = self.0.keyed(Some(entry.clone())) else {
            return false;
        };
        let Some(Value::Str(key)) = keyed.get("interruption_id") else {
            return false;
        };
        key.as_str().is_some_and(|key| {
            matches!(self.0.store.get(key), Ok(Some(row)) if car_policy::classify::failures::is_corroborated(&row))
        })
    }
}

impl crate::waking::Sleeper for Driven {
    fn watch_stop(&mut self, pending: Box<dyn Fn(bool) -> bool>) {
        self.0.stop_pending = pending;
    }
    fn watch_wake(&mut self, pending: crate::waking::WakeCheck) {
        self.0.wake_pending = Box::new(move || pending());
    }
    fn after_sleep(&mut self, since: f64, slept: f64, woke: f64) -> Res<()> {
        py(self.0.after_sleep(since, slept, woke)).map(|_| ())
    }
    fn woken(&mut self) {
        self.0.woken();
    }
}

impl crate::afterwork::Activity for Driven {
    fn activity(&mut self, threads: &[String]) -> Res<Value> {
        Ok(Value::Object(self.0.activity(threads)))
    }
    fn follow_option(&self) -> Option<Value> {
        Some(Value::Float(
            self.0.options.unknown_reconcile_window_seconds,
        ))
    }
}

impl TickEngine for Driven {
    fn exchange_refunds(&mut self, held: &mut car_engine::announce::Refunds) {
        self.0.exchange_refunds(held);
    }
    fn tick(&mut self) -> Res<()> {
        py(self.0.tick())
    }
    fn handover(&mut self, row: Option<&Map>, until: std::time::Instant) -> bool {
        match row {
            Some(row) => car_scheduler::watch::handover(&mut self.0, row) == Ok(true),
            None => self.0.finish_records(until),
        }
    }
    fn watch_needed(&mut self) -> Res<bool> {
        py(self.0.watch_needed())
    }
    fn watch(&mut self) -> Res<()> {
        py(self.0.between_polls().map_err(|error| error.class()))
    }
    fn last_usage(&mut self) -> Res<Option<(Value, Value)>> {
        Ok(self
            .0
            .last_usage()
            .map(|(at, windows)| (Value::Float(at), Value::Array(windows))))
    }
    fn detection_failed(&self) -> Option<bool> {
        self.0.detection_failed
    }
    fn version_seen(&self) -> Value {
        self.0.backend.engine_version()
    }
    fn reset_grace(&self) -> f64 {
        self.0.options.reset_grace_seconds
    }
    fn handed_waits(&self) -> Map {
        self.0.handed_waits.clone()
    }
    fn apply_policy(&mut self, values: &Value, managed: &Managed) {
        self.0.apply_policy(values, Some(managed.clone()));
    }
    fn set_removal_pending(&mut self, pending: bool) {
        self.0.removal_pending = pending;
    }
    fn set_retiring(&mut self, retiring: bool) {
        self.0.retiring = retiring;
    }
    fn passed_over(&mut self, since: f64) -> Res<Vec<Value>> {
        // NU5 (v0.6.27 beta.2): the failed turns since `since` the history did not bring and why, the engine's own look
        // (`say_passed_over`'s), for the labels of Codex's this version does not know. b2fix: it comes back every minute
        // over the same day, so each failed turn's owner is looked up once in the watcher's run, not at every look.
        let mut read = py(self.0.source.passed_over_remembered(
            since,
            since,
            &std::collections::BTreeSet::new(),
        ))?;
        Ok(match read.get_mut("passed") {
            Some(Value::Array(rows)) => {
                for row in rows.iter_mut() {
                    if let Value::Object(m) = row
                        && m.contains_key("changed_history")
                        && !m
                            .get("category")
                            .and_then(car_machine::pyval::text)
                            .is_some_and(|c| self.0.recovers(c))
                    {
                        m.shift_remove("changed_history");
                    }
                }
                std::mem::take(rows)
            }
            _ => Vec::new(),
        })
    }
    #[cfg(feature = "soak-probe")]
    fn probe_sizes(&self) -> Vec<(&'static str, usize)> {
        self.0.probe_sizes()
    }
    fn latest_failures(&mut self, since: f64) -> Res<Vec<Value>> {
        let read = py(self.0.source.health_failures(since))?;
        // v0.6.27 beta (seat nu-a, NU6): a failure with an unknown tag the usage corroborated is recovered as a usage
        // limit, so the self-check's "Codex reported an error this version does not know ... It is not recovered"
        // leaves it out; every other failure is counted as v0.6.26 counted it.
        Ok(read
            .into_iter()
            .filter(|entry| entry.contains_key("native_code") || !self.corroborated(entry))
            .map(Value::Object)
            .collect())
    }
}

/// `oncewords.OnceWords.of(paths)`: car-control's file of words for this time, as the engine asks it.
pub struct Words {
    kept: car_control::oncewords::Kept,
    folder: std::cell::RefCell<String>,
    file: String,
    host: Arc<dyn car_control::host::Host>,
    /// When the tickets a watcher left behind were last looked for: the folder is read once a day, not at every look.
    swept: std::cell::Cell<Option<std::time::Instant>>,
}

impl Words {
    pub fn of(file: String, host: Arc<dyn car_control::host::Host>) -> Words {
        Words {
            kept: Default::default(),
            folder: Default::default(),
            file,
            host,
            swept: Default::default(),
        }
    }
    fn held(&self) -> car_control::oncewords::OnceWords<'_> {
        car_control::oncewords::OnceWords::of(&self.file, &*self.host)
            .with_kept(&self.kept)
            .in_home(&self.folder.borrow())
    }
}

impl car_engine::OnceWords for Words {
    fn ready(&self, key: &str, spent: bool) -> Py<bool> {
        self.held().ready(key, spent)
    }
    fn preparing(
        &self,
        key: &str,
        folder: &str,
        proven: &dyn Fn() -> Py<bool>,
    ) -> Py<Option<Value>> {
        folder.clone_into(&mut self.folder.borrow_mut());
        let held = self.held();
        held.recover_one(key);
        held.preparing(key, proven)
    }
    fn words(&self, interruption_id: &str) -> Py<Value> {
        let held = self.held();
        held.recover_one(interruption_id);
        Ok(held.words(interruption_id)?.map_or(Value::Null, Value::Str))
    }
    fn unchanged(&self, interruption_id: &str, seen: &Value) -> Py<Value> {
        let seen = match seen {
            Value::Str(text) => Some(text),
            _ => None,
        };
        Ok(self
            .held()
            .unchanged(interruption_id, seen)?
            .map_or(Value::Null, Value::Bool))
    }
    fn remove(&self, interruption_id: &str, words: &Value) -> Py<Value> {
        let Value::Str(seen) = words else {
            return Ok(Value::Bool(false));
        };
        Ok(Value::Bool(self.held().spend(interruption_id, seen)?))
    }
    fn forget(&self, interruption_id: &str) -> Py<()> {
        self.held().forget(interruption_id);
        Ok(())
    }
    fn restore(&self, interruption_id: &str, words: &Value) -> Py<()> {
        // Not written is an error: the engine keeps the words and asks again.
        let done = self.held().restore_spent(interruption_id, words)?;
        done.then_some(()).ok_or("OSError")
    }
    fn prune(&self, keep: &mut dyn FnMut(&str) -> Py<bool>) -> Py<()> {
        const DAY: std::time::Duration = std::time::Duration::from_secs(86400);
        if self.swept.get().is_none_or(|at| at.elapsed() > DAY) {
            self.swept.set(Some(std::time::Instant::now()));
            self.held().sweep(|key| keep(key).ok());
        }
        // `keep` raising ends the prune with its exception; the entries it already answered for stay as they were
        // only where the file is not written (car-control's prune takes an infallible `keep`: after the first
        // exception every entry is kept, and the exception is raised once the prune is done).
        let keep = std::cell::RefCell::new(keep);
        let failed: std::cell::Cell<Option<&'static str>> = std::cell::Cell::new(None);
        let pruned = self.held().prune(|key| {
            if failed.get().is_some() {
                return true;
            }
            match (keep.borrow_mut())(key) {
                Ok(kept) => kept,
                Err(class) => {
                    failed.set(Some(class));
                    true
                }
            }
        });
        failed.get().map_or(Ok(()), Err)?;
        pruned.map(|_| ())
    }
}
