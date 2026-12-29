//! UTC timestamp and duration grammar shared by error and quota observations.

pub(crate) fn digits(s: &str) -> Option<i64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// Parse the explicit UTC ISO timestamp grammar of `errors._usage_limit`.
pub(crate) fn utc(s: &str) -> Option<f64> {
    let s = s
        .strip_suffix('Z')
        .or_else(|| s.strip_suffix('z'))
        .or_else(|| s.strip_suffix("+00:00"))?;
    let y = digits(s.get(..4)?)?;
    let m = digits(s.get(5..7)?)?;
    let d = digits(s.get(8..10)?)?;
    let h = digits(s.get(11..13)?)?;
    let min = digits(s.get(14..16)?)?;
    let sec = digits(s.get(17..19)?)?;
    if s.get(4..5)? != "-"
        || s.get(7..8)? != "-"
        || !matches!(s.get(10..11)?, "T" | "t")
        || s.get(13..14)? != ":"
        || s.get(16..17)? != ":"
        || y == 0
        || !(1..=12).contains(&m)
        || h > 23
        || min > 59
        || sec > 59
    {
        return None;
    }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        2 => 28 + i64::from(leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if !(1..=days).contains(&d) {
        return None;
    }
    let fraction = s.get(19..)?;
    let micros = if fraction.is_empty() {
        0
    } else {
        let f = fraction.strip_prefix('.')?;
        if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        f.bytes()
            .take(6)
            .chain(std::iter::repeat(b'0'))
            .take(6)
            .fold(0, |n, b| n * 10 + i64::from(b - b'0'))
    };
    let year = y - i64::from(m <= 2);
    let era = year / 400;
    let yoe = year - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let day = era * 146097 + doe - 719468;
    Some((day * 86400 + h * 3600 + min * 60 + sec) as f64 + micros as f64 / 1e6)
}

pub(crate) fn reset_delay(mut s: &str) -> Option<f64> {
    if s.is_empty() {
        return None;
    }
    let mut delay = 0.0;
    for (unit, factor) in [('h', 3600.0), ('m', 60.0), ('s', 1.0)] {
        if let Some((value, rest)) = s.split_once(unit) {
            let valid = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
            if !(valid(value)
                || unit == 's'
                    && value
                        .split_once('.')
                        .is_some_and(|(a, b)| valid(a) && valid(b)))
            {
                return None;
            }
            delay += value.parse::<f64>().ok()? * factor;
            s = rest;
        }
    }
    (s.is_empty() && delay.is_finite()).then_some(delay)
}
