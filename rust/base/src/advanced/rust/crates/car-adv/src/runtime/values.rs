//! Python values as the runtime reads them: a dict, a field, a record's key, a number, an answer word.

use super::*;

// ------------------------------------------------------------------ Python values

/// `isinstance(value, dict)`.
pub(crate) fn object(value: &Value) -> Option<&Map> {
    match value {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

static NULL: Value = Value::Null;

/// `record.get(name)` of a dict (None for anything else, where the reference guards it).
pub(crate) fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    object(value).and_then(|map| map.get(name)).unwrap_or(&NULL)
}

/// The key a record is held under in the runtime's tables: `record.get("interruption_id")` (None for a record that is
/// not a dict, or has none).
pub(crate) fn key_of(record: &Value) -> String {
    key_value(field(record, "interruption_id"))
}

/// A Python dict key, written so that keys Python takes as one (`1`, `1.0`, `True`) are one.
pub(crate) fn key_value(value: &Value) -> String {
    let write = |value: &Value| {
        car_machine::json::to_string(value, &Default::default()).unwrap_or_default()
    };
    match value {
        Value::Null => "None".into(),
        Value::Str(text) => format!("s{}", String::from_utf8_lossy(text.as_bytes())),
        Value::Bool(flag) => format!("n{}", i64::from(*flag)),
        Value::Int(_) => format!("n{}", write(value)),
        Value::Float(number) if number.fract() == 0.0 && number.abs() < 9.0e15 => {
            format!("n{}", *number as i64)
        }
        other => format!("j{}", write(other)),
    }
}

/// `isinstance(value, (int, float)) and not isinstance(value, bool)`: the number, if it is one.
pub(crate) fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(number) => Some(number.as_i64().map_or(f64::INFINITY, |n| n as f64)),
        Value::Float(number) => Some(*number),
        _ => None,
    }
}

/// `answer in words` (equality, so a text equal to a word counts).
pub(crate) fn said_in(said: &Said, words: &[&str]) -> bool {
    said.text().is_some_and(|text| words.contains(&text))
}

/// Every answer word (`domain.plug.ANSWERS`).
pub const ANSWER_WORDS: &[&str] = car_policy::plug::vocab_gen::domain_plug::ANSWERS;

/// `_word(answer, point)`: what the journal may say an answer was - its word if it is one of the answers, else the
/// point it was given at.
pub(crate) fn journal_word(said: &Said, point: Point) -> String {
    match said.text() {
        Some(word)
            if ANSWER_WORDS.contains(&word)
                || car_policy::plug::Alternative::BETA
                    .iter()
                    .any(|beta| beta.as_str() == word) =>
        {
            word.to_owned()
        }
        _ => point.as_str().to_owned(),
    }
}

// ------------------------------------------------------------------ the lock

/// `getattr(NULL, HOOKS[point])(*arguments)`: DEFER - and at P5 the backend it was handed.
pub(crate) fn null_answer(point: Point) -> Said {
    if point == Point::Sender {
        Said::Backend
    } else {
        Said::Defer
    }
}
