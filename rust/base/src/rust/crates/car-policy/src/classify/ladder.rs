//! `ladder.py`: how long a temporary failure waits before its continuation - the ladders, and what a person is
//! shown. Pure: nothing here reads a clock, a file or Codex.

use car_machine::json::Value;
use car_machine::pytext;
use car_machine::pyval::Py;

use super::value::{dict_or_empty, get, in_tuple, python_int, text};
pub use super::vocab_gen::ladder::{
    CEILINGS, CUSTOM, DEFAULT_CEILING, DEFAULT_STEPS, DEFAULT_TIMING, EARLY_STATES, FIRST_WAITS,
    LATER_WAITS, STEP_FIELDS, TIMINGS, WAITS,
};
use crate::settings::ownvalues::{Own, amount};

pub use super::codex_timing::*;

/// `OWN[field]`.
pub fn own(field: &str) -> Option<&'static Own> {
    if field == STEP_FIELDS[0] {
        Some(&OWN_FIRST)
    } else if STEP_FIELDS[1..].contains(&field) {
        Some(&OWN_LATER)
    } else if field == "chain_time_ceiling" {
        Some(&OWN_CEILING)
    } else {
        None
    }
}

/// `WAIT_SECONDS[RetryWait(word)]`.
pub fn wait_seconds(word: &str) -> Option<i64> {
    WAIT_SECONDS
        .iter()
        .find(|(each, _)| *each == word)
        .map(|(_, seconds)| *seconds)
}

/// `choices_for(field)`: the waits one step of the Custom ladder may be.
pub fn choices_for(field: &str) -> &'static [&'static str] {
    if field == STEP_FIELDS[0] {
        FIRST_WAITS
    } else {
        LATER_WAITS
    }
}

/// `timing(values)`: the timing chosen; anything else is Normal.
pub fn timing(values: &Value) -> &'static str {
    let chosen = get(dict_or_empty(values), "retry_timing");
    TIMINGS
        .iter()
        .copied()
        .find(|each| text(chosen) == Some(*each))
        .unwrap_or(DEFAULT_TIMING)
}

/// `custom_steps(values)`: the five Custom waits in seconds.
pub fn custom_steps(values: &Value) -> [i64; 5] {
    let values = dict_or_empty(values);
    let mut found = [0; 5];
    for (at, (field, default)) in STEP_FIELDS.iter().zip(DEFAULT_STEPS).enumerate() {
        let chosen = get(values, field);
        let spec = own(field).expect("a step has its own");
        found[at] = match amount(spec, chosen).and_then(|measured| measured.number()) {
            Some(seconds) => seconds,
            None => {
                let word = if in_tuple(chosen, choices_for(field)) {
                    text(chosen).unwrap_or(default)
                } else {
                    default
                };
                wait_seconds(word).expect("a choice is a wait")
            }
        };
    }
    found
}

/// `ladder(values)`: the five waits in effect.
pub fn ladder(values: &Value) -> [i64; 5] {
    let chosen = timing(values);
    if chosen == CUSTOM {
        return custom_steps(values);
    }
    PRESETS
        .iter()
        .find(|(name, _)| *name == chosen)
        .map(|(_, steps)| *steps)
        .expect("a timing other than Custom is a preset")
}

/// `walks(values)`: whether the n-th attempt waits the n-th wait (Custom only).
pub fn walks(values: &Value) -> bool {
    timing(values) == CUSTOM
}

/// `wait_before(values, attempt, category)`: the wait before the `attempt`-th attempt at a task (1 for its first).
pub fn wait_before(values: &Value, attempt: &Value, category: &Value) -> Py<i64> {
    let steps = ladder(values);
    let walking = walks(values);
    let index = if walking {
        let count = python_int(attempt)?.min(steps.len() as i128);
        (count - 1).max(0) as usize
    } else {
        0
    };
    let mut delay = steps[index];
    if text(category) == Some(RATE_LIMIT) && (index == 0 || !walking) {
        delay = delay.max(RATE_LIMIT_FIRST);
    }
    Ok(delay)
}

/// `preview(values)`: the wait before each of five attempts at a task, if each continuation fails at once.
pub fn preview(values: &Value) -> Vec<i64> {
    let steps = ladder(values);
    if walks(values) {
        let mut found = vec![steps[0]];
        found.extend(steps[1..].iter().map(|step| (*step).max(SPACING)));
        return found;
    }
    let mut found = vec![steps[0]];
    found.extend(std::iter::repeat_n(steps[0] + SPACING, steps.len() - 1));
    found
}

/// `previews()`: every preset's preview, in the presets' order.
pub fn previews() -> Vec<(&'static str, Vec<i64>)> {
    PRESETS
        .iter()
        .map(|(name, _)| {
            let mut values = car_machine::json::Map::new();
            values.insert("retry_timing".into(), Value::from(*name));
            (*name, preview(&Value::Object(values)))
        })
        .collect()
}

/// `round(x, 6)`: correctly rounded to six places, ties to even, as CPython rounds a float.
fn round6(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{x:.6}").parse().unwrap_or(x)
}

/// `jittered(delay, values, draw)`: `delay`, lengthened by up to a fifth when jitter is on.
pub fn jittered(delay: &Value, values: &Value, draw: &Value) -> Py<Value> {
    if !matches!(
        get(dict_or_empty(values), "retry_jitter"),
        Value::Bool(true)
    ) {
        return Ok(delay.clone());
    }
    let share = match draw {
        Value::Float(x) if (0.0..1.0).contains(x) => *x,
        _ => 0.0,
    };
    let base = match delay {
        Value::Bool(on) => f64::from(u8::from(*on)),
        Value::Int(number) => pytext::to_float(&Value::Int(number.clone()))?,
        Value::Float(x) => *x,
        _ => return Err("TypeError"),
    };
    let rounded = round6(base * (1.0 + JITTER_SHARE * share));
    if rounded.is_nan() {
        return Err("ValueError");
    }
    if rounded.is_infinite() {
        return Err("OverflowError");
    }
    let ceiled = rounded.ceil();
    if ceiled.abs() < 9.0e18 {
        Ok(Value::from(ceiled as i64))
    } else {
        Ok(Value::Int(
            car_machine::json::Int::parse(&format!("{ceiled:.0}")).ok_or("OverflowError")?,
        ))
    }
}

/// `ceiling(values)`: the time ceiling in seconds, or None.
pub fn ceiling(values: &Value) -> Option<i64> {
    let chosen = get(dict_or_empty(values), "chain_time_ceiling");
    if let Some(word) = text(chosen)
        && let Some((_, seconds)) = CEILING_SECONDS.iter().find(|(each, _)| *each == word)
    {
        return *seconds;
    }
    amount(&OWN_CEILING, chosen).and_then(|found| found.number())
}
