//! Read borrowed page fields. Nothing returned here owns a message, preview, or error description.
use crate::{Error, Result, system::object, values};
use car_machine::{
    domain::ids,
    json::{Map, Value, to_string},
    pyval,
    vocab_gen::domain_ids::MARKER_PREFIX,
};
use car_policy::classify::failures;

pub(super) fn map(value: &Value) -> Result<&Map> {
    if let Value::Object(m) = value {
        Ok(m)
    } else {
        Err(Error::unavailable())
    }
}
pub(super) fn get<'a>(m: &'a Map, key: &str) -> Result<&'a Value> {
    m.get(key).ok_or_else(Error::unavailable)
}
pub(super) fn text<'a>(m: &'a Map, key: &str) -> Result<&'a str> {
    pyval::text(get(m, key)?).ok_or_else(Error::unavailable)
}
pub(super) fn uuid<'a>(m: &'a Map, key: &str) -> Result<&'a str> {
    if !ids::is_uuid(get(m, key)?) {
        return Err(Error::unavailable());
    }
    text(m, key)
}
pub(super) fn item_id(m: &Map) -> Result<&str> {
    let key = text(m, "id")?;
    if key.len() > 128
        || key.is_empty()
        || !key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
    {
        return Err(Error::unavailable());
    }
    Ok(key)
}

pub(super) fn encode(value: &Value) -> Result<String> {
    to_string(value, &Default::default()).map_err(|_| Error::unavailable())
}

#[derive(PartialEq, Eq)]
pub(super) struct Turn {
    pub id: String,
    pub status: String,
    pub start: i64,
    pub end: Option<i64>,
    pub error: Option<String>,
}

fn time(value: &Value) -> Result<i64> {
    if let Value::Int(at) = value
        && values::epoch(value)?
    {
        return at.as_i64().ok_or_else(Error::unavailable);
    }
    Err(Error::unavailable())
}

pub(super) fn turn(row: &Map) -> Result<Turn> {
    let status = text(row, "status")?;
    let start = time(get(row, "startedAt")?)?;
    let end = match get(row, "completedAt")? {
        Value::Null => None,
        v => Some(time(v)?),
    };
    if !values::KNOWN_STATUSES.contains(&status)
        || end.is_some_and(|at| at < start)
        || (status == "inProgress") != end.is_none()
    {
        return Err(Error::unavailable());
    }
    let error = match get(row, "error")? {
        Value::Null if status != "failed" => None,
        v => Some(error_info(map(v)?)?),
    };
    Ok(Turn {
        id: uuid(row, "id")?.to_owned(),
        status: status.to_owned(),
        start,
        end,
        error,
    })
}

// Preserve the status and Retry-After when policy uses them. Never replace a
// structured refusal with a retryable bare tag, or classify from retained prose.
fn error_info(error: &Map) -> Result<String> {
    let info = get(error, "codexErrorInfo")?;
    let message = get(error, "message")?;
    if !matches!(message, Value::Str(_)) {
        return Err(Error::unavailable());
    }
    let shape = failures::shape(info, message);
    let fields = map(&shape)?;
    let code = text(fields, "code")?;
    if failures::code_category(code).is_none() {
        return Err(Error::unavailable());
    }
    let mut facts = vec![("type", Value::from(code))];
    if let status @ Value::Int(_) = get(fields, "status")? {
        facts.push(("httpStatusCode", status.clone()));
    }
    if let Some(seconds) = failures::retry_after(info) {
        facts.push(("retryAfterSeconds", Value::from(seconds)));
    }
    let tag = if facts.len() == 1 {
        Value::from(code)
    } else {
        object(facts)
    };
    // shape() only asks whether the message is nonblank.
    let present = if get(fields, "has_message")? == &Value::Bool(true) {
        Value::lit("+")
    } else {
        Value::lit("")
    };
    if failures::classify(info, message) != failures::classify(&tag, &present)
        || failures::shape(&tag, &present) != shape
    {
        return Err(Error::unavailable());
    }
    encode(&object(vec![("codexErrorInfo", tag), ("message", present)]))
}

// instr() also sees a marker outside a user text (including in an agent
// quotation). Dropping such a match would let marker_presence return zero.
// Count prefixes in the whole item, then account for every one in user text.
fn prefixes(row: &Map) -> Result<usize> {
    let mut stack: Vec<_> = row.values().collect();
    let mut count = 0;
    while let Some(value) = stack.pop() {
        match value {
            Value::Str(s) => {
                count += s
                    .as_str()
                    .ok_or_else(Error::unavailable)?
                    .matches(MARKER_PREFIX)
                    .count()
            }
            Value::Object(m) => {
                if m.keys()
                    .any(|k| k.as_str().is_none_or(|s| s.contains(MARKER_PREFIX)))
                {
                    return Err(Error::unavailable());
                }
                stack.extend(m.values());
            }
            Value::Array(a) => stack.extend(a),
            _ => {}
        }
    }
    if count > 64
        || row
            .keys()
            .any(|k| k.as_str().is_none_or(|s| s.contains(MARKER_PREFIX)))
    {
        return Err(Error::unavailable());
    }
    Ok(count)
}

fn markers(row: &Map, field: &str) -> Result<Vec<Value>> {
    let total = prefixes(row)?;
    let Value::Array(parts) = get(row, field)? else {
        return Err(Error::unavailable());
    };
    let mut kept = Vec::new();
    for part in parts {
        let part = map(part)?;
        match text(part, "type")? {
            "text" => {
                let words = text(part, "text")?;
                for (at, _) in words.match_indices(MARKER_PREFIX) {
                    let rest = &words[at..];
                    let end = rest.find(']').ok_or_else(Error::unavailable)?;
                    let marker = Value::from(&rest[..=end]);
                    if !ids::is_marker(&marker) {
                        return Err(Error::unavailable());
                    }
                    kept.push(object(vec![("type", Value::lit("text")), ("text", marker)]));
                }
            }
            "image" | "localImage" | "skill" | "mention" => {}
            _ => return Err(Error::unavailable()),
        }
    }
    if kept.len() != total {
        return Err(Error::unavailable());
    }
    Ok(kept)
}

fn client(row: &Map, key: &str) -> Result<Value> {
    let value = get(row, key)?;
    if matches!(value, Value::Null) || ids::is_client_id(value) {
        Ok(value.clone())
    } else {
        Err(Error::unavailable())
    }
}

pub(super) fn user(row: &Map) -> Result<Value> {
    Ok(object(vec![
        ("type", Value::lit("userMessage")),
        ("id", Value::from(item_id(row)?)),
        ("clientId", client(row, "clientId")?),
        ("content", Value::Array(markers(row, "content")?)),
    ]))
}

pub(super) fn other(row: &Map, id: &str, kind: &str) -> Result<Value> {
    if prefixes(row)? != 0
        || !matches!(
            kind,
            "agentMessage"
                | "reasoning"
                | "commandExecution"
                | "fileChange"
                | "mcpToolCall"
                | "plan"
                | "webSearch"
                | "imageView"
                | "imageGeneration"
                | "enteredReviewMode"
                | "exitedReviewMode"
                | "contextCompaction"
                | "collabAgentToolCall"
                | "dynamicToolCall"
                | "hookPrompt"
                | "userMessageHook"
        )
    {
        return Err(Error::unavailable());
    }
    let mut facts = vec![("type", Value::from(kind)), ("id", Value::from(id))];
    if row.contains_key("clientId") {
        facts.push(("clientId", client(row, "clientId")?));
    }
    Ok(object(facts))
}

pub(super) fn queue(row: &Map) -> Result<Option<Value>> {
    let parts = markers(row, "input")?;
    let client = client(row, "clientUserMessageId")?;
    if parts.is_empty() {
        return Ok(None);
    }
    let input = object(vec![
        ("client_id", client),
        ("content", Value::Array(parts)),
    ]);
    Ok(Some(object(vec![("UserInput", input)])))
}

#[cfg(test)]
#[path = "../../tests/nu12/privacy.rs"]
mod tests;
