//! Retiring waiting answers under the same lock as the choice that ends them.
use super::{
    AdvancedState, Connection, ContinuationReason, KEEP_GOING, RecordState, Result, Value,
    capability_of, float, py, sql, string,
};

impl AdvancedState {
    /// Only the answer whose turn was checked. Another window can already have a newer one.
    pub fn end_answer(&self, key: &Value, capability: &Value, reason: &str) -> Result<i64> {
        let now = self.now(&Value::Null)?;
        self.transaction(false, |connection| match connection {
            None => Ok(0),
            Some(db) => finish(
                db,
                "n.answer_id=? AND n.capability=? AND c.state='waiting'",
                &[key.clone(), capability_of(capability)?],
                reason,
                now,
            ),
        })
    }
}

pub(super) fn allowed(
    db: &Connection,
    capability: &Value,
    kind: &str,
    thread: &Value,
) -> Result<bool> {
    if py::is_word(capability, &[KEEP_GOING]) {
        // Stopped, or its count spent, since the answer was decided on.
        return Ok(!sql::exists(
            db,
            "SELECT 1 FROM keep_going WHERE thread_id=? AND NOT (state='on' AND used<count)",
            std::slice::from_ref(thread),
        )?);
    }
    if kind == "after_reset" && py::is_word(capability, &["usage_wrap_up"]) {
        return Ok(!sql::exists(
            db,
            "SELECT 1 FROM options WHERE capability='usage_wrap_up' AND choice='wrap_after_reset' AND value<>1",
            &[],
        )?);
    }
    Ok(true)
}

pub(crate) fn option_changed(
    db: &Connection,
    key: crate::vocabulary::OptionKey,
    value: &Value,
    now: f64,
) -> Result<()> {
    if key == crate::vocabulary::OptionKey::WrapAfterReset && !sql::py_eq(value, &Value::from(1)) {
        // Not usage_pause's: its turn after the reset looks at the choice before it starts, and with it off tells the
        // person to press Resume (review6 A2) - which it can only while the stop still has its words.
        cancel_pending(db, "usage_wrap_up", &Value::Null, now)?;
    }
    Ok(())
}

/// Stop also wins over a claim that has not reached the launch guard.
pub(super) fn cancel_pending(
    db: &Connection,
    capability: &str,
    thread: &Value,
    now: f64,
) -> Result<()> {
    finish(
        db,
        "n.capability=? AND (? IS NULL OR n.thread_id=?) AND n.launching_at IS NULL
        AND (c.state='waiting' OR (c.state='in_flight' AND n.words IS NOT NULL)) AND n.kind IN ('keep_going','after_reset')",
        &[string(capability), thread.clone(), thread.clone()],
        ContinuationReason::TurnedOff.as_str(),
        now,
    )?;
    Ok(())
}

pub(super) fn finish(
    connection: &Connection,
    filter: &str,
    values: &[Value],
    reason: &str,
    now: f64,
) -> Result<i64> {
    let keys = sql::tuples(
        connection,
        &format!(
            "SELECT n.record_id FROM continuations n JOIN records c ON c.record_id = n.record_id WHERE n.finished_at IS NULL AND {filter}"
        ),
        values,
    )?;
    for key in &keys {
        sql::exec(
            connection,
            "UPDATE continuations SET words=NULL, finished_at=?, reason=? WHERE record_id=?",
            &[float(now), string(reason), key[0].clone()],
        )?;
        sql::exec(
            connection,
            "UPDATE records SET state=?, finished_at=? WHERE record_id=?",
            &[
                string(RecordState::Cancelled.as_str()),
                float(now),
                key[0].clone(),
            ],
        )?;
    }
    Ok(keys.len() as i64)
}
