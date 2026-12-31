//! A line past the limit: `members` and `oversize`, read from its head and tail alone.

use super::*;

fn skip_space(text: &[char], mut at: usize) -> usize {
    while text.get(at).is_some_and(|c| is_space(*c)) {
        at += 1;
    }
    at
}

/// `_members(head)`: the top-level members of the JSON object `head` begins, and the key whose value runs past it.
pub fn members(head: &[char]) -> (Map, Option<Str>) {
    let mut seen = Map::new();
    let mut position = skip_space(head, 0);
    if head.get(position) != Some(&'{') {
        return (seen, None);
    }
    position = skip_space(head, position + 1);
    while position < head.len() {
        let Ok((key, after)) = raw_decode(head, position) else {
            return (seen, None);
        };
        position = skip_space(head, after);
        let Ok(key) = key.into_text() else {
            return (seen, None);
        };
        if head.get(position) != Some(&':') {
            return (seen, None);
        }
        position = skip_space(head, position + 1);
        let Ok((value, after)) = raw_decode(head, position) else {
            return (seen, Some(key));
        };
        position = skip_space(head, after);
        if position >= head.len() {
            return (seen, Some(key));
        }
        seen.insert(key, value);
        if head.get(position) != Some(&',') {
            return (seen, None);
        }
        position = skip_space(head, position + 1);
    }
    (seen, None)
}

fn is_digit(c: char) -> bool {
    decimal_value(c).is_some()
}

/// `_LAST_ID.search(tail)`: `"id"\s*:\s*(-?\d+|"(?:[^"\\]|\\.)*")\s*\}\s*$`, the id's text.
fn last_id(tail: &[char]) -> Option<String> {
    let word: Vec<char> = "\"id\"".chars().collect();
    for start in 0..tail.len() {
        if !tail[start..].starts_with(&word) {
            continue;
        }
        let mut at = skip_space(tail, start + word.len());
        if tail.get(at) != Some(&':') {
            continue;
        }
        at = skip_space(tail, at + 1);
        let begin = at;
        if tail.get(at) == Some(&'"') {
            at += 1;
            let mut closed = false;
            while let Some(c) = tail.get(at) {
                match c {
                    '"' => {
                        at += 1;
                        closed = true;
                        break;
                    }
                    '\\' => {
                        if tail.get(at + 1).is_none_or(|next| *next == '\n') {
                            break;
                        }
                        at += 2;
                    }
                    _ => at += 1,
                }
            }
            if !closed {
                continue;
            }
        } else {
            if tail.get(at) == Some(&'-') {
                at += 1;
            }
            let digits = at;
            while tail.get(at).is_some_and(|c| is_digit(*c)) {
                at += 1;
            }
            if at == digits {
                continue;
            }
        }
        let group = text_of(&tail[begin..at]);
        let after = skip_space(tail, at);
        if tail.get(after) != Some(&'}') {
            continue;
        }
        if skip_space(tail, after + 1) == tail.len() {
            return Some(group);
        }
    }
    None
}

/// `_ERROR_CODE.match(head)`: `\{\s*"error"\s*:\s*\{\s*"code"\s*:\s*(-?\d+)\s*[,}]`, the code as `int()` reads it.
fn error_code(head: &[char]) -> Option<Value> {
    let expect = |at: usize, word: &str| -> Option<usize> {
        let chars: Vec<char> = word.chars().collect();
        head[at.min(head.len())..]
            .starts_with(&chars)
            .then_some(at + chars.len())
    };
    let mut at = expect(0, "{")?;
    at = expect(skip_space(head, at), "\"error\"")?;
    at = expect(skip_space(head, at), ":")?;
    at = expect(skip_space(head, at), "{")?;
    at = expect(skip_space(head, at), "\"code\"")?;
    at = expect(skip_space(head, at), ":")?;
    at = skip_space(head, at);
    let mut digits = String::new();
    if head.get(at) == Some(&'-') {
        digits.push('-');
        at += 1;
    }
    let start = at;
    while let Some(value) = head.get(at).and_then(|c| decimal_value(*c)) {
        digits.push(char::from_digit(value, 10)?);
        at += 1;
    }
    if at == start {
        return None;
    }
    at = skip_space(head, at);
    matches!(head.get(at), Some(',' | '}'))
        .then(|| Int::parse(&digits).map(Value::Int).unwrap_or(Value::Null))
}

fn megabytes(size: usize) -> usize {
    size.div_ceil(LINE_LIMIT)
}

/// `_oversize(head, tail, size)`: what an oversize line is, from its head and its tail alone.
pub fn oversize(head: &[char], tail: &[char], size: usize, log: &mut dyn FnMut(&str)) -> Message {
    let (seen, cut) = members(head);
    let method = seen.get("method");
    let mut ident = seen.get("id").cloned().unwrap_or(Value::Null);
    if let Some(Value::Str(method)) = method {
        if seen.contains_key("id") && matches!(ident, Value::Int(_) | Value::Str(_)) {
            let mut out = Map::new();
            out.insert(Str::from("id"), ident);
            out.insert(Str::from("method"), Value::Str(method.clone()));
            return Message::Value(out);
        }
        let shown: Vec<u32> = method.code_points().take(80).collect();
        let shown = Str::from_code_points(shown).unwrap_or_default();
        log(&format!(
            "a notification of {} MB was not read: {}",
            megabytes(size),
            car_machine::pytext::py_str(&Value::Str(shown))
        ));
        return Message::Skipped;
    }
    let mut kind = cut
        .as_ref()
        .and_then(Str::as_str)
        .filter(|word| ["result", "error"].contains(word))
        .map(str::to_owned);
    if kind.is_none() {
        kind = ["result", "error"]
            .iter()
            .find(|key| seen.contains_key(**key))
            .map(|key| (*key).to_owned());
    }
    if kind.is_some()
        && !seen.contains_key("id")
        && let Some(found) = last_id(tail)
    {
        ident = loads(&found).unwrap_or(Value::Null);
    }
    if let Some(kind) = kind
        && matches!(ident, Value::Int(_) | Value::Str(_))
    {
        let mut payload = Map::new();
        payload.insert(Str::from(OVERSIZE), Value::Bool(true));
        if kind == "error"
            && let Some(code) = error_code(head)
        {
            payload.insert(Str::from("code"), code);
        }
        let mut out = Map::new();
        out.insert(Str::from("id"), ident);
        out.insert(Str::from(kind.as_str()), Value::Object(payload));
        return Message::Value(out);
    }
    log(&format!(
        "a line of {} MB was not read: unknown",
        megabytes(size)
    ));
    Message::Skipped
}
