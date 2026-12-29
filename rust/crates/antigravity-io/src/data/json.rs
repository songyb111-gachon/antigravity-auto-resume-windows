//! One line of JSON. The same words as `app_antigravity::json_input::parse`, which the part keeps to itself: `serde_json`
//! keeps a number as an object with one name of its own, so a text with that name would be read as a number.
use serde_json::Value;

pub fn parse(raw: &[u8]) -> Option<Value> {
    let mut at = 0;
    while let Some(&byte) = raw.get(at) {
        at += 1;
        if byte != b'"' {
            continue;
        }
        let begin = at - 1;
        loop {
            let inside = *raw.get(at)?;
            at += 1;
            match inside {
                b'"' => break,
                b'\\' => at += 1,
                _ => (),
            }
        }
        let next = raw
            .get(at..)?
            .iter()
            .find(|byte| !byte.is_ascii_whitespace());
        if next == Some(&b':') {
            let key: String = serde_json::from_slice(raw.get(begin..at)?).ok()?;
            if key == "$serde_json::private::Number" {
                return None;
            }
        }
    }
    serde_json::from_slice(raw).ok()
}
