//! The string DirectWrite is given for a text of the product, and the way between the two ([`Shown`]; why, in
//! [`super::text`]).

use std::ops::Range;

fn is_hangul(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{A960}'..='\u{A97F}' |
        '\u{AC00}'..='\u{D7AF}' | '\u{D7B0}'..='\u{D7FF}')
}

/// A vowel or a final consonant that joins the letter before it into one syllable, or a mark on it: nothing may come
/// between the two.
fn is_attached(c: char) -> bool {
    matches!(c,
        '\u{1160}'..='\u{11FF}' | '\u{D7B0}'..='\u{D7FF}' | '\u{0300}'..='\u{036F}' |
        '\u{200C}'..='\u{200D}' | '\u{20D0}'..='\u{20FF}' | '\u{302A}'..='\u{302F}' |
        '\u{FE00}'..='\u{FE0F}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0100}'..='\u{E01EF}')
}

/// A character a line may end before or after: Chinese and Japanese are set without spaces (`Soft.BreaksAnywhere`).
fn breaks_anywhere(c: char) -> bool {
    matches!(c, '\u{2E80}'..='\u{312F}' | '\u{3190}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}')
}

/// A character Windows may end a line after though no space follows it.
fn breaks_after(c: char) -> bool {
    matches!(
        c,
        '}' | '-' | '/' | '|' | '?' | '!' | '%' | '\\' | '\u{00AD}' | '\u{2010}' | '\u{2012}'
            ..='\u{2014}' | '\u{2026}'
    )
}

/// Whether a line of Korean text has to be kept from ending between `a` and `b`.
fn joins(a: char, b: char) -> bool {
    !(a.is_whitespace()
        || b.is_whitespace()
        || a.is_control()
        || b.is_control()
        || is_attached(b)
        || breaks_anywhere(a)
        || breaks_anywhere(b))
        && (is_hangul(a) || is_hangul(b) || breaks_after(a))
}

/// The string DirectWrite is given for a text, and the way back from its offsets to the text's.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    units: Vec<u16>,
    /// The offsets of the given text a break hint stands before, in order.
    joined: Vec<usize>,
}

/// U+2060 WORD JOINER.
pub(super) const JOINER: u16 = 0x2060;

impl Shown {
    /// `text` with Korean break hints; text with no Korean in it is itself.
    pub fn of(text: &str) -> Shown {
        if !text.chars().any(is_hangul) {
            return Shown {
                units: text.encode_utf16().collect(),
                joined: Vec::new(),
            };
        }
        let mut units = Vec::with_capacity(text.len());
        let mut joined = Vec::new();
        let mut before = None;
        let mut at = 0;
        for c in text.chars() {
            // DirectWrite may keep a slash command with the preceding word
            // even across a space. Let that space break, keeping the command whole.
            if before == Some(' ') && c == '/' {
                units.push(0x200B);
                joined.push(at);
            } else if before.is_some_and(|a| joins(a, c)) {
                units.push(JOINER);
                joined.push(at);
            }
            units.extend_from_slice(c.encode_utf16(&mut [0; 2]));
            at += c.len_utf16();
            before = Some(c);
        }
        Shown { units, joined }
    }

    /// What DirectWrite is given.
    pub fn units(&self) -> &[u16] {
        &self.units
    }

    /// Where the unit at `at` of the given text is in what is shown: past the hint before it.
    pub(super) fn forward(&self, at: usize) -> usize {
        at + self.joined.partition_point(|&joined| joined <= at)
    }

    /// The same for the end of a run: before the hint that follows it.
    pub(super) fn forward_end(&self, at: usize) -> usize {
        at + self.joined.partition_point(|&joined| joined < at)
    }

    /// The offset in the given text of the shown unit at `at`; a hint's own is the letter's after it.
    pub(super) fn back(&self, at: usize) -> usize {
        // Hint number k stands at joined[k] + k.
        let (mut low, mut high) = (0, self.joined.len());
        while low < high {
            let middle = (low + high) / 2;
            if self.joined[middle] + middle < at {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        at - low
    }
}

/// `range`, in UTF-16 units of `text`, as the text it holds. A range that ends inside a character ends after it.
pub(super) fn units_of(text: &str, range: Range<usize>) -> &str {
    let mut start = None;
    let mut at = 0;
    for (byte, c) in text.char_indices() {
        if start.is_none() && at >= range.start {
            start = Some(byte);
        }
        if at >= range.end {
            return &text[start.unwrap_or(byte)..byte];
        }
        at += c.len_utf16();
    }
    &text[start.unwrap_or(text.len())..]
}
