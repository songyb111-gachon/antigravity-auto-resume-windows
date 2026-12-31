//! What a test made a state method raise, for the advanced proxy (seat S7.2a3): `patch.object(runtime.state, "arming",
//! side_effect=StateError(...))` reaches car-adv's runtime as a name in [`Faults`], and every call the runtime and its
//! `Arming` make of that method raises the state's fault instead (`StateError`) - what the reference meets when the
//! test's mock raises. In the product [`Faulted`] raises only exceptions outside the StateError family, before Arming can handle a refusal.

use std::collections::BTreeMap;
use std::sync::Arc;

use car_machine::json::Value;

use crate::seam::{
    ArmRow, ContinuationRow, Meta, Move, OverrideRow, ResetRule, StateFault, StatePort, StateResult,
};
use crate::vocabulary::{
    Actor, ArmingState, ArmingWarning, ContinuationReason, OffReason, OptionKey, OverrideKind,
    PromptReason, RuleReason, RuleState, SteerReason, WordingKey,
};

use crate::state::faults::Faults;

/// The state as `Arming` reaches it: the runtime's own, with the methods [`Faults`] names raising.
/// Production owns the state through an Arc. A test may lend its scripted port instead.
pub struct Faulted<P> {
    pub inner: P,
    pub faults: Arc<Faults>,
}

impl<P> Faulted<P> {
    fn check(&self, method: &str) -> StateResult<()> {
        if self.faults.raises(method) {
            return Err(StateFault::State);
        }
        Ok(())
    }
}

impl<P> StatePort for Faulted<P>
where
    P: std::ops::Deref,
    P::Target: StatePort,
{
    fn arming(&self) -> StateResult<Vec<(String, ArmRow)>> {
        self.check("arming")?;
        StateFault::or_raise(self.inner.arming())
    }

    fn meta(&self) -> StateResult<Meta> {
        self.check("meta")?;
        StateFault::or_raise(self.inner.meta())
    }

    fn ever_moved(&self, capability: &str) -> StateResult<bool> {
        self.check("ever_moved")?;
        StateFault::or_raise(self.inner.ever_moved(capability))
    }

    #[allow(clippy::too_many_arguments)]
    fn move_to(
        &self,
        capability: &str,
        state: ArmingState,
        actor: Actor,
        reason: Option<OffReason>,
        revision: Option<&Value>,
        engine_version: Option<&str>,
        warnings: Option<&[ArmingWarning]>,
        generation: Option<i64>,
        at: f64,
    ) -> StateResult<(bool, i64)> {
        self.check("move_to")?;
        if let Some(replaced) = self.faults.replacement("move_to") {
            let word = |text: &str| Value::Str(text.into());
            let mut keywords: Vec<(&'static str, Value)> = vec![
                ("capability", word(capability)),
                ("state", word(state.as_str())),
                ("actor", word(actor.as_str())),
            ];
            if let Some(reason) = reason {
                keywords.push(("reason", word(reason.as_str())));
            }
            if let Some(revision) = revision {
                keywords.push(("revision", revision.clone()));
            }
            if let Some(version) = engine_version {
                keywords.push(("engine_version", word(version)));
            }
            if let Some(warnings) = warnings {
                let said = warnings.iter().map(|each| word(each.as_str())).collect();
                keywords.push(("warnings", Value::Array(said)));
            }
            if let Some(generation) = generation {
                keywords.push(("generation", Value::from(generation)));
            }
            keywords.push(("at", Value::Float(at)));
            let answer = StateFault::or_raise(replaced("move", keywords))?;
            let Value::Array(pair) = &answer else {
                return Err(StateFault::State);
            };
            let moved = matches!(pair.first(), Some(Value::Bool(true)));
            let after = match pair.get(1) {
                Some(Value::Int(number)) => number.as_i64().unwrap_or(0),
                _ => 0,
            };
            return Ok((moved, after));
        }
        StateFault::or_raise(self.inner.move_to(
            capability,
            state,
            actor,
            reason,
            revision,
            engine_version,
            warnings,
            generation,
            at,
        ))
    }

    fn move_set(
        &self,
        moves: &[Move],
        actor: Actor,
        generation: i64,
        at: f64,
        keep: &[String],
    ) -> StateResult<(i64, i64)> {
        self.check("move_set")?;
        StateFault::or_raise(self.inner.move_set(moves, actor, generation, at, keep))
    }

    fn all_off(&self, actor: Actor, reason: OffReason, at: f64) -> StateResult<(i64, i64)> {
        self.check("all_off")?;
        StateFault::or_raise(self.inner.all_off(actor, reason, at))
    }

    fn set_keep_on(
        &self,
        capability: &str,
        keep_on: bool,
        send_again: bool,
        actor: Actor,
        generation: Option<i64>,
        at: f64,
    ) -> StateResult<i64> {
        self.check("set_keep_on")?;
        StateFault::or_raise(
            self.inner
                .set_keep_on(capability, keep_on, send_again, actor, generation, at),
        )
    }

    fn send_again_off(&self, capability: &str, reason: OffReason, at: f64) -> StateResult<bool> {
        self.check("send_again_off")?;
        StateFault::or_raise(self.inner.send_again_off(capability, reason, at))
    }

    fn note_kept(&self, capability: &str, reason: OffReason, at: f64) -> StateResult<bool> {
        self.check("note_kept")?;
        StateFault::or_raise(self.inner.note_kept(capability, reason, at))
    }

    fn set_global_hourly(
        &self,
        value: i64,
        generation: i64,
        actor: Actor,
        at: f64,
    ) -> StateResult<i64> {
        self.check("set_global_hourly")?;
        StateFault::or_raise(self.inner.set_global_hourly(value, generation, actor, at))
    }

    fn spends_since(&self, capability: &str, since: f64) -> StateResult<Vec<(String, Vec<f64>)>> {
        self.check("spends_since")?;
        StateFault::or_raise(self.inner.spends_since(capability, since))
    }

    fn open_overrides(&self, kind: OverrideKind) -> StateResult<Vec<OverrideRow>> {
        self.check("open_overrides")?;
        StateFault::or_raise(self.inner.open_overrides(kind))
    }

    fn use_override(&self, key: &str, capability: &str, at: f64) -> StateResult<()> {
        self.check("use_override")?;
        StateFault::or_raise(self.inner.use_override(key, capability, at))
    }

    fn resent(&self, key: &str) -> StateResult<bool> {
        self.check("resent")?;
        StateFault::or_raise(self.inner.resent(key))
    }

    fn payers(&self, key: &str, claimed_at: Option<f64>) -> StateResult<Vec<(String, Vec<f64>)>> {
        self.check("payers")?;
        StateFault::or_raise(self.inner.payers(key, claimed_at))
    }

    fn reset_rules(&self) -> StateResult<Vec<ResetRule>> {
        self.check("reset_rules")?;
        StateFault::or_raise(self.inner.reset_rules())
    }

    fn end_rule(
        &self,
        rule_id: &Value,
        state: RuleState,
        reason: RuleReason,
        at: f64,
    ) -> StateResult<()> {
        self.check("end_rule")?;
        StateFault::or_raise(self.inner.end_rule(rule_id, state, reason, at))
    }

    fn reading_has_credits(&self) -> StateResult<bool> {
        self.check("reading_has_credits")?;
        StateFault::or_raise(self.inner.reading_has_credits())
    }

    fn clear_reading(&self) -> StateResult<()> {
        self.check("clear_reading")?;
        StateFault::or_raise(self.inner.clear_reading())
    }

    fn end_prompts(&self, reason: PromptReason, at: f64) -> StateResult<()> {
        self.check("end_prompts")?;
        StateFault::or_raise(self.inner.end_prompts(reason, at))
    }

    fn end_requested_steers(&self, reason: SteerReason, at: f64) -> StateResult<()> {
        self.check("end_requested_steers")?;
        StateFault::or_raise(self.inner.end_requested_steers(reason, at))
    }

    fn continuations_pending(&self) -> StateResult<Vec<ContinuationRow>> {
        self.check("continuations_pending")?;
        StateFault::or_raise(self.inner.continuations_pending())
    }

    fn end_continuations(
        &self,
        reason: ContinuationReason,
        capability: &str,
        at: f64,
    ) -> StateResult<()> {
        self.check("end_continuations")?;
        StateFault::or_raise(self.inner.end_continuations(reason, capability, at))
    }

    fn options(&self, capability: &str) -> StateResult<BTreeMap<OptionKey, i64>> {
        self.check("options")?;
        StateFault::or_raise(self.inner.options(capability))
    }

    fn wordings(&self, capability: &str) -> StateResult<BTreeMap<WordingKey, Option<String>>> {
        self.check("wordings")?;
        StateFault::or_raise(self.inner.wordings(capability))
    }

    fn set_option(
        &self,
        capability: &str,
        key: &Value,
        value: &Value,
        generation: &Value,
        actor: Actor,
        at: f64,
    ) -> StateResult<i64> {
        self.check("set_option")?;
        StateFault::or_raise(
            self.inner
                .set_option(capability, key, value, generation, actor, at),
        )
    }

    fn set_wording(
        &self,
        capability: &str,
        key: &Value,
        words: &Value,
        generation: &Value,
        actor: Actor,
        at: f64,
    ) -> StateResult<i64> {
        self.check("set_wording")?;
        StateFault::or_raise(
            self.inner
                .set_wording(capability, key, words, generation, actor, at),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn add_rule(
        &self,
        tag: &Value,
        status_from: &Value,
        status_to: &Value,
        category: &Value,
        generation: &Value,
        actor: Actor,
        at: f64,
    ) -> StateResult<(Value, i64)> {
        self.check("add_rule")?;
        StateFault::or_raise(self.inner.add_rule(
            tag,
            status_from,
            status_to,
            category,
            generation,
            actor,
            at,
        ))
    }

    fn remove_rule(
        &self,
        rule: &Value,
        generation: &Value,
        actor: Actor,
        at: f64,
    ) -> StateResult<i64> {
        self.check("remove_rule")?;
        StateFault::or_raise(self.inner.remove_rule(rule, generation, actor, at))
    }

    fn rules(&self) -> StateResult<Vec<Value>> {
        self.check("rules")?;
        StateFault::or_raise(self.inner.rules())
    }

    fn rule_hits(&self, since: f64) -> StateResult<Vec<(Value, i64)>> {
        self.check("rule_hits")?;
        StateFault::or_raise(self.inner.rule_hits(since))
    }

    fn failure_samples(&self, since: f64) -> StateResult<Vec<Value>> {
        self.check("failure_samples")?;
        StateFault::or_raise(self.inner.failure_samples(since))
    }

    fn aggregated(&self, samples: &[Value]) -> StateResult<Value> {
        StateFault::or_raise(self.inner.aggregated(samples))
    }

    fn tag_is_valid(&self, tag: &str) -> bool {
        self.inner.tag_is_valid(tag)
    }
}
