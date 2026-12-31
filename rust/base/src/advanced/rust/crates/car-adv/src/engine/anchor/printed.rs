//! What a quiet exec printed, read: sign-in, lines, events, tokens, a thread started, refusals, and the words said.

use super::*;

/// `signed_in(reply)`: whether account/read names a signed-in account, or None where it did not answer as one.
pub fn signed_in(reply: &Value) -> Option<bool> {
    match reply {
        Value::Object(map) if map.contains_key("account") => {
            Some(matches!(field(reply, "account"), Value::Object(_)))
        }
        _ => None,
    }
}

/// `str.splitlines()`.
pub fn splitlines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        let end = match c {
            '\r' => {
                if let Some((_, '\n')) = chars.peek() {
                    chars.next();
                    Some(index + 2)
                } else {
                    Some(index + 1)
                }
            }
            '\n' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}'
            | '\u{2029}' => Some(index + c.len_utf8()),
            _ => None,
        };
        if let Some(end) = end {
            lines.push(&text[start..index]);
            start = end;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// The JSON events among what `codex exec --json` printed: each line stripped, those that start with "{" and parse.
fn events(printed: &str) -> Vec<Value> {
    splitlines(printed)
        .into_iter()
        .map(car_machine::pytext::strip)
        .filter(|line| line.starts_with('{'))
        .filter_map(|line| car_machine::compat::loads(line).ok())
        .collect()
}

/// `tokens_of(printed)`: the token counts of the request's `turn.completed` event.
pub fn tokens_of(printed: &str) -> [Option<i64>; 3] {
    let mut found = [None, None, None];
    for event in events(printed) {
        if *field(&event, "type") != word("turn.completed") {
            continue;
        }
        let usage = field(&event, "usage");
        if !matches!(usage, Value::Object(_)) {
            continue;
        }
        for (slot, name) in ["input_tokens", "cached_input_tokens", "output_tokens"]
            .iter()
            .enumerate()
        {
            found[slot] =
                int(field(usage, name)).filter(|value| (0..1_000_000_000).contains(value));
        }
    }
    found
}

/// `thread_started(printed)`: whether a `thread.started` event is there.
pub fn thread_started(printed: &str) -> bool {
    events(printed)
        .iter()
        .any(|event| *field(event, "type") == word("thread.started"))
}

/// `refused(errors)`: whether stderr carries one of REFUSALS.
pub fn refused(errors: &str) -> bool {
    REFUSALS.iter().any(|words| errors.contains(words))
}

/// `_toml_key(name)`: a name as a TOML basic string (json.dumps, ensure_ascii off; DEL escaped).
pub fn toml_key(name: &Value) -> String {
    car_machine::json::to_string(name, &car_machine::json::Options::new().ensure_ascii(false))
        .unwrap_or_default()
        .replace('\x7f', "\\u007f")
}

/// `servers_off(names)`: the one `-c` value that turns each named server off, or None for no names.
pub fn servers_off(names: &[Value]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let parts: Vec<String> = names
        .iter()
        .map(|name| format!("{}={{enabled=false}}", toml_key(name)))
        .collect();
    Some(format!("mcp_servers={{{}}}", parts.join(",")))
}

/// `tokens_said(tokens)`: the request's token counts as the log line says them.
pub fn tokens_said(tokens: &Value) -> String {
    let said = |key: &str| match field(tokens, key) {
        Value::Int(number) => number.to_string(),
        _ => "?".to_owned(),
    };
    format!(
        "{} input tokens ({} cached), {} output",
        said("input"),
        said("cached"),
        said("output")
    )
}

/// `_hhmm(at, local)`.
pub fn hhmm(at: f64, local: &dyn LocalClock) -> Py<String> {
    let moment = local.localtime(whole(at)? as f64)?;
    Ok(format!("{:02}:{:02}", moment.hour, moment.min))
}
