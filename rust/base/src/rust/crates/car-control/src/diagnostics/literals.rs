//! The JSON strings inside a line, read as what they say: an escape can hide an address or a name, and a file can
//! hold JSON inside JSON. `diagnostics.py`'s `_literals` and `_aligned`.

use super::paths::slashes;

/// One JSON string: where it begins and ends in the line, and, with an escape in it, what it says and where each
/// character of that stands (and, last, where it ends).
pub(super) struct Literal {
    pub begin: usize,
    pub end: usize,
    pub says: Vec<char>,
    pub places: Vec<usize>,
}

/// The four hexadecimal digits of the `\u` escape at `at`.
fn code(chars: &[char], at: usize) -> Option<u32> {
    if chars.get(at) != Some(&'\\') || chars.get(at + 1) != Some(&'u') {
        return None;
    }
    chars
        .get(at + 2..at + 6)?
        .iter()
        .try_fold(0, |sum, c| Some(sum * 16 + c.to_digit(16)?))
}

/// The escape at `at`: what it says and where it ends.
fn escape(chars: &[char], at: usize) -> Option<(char, usize)> {
    if chars.get(at) != Some(&'\\') {
        return None;
    }
    if let Some(high) = code(chars, at) {
        if (0xD800..0xDC00).contains(&high)
            && let Some(low) = code(chars, at + 6).filter(|low| (0xDC00..0xE000).contains(low))
        {
            let whole = 0x10000 + ((high - 0xD800) << 10) + low - 0xDC00;
            return Some((char::from_u32(whole).unwrap_or('\u{fffd}'), at + 12));
        }
        return Some((char::from_u32(high).unwrap_or('\u{fffd}'), at + 6));
    }
    let said = match chars.get(at + 1)? {
        'b' => '\u{8}',
        'f' => '\u{c}',
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        c @ ('"' | '\\' | '/') => *c,
        _ => return None,
    };
    Some((said, at + 2))
}

pub(super) fn find(chars: &[char]) -> Vec<Literal> {
    let quote = |from: usize| (from..chars.len()).find(|at| chars[*at] == '"');
    let mut found = Vec::new();
    let mut next = quote(0);
    while let Some(opens) = next {
        if slashes(chars, opens, 0) % 2 == 1 {
            next = quote(opens + 1);
            continue;
        }
        let begin = opens + 1;
        let mut at = begin;
        let (mut says, mut places) = (Vec::new(), Vec::new());
        while let Some(&c) = chars.get(at) {
            let (said, end) = match c {
                '"' | '\r' | '\n' => break,
                '\\' => match escape(chars, at) {
                    Some(read) => read,
                    None => break,
                },
                _ => (c, at + 1),
            };
            says.push(said);
            places.push(at);
            at = end;
        }
        match chars.get(at) {
            Some('"') => {
                if at - begin > places.len() {
                    places.push(at);
                } else {
                    (says, places) = (Vec::new(), Vec::new());
                }
                found.push(Literal {
                    begin,
                    end: at,
                    says,
                    places,
                });
            }
            // A path between quotes, not JSON: go on after the quote that closes it.
            Some('\\') => {
                while chars.get(at).is_some_and(|c| !"\"\r\n".contains(*c)) {
                    at += 1;
                }
            }
            _ => {}
        }
        next = quote(at + 1);
    }
    found
}

/// The literal that holds the character at `at`.
pub(super) fn holding(known: &[Literal], at: usize) -> Option<&Literal> {
    let after = known.partition_point(|literal| literal.begin <= at);
    known[..after].last().filter(|literal| at < literal.end)
}

/// The same, where it has an escape in it.
pub(super) fn escaped(known: &[Literal], at: usize) -> Option<&Literal> {
    holding(known, at).filter(|literal| !literal.places.is_empty())
}

/// The same stretch, never ending inside an escape of a JSON string.
pub(super) fn aligned(known: &[Literal], start: usize, end: usize) -> (usize, usize) {
    let start = escaped(known, start).map_or(start, |literal| {
        literal.places[literal.places.partition_point(|place| *place <= start) - 1]
    });
    let end = escaped(known, end).map_or(end, |literal| {
        literal.places[literal.places.partition_point(|place| *place < end)]
    });
    (start, end)
}
