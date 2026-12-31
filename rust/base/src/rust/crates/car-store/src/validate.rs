//! Every value checked before it is written, and the record as a whole (store/validate.py).
//!
//! Nothing reaches a table without passing through here: a row this release cannot write is a row the
//! next one cannot read.

use car_machine::json::Value;

use crate::columns::NOTICE_COLUMNS;
use crate::errors::{Error, Kind, Result};
use crate::machine::epoch_store;
use crate::machine::ids::{self, UuidProblem};
use crate::machine::policy::USAGE_LIMIT;
use crate::machine::vocab::{IMPORTANCE_TIERS, NOTICE_KINDS};
use crate::value::{Row, get, is_in, or_zero, py_eq, text, text_of};

/// `_uuid(value, name)`.
pub fn uuid(value: &Value, name: &str) -> Result<()> {
    match ids::uuid_problem(value) {
        None => Ok(()),
        Some(UuidProblem::NotCanonical) => Err(Error::store(format!(
            "Invalid {name}: canonical UUID required"
        ))),
        Some(UuidProblem::Malformed) => Err(Error::store(format!("Invalid {name}"))),
    }
}

/// `_uuid` of a text.
pub fn uuid_text(value: &str, name: &str) -> Result<()> {
    uuid(&crate::value::string(value), name)
}

/// `_timestamp(value, name, nullable=...)`.
pub fn timestamp(value: &Value, name: &str, nullable: bool) -> Result<()> {
    if nullable && matches!(value, Value::Null) {
        return Ok(());
    }
    if !epoch_store(value)? {
        return Err(Error::store(format!("Invalid {name}")));
    }
    Ok(())
}

/// `_timestamp(now, "now")` of a float.
pub fn now(value: f64) -> Result<()> {
    timestamp(&Value::Float(value), "now", false)
}

/// `_integer(value, name)`: a whole number from 0 to 2**63 - 1, never a bool.
pub fn integer(value: &Value, name: &str) -> Result<i64> {
    match value {
        Value::Int(number) => match number.as_i64() {
            Some(number) if number >= 0 => Ok(number),
            _ => Err(Error::store(format!("Invalid {name}"))),
        },
        _ => Err(Error::store(format!("Invalid {name}"))),
    }
}

/// `_flag(value, name)`: 0, 1 or a bool.
pub fn flag(value: &Value, name: &str) -> Result<bool> {
    match value {
        Value::Bool(on) => Ok(*on),
        Value::Int(number) if number.as_i64() == Some(0) => Ok(false),
        Value::Int(number) if number.as_i64() == Some(1) => Ok(true),
        _ => Err(Error::store(format!("Invalid {name}"))),
    }
}

/// `_short_text(value, name, maximum, nullable=...)`.
pub fn short_text(value: &Value, name: &str, maximum: usize, nullable: bool) -> Result<()> {
    if nullable && matches!(value, Value::Null) {
        return Ok(());
    }
    let ok = match value {
        Value::Str(found) => {
            let points: Vec<u32> = found.code_points().collect();
            points.len() <= maximum
                && points
                    .iter()
                    .all(|point| *point >= 32 && !(127..=159).contains(point))
        }
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(Error::store(format!("Invalid {name}")))
    }
}

/// `_choice(value, name, allowed)`.
pub fn choice(value: &Value, name: &str, allowed: &[&str]) -> Result<()> {
    if !matches!(value, Value::Null) && !is_in(value, allowed) {
        return Err(Error::store(format!("Invalid {name}")));
    }
    Ok(())
}

/// `is_home_key(value)`: '' for the default home, or 64 lowercase hex digits.
pub fn is_home_key(value: &Value) -> bool {
    text(value) == Some("") || ids::is_digest(value)
}

/// `_validated_tier(value)`.
pub fn validated_tier(value: &Value) -> Result<()> {
    choice(value, "tier", IMPORTANCE_TIERS)
}

/// Keep the public row API for the state machine and the older migrations.
pub fn validated_record(row: Row) -> Result<Row> {
    crate::codec::ProductCodec::THIS.decode(row)
}

/// `_validated_notice(row)`.
pub fn validated_notice(row: Row) -> Result<Row> {
    if row.len() != NOTICE_COLUMNS.len()
        || !NOTICE_COLUMNS.iter().all(|name| row.contains_key(*name))
    {
        return Err(Error::Store(
            Kind::RecordSchemaMismatch,
            "Invalid notice schema".into(),
        ));
    }
    if !ids::is_interruption_id(get(&row, "interruption_id"), true) {
        return Err(Error::store("Invalid notice interruption_id"));
    }
    uuid(get(&row, "thread_id"), "notice thread_id")?;
    if !is_in(get(&row, "category"), NOTICE_KINDS)
        && text_of(&row, "category")
            .and_then(car_policy::classify::needsyou::kind_field)
            .is_none()
    {
        return Err(Error::store("Invalid notice category"));
    }
    timestamp(get(&row, "raised_at"), "raised_at", false)?;
    timestamp(get(&row, "seen_at"), "seen_at", true)?;
    Ok(row)
}

/// `is_usage(row)`.
pub fn is_usage(row: &Row) -> bool {
    text_of(row, "category") == Some(USAGE_LIMIT)
}

/// `progress_link(row, parent)` (v0.6.27, issue #73, maintainer 2026-12-05): whether a claim of `row` spends no link of its
/// chain - a usage limit that ended, after it had made progress, a turn its `parent`'s own continuation started (the
/// sign the no-progress count took at its birth, `inherited`: no more than its parent's - 0 from v0.6.29, its parent's
/// own in a row of v0.6.27 or v0.6.28 - where a turn with no progress left one more), its budget not given back since. A usage limit after a turn with no progress, a chain's first record and every other kind spend one link; a
/// chain already at its cap stays blocked (`gate_budgets`).
pub fn progress_link(row: &Row, parent: Option<&Row>) -> bool {
    is_usage(row)
        && parent.is_some_and(|parent| {
            let count = |of: &Row| or_zero(get(of, "no_progress_count"));
            count(row) <= count(parent)
                && py_eq(get(row, "budget_resets"), get(parent, "budget_resets"))
        })
}

/// `_claim_cost(row, refund, parent)`: what one claim costs a record's budgets, as a SET clause - an attempt, which a
/// usage limit never spends, and a link, which a usage limit after progress never spends (`progress_link`, `parent` the
/// record its `parent_interruption_id` names).
pub fn claim_cost(row: &Row, refund: bool, parent: Option<&Row>) -> String {
    let cost = [
        ("recovery_attempts", if is_usage(row) { 0 } else { 1 }),
        (
            "chain_continuations",
            if progress_link(row, parent) { 0 } else { 1 },
        ),
    ];
    cost.iter()
        .map(|(column, amount)| {
            if refund {
                format!("{column}=max(0, {column}-{amount})")
            } else {
                format!("{column}={column}+{amount}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}
