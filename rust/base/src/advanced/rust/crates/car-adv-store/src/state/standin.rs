//! A `Scoped` a test made of its own (test seam, seat proxy4a): the advanced proxy hands a code the test built itself
//! (`CapacityRetry(None).bind(Scoped(...))`, where `Scoped` is a class of the test's) a [`super::scoped::Scoped`] over
//! an [`super::session::AdvancedState`] that is never opened and whose `standin` answers each of its reads by name -
//! what the reference's code meets when it calls the test's object. The product never sets one: every read below is
//! the state's own while `standin` is None.
//!
//! A read the test's object does not have raises as it does there (AttributeError, by its class); what it answers is
//! taken as the reference takes it (`options()` a dict, `count()` its truth, `admission()` a row or None).

use car_machine::json::Value;

use super::errors::{Error, Result};
use super::sql::Row;

/// The test's own `Scoped`, asked by method name with its arguments.
pub trait StandIn: Send + Sync {
    /// `getattr(scoped, method)(*args)`: its answer, or what it raised as the class it raised.
    fn call(&self, method: &str, args: Vec<Value>) -> Result<Value>;
}

/// A raise of the test's object by its class name.
pub fn raised(class: &str) -> Error {
    Error::python(Box::leak(class.to_owned().into_boxed_str()), String::new())
}

/// A dict answer (`options()`, `wordings()`): a dict is its rows; anything else is what `dict.get` on it would meet.
pub fn row(found: Value) -> Result<Row> {
    found.into_object().map_err(|_| raised("AttributeError"))
}

/// A row or None (`admission()`, `request()`).
pub fn maybe_row(found: Value) -> Result<Option<Row>> {
    match found.into_object() {
        Err(Value::Null) => Ok(None),
        Ok(map) => Ok(Some(map)),
        _ => Err(raised("TypeError")),
    }
}

/// A list of rows (`rules()`).
pub fn rows(found: Value) -> Result<Vec<Row>> {
    items(found)?
        .into_iter()
        .map(|item| item.into_object().map_err(|_| raised("TypeError")))
        .collect()
}

/// A list (`journal_times()`, seat proxy5b2): its items as they came; anything else is what iterating it would meet.
pub fn items(found: Value) -> Result<Vec<Value>> {
    found.into_array().map_err(|_| raised("TypeError"))
}

/// A truth value, as `if scoped.count(...)` reads it.
pub fn truth(found: Value) -> bool {
    car_machine::pyval::truthy(&found)
}

/// A whole number (`counted_since()`).
pub fn whole(found: Value) -> Result<i64> {
    match &found {
        Value::Int(number) => number.as_i64().ok_or_else(|| raised("OverflowError")),
        Value::Bool(flag) => Ok(i64::from(*flag)),
        _ => Err(raised("TypeError")),
    }
}

/// A dict keyed by tuples (`meter.rows()`: {(bucket, minutes): row}) as it crosses: `{"__pairs__": [[key, row], ...]}`,
/// or `{}` where it is empty; each key a pair.
pub fn keyed_rows(found: Value) -> Result<Vec<((Value, Value), Row)>> {
    let Value::Object(map) = &found else {
        return Err(raised("AttributeError"));
    };
    let Some(pairs) = map.get("__pairs__") else {
        return if map.is_empty() {
            Ok(Vec::new())
        } else {
            Err(raised("TypeError"))
        };
    };
    let Value::Array(pairs) = pairs else {
        return Err(raised("TypeError"));
    };
    pairs
        .iter()
        .map(|pair| match pair {
            Value::Array(two) => match (two.first(), two.get(1)) {
                (Some(Value::Array(key)), Some(Value::Object(row))) if key.len() == 2 => {
                    Ok(((key[0].clone(), key[1].clone()), row.clone()))
                }
                _ => Err(raised("TypeError")),
            },
            _ => Err(raised("TypeError")),
        })
        .collect()
}
