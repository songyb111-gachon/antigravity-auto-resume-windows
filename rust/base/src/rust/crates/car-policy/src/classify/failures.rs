//! `failures.py`: a failed Codex turn classified into one recovery category, from the structured values Codex
//! writes; a message is read only where there is no structured code at all, for a short list of transport failures.
//!
//! An error this cannot place is `unknown`, and `unknown` is never retried. No error text leaves here: a category, or
//! the error's shape (its code, a status, its form, whether it had a message), never the message.

use car_machine::json::{Map, Str, Value};
use car_machine::lax::Lax;
use car_machine::pyval::{self, Py};
pub use car_machine::vocab_gen::domain_vocabulary::FailureCategory;

use super::text;
use super::value::{dict_get, get, in_set, object};
pub use super::vocab_gen::failures::{
    ADMISSIBLE, CATEGORIES, CONTEXT_FULL, DECISION_FRAGMENTS, RESERVED, TERMINAL, TRANSIENT,
    UNKNOWN, USAGE_LIMIT,
};
use crate::plug::vocab_gen::domain_plug::TAKE_UP;
use crate::plug::{Alternative, FailureForm, paced_as};

use super::codex::{self, RETRY_AFTER_KEYS, STATUS_KEYS, TAG_KEYS};
pub use super::codex::{CODES, MAX_RETRY_AFTER};
use super::rules::{self, Facts};
mod reset;
pub use reset::*;

/// `CODES.get(tag)`.
pub fn code_category(tag: &str) -> Option<&'static str> {
    rules::lookup(CODES, tag)
}

fn is_code(tag: &Str) -> bool {
    tag.as_str().is_some_and(|tag| code_category(tag).is_some())
}

/// `type(value) is int` and its value as Python compares it.
fn int_status(value: &Value) -> Option<i128> {
    match value {
        Value::Int(number) => Some(number.to_string().parse::<i128>().unwrap_or(i128::MAX)),
        _ => None,
    }
}

/// `_tag_and_status(info)`: a bare variant name, or a tagged object with a payload. The status is `type(x) is int`
/// (as i128; an int past it compares as past every status).
fn tag_and_status(info: &Value) -> (Option<Str>, Option<i128>) {
    let map = match info {
        Value::Str(tag) => return (Some(tag.clone()), None),
        Value::Object(map) => map,
        _ => return (None, None),
    };
    map_tag_and_status(map)
}

fn map_tag_and_status(map: &Map) -> (Option<Str>, Option<i128>) {
    let mut tag = None;
    for key in TAG_KEYS {
        if let Some(Value::Str(value)) = map.get(*key)
            && !value.is_empty()
        {
            tag = Some(value.clone());
            break;
        }
    }
    let mut info: &Map = map;
    static EMPTY: std::sync::LazyLock<Map> = std::sync::LazyLock::new(Map::new);
    if tag.is_none()
        && map.len() == 1
        && let Some((key, payload)) = map.iter().next()
    {
        // A duration is a field, not an externally tagged HTTP failure.
        if key
            .as_str()
            .is_some_and(|name| RETRY_AFTER_KEYS.contains(&name))
        {
            return (None, None);
        }
        tag = Some(key.clone());
        if let Some(status) = int_status(payload) {
            // A new counter or duration is not an HTTP response.
            let known = is_code(key) || key.as_str().is_some_and(|key| STATUS_KEYS.contains(&key));
            return (tag, known.then_some(status));
        }
        info = match payload {
            Value::Object(inner) => inner,
            _ => &EMPTY,
        };
    }
    let status = STATUS_KEYS
        .iter()
        .find_map(|key| info.get(*key).and_then(int_status));
    (tag, status)
}

/// A failure from Codex, preserving odd structured values and text kinds.
#[derive(Clone, Debug, PartialEq)]
pub struct CodexFailure {
    pub info: Lax<Map>,
    pub message: Lax<Str>,
}

impl CodexFailure {
    pub fn decode(info: &Value, message: &Value) -> Self {
        Self {
            info: match info {
                Value::Object(map) => Lax::Typed(map.clone()),
                value => Lax::Odd(value.clone()),
            },
            message: Lax::decode(message.clone()),
        }
    }
}

pub fn classify_typed(failure: &CodexFailure) -> FailureCategory {
    let (tag, status) = match &failure.info {
        Lax::Typed(map) => map_tag_and_status(map),
        Lax::Odd(value) => tag_and_status(value),
    };
    classify_parts(
        tag,
        status,
        matches!(&failure.info, Lax::Odd(Value::Null)),
        failure.message.typed(),
    )
}

/// Compatibility entry point; borrow the original values so a deep or large outside object is not copied.
pub fn classify(info: &Value, message: &Value) -> &'static str {
    let (tag, status) = tag_and_status(info);
    let message = match message {
        Value::Str(text) => Some(text),
        _ => None,
    };
    classify_parts(tag, status, matches!(info, Value::Null), message).as_str()
}

fn classify_parts(
    tag: Option<Str>,
    status: Option<i128>,
    info_is_null: bool,
    message: Option<&Str>,
) -> FailureCategory {
    if tag.is_some() || status.is_some() {
        let facts = Facts {
            tag: tag.as_ref().and_then(Str::as_str),
            status,
            ..Facts::default()
        };
        return FailureCategory::parse(rules::decide(codex::STRUCTURED, &facts))
            .unwrap_or(FailureCategory::Unknown);
    }
    if !info_is_null {
        return FailureCategory::Unknown;
    }
    if let Some(message) = message {
        let length = message.len();
        if 0 < length && length <= codex::MESSAGE_LIMIT {
            let lowered = text::lower(message);
            // A14: an explicit refusal in an unstructured error outweighs a transport symptom.
            if text::refusal(&lowered, codex::REFUSALS) {
                return FailureCategory::Unknown;
            }
            for (alternatives, category) in codex::MESSAGE_PATTERNS {
                if text::search_bounded(&lowered, alternatives) {
                    return FailureCategory::parse(category).unwrap_or(FailureCategory::Unknown);
                }
            }
        }
    }
    FailureCategory::Unknown
}

/// `wait_seconds(value)`: whole seconds from 1 to a week, or None.
pub fn wait_seconds(value: &Value) -> Option<i64> {
    match value {
        Value::Int(number) => number
            .as_i64()
            .filter(|seconds| (1..=MAX_RETRY_AFTER).contains(seconds)),
        _ => None,
    }
}

/// `retry_after(error_info)`: the wait a structured error names, in its variant's own payload, or None.
pub fn retry_after(info: &Value) -> Option<i64> {
    let mut payload = info;
    if let Value::Object(map) = info
        && map.len() == 1
        && !TAG_KEYS.iter().any(|key| map.contains_key(*key))
    {
        payload = map.values().next()?;
    }
    let Value::Object(payload) = payload else {
        return None;
    };
    RETRY_AFTER_KEYS
        .iter()
        .find_map(|key| wait_seconds(get(payload, key)))
}

/// `is_recoverable(category)`: a usage limit, or a temporary kind.
pub fn is_recoverable(category: &str) -> bool {
    category == USAGE_LIMIT || TRANSIENT.contains(&category)
}

/// `is_recoverable(category)` of any value: an unhashable one raises TypeError, as `in TRANSIENT` does.
pub fn is_recoverable_value(category: &Value) -> Py<bool> {
    if pyval::is(category, USAGE_LIMIT) {
        return Ok(true);
    }
    in_set(category, TRANSIENT)
}

/// `TAG_SHAPE.fullmatch(code)`: a letter, then up to 63 letters and digits, ASCII.
pub fn tag_shape(code: &str) -> bool {
    let bytes = code.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= codex::TAG_LIMIT
        && bytes.first().is_some_and(u8::is_ascii_alphabetic)
        && bytes.iter().all(u8::is_ascii_alphanumeric)
}

fn tag_shape_str(code: &Str) -> bool {
    code.as_str().is_some_and(tag_shape)
}

/// `decision_tag(code)`: whether a code may name a decision of a person's (a fragment of DECISION_FRAGMENTS in it,
/// ignoring case).
pub fn decision_tag(code: &Value) -> bool {
    let Value::Str(code) = code else {
        return false;
    };
    let lowered = text::lower(code);
    DECISION_FRAGMENTS
        .iter()
        .any(|fragment| text::contains(&lowered, fragment))
}

/// Whether `_tag_and_status` took the variant name from the KEY of a one-key object (serde's externally tagged form)
/// and not from a tag word's text value.
fn named_by_its_key(info: &Value) -> bool {
    matches!(info, Value::Object(map) if map.len() == 1
        && !TAG_KEYS.iter().any(|key| matches!(map.get(*key), Some(Value::Str(value)) if !value.is_empty())))
}

/// `shape(error_info, message)`: `{code, status, form, has_message}`.
pub fn shape(info: &Value, message: &Value) -> Value {
    let has_message = matches!(message, Value::Str(text) if text::has_non_space(text));
    let (mut tag, status) = tag_and_status(info);
    let status = status.filter(|status| (100..=599).contains(status));
    if tag
        .as_ref()
        .is_some_and(|tag| tag.as_str().is_some_and(|tag| STATUS_KEYS.contains(&tag)))
    {
        tag = None;
    }
    // F2 (AUDIT-v0628): a one-key object whose key is a tag word ("type": 5) has no variant name - the tag word is its
    // field, and the value is no text - so it names no code of Codex's. v0.6.26 read the key as the variant and
    // `unknown_code` would have reported `type` as a code this version does not know (a false B9 report).
    if named_by_its_key(info)
        && tag
            .as_ref()
            .is_some_and(|tag| tag.as_str().is_some_and(|tag| TAG_KEYS.contains(&tag)))
    {
        tag = None;
    }
    let (form, code) = if matches!(info, Value::Null) {
        (
            if has_message {
                FailureForm::MessageOnly.as_str()
            } else {
                FailureForm::Absent.as_str()
            },
            Value::Null,
        )
    } else if let Some(tag) = tag
        .as_ref()
        .filter(|tag| is_code(tag) || tag_shape_str(tag))
    {
        (FailureForm::Tagged.as_str(), Value::Str(tag.clone()))
    } else if tag.is_none() && status.is_some() {
        (FailureForm::StatusOnly.as_str(), Value::Null)
    } else {
        (FailureForm::Unrecognised.as_str(), Value::Null)
    };
    object([
        ("code", code),
        (
            "status",
            status.map_or(Value::Null, |status| Value::from(status as i64)),
        ),
        ("form", Value::from(form)),
        ("has_message", Value::Bool(has_message)),
    ])
}

/// `unknown_code(entry)`: the code of a failure classified unknown whose structured error is tagged with a code
/// outside CODES, or None. `entry` is one of `latest_failures`' with its `shape`.
pub fn unknown_code(entry: &Value) -> Py<Value> {
    let facts = match entry {
        Value::Object(map) => get(map, "shape"),
        _ => return Ok(Value::Null),
    };
    let Value::Object(facts) = facts else {
        return Ok(Value::Null);
    };
    if !pyval::is(dict_get(entry, "category")?, UNKNOWN)
        || !pyval::is(get(facts, "form"), FailureForm::Tagged.as_str())
    {
        return Ok(Value::Null);
    }
    Ok(match get(facts, "code") {
        Value::Str(code) if !is_code(code) && tag_shape_str(code) => Value::Str(code.clone()),
        _ => Value::Null,
    })
}

/// `400 <= status <= 499` of a value: a number by value, anything else TypeError.
fn status_between(status: &Value, low: i64, high: i64) -> Py<bool> {
    Ok(pyval::less_or_equal(&Value::from(low), status)?
        && pyval::less_or_equal(status, &Value::from(high))?)
}

/// `_plain_code(facts)`: a code of Codex's this product does not know, naming no decision, and no 4xx beside it.
fn plain_code(facts: &Value, status: &Value) -> Py<bool> {
    let code = dict_get(facts, "code")?;
    if !pyval::is(dict_get(facts, "form")?, FailureForm::Tagged.as_str()) {
        return Ok(false);
    }
    let Value::Str(code_text) = code else {
        return Ok(false);
    };
    if is_code(code_text) || decision_tag(code) {
        return Ok(false);
    }
    Ok(matches!(status, Value::Null) || !status_between(status, 400, 499)?)
}

/// `answer in PACED_AS`: a dict's key test, which hashes `answer`.
fn paced(answer: &Value) -> Py<Option<&'static str>> {
    pyval::hashable(answer)?;
    Ok(super::value::text(answer).and_then(|word| Alternative::parse(word).and_then(paced_as)))
}

/// `admits(facts, answer)`: whether core would carry out `answer` for the failure `facts` describe (a category and
/// its `shape`), whatever a plug says.
pub fn admits(facts: &Value, answer: &Value) -> Py<bool> {
    let category = dict_get(facts, "category")?;
    let code = dict_get(facts, "code")?;
    let status = dict_get(facts, "status")?;
    if pyval::is(answer, Alternative::Capacity.as_str()) {
        return Ok(pyval::is(category, "server_5xx") && pyval::is(code, codex::CAPACITY));
    }
    if paced(answer)?.is_some() {
        return Ok(pyval::is(category, UNKNOWN) && plain_code(facts, status)?);
    }
    if !pyval::is(answer, Alternative::Admit.as_str()) {
        return Ok(false);
    }
    if pyval::is(category, "terminal_invalid") {
        return Ok(pyval::is(code, CONTEXT_FULL));
    }
    if pyval::is(category, UNKNOWN) {
        return plain_code(facts, status);
    }
    if pyval::is(category, "terminal_auth") && pyval::is(code, codex::AUTH) {
        return Ok(matches!(status, Value::Null) || pyval::eq(status, &Value::from(401)));
    }
    if pyval::is(category, "terminal_auth") {
        return Ok(
            plain_code(facts, &car_machine::json::NULL)? && pyval::eq(status, &Value::from(401))
        );
    }
    if pyval::is(category, "terminal_failure") {
        return Ok(pyval::is(code, codex::EXHAUSTED)
            && (matches!(status, Value::Null) || status_between(status, 500, 599)?));
    }
    Ok(false)
}

/// `_FOLLOWS`: the kind whose switch in Settings each relaxation follows.
fn follows(answer: &str) -> Option<&'static str> {
    if answer == Alternative::Capacity.as_str() {
        return Some("server_5xx");
    }
    Alternative::parse(answer).and_then(paced_as)
}

/// `takes(facts, recovers)`: the answers core would carry out for this failure now, sorted (a frozenset).
pub fn takes(facts: &Value, recovers: &dyn Fn(&str) -> bool) -> Py<Vec<&'static str>> {
    let mut found = Vec::new();
    for answer in TAKE_UP {
        if admits(facts, &Value::from(*answer))? && follows(answer).is_none_or(recovers) {
            found.push(*answer);
        }
    }
    Ok(found)
}

/// `readmits(category, answer)`: whether known_failure (P3) takes `answer` for a record of `category` that P17 took up.
pub fn readmits(category: &Value, answer: &Value) -> Py<bool> {
    if pyval::is(answer, Alternative::Admit.as_str()) {
        return in_set(category, ADMISSIBLE);
    }
    if pyval::is(answer, Alternative::Capacity.as_str()) {
        return Ok(pyval::is(category, "server_5xx"));
    }
    Ok(paced(answer)?.is_some() && pyval::is(category, UNKNOWN))
}
