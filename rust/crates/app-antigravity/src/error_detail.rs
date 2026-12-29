//! ErrorInfo and RetryInfo from protobuf Any or JSON (`errors._details`).
use crate::wire::{Field, MAX_DEPTH, Message};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) struct Details {
    pub reason: Option<String>,
    pub metadata: Map<String, Value>,
    pub delay: Option<f64>,
}

// serde_json validates the syntax. This second traversal rejects duplicate object keys and excess depth.
fn unique(data: &[u8], pos: &mut usize, depth: usize) -> Option<()> {
    fn ws(data: &[u8], pos: &mut usize) {
        while data.get(*pos).is_some_and(u8::is_ascii_whitespace) {
            *pos += 1;
        }
    }
    fn string(data: &[u8], pos: &mut usize) -> Option<String> {
        let start = *pos;
        if *data.get(*pos)? != b'"' {
            return None;
        }
        *pos += 1;
        loop {
            let b = *data.get(*pos)?;
            *pos += 1;
            match b {
                b'"' => break,
                b'\\' => *pos += 1,
                _ => (),
            }
        }
        serde_json::from_slice(data.get(start..*pos)?).ok()
    }
    ws(data, pos);
    match *data.get(*pos)? {
        b'{' | b'[' => {
            if depth > MAX_DEPTH {
                return None;
            }
            let object = data.get(*pos) == Some(&b'{');
            let end = if object { b'}' } else { b']' };
            *pos += 1;
            let mut keys = BTreeSet::new();
            ws(data, pos);
            if data.get(*pos) == Some(&end) {
                *pos += 1;
                return Some(());
            }
            loop {
                ws(data, pos);
                if object {
                    if !keys.insert(string(data, pos)?) {
                        return None;
                    }
                    ws(data, pos);
                    if *data.get(*pos)? != b':' {
                        return None;
                    }
                    *pos += 1;
                }
                unique(data, pos, depth + 1)?;
                ws(data, pos);
                let next = *data.get(*pos)?;
                *pos += 1;
                if next == end {
                    break;
                }
                if next != b',' {
                    return None;
                }
            }
        }
        b'"' => {
            string(data, pos)?;
        }
        _ => {
            while data
                .get(*pos)
                .is_some_and(|b| !b.is_ascii_whitespace() && !matches!(b, b',' | b']' | b'}'))
            {
                *pos += 1;
            }
        }
    }
    Some(())
}

fn delay(s: &str) -> Option<f64> {
    let s = s.strip_suffix('s')?;
    let (sec, frac) = s.split_once('.').map_or((s, None), |(a, b)| (a, Some(b)));
    let valid =
        |v: &str, max| !v.is_empty() && v.len() <= max && v.bytes().all(|b| b.is_ascii_digit());
    if !valid(sec, 12) || frac.is_some_and(|f| !valid(f, 9)) {
        return None;
    }
    s.parse().ok()
}

pub(crate) fn parse(error: &Message<'_>) -> Option<Details> {
    let mut details = Details::default();
    let mut has_info = false;
    for raw in error.fields.get(&10).into_iter().flatten() {
        let Field::Bytes(raw) = raw else {
            return None;
        };
        if matches!(
            raw.iter().find(|b| !b.is_ascii_whitespace()),
            Some(b'{' | b'[')
        ) {
            let value = crate::json_input::parse(raw)?;
            unique(raw, &mut 0, 3)?;
            let entries = match value {
                Value::Array(a) => a,
                v => vec![v],
            };
            for item in entries {
                let entry = item.as_object()?;
                let kind = match entry.get("@type") {
                    None => "",
                    Some(v) => v.as_str()?,
                };
                let name = kind.rsplit('/').next()?;
                if name == "google.rpc.ErrorInfo" || kind.is_empty() && entry.contains_key("reason")
                {
                    if has_info {
                        return None;
                    }
                    has_info = true;
                    details.reason = match entry.get("reason") {
                        None | Some(Value::Null) => None,
                        Some(v) => Some(v.as_str()?.to_owned()),
                    };
                    details.metadata = match entry.get("metadata") {
                        None => Map::new(),
                        Some(v) => v.as_object()?.clone(),
                    };
                } else if name == "google.rpc.RetryInfo" {
                    if details.delay.is_some() {
                        return None;
                    }
                    details.delay = Some(delay(entry.get("retryDelay")?.as_str()?)?);
                }
            }
        } else {
            let mut msg = error.child(raw).ok()?;
            let first = msg.text(1).ok()??;
            if first.is_empty() {
                return None;
            }
            let kind = first.rsplit('/').next()?;
            if kind == "google.rpc.RetryInfo" {
                if details.delay.is_some() {
                    return None;
                }
                let retry = msg.child(msg.bytes(2).ok()?.unwrap_or_default()).ok()?;
                let duration = retry.child(retry.bytes(1).ok()?.unwrap_or_default()).ok()?;
                let sec = duration.integer(1).ok()?.unwrap_or(0);
                let nano = duration.integer(2).ok()?.unwrap_or(0);
                if sec >= 1 << 63 || nano > 999_999_999 {
                    return None;
                }
                details.delay = Some(sec as f64 + nano as f64 / 1e9);
                continue;
            }
            if first.contains('/') && kind != "google.rpc.ErrorInfo" {
                continue;
            }
            if kind == "google.rpc.ErrorInfo" {
                msg = msg.child(msg.bytes(2).ok()??).ok()?;
            }
            if has_info {
                return None;
            }
            has_info = true;
            let reason = msg.text(1).ok()??;
            if !reason
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_uppercase)
                || !reason
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            {
                return None;
            }
            details.reason = Some(reason.to_owned());
            for field in msg.fields.get(&3).into_iter().flatten() {
                let Field::Bytes(raw) = field else {
                    return None;
                };
                let item = msg.child(raw).ok()?;
                let key = item.text(1).ok()??;
                let value = item.text(2).ok()??;
                if details
                    .metadata
                    .insert(key.to_owned(), Value::String(value.to_owned()))
                    .is_some()
                {
                    return None;
                }
            }
        }
    }
    Some(details)
}
