//! `Runtime.moved` (P14) and its tripwires (`runtime.py`).

use car_machine::json::Value;
use car_policy::classify::gates::{PASS, RESEND_RETURNED, decode_gates};
use car_policy::plug::Point;

use super::ask::{StrValue, own_record};
use super::{
    NOT_DELIVERED_ON_OPEN, Py, Runtime, SUBMITTING, WITHDRAWN_UNCONFIRMED, caught, field, key_of,
    object,
};
use crate::engine::foropen::CAPABILITY as QUEUE_FOR_OPEN;
use crate::engine::sessions::CAPABILITY as OTHER_SESSIONS;
use crate::engine::silent::CAPABILITY as SILENT;
use crate::vocabulary::{ArmingState, JournalCode, OffReason, OverrideKind};

/// core's shown reason for a P23 take-back (car-machine's beta vocabulary, seat GF1).
const CHANNEL_NOT_TAKEN: &str = car_machine::vocab_beta::CHANNEL_NOT_TAKEN;

/// `RECORD_MOVES`.
const RECORD_MOVES: &[&str] = car_policy::plug::vocab_gen::domain_plug::RECORD_MOVES;

/// `MOVE_CODES`: what each move of a record of the edition's own is counted as, in its capability's own words.
fn move_code(movement: &str) -> Option<&'static str> {
    match movement {
        "sent" => Some("sent"),
        "delivered" => Some("delivered"),
        "unproven" => Some("unknown"),
        "not_started" => Some("not_started"),
        _ => None,
    }
}

impl Runtime {
    /// `moved(record, state)`: P14 - core has moved `record` to `state`.
    pub fn moved(&self, record: &Value, state: &str) -> Py<()> {
        if self.registry.is_empty() {
            return Ok(());
        }
        if state == "session_withdrawn" {
            // A private receipt only after release, without repeating the other move handlers.
            if field(record, "withdraw_reason").as_str_value() == Some(NOT_DELIVERED_ON_OPEN)
                && field(record, "last_error").as_str_value() == Some("session_expired")
                && car_machine::pyval::truthy(field(record, "withdraw_deleted"))
            {
                self.host_end(record, true);
            }
            return Ok(());
        }
        if state == RESEND_RETURNED {
            // Nothing left, so no capability owes a proof for it. Where the entry cannot be taken back, the record is
            // never sent once more: the safe side.
            let _ = self.state.return_resend(
                field(record, "interruption_id"),
                field(record, "submitted_at"),
            );
            self.verify_moved(record, "submission_unknown");
            return Ok(());
        }
        if own_record(record) && RECORD_MOVES.contains(&state) {
            return if self.parts.owns_flights() {
                self.record_moved(record, state)
            } else {
                Ok(())
            };
        }
        if state == SUBMITTING && object(record).is_some() {
            self.pooled_acted(record)?;
            self.words_sent(record);
        }
        if self.not_delivered_on_open(record, state)?
            || self.not_dispatched_by_session(record, state)
            || self.refused_by_codex()
        {
            self.states(true, &[]);
        }
        if (state == "turn_started"
            || state == WITHDRAWN_UNCONFIRMED
            || car_machine::vocab_gen::domain_states::TERMINAL.contains(&state))
            && decode_gates(field(record, "gate_eval"))
                .get("thread_available")
                .is_some_and(|gate| {
                    gate.1 == car_policy::classify::vocab_gen::domain_gates::SESSION
                })
        {
            self.host_end(record, false);
        }
        if self.arming().moved(record, state) {
            self.states(true, &[]);
        }
        self.verify_moved(record, state);
        Ok(())
    }

    /// P14 handed on to the codes that answer at P23 (v0.6.27 beta, seat GF2; no reference): the Goal try learns what
    /// core did with the item it queued (GOAL-FALLBACK-DESIGN 2.3 E5-E8). A code already made is told; one not yet made
    /// is made only where its capability last stood on or watched, or for a row a P23 take-back moved (after a restart
    /// no P23 is asked of a row already taken back, and its entry in `goaltries.json` waits for this move). Nothing new
    /// is read to decide, so every v0.6.26 row moves as it did. What it answers is not read and never trips it.
    fn verify_moved(&self, record: &Value, state: &str) {
        for definition in self.registry.at(Point::Verify) {
            let made = self.code.borrow().contains_key(&definition.id);
            if !made
                && self.standing(&definition.id) == ArmingState::Off
                && !Self::channel_taken_back(record)
            {
                continue;
            }
            let _ = self.call_own(definition, |code| code.moved(record, state));
        }
    }

    /// A row core took back because the Goal try's P23 said Codex did not take it in time (`last_error`
    /// `channel_not_taken`, seat GF1): stored as `not_delivered_on_open` like a queue_for_open or other_sessions
    /// take-back, but neither of theirs (v0.6.26 never writes that reason). A row read from the store says so itself.
    fn channel_taken_back(record: &Value) -> bool {
        field(record, "last_error").as_str_value() == Some(CHANNEL_NOT_TAKEN)
    }

    /// [`Self::channel_taken_back`], or - for the record core tells P14 at the take-back itself, which is the row as
    /// it was plus the stored `withdraw_reason` and no shown reason (v0.6.15-beta's shape, kept) - a code that answers
    /// at P23 saying the take-back is its own (the Goal try's entry is TAKING_BACK). Only a code already made is asked:
    /// the one that answered P23 in this process is.
    fn taken_back_by_a_try(&self, record: &Value) -> bool {
        if Self::channel_taken_back(record) {
            return true;
        }
        self.registry
            .at(Point::Verify)
            .into_iter()
            .any(|definition| {
                self.code.borrow().contains_key(&definition.id)
                    && matches!(
                        self.call_own(definition, |code| code.taking_back(record).map(Ok)),
                        Ok(Some(Ok(true)))
                    )
            })
    }

    /// v0.6.27 beta.2 (seat nt-c; NARROW-TRY-DESIGN 2.3 "PQ"): what a queued message that went by Codex's own queue
    /// behind a running turn (After this turn, or "Add it to Codex's queue now") came to on the Codex in force, kept in
    /// `localproof.json` for `prompt_queue.after_turn`: delivered VERIFIED, unknown UNKNOWN; every other end (cancelled,
    /// taken back by a Pause, superseded, handed over) counts nothing. Only where this PC keeps local evidence
    /// (`Arming::local_standing`: never a v0.6.26 world) and MT is not settled on that Codex (no PASS, no FAIL made on
    /// it); written after core's move, outside every state transaction. Nothing here changes what is sent.
    fn after_turn_seen(&self, moved: &crate::state::sql::Row, movement: &str) {
        use crate::engine::localproof::LocalProof;
        use crate::proof::{Route, Standing};
        let Some(outcome) = crate::engine::promptqueue::after_turn_outcome(moved, movement) else {
            return;
        };
        let Some(here) = self
            .arming()
            .local_standing(crate::vocabulary::Measurement::Mt)
        else {
            return;
        };
        let (Some(engine), Standing::FailElsewhere | Standing::Unsettled) =
            (here.engine.as_deref(), here.standing)
        else {
            return;
        };
        LocalProof::shared(&self.paths).record_outcome(
            Route::PromptQueueAfterTurn,
            engine,
            outcome,
            self.now(),
        );
    }

    /// `_words_sent(record)` (v0.6.18): a claim that carried a capability's words committed - it is told so.
    fn words_sent(&self, record: &Value) {
        let texted = self
            .texted
            .borrow_mut()
            .remove(&key_of(record))
            .unwrap_or_default();
        for capability in texted {
            let Some(definition) = self.registry.get(&capability) else {
                continue;
            };
            // Nothing kept on a raise: the lines are told again at the next send.
            let _ = self.call_own(definition, |code| code.words_sent(record));
        }
    }

    /// `_pooled_acted(record)` (v0.6.17): a claim that pooled `record` committed - the capability at P12 acted.
    fn pooled_acted(&self, record: &Value) -> Py<()> {
        let pooled = self
            .pooled
            .borrow_mut()
            .remove(&key_of(record))
            .unwrap_or_default();
        for capability in pooled {
            if let Some(definition) = self.registry.get(&capability) {
                self.once(
                    JournalCode::Acted,
                    definition,
                    Point::Concurrency,
                    Point::Concurrency.as_str(),
                    Some(record),
                )?;
            }
        }
        Ok(())
    }

    /// `_not_delivered_on_open(record, state)`: core took back a continuation queued for opening because Codex did not
    /// run it when the conversation was opened - the capability whose override queued it turns off (or, kept on, notes).
    fn not_delivered_on_open(&self, record: &Value, state: &str) -> Py<bool> {
        if state != WITHDRAWN_UNCONFIRMED
            || object(record).is_none()
            || field(record, "withdraw_reason").as_str_value() != Some(NOT_DELIVERED_ON_OPEN)
            || self.taken_back_by_a_try(record)
            || object(record).is_some_and(car_engine::Engine::to_session)
        {
            return Ok(false);
        }
        let Some(found) = caught(self.state.override_of(
            field(record, "interruption_id"),
            &Value::Str(QUEUE_FOR_OPEN.into()),
        ))?
        else {
            return Ok(false);
        };
        let Some(found) = found else {
            return Ok(false);
        };
        if found.get("kind").and_then(|kind| kind.as_str_value())
            != Some(OverrideKind::QueueForOpen.as_str())
        {
            return Ok(false);
        }
        Ok(self
            .arming()
            .trip(QUEUE_FOR_OPEN, OffReason::NotDeliveredOnOpen)
            .unwrap_or(false))
    }

    /// `_not_dispatched_by_session(record, state)`: a continuation another Codex session held did not take it within
    /// the delivery window - other_sessions turns off (or, kept on, notes).
    fn not_dispatched_by_session(&self, record: &Value, state: &str) -> bool {
        if state != WITHDRAWN_UNCONFIRMED
            || object(record).is_none()
            || field(record, "withdraw_reason").as_str_value() != Some(NOT_DELIVERED_ON_OPEN)
            || self.taken_back_by_a_try(record)
        {
            return false;
        }
        let gates = decode_gates(field(record, "gate_eval"));
        let Some(gate) = gates.get("thread_available") else {
            return false;
        };
        if gate.0 != PASS || gate.1 != car_policy::classify::vocab_gen::domain_gates::SESSION {
            return false;
        }
        if car_machine::pyval::truthy(field(record, "session_delete_unknown"))
            // A bound Agents submission gets its own receipt at settlement.
            || car_engine::tosession::session_owner(field(record, "gate_eval")).is_some()
            || self.host_end(record, true)
        {
            return false;
        }
        self.arming()
            .trip(OTHER_SESSIONS, OffReason::NotDispatchedBySession)
            .unwrap_or(false)
    }

    /// `_rearmed_silent()`: silent_continuation turned on again since REFUSED_BY_CODEX turned it off is asked again.
    pub(super) fn rearmed_silent(&self) {
        let Some(tripped) = self.refused_tripped.get() else {
            return;
        };
        let since = self.since_of(crate::engine::silent::CAPABILITY).flatten();
        if self.standing(crate::engine::silent::CAPABILITY) == ArmingState::Armed
            && since.is_some_and(|since| since >= tripped)
        {
            self.parts.clear_refusal();
            self.refused_tripped.set(None);
        }
    }

    /// `_refused_by_codex()`: a route met Codex refusing a turn with no input - silent_continuation turns off, once.
    fn refused_by_codex(&self) -> bool {
        if !self.parts.refused_empty()
            || self.refused_tripped.get().is_some()
            || self.registry.get(SILENT).is_none()
        {
            return false;
        }
        self.refused_tripped.set(Some(self.now()));
        self.arming()
            .trip(SILENT, OffReason::RefusedByCodex)
            .unwrap_or(false)
    }

    /// `_record_moved(record, move)`: P14 for a record of the edition's own - its rule and record as core says they
    /// are now, counted in its capability's words, and (unproven a day after it was sent) its capability turned off.
    fn record_moved(&self, record: &Value, movement: &str) -> Py<()> {
        let at = || Value::Float(self.now());
        let word = Value::Str(movement.into());
        let id = field(record, "record_id");
        let moved = (|| -> Result<Option<crate::state::sql::Row>, crate::state::Error> {
            self.faulted("record_moved")?;
            // A test's replacement of the reference's `AdvancedState.record_moved` answers first (crate::asked; never in
            // the product): its raise as the state's (a StateError and its kin are caught below, any other goes on),
            // its None as no record of the edition's; a row it hands is not carried, the state's own write answers.
            let replaced = crate::asked::ask(
                "state.record_moved",
                &[
                    id.clone(),
                    word.clone(),
                    field(record, "gate").clone(),
                    field(record, "reason").clone(),
                    at(),
                    field(record, "queue_id").clone(),
                ],
            );
            let mut moved = match replaced {
                Some(Err(class)) => {
                    return Err(match class.as_str() {
                        "StateError" | "StaleGeneration" | "Refused" | "SteerRefused" => {
                            crate::state::Error::state(class)
                        }
                        other => crate::state::Error::Python(
                            crate::control::resets::class_of(other),
                            String::new(),
                        ),
                    });
                }
                Some(Ok(Value::Null)) => None,
                _ => self.state.record_moved(
                    id,
                    &word,
                    field(record, "gate"),
                    field(record, "reason"),
                    &at(),
                    field(record, "queue_id"),
                )?,
            };
            if moved.is_none() {
                moved =
                    self.state
                        .continuation_moved(id, &word, &at(), field(record, "queue_id"))?;
            }
            if moved.is_none() {
                moved = self.state.prompt_moved(
                    id,
                    &word,
                    &at(),
                    field(record, "queue_id"),
                    field(record, "gate"),
                    field(record, "reason"),
                )?;
            }
            if moved.is_none() {
                moved = self.state.chat_queue_moved(
                    id,
                    &word,
                    field(record, "reason"),
                    &at(),
                    field(record, "queue_id"),
                )?;
            }
            Ok(moved)
        })();
        // Repaired from the next P2 where the state refuses.
        let Some(Some(moved)) = caught(moved)? else {
            return Ok(());
        };
        if let Some(code) = move_code(movement) {
            let capability = moved.get("capability").cloned().unwrap_or(Value::Null);
            caught(
                self.state
                    .counted(&capability, &Value::Str(code.into()), &at()),
            )?;
        }
        self.follow_move(&moved, movement);
        Ok(())
    }

    /// What follows a move the state has written and counted: kept as evidence, and the capability's trip or its Keep on.
    pub(super) fn follow_move(&self, moved: &crate::state::sql::Row, movement: &str) {
        let capability = moved.get("capability").cloned().unwrap_or(Value::Null);
        if capability.as_str_value() == Some(crate::engine::promptqueue::CAPABILITY) {
            self.after_turn_seen(moved, movement);
        }
        if car_machine::pyval::truthy(moved.get("trip").unwrap_or(&Value::Null))
            && let Some(capability) = capability.as_str_value()
        {
            let _ = self.arming().trip(capability, OffReason::SubmissionUnknown);
            self.states(true, &[]);
        }
    }
}
