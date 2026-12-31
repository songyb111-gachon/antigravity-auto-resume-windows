//! Only required columns. Keep generated order positions numeric for comparisons,
// but never let normalize(), detect() or marker_facts() take one as a stored int.
use super::{After, Kind, reduce};
use crate::{Error, Result};
use car_machine::json::Map;
use rusqlite::{Connection, params, types::Value as Cell};

pub(super) fn new(kind: &Kind) -> Result<Connection> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY")?;
    db.execute_batch(match kind.name {
        "history"=>"CREATE TABLE thread_turns(thread_id TEXT,turn_id TEXT PRIMARY KEY,status TEXT,
                  error_json TEXT,started_at INTEGER,completed_at INTEGER,rollout_ordinal,first_user_item_id TEXT);
                  CREATE TABLE thread_items(thread_id TEXT,turn_id TEXT,item_id TEXT PRIMARY KEY,item_type TEXT,item_json TEXT)",
        "queue"=>"CREATE TABLE queued_items(id TEXT,thread_id TEXT,payload_json TEXT)",
        _=>return Err(Error::unavailable()),
    })?;
    Ok(db)
}

// The column has no affinity. SQLite would otherwise coerce 1.0 back to INTEGER.
// The anchor is the only ordinal actually read from a record. SPAN fits f64 exactly.
pub(super) fn ordinal(after: Option<&After>, position: i64, anchor: i64) -> Result<Cell> {
    let Some(at) = after else {
        return Ok(Cell::Real(position as f64));
    };
    if !(0..crate::rollout::SPAN).contains(&i128::from(at.ordinal)) {
        return Err(Error::unavailable());
    }
    if position == anchor {
        return Ok(Cell::Integer(at.ordinal));
    }
    Ok(Cell::Real((at.ordinal + position - anchor) as f64))
}

pub(super) fn turn(
    db: &Connection,
    id: &str,
    t: &reduce::Turn,
    ordinal: Cell,
    first: Option<String>,
) -> Result<()> {
    db.execute(
        "INSERT INTO thread_turns VALUES(?,?,?,?,?,?,?,?)",
        params![id, t.id, t.status, t.error, t.start, t.end, ordinal, first],
    )?;
    Ok(())
}

pub(super) fn item(db: &Connection, id: &str, turn: &str, key: &str, row: &Map) -> Result<bool> {
    let kind = reduce::text(row, "type")?;
    let user = kind == "userMessage";
    let payload = if user {
        reduce::user(row)?
    } else {
        reduce::other(row, key, kind)?
    };
    db.execute(
        "INSERT INTO thread_items VALUES(?,?,?,?,?)",
        params![id, turn, key, kind, reduce::encode(&payload)?],
    )?;
    Ok(user)
}

pub(super) fn queued(db: &Connection, id: &str, key: &str, row: &Map) -> Result<()> {
    let reduced = reduce::queue(row)?;
    let owned = reduced.as_ref().map(|_| key);
    let payload = match reduced {
        Some(payload) => reduce::encode(&payload)?,
        None => "{}".into(),
    };
    db.execute(
        "INSERT INTO queued_items VALUES(?,?,?)",
        params![owned, id, payload],
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/nu12/order.rs"]
mod tests;
