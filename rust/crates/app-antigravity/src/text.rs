//! Python's own ideas of blank space, lines and one-line labels, where the published product's answers rest on them.
use serde_json::Value;

/// The longest label, the cut one included (`source.MAX_LABEL_CHARS`).
pub const MAX_LABEL_CHARS: usize = 72;

/// A character `str.strip` and `str.split` take as space: Unicode's, and the four ASCII separators.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}
/// `str.strip()`.
pub(crate) fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}
/// `str.splitlines()` with empty lines left out.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c| {
        matches!(
            c,
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}'
                ..='\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
    })
    .filter(|line| !line.is_empty())
}
/// One line of at most `MAX_LABEL_CHARS` characters (`source._clamp_label`).
pub fn label(value: &Value) -> Option<String> {
    let text = value
        .as_str()?
        .split(|c| is_space(c) || c < ' ')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return None;
    }
    if text.chars().nth(MAX_LABEL_CHARS).is_none() {
        return Some(text);
    }
    let head: String = text.chars().take(MAX_LABEL_CHARS - 1).collect();
    Some(format!("{}\u{2026}", head.trim_end_matches(is_space)))
}

/// Time of a file request (store.validate._asked_at). Keep an unreadable
/// time distinct from a request made at the epoch.
pub fn asked_at(said: &str) -> Option<f64> {
    let at = strip(said).split(is_space).next()?.parse::<f64>().ok()?;
    at.is_finite().then_some(at)
}
