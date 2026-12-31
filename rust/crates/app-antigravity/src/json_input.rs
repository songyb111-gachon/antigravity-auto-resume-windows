//! Text JSON must not masquerade as serde_json's arbitrary-precision number representation.
use serde_json::Value;
use std::collections::BTreeSet;

/// Reject the reserved key before parsing a Value, including JSON escapes in the key.
/// The private number token is otherwise indistinguishable from a genuine number in the Value tree.
pub(crate) fn parse(raw: &[u8]) -> Option<Value> {
    let mut pos = 0;
    while let Some(&byte) = raw.get(pos) {
        pos += 1;
        if byte != b'"' {
            continue;
        }
        let begin = pos - 1;
        loop {
            let b = *raw.get(pos)?;
            pos += 1;
            match b {
                b'"' => break,
                b'\\' => pos += 1,
                _ => (),
            }
        }
        if raw.get(pos..)?.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b':') {
            let key: String = serde_json::from_slice(raw.get(begin..pos)?).ok()?;
            if key == "$serde_json::private::Number" {
                return None;
            }
        }
    }
    serde_json::from_slice(raw).ok()
}

/// How deep serde_json itself reads.
pub(crate) const LEVELS: usize = 128;

/// The same, for a text whose meaning a second key of the same name could change: no object in it has one.
pub(crate) fn parse_unique(raw: &[u8], levels: usize) -> Option<Value> {
    let value = parse(raw)?;
    unique(raw, &mut 0, levels)?;
    Some(value)
}

// serde_json validates the syntax. This second traversal rejects duplicate object keys and more than `levels` levels.
fn unique(data: &[u8], pos: &mut usize, levels: usize) -> Option<()> {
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
            let levels = levels.checked_sub(1)?;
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
                unique(data, pos, levels)?;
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
