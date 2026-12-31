//! What reset_credit asks last, right before the one request that spends a credit.

use car_machine::json::Value;

use super::{CREDIT, Failed, Resets, get, is_word};
use crate::state::resets::PENDING;

/// The mark of a spend written down and not asked for yet.
fn unasked(spend: &Value) -> String {
    format!("unasked:{}", car_machine::pytext::py_str(spend))
}

impl Resets {
    /// Whether the capability is on, as the tick read it.
    pub fn on(&self) -> bool {
        self.bound
            .with(|scoped| scoped.handle().is_on())
            .unwrap_or(false)
    }

    /// Whether a rule may still spend: the capability not turned off since the tick, the rule neither cancelled nor over.
    pub fn stands(&self, rule_id: &Value) -> Result<bool, Failed> {
        if self.call(|scoped| scoped.handle().turned_off())? {
            return Ok(false);
        }
        Ok(self.reset_rule(rule_id)?.is_some_and(|rule| {
            PENDING
                .iter()
                .any(|word| is_word(get(&rule, "state"), word))
        }))
    }

    /// `spend` is written down; Codex was not asked for it yet.
    pub fn mark_unasked(&self, spend: &Value) -> Result<(), Failed> {
        self.call(|scoped| scoped.state.set_mark(CREDIT, &unasked(spend), Some(1)))
    }

    /// Codex is about to be asked for `spend`, or it is gone.
    pub fn mark_asked(&self, spend: &Value) -> Result<(), Failed> {
        self.call(|scoped| scoped.state.set_mark(CREDIT, &unasked(spend), None))
    }

    /// Whether Codex was certainly never asked for `spend`.
    pub fn never_asked(&self, spend: &Value) -> bool {
        self.call(|scoped| scoped.state.mark(CREDIT, &unasked(spend)))
            .is_ok_and(|mark| mark.is_some())
    }
}

impl super::Watch<'_> {
    /// The window may have gone when its last rule ended. Its spent occasions still exist.
    pub(super) fn reopened(&self, family: &super::Family) -> Result<super::Row, super::Raised> {
        let mut row = super::blank(&family.0, &family.1);
        let spends = self
            .resets
            .credit_spends(&Value::Null)
            .map_err(Failed::raised)?;
        let last = spends
            .iter()
            .filter(|r| super::family_of(r) == *family)
            .filter_map(|r| match get(r, "occasion") {
                Value::Int(n) => n.as_i64(),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        row.insert("hits".into(), last.into());
        Ok(row)
    }
}
