//! What a diagnostics bundle hides, and how: ids become aliases valid only inside the one bundle, and paths, the
//! Windows user name and e-mail addresses are replaced.
//!
//! Find redactions on the original text so replacing a name, address or id cannot hide part of another match.

use car_machine::json::{Map, Str, Value};
use car_machine::pytext::py_str;
use car_policy::classify::text::is_word;

use super::{literals, mail, paths};
use crate::layer::Control;
use crate::parts::shared::refold;

/// `ids.INTERRUPTION_ID_LENGTH`.
const KEY_LONGEST: usize = 64;
const UUID_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

/// Where a line is hidden, and what stands there instead.
pub(super) type Span = (usize, usize, String);

/// `Redactor`: aliases and replacements for one bundle. The key never leaves it.
pub struct Redactor {
    pub(super) key: Vec<u8>,
    pub(super) user: Option<String>,
}

fn user_name(control: &Control) -> Option<String> {
    let user = control.host.environ("USERNAME").unwrap_or_default();
    let user = user.trim();
    (!user.is_empty()).then(|| user.to_owned())
}

/// Keep positions in the original line. For instance a mailbox can contain the Windows
/// name, and both can occur inside a path.
fn matches(
    chars: &[char],
    spans: &mut Vec<Span>,
    matcher: impl Fn(&[char], usize) -> Option<usize>,
    replace: impl Fn(&[char]) -> String,
) {
    let mut at = 0;
    while at < chars.len() {
        if let Some(end) = matcher(chars, at) {
            spans.push((at, end, replace(&chars[at..end])));
            at = end;
        } else {
            at += 1;
        }
    }
}

/// A digit of another script goes on with an id as 0 to 9 do.
fn numeral(c: Option<&char>) -> bool {
    c.is_some_and(|c| !c.is_ascii() && c.is_numeric())
}

/// `UUID_RE`: the UUID's groups of either case, whatever stands before them, and no further digit.
fn uuid_at(chars: &[char], at: usize) -> Option<usize> {
    let mut end = at;
    for (index, size) in UUID_GROUPS.iter().enumerate() {
        if index > 0 {
            if chars.get(end) != Some(&'-') {
                return None;
            }
            end += 1;
        }
        for _ in 0..*size {
            if !chars.get(end).is_some_and(char::is_ascii_hexdigit) {
                return None;
            }
            end += 1;
        }
    }
    let after = chars.get(end);
    let before = at.checked_sub(1).and_then(|at| chars.get(at));
    let goes_on = after.is_some_and(char::is_ascii_hexdigit) || numeral(after) || numeral(before);
    (!goes_on).then_some(end)
}

/// `KEY_RE`: 12 to 64 lower-case hexadecimal digits that are a word of their own. An underscore ends a word here, as in
/// a file's name.
fn key_at(chars: &[char], at: usize) -> Option<usize> {
    let touches = |c: Option<&char>| c.is_some_and(char::is_ascii_alphanumeric) || numeral(c);
    if touches(at.checked_sub(1).and_then(|at| chars.get(at))) {
        return None;
    }
    let run = chars[at..]
        .iter()
        .take(KEY_LONGEST + 1)
        .take_while(|c| matches!(c, '0'..='9' | 'a'..='f'))
        .count();
    ((12..=KEY_LONGEST).contains(&run) && !touches(chars.get(at + run))).then_some(at + run)
}

/// A short name is also a part of other words - Tim of timeout, Li of failing - so it counts only as a word of its own,
/// or as one of those run together: TimPC.
fn stands(chars: &[char], user: &str, start: usize, end: usize) -> bool {
    if user.chars().count() >= if user.is_ascii() { 5 } else { 2 } {
        return true;
    }
    let letter = |c: char| c != '_' && is_word(c as u32);
    let joined =
        |small: char, large: char| small.is_ascii_lowercase() && large.is_ascii_uppercase();
    let before = start.checked_sub(1).map(|at| chars[at]);
    let after = chars.get(end).copied();
    before.is_none_or(|c| !letter(c) || joined(c, chars[start]))
        && after.is_none_or(|c| !letter(c) || joined(chars[end - 1], c))
}

impl Redactor {
    /// `Redactor()`: a key of 16 random bytes, and the Windows user name.
    pub fn new(control: &Control) -> Redactor {
        Redactor {
            key: control.host.token_bytes(16),
            user: user_name(control),
        }
    }

    /// `Redactor()` whose key is `key` (the bundle's own, handed to `checkup.for_bundle`'s check): no random bytes
    /// are asked for.
    pub fn with_key(control: &Control, key: &[u8]) -> Redactor {
        Redactor {
            key: key.to_vec(),
            user: user_name(control),
        }
    }

    pub fn key(&self) -> &[u8] {
        &self.key
    }

    /// `alias(value, prefix)`.
    pub fn alias(&self, value: &Value, prefix: &str) -> String {
        let mut data = self.key.clone();
        data.extend_from_slice(py_str(value).to_lowercase().as_bytes());
        let digest = car_machine::hash::hex(&car_machine::hash::sha256(&data));
        format!("{prefix}-{}", &digest[..8])
    }

    pub(super) fn alias_text(&self, value: &str, prefix: &str) -> String {
        self.alias(&Value::from(value), prefix)
    }

    /// Match on the original line: a name, mailbox or id can also be part of a path. A JSON string is read as what it
    /// says too, however deep it stands, because an escape can hide an address.
    fn spans(&self, chars: &[char], export: bool) -> Vec<Span> {
        let known = literals::find(chars);
        let mut spans = Vec::new();
        if let Some(user) = &self.user {
            let points: Vec<u32> = chars.iter().map(|c| *c as u32).collect();
            matches(
                chars,
                &mut spans,
                |_, at| {
                    refold::literal(&points, at, user).filter(|end| stands(chars, user, at, *end))
                },
                |_| "<user>".into(),
            );
        }
        paths::find(chars, &known, &mut spans, export);
        for (start, end, _) in &mut spans {
            (*start, *end) = literals::aligned(&known, *start, *end);
        }
        let mut found = Vec::new();
        mail::find(chars, &mut found);
        for (matcher, prefix) in [
            (uuid_at as fn(&[char], usize) -> Option<usize>, "thread"),
            (key_at, "record"),
        ] {
            matches(chars, &mut found, matcher, |s| {
                self.alias_text(&s.iter().collect::<String>(), prefix)
            });
        }
        found.retain(|(start, ..)| literals::escaped(&known, *start).is_none());
        spans.append(&mut found);
        for literal in &known {
            spans.extend(
                self.spans(&literal.says, export)
                    .into_iter()
                    .map(|(start, end, said)| (literal.places[start], literal.places[end], said)),
            );
        }
        spans
    }

    /// `text(value)`: a log line or any other text, redacted.
    pub fn text(&self, value: &str) -> String {
        self.mask(value, false)
    }

    /// Exported logs and fields also hide ambiguous slash-separated names.
    pub(super) fn report_text(&self, value: &str) -> String {
        self.mask(value, true)
    }

    fn mask(&self, value: &str, export: bool) -> String {
        let chars: Vec<char> = value.chars().collect();
        let mut spans = self.spans(&chars, export);

        // Keep the outer replacement and suppress the union of overlapping matches.
        spans.sort_by_key(|&(start, end, _)| (start, std::cmp::Reverse(end)));
        let mut out = String::new();
        let mut cursor = 0;
        for (start, end, replacement) in spans {
            if start >= cursor {
                out.extend(&chars[cursor..start]);
                out.push_str(&replacement);
            }
            cursor = cursor.max(end);
        }
        out.extend(&chars[cursor..]);
        out
    }

    /// `_redacted(value, redact)`: a plug's fields with every word in them - keys too - redacted.
    pub fn redacted(&self, value: &Value) -> Value {
        match value {
            Value::Str(text) => Value::from(self.report_text(&text.as_str().map_or_else(
                || String::from_utf8_lossy(text.as_bytes()).into_owned(),
                str::to_owned,
            ))),
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| self.redacted(item)).collect())
            }
            Value::Object(map) => {
                let mut out = Map::new();
                let mut taken = std::collections::HashMap::new();
                for (key, item) in map {
                    // Two keys can be the same once hidden, and each has its own value.
                    let said = self.report_text(&key.as_str().map_or_else(
                        || String::from_utf8_lossy(key.as_bytes()).into_owned(),
                        str::to_owned,
                    ));
                    let mut key = said.clone();
                    while out.contains_key(&Str::from(key.clone())) {
                        let count = taken.entry(said.clone()).or_insert(1);
                        *count += 1;
                        key = format!("{said} ({count})");
                    }
                    out.insert(Str::from(key), self.redacted(item));
                }
                Value::Object(out)
            }
            other => other.clone(),
        }
    }
}
