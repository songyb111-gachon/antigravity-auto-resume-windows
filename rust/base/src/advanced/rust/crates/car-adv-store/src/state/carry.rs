//! The one claim a carried reset message shares with core's ledger.

use car_machine::json::Value;
use rusqlite::Connection;

use super::errors::{Error, Result};
use super::resets::MESSAGE;
use super::session::AdvancedState;
use super::sql::{self, Row, string};
use crate::vocabulary::{RecordState, RuleState};

impl AdvancedState {
    /// Pair this ledger with a Store opened explicitly for a boundary join.
    pub fn with_reservation_index(mut self) -> Self {
        self.indexed = true;
        self
    }
}

/// Only a boundary join needs the thread and generation to claim a carried message under the errand guard.
pub(super) fn reserved(
    state: &AdvancedState,
    connection: &Connection,
    rule_id: &Value,
) -> Result<Option<Row>> {
    let columns = if state.indexed {
        "r.record_id,c.thread_id,c.claims"
    } else {
        "r.record_id"
    };
    let row = sql::one(
        connection,
        &format!(
            "SELECT {columns} FROM reset_rules r JOIN records c ON c.record_id = r.record_id WHERE r.rule_id=? \
                 AND r.capability=? AND r.state=? AND r.launching_at IS NULL AND r.sent_at IS NULL \
                 AND r.words IS NOT NULL AND c.state=?"
        ),
        &[
            rule_id.clone(),
            string(MESSAGE),
            string(RuleState::Ready.as_str()),
            string(RecordState::Waiting.as_str()),
        ],
    )?;
    if !state.indexed {
        return Ok(row);
    }
    let Some(row) = row else { return Ok(None) };
    let invalid = || Error::state("Cannot verify the reset reservation");
    let thread = car_store::value::text_of(&row, "thread_id").ok_or_else(invalid)?;
    let id = car_store::value::text_of(&row, "record_id").ok_or_else(invalid)?;
    let Value::Int(count) = sql::get(&row, "claims") else {
        return Err(invalid());
    };
    let reserved = car_store::plugclaims::reserve_carry(
        std::path::Path::new(&state.paths.state_dir),
        connection,
        thread,
        id,
        count.as_i64().ok_or_else(invalid)?,
    )
    .map_err(|_| invalid())?;
    Ok(reserved.then_some(row))
}
