//! The edition's due records follow core's gates, claim, pre-send look and guard.
//! Track those in flight until delivered, edited, withdrawn or unproven. Every move is told at P14.

use std::collections::HashMap;

use car_machine::json::{Map, Str, Value};
use car_machine::lax::Fault;
use car_machine::pyval::{self, Py};
use car_policy::classify::continuation;
use car_policy::classify::gates::{HELD, OBSERVE_ONLY, QUIET_HOURS};
use car_policy::classify::power;
use car_policy::plug::{RecordMove, RecordPurpose, Sender};

use crate::py::{get, text_of, with};
use crate::read_limit::conversation;
use crate::recordchannel::Carrier;
use crate::{Engine, Rec};
use handover::RecordGuard;

mod handover;
pub(crate) use handover::{guarded_send, refused_launch};

/// How many records a would-send line, a refusal or a wrap-up is remembered for, in a process, before all are
/// forgotten (`NOTED_LIMIT`).
pub const NOTED_LIMIT: usize = 512;
/// How many wrap-ups of one conversation are remembered, the newest: only a turn after a failure that still waits is asked
/// whether one of them started it.
const WRAP_UPS_KEPT: usize = 16;

fn keep_newest(kept: &mut Vec<String>, marker: String) {
    kept.retain(|each| *each != marker);
    kept.push(marker);
    let over = kept.len().saturating_sub(WRAP_UPS_KEPT);
    kept.drain(..over);
}

#[test]
fn only_the_newest_wrap_ups_of_a_conversation_are_kept() {
    let mut kept = Vec::new();
    for number in 0..100 {
        keep_newest(&mut kept, number.to_string());
        keep_newest(&mut kept, number.to_string());
    }
    let newest: Vec<String> = (84..100).map(|number| number.to_string()).collect();
    assert_eq!(kept, newest);
}
/// The state of a record the plug hands over in flight.
pub const IN_FLIGHT_RECORD: &str = "in_flight";
/// A turn whose ending is known, which a continuation may follow.
const FINAL: &[&str] = &["completed", "failed", "interrupted"];

/// The moves after which a record is no longer core's to watch (`ENDED`).
fn ended(movement: RecordMove) -> bool {
    matches!(
        movement,
        RecordMove::Delivered
            | RecordMove::Unproven
            | RecordMove::HandedOver
            | RecordMove::Withdrawn
            | RecordMove::Superseded
    )
}

/// `record[name]`: KeyError where it has none.
pub(crate) fn field<'a>(record: &'a Map, name: &str) -> Py<&'a Value> {
    record.get(name).ok_or("KeyError")
}

/// `record[name]` read as text (the plug's records are validated: ids, markers and words are text).
pub(crate) fn text_field<'a>(record: &'a Map, name: &str) -> Py<&'a str> {
    pyval::text(field(record, name)?).ok_or("TypeError")
}

/// `max(first, second)`: the first unless the second is greater, each kept as it was.
pub(crate) fn later_of(first: &Value, second: &Value) -> Py<Value> {
    let number = |value: &Value| pyval::Num::of(value).ok_or("TypeError");
    let (one, other) = (number(first)?, number(second)?);
    Ok(
        if pyval::compare(other, one) == Some(std::cmp::Ordering::Greater) {
            second.clone()
        } else {
            first.clone()
        },
    )
}

/// `record["purpose"] == purpose`.
fn purpose_is(record: &Map, purpose: RecordPurpose) -> Py<bool> {
    Ok(pyval::text(field(record, "purpose")?) == Some(purpose.as_str()))
}

impl Engine {
    /// `plug_records(view)`: P2 - every record the plug hands over, each tried, sent or watched once; one that raises
    /// costs only itself.
    pub fn plug_records(&mut self, now: f64) {
        let records = {
            let view = self.view(now);
            self.plug.records(&view)
        };
        let Ok(mut records) = records else {
            return;
        };
        self.in_turn(&mut records, |record| {
            conversation(record).unwrap_or_default()
        });
        for record in records {
            let thread = conversation(&record).map(str::to_owned);
            let carried = match record.into_object() {
                Ok(record) => self.plug_record(record),
                _ => Err(Fault::from_class("TypeError")),
            };
            if carried.is_err() {
                self.log(thread.as_deref(), "plug_record_check_failed", Value::Null);
            }
        }
    }

    fn plug_record(&mut self, record: Map) -> Result<(), Fault> {
        if pyval::text(field(&record, "state")?) == Some(IN_FLIGHT_RECORD) {
            let record = self.record_queued(record)?;
            let record = self
                .record_carried(Rec::from_row(record), Carrier::InFlight)?
                .into_row();
            let id = text_field(&record, "record_id")?.to_owned();
            self.flying()
                .insert(Str::from(id.as_str()), Value::Object(record.clone()));
            self.watch_record(&record, false)
        } else if !self.interrupted(false) && Engine::worded(&record) {
            self.try_record(record)
        } else {
            Ok(())
        }
    }

    /// `_worded(record)`: whether a waiting record's words are a person's own that may be sent, checked here again.
    /// Every refusal of `validate_prompt`/`validate_continuation` is a PromptError (its code is what car-policy
    /// answers), and a record with no words or purpose a KeyError: each is no, as the reference catches them.
    fn worded(record: &Map) -> bool {
        let Ok(words) = field(record, "words") else {
            return false;
        };
        let continued = purpose_is(record, RecordPurpose::Continuation).unwrap_or(false)
            || purpose_is(record, RecordPurpose::WrapUp).unwrap_or(false);
        if field(record, "purpose").is_err() {
            return false;
        }
        if continued {
            continuation::validate_continuation(words).is_ok()
        } else {
            continuation::validate_prompt(words).is_ok()
        }
    }

    /// `_not_ones_own(record)`: (move, gate, reason) for a record that may not go to its conversation now, or None.
    fn not_ones_own(
        &self,
        record: &Map,
        latest: Option<&Map>,
    ) -> Result<Option<(RecordMove, &'static str, &'static str)>, Fault> {
        let thread = text_field(record, "thread_id")?;
        let Some(latest) = latest else {
            return Ok(Some((
                RecordMove::Waiting,
                "identity",
                "not_user_conversation",
            )));
        };
        // A list position cannot disprove an identity kept only as an ordinal.
        if matches!(get(latest, "ordinal"), Value::Null)
            && self.source.history_fallback()
            && !purpose_is(record, RecordPurpose::Message)?
        {
            return Err(Fault::from_class("SourceError"));
        }
        let superseded = Some((RecordMove::Superseded, "identity", "latest_turn_changed"));
        if purpose_is(record, RecordPurpose::WrapUp)? {
            if !crate::py::eq(get(latest, "ordinal"), field(record, "ordinal")?)
                || !crate::py::eq(get(latest, "status"), &Value::from("inProgress"))
            {
                return Ok(superseded);
            }
            return Ok(None);
        }
        if !purpose_is(record, RecordPurpose::Continuation)? {
            return Ok(None);
        }
        let ordinal = field(record, "ordinal")?;
        if !crate::py::eq(get(latest, "ordinal"), ordinal)
            || !pyval::text(get(latest, "status")).is_some_and(|status| FINAL.contains(&status))
            // A plug record carries an ordinal alone. The latest turn cannot supply its missing id.
            || !self
                .source
                .later_turns(thread, ordinal, None, text_field(record, "marker")?)?
                .is_empty()
        {
            return Ok(superseded);
        }
        Ok(None)
    }

    /// `_record_told(record, move, gate, reason)`: P14 for a record of the plug's.
    pub(crate) fn record_told(
        &mut self,
        record: &Map,
        movement: RecordMove,
        wait: Option<(&str, &str)>,
    ) -> Result<(), Fault> {
        let told = match wait {
            None => record.clone(),
            Some((gate, reason)) => with(
                record,
                vec![("gate", Value::from(gate)), ("reason", Value::from(reason))],
            ),
        };
        self.tell_move(&Rec::from_row(told), movement)
    }

    fn tell_move(&mut self, record: &Rec, movement: RecordMove) -> Result<(), Fault> {
        if ended(movement) {
            let id = text_field(record.row(), "record_id")?;
            self.flying().shift_remove(id);
            self.words_sent.remove(id);
            self.back_refused.remove(id);
        }
        self.plug.moved(record.whole(), movement.as_str());
        Ok(())
    }

    /// `_wrap_up_markers()`: the markers of the wrap-ups delivered in each conversation in this process, by thread.
    pub(crate) fn wrap_up_markers(&mut self) -> &mut HashMap<String, Vec<String>> {
        if self.wrap_ups.len() > NOTED_LIMIT {
            self.wrap_ups.clear();
        }
        &mut self.wrap_ups
    }

    /// `persons_turns(thread, turns)`: `turns` less those a wrap-up of this product's started (v0.6.16-beta.3).
    pub fn persons_turns(&mut self, thread: &str, turns: Vec<Map>) -> Vec<Map> {
        let mut markers = self
            .wrap_up_markers()
            .get(thread)
            .cloned()
            .unwrap_or_default();
        markers.sort();
        if markers.is_empty() {
            return turns;
        }
        turns
            .into_iter()
            .filter(|turn| {
                let ours = match text_of(turn, "turn_id") {
                    Some(turn_id) if !matches!(get(turn, "turn_id"), Value::Null) => self
                        .source
                        .turn_markers(thread, turn_id, &markers)
                        .is_ok_and(|found| !found.is_empty()),
                    _ => false,
                };
                !ours
            })
            .collect()
    }

    /// `_flying()`: the plug's records this engine watched in flight, by id, until each ends.
    pub(crate) fn flying(&mut self) -> &mut Map {
        if self.records_flying.len() > NOTED_LIMIT {
            self.records_flying.clear();
        }
        &mut self.records_flying
    }

    /// `paused_records()`: while recovery is paused, the plug's records core watched in flight, each looked at as its
    /// watch looks. A restarted watcher first recovers the records it has not seen yet.
    pub fn paused_records(&mut self) {
        self.restore_flying();
        let records: Vec<Value> = self.flying().values().cloned().collect();
        for record in records {
            let thread = match &record {
                Value::Object(record) => text_of(record, "thread_id").map(str::to_owned),
                _ => None,
            };
            let watched = match &record {
                Value::Object(record) => self.watch_record(record, false),
                _ => Err(Fault::from_class("TypeError")),
            };
            if watched.is_err() {
                self.log(thread.as_deref(), "plug_record_check_failed", Value::Null);
            }
        }
    }

    fn record_waits(&mut self, record: &Map, gate: &str, reason: &str) -> Result<(), Fault> {
        let thread = text_field(record, "thread_id")?.to_owned();
        self.handed_waits
            .insert(Str::from(thread.as_str()), Value::from(reason));
        self.record_told(record, RecordMove::Waiting, Some((gate, reason)))
    }

    /// `_try_record(record)`: the gates for one waiting record, and the one dispatch where every one passes.
    fn try_record(&mut self, record: Map) -> Result<(), Fault> {
        let thread = text_field(&record, "thread_id")?.to_owned();
        let now = self.now();
        let settings = self.store.settings()?;
        if !pyval::truthy(get(&settings, "enabled")) || self.managed.disable_auto_resume {
            return self.record_waits(&record, "consent", "paused");
        }
        if !self.store.thread_enabled(&thread)? {
            return self.record_waits(&record, "consent", "thread_disabled");
        }
        if self.observing(&settings) {
            self.record_would_send(&record)?;
            return self.record_waits(&record, "consent", OBSERVE_ONLY);
        }
        if self.quiet_until(now)?.is_some() {
            return self.record_waits(&record, "schedule", QUIET_HOURS);
        }
        let compatibility = (self.engine_state)()?;
        let compatibility = pyval::text(&compatibility);
        if !matches!(
            compatibility,
            Some("verified" | "checked" | "structurally_compatible")
        ) {
            let reason = if matches!(compatibility, Some("incompatible" | "failed_here")) {
                "engine_incompatible"
            } else {
                "engine_unknown"
            };
            return self.record_waits(&record, "engine_compatible", reason);
        }
        if !(self.home_lock)()? {
            return self.record_waits(&record, "single_owner", "home_lock_unavailable");
        }
        let id = text_field(&record, "record_id")?.to_owned();
        if self.store.others_in_flight(&thread, &id)? != 0 {
            return self.record_waits(&record, "submission_safe", "other_recovery_in_flight");
        }
        match self.projection_now(&thread) {
            Some(true) => {}
            Some(false) => return self.record_waits(&record, "identity", "projection_stale"),
            None => return self.record_waits(&record, "identity", "projection_table_missing"),
        }
        let latest = self.source.latest(&thread)?;
        if let Some((movement, gate, reason)) = self.not_ones_own(&record, latest.as_ref())? {
            return self.record_told(&record, movement, Some((gate, reason)));
        }
        let app = self.backend.app_for_thread(&thread)?;
        if !pyval::truthy(&app) {
            let reason = self.no_app_reason();
            return self.record_waits(&record, "thread_available", &reason);
        }
        let loaded = self.backend.loaded(&thread, &app)?;
        if pyval::text(&loaded) != Some("loaded") {
            let reason = if pyval::text(&loaded) == Some("notLoaded") {
                "notLoaded"
            } else {
                "loaded_state_unknown"
            };
            return self.record_waits(&record, "thread_available", reason);
        }
        if self
            .source
            .foreign_queued(&thread, &Engine::record_proof(&record)?)?
            != 0
        {
            return self.record_waits(&record, "no_newer_user_work", "user_input_queued");
        }
        if self.offline() {
            return self.record_waits(&record, "usage", power::OFFLINE);
        }
        self.backend.usage_about(&thread);
        let available = available_of(&self.usage()?)?;
        if !matches!(available, Value::Bool(true)) {
            let reason = if matches!(available, Value::Bool(false)) {
                "usage_unavailable"
            } else {
                "usage_unknown"
            };
            return self.record_waits(&record, "usage", reason);
        }
        self.dispatch_record(record, &app, latest.as_ref().ok_or("SourceError")?)
    }

    /// `_record_would_send(record)`: observe only - the line that says one would have been sent now, once a process.
    fn record_would_send(&mut self, record: &Map) -> Result<(), Fault> {
        let id = text_field(record, "record_id")?.to_owned();
        if self.records_noted.contains(&id) {
            return Ok(());
        }
        if self.records_noted.len() >= NOTED_LIMIT {
            self.records_noted.clear();
        }
        self.records_noted.insert(id);
        let thread = text_field(record, "thread_id")?.to_owned();
        self.log(Some(&thread), "plug_record_would_send", Value::Null);
        Ok(())
    }

    /// `dispatch(record, app, None, None, record=True)`: P5 asked, the record carried marker-free or not, its own claim
    /// and pre-send look, and the one send inside `record_guard`. Never on a worker (P12 pools core's own alone).
    fn dispatch_record(&mut self, record: Map, app: &Value, latest: &Map) -> Result<(), Fault> {
        let lock = self.dispatch_lock.clone();
        let held = lock.as_ref().map(|lock| lock.lock());
        let record = Rec::from_row(record);
        let sender = self.plug.sender(record.whole());
        let carrier = match sender {
            Sender::Backend if !self.backend.queue_ready() => {
                return self.record_waits(record.row(), "engine_compatible", "engine_incompatible");
            }
            Sender::Backend => Carrier::Backend,
            Sender::Channel { .. } => Carrier::Channel,
        };
        let carried = self.record_carried(record, carrier)?;
        let current = carried.row();
        let Some((thread, words, now)) = self.record_claim(current, carrier, app)? else {
            return Ok(());
        };
        let client = Engine::record_client(current)?;
        drop(held);
        let response = {
            let guard = RecordGuard {
                engine: self,
                app,
                latest,
                record: current,
                now,
                channel: carrier == Carrier::Channel,
                opening: std::cell::Cell::new(carrier == Carrier::Channel),
                check_age: Default::default(),
                usage: Default::default(),
                idle: Default::default(),
            };
            let words = Str::from(words.as_str());
            let sent = car_scheduler::caught(|| match &sender {
                Sender::Backend => self.backend.send(&thread, &words, &guard),
                Sender::Channel { channel, .. } => {
                    guarded_send(channel.as_ref(), &thread, &words, client.as_deref(), &guard)
                }
            });
            match sent.ok().and_then(|v| v.into_object().ok()) {
                Some(response) => response,
                _ => crate::py::row(vec![("outcome", Value::from("unknown"))]),
            }
        };
        let _held = lock.as_ref().map(|lock| lock.lock());
        self.source.discard_snapshot(&thread);
        if self.record_sent(carried, &response, &thread).is_err() {
            self.log(Some(&thread), "post_send_bookkeeping_failed", Value::Null);
        }
        Ok(())
    }

    /// `_record_claim(record, sender, app)`: (conversation, words, the guard's time) for the one send, or None where
    /// it waits, was handed back or was sent already.
    fn record_claim(
        &mut self,
        record: &Map,
        carrier: Carrier,
        app: &Value,
    ) -> Result<Option<(String, String, f64)>, Fault> {
        if (carrier == Carrier::Backend) != Engine::record_client(record)?.is_none() {
            // A channel the plug named carries only a person's message marker-free, and that message only through it.
            self.record_waits(record, "submission_safe", HELD)?;
            return Ok(None);
        }
        let now = self.now();
        let quiet = self.quiet_until(now)?;
        let (claimed, gate, reason) = self.store.reserve_record(record, now, &self.plug, quiet)?;
        if !claimed {
            self.record_waits(
                record,
                gate.as_deref().unwrap_or_default(),
                reason.as_deref().unwrap_or_default(),
            )?;
            return Ok(None);
        }
        // A look that could not be made is one that failed: the claim is handed back.
        let looked = match self.record_problem_replaced.as_mut() {
            Some(replaced) => replaced(record, app).map_err(Fault::from_class),
            None => self.record_problem(record, app),
        };
        let problem = looked.unwrap_or(Some((
            RecordMove::Released,
            "submission_safe",
            "released_before_send",
        )));
        let thread = text_field(record, "thread_id")?.to_owned();
        if let Some((movement, gate, reason)) = problem {
            self.record_told(record, movement, Some((gate, reason)))?;
            self.log(Some(&thread), "plug_record_released", Value::Null);
            return Ok(None);
        }
        self.log(Some(&thread), "plug_record_send_started", Value::Null);
        let words = Engine::record_words(record)?;
        Ok(Some((thread, words, self.now())))
    }

    /// `self._record_problem(record, app)` called by name (S4.2's scenario proxy): car-engine's own look.
    pub fn record_problem_own(
        &mut self,
        record: &Map,
        app: &Value,
    ) -> Py<Option<(RecordMove, &'static str, &'static str)>> {
        self.record_problem(record, app)
            .map_err(|fault| fault.class())
    }

    /// `_record_problem(record, app)`: the last look before the one send - (move, gate, reason) to tell, or None.
    fn record_problem(
        &mut self,
        record: &Map,
        app: &Value,
    ) -> Result<Option<(RecordMove, &'static str, &'static str)>, Fault> {
        let thread = text_field(record, "thread_id")?.to_owned();
        self.source.discard_snapshot(&thread);
        self.source.begin_last_look();
        let now = self.now();
        let settings = self.store.settings()?;
        if !pyval::truthy(get(&settings, "enabled"))
            || self.managed.disable_auto_resume
            || self.observing(&settings)
            || !self.store.thread_enabled(&thread)?
            || self.quiet_until(now)?.is_some()
        {
            return Ok(Some((
                RecordMove::Released,
                "consent",
                "released_before_send",
            )));
        }
        if !crate::py::eq(&self.backend.app_for_thread(&thread)?, app)
            || pyval::text(&self.backend.loaded(&thread, app)?) != Some("loaded")
        {
            return Ok(Some((
                RecordMove::Released,
                "thread_available",
                "loaded_recheck_failed",
            )));
        }
        self.backend.usage_about(&thread);
        if !matches!(available_of(&self.usage()?)?, Value::Bool(true)) {
            return Ok(Some((
                RecordMove::Released,
                "usage",
                "usage_recheck_failed",
            )));
        }
        if self.projection_now(&thread) != Some(true) {
            return Ok(Some((RecordMove::Released, "identity", "projection_stale")));
        }
        if let Some((movement, gate, reason)) =
            self.not_ones_own(record, self.source.latest(&thread)?.as_ref())?
        {
            let movement = if movement == RecordMove::Waiting {
                RecordMove::Released
            } else {
                movement
            };
            return Ok(Some((movement, gate, reason)));
        }
        let proof = Engine::record_proof(record)?;
        if self.source.foreign_queued(&thread, &proof)? != 0 {
            return Ok(Some((
                RecordMove::Released,
                "no_newer_user_work",
                "user_input_queued",
            )));
        }
        let presence = self.source.marker_presence(&thread, &proof)?;
        if pyval::truthy(get(&presence, "history")) || pyval::truthy(get(&presence, "queue")) {
            return Ok(Some((
                RecordMove::Sent,
                "submission_safe",
                "duplicate_owner",
            )));
        }
        if !(self.home_lock)()? {
            return Ok(Some((
                RecordMove::Released,
                "single_owner",
                "home_lock_unavailable",
            )));
        }
        Ok(None)
    }

    /// `_record_sent(record, response)`: a launch the guard refused hands it back (RELEASED), a process that never
    /// started waits again (NOT_STARTED), anything else is sent (SENT), never sent again.
    fn record_sent(&mut self, mut record: Rec, response: &Map, thread: &str) -> Result<(), Fault> {
        let movement = if pyval::text(get(response, "outcome")) == Some("not_started") {
            if matches!(
                pyval::text(get(response, "error_code")),
                Some("queue_consent_refused" | "engine_incompatible")
            ) {
                RecordMove::Released
            } else {
                RecordMove::NotStarted
            }
        } else {
            RecordMove::Sent
        };
        let queue_id = match (movement, get(response, "queue_id")) {
            (RecordMove::Sent, Value::Str(queue)) => Value::Str(queue.clone()),
            _ => Value::Null,
        };
        record.set("queue_id", queue_id);
        self.tell_move(&record, movement)?;
        if movement == RecordMove::Sent {
            // Remembered from its send, so a Pause before the next tick that watches it takes it back too (H4).
            let at = self.now();
            record.set("state", Value::from(IN_FLIGHT_RECORD));
            self.keep_words_sent(record.row());
            record.set("words", Value::Null);
            record.set("sent_at", Value::Float(at));
            record.set("withdraw", Value::Bool(false));
            let id = Str::from(text_field(record.row(), "record_id")?);
            self.flying().insert(id, Value::Object(record.into_row()));
        }
        let line = match movement {
            RecordMove::Released => "plug_record_released",
            RecordMove::NotStarted => "plug_record_not_started",
            _ => "plug_record_sent",
        };
        self.log(Some(thread), line, Value::Null);
        Ok(())
    }

    /// `_watch_record(record)`: a record of the plug's in flight - delivered, handed over, taken back, kept while Codex
    /// holds it, or unproven a day after it was sent or last seen in Codex's queue.
    pub(crate) fn watch_record(&mut self, record: &Map, replacing: bool) -> Result<(), Fault> {
        let thread = text_field(record, "thread_id")?.to_owned();
        let proof = Engine::record_proof(record)?;
        let queue_id = field(record, "queue_id")?.clone();
        let queued = match &queue_id {
            Value::Null => None,
            other => {
                let queue = pyval::text(other).ok_or("TypeError")?;
                Some(self.source.queue_row(&thread, queue, &proof)?)
            }
        };
        let exists = match &queued {
            Some(found) if !found.is_empty() => pyval::truthy(field(found, "exists")?),
            _ => false,
        };
        if exists && !pyval::truthy(field(queued.as_ref().ok_or("KeyError")?, "has_marker")?) {
            // Somebody edited it in Codex's queue: it is theirs now.
            return self.record_told(record, RecordMove::HandedOver, None);
        }
        // One whose queue id is not known - lost at a restart, or never told by the send - is asked for as well.
        let unreceipted = matches!(queue_id, Value::Null)
            .then(|| self.source.queued_rows(&thread, &proof))
            .transpose()?;
        let held = exists || unreceipted.as_ref().is_some_and(|items| !items.is_empty());
        let deleted = self.pending_delete(record, held)?;
        if held && self.take_back(record, replacing, unreceipted.as_deref(), queued.as_ref())? {
            return Ok(());
        }
        // Neither a matching turn nor a history outage can veto the stop above.
        if !self.source.marker_rows(&thread, &proof)?.is_empty() {
            if record.get("purpose").and_then(pyval::text) == Some(RecordPurpose::WrapUp.as_str()) {
                let marker = text_field(record, "marker")?.to_owned();
                let kept = self.wrap_up_markers().entry(thread.clone()).or_default();
                keep_newest(kept, marker);
            }
            return self.record_told(record, RecordMove::Delivered, None);
        }
        if let Some(why) = deleted {
            return self.withdrawn(record, why);
        }
        if held {
            // Codex holds it with its marker: watched, never sent again, and never unproven while it is there.
            let at = self.now();
            let id = text_field(record, "record_id")?.to_owned();
            let kept = with(record, vec![("seen_at", Value::Float(at))]);
            self.flying()
                .insert(Str::from(id.as_str()), Value::Object(kept));
            return Ok(());
        }
        let sent = field(record, "sent_at")?.clone();
        if !matches!(sent, Value::Null) {
            let seen = match record.get("seen_at") {
                Some(seen) if pyval::truthy(seen) => seen.clone(),
                _ => sent.clone(),
            };
            let since = pyval::Num::of(&later_of(&sent, &seen)?)
                .ok_or("TypeError")?
                .as_f64();
            if self.now() - since >= self.options.unknown_reconcile_window_seconds {
                return self.record_told(record, RecordMove::Unproven, None);
            }
        }
        Ok(())
    }
}

/// `usage.get("available")`: AttributeError where usage is not a mapping.
fn available_of(usage: &Value) -> Result<Value, Fault> {
    match usage {
        Value::Object(usage) => Ok(get(usage, "available").clone()),
        _ => Err(Fault::from_class("AttributeError")),
    }
}
