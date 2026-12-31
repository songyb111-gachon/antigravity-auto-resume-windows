//! Page exhaustion is a retryable read failure confined to this conversation.
use crate::{
    Engine, Rec, UNSENT,
    py::{get, row, text_of},
};
use car_machine::{json::Value, pyval::Py};
use car_policy::classify::gates::{BLOCK, decode_gates, gate};

/// The conversation a record of the edition's names.
pub(crate) fn conversation(record: &Value) -> Option<&str> {
    match record {
        Value::Object(record) => text_of(record, "thread_id"),
        _ => None,
    }
}

impl Engine {
    /// Where the last look ran out of time, this one goes on: by conversation, from the one after the last it served.
    pub(crate) fn in_turn<T>(&self, items: &mut [T], thread: impl Fn(&T) -> &str) {
        if let (Some(last), _) = self.source.documented_service() {
            items.sort_by(|a, b| thread(a).cmp(thread(b)));
            let first = items.partition_point(|item| thread(item) <= last.as_str());
            items.rotate_left(first);
        }
    }

    pub(crate) fn note_limit(&self, rec: &Rec, reason: &str) -> Py<()> {
        if !matches!(reason, "history_page_budget" | "queue_page_budget") {
            return Ok(());
        }
        let Some(current) = self.store.get(rec.key())? else {
            return Ok(());
        };
        // Never change a claim, a withdrawal or evidence for optional resend.
        if !crate::rec::state_of(&current).is_some_and(|s| UNSENT.contains(&s)) {
            return Ok(());
        }
        let now = self.now();
        let mut gates = decode_gates(get(&current, "gate_eval"));
        let message = gate(BLOCK, "projection_table_missing");
        if gates.get("engine_compatible") != Some(&message) {
            gates.set("engine_compatible", message);
            self.store.record_gates(rec.key(), &gates, now)?;
        }
        if text_of(&current, "last_error") != Some(reason) {
            self.store.update(
                rec.key(),
                &row(vec![("last_error", car_machine::json::Value::from(reason))]),
                Some(now),
                None,
                0,
            )?;
        }
        Ok(())
    }
}
