//! The engine log read: its lines and their times (strptime), and the engine version each names.

use super::*;

// ------------------------------------------------------------------------------ the logs
/// `LOG_LINE.match(line)`: `^\[(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d)\] (.*)$` - the stamp's 19 characters and the rest.
fn log_line(line: &str) -> Option<(Vec<char>, &str)> {
    let rest = line.strip_prefix('[')?;
    let chars: Vec<char> = rest.chars().take(19).collect();
    if chars.len() < 19 {
        return None;
    }
    let shape = "dddd-dd-dd dd:dd:dd";
    for (c, want) in chars.iter().zip(shape.chars()) {
        let fits = if want == 'd' {
            decimal_value(*c).is_some()
        } else {
            *c == want
        };
        if !fits {
            return None;
        }
    }
    let used: usize = chars.iter().map(|c| c.len_utf8()).sum();
    let text = rest[used..].strip_prefix("] ")?;
    if text.contains('\n') {
        return None;
    }
    Some((chars, text))
}

fn value_of(chars: &[char]) -> i64 {
    chars.iter().fold(0i64, |sum, c| {
        sum * 10 + i64::from(decimal_value(*c).unwrap_or(0))
    })
}

/// `time.strptime(stamp, "%Y-%m-%d %H:%M:%S")`'s fields, where its own patterns take the stamp and the date is one
/// (`datetime.date(year, month, day)`); None for a ValueError.
fn strptime(chars: &[char]) -> Option<(i64, i64, i64, i64, i64, i64)> {
    let ascii = |c: char, low: char, high: char| (low..=high).contains(&c);
    let digit = |c: char| decimal_value(c).is_some();
    let (m0, m1) = (chars[5], chars[6]);
    let month_fits = (m0 == '1' && ascii(m1, '0', '2')) || (m0 == '0' && ascii(m1, '1', '9'));
    let (d0, d1) = (chars[8], chars[9]);
    let day_fits = (d0 == '3' && ascii(d1, '0', '1'))
        || (ascii(d0, '1', '2') && digit(d1))
        || (d0 == '0' && ascii(d1, '1', '9'));
    let (h0, h1) = (chars[11], chars[12]);
    let hour_fits = (h0 == '2' && ascii(h1, '0', '3')) || (ascii(h0, '0', '1') && digit(h1));
    let minute_fits = ascii(chars[14], '0', '5') && digit(chars[15]);
    let (s0, s1) = (chars[17], chars[18]);
    let second_fits = (s0 == '6' && ascii(s1, '0', '1')) || (ascii(s0, '0', '5') && digit(s1));
    if !(month_fits && day_fits && hour_fits && minute_fits && second_fits) {
        return None;
    }
    let year = value_of(&chars[0..4]);
    let month = value_of(&chars[5..7]);
    let day = value_of(&chars[8..10]);
    if year < 1 {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day > last {
        return None;
    }
    Some((
        year,
        month,
        day,
        value_of(&chars[11..13]),
        value_of(&chars[14..16]),
        value_of(&chars[17..19]),
    ))
}

/// `log_lines(texts)`: (time, text) for every line of the logs' texts, sorted by time, each time read back on this
/// PC's zone (`time.mktime`).
pub fn log_lines(
    texts: &[String],
    clock: &dyn car_machine::localclock::LocalClock,
) -> Vec<(f64, String)> {
    let mut lines = Vec::new();
    for text in texts {
        for line in crate::tools::splitlines(text) {
            let Some((stamp, rest)) = log_line(line) else {
                continue;
            };
            let Some((year, mon, mday, hour, min, sec)) = strptime(&stamp) else {
                continue;
            };
            let Ok(when) = clock.mktime(year, mon, mday, hour, min, sec) else {
                continue;
            };
            lines.push((when, rest.to_owned()));
        }
    }
    lines.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    lines
}

/// The product's own line that names the app's version, with `@WORD@` for the verdict (capitals and `_`) and
/// `@VERSION@` for the version; "" where the log speaks as Codex's.
pub(super) const LOG_LINE: &str = car_config::product_text!(report_log_line, "");

/// The verdict and the version of the first place in `text` that reads as `line`, for a version of the form
/// [`super::bare`] takes. What stands before, between and after them must be there to the letter.
pub fn logged<'a>(line: &str, text: &'a str) -> Option<(&'a str, &'a str)> {
    let (before, rest) = line.split_once("@WORD@")?;
    let (between, after) = rest.split_once("@VERSION@")?;
    if before.is_empty() || between.is_empty() {
        return None;
    }
    let run = |text: &str, fits: fn(char) -> bool| text.find(|c| !fits(c)).unwrap_or(text.len());
    text.match_indices(before).find_map(|(at, _)| {
        let word = &text[at + before.len()..];
        let word = &word[..run(word, |c| c.is_ascii_uppercase() || c == '_')];
        let version = text[at + before.len() + word.len()..].strip_prefix(between)?;
        let version = &version[..run(version, |c| c.is_ascii_digit() || c == '.')];
        let end = version.as_ptr() as usize - text.as_ptr() as usize + version.len();
        (!word.is_empty() && super::bare(version).is_some() && text[end..].starts_with(after))
            .then_some((word, version))
    })
}

/// `engine_version_of(text)`: `ENGINE.search(text + " ")`'s group - `engine (codex-cli \d[0-9A-Za-z.\-]*?)[\s;,)]`.
pub fn engine_version_of(text: &str) -> Option<String> {
    if !LOG_LINE.is_empty() {
        return logged(LOG_LINE, text).map(|(_, version)| version.to_owned());
    }
    let padded: Vec<char> = text.chars().chain(std::iter::once(' ')).collect();
    let prefix: Vec<char> = format!("engine {}", car_config::names::APP_CLI)
        .chars()
        .collect();
    let class = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
    let ends = |c: char| is_space(c) || c == ';' || c == ',' || c == ')';
    for start in 0..padded.len() {
        if !padded[start..].starts_with(&prefix) {
            continue;
        }
        let mut at = start + prefix.len();
        let Some(first) = padded.get(at) else {
            continue;
        };
        if decimal_value(*first).is_none() {
            continue;
        }
        at += 1;
        while padded.get(at).is_some_and(|c| class(*c)) {
            at += 1;
        }
        if padded.get(at).is_some_and(|c| ends(*c)) {
            let found: String = padded[start + 7..at].iter().collect();
            return Some(if super::is_bare() {
                super::full(&found)
            } else {
                found
            });
        }
    }
    None
}

/// `engine_timeline(lines)`.
pub fn engine_timeline(lines: &[(f64, String)]) -> Vec<(f64, String)> {
    lines
        .iter()
        .filter_map(|(when, text)| engine_version_of(text).map(|version| (*when, version)))
        .collect()
}

/// `latest_engine(lines)`: the engine the last engine line names, or None.
pub fn latest_engine(lines: &[(f64, String)]) -> Option<String> {
    lines
        .iter()
        .rev()
        .find_map(|(_, text)| engine_version_of(text).filter(|found| version_matches(found)))
}
