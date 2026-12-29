//! A version as the self-check keeps one (`domain.public.version_word`): a short word, never a path or a sentence.
use serde_json::Value;

const LONGEST: usize = 32;

fn part(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')
}
fn word(text: &str) -> bool {
    (1..=LONGEST).contains(&text.len())
        && text
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && text.bytes().all(part)
}

/// The version a text names: the text itself where it is one and has a digit, or else its first word that begins
/// with a digit.
pub(crate) fn version_word(text: &str) -> Option<String> {
    // Python's `str.isdigit` also accepts digits outside ASCII, but `word` has already excluded them.
    if word(text) && text.bytes().any(|b| b.is_ascii_digit()) {
        return Some(text.to_owned());
    }
    let end = text.char_indices().nth(256).map_or(text.len(), |(i, _)| i);
    let head = text.get(..end)?;
    let bytes = head.as_bytes();
    let mut before = false;
    for (start, b) in bytes.iter().copied().enumerate() {
        if b.is_ascii_digit() && !before {
            let rest = head.get(start..)?;
            let length = rest.bytes().take_while(|b| part(*b)).count();
            return rest
                .get(..length)
                .filter(|found| word(found))
                .map(str::to_owned);
        }
        before = part(b);
    }
    None
}
/// The version word of a JSON value, `None` for anything but text.
pub(crate) fn read(value: &Value) -> Option<String> {
    value.as_str().and_then(version_word)
}
