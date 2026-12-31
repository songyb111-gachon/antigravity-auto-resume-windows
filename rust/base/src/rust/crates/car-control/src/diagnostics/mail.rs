//! E-mail addresses: whatever stands before the @, quoted or in any script, and a domain that ends in a word.
//! `diagnostics.py`'s `_mail`, read by hand.

use super::paths::{before, blank, slashes, word, word_exact};
use super::redact::Span;

fn mark(c: char) -> bool {
    matches!(c, '\u{ab}' | '\u{bb}' | '\u{2018}'..='\u{201f}' | '\u{2026}' | '\u{3001}' | '\u{3008}'..='\u{3011}'
        | '\u{ff01}' | '\u{ff08}' | '\u{ff09}' | '\u{ff0c}' | '\u{ff1a}' | '\u{ff1b}' | '\u{ff1f}')
}

fn dot(c: char) -> bool {
    matches!(c, '.' | '\u{3002}' | '\u{ff0e}' | '\u{ff61}')
}

/// A character of a mailbox that stands without quotes.
fn mailbox(c: char) -> bool {
    !blank(c) && !mark(c) && (c == '.' || !dot(c)) && !"\"(),:;<>@[]\\".contains(c)
}

/// A letter of any script.
fn letter(c: char) -> bool {
    c.is_ascii_alphabetic() || (c >= '\u{80}' && !blank(c) && !mark(c) && !dot(c))
}

fn domain(c: char) -> bool {
    letter(c) || dot(c) || c.is_ascii_digit() || "-_".contains(c)
}

/// The end of an @ at `at`, however it is written: `@`, `%40`, `\u0040`.
fn sign(chars: &[char], at: usize) -> Option<usize> {
    match chars[at] {
        '@' => Some(at + 1),
        '%' => word_exact(chars, at, "%40").then_some(at + 3),
        '\\' if before(chars, at) != Some('\\') => {
            let end = at + chars[at..].iter().take_while(|c| **c == '\\').count();
            word_exact(chars, end, "u0040").then_some(end + 5)
        }
        _ => None,
    }
}

fn domain_end(chars: &[char], at: usize) -> Option<usize> {
    if chars.get(at) == Some(&'[') {
        let from = word(chars, at + 1, "ipv6:").unwrap_or(at + 1);
        let count = |from: usize| {
            chars[from..]
                .iter()
                .take(65)
                .take_while(|c| c.is_ascii_hexdigit() || ".:".contains(**c))
                .count()
        };
        let end = from + count(from);
        return ((2..=64).contains(&(end - from)) && chars.get(end) == Some(&']'))
            .then_some(end + 1);
    }
    let count = |from: usize, take: fn(char) -> bool| {
        from + chars[from..].iter().take_while(|c| take(**c)).count()
    };
    let end = count(at, domain);
    (at + 1..end)
        .rev()
        .filter(|spot| dot(chars[*spot]))
        .find_map(|spot| {
            let coded = word(chars, spot + 1, "xn--")
                .map(|from| (from, count(from, |c| c.is_ascii_alphanumeric() || c == '-')));
            if let Some((from, end)) = coded
                && end > from
            {
                return Some(end);
            }
            let end = count(spot + 1, letter);
            (end >= spot + 3).then_some(end)
        })
}

/// Where the mailbox before the @ at `at` begins; `at` when there is none.
fn mailbox_start(chars: &[char], at: usize, floor: usize) -> usize {
    if at > floor && chars[at - 1] == '"' {
        let floor = floor.max(at.saturating_sub(258));
        let depth = slashes(chars, at - 1, floor);
        let quote = (floor..at - 1)
            .rev()
            .find(|spot| chars[*spot] == '"' && slashes(chars, *spot, floor) <= depth);
        // A quote that opens; the one before the @ of {"to":"@example" closes nothing.
        return quote
            .filter(|spot| {
                before(chars, spot - slashes(chars, *spot, floor))
                    .is_none_or(|c| blank(c) || "<>(,:;=[{'".contains(c))
            })
            .unwrap_or(at);
    }
    let mut start = at;
    while start > floor && mailbox(chars[start - 1]) {
        start -= 1;
    }
    let last = |c: char, from: usize| {
        chars[from..at]
            .iter()
            .rposition(|each| *each == c)
            .map(|spot| from + spot)
    };
    if chars[start..at].starts_with(&['/', '/'])
        && let Some(slash) = last('/', start)
    {
        start = slash + 1;
    }
    // A bracket, a quote or a field's name before it is not the mailbox's: mail=, {'
    for _ in 0..2 {
        while start < at && "'`{|/=?&".contains(chars[start]) {
            start += 1;
        }
        let Some(equals) = last('=', start).filter(|spot| *spot + 1 < at) else {
            break;
        };
        let mut field = equals;
        while field > start
            && (chars[field - 1].is_ascii_alphanumeric() || "_.-".contains(chars[field - 1]))
        {
            field -= 1;
        }
        if "=.-0123456789".contains(chars[field])
            || (field > start && !"?&{|,#".contains(chars[field - 1]))
        {
            break;
        }
        start = equals + 1;
    }
    start
}

pub(super) fn find(chars: &[char], spans: &mut Vec<Span>) {
    let (mut at, mut floor) = (0, 0);
    while at < chars.len() {
        let Some(end) = sign(chars, at) else {
            at += 1;
            continue;
        };
        if let Some(end) = (at >= floor).then(|| domain_end(chars, end)).flatten() {
            let start = mailbox_start(chars, at, floor);
            floor = end;
            if start < at {
                spans.push((start, end, "<email>".into()));
            }
        }
        at = end;
    }
}
