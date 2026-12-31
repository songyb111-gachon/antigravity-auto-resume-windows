//! When a queued prompt goes, as a person said it: the one rule of an add and of an edit (`state/prompts.py`).

use car_machine::json::Value;

use super::errors::{Error, Result};
use super::prompts::WORDS_LIMIT;
use super::py;
use super::schema::PROMPT_SPAN;
use super::small::blank;
use super::sql::{int, py_eq};
use crate::vocabulary::{PromptEvery, PromptTrigger, Refusal, WhileRunning};

/// What `_occasion` gives: (trigger, every, while_running, due, until).
pub(super) type Occasion = (
    &'static str,
    Option<&'static str>,
    &'static str,
    f64,
    Option<f64>,
);

/// `_occasion(words, trigger, at, every, occurrences, until, while_running, current)`; `kept`: the time is the one the
/// prompt already waits for, which may have come (it waits for a turn, or for the one before it).
#[allow(clippy::too_many_arguments)]
pub(super) fn occasion(
    words: &Value,
    trigger: &Value,
    at: &Value,
    every: &Value,
    occurrences: &Value,
    until: &Value,
    running: &Value,
    current: f64,
    kept: bool,
) -> Result<Occasion> {
    let fits = match words {
        Value::Str(text) => !blank(text) && text.len() as i64 <= WORDS_LIMIT,
        _ => false,
    };
    if !fits {
        return Err(Error::refused(Refusal::PromptRefused.as_str()));
    }
    let invalid = || Error::refused(Refusal::OccasionInvalid.as_str());
    let trigger = py::closed(trigger, PromptTrigger::ALL, "trigger").map_err(|_| invalid())?;
    let every = py::closed_or_none(every, PromptEvery::ALL, "every").map_err(|_| invalid())?;
    let running = py::closed(running, WhileRunning::ALL, "while_running").map_err(|_| invalid())?;
    if trigger == PromptTrigger::AfterTurn.as_str() && running != WhileRunning::Queue.as_str() {
        return Err(invalid());
    }
    let (shaped, due) = if trigger == PromptTrigger::AfterTurn.as_str() {
        (
            matches!(at, Value::Null)
                && every.is_none()
                && py_eq(occurrences, &int(1))
                && matches!(until, Value::Null),
            Value::Float(current),
        )
    } else {
        let count = py::small(occurrences).filter(|count| (1..31).contains(count));
        (
            !matches!(at, Value::Null)
                && every.is_some() == (trigger == PromptTrigger::Recurring.as_str())
                && count.is_some()
                && (count == Some(1) || trigger == PromptTrigger::Recurring.as_str()),
            at.clone(),
        )
    };
    let due = match py::timestamp(&due, "time") {
        Ok(due) => due,
        Err(Error::State { .. }) => return Err(invalid()),
        Err(other) => return Err(other),
    };
    let until = match until {
        Value::Null => None,
        other => match py::timestamp(other, "until") {
            Ok(until) => Some(until),
            Err(Error::State { .. }) => return Err(invalid()),
            Err(other) => return Err(other),
        },
    };
    if !shaped
        || (trigger != PromptTrigger::AfterTurn.as_str() && !kept && due < current - 60.0)
        || until.is_some_and(|until| !(current < until && until <= current + PROMPT_SPAN as f64))
    {
        return Err(invalid());
    }
    Ok((trigger, every, running, due, until))
}
