//! What the card and the analytics' pass share (`engine/analytics.py`): the days offered, the pace of a window, which
//! totals are shown, and the homes read.

use std::sync::Arc;

use car_config::Paths;
use car_machine::json::{Map, Value};

use crate::codex::tokens;
use crate::control::meter::number;
use crate::proof::{Outcome, Record, Route, Standing};

pub const DAYS: [i64; 3] = [7, 30, 90];
pub const DEFAULT_DAYS: i64 = 7;
pub const PACE_SECONDS: f64 = 3600.0;
pub const PACE_SAMPLES: usize = 3;
pub const PACE_SPAN: f64 = 900.0;
/// MTOK, the measurement whose verdict picks the route.
pub const MTOK: &str = "mtok";

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    match value {
        Value::Object(map) => map.get(key).unwrap_or(&car_machine::json::NULL),
        _ => &car_machine::json::NULL,
    }
}

/// `route(verdict)`: "lifetime" where MTOK failed, else "per_day".
pub fn route(verdict: &Value) -> &'static str {
    if crate::control::kit::is(verdict, "fail") {
        "lifetime"
    } else {
        "per_day"
    }
}

/// `round(x, 1)`: CPython's correctly rounded result (the shortest repr of the double nearest x * 10, divided back).
fn round1(value: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    // CPython rounds through the decimal string of the exact double: format with 1 place does the same rounding of
    // the exact binary value, half to even on an exact tie.
    format!("{value:.1}").parse().unwrap_or(value)
}

/// `pace(samples, row, now)`: one usage window's share now, the change over the last hour, and when it would be full
/// at this pace (`eta`) - given only with enough samples, a rising slope, and an answer before the window resets.
pub fn pace(samples: &[Value], row: &Value, now: f64) -> Result<Value, &'static str> {
    // `row.get(...)` of a row that is no dict raises AttributeError (matched since seat proxy4a2)
    if !matches!(row, Value::Object(_)) {
        return Err("AttributeError");
    }
    let used = field(row, "used_percent").clone();
    let reset = field(row, "reset_at").clone();
    let mut found = Map::new();
    found.insert("bucket".into(), field(row, "bucket").clone());
    found.insert("minutes".into(), field(row, "minutes").clone());
    found.insert("used".into(), used.clone());
    found.insert("reset_at".into(), reset.clone());
    found.insert("change_hour".into(), Value::Null);
    found.insert("eta".into(), Value::Null);
    found.insert("enough".into(), Value::Bool(false));
    let mut start = now - PACE_SECONDS;
    let int = |value: &Value| match value {
        Value::Int(number) => number.as_i64(),
        _ => None,
    };
    if let (Some(reset), Some(minutes)) = (int(&reset), int(field(row, "minutes"))) {
        start = start.max((reset - minutes * 60) as f64);
    }
    let mut points: Vec<(f64, f64)> = Vec::new();
    for sample in samples {
        // `sample.get("bucket")` of a sample that is no dict raises AttributeError (seat proxy4a2: it was skipped)
        if !matches!(sample, Value::Object(_)) {
            return Err("AttributeError");
        }
        if !car_store::value::py_eq(field(sample, "bucket"), field(row, "bucket"))
            || !car_store::value::py_eq(field(sample, "minutes"), field(row, "minutes"))
        {
            continue;
        }
        let at = match sample {
            Value::Object(map) => map.get("at").cloned().unwrap_or(Value::Int(0.into())),
            _ => return Err("AttributeError"),
        };
        let at = number(&at).ok_or("TypeError")?;
        if !(start <= at && at <= now) {
            continue;
        }
        let reset_ok = matches!(reset, Value::Null) || {
            let held = field(sample, "reset_at");
            matches!(held, Value::Null) || car_store::value::py_eq(held, &reset)
        };
        if !reset_ok {
            continue;
        }
        // `float(sample["used_percent"])`.
        let share = match sample {
            Value::Object(map) => map.get("used_percent").ok_or("KeyError")?,
            _ => return Err("TypeError"),
        };
        let share = match share {
            Value::Bool(flag) => f64::from(u8::from(*flag)),
            // `float(text)`: the number a text says (its spaces stripped), else ValueError (seat proxy4a2: TypeError)
            Value::Str(text) => car_machine::pytext::py_str(&Value::Str(text.clone()))
                .trim()
                .parse::<f64>()
                .map_err(|_| "ValueError")?,
            other => number(other).ok_or("TypeError")?,
        };
        points.push((at, share));
    }
    points.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let used_number = match &used {
        Value::Int(_) | Value::Float(_) => number(&used),
        Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
        _ => None,
    };
    if let (Some(first), Some(used)) = (points.first(), used_number) {
        found.insert("change_hour".into(), Value::Float(round1(used - first.1)));
    }
    if points.len() < PACE_SAMPLES || points[points.len() - 1].0 - points[0].0 < PACE_SPAN {
        return Ok(Value::Object(found));
    }
    found.insert("enough".into(), Value::Bool(true));
    let count = points.len() as f64;
    let mean_t = points.iter().map(|(at, _)| at).sum::<f64>() / count;
    let mean_u = points.iter().map(|(_, share)| share).sum::<f64>() / count;
    let spread: f64 = points.iter().map(|(at, _)| (at - mean_t).powi(2)).sum();
    if spread <= 0.0 {
        return Ok(Value::Object(found));
    }
    let slope = points
        .iter()
        .map(|(at, share)| (at - mean_t) * (share - mean_u))
        .sum::<f64>()
        / spread;
    let Some(used) = used_number.filter(|_| slope > 0.0) else {
        return Ok(Value::Object(found));
    };
    let eta = now + (100.0 - used).max(0.0) / slope;
    if let Some(reset) = int(&reset)
        && eta >= reset as f64
    {
        return Ok(Value::Object(found));
    }
    found.insert("eta".into(), Value::Int((eta.trunc() as i64).into()));
    Ok(Value::Object(found))
}

/// The product's homes: `tokens.watched_homes(paths)` over this process's environment.
pub fn watched(paths: &Paths) -> Vec<String> {
    let env = |name: &str| std::env::var(name).ok();
    let config_os = car_config::Os::here(false, Arc::new(crate::codex::home::PlatformLinks));
    tokens::watched_homes(
        Some(&paths.home),
        Some(std::path::Path::new(&paths.settings_file)),
        &env,
        &config_os,
        &car_codex::system::PolicyOs,
    )
}

/// The card's route in a world that keeps local evidence: lifetime where MTOK failed on the Codex in force, or where
/// the last pass on it was CONTRADICTED (two failed in a row); per day otherwise. Evidence that cannot be read
/// (`readable` false) answers v0.6.26's route: a FAIL made anywhere narrows.
pub fn route_here(standing: Standing, record: Option<&Record>, readable: bool) -> &'static str {
    match standing {
        Standing::FailHere => "lifetime",
        Standing::Pass => "per_day",
        Standing::FailElsewhere if !readable => "lifetime",
        Standing::FailElsewhere | Standing::Unsettled => {
            if record.and_then(|record| record.last) == Some(Outcome::Contradicted) {
                "lifetime"
            } else {
                "per_day"
            }
        }
    }
}

/// Whether [`route_here`]'s lifetime totals were decided at runtime (seat ntc, NARROW-TRY-DESIGN 2.6 "the narrower
/// route, decided at runtime"): the last pass on the Codex in force was CONTRADICTED while MTOK did not settle it here -
/// unmeasured, or failed only on another Codex with evidence that can be read. False for every other answer (a FAIL made
/// here, unreadable evidence, per day), where the card keeps v0.6.26's sentence.
pub fn decided_by_check(standing: Standing, record: Option<&Record>, readable: bool) -> bool {
    let unsettled = match standing {
        Standing::Unsettled => true,
        Standing::FailElsewhere => readable,
        Standing::FailHere | Standing::Pass => false,
    };
    unsettled && record.and_then(|record| record.last) == Some(Outcome::Contradicted)
}

/// The route [`route_here`] keeps its records under.
pub const ROUTE: Route = Route::AnalyticsPerDay;
