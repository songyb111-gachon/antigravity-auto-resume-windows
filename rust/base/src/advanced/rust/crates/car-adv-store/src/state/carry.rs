//! The one claim a carried reset message shares with core's ledger.

use car_machine::json::Value;
use rusqlite::Connection;

use super::errors::{Error, Result};
use super::session::AdvancedState;
use super::sql::{self, Row};

/// `row`, once its conversation is reserved for it. The launch runs inside the errand guard, so a message is never
/// spent in the gap between a reservation of core's and that reservation's own launch.
pub(super) fn reserved(
    state: &AdvancedState,
    connection: &Connection,
    row: Option<Row>,
) -> Result<Option<Row>> {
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
