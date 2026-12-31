//! The headless turn's allow-list and its readings: the settings, the profile, the model, a turn's id, its end.

use super::*;

// ------------------------------------------------------------------------------------------------ the allow-list
pub(super) fn get<'a>(map: &'a Map, key: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    map.get(key).unwrap_or(&NULL)
}

/// `settings_allowed(resumed)`: an `Err` is the TypeError an unhashable word raises at a set's `in`.
pub fn settings_allowed(resumed: &Value) -> Result<bool, &'static str> {
    let Value::Object(resumed) = resumed else {
        return Ok(false);
    };
    let Value::Object(sandbox) = get(resumed, "sandbox") else {
        return Ok(false);
    };
    if !pyval::in_set(get(sandbox, "type"), &SANDBOXES)? {
        return Ok(false);
    }
    let policy = get(resumed, "approvalPolicy");
    if !matches!(policy, Value::Str(_)) || !pyval::in_set(policy, &POLICIES)? {
        return Ok(false);
    }
    if !pyval::in_set(get(resumed, "approvalsReviewer"), &REVIEWERS)? {
        return Ok(false);
    }
    profile_allowed(get(resumed, "activePermissionProfile"))
}

fn profile_allowed(profile: &Value) -> Result<bool, &'static str> {
    match profile {
        Value::Null => Ok(true),
        Value::Object(map) => {
            if !map.keys().all(|key| {
                key.as_str()
                    .is_some_and(|key| key == "id" || key == "extends")
            }) {
                return Ok(false);
            }
            if !pyval::in_set(get(map, "id"), &PROFILES)? {
                return Ok(false);
            }
            Ok(matches!(get(map, "extends"), Value::Null))
        }
        _ => Ok(false),
    }
}

fn model_text(value: &Value) -> Option<String> {
    match value {
        Value::Str(text) => {
            let count = text.code_points().count();
            (0 < count && count <= 128)
                .then(|| String::from_utf8_lossy(text.as_bytes()).into_owned())
        }
        _ => None,
    }
}

/// `_model(resumed)`.
pub fn model_of(resumed: &Value) -> Option<String> {
    match resumed {
        Value::Object(map) => model_text(get(map, "model")),
        _ => None,
    }
}

/// `_default_model(listed)`: the model Codex marks its default in a model/list answer.
pub fn default_model(listed: &Value) -> Option<String> {
    let Value::Object(listed) = listed else {
        return None;
    };
    let Value::Array(data) = get(listed, "data") else {
        return None;
    };
    for entry in data {
        if let Value::Object(entry) = entry
            && matches!(get(entry, "isDefault"), Value::Bool(true))
        {
            let model = get(entry, "model");
            let model = if pyval::truthy(model) {
                model
            } else {
                get(entry, "id")
            };
            return model_text(model);
        }
    }
    None
}

/// `_turn_id(started)`.
pub fn turn_id_of(started: &Value) -> Option<String> {
    let Value::Object(started) = started else {
        return None;
    };
    let Value::Object(turn) = get(started, "turn") else {
        return None;
    };
    match get(turn, "id") {
        Value::Str(text) if !text.is_empty() => {
            Some(String::from_utf8_lossy(text.as_bytes()).into_owned())
        }
        _ => None,
    }
}

/// `_completed(events, thread, turn_id)`: the status of the turn/completed for that turn, or None.
pub fn completed(
    events: &[Value],
    thread: &Value,
    turn_id: Option<&Value>,
) -> Option<&'static str> {
    for event in events {
        let Value::Object(event) = event else {
            continue;
        };
        if !pyval::is(get(event, "method"), "turn/completed") {
            continue;
        }
        let Value::Object(params) = get(event, "params") else {
            continue;
        };
        let Value::Object(turn) = get(params, "turn") else {
            continue;
        };
        if !pyval::eq(get(params, "threadId"), thread) {
            continue;
        }
        if let Some(wanted) = turn_id
            && !pyval::eq(get(turn, "id"), wanted)
        {
            continue;
        }
        let status = get(turn, "status");
        return Some(
            ["completed", "failed", "interrupted"]
                .into_iter()
                .find(|word| pyval::is(status, word))
                .unwrap_or("other"),
        );
    }
    None
}
