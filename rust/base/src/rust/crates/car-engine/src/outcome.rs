//! Reading how a recovered turn ended, and what that costs the budgets (`engine/outcome.py`).
//!
//! Progress is the measure: a turn that ran and produced nothing is not a success, and a usage limit met again is a
//! wait rather than a failure.

use crate::RecordState;
use car_machine::domain::states::{BOOT_MARGIN, ended_by_boot, still_followed};
use car_machine::json::Value;
use car_machine::pyval::{self, Py};
use car_policy::classify::failures::USAGE_LIMIT;
use car_policy::plug::ReadFailed;

use crate::impossible::usage_reason;
use crate::py::{self, field, get, s, text, text_of, truthy};
use crate::{Engine, Row};

/// A Windows start this many seconds after the turn was seen starting ended it.
pub const CUT_OFF_BOOT_MARGIN: f64 = BOOT_MARGIN;

impl Engine {
    // A sole possible parent still supplies stops and budgets, even when the watch
    // cannot confirm a receipt. Multiple candidates must wait for better evidence.
    pub(crate) fn lineage(
        &mut self,
        thread_id: &str,
        turn_id: &str,
    ) -> Result<(Option<String>, bool), ReadFailed> {
        let claimed = self.claimed(thread_id).map_err(ReadFailed)?;
        // Where a stop is not named like the turn it ended, only the source can say that the turn was ours.
        if !claimed.is_empty()
            && let Some(turn) = self
                .source
                .began_by(thread_id, turn_id, &claimed)
                .map_err(ReadFailed)?
            && let Some(ours) = claimed
                .iter()
                .find(|row| text_of(row, "recovery_turn_id") == Some(&turn))
        {
            return Ok((Some(s(ours, "interruption_id")), true));
        }
        let candidates: Vec<Row> = claimed
            .into_iter()
            .filter(|row| matches!(get(row, "recovery_turn_id"), Value::Null))
            .collect();
        if candidates.is_empty() {
            return Ok((None, false));
        }
        // During a rebuild the failed turn can precede its user messages.
        // Check before reading markers so a catch-up cannot validate an earlier empty read.
        if self.projection_now(thread_id) != Some(true) {
            return Err(ReadFailed("SourceError"));
        }
        let proofs: Vec<String> = candidates.iter().map(|row| self.proof(row)).collect();
        let present = self
            .source
            .turn_markers(thread_id, turn_id, &proofs)
            .map_err(ReadFailed)?;
        let owners: Vec<_> = candidates
            .iter()
            .filter(|row| present.contains(&self.proof(row)))
            .collect();
        match owners.as_slice() {
            [] => Ok((None, false)),
            [one] => {
                let confirmed = !matches!(
                    text_of(one, "last_error"),
                    Some("ambiguous_receipt" | "duplicate_marker")
                );
                if confirmed && present.len() != 1 {
                    return Err(ReadFailed("SourceError"));
                }
                Ok((Some(s(one, "interruption_id")), confirmed))
            }
            _ => Err(ReadFailed("SourceError")),
        }
    }

    // A copied history can have the same thread and turn in two folders.
    // Only use a correlated parent from this engine's route. A local marker
    // still counts if another folder already claimed the turn id.
    pub(crate) fn local_parent(
        &self,
        thread: &str,
        turn: &str,
        owner: Option<&str>,
    ) -> Result<Option<Row>, ReadFailed> {
        let local = |row: &Row| text_of(row, "home_key").unwrap_or_default() == self.home_key;
        let parent = self
            .store
            .chain_parent(thread, turn, owner)
            .map_err(ReadFailed)?;
        if parent.as_ref().is_none_or(local) {
            return Ok(parent);
        }
        let Some(id) = owner else { return Ok(None) };
        Ok(self
            .store
            .get(id)
            .map_err(ReadFailed)?
            .filter(|row| local(row) && text_of(row, "thread_id") == Some(thread)))
    }

    // A failure can arrive between observe and collect. Give observe a chance
    // to record a person's handover before register inherits the counters.
    pub(crate) fn child_ready(
        &self,
        thread: &str,
        turn: &str,
        owner: Option<&str>,
        progress: Option<bool>,
    ) -> Py<bool> {
        let Some(parent) = self
            .local_parent(thread, turn, owner)
            .map_err(|err| err.0)?
        else {
            return Ok(true);
        };
        // A turn the watch has not tied to its record yet has not been observed either. The next watch does, or says
        // that it cannot: nothing is waited for then.
        // Nor of one it has let go of: an unknown send is looked for a day, and what turns up later is the failure's own.
        let untied = ["duplicate_marker", "ambiguous_receipt"];
        let followed = || {
            let row = Value::Object(parent.clone());
            let window = Value::Float(self.options.unknown_reconcile_window_seconds);
            still_followed(&row, &Value::Float(self.now()), &window).unwrap_or(true)
        };
        let state = crate::rec::state_of(&parent);
        let unobserved = match state {
            Some(RecordState::TurnStarted) => true,
            Some(
                RecordState::Submitting
                | RecordState::Queued
                | RecordState::SubmissionUnknown
                | RecordState::WithdrawnUnconfirmed,
            ) => {
                !text_of(&parent, "last_error").is_some_and(|why| untied.contains(&why))
                    && (state != Some(RecordState::SubmissionUnknown) || followed())
            }
            _ => false,
        };
        if progress.is_none() || unobserved {
            return Ok(false);
        }
        if state == Some(RecordState::SubmissionUnknown)
            && !truthy(get(&parent, "cancel_requested"))
            && !truthy(get(&parent, "user_joined"))
        {
            // No observe pass will settle this receipt. Keep the handover evidence
            // before registration, without claiming the send was confirmed.
            let seen = self
                .source
                .turn_observation(thread, turn, &self.proof(&parent))?;
            if !truthy(get(&seen, "found")) {
                return Ok(false);
            }
            if pyval::greater(get(&seen, "foreign_user_messages"), &Value::from(0))?
                && !matches!(get(&seen, "progress_before_foreign"), Value::Bool(true))
            {
                self.store.update(
                    &s(&parent, "interruption_id"),
                    &py::row(vec![("user_joined", Value::Bool(true))]),
                    Some(self.now()),
                    None,
                    0,
                )?;
            }
        }
        Ok(true)
    }

    // ----------------------------------------------------------- the outcome
    /// `observe(row)`: follow our own recovery turn to its end, reading that turn only.
    pub fn observe(&mut self, row: &Row) -> Py<()> {
        let now = self.now();
        let proof = self.proof(row);
        let seen = self
            .source
            .turn_observation(
                &s(row, "thread_id"),
                text_of(row, "recovery_turn_id").unwrap_or_default(),
                &proof,
            )
            .ok();
        let deadline = py::or_number(get(row, "turn_started_at"), now)?
            + self.options.unknown_reconcile_window_seconds;
        let status_of = |status: &Value| row_status(status);
        let Some(seen) = seen.filter(|seen| !seen.is_empty() && truthy(get(seen, "found"))) else {
            // Unreadable is unknown, never "no progress". It is retried until the deadline.
            if now >= deadline {
                self.transition(
                    row,
                    "outcome_unverified",
                    Some("outcome_deadline"),
                    None,
                    None,
                    Row::new(),
                )?;
            }
            return Ok(());
        };
        let status = get(&seen, "status").clone();
        let status_word = status_of(&status);
        let foreign = pyval::greater(get(&seen, "foreign_user_messages"), &Value::from(0))?;
        let with_status = |status: &Value| py::row(vec![("recovery_turn_status", status.clone())]);
        let state = crate::rec::state_of(row);
        if foreign && matches!(get(&seen, "progress_before_foreign"), Value::Bool(true)) {
            // Our continuation worked, then a person's message entered the turn: a recovery.
            if state == Some(RecordState::TurnStarted) {
                self.transition(
                    row,
                    "turn_completed",
                    None,
                    None,
                    None,
                    with_status(&status),
                )?;
            } else {
                self.transition(
                    row,
                    "recovered",
                    Some("progress_then_user_joined"),
                    None,
                    None,
                    with_status(&status),
                )?;
            }
        } else if foreign {
            // A person joined before the turn did anything: theirs, handed over at once.
            self.transition(
                row,
                "handed_over",
                Some("user_joined"),
                None,
                None,
                py::row(vec![
                    ("user_joined", Value::Bool(true)),
                    ("recovery_turn_status", status.clone()),
                ]),
            )?;
        } else if status_word == "other" {
            self.transition(
                row,
                "outcome_unverified",
                Some("unknown_turn_status"),
                None,
                None,
                py::row(vec![("recovery_turn_status", Value::from("other"))]),
            )?;
        } else if status_word == "inProgress" {
            if self.cut_off(row, &seen)? {
                // The row can never finish; judged as a failed turn is.
                if !truthy(get(&seen, "progress")) {
                    self.transition(
                        row,
                        "outcome_unverified",
                        Some("stale_turn_row"),
                        None,
                        None,
                        Row::new(),
                    )?;
                } else if state == Some(RecordState::TurnStarted) {
                    self.transition(
                        row,
                        "turn_completed",
                        None,
                        None,
                        None,
                        with_status(&status),
                    )?;
                } else {
                    self.transition(
                        row,
                        "recovered",
                        Some("progress_then_turn_cut_off"),
                        None,
                        None,
                        with_status(&status),
                    )?;
                }
            } else if now >= deadline {
                self.transition(
                    row,
                    "outcome_unverified",
                    Some("outcome_deadline"),
                    None,
                    None,
                    Row::new(),
                )?;
            } else if text_of(row, "recovery_turn_status") != Some("inProgress") {
                self.store.update(
                    &s(row, "interruption_id"),
                    &py::row(vec![("recovery_turn_status", Value::from("inProgress"))]),
                    Some(now),
                    None,
                    0,
                )?;
            }
        } else if state == Some(RecordState::TurnStarted) {
            self.transition(
                row,
                "turn_completed",
                None,
                None,
                None,
                with_status(&status),
            )?;
        } else {
            let completed = py::or(
                get(&seen, "completed_at"),
                py::or(get(row, "turn_started_at"), Value::Float(now)),
            );
            if now < py::num(&completed)? + self.options.settle_seconds {
                return Ok(());
            }
            let progress = truthy(get(&seen, "progress"));
            match status_word.as_str() {
                "completed" if progress => self.transition(
                    row,
                    "recovered",
                    Some("progress_observed"),
                    None,
                    None,
                    with_status(&status),
                )?,
                "completed" => self.transition(
                    row,
                    "completed_no_progress",
                    Some("no_progress_observed"),
                    None,
                    None,
                    with_status(&status),
                )?,
                // A recovery turn that ran and then failed is not a failed recovery (the next usage limit).
                "failed" if progress => self.transition(
                    row,
                    "recovered",
                    Some("progress_then_turn_failed"),
                    None,
                    None,
                    with_status(&status),
                )?,
                "failed" => self.transition(
                    row,
                    "recovery_turn_failed",
                    Some("turn_failed"),
                    None,
                    None,
                    with_status(&status),
                )?,
                "interrupted" => self.transition(
                    row,
                    "stopped_by_user",
                    Some("turn_interrupted"),
                    None,
                    None,
                    with_status(&status),
                )?,
                _ => {}
            }
        }
        Ok(())
    }

    /// `_cut_off(row, seen)`: whether a recovery turn whose row still says inProgress can no longer finish.
    fn cut_off(&self, row: &Row, seen: &Row) -> Py<bool> {
        let later = match seen.get("later_started") {
            Some(value) => value.clone(),
            None => get(seen, "later_terminal").clone(),
        };
        if truthy(&later) {
            return Ok(true);
        }
        let started = get(row, "turn_started_at");
        if !truthy(started) {
            return Ok(false);
        }
        let Ok(status) = self.store.watcher_status() else {
            return Ok(false);
        };
        let booted = status.map_or(Value::Null, |status| get(&status, "booted_at").clone());
        ended_by_boot(started, &booted)
    }

    /// `observe_all()`: every record following its recovery turn, each one's failure its own.
    pub fn observe_all(&mut self) -> Py<()> {
        let mut rows = self.records_of(&[RecordState::TurnCompleted, RecordState::TurnStarted])?;
        self.source
            .recorded_turns(&mut rows.iter().map(|rec| rec.row()));
        self.in_turn(&mut rows, |rec| rec.thread());
        for rec in rows {
            if car_scheduler::caught(|| self.observe(rec.row())).is_err() {
                self.log(Some(rec.thread()), "outcome_check_unavailable", Value::Null);
            }
        }
        Ok(())
    }

    // --------------------------------------------------------------- attempt
    /// A reset later than the record's own that a reading of an exhausted limit names, to be written into the record as
    /// it is read (standard A12, FLOW-6). Where one exhausted window names no reset the reading as a whole names none, but
    /// nothing comes back before the latest that another does, even when this is the first known reset.
    pub(crate) fn later_reset(&self, row: &Row, limits: &Value) -> Py<Row> {
        let known = get(row, "reset_at");
        if !matches!(field(limits, "available")?, Value::Bool(false))
            || text_of(row, "category") != Some(USAGE_LIMIT)
        {
            return Ok(Row::new());
        }
        let mut latest = known;
        let whole = field(limits, "reset_at")?;
        if truthy(whole) {
            latest = if truthy(known) {
                pyval::max(&[known, whole])?
            } else {
                whole
            };
        } else if let Value::Object(limits) = limits
            && let Value::Array(windows) = get(limits, "windows")
        {
            for window in windows {
                let reset = field(window, "reset_at")?;
                if truthy(reset) && !pyval::less(field(window, "used_percent")?, &Value::from(100))?
                {
                    latest = if truthy(latest) {
                        pyval::max(&[latest, reset])?
                    } else {
                        reset
                    };
                }
            }
        }
        Ok(if pyval::eq(latest, known) {
            Row::new()
        } else {
            py::row(vec![("reset_at", latest.clone())])
        })
    }

    /// `_usage_wait(row, limits, now)`: wait for usage, and give up on a limit that is never going to lift.
    ///
    /// What the deadline counts, in both its forms: time outside quiet hours alone (FLOW-3) - nothing is read or sent
    /// in them, so they are no sign that a limit stays.
    /// - With no reset known: the time between two probes that both said "unavailable, no reset known", capped per
    ///   interval, up to a week (`usage_never_available_seconds`).
    /// - With a reset known: the time since that reset, up to a day (`usage_after_reset_seconds`). The reset is the
    ///   newest Codex has reported ([`later_reset`](Engine::later_reset)), whether or not the readings after it name one.
    pub(crate) fn usage_wait(&mut self, row: &Row, limits: &Value, now: f64) -> Py<()> {
        let available = field(limits, "available")?.clone();
        let probe_reset = field(limits, "reset_at")?.clone();
        let later = self.later_reset(row, limits)?;
        let candidates: Vec<&Value> = [get(row, "reset_at"), &probe_reset, get(&later, "reset_at")]
            .into_iter()
            .filter(|value| truthy(value))
            .collect();
        let reset = if candidates.is_empty() {
            None
        } else {
            Some(pyval::max(&candidates)?.clone())
        };
        let unavailable = matches!(available, Value::Bool(false));
        let poll = self.options.conservative_poll_seconds;
        let mut extra;
        if unavailable && reset.is_none() {
            let mut gap = 0.0;
            let probed = get(row, "usage_probe_at");
            if truthy(probed) {
                gap = self.open_seconds(py::num(probed)?, now, 1.5 * poll)?;
            }
            let total = py::num(get(row, "usage_unavailable_seconds"))? + gap;
            if total >= self.options.usage_never_available_seconds {
                return self.transition(
                    row,
                    "terminal_failure",
                    Some("usage_never_available"),
                    None,
                    None,
                    py::row(vec![
                        ("usage_unavailable_seconds", Value::Float(total)),
                        ("usage_probe_at", Value::Null),
                    ]),
                );
            }
            extra = py::row(vec![
                ("usage_unavailable_seconds", Value::Float(total)),
                ("usage_probe_at", Value::Float(now)),
            ]);
        } else {
            extra = if truthy(get(row, "usage_probe_at")) {
                py::row(vec![("usage_probe_at", Value::Null)])
            } else {
                Row::new()
            };
            let day = self.options.usage_after_reset_seconds;
            if unavailable
                && let Some(reset) = &reset
                && now >= py::num(reset)? + day
                && self.open_seconds(py::num(reset)?, now, day)? >= day
            {
                return self.transition(
                    row,
                    "terminal_failure",
                    Some("usage_not_restored_after_reset"),
                    None,
                    None,
                    extra,
                );
            }
            extra.extend(later);
        }
        let wait = if matches!(available, Value::Null)
            && let Some(delay) = self.backend.pending_poll(limits)
        {
            self.clear_usage_cache();
            delay.min(poll)
        } else if truthy(&probe_reset) {
            60.0_f64.max(py::num(&probe_reset)? + self.options.reset_grace_seconds - now)
        } else {
            poll
        };
        // v0.6.26: and a read that said neither says which way it broke, where the helper's last answer names it.
        let reason = if unavailable {
            "usage_unavailable".to_owned()
        } else {
            usage_reason(limits, &self.backend.protocol_results())
        };
        self.transition(
            row,
            "waiting_for_usage",
            Some(&reason),
            Some(wait),
            None,
            extra,
        )
    }
}

/// A turn's status word, as observe compares it (`status == "..."`).
fn row_status(status: &Value) -> String {
    text(status).unwrap_or("\u{0}").to_owned()
}
