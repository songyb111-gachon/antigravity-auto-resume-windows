//! Count raw lines separately from explicit requests, including before a stop.
use crate::delivery::{Transcript, is_marker, user_marker_content};
use serde_json::Value;

pub fn raw_rows(bytes: &[u8], marker: &str) -> Option<u64> {
    if !is_marker(marker) {
        return None;
    }
    let lines = std::str::from_utf8(bytes).ok()?.lines();
    u64::try_from(lines.filter(|line| line.contains(marker)).count()).ok()
}

pub fn readable(rows: &[Option<Value>]) -> bool {
    rows.iter().all(|row| {
        row.as_ref()
            .is_some_and(|row| match row.get("type").and_then(Value::as_str) {
                Some("USER_INPUT") => {
                    user_marker_content(row).is_some_and(|text| !text.trim().is_empty())
                }
                Some(_) => true,
                None => false,
            })
    })
}

pub fn copies(parsed: &Transcript, marker: &str) -> Option<u64> {
    if !parsed.complete || !is_marker(marker) {
        return None;
    }
    let hits = parsed
        .users
        .iter()
        .flat_map(|user| &user.markers)
        .filter(|text| *text == marker);
    u64::try_from(hits.take(2).count()).ok()
}
