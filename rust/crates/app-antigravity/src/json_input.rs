//! Text JSON must not masquerade as serde_json's arbitrary-precision number representation.
use serde_json::Value;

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
