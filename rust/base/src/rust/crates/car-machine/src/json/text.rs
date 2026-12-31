//! Python's `str` as JSON sees it.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};

use indexmap::Equivalent;

/// A Python `str`: a sequence of code points from U+0000 to U+10FFFF, surrogates included.
///
/// Held as the bytes `s.encode("utf-8", "surrogatepass")` gives: UTF-8, where a surrogate code
/// point is written as the three bytes its value would take. A text without surrogates is
/// plain UTF-8, so [`Str::as_str`] borrows it. Two surrogates side by side stay two code points,
/// as in Python (`"\ud83d" + "\ude00"` is not `"\U0001f600"`). Byte order is code point order,
/// which is how Python sorts keys.
///
/// A key or word the program spells ([`Str::lit`]) borrows its bytes from the binary instead of copying them; it is
/// the same `Str` in every other way (equal, ordered, hashed and written as [`Str::new`] of the same text).
///
/// A text of [`SHORT`] bytes or fewer is held in the `Str` itself, no larger for it: nearly every key and word of an
/// answer. A map the watcher keeps from one tick to the next had a block for each of its keys, made wherever the tick
/// had left room, and each could hold back a whole page of the heap (seat memclimb, 2026-12-24).
#[derive(Clone)]
pub struct Str(Held);

/// The longest text held without a block of its own.
const SHORT: usize = 22;

#[derive(Clone)]
enum Held {
    Lit(&'static [u8]),
    /// The length, then the bytes, zeros after them.
    Short(u8, [u8; SHORT]),
    Long(Box<[u8]>),
}

// Hashing and key comparison run for each map access. Let those two
// operations inline the match, while other callers share Str::as_bytes.
impl Held {
    fn bytes(&self) -> &[u8] {
        match self {
            Held::Lit(bytes) => bytes,
            Held::Short(length, bytes) => &bytes[..usize::from(*length)],
            Held::Long(bytes) => bytes,
        }
    }
}

impl Default for Str {
    fn default() -> Str {
        Str::lit("")
    }
}

impl PartialEq for Str {
    fn eq(&self, other: &Str) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}

impl Eq for Str {}

impl PartialOrd for Str {
    fn partial_cmp(&self, other: &Str) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Str {
    fn cmp(&self, other: &Str) -> Ordering {
        self.as_bytes().cmp(other.as_bytes())
    }
}

// Share storage selection across the many callers in a link-time optimized build.
impl Str {
    fn short(bytes: &[u8]) -> Option<Str> {
        let mut held = [0; SHORT];
        held.get_mut(..bytes.len())?.copy_from_slice(bytes);
        Some(Str(Held::Short(bytes.len() as u8, held)))
    }

    #[inline(never)]
    fn owned(bytes: Vec<u8>) -> Str {
        Str::short(&bytes).unwrap_or_else(|| Str(Held::Long(bytes.into_boxed_slice())))
    }

    /// A text that is valid UTF-8.
    #[inline(never)]
    pub fn new(text: &str) -> Str {
        Str::short(text.as_bytes()).unwrap_or_else(|| Str(Held::Long(text.as_bytes().into())))
    }

    /// A text the program spells: no allocation, and a `const` (`const KEY: Str = Str::lit("state");`).
    pub const fn lit(text: &'static str) -> Str {
        Str(Held::Lit(text.as_bytes()))
    }

    /// The code points of a Python `str`; `None` if one is past U+10FFFF.
    pub fn from_code_points<I: IntoIterator<Item = u32>>(points: I) -> Option<Str> {
        let mut bytes = Vec::new();
        for point in points {
            if point > 0x10FFFF {
                return None;
            }
            push_code_point(&mut bytes, point);
        }
        Some(Str::owned(bytes))
    }

    /// A Windows wide string as Python decodes one: pairs joined, a lone half kept as itself.
    pub fn from_wide(units: &[u16]) -> Str {
        let points = char::decode_utf16(units.iter().copied()).map(|unit| match unit {
            Ok(c) => c as u32,
            Err(lone) => u32::from(lone.unpaired_surrogate()),
        });
        Str::from_code_points(points).expect("UTF-16 never reaches past U+10FFFF")
    }

    /// The bytes of Python's `s.encode("utf-8", "surrogatepass")`; `None` if they are not that.
    pub fn from_surrogatepass(bytes: Vec<u8>) -> Option<Str> {
        let mut at = 0;
        while at < bytes.len() {
            let (_, length) = decode(&bytes[at..])?;
            at += length;
        }
        Some(Str::owned(bytes))
    }

    /// The bytes `s.encode("utf-8", "surrogatepass")` gives.
    #[inline(never)]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.bytes()
    }

    /// The text, when it holds no surrogate.
    #[inline(never)]
    pub fn as_str(&self) -> Option<&str> {
        std::str::from_utf8(self.as_bytes()).ok()
    }

    /// Whether a surrogate code point is in it, which strict UTF-8 cannot write.
    pub fn has_surrogate(&self) -> bool {
        self.as_str().is_none()
    }

    /// The code points, in order.
    pub fn code_points(&self) -> CodePoints<'_> {
        CodePoints(self.as_bytes())
    }

    /// `len(s)` in Python: the number of code points.
    pub fn len(&self) -> usize {
        self.code_points().count()
    }

    pub fn is_empty(&self) -> bool {
        self.as_bytes().is_empty()
    }
}

/// The code points of a [`Str`].
pub struct CodePoints<'a>(&'a [u8]);

impl Iterator for CodePoints<'_> {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        if self.0.is_empty() {
            return None;
        }
        let (point, length) = decode(self.0).expect("a Str holds only well-formed bytes");
        self.0 = &self.0[length..];
        Some(point)
    }
}

/// The code point the bytes start with and how many bytes it takes, or `None` where they are
/// not UTF-8 extended to surrogates (overlong forms and values past U+10FFFF refused).
pub(crate) fn decode(bytes: &[u8]) -> Option<(u32, usize)> {
    let first = *bytes.first()?;
    let (length, initial, least) = match first {
        0x00..=0x7F => return Some((u32::from(first), 1)),
        0xC2..=0xDF => (2, u32::from(first & 0x1F), 0x80),
        0xE0..=0xEF => (3, u32::from(first & 0x0F), 0x800),
        0xF0..=0xF4 => (4, u32::from(first & 0x07), 0x10000),
        _ => return None,
    };
    let mut point = initial;
    for index in 1..length {
        let byte = *bytes.get(index)?;
        if byte & 0xC0 != 0x80 {
            return None;
        }
        point = (point << 6) | u32::from(byte & 0x3F);
    }
    if point < least || point > 0x10FFFF {
        return None;
    }
    Some((point, length))
}

pub(crate) fn push_code_point(bytes: &mut Vec<u8>, point: u32) {
    // The bytes are cast down on purpose: each is masked or shifted into 0..=0xFF first.
    match point {
        0..=0x7F => bytes.push(point as u8),
        0x80..=0x7FF => bytes.extend([0xC0 | (point >> 6) as u8, 0x80 | (point & 0x3F) as u8]),
        0x800..=0xFFFF => bytes.extend([
            0xE0 | (point >> 12) as u8,
            0x80 | ((point >> 6) & 0x3F) as u8,
            0x80 | (point & 0x3F) as u8,
        ]),
        _ => bytes.extend([
            0xF0 | (point >> 18) as u8,
            0x80 | ((point >> 12) & 0x3F) as u8,
            0x80 | ((point >> 6) & 0x3F) as u8,
            0x80 | (point & 0x3F) as u8,
        ]),
    }
}

// Hashed as `str` hashes, so a `&str` finds its key in a `Map` (`map.get("ok")`).
impl Hash for Str {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let bytes = self.0.bytes();
        match std::str::from_utf8(bytes) {
            Ok(text) => text.hash(state),
            Err(_) => {
                state.write(bytes);
                state.write_u8(0xFF);
            }
        }
    }
}

impl Equivalent<Str> for str {
    fn equivalent(&self, key: &Str) -> bool {
        self.as_bytes() == key.0.bytes()
    }
}

impl fmt::Debug for Str {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.as_str() {
            Some(text) => fmt::Debug::fmt(text, formatter),
            None => {
                formatter.write_str("\"")?;
                for point in self.code_points() {
                    match char::from_u32(point) {
                        Some(c) => write!(formatter, "{}", c.escape_debug())?,
                        None => write!(formatter, "\\u{{{point:x}}}")?,
                    }
                }
                formatter.write_str("\"")
            }
        }
    }
}

impl From<&str> for Str {
    fn from(text: &str) -> Str {
        Str::new(text)
    }
}

impl From<String> for Str {
    fn from(text: String) -> Str {
        Str::owned(text.into_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::BuildHasher;

    #[test]
    fn a_text_is_the_same_text_however_it_is_held() {
        let hasher = std::collections::hash_map::RandomState::new();
        let long = "a\u{ac00}bcdefghijklmnopqrstuvwxyz\u{1f600}0123456789 and more of it";
        let texts: Vec<&'static str> = (0..=long.len())
            .filter(|end| long.is_char_boundary(*end))
            .map(|end| &long[..end])
            .collect();
        for text in &texts {
            let every = [
                Str::lit(text),
                Str::new(text),
                Str::from((*text).to_owned()),
                Str::from_code_points(text.chars().map(u32::from)).unwrap(),
                Str::from_surrogatepass(text.as_bytes().to_vec()).unwrap(),
                Str::new(text).clone(),
            ];
            for one in &every {
                assert_eq!(one.as_bytes(), text.as_bytes());
                assert_eq!(one.as_str(), Some(*text));
                assert_eq!(hasher.hash_one(one), hasher.hash_one(*text));
                assert_eq!(one.is_empty(), text.is_empty());
                assert_eq!(one.len(), text.chars().count());
                for other in &texts {
                    assert_eq!(*one == Str::new(other), text == other);
                    assert_eq!(one.cmp(&Str::lit(other)), text.cmp(other));
                }
            }
            assert_eq!(
                matches!(every[1].0, Held::Long(_)),
                text.len() > SHORT,
                "{text}"
            );
        }
        assert_eq!(Str::default(), Str::new(""));
        // A lone surrogate is held as any other three bytes are.
        let lone = Str::from_code_points([0xD83D, 0x61]).unwrap();
        assert!(lone.has_surrogate() && lone.len() == 2);
        assert_eq!(
            lone,
            Str::from_surrogatepass(vec![0xED, 0xA0, 0xBD, 0x61]).unwrap()
        );
    }

    #[test]
    fn a_str_is_no_larger_for_the_text_in_it() {
        assert_eq!(size_of::<Str>(), size_of::<String>());
        assert_eq!(size_of::<Option<Str>>(), size_of::<String>());
    }
}
