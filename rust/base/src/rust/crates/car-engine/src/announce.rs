//! Moving a record, and saying so (`engine/announce.py`).
//!
//! One place writes a transition and decides whether it is worth telling somebody about: a notification is a state a
//! person would want to know they are in, not every step between. It is also where the edition's plug is asked what
//! follows a recovery turn (P6), and told of every move the engine writes (P14). The waits a dispatch ends in are here
//! too: a claim the store refused, a record parked in quiet hours, and the objection window.

use crate::RecordState;
use car_machine::json::{Map, Str, Value};
use car_machine::pyval::{self, Py};
use car_policy::classify::gates::{
    HELD, POSTPONED, RESEND_RETURNED, Vector, WAIT, decode_gates, gate,
};

use crate::py::{self, get, opt, s, text, text_of, truthy, with};
use crate::{Engine, Rec, Row};

/// States worth telling a person about, and which notification setting governs each.
fn notify_on(state: RecordState) -> Option<&'static str> {
    use RecordState::*;
    match state {
        TurnStarted | Failed | SubmissionUnknown => Some("result"),
        RetryBudgetExhausted | NoProgressExhausted | TerminalFailure => Some("stopped"),
        _ => None,
    }
}

/// The two refusals of a claim that read the conversation's day and spacing again (v0.6.15-beta).
pub const CAP_WAITS: &[&str] = &["daily_submission_cap", "thread_submission_cooldown"];

const BUDGETS: &[&str] = &["chain_budget", "attempt_budget", "no_progress_budget"];

// Positive evidence of non-launch belongs only to this reservation.
// It dies with the watcher. A successor must find its own evidence.
pub(crate) struct Refund {
    before: Row,
    pub(crate) claim: Row,
    target: String,
    reason: String,
    retry: f64,
}

/// Move-only proof held by one home across an engine change. No reader,
/// usage permission or transport is carried with it.
#[derive(Default)]
pub struct Refunds(std::collections::HashMap<String, Refund>);

impl Refunds {
    /// Only restore the original reservations. No polling, notifications
    /// or plug callbacks during shutdown, and no wait for the retry time.
    pub fn flush(
        &self,
        store: &dyn crate::seam::Store,
        until: std::time::Instant,
        now: impl Fn() -> f64,
    ) {
        for r in self.0.values() {
            if std::time::Instant::now() >= until {
                break;
            }
            let _ = store.refund_launch(
                &r.before,
                get(&r.claim, "submitted_at"),
                &r.target,
                &r.reason,
                now(),
                r.retry,
            );
        }
    }
}

impl Engine {
    pub fn exchange_refunds(&mut self, held: &mut Refunds) {
        std::mem::swap(&mut self.refunds, &mut held.0);
    }

    // ----------------------------------------------------------------- helpers
    /// `transition(row, state, reason, delay=..., event=..., **extra)`.
    pub fn transition(
        &mut self,
        row: &Row,
        state: &str,
        reason: Option<&str>,
        delay: Option<f64>,
        event: Option<&str>,
        extra: Row,
    ) -> Py<()> {
        let mut values = py::row(vec![
            ("state", Value::from(state)),
            ("last_error", py::word(reason)),
        ]);
        let outcome_given = extra.contains_key("outcome_at");
        for (key, value) in extra {
            values.insert(key, value);
        }
        if let Some(delay) = delay {
            values.insert(Str::from("next_retry_at"), Value::Float(self.now() + delay));
        }
        let changed = text_of(row, "state") != Some(state);
        let target = RecordState::parse(state);
        if target.is_some_and(RecordState::is_terminal) && changed && !outcome_given {
            values.insert(Str::from("outcome_at"), Value::Float(self.now()));
        }
        // Look before update records this transition. A restart or a full in-memory set must
        // not announce a second result when a withdrawal comes back uncertain.
        let key = s(row, "interruption_id");
        let notice = target
            .and_then(notify_on)
            .filter(|_| changed && !self.store.entered_before(&key, state).unwrap_or(false));
        let at = self.now();
        self.store.update(&key, &values, Some(at), event, 0)?;
        self.moved(row, state);
        let thread = opt(row, "thread_id");
        let reason_changed = !pyval::eq(get(row, "last_error"), &py::word(reason));
        if changed || reason_changed {
            self.log(thread.as_deref(), state, py::word(reason));
        }
        // Announced from the transition itself, so the notification and the recorded state never disagree.
        if let Some(event) = notice {
            let detail = py::row(vec![
                ("state", Value::from(state)),
                ("reason", py::word(reason)),
            ]);
            self.announce(event, row, detail);
        }
        // P6: a record that was following its recovery turn has an outcome. NULL is never asked.
        if changed
            && !self.plug.is_null()
            && crate::rec::state_of(row).is_some_and(RecordState::is_observing)
            && target.is_some_and(RecordState::is_outcome)
            && self.allowed(row)?
        {
            let told = with(
                row,
                vec![
                    ("state", Value::from(state)),
                    ("last_error", py::word(reason)),
                ],
            );
            let _ = self.plug.outcome(&Value::Object(told), state);
        }
        Ok(())
    }

    pub(crate) fn submitting(&mut self, row: &Row, resend: bool, at: f64) {
        if resend {
            let key = Self::key_of(row);
            if let Some(sent) = self.own_sends.get_mut(&key)
                && sent.reserved.is_none()
                && sent.matches(row)
            {
                sent.reserved = Some(at);
                self.notify_transition(row, "submitting");
                return;
            }
        }
        self.moved(row, "submitting");
    }

    /// `moved(row, state)`: P14 - tell the plug that `row` has just moved to `state`. NULL is never told.
    pub fn moved(&mut self, row: &Row, state: &str) {
        if !self.own_sends.is_empty() {
            let key = Self::key_of(row);
            if state != "submission_unknown"
                || self
                    .own_sends
                    .get(&key)
                    .is_some_and(|s| s.reserved.is_some())
            {
                self.own_sends.remove(&key);
            }
        }
        self.notify_transition(row, state);
    }

    fn notify_transition(&self, row: &Row, state: &str) {
        if !self.plug.is_null() && text_of(row, "state") != Some(state) {
            self.plug.moved(&Value::Object(row.clone()), state);
        }
    }

    pub(crate) fn refund_launch(
        &mut self,
        before: &Row,
        claim: &Row,
        target: &str,
        reason: &str,
    ) -> Py<()> {
        let now = self.now();
        let next = now + self.word_delay(&s(before, "interruption_id"));
        let stamp = get(claim, "submitted_at");
        match self
            .store
            .refund_launch(before, stamp, target, reason, now, next)
        {
            Ok(restored) => {
                if target == "submission_unknown" {
                    let key = Self::key_of(before);
                    if let Some(sent) = self.own_sends.get_mut(&key)
                        && sent.reserved.is_some()
                        && sent.reserved == py::arithmetic(stamp)
                    {
                        if restored && sent.matches(before) {
                            sent.reserved = None;
                        } else {
                            self.own_sends.remove(&key);
                        }
                    }
                }
                if restored && target == "submission_unknown" {
                    // This second send never left: no unproven delivery, and the edition's one time for it is unspent.
                    self.notify_transition(claim, RESEND_RETURNED);
                } else if restored {
                    self.moved(claim, target);
                }
            }
            Err(e) => {
                self.refunds.insert(
                    s(before, "interruption_id"),
                    Refund {
                        before: before.clone(),
                        claim: claim.clone(),
                        target: target.into(),
                        reason: reason.into(),
                        retry: next,
                    },
                );
                return Err(e);
            }
        }
        Ok(())
    }

    pub(crate) fn retry_refunds(&mut self) {
        if self.refunds.is_empty() {
            return;
        }
        let now = self.now();
        for (key, r) in std::mem::take(&mut self.refunds) {
            if now < r.retry && r.retry - now <= self.options.state_poll_seconds {
                self.refunds.insert(key, r);
            } else {
                let _ = self.refund_launch(&r.before, &r.claim, &r.target, &r.reason);
            }
        }
    }

    /// `_stop_for_budget(row, gate, reason)`.
    pub(crate) fn stop_for_budget(&mut self, row: &Row, gate: &str, reason: &str) -> Py<()> {
        let state = if gate == "no_progress_budget" {
            "no_progress_exhausted"
        } else {
            "retry_budget_exhausted"
        };
        self.transition(row, state, Some(reason), None, None, Row::new())
    }

    /// `_release(key, claim, target, reason, delay)`: give back the claim whose send never started, and tell the plug.
    pub(crate) fn release(
        &mut self,
        key: &str,
        claim: Option<&Row>,
        target: &str,
        reason: &str,
        delay: f64,
    ) -> Py<()> {
        let now = self.now();
        let next = self.now() + delay;
        if self
            .store
            .release_claim(key, target, reason, now, Some(next))?
        {
            match claim {
                Some(claim) => self.moved(claim, target),
                None if !self.plug.is_null() => return Err("AttributeError"),
                None => {}
            }
        }
        Ok(())
    }

    /// `announce(event, row, **detail)`: tell the user something happened. Never affects what happens. Deduplicated
    /// per interruption, event and state; a notifier that fails is logged.
    pub fn announce(&mut self, event: &str, row: &Row, detail: Map) {
        let key = notice_key(event, row, &detail);
        if self.announced.contains(&key) {
            return;
        }
        if self.announced.len() > 4096 {
            self.announced.clear();
        }
        self.announced.insert(&key);
        let mut payload = py::row(vec![
            ("thread_id", get(row, "thread_id").clone()),
            ("interruption_id", get(row, "interruption_id").clone()),
            ("category", get(row, "category").clone()),
            ("reset_at", get(row, "reset_at").clone()),
        ]);
        for (key, value) in detail {
            payload.insert(key, value);
        }
        if (self.notify_sink)(event, &payload).is_err() {
            let thread = opt(row, "thread_id");
            self.log(thread.as_deref(), "notification_failed", Value::from(event));
        }
    }

    /// `_objection(row, vector, now)`: the objection-window tier (v0.6.11): before a record is first sent, its minutes
    /// for a person to stop it. True if the record waits instead of being sent now.
    pub(crate) fn objection(&mut self, row: &Row, vector: &mut Vector, now: f64) -> Py<bool> {
        if !matches!(get(row, "objection_at"), Value::Null) {
            return Ok(false);
        }
        if text(&self.tier(&s(row, "thread_id"))?) != Some("objection_window") {
            return Ok(false);
        }
        let minutes = py::num(get(self.policy_map(), "objection_minutes"))?;
        let until = now + 60.0 * minutes;
        if self
            .store
            .open_objection_window(&s(row, "interruption_id"), until, now)?
        {
            vector.set("schedule", gate(WAIT, POSTPONED));
            let (state, last) = (s(row, "state"), opt(row, "last_error"));
            self.wait(row, &state, last.as_deref(), until - now, vector)?;
            self.announce(
                "objection",
                row,
                py::row(vec![("until", Value::Float(until))]),
            );
        }
        // A window that could not be opened sends nothing on this tick either.
        Ok(true)
    }

    /// `_refused(row, gate, reason)`: a claim the store refused. Recorded as a wait or a stop, never silently.
    pub(crate) fn refused(
        &mut self,
        row: &Row,
        refusing: Option<&str>,
        reason: Option<&str>,
    ) -> Py<()> {
        let key = s(row, "interruption_id");
        let early = self.early_look.as_deref() == Some(key.as_str());
        let refusing = refusing.unwrap_or_default();
        let reason_text = reason.unwrap_or_default();
        if refusing == "attempt_budget" && CAP_WAITS.contains(&reason_text) {
            // The conversation's day or spacing, counted again inside the claim: a wait, never a stop.
            if !early {
                let delay = self.cap_delay(row, reason_text)?;
                self.transition(row, "waiting_retry", reason, Some(delay), None, Row::new())?;
            }
            return Ok(());
        }
        if early && !BUDGETS.contains(&refusing) {
            return Ok(()); // looked at early: the claim kept its vector, nothing else moves
        }
        let poll = self.options.state_poll_seconds;
        let (state, last) = (s(row, "state"), opt(row, "last_error"));
        if reason_text == "capacity_window" {
            // Past a capacity error's 24 hours (v0.6.14): no stop of its own.
            self.transition(row, &state, last.as_deref(), Some(poll), None, Row::new())
        } else if BUDGETS.contains(&refusing) {
            self.stop_for_budget(row, refusing, reason_text)
        } else if refusing == "schedule"
            && reason_text == "waiting_reset"
            && truthy(get(row, "reset_at"))
        {
            let delay = 30.0_f64.max(
                py::num(get(row, "reset_at"))? + self.options.reset_grace_seconds - self.now(),
            );
            self.transition(
                row,
                "waiting_reset",
                Some("waiting_reset"),
                Some(delay),
                None,
                Row::new(),
            )
        } else if refusing == "submission_safe" && reason_text == "other_recovery_in_flight" {
            self.transition(
                row,
                "waiting_retry",
                Some("other_recovery_in_flight"),
                Some(poll),
                None,
                Row::new(),
            )
        } else if refusing == "submission_safe" && reason_text == HELD {
            // The plug's ledger held the claim (P11): one more poll, its state and reason kept.
            self.transition(row, &state, last.as_deref(), Some(poll), None, Row::new())
        } else {
            Ok(())
        }
    }

    /// `_cap_delay(row, reason)`: how long a record waits that the claim found over its day or within its spacing.
    fn cap_delay(&mut self, row: &Row, reason: &str) -> Py<f64> {
        let now = self.now();
        if reason == "daily_submission_cap" {
            let recent = self
                .store
                .recent_claims(&s(row, "thread_id"), now - 86400.0)?;
            let Some(first) = recent.first() else {
                return Ok(60.0);
            };
            let mut oldest = first;
            for value in &recent[1..] {
                if pyval::less(value, oldest)? {
                    oldest = value;
                }
            }
            return Ok(60.0_f64.max(py::num(oldest)? + 86400.0 - now + 5.0));
        }
        Ok(self.caps(None).1)
    }

    /// `_quiet(row, vector, delay)`: a record that fell due in quiet hours, parked until they end.
    pub(crate) fn quiet(&mut self, row: &Row, vector: &mut Vector, delay: f64) -> Py<()> {
        if !self.parked(row, vector)? {
            let now = self.now();
            self.store
                .record_gates(&s(row, "interruption_id"), vector, now)?;
            let (state, last) = (s(row, "state"), opt(row, "last_error"));
            self.transition(
                row,
                &state,
                last.as_deref(),
                Some(delay),
                None,
                py::row(vec![("usage_probe_at", Value::Null)]),
            )?;
        }
        Ok(())
    }

    /// `_would_send(row, vector, now)`: Observe only - every gate but consent passed; nothing is claimed or sent.
    pub(crate) fn would_send(&mut self, row: &Row, vector: &Vector, now: f64) -> Py<()> {
        let next = now + self.options.conservative_poll_seconds;
        if self
            .store
            .record_would_send(&s(row, "interruption_id"), vector, now, next)?
        {
            self.log(Some(&s(row, "thread_id")), "would_send", Value::Null);
        }
        Ok(())
    }

    /// A postponement's deadline stands in not_before alone, so its record is due at every poll until then: its wait is
    /// written once.
    pub(crate) fn postponed(&mut self, rec: &Rec, vector: &mut Vector, now: f64) -> Py<()> {
        let row = rec.row();
        let written = decode_gates(get(row, "gate_eval"));
        if ["consent", "schedule"]
            .iter()
            .all(|gate| written.get(gate) == vector.get(gate))
        {
            return Ok(());
        }
        let wait = py::num(get(row, "not_before"))? - now;
        let last = text_of(row, "last_error");
        self.wait(row, rec.state_text(), last, wait, vector)
    }

    /// `_wait(row, state, reason, delay, vector)`: park a record that was due but is not claimable.
    pub(crate) fn wait(
        &mut self,
        row: &Row,
        state: &str,
        reason: Option<&str>,
        delay: f64,
        vector: &mut Vector,
    ) -> Py<()> {
        if self.parked(row, vector)? {
            return Ok(());
        }
        let now = self.now();
        self.store
            .record_gates(&s(row, "interruption_id"), vector, now)?;
        let extra = if truthy(get(row, "usage_probe_at"))
            && RecordState::parse(state) != Some(RecordState::WaitingForUsage)
        {
            py::row(vec![("usage_probe_at", Value::Null)])
        } else {
            Row::new()
        };
        // A person's postponement is reversible. While it runs its deadline lives in
        // not_before alone, alongside the original retry or objection window.
        let postponed = vector
            .get("schedule")
            .is_some_and(|gate| gate.1 == POSTPONED)
            && py::or_zero(get(row, "not_before"))
                > now.max(py::or_zero(get(row, "objection_until")));
        self.transition(
            row,
            state,
            reason,
            (!postponed).then_some(delay),
            None,
            extra,
        )
    }
}

fn notice_key(event: &str, row: &Row, detail: &Map) -> String {
    if !matches!(event, "result" | "stopped") {
        return format!(
            "{:?}|{event}|{:?}",
            get(row, "interruption_id"),
            get(detail, "state")
        );
    }
    format!(
        "{:?}|{event}|{:?}|{:?}|{:?}",
        get(row, "interruption_id"),
        get(detail, "state"),
        get(row, "attempt_count"),
        get(row, "budget_resets")
    )
}

#[test]
fn independent_attempts_get_distinct_result_notices() {
    let mut row = Map::new();
    let detail = py::row(vec![("state", Value::from("submission_unknown"))]);
    row.insert("attempt_count".into(), Value::from(1));
    let first = notice_key("result", &row, &detail);
    let ordinary = notice_key("detected", &row, &Map::new());
    row.insert("attempt_count".into(), Value::from(2));
    assert_ne!(first, notice_key("result", &row, &detail));
    assert_eq!(ordinary, notice_key("detected", &row, &Map::new()));
}
