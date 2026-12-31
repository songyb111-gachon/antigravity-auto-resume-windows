//! What the remote reach shares: the operations of `control/remote.py` that the loopback API and Telegram use, over core's
//! control layer, and `engine/remote.py`'s vocabulary of the resident with its count of starts. No network here.
//!
//! What it reads is the status file's document (core's `statusfile.content`) and the waiting recoveries as `task N`
//! (each one's 1-based place in Pending, its public state code and when it is next looked at). A listing carries a
//! `snapshot`: a digest of the ids it listed, so a later `task N` is resolved against exactly that list or refused
//! ([`Failed::Stale`]). What it may do is the reduce-actions alone: pause, cancel one waiting recovery - and, under
//! telegram_continue, release one held recovery and lift the pause.
//!
//! [`Layer`] is core's `Control` as these functions use it. The Dashboard's cards are `control::remote`'s; the errand
//! that keeps the resident running is `engine::remote`'s.

use std::path::Path;

use car_config::Paths;
use car_machine::json::Value;

use crate::jsonx::object;
use crate::state::sql::{self, string};

pub const API: &str = "local_api";
pub const API_ACTIONS: &str = "local_api_actions";
pub const API_LAN: &str = "local_api_lan";
pub const TELEGRAM: &str = "telegram_remote";
pub const TELEGRAM_CONTINUE: &str = "telegram_continue";
/// local_api's one secret.
pub const TOKEN: &str = "token";
/// Core's journal actor for these acts.
pub const ACTOR: &str = "cli";
pub const RESIDENT: [&str; 2] = [API, TELEGRAM];
pub const DEFAULT_PORT: i64 = car_config::names::PORT;
pub const PORT_RANGE: (i64, i64) = (1024, 65535);
/// Starts after the first in one hour, at most.
pub const RESTARTS: usize = 3;
pub const HOUR: f64 = 3600.0;
/// Seconds a start is given to take its mutex before another is tried.
pub const STARTING: f64 = 30.0;
pub const START_WORD: &str = "resident_started";
pub const GAVE_UP_WORD: &str = "gave_up";
pub const API_CODES: [&str; 7] = [
    START_WORD,
    GAVE_UP_WORD,
    "started",
    "stopped",
    "port_taken",
    "locked",
    "unreadable",
];
pub const API_ACTION_CODES: [&str; 3] = ["paused", "cancelled", "list_again"];
pub const TELEGRAM_CODES: [&str; 11] = [
    START_WORD,
    GAVE_UP_WORD,
    "started",
    "stopped",
    "status",
    "listed",
    "cancelled",
    "paused",
    "list_again",
    "ignored",
    "unreadable",
];
pub const TELEGRAM_CONTINUE_CODES: [&str; 2] = ["continued", "pause_lifted"];

/// `setup_time(paths)`: when setup last ran for this installation (its runtime.json's time), as a whole second.
pub fn setup_time(paths: &Paths) -> Option<i64> {
    let modified = std::fs::metadata(Path::new(&paths.home).join(car_config::names::RUNTIME))
        .ok()?
        .modified()
        .ok()?;
    let seconds = match modified.duration_since(std::time::UNIX_EPOCH) {
        Ok(since) => since.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    };
    Some(seconds.trunc() as i64)
}

/// `starts(journal_times, now, since)`: when a resident was started in the last hour (and since `since`), oldest first.
pub fn starts(
    journal_times: &dyn Fn(&str, &str, f64) -> Vec<f64>,
    now: f64,
    since: Option<i64>,
) -> Vec<f64> {
    let floor = match since {
        None => now - HOUR,
        Some(since) => (now - HOUR).max(since as f64),
    };
    let mut found: Vec<f64> = RESIDENT
        .iter()
        .flat_map(|capability| journal_times(capability, START_WORD, floor))
        .filter(|at| 0.0 <= now - at && now - at < HOUR && *at >= floor)
        .collect();
    found.sort_by(f64::total_cmp);
    found
}

/// `stopped(journal_times, now, since)`: started as often as an hour allows - the card's `stopped`.
pub fn stopped(
    journal_times: &dyn Fn(&str, &str, f64) -> Vec<f64>,
    now: f64,
    since: Option<i64>,
) -> bool {
    starts(journal_times, now, since).len() > RESTARTS
}

/// What a layer's call raised: the exception's class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    /// `Stale`: the list changed since it was read, or never had that place.
    Stale,
    /// Any other exception, by class.
    Raised(String),
}

/// `Stale`.
pub fn stale() -> Failed {
    Failed::Stale
}

/// Core's control layer as these functions use it (`Control(paths)`).
pub trait Layer {
    /// `store.pending()` under `_open(legacy_ok=True)`: the waiting recoveries, oldest first.
    fn pending_rows(&self) -> Result<Vec<Value>, Failed>;
    /// `status_document(layer, now)`: core's `statusfile.content` over the settings, the store and the heartbeat.
    fn status_document(&self, now: f64) -> Result<Value, Failed>;
    /// `set_enabled(enabled)`: its answer (`{"enabled": ...}`).
    fn set_enabled(&self, enabled: bool) -> Result<Value, Failed>;
    /// `cancel_interruption(id, actor=)`.
    fn cancel_interruption(&self, id: &Value, actor: &str) -> Result<Value, Failed>;
    /// `release_hold(id, thread, actor=)`.
    fn release_hold(&self, id: &Value, thread: &Value, actor: &str) -> Result<Value, Failed>;
    /// `watcher_running()`.
    fn watcher_running(&self) -> Option<bool>;
}

/// `row[key]`: KeyError where the row has no such key.
fn item<'a>(row: &'a Value, key: &str) -> Result<&'a Value, Failed> {
    match row {
        Value::Object(map) => map
            .get(key)
            .ok_or_else(|| Failed::Raised("KeyError".into())),
        _ => Err(Failed::Raised("TypeError".into())),
    }
}

fn field<'a>(row: &'a Value, key: &str) -> &'a Value {
    match row {
        Value::Object(map) => map.get(key).unwrap_or(&car_machine::json::NULL),
        _ => &car_machine::json::NULL,
    }
}

// ------------------------------------------------------------------------------------------ what is read
/// `snapshot(rows)`: a digest of the ids `rows` holds, in their order.
pub fn snapshot(rows: &[Value]) -> String {
    let joined: Vec<String> = rows
        .iter()
        .map(|row| car_machine::pytext::py_str(field(row, "interruption_id")))
        .collect();
    let digest = car_machine::hash::sha256(joined.join("\n").as_bytes());
    car_machine::hash::hex(&digest)[..16].to_owned()
}

/// `listing(rows)`: `task N`, the public state code and the next check - nothing else.
pub fn listing(rows: &[Value]) -> Result<Vec<Value>, Failed> {
    let mut listed = Vec::new();
    for (place, row) in rows.iter().enumerate() {
        let raised = |class: &str| Failed::Raised(class.to_owned());
        let due = car_machine::domain::public::eligible_at(row).map_err(raised)?;
        let code = car_machine::domain::public::public_code(row).map_err(raised)?;
        let next = match due {
            Value::Int(_) | Value::Float(_) => {
                Value::Float(crate::state::py::as_f64(&due).unwrap_or(f64::NAN))
            }
            _ => Value::Null,
        };
        listed.push(object([
            ("task", Value::from(format!("task {}", place + 1))),
            ("state", Value::from(code)),
            ("next_check_at", next),
        ]));
    }
    Ok(listed)
}

/// `pending(layer)`: {"snapshot", "pending"} of the waiting recoveries.
pub fn pending(layer: &dyn Layer) -> Result<Value, Failed> {
    let rows = layer.pending_rows()?;
    Ok(object([
        ("snapshot", Value::from(snapshot(&rows))),
        ("pending", Value::Array(listing(&rows)?)),
    ]))
}

const METRICS: [(&str, &str); 6] = [
    (
        car_config::names::RUNNING_METRIC,
        "Whether the watcher runs (1) or not (0).",
    ),
    (
        car_config::names::USAGE_METRIC,
        "Whether recovery is on (1), or paused or only watching (0).",
    ),
    (
        car_config::names::PENDING_METRIC,
        "How many recoveries are pending.",
    ),
    (
        car_config::names::PENDING_STATE_METRIC,
        "How many pending recoveries are at each public state code.",
    ),
    (
        car_config::names::NEXT_METRIC,
        "When a waiting recovery is next looked at, seconds since 1970.",
    ),
    (
        car_config::names::WRITTEN_METRIC,
        "When this was read, seconds since 1970.",
    ),
];

fn percent_d(value: &Value) -> Result<String, Failed> {
    match value {
        Value::Bool(flag) => Ok(i64::from(*flag).to_string()),
        Value::Int(_) => Ok(car_machine::pytext::py_str(value)),
        Value::Float(x) if x.is_finite() => Ok(format!("{}", x.trunc() as i64)),
        _ => Err(Failed::Raised("TypeError".into())),
    }
}

fn percent_3f(value: &Value) -> Result<String, Failed> {
    match value {
        Value::Int(_) | Value::Float(_) | Value::Bool(_) => {
            let x = match value {
                Value::Bool(flag) => f64::from(u8::from(*flag)),
                _ => crate::state::py::as_f64(value).unwrap_or(f64::NAN),
            };
            Ok(if x.is_nan() {
                "nan".into()
            } else if x.is_infinite() {
                if x > 0.0 { "inf".into() } else { "-inf".into() }
            } else {
                format!("{x:.3}")
            })
        }
        _ => Err(Failed::Raised("TypeError".into())),
    }
}

/// `metrics(document)`: the status document as Prometheus' text format.
pub fn metrics(document: &Value) -> Result<String, Failed> {
    let get = |key: &str| match document {
        Value::Object(map) => map
            .get(key)
            .cloned()
            .ok_or_else(|| Failed::Raised("KeyError".into())),
        _ => Err(Failed::Raised("TypeError".into())),
    };
    let mut lines = Vec::new();
    for (name, said) in METRICS {
        lines.push(format!("# HELP {name} {said}"));
        lines.push(format!("# TYPE {name} gauge"));
        if name.ends_with("watcher_running") {
            let running = sql::py_eq(&get("watcher")?, &string("running"));
            lines.push(format!("{name} {}", i64::from(running)));
        } else if name.ends_with("recovery_on") {
            let on = sql::py_eq(&get("recovery")?, &string("on"));
            lines.push(format!("{name} {}", i64::from(on)));
        } else if name.ends_with("_pending") {
            lines.push(format!("{name} {}", percent_d(&get("pending")?)?));
        } else if name.ends_with("pending_state") {
            let Value::Object(states) = &get("states")? else {
                return Err(Failed::Raised("AttributeError".into()));
            };
            for (code, count) in states.iter() {
                lines.push(format!(
                    "{name}{{state=\"{}\"}} {}",
                    car_machine::pytext::py_str(&Value::Str(code.clone())),
                    percent_d(count)?
                ));
            }
        } else if name.ends_with("next_check_seconds") {
            let next = get("next_check_at")?;
            if !matches!(next, Value::Null) {
                lines.push(format!("{name} {}", percent_3f(&next)?));
            }
        } else {
            lines.push(format!("{name} {}", percent_3f(&get("written_at")?)?));
        }
    }
    Ok(lines.join("\n") + "\n")
}

// ------------------------------------------------------------------------------------------ what is done
/// `ALIAS`: `task ([1-9][0-9]{0,3})\Z`.
pub fn alias_place(alias: &str) -> Option<usize> {
    let digits = alias.strip_prefix("task ")?;
    let good = (1..=4).contains(&digits.len())
        && digits.bytes().all(|b| b.is_ascii_digit())
        && !digits.starts_with('0');
    if good { digits.parse().ok() } else { None }
}

fn snapshot_shape(text: &str) -> bool {
    text.len() == 16
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `resolve(layer, alias, listed)`: the record `alias` names on the list `listed` - read again now - or Stale.
pub fn resolve(layer: &dyn Layer, alias: &Value, listed: &Value) -> Result<Value, Failed> {
    let place = crate::state::py::text(alias).and_then(alias_place);
    let listed = crate::state::py::text(listed).filter(|text| snapshot_shape(text));
    let (Some(place), Some(listed)) = (place, listed) else {
        return Err(Failed::Stale);
    };
    let rows = layer.pending_rows()?;
    if snapshot(&rows) != listed || place > rows.len() {
        return Err(Failed::Stale);
    }
    Ok(rows[place - 1].clone())
}

fn enabled_of(answer: &Value) -> Result<Value, Failed> {
    match answer {
        Value::Object(map) => map
            .get("enabled")
            .cloned()
            .ok_or_else(|| Failed::Raised("KeyError".into())),
        _ => Err(Failed::Raised("TypeError".into())),
    }
}

/// `pause(layer)`.
pub fn pause(layer: &dyn Layer) -> Result<Value, Failed> {
    let enabled = enabled_of(&layer.set_enabled(false)?)?;
    Ok(object([("done", Value::Bool(true)), ("enabled", enabled)]))
}

/// `cancel(layer, alias, listed)`.
pub fn cancel(layer: &dyn Layer, alias: &Value, listed: &Value) -> Result<Value, Failed> {
    let record = resolve(layer, alias, listed)?;
    let found = layer.cancel_interruption(item(&record, "interruption_id")?, ACTOR)?;
    let changed = car_machine::pyval::truthy(field(&found, "changed"));
    Ok(object([
        ("done", Value::Bool(true)),
        ("task", alias.clone()),
        ("changed", Value::Bool(changed)),
    ]))
}

/// `release(layer, alias, listed)`.
pub fn release(layer: &dyn Layer, alias: &Value, listed: &Value) -> Result<Value, Failed> {
    let record = resolve(layer, alias, listed)?;
    layer.release_hold(
        item(&record, "interruption_id")?,
        item(&record, "thread_id")?,
        ACTOR,
    )?;
    Ok(object([
        ("done", Value::Bool(true)),
        ("task", alias.clone()),
    ]))
}

/// `lift_pause(layer)`.
pub fn lift_pause(layer: &dyn Layer) -> Result<Value, Failed> {
    let enabled = enabled_of(&layer.set_enabled(true)?)?;
    Ok(object([("done", Value::Bool(true)), ("enabled", enabled)]))
}
