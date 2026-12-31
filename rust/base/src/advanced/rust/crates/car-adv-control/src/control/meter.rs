//! The usage windows and their thresholds, as the meter's code and the surfaces read them (`engine/usage.py`,
//! `engine/wrapwords.py`).

use car_machine::json::{Map, Str, Value};

use crate::state::sql::Row;

pub const FIVE_HOUR: i64 = 300;
pub const WEEKLY: i64 = 10080;
pub const WINDOWS: [i64; 2] = [FIVE_HOUR, WEEKLY];
pub const METER: &str = "usage_meter";
pub const WRAP_UP: &str = "usage_wrap_up";
pub const PAUSE: &str = "usage_pause";
pub const WINDOW_OPTIONS: [(i64, &str); 2] =
    [(FIVE_HOUR, "window_five_hour"), (WEEKLY, "window_weekly")];
pub const STAGE_OPTIONS: [(&str, [(i64, &str); 2]); 3] = [
    (
        METER,
        [(FIVE_HOUR, "warn_five_hour"), (WEEKLY, "warn_weekly")],
    ),
    (
        WRAP_UP,
        [(FIVE_HOUR, "wrap_five_hour"), (WEEKLY, "wrap_weekly")],
    ),
    (
        PAUSE,
        [(FIVE_HOUR, "pause_five_hour"), (WEEKLY, "pause_weekly")],
    ),
];
pub const CLOSE_AFTER: f64 = 60.0;
pub const NOTICE_FOR: f64 = 900.0;
/// A switch's two values, as every on/off choice of these capabilities stores it.
pub const ON: i64 = 1;
pub const OFF: i64 = 2;
pub const SWITCH: [i64; 2] = [ON, OFF];

/// `value` as a float for a number (`int` or `float`, never a bool); None otherwise.
pub fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(number) => number.as_i64().map(|n| n as f64),
        Value::Float(number) => Some(*number),
        _ => None,
    }
}

/// `value == number` as Python compares a JSON value with an int (`True == 1`, `300.0 == 300`).
pub fn num_eq(value: &Value, number: i64) -> bool {
    match value {
        Value::Bool(flag) => i64::from(*flag) == number,
        Value::Int(int) => int.as_i64() == Some(number),
        Value::Float(x) => *x == number as f64,
        _ => false,
    }
}

/// A dict keyed by ints, looked up as Python looks up `value` (by equal hash: `1`, `1.0` and `True` are one key).
pub fn lookup(table: &[(i64, &'static str)], value: &Value) -> Option<&'static str> {
    table
        .iter()
        .find(|(number, _)| num_eq(value, *number))
        .map(|(_, found)| *found)
}

/// `type(value) is int`: an int, never a bool.
pub fn is_int(value: &Value) -> bool {
    matches!(value, Value::Int(_))
}

fn cell<'a>(row: &'a Row, name: &str) -> &'a Value {
    row.get(&Str::new(name)).unwrap_or(&car_machine::json::NULL)
}

/// The option a capability's stage keeps its percentage under for a window.
pub fn stage_key(capability: &str, minutes: &Value) -> Option<&'static str> {
    STAGE_OPTIONS
        .iter()
        .find(|(name, _)| *name == capability)
        .and_then(|(_, keys)| lookup(keys, minutes))
}

pub fn option<'a>(options: &'a Map, key: &str) -> Option<&'a Value> {
    options.get(key)
}

/// `percent(options, capability, minutes)`: the percentage a capability's stage acts at for a window, or None.
pub fn percent(options: &Map, capability: &str, minutes: &Value) -> Option<Value> {
    let value = option(options, stage_key(capability, minutes)?)?;
    is_int(value).then(|| value.clone())
}

/// `reached(row, threshold, now)`: at or over `threshold` with its reset still ahead (and known).
pub fn reached(
    row: &Row,
    threshold: Option<&Value>,
    now: f64,
) -> Result<bool, car_adv_machine::raised::Raised> {
    let Some(threshold) = threshold else {
        return Ok(false);
    };
    let wrong = |_| car_adv_machine::raised::Raised::new("TypeError");
    if !car_machine::pyval::less_or_equal(threshold, cell(row, "used_percent")).map_err(wrong)? {
        return Ok(false);
    }
    let reset = cell(row, "reset_at");
    if !is_int(reset) {
        return Ok(false);
    }
    let reset = car_store::value::number(reset).ok_or("").map_err(wrong)?;
    Ok(now < reset + CLOSE_AFTER)
}

/// A switch a person has not turned off: ON, or never chosen.
pub fn switched_on(options: &Map, key: &str) -> bool {
    option(options, key).is_none_or(|value| num_eq(value, ON))
}

/// `acting(options)`: the windows a person lets a capability act on, from its own options - both by default.
pub fn acting(options: &Map) -> Vec<i64> {
    WINDOW_OPTIONS
        .iter()
        .filter(|(_, key)| switched_on(options, key))
        .map(|(minutes, _)| *minutes)
        .collect()
}
