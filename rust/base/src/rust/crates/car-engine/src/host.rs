//! The engine as car-scheduler's watch sees it (`ReconcileMixin`'s `self`): each method is the engine's own.

use std::sync::{Arc, Mutex};

use car_machine::domain::{newtypes::HomeKey, record::Record, states::RecordState};
use car_machine::json::{Map, Value};
use car_machine::lax::Fault;
use car_machine::pyval::Py;
use car_scheduler::Host;

use crate::py::s;
use crate::{Engine, Row};

impl Host for Engine {
    fn clock(&self) -> f64 {
        self.now()
    }
    fn watch_store(&self) -> &dyn car_scheduler::Store {
        self.store.as_ref()
    }
    fn watch_source(&self) -> &dyn car_scheduler::Source {
        self.source.as_ref()
    }
    fn delete_queue(&self, thread_id: &str, queue_id: &str) -> Py<Value> {
        if self.source.queue_read_only() {
            return Ok(Value::Bool(false));
        }
        self.backend.delete_queue(thread_id, queue_id)
    }
    fn option(&self, name: &str) -> f64 {
        self.options.number(name)
    }
    fn dispatch_lock(&self) -> Option<Arc<Mutex<()>>> {
        self.dispatch_lock.clone()
    }
    fn watch_failures(&mut self) -> Option<&mut std::collections::HashSet<String>> {
        Some(&mut self.watch_failures)
    }
    fn ordinary_only(&self, row: &Row) -> bool {
        !self.outages.is_empty()
            && self.outages.get(&Self::key_of(row)).is_some_and(|start| {
                if start.get() == f64::NEG_INFINITY {
                    return true;
                }
                if self.awake_now() - start.get() < 900. {
                    return false;
                }
                // Stop sampling time as well, even when another home needs fast checks.
                start.set(f64::NEG_INFINITY);
                true
            })
    }
    fn evidence(&mut self, row: &Row, failed: bool) {
        let visible = std::mem::take(&mut self.saw_item);
        if failed && !visible {
            if self.outages.len() < crate::resend::REMEMBERED {
                let key = Self::key_of(row);
                if !self.outages.contains_key(&key) {
                    let now = self.awake_now();
                    self.outages.insert(key, std::cell::Cell::new(now));
                }
            }
        } else if !self.outages.is_empty() {
            self.outages.remove(&Self::key_of(row));
        }
    }
    fn retain_outages(&mut self, rows: &[Record]) {
        self.saw_item = false;
        if !self.outages.is_empty() || !self.own_sends.is_empty() {
            // Bound this scratch set by the two capped maps, even on a large backlog.
            let keys: std::collections::HashSet<_> = rows
                .iter()
                .map(|r| Self::key_of(r.to_row()))
                .filter(|key| self.outages.contains_key(key) || self.own_sends.contains_key(key))
                .collect();
            self.outages.retain(|key, _| keys.contains(key));
            // Parked non-launches are deliberately absent from the watch.
            self.own_sends.retain(|key, sent| {
                keys.contains(key) || (sent.reserved.is_some() && self.refunds.contains_key(key))
            });
        }
    }
    fn watch_offset(&mut self) -> &mut u64 {
        &mut self.watch_offset
    }
    fn records(&self, states: &[&str]) -> Py<Vec<Row>> {
        Engine::records(self, states)
    }
    fn records_with(&self, states: &[RecordState]) -> Result<Vec<Record>, Fault> {
        // The scenario proxy may change homes after constructing the engine.
        let changed;
        let home = if self.home.as_text().as_str() == Some(self.home_key.as_str()) {
            &self.home
        } else {
            changed = HomeKey::new(self.home_key.as_str().into());
            &changed
        };
        let mut rows = if states.contains(&RecordState::SubmissionUnknown) {
            self.store.followed_records(states, Some(home), &|| {
                (self.now(), self.option("unknown_reconcile_window_seconds"))
            })
        } else {
            self.store.records_with(states, Some(home))
        }?;
        // Never let a failed write turn a known non-launch into an unknown one.
        if !self.refunds.is_empty() {
            rows.retain(|row| {
                row.state().typed() != Some(&RecordState::Submitting)
                    || self
                        .refunds
                        .get(&Engine::key_of(row.to_row()))
                        .is_none_or(|r| {
                            crate::py::get(&r.claim, "submitted_at") != row.field("submitted_at")
                        })
            });
        }
        Ok(rows)
    }
    fn proof(&self, row: &Row) -> String {
        Engine::proof(self, row)
    }
    fn transition(
        &mut self,
        row: &Row,
        state: &str,
        reason: Option<&str>,
        delay: Option<f64>,
        event: Option<&str>,
        extra: Row,
    ) -> Py<()> {
        Engine::transition(self, row, state, reason, delay, event, extra)
    }
    fn moved(&mut self, row: &Row, state: &str) {
        Engine::moved(self, row, state)
    }
    fn log_reconciliation(&mut self, thread: &str, code: &str) -> bool {
        if let Some(log) = &self.reconciliation_log {
            return log(thread, code);
        }
        self.log(Some(thread), code, Value::Null);
        true
    }
    fn log(&mut self, thread_id: Option<&str>, event: &str, detail: Value) {
        Engine::log(self, thread_id, event, detail)
    }
    fn announce(&mut self, event: &str, row: &Row, detail: Row) {
        Engine::announce(self, event, row, detail)
    }
    fn sighted(&mut self, interruption_id: &str) {
        self.saw_item = true;
        Engine::sighted(self, interruption_id)
    }
    fn untraced(&mut self, interruption_id: &str) {
        self.no_trace.pop(interruption_id);
    }
    fn traceless(&mut self, row: &Row, now: f64) {
        Engine::traceless(self, row, now)
    }
    fn persons_turns(&mut self, thread_id: &str, turns: Vec<Map>) -> Vec<Map> {
        Engine::persons_turns(self, thread_id, turns)
    }
    fn foreign(&mut self, row: &Row, turn: &Map) -> bool {
        Engine::foreign(self, row, turn)
    }
    fn valid_interruption(&mut self, row: &Row) -> Py<bool> {
        Engine::valid_interruption(self, row)
    }
    fn superseded(&mut self, row: &Row) -> Result<bool, Fault> {
        // A missing turn during a rebuild is a wait, just as it is before a claim.
        Ok(self
            .unsendable(row)
            .map_err(Fault::from_class)?
            .is_some_and(|(_, _, delay)| delay == 0.0))
    }
    fn loaded(&mut self, thread_id: &str) -> Py<Value> {
        Engine::loaded(self, thread_id)
    }
    fn for_open(&self, row: &Row) -> Py<bool> {
        Engine::for_open(row)
    }
    fn to_session(&self, row: &Row) -> bool {
        Engine::to_session(row)
    }
    fn open_reason(&mut self, row: &Row, loaded: &Value, now: f64) -> Py<Option<String>> {
        Engine::open_reason(self, row, loaded, now)
    }
    fn session_reason(&self, row: &Row, loaded: &Value, now: f64) -> Option<String> {
        Engine::session_reason(self, row, loaded, now)
    }
    fn projection_fresh(&mut self, thread_id: &str) -> Option<bool> {
        Engine::projection_fresh(self, thread_id)
    }
    fn projection_now(&mut self, thread_id: &str) -> Option<bool> {
        Engine::projection_now(self, thread_id)
    }
    fn fresh_throughout(&mut self, thread_id: &str, since: f64) -> bool {
        Engine::fresh_throughout(self, thread_id, since)
    }
    fn observing(&self, settings: &Row) -> bool {
        Engine::observing(self, settings)
    }
    fn waiting_state(&self, row: &Row) -> Py<String> {
        Engine::waiting_state(self, row)
    }
    fn for_open_rests(&mut self, row: &Row) -> Py<bool> {
        Engine::for_open_rests(self, row)
    }
    /// v0.6.27 beta (P23): `plug.verify(row)` - NOT_CONFIRMED is `channel_not_taken`; NULL is never asked.
    fn channel_reason(&self, row: &Row, now: f64) -> Py<Option<String>> {
        Ok(car_scheduler::watch::channel_reason_of(
            &self.plug, row, now,
        ))
    }
}

impl Engine {
    fn awake_now(&self) -> f64 {
        self.awake
            .and_then(|clock| clock())
            .unwrap_or_else(|| (self.monotonic)())
    }
    pub fn between_polls(&mut self) -> Result<(), Fault> {
        self.bind_home()?;
        self.retry_refunds();
        car_scheduler::watch::pass(self, true)
    }
    pub(crate) fn bind_home(&mut self) -> Result<(), Fault> {
        if self.bound_home.as_ref().is_none_or(|(home, default)| {
            home != &self.home_key || default != &self.default_home_key
        }) {
            self.store
                .bind_home(&self.home_key, &self.default_home_key)?;
            self.bound_home = Some((self.home_key.clone(), self.default_home_key.clone()));
        }
        Ok(())
    }

    /// `watch_needed()` (engine/reconcile.py): whether anything may be sitting in Codex's queue right now.
    pub fn watch_needed(&self) -> Py<bool> {
        car_scheduler::watch::watch_needed(self)
    }

    /// `watch()` (engine/reconcile.py): one pass over everything that may be in Codex's queue.
    pub fn watch(&mut self) -> Py<()> {
        self.bind_home().map_err(|error| error.class())?;
        self.retry_refunds();
        car_scheduler::watch::watch(self)
    }

    /// The interruption id of a record, for the callers that name one.
    pub fn key_of(row: &Row) -> String {
        s(row, "interruption_id")
    }
}
