//! Sending one continuation, and everything checked at the last moment (`engine/dispatch.py`).
//!
//! The consent gate precedes every plug question. After claiming, check again before entering the launch guard.

use std::collections::BTreeSet;

use car_machine::domain::public::eligible_at;
use car_machine::json::{Str, Value};
use car_machine::pyval::{self, Py};
use car_policy::classify::continuation::{self, Settings};
use car_policy::classify::failures::{USAGE_LIMIT, reset_carried};
use car_policy::classify::gates::{
    BLOCK, PASS, POSTPONED, QUIET_HOURS, UNKNOWN, Vector, WAIT, decode_gates, gate, gate_budgets,
    gate_consent, gate_submission_safe, paced,
};
use car_policy::plug::{Alternative, Answer, Point, QUEUED, Sender};

use crate::launches::SubmissionGuard;
use crate::options::{LimitsMap, limits_of};
use crate::py::{self, field, get, s, text_of, truthy};
use crate::seam::Claim;
use crate::{Engine, Rec, RecordState, Row};

/// What the app said of a conversation it does not hold, and the reason a record waits with (else UNKNOWN).
const WAITS: &[(&str, &str)] = &[
    ("notLoaded", "notLoaded"),
    ("elsewhere", "held_by_other_session"),
];

/// A route P16 named: one of the two queued answers core carries out as its ordinary send, or the plug's own.
pub enum Route {
    Queued(Alternative),
    Plugged {
        route: Box<dyn car_policy::plug::Route>,
        words: bool,
    },
}

impl Route {
    /// `route in QUEUED`.
    pub fn queued(&self) -> bool {
        matches!(self, Route::Queued(word) if QUEUED.contains(word))
    }

    /// `route is word`.
    pub fn is(&self, word: Alternative) -> bool {
        matches!(self, Route::Queued(found) if *found == word)
    }
}

/// What `_known_failure` answers: stopped here (`False`), or go on - as core (`None`) or relaxed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    Stopped,
    Go(Option<&'static str>),
}

/// The vector as a `dict` value of (result, reason) pairs, as a plug is handed `dict(vector)`.
pub fn vector_value(vector: &Vector) -> Value {
    let mut map = car_machine::json::Map::new();
    for (name, (result, reason)) in &vector.0 {
        map.insert(
            Str::from(name.as_str()),
            Value::Array(vec![
                Value::from(result.as_str()),
                Value::from(reason.as_str()),
            ]),
        );
    }
    Value::Object(map)
}

fn is_pass(vector: &Vector, name: &str) -> bool {
    vector.get(name).is_some_and(|gate| gate.0 == PASS)
}

fn reason_of(vector: &Vector, name: &str) -> String {
    vector
        .get(name)
        .map(|gate| gate.1.clone())
        .unwrap_or_default()
}

impl Engine {
    /// `attempt(row)`: look at one record - every gate, and the send if all pass.
    pub fn attempt(&mut self, row: &Row) -> Py<()> {
        self.look(&Rec::from_row(row.clone()))
    }

    pub(crate) fn look(&mut self, rec: &Rec) -> Py<()> {
        self.early_look = None;
        self.schedule_said = None;
        let result = self.attempt_once(rec);
        self.early_look = None;
        self.schedule_said = None;
        self.free_slot(); // a worker taken for a send that did not go to it
        result
    }

    fn attempt_once(&mut self, rec: &Rec) -> Py<()> {
        let row = rec.row();
        let now = self.now();
        let poll = self.options.state_poll_seconds;
        let key = rec.key();
        let thread = rec.thread();
        let settings = self.store.session()?;
        let consent = gate_consent(
            settings.enabled,
            self.store.thread_enabled(thread)?,
            truthy(get(row, "cancel_requested")),
            self.observing_of(&settings),
            get(row, "hold"),
        );
        let mut vector = Vector::default();
        let permitted = consent.0 == PASS;
        // Observe only goes on through every other gate, asking no plug, to where a send would begin.
        if !permitted && !Engine::observes(row, &consent) {
            // No transition - the overlays already say why it waits - but a due record still records the refusing
            // gate, once, so every interface can show it.
            let recorded = decode_gates(get(row, "gate_eval"));
            if py::or_zero(get(row, "next_retry_at")) <= now
                && recorded.get("consent") != Some(&consent)
            {
                vector.set("consent", consent);
                self.store.record_gates(key, &vector, now)?;
            }
            return Ok(());
        }
        vector.set("consent", consent);
        let quiet_until = self.quiet_until(now)?; // v0.6.11; None with no quiet hours, the default
        // v0.6.19 (#50): Retry now's read.
        let (schedule, replacement) = self.schedule_gate(rec, &vector, now, quiet_until)?;
        let rec = replacement.as_ref().unwrap_or(rec);
        let row = rec.row();
        vector.set("schedule", schedule);
        let early =
            !is_pass(&vector, "schedule") && self.early(rec, &mut vector, now, quiet_until)?;
        // SEND_NOW (v0.6.14): a person's request passes the retry's wait and a postponement only.
        let mut forced =
            !is_pass(&vector, "schedule") && self.send_now(rec, &mut vector, now, quiet_until);
        if !is_pass(&vector, "schedule") {
            let due = py::or_zero(get(row, "next_retry_at")) <= now;
            let said = vector.get("schedule").map_or("", |gate| gate.1.as_str());
            const RESET: &str = "waiting_reset";
            if said == RESET && due {
                // A usage reset still ahead is a wait with a reason, never a record that is due every poll.
                let wait = py::num(get(row, "reset_at"))? + self.options.reset_grace_seconds - now;
                self.wait(row, RESET, Some(RESET), wait, &mut vector)?;
            } else if said == POSTPONED && due {
                self.postponed(rec, &mut vector, now)?;
            } else if said == QUIET_HOURS {
                let wait = quiet_until.ok_or("TypeError")? - now;
                self.quiet(row, &mut vector, wait)?;
            }
            return Ok(());
        }
        // P7: due by core's schedule, and the plug may say not yet; SEND_NOW here passes the spacing and the attempt
        // budget.
        if !(early || forced) && permitted {
            let said = self.plug.schedule(rec.whole(), &eligible_at(rec.whole())?);
            forced = said == Answer::Is(Alternative::SendNow);
            if self.held("schedule", row, &mut vector, &said)? {
                return Ok(());
            }
        }
        if matches!(
            rec.state(),
            Some(RecordState::WaitingReset | RecordState::WaitingPoll)
        ) {
            self.log(Some(thread), "checking_eligibility", Value::Null);
        }
        let compatibility = (self.engine_state)()?;
        let compatibility = py::text(&compatibility).unwrap_or_default();
        let status = match compatibility {
            "verified" | "checked" | "structurally_compatible" => gate(PASS, "ok"),
            "incompatible" | "failed_here" => gate(BLOCK, "engine_incompatible"),
            _ => gate(UNKNOWN, "engine_unknown"),
        };
        vector.set("engine_compatible", status);
        vector.set(
            "single_owner",
            if (self.home_lock)()? {
                gate(PASS, "ok")
            } else {
                gate(BLOCK, "home_lock_unavailable")
            },
        );
        let others = self.store.others_in_flight(thread, key)?;
        vector.set("submission_safe", gate_submission_safe(row, others));
        if !is_pass(&vector, "engine_compatible") {
            if permitted && !self.home_key.is_empty() && is_pass(&vector, "single_owner") {
                let _ = self.backend.seek_writer(thread);
            }
            let reason = reason_of(&vector, "engine_compatible");
            return self.wait(row, "waiting_for_app", Some(&reason), poll, &mut vector);
        }
        if !is_pass(&vector, "single_owner") {
            return self.wait(
                row,
                "waiting_for_app",
                Some("home_lock_unavailable"),
                poll,
                &mut vector,
            );
        }
        if !is_pass(&vector, "submission_safe") {
            return self.wait(
                row,
                "waiting_retry",
                Some("other_recovery_in_flight"),
                poll,
                &mut vector,
            );
        }
        if self.plugged("submission_safe", rec, &mut vector)? {
            return Ok(());
        }
        let Some(shown) = self.shown_still(row)? else {
            return Ok(());
        };
        // Even a brief lag can hide a newer user turn. The grace period never authorizes a new send.
        let Some(fresh) = self.projection_now(thread) else {
            vector.set("engine_compatible", gate(BLOCK, "projection_table_missing"));
            return self.wait(
                row,
                "waiting_for_app",
                Some("projection_table_missing"),
                poll,
                &mut vector,
            );
        };
        if self.identity_waits(row, &mut vector, fresh && shown, poll)? {
            return Ok(());
        }
        let Known::Go(relaxed) = self.known_failure(rec, &mut vector, now)? else {
            return Ok(());
        };
        // CAPACITY counts against core's capacity bounds: budgets, its day and its spacing (ladder.py).
        let limits = if relaxed == Some("capacity") {
            self.capacity_limits()
        } else {
            self.limits()
        };
        let usage_category = text_of(row, "category") == Some(USAGE_LIMIT);
        for (name, found) in gate_budgets(row, &limits_of(&limits), usage_category) {
            vector.set(name, found);
        }
        if forced {
            self.own_budget(row, &mut vector);
        }
        for name in ["chain_budget", "attempt_budget", "no_progress_budget"] {
            if !is_pass(&vector, name) {
                self.store.record_gates(key, &vector, now)?;
                let reason = reason_of(&vector, name);
                return self.stop_for_budget(row, name, &reason);
            }
        }
        // The attempt budget is put to the plug with the pacing below, so the plug hears each gate once.
        for name in ["chain_budget", "no_progress_budget"] {
            if self.plugged(name, rec, &mut vector)? {
                return Ok(());
            }
        }
        // P16: wait for the app and the conversation unless the plug names a route.
        let (app, route, loaded) = self.route(row, thread, &mut vector)?;
        if !truthy(&app) && route.is_none() {
            let reason = self.no_app_reason();
            vector.set("thread_available", gate(WAIT, &reason));
            let reason = reason_of(&vector, "thread_available");
            return self.wait(row, "waiting_for_app", Some(&reason), poll, &mut vector);
        }
        if route.is_none() && !pyval::is(&loaded, "loaded") {
            // v0.6.16-beta.4: one another Codex session holds waits with a reason of its own.
            let waits =
                py::text(&loaded).and_then(|word| WAITS.iter().find(|(key, _)| *key == word));
            let reason = waits.map_or("loaded_state_unknown", |(_, reason)| reason);
            vector.set(
                "thread_available",
                gate(if waits.is_some() { WAIT } else { UNKNOWN }, reason),
            );
            return self.wait(
                row,
                "waiting_for_loaded_thread",
                Some(reason),
                poll,
                &mut vector,
            );
        }
        if route.is_none() {
            vector.set("thread_available", gate(PASS, "ok"));
            if self.plugged("thread_available", rec, &mut vector)? {
                return Ok(());
            }
            if rec.state() != Some(RecordState::WaitingForUsage) {
                self.log(Some(thread), "loaded", Value::Null);
            }
        }
        if self.source.foreign_queued(thread, &s(row, "marker"))? != 0 {
            // Somebody already queued something for this conversation. It goes first.
            vector.set("no_newer_user_work", gate(WAIT, "user_input_queued"));
            return self.wait(
                row,
                "waiting_retry",
                Some("user_input_queued"),
                poll,
                &mut vector,
            );
        }
        vector.set("no_newer_user_work", gate(PASS, "ok"));
        let recent = self.store.recent_claims(thread, now - 86400.0)?;
        let (per_day, cooldown) = self.caps(relaxed);
        if (self.store.recent_claim_count(thread, now - 86400.0)? as f64) >= per_day {
            // Defer until the oldest claim rolls out of the 24h window. Bounded to N/day per thread.
            let word = "daily_submission_cap";
            let claimed = self.store.claimed_on_thread(thread)?;
            let said = paced(&claimed, now - 86400.0, per_day, word);
            vector.set("attempt_budget", gate(WAIT, said));
            let oldest = extreme(&recent, false)?;
            let wait = 60.0_f64.max(oldest + 86400.0 - now + 5.0);
            return self.wait(row, "waiting_retry", Some(word), wait, &mut vector);
        }
        if !recent.is_empty() && now - extreme(&recent, true)? < cooldown && !forced {
            let word = "thread_submission_cooldown";
            let claimed = self.store.claimed_on_thread(thread)?;
            let said = paced(&claimed, now - cooldown, 1.0, word);
            vector.set("attempt_budget", gate(WAIT, said));
            return self.wait(row, "waiting_retry", Some(word), cooldown, &mut vector);
        }
        if self.plugged("attempt_budget", rec, &mut vector)?
            || self.offline_wait(row, &mut vector, now)?
        {
            return Ok(());
        }
        let usage = self.usage_of(thread, || {})?;
        let available = field(&usage, "available")?.clone();
        if !matches!(available, Value::Bool(true)) {
            let unavailable = matches!(available, Value::Bool(false));
            vector.set(
                "usage",
                gate(
                    if unavailable { WAIT } else { UNKNOWN },
                    if unavailable {
                        "usage_unavailable"
                    } else {
                        "usage_unknown"
                    },
                ),
            );
            self.store.record_gates(key, &vector, now)?;
            if !early {
                // a look early that finds none changes nothing
                self.usage_wait(row, &usage, now)?;
            }
            return Ok(());
        }
        vector.set("usage", gate(PASS, "ok"));
        if self.plugged("usage", rec, &mut vector)? {
            return Ok(());
        }
        if !permitted {
            return self.would_send(row, &vector, now); // observe only: every other gate passed
        }
        // v0.6.11: the task-changed guard, which reads nothing at the defaults (engine/guard.rs).
        if self.guarded(row, &mut vector, now)?
            || (!forced && self.objection(row, &mut vector, now)?)
        {
            return Ok(());
        }
        let relaxed = relaxed.or(if early { Some("early") } else { None });
        self.dispatch(
            row,
            &app,
            &mut vector,
            &limits,
            route.as_ref(),
            relaxed,
            false,
            forced,
        )
    }

    /// `_plugged(name, row, vector)`: P3 - gate `name`, which core has just passed, put to the plug. True if it held.
    pub(crate) fn plugged(&mut self, name: &str, rec: &Rec, vector: &mut Vector) -> Py<bool> {
        if self.plug.is_null() || !is_pass(vector, "consent") {
            return Ok(false);
        }
        let said = self.plug.gate(name, rec.whole(), &vector_value(vector));
        self.held(name, rec.row(), vector, &said)
    }

    /// Claim, re-check and send one recovery.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch(
        &mut self,
        row: &Row,
        app: &Value,
        vector: &mut Vector,
        limits: &LimitsMap,
        route: Option<&Route>,
        relaxed: Option<&'static str>,
        resend: bool,
        forced: bool,
    ) -> Py<()> {
        self.take_slot(resend, route.is_none_or(Route::queued));
        let lock = self.dispatch_lock.clone();
        let mut held = lock.as_ref().map(|lock| lock.lock());
        let key = s(row, "interruption_id");
        let Some(current) = self.store.get(&key)? else {
            return Ok(());
        };
        let rec = Rec::from_row(current);
        let current = rec.row();
        if !self.allowed(current)? {
            return Ok(());
        }
        let sendable = if resend {
            self.resendable(current, self.now())
        } else {
            rec.state().is_some_and(RecordState::is_waiting)
        };
        if !sendable {
            return Ok(());
        }
        if let Some((state, reason, delay)) = self.unsendable(current)? {
            if !resend {
                let wait = (delay > 0.0).then_some(delay);
                self.transition(current, &state, Some(&reason), wait, None, Row::new())?;
            }
            return Ok(());
        }
        let thread = s(current, "thread_id");
        // P7 cannot turn an uncertain handoff to another window into a Desktop send.
        if resend && Self::to_session(current) {
            return Ok(());
        }
        // A fresh process identity prevents a prior app's status authorizing a new app; a route only while the
        // conversation is still not held (engine/routes.rs).
        if !self.still_where(&thread, app, route)? {
            if !resend && !self.parked(current, vector)? {
                self.transition(
                    current,
                    "waiting_for_loaded_thread",
                    Some("loaded_recheck_failed"),
                    Some(60.0),
                    None,
                    Row::new(),
                )?;
            }
            return Ok(());
        }
        let usage = self.usage_of(&thread, || drop(held.take()))?;
        if held.is_none() && lock.is_some() {
            held = lock.as_ref().map(|lock| lock.lock());
            if self.store.get(&key)?.as_ref() != Some(current) {
                return Ok(());
            }
        }
        if !matches!(field(&usage, "available")?, Value::Bool(true)) {
            if !resend && !self.parked(current, vector)? {
                let later = self.later_reset(current, &usage)?;
                self.transition(
                    current,
                    "waiting_for_usage",
                    Some("usage_recheck_failed"),
                    Some(900.0),
                    None,
                    later,
                )?;
            }
            return Ok(());
        }
        let resume = |engine: &mut Engine, vector: &mut Vector, words, held| {
            engine.resume_unloaded(
                current,
                vector,
                limits,
                route,
                app,
                relaxed,
                forced,
                words,
                || drop(held),
            )
        };
        if let Some(Route::Plugged { words: false, .. }) = route {
            return resume(self, vector, None, held);
        }
        // A failure building the text must happen before the claim, while the record is still waiting.
        let message = match self.continuation_for(&rec, &self.policy(), limits) {
            Ok(message) => message,
            Err(_) => {
                self.log(Some(&thread), "continuation_text_fallback", Value::Null);
                continuation::build(
                    get(current, "category"),
                    car_words::l10n::DEFAULT,
                    &Value::from(continuation::DEFAULT_STYLE),
                    &Value::Null,
                    &Value::Null,
                )?
            }
        };
        let (message, worded) = self.plugged_text(&rec, message, limits);
        let plain = message.clone();
        let Some((message, once)) = self.draft(&rec, message, limits, resend)? else {
            return Ok(());
        };
        if let Some(Route::Plugged { .. }) = route {
            // A route that takes words (v0.6.16-beta.4) carries these in a send's place (engine/routes.rs).
            return resume(self, vector, Some((message, worded, once, plain)), held);
        }
        // P5, decided before the claim like the words: core's own backend, unless the plug names a channel.
        let sender = self.plug.sender(rec.whole());
        let channel = matches!(sender, Sender::Channel { .. });
        if !channel && !self.backend.queue_ready() {
            if resend {
                return Ok(());
            }
            let poll = self.options.state_poll_seconds;
            vector.set("engine_compatible", gate(BLOCK, "engine_incompatible"));
            return self.wait(
                current,
                "waiting_for_app",
                Some("engine_incompatible"),
                poll,
                vector,
            );
        }
        let concurrent = matches!(
            sender,
            Sender::Channel {
                concurrent: true,
                ..
            }
        );
        let relaxed = py::text(&reset_carried(
            &relaxed.map_or(Value::Null, Value::from),
            &Value::Bool(channel),
        ))
        .map(static_word);
        // P15, decided like them before the claim, and written into the record before it.
        let Some(client) = self.delivery(&rec, channel, resend)? else {
            return Ok(()); // a resend that would not carry the proof its first send did
        };
        if self.not_for_open(current, route, channel, client.as_deref(), vector)? {
            return Ok(());
        }
        let mut carried: BTreeSet<Point> = BTreeSet::new();
        carried.extend(worded.then_some(Point::Text));
        carried.extend(channel.then_some(Point::Sender));
        carried.extend(client.is_some().then_some(Point::Delivery));
        let choice = if resend { Some("resend") } else { relaxed };
        carried.extend(Engine::relaxed_points(choice));
        carried.extend(Engine::relaxed_points(forced.then_some("forced")));
        if self.pooled(!channel, concurrent, client.as_deref()) {
            carried.insert(Point::Concurrency);
        }
        if route.is_some_and(Route::queued) {
            carried.insert(Point::Unloaded);
        }
        let at = self.now();
        let claim = Claim {
            plugged: !self.plug.is_null(),
            limits: limits_of(&if forced {
                self.forced_limits(limits)
            } else {
                limits.clone()
            }),
            gates: vector.clone(),
            carried,
            quiet_until: self.quiet_until(at)?,
            relaxed: relaxed.map(str::to_owned),
            resend: resend.then(|| self.resend_window()),
            forced,
            caps: if resend {
                self.caps(None)
            } else {
                self.caps(relaxed)
            },
        };
        let (claimed, refusing, reason) =
            self.store.reserve_ledgered(&key, at, &claim, &self.plug)?;
        if !claimed {
            if !resend {
                self.refused(current, refusing.as_deref(), reason.as_deref())?;
            }
            return Ok(());
        }
        self.submitting(current, resend, at);
        let (claim, mut problem) = self.presend_look(current, forced, at)?;
        if problem.is_none()
            && let Some(client) = &client
            && self.proof(&claim) != *client
        {
            problem = Some((
                "waiting_retry".into(),
                "released_before_send".into(),
                self.options.state_poll_seconds,
            ));
        }
        if let Some(problem) = problem {
            return self.give_back(current, &claim, problem, resend);
        }
        if route.is_some_and(|route| route.is(Alternative::ToSession))
            && self.bind_session(&claim).is_err()
        {
            return self.refund_launch(current, &claim, "waiting_retry", "released_before_send");
        }
        let Some(msg) = self.spend_once_words(current, &claim, once, message, plain)? else {
            return Ok(());
        };
        let Some(words) = self.queue_words(current, &claim, msg, client.is_some(), resend)? else {
            return Ok(());
        };
        self.log(Some(&thread), "queue_submission_started", Value::Null);
        let claimed_thread = s(&claim, "thread_id");
        if self.pooling && !self.documented_reads() {
            let slot = self.held_slot.take();
            self.pooling = false;
            let call: crate::launches::Call = match sender {
                Sender::Backend => {
                    let send = self.backend.worker_send().ok_or("AttributeError")?;
                    Box::new(move |guard| send(&claimed_thread, &Str::from(words.as_str()), guard))
                }
                Sender::Channel { channel, .. } => {
                    let client = client.clone();
                    Box::new(move |guard| {
                        crate::plugrecords::guarded_send(
                            channel.as_ref(),
                            &claimed_thread,
                            &Str::from(words.as_str()),
                            client.as_deref(),
                            guard,
                        )
                    })
                }
            };
            if let (Some(slot), Some(pool)) = (slot, self.pool.as_mut()) {
                pool.launch(slot, call, Some(key), (rec, claim));
            }
            return Ok(());
        }
        drop(held);
        let response = {
            let app = route.is_none().then_some(app);
            let guard = SubmissionGuard::new(self, key, &claim, app);
            let words = Str::from(words.as_str());
            let sent = car_scheduler::caught(|| match &sender {
                Sender::Backend => self.backend.send(&claimed_thread, &words, &guard),
                // `plughands.Channel.send`: the launch guard entered first, the channel called only where it held.
                Sender::Channel { channel, .. } => crate::plugrecords::guarded_send(
                    channel.as_ref(),
                    &claimed_thread,
                    &words,
                    client.as_deref(),
                    &guard,
                ),
            });
            let unknown = || py::row(vec![("outcome", Value::from("unknown"))]);
            let response = sent.ok().and_then(|v| v.into_object().ok());
            response.map_or_else(unknown, |row| guard.receipt(row))
        };
        self.settle_launch(current, &claim, &response, resend);
        Ok(())
    }

    /// `continuation.for_settings(category, values, row=row, limits=limits)`.
    pub(crate) fn continuation_for(
        &self,
        rec: &Rec,
        values: &Value,
        limits: &LimitsMap,
    ) -> Py<String> {
        let environ = continuation::Environ {
            variable: &|name: &str| (self.environ)(name),
            windows: &|| (self.windows_languages)(),
        };
        let at = Settings {
            values,
            row: rec.whole(),
            limits: &Value::Object(limits.clone()),
            environ: &environ,
            clock: self.local.as_ref(),
        };
        continuation::for_settings(get(rec.row(), "category"), &at)
    }
}

/// The words `relaxed` may hold, as `'static` text.
fn static_word(word: &str) -> &'static str {
    match word {
        "admitted" => "admitted",
        "capacity" => "capacity",
        "reset" => "reset",
        "early" => "early",
        "resend" => "resend",
        "forced" => "forced",
        _ => "other",
    }
}

/// `max(values)` of the stored times, or `min(values)`: the first of the equal ones, as Python's.
fn extreme(values: &[Value], greatest: bool) -> Py<f64> {
    let refs: Vec<&Value> = values.iter().collect();
    let mut best = *refs.first().ok_or("ValueError")?;
    if greatest {
        best = pyval::max(&refs)?;
    } else {
        for value in &refs[1..] {
            if pyval::less(value, best)? {
                best = value;
            }
        }
    }
    py::num(best)
}
