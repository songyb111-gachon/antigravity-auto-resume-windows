use super::Refusal;

#[derive(Debug, PartialEq, Eq)]
pub enum Refresh {
    // The line reader accepts decimal integers wider than a data sequence.
    Refreshed(Option<serde_json::Number>),
    Refused(Option<Refusal>),
    Unavailable,
    Failed,
}

pub(in crate::readiness) fn space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}')
}

/// The last compatibility line and the exit must agree (refresh_from_main).
pub fn refresh_from_main(stdout: &str, exit: i32) -> Refresh {
    let line = stdout
        .rsplit([
            '\r', '\n', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
        ])
        .find_map(|s| s.trim_matches(space).strip_prefix("compatibility: "));
    let mut words = line
        .into_iter()
        .flat_map(|s| s.split(space))
        .filter(|s| !s.is_empty());
    let answer = words.next();
    let detail = words.next().filter(|_| words.next().is_none());
    match (answer, exit) {
        // Python's int raises ValueError beyond its digit limit. Do not turn
        // a failed conversion into a successful refresh without a sequence.
        (Some("refreshed"), 0)
            if detail.is_some_and(|s| s.len() > 4300 && s.bytes().all(|b| b.is_ascii_digit())) =>
        {
            Refresh::Failed
        }
        (Some("refreshed"), 0) => Refresh::Refreshed(detail.and_then(|digits| {
            if !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let n = digits.trim_start_matches('0');
            if n.is_empty() {
                Some(0.into())
            } else {
                n.parse().ok()
            }
        })),
        (Some("refused"), 13) => Refresh::Refused(detail.and_then(Refusal::parse)),
        (Some("unavailable"), 12) => Refresh::Unavailable,
        _ => Refresh::Failed,
    }
}
