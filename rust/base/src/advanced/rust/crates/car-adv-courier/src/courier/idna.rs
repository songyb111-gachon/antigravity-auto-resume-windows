//! `encodings.idna` as `socket.getaddrinfo` encodes a host name (seat advhost, AUDIT-LEFT W3, row 396): CPython hands
//! Windows the name's IDNA 2003 form, never its UTF-16, so [`super::api::lan_addresses`] asks for the same name.
//!
//! [`encode`] is the codec's `encode`: an ASCII name as it is (each label checked: none empty but the last, none of 64
//! octets or more); any other split at the four dots IDNA counts, each label through ToASCII (RFC 3490: nameprep, RFC
//! 3491, with [`super::nameprep_gen`]'s data read out of the reference's Python; then punycode, RFC 3492, behind
//! `xn--`), a trailing dot kept. None where the codec raises UnicodeError: an empty label, one of 64 octets or more, a
//! prohibited character, a bidirectional rule broken, a label that starts with the ACE prefix.

use super::nameprep_gen::{COMBINING, COMPOSE, LEFT_TO_RIGHT, PREP, PROHIBITED, RANDAL};

/// IDNA section 3.1: the dots a label ends at.
const DOTS: [char; 4] = ['\u{2E}', '\u{3002}', '\u{FF0E}', '\u{FF61}'];
const ACE_PREFIX: &str = "xn--";

/// `name.encode("idna")` as text (it is ASCII), or None where the codec raises.
pub fn encode(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some(String::new());
    }
    if name.is_ascii() {
        let labels: Vec<&str> = name.split('.').collect();
        if labels[..labels.len() - 1]
            .iter()
            .any(|label| label.is_empty())
            || labels.iter().any(|label| label.len() >= 64)
        {
            return None;
        }
        return Some(name.to_owned());
    }
    let mut labels: Vec<&str> = name.split(DOTS).collect();
    let trailing = if labels.last().is_some_and(|label| label.is_empty()) {
        labels.pop();
        "."
    } else {
        ""
    };
    let mut encoded = String::new();
    for label in labels {
        if !encoded.is_empty() {
            encoded.push('.');
        }
        encoded.push_str(&to_ascii(label)?);
    }
    encoded.push_str(trailing);
    Some(encoded)
}

/// `ToASCII(label)`.
fn to_ascii(label: &str) -> Option<String> {
    if label.is_ascii() {
        return (!label.is_empty() && label.len() < 64).then(|| label.to_owned());
    }
    let prepped = nameprep(label)?;
    if prepped.iter().all(char::is_ascii) {
        return (!prepped.is_empty() && prepped.len() < 64).then(|| prepped.iter().collect());
    }
    let lowered: String = prepped
        .iter()
        .flat_map(|c| c.to_lowercase())
        .take(4)
        .collect();
    if lowered == ACE_PREFIX {
        return None;
    }
    let ace = format!("{ACE_PREFIX}{}", punycode(&prepped)?);
    (ace.len() < 64).then_some(ace)
}

// ------------------------------------------------------------------------------------------ nameprep (RFC 3491)
const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const S_COUNT: u32 = L_COUNT * V_COUNT * T_COUNT;

fn within(ranges: &[(u32, u32)], point: u32) -> bool {
    ranges
        .binary_search_by(|(low, high)| {
            if *high < point {
                std::cmp::Ordering::Less
            } else if *low > point {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn combining(point: u32) -> u8 {
    COMBINING
        .binary_search_by_key(&point, |(each, _)| *each)
        .map_or(0, |at| COMBINING[at].1)
}

fn composed(first: u32, second: u32) -> Option<u32> {
    if (L_BASE..L_BASE + L_COUNT).contains(&first) && (V_BASE..V_BASE + V_COUNT).contains(&second) {
        return Some(S_BASE + ((first - L_BASE) * V_COUNT + (second - V_BASE)) * T_COUNT);
    }
    if (S_BASE..S_BASE + S_COUNT).contains(&first)
        && (first - S_BASE).is_multiple_of(T_COUNT)
        && (T_BASE + 1..T_BASE + T_COUNT).contains(&second)
    {
        return Some(first + (second - T_BASE));
    }
    COMPOSE
        .binary_search_by_key(&(first, second), |(a, b, _)| (*a, *b))
        .ok()
        .map(|at| COMPOSE[at].2)
}

/// `nameprep(label)`: mapped (B.1, B.2), NFKC as Unicode 3.2 has it, then checked; None where it raises.
fn nameprep(label: &str) -> Option<Vec<char>> {
    // Map and decompose: each code point's mapping is listed decomposed; a Hangul syllable is decomposed by rule.
    let mut points: Vec<u32> = Vec::with_capacity(label.len());
    for each in label.chars() {
        let point = u32::from(each);
        if (S_BASE..S_BASE + S_COUNT).contains(&point) {
            let index = point - S_BASE;
            points.push(L_BASE + index / (V_COUNT * T_COUNT));
            points.push(V_BASE + (index % (V_COUNT * T_COUNT)) / T_COUNT);
            if !index.is_multiple_of(T_COUNT) {
                points.push(T_BASE + index % T_COUNT);
            }
            continue;
        }
        match PREP.binary_search_by_key(&point, |(each, _)| *each) {
            Ok(at) => points.extend_from_slice(PREP[at].1),
            Err(_) => points.push(point),
        }
    }
    // The canonical order: each run of marks sorted by class, stably.
    let mut at = 0;
    while at < points.len() {
        if combining(points[at]) == 0 {
            at += 1;
            continue;
        }
        let start = at;
        while at < points.len() && combining(points[at]) != 0 {
            at += 1;
        }
        points[start..at].sort_by_key(|point| combining(*point));
    }
    // Compose: a mark joins the last starter unless something between blocks it.
    let mut joined: Vec<u32> = Vec::with_capacity(points.len());
    let mut starter: Option<usize> = None;
    let mut last = 0u8;
    for point in points {
        let class = combining(point);
        if let Some(at) = starter {
            let next_to = joined.len() == at + 1;
            if (next_to || last < class)
                && let Some(made) = composed(joined[at], point)
            {
                joined[at] = made;
                continue;
            }
        }
        if class == 0 {
            starter = Some(joined.len());
            last = 0;
        } else {
            last = class;
        }
        joined.push(point);
    }
    if joined.iter().any(|point| within(PROHIBITED, *point)) {
        return None;
    }
    if joined.iter().any(|point| within(RANDAL, *point))
        && (joined.iter().any(|point| within(LEFT_TO_RIGHT, *point))
            || !within(RANDAL, joined[0])
            || !within(RANDAL, joined[joined.len() - 1]))
    {
        return None;
    }
    joined.into_iter().map(char::from_u32).collect()
}

// ------------------------------------------------------------------------------------------ punycode (RFC 3492)
const BASE: u64 = 36;
const T_MIN: u64 = 1;
const T_MAX: u64 = 26;
const SKEW: u64 = 38;
const DAMP: u64 = 700;
const INITIAL_BIAS: u64 = 72;
const INITIAL_N: u64 = 128;

fn adapt(delta: u64, count: u64, first: bool) -> u64 {
    let mut delta = if first { delta / DAMP } else { delta / 2 };
    delta += delta / count;
    let mut divisions = 0;
    while delta > ((BASE - T_MIN) * T_MAX) / 2 {
        delta /= BASE - T_MIN;
        divisions += BASE;
    }
    divisions + (BASE - T_MIN + 1) * delta / (delta + SKEW)
}

fn digit(value: u64) -> char {
    let value = value as u8;
    char::from(if value < 26 {
        b'a' + value
    } else {
        b'0' + value - 26
    })
}

/// `label.encode("punycode")`: the basic code points, a `-` where there are any, then the rest's insertions.
fn punycode(label: &[char]) -> Option<String> {
    let points: Vec<u64> = label.iter().map(|c| u64::from(u32::from(*c))).collect();
    let mut out: String = label.iter().filter(|c| c.is_ascii()).collect();
    let basic = out.len() as u64;
    if basic > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias, mut handled) = (INITIAL_N, 0u64, INITIAL_BIAS, basic);
    while handled < points.len() as u64 {
        let next = *points.iter().filter(|point| **point >= n).min()?;
        delta = delta.checked_add((next - n).checked_mul(handled + 1)?)?;
        n = next;
        for point in &points {
            if *point < n {
                delta = delta.checked_add(1)?;
            }
            if *point == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias {
                        T_MIN
                    } else if k >= bias + T_MAX {
                        T_MAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    out.push(digit(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out.push(digit(q));
                bias = adapt(delta, handled + 1, handled == basic);
                delta = 0;
                handled += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    Some(out)
}
