//! The engine's and the scheduler's `Source`, answered from the boundary.
//!
//! `latest` decides what is still a stop: a row that names the stop goes on, anything else ends its record. So it answers
//! only what a look at the app has shown, and is an error in every other case.

use crate::join::{Join, UNREAD};
use crate::rows::{failed, failure, moved, or_null, recoverable, row};
use car_engine::seam::Row;
use car_machine::app::error::Answer;
use car_machine::app::evidence::{Activity, Check, Ownership, View};
use car_machine::app::ids::{ConversationId, Time};
use car_machine::app::traits::ActivityRequest;
use car_machine::json::{Map, Value};
use car_machine::pyval::Py;
use std::collections::BTreeSet;
use std::rc::Rc;

/// The reading half. Make it and [`crate::AppBackend`] of one and the same [`Join`].
pub struct AppSource(pub Rc<Join>);

impl car_scheduler::Source for AppSource {
    fn recorded_turns(&self, rows: &mut dyn Iterator<Item = &Map>) {
        let mut memory = self.0.memory.borrow_mut();
        for row in rows {
            memory.recorded(self.0.spec.product.id, row, self.0.rules.reusable_steps);
        }
    }

    fn queue_fingerprints(&self) -> bool {
        true
    }

    fn marker_rows(&self, thread_id: &str, marker: &str) -> Py<Vec<Map>> {
        self.0.delivered(thread_id, marker)
    }

    fn queued_rows(&self, thread_id: &str, marker: &str) -> Py<Vec<Map>> {
        self.0.queued(thread_id, marker)
    }

    fn queue_row(&self, thread_id: &str, queue_id: &str, marker: &str) -> Py<Map> {
        self.0.queue_item(thread_id, queue_id, marker)
    }

    fn later_turns(
        &self,
        thread_id: &str,
        after_ordinal: &Value,
        after_turn: Option<&str>,
        marker: &str,
    ) -> Py<Vec<Map>> {
        self.0
            .turns_after(thread_id, after_ordinal, after_turn, marker)
    }

    fn foreign_queued(&self, thread_id: &str, marker: &str) -> Py<i64> {
        self.0.foreign(thread_id, marker)
    }
}

/// Whether a look shows that the conversation stands somewhere else than at its stop. One thing known to be so is
/// enough. `None`: nothing says so, and nothing says that all is as it was.
fn stands(seen: &Check) -> Option<bool> {
    match seen.still_stopped() {
        Answer::Known(stands) => Some(stands),
        Answer::Unknown(_) => None,
    }
}

impl car_engine::Source for AppSource {
    fn delivery_may_be_in_transit(&self) -> bool {
        true
    }

    fn reusable_steps(&self) -> bool {
        self.0.rules.reusable_steps
    }

    fn latest(&self, thread_id: &str) -> Py<Option<Map>> {
        let (stop, seen) = self.0.look(thread_id)?;
        if seen.owner.holds(|owner| *owner == Ownership::Gone) {
            return Ok(None);
        }
        match stands(&seen) {
            None => Err(UNREAD),
            Some(true) => failed(thread_id, &stop).map(Some),
            Some(false) => {
                let other = match &seen.current {
                    Answer::Known(event) if *event != stop.anchor.event => Some(event.as_str()),
                    _ => None,
                };
                Ok(Some(moved(thread_id, other)))
            }
        }
    }

    fn gone(&self, thread_id: &str) -> Option<bool> {
        let (_, seen) = self.0.look(thread_id).ok()?;
        match seen.owner {
            Answer::Known(owner) => Some(owner == Ownership::Gone),
            // The stop is over wherever the conversation is, and `latest` says so.
            Answer::Unknown(_) => (stands(&seen) == Some(false)).then_some(false),
        }
    }

    fn progress(
        &self,
        thread_id: &str,
        after_ordinal: &Value,
        after_turn: Option<&str>,
    ) -> Py<Map> {
        self.0.moved_since(thread_id, after_ordinal, after_turn)
    }

    fn latest_failures(
        &self,
        since: f64,
        needs_you: &[&str],
        _admissible: bool,
        _shapes: bool,
    ) -> Py<Vec<Map>> {
        self.0.failures(since, needs_you)
    }

    fn health_failures(&self, since: f64) -> Py<Vec<Map>> {
        self.0.health_failures(since)
    }

    fn passed_over(&self, since: f64, _before: f64, _known: &BTreeSet<String>) -> Py<Map> {
        self.0.passed(since)
    }

    fn reset_hint(&self, thread_id: &str, turn_id: &str) -> Py<Map> {
        self.0.hint(thread_id, turn_id)
    }

    /// Nothing here says what the usage was when an unknown failure came, so no such failure is ever taken for a limit.
    fn failure_snapshot(&self, _thread_id: &str, _turn_id: &str) -> Py<Map> {
        Ok(row(vec![
            ("reset_at", Value::Null),
            ("limit_type", Value::from("unknown")),
            ("uncertain", Value::Bool(true)),
        ]))
    }

    fn began_by(&self, thread_id: &str, turn_id: &str, claimed: &[Row]) -> Py<Option<String>> {
        car_scheduler::Source::recorded_turns(self, &mut claimed.iter());
        self.0.began(thread_id, turn_id)
    }

    fn turn_markers(&self, thread_id: &str, turn_id: &str, markers: &[String]) -> Py<Vec<String>> {
        self.0.proofs_in(thread_id, turn_id, markers)
    }

    fn turn_progress(&self, thread_id: &str, turn_id: &str) -> Py<Option<bool>> {
        self.0.progress_of(thread_id, turn_id)
    }

    fn turn_observation(&self, thread_id: &str, turn_id: &str, marker: &str) -> Py<Map> {
        self.0.observed(thread_id, turn_id, marker)
    }

    fn marker_presence(&self, thread_id: &str, marker: &str) -> Py<Map> {
        self.0.presence(thread_id, marker)
    }

    /// A look at the newest state is current, whatever it shows. A settled view may lack the last half minute.
    fn projection(&self, thread_id: &str) -> Py<Map> {
        let (_, seen) = self.0.look(thread_id)?;
        Ok(row(vec![
            ("table", Value::Bool(true)),
            ("fresh", Value::Bool(seen.view == View::Newest)),
        ]))
    }

    fn project_key(&self, thread_id: &str) -> Py<Option<String>> {
        self.0.project(thread_id)
    }

    fn task_facts(&self, thread_id: &str, fingerprint: bool, tokens: bool) -> Py<Map> {
        let (_, seen) = self.0.look(thread_id)?;
        let print = match &seen.task.print {
            Answer::Known(print) if fingerprint => Value::from(print.as_str()),
            _ => Value::Null,
        };
        let count = match seen.task.context_tokens {
            Answer::Known(count) if tokens => i64::try_from(count).ok(),
            _ => None,
        };
        Ok(row(vec![("print", print), ("tokens", or_null(count))]))
    }

    fn stalled_turns(&self, since: f64, quiet_seconds: f64, now: f64) -> Py<Vec<Map>> {
        self.0.stalled(since, quiet_seconds, now)
    }

    /// Without the time Windows started, a count could take in what ended with it: nothing is told then.
    fn activity(&self, threads: &[String], _now: f64, booted: &Value) -> Py<Map> {
        let since_boot = match booted {
            Value::Float(at) => Time::new(*at),
            Value::Int(at) => at.as_i64().and_then(|at| Time::new(at as f64)),
            _ => None,
        };
        let mut own = Vec::with_capacity(threads.len());
        for thread in threads {
            if ConversationId::read(self.0.spec.product.id, thread).is_some() {
                own.push(self.0.conversation(thread)?);
            }
        }
        let request = ActivityRequest {
            scope: self.0.scope.clone(),
            since_boot: since_boot.ok_or(UNREAD)?,
            own,
        };
        let found: Activity = self.0.ask(|app| {
            let activity = app.activity.ok_or(UNREAD)?;
            activity.activity(&request).map_err(|_| UNREAD)
        })?;
        let count = |answer: Answer<u32>| match answer {
            Answer::Known(count) => Value::from(count),
            Answer::Unknown(_) => Value::Null,
        };
        let both = found.running.zip(found.pending).why_unknown().is_none();
        Ok(row(vec![
            (
                "history",
                if both { Value::Bool(true) } else { Value::Null },
            ),
            ("running", count(found.running)),
            ("queued", count(found.pending)),
        ]))
    }

    /// A question about Codex's own versions. The parts hold their version evidence in `Probe`, asked before every send.
    fn newer_than_engine(
        &self,
        _thread_id: &str,
        kinds: &BTreeSet<String>,
        _engine_version: &Value,
    ) -> Py<bool> {
        if kinds.is_empty() {
            Ok(false)
        } else {
            Err(UNREAD)
        }
    }

    fn taken(
        &self,
        thread_id: &str,
        kinds: &BTreeSet<String>,
        widened: &BTreeSet<String>,
    ) -> Py<bool> {
        self.0.takes(thread_id, kinds, widened)
    }

    fn set_kinds(&mut self, kinds: &BTreeSet<String>, widened: &BTreeSet<String>) {
        *self.0.kinds.borrow_mut() = kinds.union(widened).cloned().collect();
    }

    fn detect(&self, row: &Value) -> Py<Option<Map>> {
        failure(row, |category| recoverable(self.0.spec, category))
    }

    /// The advanced edition takes up kinds of Codex's failures by name. No other product's table has any of them.
    fn admissible(&self, _row: &Value) -> Py<Option<Map>> {
        Ok(None)
    }

    fn needing(&self, row: &Value, kinds: &[&str]) -> Py<Option<Map>> {
        failure(row, |category| kinds.contains(&category.as_str()))
    }
}
