//! The versions the check reads and keeps: a release, a pre-release, and a version encoded and decoded.

use super::*;

// ---------------------------------------------------------------------------------------------- versions
/// `(0|[1-9][0-9]{0,5})` at the start of `text`: the number and the rest.
fn number_part(text: &str) -> Option<(i64, &str)> {
    let bytes = text.as_bytes();
    if bytes.first() == Some(&b'0') {
        return Some((0, &text[1..]));
    }
    let digits = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if digits == 0 || bytes[0] == b'0' {
        return None;
    }
    // `[1-9][0-9]{0,5}` takes at most six digits; a seventh is left for what follows (and fails it).
    let taken = digits.min(6);
    Some((text[..taken].parse().ok()?, &text[taken..]))
}

/// PRODUCT_RELEASE at the start of `text`: the three numbers and the rest.
fn release_prefix(text: &str) -> Option<([i64; 3], &str)> {
    let (major, rest) = number_part(text)?;
    let rest = rest.strip_prefix('.')?;
    let (minor, rest) = number_part(rest)?;
    let rest = rest.strip_prefix('.')?;
    let (patch, rest) = number_part(rest)?;
    Some(([major, minor, patch], rest))
}

/// `RELEASE.match(text)`: `PRODUCT_RELEASE\Z`.
pub fn release(text: &str) -> Option<[i64; 3]> {
    match release_prefix(text)? {
        (numbers, "") => Some(numbers),
        _ => None,
    }
}

/// `PRERELEASE.match(text)`: the numbers, the stage, and the stage's number (None for none).
pub fn prerelease(text: &str) -> Option<([i64; 3], &'static str, Option<i64>)> {
    let (numbers, rest) = release_prefix(text)?;
    let rest = rest.strip_prefix('-')?;
    let (stage, rest) = if let Some(rest) = rest.strip_prefix("alpha") {
        ("alpha", rest)
    } else {
        ("beta", rest.strip_prefix("beta")?)
    };
    if rest.is_empty() {
        return Some((numbers, stage, None));
    }
    let digits = rest.strip_prefix('.')?;
    // `([2-9]|[1-9][0-9]{1,2})\Z`
    let bytes = digits.as_bytes();
    let fits = match bytes.len() {
        1 => (b'2'..=b'9').contains(&bytes[0]),
        2 | 3 => (b'1'..=b'9').contains(&bytes[0]) && bytes[1..].iter().all(u8::is_ascii_digit),
        _ => false,
    };
    fits.then(|| (numbers, stage, digits.parse().ok()))
}

/// `_parts(version)`: (major, minor, patch, stage) - 9999 for a release, 1000/2000 and the stage's number otherwise.
fn parts(version: &str) -> Option<[i64; 4]> {
    let (numbers, stage) = match release(version) {
        Some(numbers) => (numbers, 9999),
        None => {
            let (numbers, stage, number) = prerelease(version)?;
            (
                numbers,
                if stage == "alpha" { 1000 } else { 2000 } + number.unwrap_or(1),
            )
        }
    };
    numbers
        .iter()
        .all(|number| *number < 1000)
        .then_some([numbers[0], numbers[1], numbers[2], stage])
}

/// `encode(version)`: one whole number from 1 that keeps the versions' order, or None.
pub fn encode(version: &Value) -> Option<i64> {
    let Value::Str(text) = version else {
        return None;
    };
    let [major, minor, patch, stage] = parts(text.as_str()?)?;
    Some(((major * 1000 + minor) * 1000 + patch) * 10000 + stage)
}

/// `decode(value)`: (version, prerelease) of a number `encode` made, or None.
pub fn decode(value: &Value) -> Option<(String, bool)> {
    let Value::Int(number) = value else {
        return None;
    };
    let value = number.as_i64()?;
    if value < 1 {
        return None;
    }
    let (stage, rest) = (value % 10000, value / 10000);
    let (patch, rest) = (rest % 1000, rest / 1000);
    let (minor, major) = (rest % 1000, rest / 1000);
    if major >= 1000 {
        return None;
    }
    let base = format!("{major}.{minor}.{patch}");
    let (version, prerelease) = if stage == 9999 {
        (base, false)
    } else if (1001..=1999).contains(&stage) || (2001..=2999).contains(&stage) {
        let number = stage % 1000;
        let name = if stage < 2000 { "-alpha" } else { "-beta" };
        let tail = if number == 1 {
            String::new()
        } else {
            format!(".{number}")
        };
        (format!("{base}{name}{tail}"), true)
    } else {
        return None;
    };
    (encode(&word(&version)) == Some(value)).then_some((version, prerelease))
}
