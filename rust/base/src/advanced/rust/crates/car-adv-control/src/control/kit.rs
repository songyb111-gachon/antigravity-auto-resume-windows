//! What every card of `control/` reads and makes its answers with: a row's cells, objects in their order, and Python's
//! own reading of a number.

use car_machine::json::{Int, Map, Str, Value};
use car_machine::pyval;

use crate::state::Error;
use crate::state::freshness::number_of;
use crate::state::sql::Row;

/// Why a write that no rule of its own refused did not happen: the choice was made over an older state than the one kept
/// (asked again under the write's own lock), or the state cannot be written.
pub fn unwritten(error: &Error) -> crate::vocabulary::Refusal {
    if error.class() == "StaleGeneration" {
        crate::vocabulary::Refusal::StaleGeneration
    } else {
        crate::vocabulary::Refusal::StateUnavailable
    }
}

/// `row.get(name)`, None where absent.
pub fn get(row: &Row, name: &str) -> Value {
    row.get(name).cloned().unwrap_or(Value::Null)
}

/// `value.get(name)` of a dict; None for anything else or a key it lacks.
pub fn field(value: &Value, name: &str) -> Value {
    match value {
        Value::Object(map) => map.get(name).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// A list of rows as one Python list.
pub fn list(value: &Value) -> Vec<Row> {
    match value {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| match item {
                Value::Object(map) => Some(map.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `{name: row.get(name) for name in names}`.
pub fn shown(row: &Row, names: &[&str]) -> Map {
    let mut map = Map::new();
    for name in names {
        map.insert(Str::new(name), get(row, name));
    }
    map
}

/// An object of `(key, value)` pairs, in order.
pub fn object(pairs: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(Str::new(key), value);
    }
    Value::Object(map)
}

/// `dict(base, key=value, ...)`: a key already there keeps its place, a new one goes last.
pub fn with(base: Value, pairs: Vec<(&str, Value)>) -> Value {
    let mut map = base.into_object().unwrap_or_default();
    for (key, value) in pairs {
        map.insert(Str::new(key), value);
    }
    Value::Object(map)
}

pub fn text(word: &str) -> Value {
    Value::Str(Str::new(word))
}

pub fn int(number: i64) -> Value {
    Value::Int(Int::from(number))
}

/// Whether `value` is the text `word`.
pub fn is(value: &Value, word: &str) -> bool {
    matches!(value, Value::Str(text) if text.as_str() == Some(word))
}

/// Whether `value` is one of `words`.
pub fn among(value: &Value, words: &[&str]) -> bool {
    words.iter().any(|word| is(value, word))
}

/// `type(value) is int`.
pub fn is_int(value: &Value) -> bool {
    matches!(value, Value::Int(_))
}

/// `type(value) is bool`.
pub fn is_bool(value: &Value) -> bool {
    matches!(value, Value::Bool(_))
}

/// An int's value, where it fits.
pub fn small(value: &Value) -> Option<i64> {
    match value {
        Value::Int(number) => number.as_i64(),
        _ => None,
    }
}

/// `(value or 0)` as a number: a falsy value is 0, a number its own; anything else is no number.
pub fn or_zero(value: &Value) -> Option<f64> {
    if !pyval::truthy(value) {
        return Some(0.0);
    }
    number_of(value)
}

/// `a + b` of two numbers: an int where both are ints, a float otherwise; None where either is no number.
pub fn plus(a: &Value, b: &Value) -> Value {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => match (x.as_i64(), y.as_i64()) {
            (Some(x), Some(y)) => x
                .checked_add(y)
                .map_or(Value::Float(x as f64 + y as f64), int),
            _ => Value::Null,
        },
        _ => match (number_of(a), number_of(b)) {
            (Some(x), Some(y)) => Value::Float(x + y),
            _ => Value::Null,
        },
    }
}

/// `a - b` of two numbers, as [`plus`]; a TypeError where either is no number.
pub fn minus(a: &Value, b: &Value) -> Result<Value, Error> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => match (x.as_i64(), y.as_i64()) {
            (Some(x), Some(y)) => Ok(x
                .checked_sub(y)
                .map_or(Value::Float(x as f64 - y as f64), int)),
            _ => Err(Error::python("OverflowError", "int too large")),
        },
        _ => match (number_of(a), number_of(b)) {
            (Some(x), Some(y)) => Ok(Value::Float(x - y)),
            _ => Err(Error::type_error("unsupported operand type(s) for -")),
        },
    }
}

/// `isinstance(value, (int, float)) and not isinstance(value, bool)`.
pub fn is_time(value: &Value) -> bool {
    matches!(value, Value::Int(_) | Value::Float(_))
}

/// The length of a text in code points, as Python's `len`.
pub fn length(value: &Value) -> usize {
    match value {
        Value::Str(text) => text.code_points().count(),
        _ => 0,
    }
}
