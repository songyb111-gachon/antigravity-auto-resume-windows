//! The engine's rows, as this adapter writes and reads them. Nothing here asks the app anything.

use crate::memory::Stop;
use car_machine::app::error::Answer;
use car_machine::app::evidence::{Reset, TurnOutcome};
use car_machine::app::ids::{CategoryId, PoolId};
use car_machine::app::spec::Spec;
use car_machine::domain::ids;
use car_machine::json::{Map, Str, Value};
use car_machine::pyval::Py;

pub(crate) fn row(pairs: Vec<(&'static str, Value)>) -> Map {
    let mut row = Map::with_capacity(pairs.len());
    for (name, value) in pairs {
        row.insert(Str::lit(name), value);
    }
    row
}

pub(crate) fn text<'a>(row: &'a Map, name: &str) -> Option<&'a str> {
    match row.get(name)? {
        Value::Str(text) => text.as_str(),
        _ => None,
    }
}

pub(crate) fn or_null<T: Into<Value>>(value: Option<T>) -> Value {
    value.map_or(Value::Null, Into::into)
}

/// The moment a reset names, where it names one. Whole days from an unknown hour name none.
pub(crate) fn moment(reset: &Reset) -> Option<f64> {
    match reset {
        Reset::At(at) | Reset::NotBefore(at) => Some(at.seconds()),
        Reset::InDays(_) => None,
    }
}

/// A stop as `latest` and `latest_failures` tell it.
pub(crate) fn failed(thread: &str, stop: &Stop) -> Py<Map> {
    let started = match stop.started_at {
        Answer::Known(at) => Value::Float(at.seconds()),
        Answer::Unknown(_) => Value::Null,
    };
    let pool = |pool: &Answer<PoolId>| match pool {
        Answer::Known(pool) => Value::from(pool.as_str()),
        Answer::Unknown(_) => Value::from("unknown"),
    };
    let mut failed = row(vec![
        ("thread_id", Value::from(thread)),
        ("turn_id", Value::from(stop.anchor.event.as_str())),
        ("status", Value::from("failed")),
        ("started_at", started),
        ("completed_at", Value::Float(stop.identity_at)),
        ("ordinal", Value::from(stop.anchor.index.get())),
        ("category", Value::from(stop.category.as_str())),
        ("retry_after", or_null(stop.retry_after)),
        ("conversation_pool", pool(&stop.spends)),
        ("blocked_pool", pool(&stop.pool)),
    ]);
    if stop.step
        && let Answer::Known(at) = stop.stopped_at
    {
        failed.insert("completed_at".into(), Value::Float(at.seconds()));
        failed.insert("step_identity_at".into(), Value::Float(stop.identity_at));
    }
    // The key a notice of this stop is kept by.
    let id = key(&failed)?;
    failed.insert(Str::lit("interruption_id"), id);
    Ok(failed)
}

/// The id of the failure in `row`, with no folder in it: the engine adds its own.
fn key(row: &Map) -> Py<Value> {
    let field = |name: &str| row.get(name).cloned().unwrap_or(Value::Null);
    let at = row.get("step_identity_at").or(row.get("completed_at"));
    ids::interruption_id(
        &field("thread_id"),
        &field("turn_id"),
        at.unwrap_or(&Value::Null),
        &field("ordinal"),
        &Value::Null,
    )
    .map(Value::from)
}

/// A conversation that is known to stand somewhere else than at the stop. It is no failure, so every record of it ends.
pub(crate) fn moved(thread: &str, event: Option<&str>) -> Map {
    row(vec![
        ("thread_id", Value::from(thread)),
        ("turn_id", or_null(event)),
        ("status", Value::from("moved_on")),
        ("started_at", Value::Null),
        ("completed_at", Value::Null),
        ("ordinal", Value::Null),
    ])
}

/// The failure in a row of [`failed`], with its id, where `wanted` takes its category. A row that is no failure has none.
pub(crate) fn failure(raw: &Value, wanted: impl Fn(&CategoryId) -> bool) -> Py<Option<Map>> {
    let Value::Object(raw) = raw else {
        return Ok(None);
    };
    let category = text(raw, "category").and_then(CategoryId::read);
    if text(raw, "status") != Some("failed") || !category.as_ref().is_some_and(wanted) {
        return Ok(None);
    }
    let field = |name: &str| raw.get(name).cloned().unwrap_or(Value::Null);
    if matches!(field("completed_at"), Value::Null) || text(raw, "turn_id").is_none() {
        return Ok(None);
    }
    let mut found = raw.clone();
    found.insert(Str::lit("interruption_id"), key(raw)?);
    Ok(Some(found))
}

pub(crate) fn recoverable(spec: &Spec, category: &CategoryId) -> bool {
    spec.kind(category).recoverable()
}

/// The engine's word for how a turn ended. A turn that was taken out of the history again was stopped by somebody.
pub(crate) fn outcome(outcome: TurnOutcome) -> &'static str {
    match outcome {
        TurnOutcome::Running => "inProgress",
        TurnOutcome::Completed => "completed",
        TurnOutcome::Failed => "failed",
        TurnOutcome::Interrupted | TurnOutcome::RolledBack => "interrupted",
    }
}
