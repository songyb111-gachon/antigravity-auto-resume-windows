//! What a record may not hold: words, UUIDs, keys, e-mail addresses and paths found in a text (`no_content`).

use super::*;

// ------------------------------------------------------------------ diagnostics' four expressions, as `search`
fn word_at(chars: &[char], at: usize) -> bool {
    chars.get(at).is_some_and(|c| is_word(*c as u32))
}

fn boundary(chars: &[char], at: usize) -> bool {
    let before = at > 0 && word_at(chars, at - 1);
    before != word_at(chars, at)
}

fn hex_lower(c: char) -> bool {
    c.is_ascii_digit() || ('a'..='f').contains(&c)
}

/// `UUID_RE`: `\b[0-9a-fA-F]{8}-...-[0-9a-fA-F]{12}\b`.
fn uuid_at(chars: &[char], at: usize) -> bool {
    if !boundary(chars, at) {
        return false;
    }
    let mut end = at;
    for (index, size) in [8usize, 4, 4, 4, 12].iter().enumerate() {
        if index > 0 {
            if chars.get(end) != Some(&'-') {
                return false;
            }
            end += 1;
        }
        for _ in 0..*size {
            if !chars.get(end).is_some_and(char::is_ascii_hexdigit) {
                return false;
            }
            end += 1;
        }
    }
    boundary(chars, end)
}

/// `KEY_RE`: `\b[0-9a-f]{12,64}\b`.
fn key_at(chars: &[char], at: usize) -> bool {
    if !boundary(chars, at) {
        return false;
    }
    let run = chars[at..].iter().take_while(|c| hex_lower(**c)).count();
    (12..=run.min(64)).any(|length| boundary(chars, at + length))
}

/// `EMAIL_RE`: `[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}`.
fn email_at(chars: &[char], at: usize) -> bool {
    let local = chars[at..]
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || "._%+-".contains(**c))
        .count();
    for split in (1..=local).rev() {
        if chars.get(at + split) != Some(&'@') {
            continue;
        }
        let start = at + split + 1;
        let domain = chars[start..]
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric() || ".-".contains(**c))
            .count();
        for length in (1..=domain).rev() {
            let dot = start + length;
            if chars.get(dot) != Some(&'.') {
                continue;
            }
            let letters = chars[dot + 1..]
                .iter()
                .take_while(|c| c.is_ascii_alphabetic())
                .count();
            if letters >= 2 {
                return true;
            }
        }
    }
    false
}

/// `PATH_RE`: `(?:[A-Za-z]:[\\/]|\\\\\?\\|\\\\)...` - a match needs only its lead.
fn path_at(chars: &[char], at: usize) -> bool {
    (chars.get(at).is_some_and(char::is_ascii_alphabetic)
        && chars.get(at + 1) == Some(&':')
        && chars.get(at + 2).is_some_and(|c| *c == '\\' || *c == '/'))
        || (chars.get(at) == Some(&'\\') && chars.get(at + 1) == Some(&'\\'))
}

fn search(text: &str, matcher: fn(&[char], usize) -> bool) -> bool {
    let chars: Vec<char> = text.chars().collect();
    (0..=chars.len()).any(|at| matcher(&chars, at))
}

/// `_no_content(text)`.
pub fn no_content(text: &str) -> bool {
    !(search(text, uuid_at)
        || search(text, key_at)
        || search(text, path_at)
        || search(text, email_at)
        || text.contains('\\'))
}
