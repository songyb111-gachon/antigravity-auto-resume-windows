//! The same request lifetime and numeric rules for the ledger and Send now.

use crate::vocabulary::OverrideKind;
use car_machine::json::Value;
use car_machine::pyval;

/// How long a request stands, in seconds.
pub const LIFETIME: i64 = 900;

/// A number's value (a bool is one, as Python's `True - 1`).
pub fn number_of(value: &Value) -> Option<f64> {
    match value {
        Value::Bool(on) => Some(f64::from(u8::from(*on))),
        _ => pyval::Num::of(value).map(|number| number.as_f64()),
    }
}

/// An override must be unused, younger than LIFETIME and made at or after since.
pub fn fresh(found: &Value, since: &Value, now: f64) -> bool {
    let Value::Object(row) = found else {
        return false;
    };
    fresh_columns(
        row.get("kind").unwrap_or(&Value::Null),
        row.get("created_at").unwrap_or(&Value::Null),
        row.get("used_at").unwrap_or(&Value::Null),
        since,
        now,
    )
}

/// The three columns of a FORCE_ONCE override as the ledger reads them.
pub fn fresh_columns(
    kind: &Value,
    created_at: &Value,
    used_at: &Value,
    since: &Value,
    now: f64,
) -> bool {
    if !matches!(used_at, Value::Null)
        || !matches!(kind, Value::Str(word) if word.as_str() == Some(OverrideKind::ForceOnce.as_str()))
        || ![created_at, since]
            .iter()
            .all(|value| matches!(value, Value::Int(_) | Value::Float(_)))
    {
        return false;
    }
    let (Some(made), Some(since)) = (number_of(created_at), number_of(since)) else {
        return false;
    };
    made >= since && (0.0..LIFETIME as f64).contains(&(now - made))
}
